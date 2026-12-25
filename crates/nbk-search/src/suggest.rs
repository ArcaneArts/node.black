//! Names, while somebody is typing one: for links in notes, the path bar, the
//! command bar, and whatever asks for a person or a folder.

use crate::Index;
use crate::ask::{Around, Table, Term, read};
use crate::db::Result;
use crate::expr::Expr;
use crate::feed::node_id;
use crate::find::{ALL, Far, Look, Scored};
use crate::map::{DEEP, HOLDS, Sight};
use crate::place;
use crate::rank::{Doc, Whom, score};
use crate::sections::Sheet;
use crate::show;
use crate::source::{Person, Source, Viewer};
use crate::words::{Words, tidy};
use nbk_core::{NodeId, Ref, Time};
use std::collections::{BTreeSet, HashSet};

/// What to suggest names for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Suggest {
    /// What was typed so far. With nothing, it is what they used last. With
    /// `projects/ap` it is something in a folder with that name.
    pub text: String,
    /// Only what is somewhere below this node.
    pub under: Option<NodeId>,
    /// Only this kind of node.
    pub kind: Option<String>,
    /// Only one of these kinds.
    pub kinds: Option<Vec<String>>,
    /// Only what others can be put in.
    pub folders: bool,
    /// Whether nodes are suggested.
    pub nodes: bool,
    /// Whether people are suggested.
    pub people: bool,
    /// How many at most. 8 is what fits in a menu.
    pub limit: usize,
}

/// A name that fits.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    /// The node, or the record in it. For a person, their folder.
    pub r#ref: Ref,
    /// Its name.
    pub name: String,
    /// The kind of node. Empty for a person.
    pub kind: String,
    /// Whether this is a person or an avatar.
    pub person: bool,
    /// Where in the name the letters are that were typed, as in
    /// [`Found::marks`](crate::Found::marks).
    pub marks: Vec<(usize, usize)>,
}

/// How many of the newest names are looked at.
const NEWEST: usize = 120;

impl Index {
    /// The best few names for what was typed so far.
    pub fn suggest(
        &self,
        source: &dyn Source,
        viewer: &Viewer,
        ask: &Suggest,
    ) -> nbk_core::Result<Vec<Suggestion>> {
        self.follow(source)?;
        let people = source.people()?;
        let map = self.map();
        let done = self.db().read(|conn| {
            let sight = Sight::new(&map, viewer, None, None);
            let look = Look::new(self, conn, source, sight, viewer, Far::default())?;
            names(look, source, viewer, ask, &people)
        });
        self.noticed(done)
    }
}

fn names(
    mut look: Look<'_, '_>,
    source: &dyn Source,
    viewer: &Viewer,
    ask: &Suggest,
    people: &[Person],
) -> Result<Vec<Suggestion>> {
    let limit = ask.limit.clamp(1, 50);
    if let Some(under) = &ask.under {
        match look.num(under)? {
            Some(num) => look.go_under(HashSet::from([num])),
            None => return Ok(vec![]),
        }
    }
    if let Some(kind) = &ask.kind {
        look.only_kinds(|id| id == kind);
    }
    if let Some(kinds) = &ask.kinds {
        look.only_kinds(|id| kinds.iter().any(|kind| id == kind));
    }
    let text = tidy(&ask.text);
    let mut parts: Vec<&str> = text.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let above: Vec<Words> = parts
        .into_iter()
        .map(Words::of)
        .filter(|w| !w.is_empty())
        .collect();
    let around = Around {
        people: &[],
        now: viewer.now,
        ahead: 0,
    };
    // Every word counts as text here, and nothing as a fact.
    let plain: String = name
        .chars()
        .map(|c| if ":\"-".contains(c) { ' ' } else { c })
        .collect();
    let terms = read(&plain, &around).terms;
    let whom = Whom {
        now: viewer.now,
        whole: terms.iter().map(|term| term.joined.as_str()).collect(),
    };
    let mut all: Vec<(f64, Time, Suggestion)> = Vec::new();
    if ask.people {
        all.extend(persons(&look, people, &terms, &whom)?);
    }
    if ask.nodes {
        for one in nodes(&mut look, ask, &terms, &whom, &above, limit)? {
            let Some(id) = node_id(look.conn(), one.doc.num)? else {
                continue;
            };
            // The folder of a person is shown as that person.
            let is_person = ask.people && people.iter().any(|person| person.id == id);
            if is_person && one.doc.part.is_empty() {
                continue;
            }
            if !source.opens(viewer, &id)? {
                continue;
            }
            let kind = look.sight().map().node(one.doc.num).kind;
            let kind = look.sight().map().kinds.name(kind).to_owned();
            let suggestion = Suggestion {
                r#ref: id.into(),
                marks: show::title(&terms, &one.doc.title),
                name: one.doc.title,
                kind,
                person: false,
            };
            all.push((one.score, one.doc.time, suggestion));
        }
    }
    all.sort_by(|a, b| {
        let best = b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1));
        best.then_with(|| a.2.r#ref.cmp(&b.2.r#ref))
    });
    all.truncate(limit);
    Ok(all.into_iter().map(|(.., it)| it).collect())
}

/// Nodes by name, more than will be shown.
fn nodes(
    look: &mut Look<'_, '_>,
    ask: &Suggest,
    terms: &[Term],
    whom: &Whom,
    above: &[Words],
    limit: usize,
) -> Result<Vec<Scored>> {
    look.only_few()?;
    let mut places = BTreeSet::new();
    if terms.is_empty() {
        if above.is_empty() {
            // Many of them may be closed to this person by now, or in the trash.
            places.extend(look.last_places(80 + 4 * limit)?);
        } else {
            // `projects/` is everything in there.
            let last = above
                .last()
                .map(|words| words.iter().map(str::to_owned).collect::<Vec<_>>());
            return inside(look, ask, last.unwrap_or_default(), whom, above, limit);
        }
    } else {
        let whole = Expr::Word(format!("={}", whom.whole));
        let single = Expr::All(
            terms
                .iter()
                .filter(|t| !t.soft)
                .map(|t| t.expr(Table::Names))
                .collect(),
        );
        // One letter is the start of too many words. The start of a name will do.
        let short = terms.len() == 1 && whom.whole.chars().count() == 1;
        let starts = look.begins(terms)?;
        let fits = if short { starts.clone() } else { single };
        let mut asks = vec![
            (whole, limit),
            (Expr::All(vec![starts, fits.clone()]), NEWEST),
        ];
        if !short {
            asks.push((fits.clone(), NEWEST));
        }
        for (expr, most) in asks {
            places.extend(look.walk(Table::Names, &expr, ALL, true, most)?.0);
        }
        for place in look.used_places(80)? {
            places.extend(look.walk(Table::Names, &fits, (place, place), true, 1)?.0);
        }
    }
    pick(look, ask, places, terms, whom, above, limit)
}

/// Everything in a folder with a name, for when nothing of the name in it was
/// typed yet.
fn inside(
    look: &mut Look<'_, '_>,
    ask: &Suggest,
    folder: Vec<String>,
    whom: &Whom,
    above: &[Words],
    limit: usize,
) -> Result<Vec<Scored>> {
    let words = folder.into_iter().map(|word| match word.chars().count() {
        1 => Expr::Word(word),
        _ => Expr::Start(word),
    });
    let folders = look
        .walk(Table::Names, &Expr::All(words.collect()), ALL, true, NEWEST)?
        .0;
    let mut any = Vec::new();
    for place in folders {
        let (num, own) = place::node(place);
        if own && look.sight().map().node(num).flags & HOLDS != 0 {
            any.push(Expr::Word(crate::tags::inside(num)));
        }
    }
    let places = look
        .walk(Table::Names, &Expr::Any(any), ALL, true, NEWEST)?
        .0;
    pick(
        look,
        ask,
        places.into_iter().collect(),
        &[],
        whom,
        above,
        limit,
    )
}

fn pick(
    look: &mut Look<'_, '_>,
    ask: &Suggest,
    places: BTreeSet<place::Place>,
    terms: &[Term],
    whom: &Whom,
    above: &[Words],
    limit: usize,
) -> Result<Vec<Scored>> {
    let mut out = Vec::new();
    for place in places {
        let (num, own) = place::node(place);
        let flags = look.sight().map().node(num).flags;
        // Names of nodes, and not titles of what is in them.
        if !own
            || !look.sight().finds(num, true)
            || !look.is_true(place)?
            || (ask.folders && flags & HOLDS == 0)
        {
            continue;
        }
        let map = look.sight().map();
        let its = map.kinds.name(map.node(num).kind);
        let is_other = ask.kind.as_ref().is_some_and(|kind| its != kind);
        let is_none = |kinds: &Vec<String>| kinds.iter().all(|kind| its != kind);
        if is_other || ask.kinds.as_ref().is_some_and(is_none) {
            continue;
        }
        if !look.is_below(num, above)? {
            continue;
        }
        let Some(mut doc) = look.load(place)? else {
            continue;
        };
        doc.text = String::new();
        // With nothing typed, it is when they were there that counts.
        if terms.is_empty() && above.is_empty() {
            let score = look.uses().last(num).unwrap_or_default() as f64;
            out.push(Scored { doc, score });
            continue;
        }
        let used = look.uses().score(num, "");
        let mut score = score(terms, &doc, whom, used, 0.0);
        // What they used counts for more here than in a search.
        score += 4.0 * (1.0 - 0.7_f64.powf(used));
        if flags & (HOLDS | DEEP) != 0 {
            score += 0.6;
        }
        out.push(Scored { doc, score });
    }
    Scored::sort(&mut out);
    out.truncate(4 * limit);
    Ok(out)
}

/// People by name.
fn persons(
    look: &Look<'_, '_>,
    people: &[Person],
    terms: &[Term],
    whom: &Whom,
) -> Result<Vec<(f64, Time, Suggestion)>> {
    let mut out = Vec::new();
    for person in people.iter().filter(|person| !person.off) {
        let (name, handle) = (tidy(&person.name), tidy(&person.handle));
        let by = [Words::of(&name), Words::of(&handle)];
        let fits = |term: &Term| {
            let is = |words: &Words| words.iter().any(|word| word.starts_with(&term.joined));
            is(&by[0]) || is(&by[1])
        };
        let num = look.num(&person.id)?;
        let used = num.map_or(0.0, |num| look.uses().score(num, ""));
        let last = num.and_then(|num| look.uses().last(num));
        let shown = if terms.is_empty() {
            last.is_some()
        } else {
            terms.iter().all(fits)
        };
        if !shown {
            continue;
        }
        let doc = Doc {
            place: 0,
            num: num.unwrap_or(0),
            part: String::new(),
            title: name.clone(),
            at: None,
            time: 0,
            begins: 0,
            text: String::new(),
            flags: 0,
            tags: String::new(),
            author: String::new(),
            sheet: Sheet::default(),
        };
        let mut score = score(terms, &doc, whom, used, 0.0) + 4.0 * (1.0 - 0.7_f64.powf(used));
        // Somebody's name is short, and rarely typed for anything else.
        score += 3.0;
        if terms.is_empty() {
            score = last.unwrap_or_default() as f64;
        }
        out.push((
            score,
            0,
            Suggestion {
                r#ref: person.id.clone().into(),
                marks: show::title(terms, &name),
                name,
                kind: String::new(),
                person: true,
            },
        ));
    }
    Ok(out)
}
