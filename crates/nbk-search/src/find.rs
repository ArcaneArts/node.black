//! Answering a question.
//!
//! The text index gives the places that have the words, the newest first. Each is
//! checked for access from its number alone, and only what passes is counted. So
//! "the newest 300" are the newest 300 that this person can open. Those are put
//! in order, and only if somebody goes on past them does the rest follow, by
//! time.
//!
//! For somebody who can open very little, going through everything with a common
//! word would be a waste. Then the folders they can open are made a part of the
//! question, and SQLite skips the rest by itself.

use crate::ask::{Around, Table, Term, Typed, by, read};
use crate::db::{Fault, Result, fact};
use crate::expr::Expr;
use crate::feed::{find_part, node_id, num_in_file};
use crate::map::{DEEP, HOLDS, Mark, Num, Sight};
use crate::place::{self, Place, minute};
use crate::rank::{Doc, Whom, score};
use crate::sections::Sheet;
use crate::source::{Person, Source, Viewer};
use crate::used::Uses;
use crate::words::{Words, tidy};
use crate::{Index, feed, guess, hold, show, tags};
use nbk_core::{NodeId, Ref, Time, UserId};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A question.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ask {
    /// What was typed. It can have facts and more in it, such as `from:dana
    /// has:file "harbor master" -draft in:projects before:2026-12-01`.
    pub text: String,
    /// Only what is somewhere below this node.
    pub under: Option<NodeId>,
    /// Only in this kind of node.
    pub kind: Option<String>,
    /// Only in one of these kinds, with what people say about them. A comment is
    /// of no kind itself, so [`Ask::kind`] leaves it out.
    pub kinds: Option<Vec<String>>,
    /// Only what this user wrote, sent or made.
    pub by: Option<UserId>,
    /// Only what comes with something: `file`, `link`, `picture`, or any other
    /// fact that holds.
    pub has: Option<String>,
    /// Only what happened or changed at this time or later.
    pub from: Option<Time>,
    /// Only what happened or changed before this time.
    pub to: Option<Time>,
    /// How far the clock of whoever asks is ahead of UTC, in minutes. For days
    /// that are typed.
    pub ahead: i32,
    /// Where the last page ended.
    pub after: Option<String>,
    /// How many at most.
    pub limit: usize,
}

/// Something that was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Where it is.
    pub r#ref: Ref,
    /// What to show as its title.
    pub title: String,
    /// Where in the title the words are, see [`marks`](Found::marks).
    pub title_marks: Vec<(usize, usize)>,
    /// The text around what was found, in one line.
    pub text: String,
    /// Where in that text the words are: the first character and the one after
    /// the last, counted in units of UTF-16, as browsers do.
    pub marks: Vec<(usize, usize)>,
    /// How many characters, counted the same way, come before that piece in the
    /// whole text as it was scraped. `None` if it has no text.
    pub at: Option<u64>,
    /// When it happened or was written, if its driver said so.
    pub when: Option<Time>,
    /// Who a record is from, as its driver said it: the ID of a user, or a name
    /// and an address. Empty if it did not.
    pub author: String,
    /// Which page, slide or sheet of its text the words are on, counted from 1,
    /// and what that is called. `None` if the text has none.
    pub page: Option<(u32, String)>,
}

/// What a question brought.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results {
    /// Best first.
    pub items: Vec<Found>,
    /// Send this as [`Ask::after`] for the next page. `None` at the end.
    pub next: Option<String>,
    /// Whether something that this person can open, in the place they asked
    /// about, was not read yet. Then more may turn up in a moment.
    pub reading: bool,
}

/// How far to look. Only tests use others.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Far {
    /// How many of the newest in each table are put in order.
    pub newest: usize,
    /// How many that are still to come, such as events.
    pub to_come: usize,
    /// With fewer results than this, it is worth guessing.
    pub enough: usize,
    /// How many guesses to look at.
    pub guesses: usize,
    /// How many folders can be a part of the question. With more, SQLite spends
    /// longer on looking them up than on going through what has the words.
    pub folders: usize,
}

impl Default for Far {
    fn default() -> Self {
        Self {
            newest: 300,
            to_come: 60,
            enough: 5,
            guesses: 100,
            folders: 64,
        }
    }
}

/// The most results on one page.
const LONGEST: usize = 200;
/// How many folders can be a part of a question that is asked for many words.
const SEVERAL: usize = 16;
/// How many words that start alike can be asked for one by one.
const MANY: usize = 64;
/// How many of the things somebody uses most are looked at apart from the rest.
const USED: usize = 60;

impl Index {
    /// Finds things by their names and their text, best first, and only what the
    /// viewer can open.
    pub fn search(
        &self,
        source: &dyn Source,
        viewer: &Viewer,
        ask: &Ask,
    ) -> nbk_core::Result<Results> {
        self.search_as_far(source, viewer, ask, Far::default())
    }

    pub(crate) fn search_as_far(
        &self,
        source: &dyn Source,
        viewer: &Viewer,
        ask: &Ask,
        far: Far,
    ) -> nbk_core::Result<Results> {
        self.follow(source)?;
        let people = source.people()?;
        // First the map, then the file, see `Index::map`.
        let map = self.map();
        let done = self.db().read(|conn| {
            let sight = Sight::new(&map, viewer, None, None);
            let look = Look::new(self, conn, source, sight, viewer, far)?;
            look.page(ask, &people)
        });
        self.noticed(done)
    }
}

/// Where a page starts: the moment of the first page, so that the order stays
/// the same, and how many came before. Nothing else goes in here, because it is
/// sent to whoever asked.
fn cursor(after: Option<&str>, now: Time) -> Result<(Time, usize)> {
    let Some(after) = after else {
        return Ok((now, 0));
    };
    let read = after
        .split_once('.')
        .and_then(|(now, skip)| Some((now.parse().ok()?, skip.parse().ok()?)));
    read.ok_or_else(|| {
        let why = "is not where a page of a search ended";
        Fault::Told(nbk_core::Error::bad_input("after", why))
    })
}

/// One thing in a list of results.
#[derive(Debug, Clone)]
pub(crate) struct Scored {
    pub doc: Doc,
    pub score: f64,
}

impl Scored {
    /// Best first. Things that are equally good are in an order that does not
    /// depend on anything else.
    pub fn sort(all: &mut [Self]) {
        all.sort_by(|a, b| {
            let first = b.score.total_cmp(&a.score);
            first
                .then_with(|| b.doc.time.cmp(&a.doc.time))
                .then_with(|| b.doc.place.cmp(&a.doc.place))
        });
    }
}

/// Everything that is needed while one question is answered.
pub(crate) struct Look<'a, 'c> {
    conn: &'c Connection,
    source: &'c dyn Source,
    sight: Sight<'a>,
    viewer: &'c Viewer,
    far: Far,
    unsettled: Vec<Num>,
    /// Nodes that are not in the file yet.
    new: HashMap<NodeId, Num>,
    /// What nodes are called now, where the file may have an old name.
    names: HashMap<Num, String>,
    /// Nodes with something in them that changed and was not read again yet.
    late: HashSet<Num>,
    /// Nodes that something is still to be read of, as far as the file does not
    /// know yet.
    waiting: HashSet<Num>,
    uses: Uses,
    /// A part of every question: where to look, and facts.
    always: Vec<Expr>,
    /// The folders in which anything can be found, if those are few.
    few: Option<Expr>,
    /// What nothing may have, as SQLite wants it.
    not: Option<String>,
    from: Option<Time>,
    to: Option<Time>,
    /// How many minutes later than it happened something can be in the index.
    minutes_late: i64,
}

impl<'a, 'c> Look<'a, 'c> {
    pub fn new(
        index: &Index,
        conn: &'c Connection,
        source: &'c dyn Source,
        sight: Sight<'a>,
        viewer: &'c Viewer,
        far: Far,
    ) -> Result<Self> {
        // First what is in memory, then the file. Something moves from one to the
        // other, and this way it is seen in at least one of them.
        let (unsettled, new, names, mut late, waiting) = {
            let new = hold(&index.new);
            let unsettled = new.unsettled().collect();
            let waiting = new.waiting();
            (unsettled, new.nums(), new.names(), new.late(), waiting)
        };
        late.extend(feed::late(conn)?);
        let mut look = Self {
            conn,
            source,
            sight,
            viewer,
            far,
            unsettled,
            new,
            names,
            late,
            waiting,
            uses: index.used.of(conn, &viewer.user, viewer.now, &find_part)?,
            always: vec![],
            few: None,
            not: None,
            from: None,
            to: None,
            minutes_late: fact(conn, "late")?.unwrap_or(0),
        };
        let only = match &viewer.only {
            Some(only) => {
                let nums = only.iter().map(|id| look.num(id));
                Some(
                    nums.filter_map(Result::transpose)
                        .collect::<Result<HashSet<Num>>>()?,
                )
            }
            None => None,
        };
        look.sight = Sight::new(look.sight.map(), viewer, only, None);
        Ok(look)
    }

    pub fn conn(&self) -> &'c Connection {
        self.conn
    }

    pub fn uses(&self) -> &Uses {
        &self.uses
    }

    pub fn sight(&mut self) -> &mut Sight<'a> {
        &mut self.sight
    }

    pub fn num(&self, id: &NodeId) -> Result<Option<Num>> {
        match self.new.get(id) {
            Some(num) => Ok(Some(*num)),
            None => num_in_file(self.conn, id.as_str(), ""),
        }
    }

    /// Narrows everything that follows down to what is below some nodes.
    pub fn go_under(&mut self, nums: HashSet<Num>) {
        let map = self.sight.map();
        let only = self.sight.only().cloned();
        self.sight = Sight::new(map, self.viewer, only, Some(nums));
    }

    /// Narrows it down to kinds whose ID passes a test.
    pub fn only_kinds(&mut self, test: impl Fn(&str) -> bool) {
        let all = self.sight.map().kinds.all().filter(|(_, id)| test(id));
        let any = all
            .map(|(number, _)| Expr::Word(tags::kind(number)))
            .collect();
        self.always.push(Expr::Any(any));
    }

    /// Narrows it down to nodes of these kinds, what is in them, and the comments
    /// on both. Comments are not marked with a kind, so the map says where one is.
    fn only_in(&mut self, kinds: &[String]) {
        let all = self.sight.map().kinds.all();
        let all: HashSet<u16> = all
            .filter(|(_, id)| kinds.iter().any(|kind| id == kind))
            .map(|(number, _)| number)
            .collect();
        let mut any: Vec<Expr> = all.iter().map(|&n| Expr::Word(tags::kind(n))).collect();
        any.push(Expr::Word(tags::has("comment")));
        self.always.push(Expr::Any(any));
        self.sight.only_in(all);
    }

    /// Asks for everything there is. SQLite only looks for words, and these are on
    /// each of them.
    fn anything(&mut self) {
        let all = self.sight.map().kinds.all();
        let mut any: Vec<Expr> = all
            .map(|(number, _)| Expr::Word(tags::kind(number)))
            .collect();
        any.push(Expr::Word(tags::has("comment")));
        self.always.push(Expr::Any(any));
    }

    /// Makes the folders in which anything can be found a part of every question,
    /// if those are few.
    pub fn only_few(&mut self) -> Result<()> {
        self.few = self.few()?;
        Ok(())
    }

    /// Whether something was not read yet that they can open, in the place they
    /// asked about. What they cannot open does not count, or this would tell them
    /// that something is going on there.
    fn is_reading(&mut self) -> Result<bool> {
        // The first time through the tree nobody knows what there is.
        if fact(self.conn, "used")?.is_none() {
            return Ok(true);
        }
        let waiting = std::mem::take(&mut self.waiting);
        if waiting.into_iter().any(|num| self.sight.finds(num, false)) {
            return Ok(true);
        }
        let mut ask = self
            .conn
            .prepare_cached("SELECT num FROM waiting WHERE what <> 0")?;
        let mut rows = ask.query(())?;
        while let Some(row) = rows.next()? {
            if self.sight.finds(row.get(0)?, false) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn page(mut self, ask: &Ask, people: &[Person]) -> Result<Results> {
        let (now, skip) = cursor(ask.after.as_deref(), self.viewer.now)?;
        let limit = ask.limit.clamp(1, LONGEST);
        let around = Around {
            people,
            now,
            ahead: ask.ahead,
        };
        let mut typed = read(&ask.text, &around);
        let any = self.narrow(ask, &mut typed, people)?;
        let nothing = Results {
            reading: self.is_reading()?,
            ..Results::default()
        };
        if !any {
            return Ok(nothing);
        }
        if typed.terms.is_empty() && self.always.is_empty() {
            // Only a time or a place is everything in it. Nothing at all is not.
            if self.from.is_none() && self.to.is_none() && typed.places.is_empty() {
                return Ok(nothing);
            }
            self.anything();
        }
        self.only_few()?;
        let whom = Whom {
            now,
            whole: typed
                .terms
                .iter()
                .map(|term| term.joined.as_str())
                .collect(),
        };
        let mut list = self
            .list(&mut typed.terms, &whom, skip + limit + 1)?
            .into_iter()
            .enumerate();
        let mut items = Vec::new();
        let mut last = 0;
        for (at, one) in list.by_ref().skip(skip) {
            let Some(id) = node_id(self.conn, one.doc.num)? else {
                continue;
            };
            // What the map says is as new as the list of changes. This is asked
            // anyway, because it has to be right.
            if !self.source.opens(self.viewer, &id)? {
                continue;
            }
            if items.len() == limit {
                let next = Some(format!("{now}.{last}"));
                return Ok(Results {
                    items,
                    next,
                    ..nothing
                });
            }
            last = at + 1;
            items.push(found(&typed.terms, id, one.doc)?);
        }
        Ok(Results { items, ..nothing })
    }

    /// Takes in everything that narrows the question down. Says whether anything
    /// can be left.
    fn narrow(&mut self, ask: &Ask, typed: &mut Typed, people: &[Person]) -> Result<bool> {
        if let Some(under) = &ask.under {
            match self.num(under)? {
                Some(num) => self.go_under(HashSet::from([num])),
                None => return Ok(false),
            }
        }
        if !typed.places.is_empty() {
            let mut nums = HashSet::new();
            for name in &typed.places {
                nums.extend(self.called(name)?);
            }
            self.go_under(nums);
        }
        if let Some(kind) = &ask.kind {
            self.only_kinds(|id| id == kind);
        }
        if let Some(kinds) = &ask.kinds {
            self.only_in(kinds);
        }
        if !typed.kinds.is_empty() {
            let kinds = std::mem::take(&mut typed.kinds);
            self.only_kinds(|id| kinds.iter().any(|kind| id.starts_with(kind.as_str())));
        }
        if let Some(user) = &ask.by {
            self.always.push(by(user, people));
        }
        if let Some(what) = &ask.has {
            self.always.push(Expr::Word(tags::has(&tags::name(what))));
        }
        self.always.append(&mut typed.facts);
        self.not = self
            .lower(&Expr::Any(std::mem::take(&mut typed.not)))?
            .sql();
        self.from = ask.from.max(typed.from);
        self.to = match (ask.to, typed.to) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Ok(self.always.iter().all(|expr| expr.sql().is_some()))
    }

    /// Everything that others can be in and that has this name, below what was
    /// asked for. `projects/api` is an `api` in a `projects`.
    fn called(&mut self, name: &str) -> Result<HashSet<Num>> {
        let mut parts: Vec<Words> = name.split('/').map(|part| Words::of(&tidy(part))).collect();
        parts.retain(|part| !part.is_empty());
        let Some(last) = parts.pop() else {
            return Ok(HashSet::new());
        };
        let words = last.iter().map(|word| match word.chars().count() {
            1 => Expr::Word(word.to_owned()),
            _ => Expr::Start(word.to_owned()),
        });
        let expr = Expr::All(words.collect());
        let asked = self.sight.under().cloned();
        // Something above what was asked for counts as well, and then what was
        // asked for is all of it.
        self.sight = self.sight.everywhere();
        let (places, _) = self.walk(Table::Names, &expr, ALL, true, usize::MAX)?;
        // `projects` is not `Old projects`, unless there is no other.
        let whole = Expr::Word(tags::whole(&last));
        let (exact, _) = self.walk(Table::Names, &whole, ALL, true, usize::MAX)?;
        for places in [exact, places] {
            let found = self.holders(places, &parts, asked.as_ref())?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
        Ok(HashSet::new())
    }

    /// Which of these others can be in, below folders with these names and in
    /// what was asked for.
    fn holders(
        &mut self,
        places: Vec<Place>,
        parts: &[Words],
        asked: Option<&HashSet<Num>>,
    ) -> Result<HashSet<Num>> {
        let mut out = HashSet::new();
        let mut inside = asked.map(|asked| {
            let only = self.sight.only().cloned();
            Sight::new(self.sight.map(), self.viewer, only, Some(asked.clone()))
        });
        for at in places {
            let (num, own) = place::node(at);
            if !own || self.sight.map().node(num).flags & (HOLDS | DEEP) == 0 {
                continue;
            }
            if !self.is_below(num, parts)? {
                continue;
            }
            match (&mut inside, asked) {
                (Some(inside), Some(asked)) => {
                    if inside.finds(num, true) {
                        out.insert(num);
                    }
                    out.extend(asked.iter().filter(|asked| self.is_in(**asked, num)));
                }
                _ => drop(out.insert(num)),
            }
        }
        Ok(out)
    }

    fn is_in(&self, mut num: Num, above: Num) -> bool {
        for _ in 0..10_000 {
            if num == above {
                return true;
            }
            num = self.sight.map().node(num).parent;
            if num == 0 {
                return false;
            }
        }
        false
    }

    /// Whether the folders above a node are called this, in this order, with
    /// others in between. The names of folders they cannot open do not count, or
    /// this would tell them.
    pub fn is_below(&mut self, num: Num, names: &[Words]) -> Result<bool> {
        let mut names = names.iter().rev().peekable();
        let mut at = self.sight.map().node(num).parent;
        while let Some(want) = names.peek() {
            if at == 0 {
                return Ok(false);
            }
            if self.sight.opens(at) {
                let name = Words::of(&self.name(at)?);
                let has = |word: &str| name.iter().any(|it| it.starts_with(word));
                if want.iter().all(has) {
                    names.next();
                }
            }
            at = self.sight.map().node(at).parent;
        }
        Ok(true)
    }

    /// What a node is called now.
    fn name(&self, num: Num) -> Result<String> {
        if let Some(name) = self.names.get(&num) {
            return Ok(name.clone());
        }
        let mut ask = self
            .conn
            .prepare_cached("SELECT name FROM nodes WHERE num = ?1")?;
        let name: Option<String> = ask.query_row([num], |row| row.get(0)).optional()?;
        Ok(name.unwrap_or_default())
    }

    /// Whether something still is what it was when it was read. If it is not,
    /// nobody finds it until it was read again: not by what it says now, and
    /// above all not by what it said before. It may have been cleaned up for
    /// somebody who can open it since.
    pub fn is_true(&self, place: Place) -> Result<bool> {
        let (num, own) = place::node(place);
        let map = self.sight.map();
        // One person's own part of a node is read with the node.
        let owner = match map.mark(num) {
            Some(Mark::Of(user)) => Some(user.clone()),
            _ => None,
        };
        let home = if owner.is_some() {
            map.node(num).parent
        } else {
            num
        };
        let renamed = own && self.names.contains_key(&num);
        let late = self.late.contains(&home);
        if !renamed && !late {
            return Ok(true);
        }
        let Some(id) = node_id(self.conn, num)? else {
            return Ok(false);
        };
        if own {
            let mut ask = self
                .conn
                .prepare_cached("SELECT name, stamp FROM nodes WHERE num = ?1")?;
            let row = ask.query_row([num], |row| Ok((row.get(0)?, row.get(1)?)));
            let (name, stamp): (String, String) = row?;
            if renamed && name != self.name(num)? {
                return Ok(false);
            }
            // With nothing read from its contents yet, there is nothing old.
            return Ok(!late || stamp.is_empty() || self.source.still(&id, None, &stamp)?);
        }
        let mut ask = self
            .conn
            .prepare_cached("SELECT part, stamp FROM texts WHERE place = ?1")?;
        let row = ask.query_row([place], |row| Ok((row.get(0)?, row.get(1)?)));
        let Some((part, stamp)): Option<(String, String)> = row.optional()? else {
            return Ok(false);
        };
        let owner = owner.as_ref().map_or("", NodeId::as_str);
        let thing = feed::thing(&id, &part, owner)?;
        // Of everything that is listed there is one stamp for all of it.
        let stamp = match part.starts_with('/') {
            true => feed::names_stamp(self.conn, num)?,
            false => stamp,
        };
        Ok(self.source.still(&id, Some(&thing), &stamp)?)
    }

    /// If there are few enough folders in which anything can be found, those, as
    /// a part of the question. It may name too many. What is found is checked
    /// all the same.
    fn few(&mut self) -> Result<Option<Expr>> {
        let map = self.sight.map();
        // Whatever can be found is below one of these.
        let starts: Vec<Num> = match self.sight.under() {
            Some(under) => under.iter().copied().collect(),
            None => {
                let only = self.sight.only().into_iter().flatten().copied();
                map.given(&self.viewer.user).chain(only).collect()
            }
        };
        if starts.len() + self.unsettled.len() > self.far.folders {
            return Ok(None);
        }
        let starts = starts.iter().chain(&self.unsettled);
        let mut next: Vec<(Num, bool)> = starts.map(|num| (*num, true)).collect();
        let mut sight = self.sight.everywhere();
        let (mut any, mut seen) = (Vec::new(), HashSet::new());
        let mut inside = self.conn.prepare_cached(
            "SELECT num FROM nodes WHERE parent = ?1 AND flags & 17 != 0 LIMIT ?2",
        )?;
        while let Some((num, first)) = next.pop() {
            if !seen.insert((num, first)) {
                continue;
            }
            if seen.len() > 4 * self.far.folders || any.len() > self.far.folders {
                return Ok(None);
            }
            let node = map.node(num);
            // Its own name is found by the node it is in, except for the first.
            if (first || node.is(DEEP)) && sight.opens(num) {
                any.push(Expr::Word(tags::of(num)));
            }
            if node.is(HOLDS) {
                any.push(Expr::Word(tags::inside(num)));
            }
            let most = 4 * self.far.folders as i64 + 1;
            let rows = inside.query_map((num, most), |row| row.get(0))?;
            for row in rows {
                next.push((row?, false));
            }
        }
        Ok(Some(Expr::Any(any)))
    }

    /// The places in one table that hold this and that can be found, by time.
    /// Says whether there may be more.
    pub fn walk(
        &mut self,
        table: Table,
        expr: &Expr,
        range: (Place, Place),
        down: bool,
        most: usize,
    ) -> Result<(Vec<Place>, bool)> {
        let mut out = Vec::new();
        let mut last = None;
        let mut sections = 0;
        let mut count = 0;
        let mut more = false;
        self.each(table, expr, range, down, |place, node| {
            // The sections of one text are next to each other and count once.
            sections = if node.1 && last == Some(node) {
                sections + 1
            } else {
                0
            };
            last = Some(node);
            if sections == 0 {
                if count == most {
                    more = true;
                    return Ok(false);
                }
                count += 1;
            }
            if sections < 8 {
                out.push(place);
            }
            Ok(true)
        })?;
        Ok((out, more))
    }

    /// Goes through everything that can be found, until told to stop.
    fn each(
        &mut self,
        table: Table,
        expr: &Expr,
        (low, high): (Place, Place),
        down: bool,
        mut each: impl FnMut(Place, (Num, bool)) -> Result<bool>,
    ) -> Result<()> {
        let mut all = self.always.clone();
        all.extend(self.few.clone());
        // With nothing but facts, those are the question.
        if *expr != Expr::All(vec![]) {
            all.push(expr.clone());
        }
        let Some(sql) = self.lower(&Expr::All(all))?.sql() else {
            return Ok(());
        };
        let (first, end) = self.range();
        let (low, high) = (low.max(first), high.min(end));
        if low > high {
            return Ok(());
        }
        let (name, order) = (table.name(), if down { "DESC" } else { "ASC" });
        let mut ask = self.conn.prepare_cached(&format!(
            "SELECT rowid FROM {name} WHERE {name} MATCH ?1 AND rowid BETWEEN ?2 AND ?3 ORDER BY rowid {order}"
        ))?;
        let mut rows = ask.query((sql, low, high))?;
        while let Some(row) = rows.next()? {
            let place: Place = row.get(0)?;
            let node = place::node(place);
            // Before anything is counted: what they cannot open, and what is not
            // true any more.
            if !self.sight.finds(node.0, node.1) || !self.is_true(place)? {
                continue;
            }
            if !self.is_in_time(place)? || self.is_unwanted(place)? {
                continue;
            }
            if !each(place, node)? {
                break;
            }
        }
        Ok(())
    }

    /// The same question, in words that are in the index as they are.
    ///
    /// Short starts of words are in there. For a longer one, the list of words
    /// says which there are, and SQLite can go through several words at once and
    /// stop when there is enough. If there are very many, it has to put them
    /// together itself, which takes time and finds the same.
    fn lower(&self, expr: &Expr) -> Result<Expr> {
        let each = |all: &[Expr]| all.iter().map(|one| self.lower(one)).collect::<Result<_>>();
        Ok(match expr {
            Expr::Any(all) => Expr::Any(each(all)?),
            Expr::All(all) => Expr::All(each(all)?),
            Expr::Word(word) if tags::is_word(word) => {
                let mut join = self
                    .conn
                    .prepare_cached("SELECT 1 FROM joins WHERE word = ?1")?;
                match join.exists([word])? {
                    true => Expr::Any(vec![expr.clone(), Expr::Word(tags::join(word))]),
                    false => expr.clone(),
                }
            }
            Expr::Start(start) => {
                let long = start.chars().count();
                let mut any = Vec::new();
                if long <= tags::SHORT && tags::is_word(start) || long == 1 {
                    any.push(Expr::Word(tags::start(start)));
                } else {
                    match self.starting(start)? {
                        Some(words) => any.extend(words.into_iter().map(Expr::Word)),
                        None => any.push(expr.clone()),
                    }
                }
                if tags::is_word(start) {
                    any.extend(self.joined(start, long)?);
                }
                Expr::Any(any)
            }
            Expr::Phrase(words, true) => {
                let (last, before) = match words.split_last() {
                    Some((last, before)) if last.chars().count() > tags::SHORT => (last, before),
                    _ => return Ok(expr.clone()),
                };
                let whole = |last: String| {
                    let words = before.iter().cloned().chain([last]).collect();
                    Expr::Phrase(words, false)
                };
                match self.starting(last)? {
                    Some(words) => Expr::Any(words.into_iter().map(whole).collect()),
                    None => expr.clone(),
                }
            }
            Expr::Word(_) | Expr::First(..) | Expr::Phrase(..) => expr.clone(),
        })
    }

    /// Every word or fact that starts with this. `None` if there are too many.
    fn starting(&self, start: &str) -> Result<Option<Vec<String>>> {
        let mut ask = self
            .conn
            .prepare_cached("SELECT word FROM words WHERE word >= ?1 AND word < ?2 LIMIT ?3")?;
        let after = format!("{start}\u{10ffff}");
        let rows = ask.query_map((start, after, MANY as i64 + 1), |row| row.get(0))?;
        let all: Vec<String> = rows.collect::<rusqlite::Result<_>>()?;
        Ok((all.len() <= MANY).then_some(all))
    }

    /// What was written together and starts with this. Only if its first part is
    /// shorter, because otherwise that part starts with it as well.
    fn joined(&self, start: &str, long: usize) -> Result<Vec<Expr>> {
        let mut ask = self.conn.prepare_cached(
            "SELECT word FROM joins WHERE word >= ?1 AND word < ?2 AND first < ?3 LIMIT ?4",
        )?;
        let after = format!("{start}\u{10ffff}");
        let rows = ask.query_map((start, after, long as i64, MANY as i64 + 1), |row| {
            row.get(0)
        })?;
        let all: Vec<String> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(match all.len() <= MANY {
            true => all
                .iter()
                .map(|join| Expr::Word(tags::join(join)))
                .collect(),
            false => vec![Expr::Start(tags::join(start))],
        })
    }

    /// A title that begins with the first of these words, or with its start.
    pub fn begins(&self, terms: &[Term]) -> Result<Expr> {
        let Some(first) = terms.first().and_then(|term| term.words.first()) else {
            return Ok(Expr::Any(vec![]));
        };
        if first.chars().count() <= tags::SHORT {
            return Ok(Expr::Word(tags::first(first)));
        }
        Ok(match self.starting(first)? {
            Some(all) => Expr::Any(
                all.into_iter()
                    .map(|word| Expr::First(word, false))
                    .collect(),
            ),
            None => Expr::First(first.clone(), true),
        })
    }

    /// The part of the index where something of the right time can be.
    fn range(&self) -> (Place, Place) {
        let to = self
            .to
            .map(|to| to.saturating_add(self.minutes_late * 60_000));
        place::range(self.from, to)
    }

    /// A place only says the minute, and may be a little late.
    fn is_in_time(&self, place: Place) -> Result<bool> {
        if self.from.is_none() && self.to.is_none() {
            return Ok(true);
        }
        let time = match self.load(place)? {
            Some(doc) => doc.time,
            None => return Ok(false),
        };
        Ok(self.from.is_none_or(|from| time >= from) && self.to.is_none_or(|to| time < to))
    }

    /// Whether something has a word in it that was left out, anywhere.
    fn is_unwanted(&self, place: Place) -> Result<bool> {
        let Some(not) = &self.not else {
            return Ok(false);
        };
        let mut ask = self.conn.prepare_cached(
            "SELECT min(o.place), max(o.place) FROM texts t
             JOIN texts o ON o.num = t.num AND o.part = t.part WHERE t.place = ?1",
        )?;
        let range: (Option<Place>, Option<Place>) =
            ask.query_row([place], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let (low, high) = (range.0.unwrap_or(place), range.1.unwrap_or(place));
        for table in ["names", "bodies"] {
            let mut ask = self.conn.prepare_cached(&format!(
                "SELECT 1 FROM {table} WHERE {table} MATCH ?1 AND rowid BETWEEN ?2 AND ?3 LIMIT 1"
            ))?;
            if ask.exists((not, low, high))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether there is anything with this that can be found.
    pub fn leads_somewhere(&mut self, expr: &Expr) -> Result<bool> {
        // Asked for one word after another. With many folders in each question,
        // looking those up would take longer than going through what has the word.
        let many = |few: &Expr| matches!(few, Expr::Any(all) if all.len() > SEVERAL);
        let few = self.few.take_if(|few| many(few));
        let leads = self.leads(expr);
        self.few = self.few.take().or(few);
        leads
    }

    fn leads(&mut self, expr: &Expr) -> Result<bool> {
        for table in [Table::Names, Table::Bodies] {
            let mut any = false;
            self.each(table, expr, ALL, true, |_, _| {
                any = true;
                Ok(false)
            })?;
            if any {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What is at a place.
    pub fn load(&self, place: Place) -> Result<Option<Doc>> {
        let (num, own) = place::node(place);
        let mut ask = self.conn.prepare_cached(
            "SELECT part, title, at, time, begins, text, tags, author, page, sheet
             FROM texts WHERE place = ?1",
        )?;
        let flags = self.sight.map().node(num).flags;
        let doc = ask.query_row([place], |row| {
            Ok(Doc {
                place,
                num,
                part: row.get(0)?,
                title: row.get(1)?,
                at: row.get(2)?,
                time: row.get(3)?,
                begins: row.get(4)?,
                text: row.get(5)?,
                flags,
                tags: row.get(6)?,
                author: row.get(7)?,
                sheet: Sheet {
                    number: row.get(8)?,
                    name: row.get(9)?,
                },
            })
        });
        if let (Some(doc), false) = (doc.optional()?, own) {
            return Ok(Some(doc));
        }
        // A node, with or without text of its own.
        let mut ask = self.conn.prepare_cached(
            "SELECT n.name, n.at, ifnull(n.at, n.changed), n.tags || ' ' || n.people, n.people,
               ifnull(t.begins, 0), ifnull(t.text, ''), ifnull(t.page, 0), ifnull(t.sheet, '')
             FROM nodes n LEFT JOIN texts t ON t.place = ?2 WHERE n.num = ?1",
        )?;
        let doc = ask.query_row((num, place), |row| {
            let people: String = row.get(4)?;
            let people = people
                .split(' ')
                .filter(|user| !user.is_empty())
                .map(tags::user);
            let mut tags: String = row.get(3)?;
            people.for_each(|user| tags = format!("{tags} {user}"));
            Ok(Doc {
                place,
                num,
                part: String::new(),
                title: row.get(0)?,
                at: row.get(1)?,
                time: row.get(2)?,
                begins: row.get(5)?,
                text: row.get(6)?,
                flags,
                tags,
                author: String::new(),
                sheet: Sheet {
                    number: row.get(7)?,
                    name: row.get(8)?,
                },
            })
        });
        Ok(doc.optional()?)
    }

    /// The first so many results, best first.
    fn list(&mut self, terms: &mut [Term], whom: &Whom, count: usize) -> Result<Vec<Scored>> {
        let (places, capped) = self.newest(terms, whom)?;
        let mut out = self.order(places, terms, whom)?;
        let mut seen: HashSet<(Num, String)> = keys(&out).collect();
        if !capped {
            if out.len() < self.far.enough && !terms.is_empty() {
                let more = self.guessed(terms, whom, &seen)?;
                out.extend(more);
            }
            return Ok(out);
        }
        // Somebody went on past the ones that were put in order. The rest follows
        // by time.
        if out.len() < count {
            let mut rest = BTreeSet::new();
            for table in [Table::Names, Table::Bodies] {
                let expr = required(terms, table);
                // Enough of both, because they are the same things in part.
                let (places, _) = self.walk(table, &expr, ALL, true, usize::MAX)?;
                rest.extend(places);
            }
            for place in rest.into_iter().rev() {
                if out.len() == count {
                    break;
                }
                let Some(doc) = self.load(place)? else {
                    continue;
                };
                if seen.insert((doc.num, doc.part.clone())) {
                    let score = f64::NEG_INFINITY;
                    out.push(Scored { doc, score });
                }
            }
        }
        Ok(out)
    }

    /// The places that are worth putting in order: the newest, whatever is called
    /// just this, and what this person uses.
    fn newest(&mut self, terms: &[Term], whom: &Whom) -> Result<(BTreeSet<Place>, bool)> {
        let mut out = BTreeSet::new();
        let mut capped = false;
        let next = place::first(minute(whom.now).saturating_add(1), 0, true);
        for table in [Table::Names, Table::Bodies] {
            let expr = required(terms, table);
            let (past, more) = self.walk(table, &expr, (0, next - 1), true, self.far.newest)?;
            let (later, even) =
                self.walk(table, &expr, (next, i64::MAX), false, self.far.to_come)?;
            capped |= more || even;
            out.extend(past);
            out.extend(later);
        }
        if capped && !whom.whole.is_empty() {
            let whole = Expr::Word(format!("={}", whom.whole));
            for expr in [whole, self.begins(terms)?] {
                let expr = Expr::All(vec![expr, required(terms, Table::Names)]);
                out.extend(
                    self.walk(Table::Names, &expr, ALL, true, self.far.to_come)?
                        .0,
                );
            }
        }
        if capped {
            for place in self.used_places(USED)? {
                let own = place::node(place).1;
                let (low, high) = (place, place + if own { place::SLOTS - 1 } else { 0 });
                for (table, high) in [(Table::Names, low), (Table::Bodies, high)] {
                    let expr = required(terms, table);
                    out.extend(self.walk(table, &expr, (low, high), true, 1)?.0);
                }
            }
        }
        Ok((out, capped))
    }

    /// Where the things are that this person uses most.
    pub fn used_places(&self, count: usize) -> Result<Vec<Place>> {
        let mut out = Vec::new();
        for (num, part) in self.uses.most(count) {
            let sql = match part.is_empty() {
                true => "SELECT place FROM nodes WHERE num = ?1 AND ?2 = ''",
                false => "SELECT place FROM texts WHERE num = ?1 AND part = ?2",
            };
            let mut ask = self.conn.prepare_cached(sql)?;
            let place: Option<Place> = ask.query_row((num, part), |row| row.get(0)).optional()?;
            out.extend(place.filter(|place| *place != 0));
        }
        Ok(out)
    }

    /// Where the nodes are that this person was at lately, the last one first.
    pub fn last_places(&self, count: usize) -> Result<Vec<Place>> {
        let mut out = Vec::new();
        for num in self.uses.lately(count) {
            let sql = "SELECT place FROM nodes WHERE num = ?1";
            let mut ask = self.conn.prepare_cached(sql)?;
            let place: Option<Place> = ask.query_row([num], |row| row.get(0)).optional()?;
            out.extend(place.filter(|place| *place != 0));
        }
        Ok(out)
    }

    /// Puts things in order. Of the sections of one text only the best is kept.
    fn order(
        &self,
        places: impl IntoIterator<Item = Place>,
        terms: &[Term],
        whom: &Whom,
    ) -> Result<Vec<Scored>> {
        let mut best: HashMap<(Num, String), Scored> = HashMap::new();
        for place in places {
            let Some(doc) = self.load(place)? else {
                continue;
            };
            let used = self.uses.score(doc.num, &doc.part);
            let beside = match doc.part.is_empty() {
                true => 0.0,
                false => self.uses.score(doc.num, ""),
            };
            // With only facts, a time or a place, what is closest to now comes
            // first, and not what somebody opens most.
            let score = match terms.is_empty() {
                true => -((whom.now - doc.time).abs() as f64),
                false => score(terms, &doc, whom, used, beside),
            };
            let key = (doc.num, doc.part.clone());
            let new = Scored { doc, score };
            match best.get(&key) {
                Some(old) if (old.score, -old.doc.place) >= (score, -place) => {}
                _ => drop(best.insert(key, new)),
            }
        }
        let mut out: Vec<Scored> = best.into_values().collect();
        Scored::sort(&mut out);
        Ok(out)
    }

    /// There was next to nothing for what was typed. So perhaps it was mistyped,
    /// or one word too many.
    fn guessed(
        &mut self,
        terms: &mut [Term],
        whom: &Whom,
        seen: &HashSet<(Num, String)>,
    ) -> Result<Vec<Scored>> {
        guess::guess(self, terms)?;
        let most = self.far.guesses;
        let needed: Vec<usize> = (0..terms.len()).filter(|at| !terms[*at].soft).collect();
        let mut places = BTreeSet::new();
        for table in [Table::Names, Table::Bodies] {
            let expr = guess::without(terms, None, table);
            places.extend(self.walk(table, &expr, ALL, true, most)?.0);
        }
        let mut found = self.order(places.iter().copied(), terms, whom)?;
        // With a word left out, only if there is nothing else at all. Next to
        // something that fits, those would be in the way.
        if found.is_empty() && seen.is_empty() && needed.len() > 1 {
            for left_out in needed {
                for table in [Table::Names, Table::Bodies] {
                    let expr = guess::without(terms, Some(left_out), table);
                    places.extend(self.walk(table, &expr, ALL, true, most)?.0);
                }
            }
            found = self.order(places, terms, whom)?;
        }
        found.retain(|one| !seen.contains(&(one.doc.num, one.doc.part.clone())));
        Ok(found)
    }
}

/// Every time there is.
pub(crate) const ALL: (Place, Place) = (0, i64::MAX);

fn keys(all: &[Scored]) -> impl Iterator<Item = (Num, String)> {
    all.iter().map(|one| (one.doc.num, one.doc.part.clone()))
}

/// Every term that something has to have.
fn required(terms: &[Term], table: Table) -> Expr {
    let all = terms.iter().filter(|term| !term.soft);
    Expr::All(all.map(|term| term.expr(table)).collect())
}

/// A result as it is shown.
fn found(terms: &[Term], id: NodeId, doc: Doc) -> Result<Found> {
    let shown = show::piece(terms, &doc.text);
    let sheet = shown.first.map(|at| doc.sheet.at(&doc.text, at));
    let page = sheet.filter(|sheet| sheet.number > 0);
    let at: Ref = format!("node:{id}{}", doc.part)
        .parse()
        .map_err(|_| Fault::Damaged)?;
    Ok(Found {
        r#ref: at,
        title_marks: show::title(terms, &doc.title),
        at: (!doc.text.is_empty()).then_some((doc.begins as u64) + shown.before as u64),
        title: doc.title,
        text: shown.text,
        marks: shown.marks,
        when: doc.at,
        author: doc.author,
        page: page.map(|sheet| (sheet.number, sheet.name)),
    })
}
