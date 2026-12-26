//! Taking changes back, and leaving alone what somebody else changed since.

use crate::bag::Bag;
use crate::drivers::Work;
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, stored};
use nbk_core::*;
use nbk_driver::{Activity, Change, Fields, Outcome, Record, Value};
use nbk_store::{Base, By, Changed, Did, Edit, To, Was};
use std::collections::{BTreeMap, BTreeSet};

/// The most changes that are taken back at once.
const MOST: usize = 100_000;
/// How often to look again when something arrives in a folder at the same time.
const TRIES: usize = 20;

/// Stands between a request and the part of an undo that was saved for it. No
/// request has one in it.
const PART: char = '\u{1f}';

/// What a record becomes if some revisions had not happened. `history` is
/// everything that happened to it, newest first, and `now` is what it is.
///
/// Whatever somebody else did afterwards stays. If that is in the way, the
/// answer has the one that is, and nothing changes: half of an undo would leave
/// something nobody ever wrote.
///
/// `counts` are fields that the driver sets by itself with every change. They
/// are nobody's work, so they are never in the way, and stay as they are now.
pub(crate) fn without<'a>(
    now: Option<&Fields>,
    history: &'a [Was],
    back: &BTreeSet<Rev>,
    counts: &BTreeSet<&str>,
) -> std::result::Result<Option<Fields>, &'a Was> {
    let counts = |field: &str| counts.contains(field);
    let mut state = now.cloned();
    // What others changed after the point we have come to.
    let mut others: BTreeMap<&str, &Was> = BTreeMap::new();
    let mut anybody: Option<&Was> = None;
    // Set once somebody else added or removed the record. What came before that
    // was another life of it.
    let mut other_life: Option<&Was> = None;
    for was in history {
        let mut real = was.before.keys().filter(|f| !counts(f)).peekable();
        // Something that only kept count did nothing to the record. So it is in
        // nobody's way, and there is nothing to take back.
        if was.did == Did::Changed && real.peek().is_none() && !was.before.is_empty() {
            continue;
        }
        if !back.contains(&was.rev) {
            for field in real {
                others.entry(field).or_insert(was);
            }
            anybody = anybody.or(Some(was));
            if was.did != Did::Changed {
                other_life = other_life.or(Some(was));
            }
            continue;
        }
        if let Some(other) = other_life {
            return Err(other);
        }
        match was.did {
            Did::Added => match anybody {
                Some(other) => return Err(other),
                None => state = None,
            },
            Did::Removed => match anybody {
                Some(other) => return Err(other),
                None => state = Some(was.before.clone()),
            },
            Did::Changed => {
                let Some(state) = &mut state else { continue };
                for (field, value) in was.before.iter().filter(|(field, _)| !counts(field)) {
                    if let Some(other) = others.get(field.as_str()) {
                        return Err(other);
                    }
                    if value.is_null() {
                        state.remove(field);
                    } else {
                        state.insert(field.clone(), value.clone());
                    }
                }
            }
        }
    }
    Ok(state)
}

/// What has been taken back so far, and what was left.
#[derive(Default)]
struct Undoing {
    done: Vec<i64>,
    by: Vec<i64>,
    skipped: Vec<Skipped>,
    /// Nodes that went to the trash, or would.
    unmade: BTreeSet<String>,
}

impl Inner {
    pub fn undo(&self, me: &Me, by: &By, ask: &op::Undo, work: &Work) -> Result<Undone> {
        let mut numbers: BTreeSet<i64> = ask.changes.iter().copied().collect();
        for request in &ask.requests {
            // Only their own. IDs of others start with who they are.
            let found = self.storage.changed_by_request(&me.request(request));
            numbers.extend(found.map_err(|e| self.wrong(e))?);
        }
        if numbers.len() > MOST {
            return Err(Error::bad_input("changes", "are too many at once"));
        }
        let mut all = Vec::new();
        for number in numbers {
            let found = self.storage.change(number);
            all.extend(found.map_err(|e| self.wrong(e))?);
        }
        self.take_back(me, by, all, ask.preview, work)
    }

    pub fn undo_since(&self, me: &Me, by: &By, ask: &op::UndoSince, work: &Work) -> Result<Undone> {
        let under = self.under(me, ask.under.as_ref())?;
        let user = match &ask.user {
            Some(user) => self.anybody(user)?.id.clone(),
            None => me.id().clone(),
        };
        let through = ask.through.as_deref();
        let all = self
            .storage
            .changes_by(user.as_str(), through, ask.since, MOST + 1);
        let mut all = all.map_err(|e| self.wrong(e))?;
        if all.len() > MOST {
            // Taking back only the last of them would look like all of it.
            let why = "is too long ago, there are too many changes since then";
            return Err(Error::bad_input("since", why));
        }
        if let Some(under) = under {
            let mut inside: BTreeMap<String, bool> = BTreeMap::new();
            for node in all.iter().map(|changed| &changed.node) {
                if !inside.contains_key(node) {
                    let place = self.place(&stored::id(node)?);
                    let is_in = place.is_ok_and(|(place, _)| place.is_in(&under));
                    inside.insert(node.clone(), is_in);
                }
            }
            all.retain(|changed| inside.get(&changed.node) == Some(&true));
        }
        self.take_back(me, by, all, ask.preview, work)
    }

    /// Takes changes back, node by node. Each node is done or left as a whole
    /// step, and what is left is listed.
    fn take_back(
        &self,
        me: &Me,
        by: &By,
        mut all: Vec<Changed>,
        preview: bool,
        work: &Work,
    ) -> Result<Undone> {
        if me.only_looks() {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        let mut undoing = Undoing::default();
        // Somebody who was removed comes back as a whole, or not at all.
        for user in self.removed_by(&all)? {
            let by = part_of(by, user.as_str(), "user");
            let back = self.bring_back(me, &by, &user, preview)?;
            let theirs =
                |n: &i64| back.done.contains(n) || back.skipped.iter().any(|s| s.change == *n);
            all.retain(|changed| !theirs(&changed.number));
            undoing.done.extend(back.done);
            undoing.by.extend(back.by);
            undoing.skipped.extend(back.skipped);
        }
        // If this is sent again, what it did the first time is not something to
        // take back.
        let own = match &by.request {
            Some(request) => self.storage.changed_by_request(request),
            None => Ok(vec![]),
        };
        let own: BTreeSet<i64> = own.map_err(|e| self.wrong(e))?.into_iter().collect();
        let all = all
            .into_iter()
            .filter(|changed| self.concerns(me, changed) && !own.contains(&changed.number));
        let mut nodes: BTreeMap<String, Vec<Changed>> = BTreeMap::new();
        for changed in all {
            nodes.entry(changed.node.clone()).or_default().push(changed);
        }
        // What was done last goes first: a file is moved back before the folder
        // that was made for it goes.
        let mut nodes: Vec<_> = nodes.into_iter().collect();
        for (_, changes) in &mut nodes {
            changes.sort_by_key(|changed| std::cmp::Reverse(changed.number));
        }
        nodes.sort_by_key(|(_, changes)| std::cmp::Reverse(changes[0].number));
        for (node, changes) in nodes {
            self.take_back_in(me, by, &node, changes, preview, &mut undoing, work)?;
        }
        if !preview {
            self.rest_in_trash();
        }
        undoing.done.sort_unstable();
        Ok(Undone {
            changes: undoing.done,
            by: undoing.by,
            skipped: undoing.skipped,
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "it is one step of the loop above"
    )]
    fn take_back_in(
        &self,
        me: &Me,
        by: &By,
        node: &str,
        changes: Vec<Changed>,
        preview: bool,
        undoing: &mut Undoing,
        work: &Work,
    ) -> Result<()> {
        let id = stored::id(node)?;
        // Numbers of changes are easy to guess. So where they cannot look, only
        // what they did themselves is mentioned.
        let own = me.by(None);
        let is_mine = |changed: &&Changed| {
            let through = !me.is_small() || changed.by.through == own.through;
            changed.by.user == own.user && through
        };
        let mine: Vec<_> = changes.iter().filter(is_mine).cloned().collect();
        let gone = |changed: &Changed| skipped(changed, "Something that is gone", Skip::Gone);
        let (place, entry) = match self.place(&id) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => {
                undoing.skipped.extend(mine.iter().map(gone));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let level = me.level(&place);
        if level.is_none() {
            // Not even its name.
            let closed = |changed: &Changed| skipped(changed, "Something closed", Skip::NoAccess);
            undoing.skipped.extend(mine.iter().map(closed));
            return Ok(());
        }
        if !me.sees(&place) {
            undoing.skipped.extend(mine.iter().map(gone));
            return Ok(());
        }
        // Neither is what happened before it came where they can.
        let since = self.known_since(me, &place)?;
        let changes: Vec<_> = changes
            .into_iter()
            .filter(|changed| changed.number > since || mine.contains(changed))
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        let name = entry.name.clone();
        let at = Found {
            place,
            entry,
            part: None,
            level,
        };
        // Each aspect of a node is taken back by itself.
        let mut aspects: BTreeMap<String, Vec<Changed>> = BTreeMap::new();
        for changed in changes {
            aspects.entry(aspect(&changed)).or_default().push(changed);
        }
        // Making it goes last. If it was made by this, it goes to the trash, and
        // nothing else about it matters.
        if let Some(made) = aspects.remove("made") {
            let theirs: BTreeSet<i64> = aspects.values().flatten().map(|c| c.number).collect();
            let by = part_of(by, node, "made");
            if let Some(change) = self.taken_back_before(&by, node, preview)? {
                undoing.unmade.insert(node.to_owned());
                undoing
                    .done
                    .extend(made.iter().map(|c| c.number).chain(theirs));
                undoing.by.extend(change);
                return Ok(());
            }
            return self.unmake(me, &by, &at, &made[0], &theirs, preview, undoing);
        }
        for (aspect, changes) in aspects {
            let by = &part_of(by, node, &aspect);
            let result = match self.taken_back_before(by, node, preview)? {
                Some(change) => Ok(Ok(change)),
                None => match aspect.as_str() {
                    "inside" => self.records_back(me, by, &at, &changes, preview, work),
                    "contents" => self.contents_back(me, by, &at, &changes, preview, work),
                    _ => self.edit_back(me, by, &at, &changes, preview),
                },
            };
            match result? {
                Ok(change) => {
                    undoing.done.extend(changes.iter().map(|c| c.number));
                    undoing.by.extend(change);
                }
                Err(why) => {
                    let skip = |changed: &Changed| skipped(changed, &name, why.clone());
                    undoing.skipped.extend(changes.iter().map(skip));
                }
            }
        }
        Ok(())
    }

    /// Puts something in the trash that these changes had made, unless somebody
    /// else has worked on it since.
    #[allow(
        clippy::too_many_arguments,
        reason = "it is one step of the loop above"
    )]
    fn unmake(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        made: &Changed,
        theirs: &BTreeSet<i64>,
        preview: bool,
        undoing: &mut Undoing,
    ) -> Result<()> {
        // So that nobody adds to it between looking and throwing it away.
        let _alone = self.alone();
        let (_, at) = &match self.again(me, &at.place.id, Level::Read) {
            Err(Error::NoAccess { .. }) => {
                let closed = skipped(made, "Something closed", Skip::NoAccess);
                undoing.skipped.push(closed);
                return Ok(());
            }
            again => again?,
        };
        let name = &at.entry.name;
        if at.level < Some(Level::Write) || at.place.is_fixed() {
            undoing.skipped.push(skipped(made, name, Skip::NoAccess));
            return Ok(());
        }
        // Whoever it was. An AI on somebody's account has the same name on it as
        // they do, and what they did themselves is not to go with it.
        let others =
            |changed: &Changed| !theirs.contains(&changed.number) && changed.only_for.is_none();
        if let Some(other) = self.last_after(&at.entry.id, made.number, others)? {
            let why = self.changed_since(&other.by);
            undoing.skipped.push(skipped(made, name, why));
            return Ok(());
        }
        if at.place.holds_nodes {
            // What was made in it by the same changes went before it.
            let mut after: Option<String> = None;
            loop {
                let inside = self.storage.children(&at.entry.id, after.as_deref(), 500);
                let inside = inside.map_err(|e| self.wrong(e))?;
                let mut others = inside.iter().filter(|e| !undoing.unmade.contains(&e.id));
                if let Some(other) = others.next() {
                    let why = self.changed_since(&other.changed_by);
                    undoing.skipped.push(skipped(made, name, why));
                    return Ok(());
                }
                let Some(last) = inside.last() else { break };
                after = Some(last.name.clone());
            }
        }
        undoing.unmade.insert(at.entry.id.clone());
        undoing.done.push(made.number);
        undoing.done.extend(theirs);
        if !preview && at.place.trashed.is_none() {
            let rev = at.entry.rev;
            let change = self.edit_told(&at.place, by, rev, To::Trashed(true), vec![])?;
            undoing.by.extend(change.change);
        }
        Ok(())
    }

    /// The last change of a node that came after another one and is like this, or
    /// `None`. However many there were in between.
    fn last_after(
        &self,
        node: &str,
        number: i64,
        like: impl Fn(&Changed) -> bool,
    ) -> Result<Option<Changed>> {
        let mut before = None;
        loop {
            let page = self.storage.changes_of(node, before, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(None);
            };
            before = Some(last.number);
            let done = last.number <= number;
            let mut later = page.into_iter().filter(|changed| changed.number > number);
            if let Some(found) = later.find(&like) {
                return Ok(Some(found));
            }
            if done {
                return Ok(None);
            }
        }
    }

    /// Whether somebody may have less at a node than when a change was made: a share
    /// of theirs on the way up was changed or ran out, or something up there was
    /// limited or went somewhere else.
    fn lost_since(&self, me: &Me, place: &Place, number: i64, then: Time) -> Result<bool> {
        let them = me.id().as_str();
        for up in place.up() {
            let share = up.shares.get(me.id());
            let end = share.and_then(|share| share.until);
            if end.is_some_and(|end| end > then && end <= me.now) {
                return Ok(true);
            }
            let less = |changed: &Changed| match &*changed.what {
                "share" => changed.was.get("user").and_then(Value::as_str) == Some(them),
                "limited" => true,
                "place" => up.id != place.id,
                _ => false,
            };
            if self.last_after(up.id.as_str(), number, less)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether this very request took back a part of a node before, with the
    /// number of the change that did it.
    fn taken_back_before(&self, by: &By, node: &str, preview: bool) -> Result<Option<Option<i64>>> {
        let Some(request) = by.request.as_ref().filter(|_| !preview) else {
            return Ok(None);
        };
        let before = self.storage.answered(node, request);
        let before = before.map_err(|e| self.wrong(e))?;
        Ok(before.map(|saved| saved.change))
    }

    fn changed_since(&self, by: &By) -> Skip {
        Skip::ChangedSince {
            who: self.who(by),
            at: by.at,
        }
    }

    /// Tries until nobody else saves something in the same node at that moment.
    /// What they change does not have to be anything that is taken back.
    fn again_if_late<T>(
        &self,
        at: &Found,
        queue: bool,
        mut attempt: impl FnMut() -> Result<Option<T>>,
    ) -> Result<T> {
        let mut turn = None;
        for _ in 0..TRIES {
            if let Some(done) = attempt()? {
                return Ok(done);
            }
            // From now on one after the other, as for actions.
            if queue && turn.is_none() {
                turn = self.turn_for(&at.place.id, self.patience);
            }
        }
        Err(Error::Unavailable {
            what: "a node that is busy".into(),
        })
    }

    /// Puts records back, if the driver says that it can be.
    fn records_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: &[Changed],
        preview: bool,
        work: &Work,
    ) -> Result<std::result::Result<Option<i64>, Skip>> {
        // With a folder of its own, each try waits for its turn by itself.
        let in_folder = changes.iter().any(|c| c.undo == nbk_driver::Undo::Driver);
        let queue = !in_folder && !self.is_own(&at.entry.kind);
        self.again_if_late(at, queue, || {
            self.try_records_back(me, by, at, changes, preview, work)
        })
    }

    /// The same, or `None` if something was saved in the node in the meantime.
    fn try_records_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: &[Changed],
        preview: bool,
        work: &Work,
    ) -> Result<Option<std::result::Result<Option<i64>, Skip>>> {
        let personal = changes.iter().all(|changed| changed.only_for.is_some());
        let in_folder = changes.iter().any(|c| c.undo == nbk_driver::Undo::Driver);
        for changed in changes {
            if changed.undo == nbk_driver::Undo::Never {
                return Ok(Some(Err(Skip::CannotBeUndone)));
            }
        }
        // As much as the change itself. A driver that lets only an Admin use an
        // action may guard what it does nowhere else.
        let needs = changes.iter().filter_map(|changed| changed.needs).max();
        if at.level < needs {
            return Ok(Some(Err(Skip::NoAccess)));
        }
        let back: BTreeSet<Rev> = changes.iter().map(|changed| changed.after).collect();
        let mut records = BTreeSet::new();
        for rev in &back {
            let touched = self.storage.changed_in(&at.entry.id, *rev);
            let touched = touched.map_err(|e| self.wrong(e))?;
            records.extend(touched.into_iter().map(|(kind, id, _)| (kind, id)));
        }
        let node = at.entry.id.as_str();
        let mut puts = Vec::new();
        let mut base = None;
        let mut gone = Vec::new();
        let said = records.iter().any(|(kind, _)| crate::talks::is_ours(kind));
        // Which fields only keep count. A kind that nobody knows any more has
        // none, and undo stops where it would have.
        let known = self.kind_of(&at.place, &at.entry).ok();
        for (kind, id) in records {
            let now = self.storage.record(node, &kind, &id);
            let now = now.map_err(|e| self.wrong(e))?;
            base = base.or(Some(now.rev)).map(|base: Rev| base.min(now.rev));
            let history = self.storage.history(node, &kind, &id);
            let history = history.map_err(|e| self.wrong(e))?;
            let fields = now.it.map(|record| record.fields);
            let def = known.as_ref().and_then(|known| known.record(&kind));
            let counts = def.into_iter().flat_map(|def| &def.fields);
            let counts = counts.filter(|field| field.keeps_count);
            let counts = counts.map(|field| field.id.as_str()).collect();
            let then = match without(fields.as_ref(), &history, &back, &counts) {
                Ok(then) => then,
                Err(other) => return Ok(Some(Err(self.changed_since(&other.by)))),
            };
            if then == fields {
                continue;
            }
            puts.push(match then {
                Some(fields) => Change::Put(Record { kind, id, fields }),
                None => {
                    gone.push((kind.clone(), id.clone()));
                    Change::Remove { kind, id }
                }
            });
        }
        if said {
            // Saying something takes Write, and so does taking it back.
            if at.level < Some(Level::Write) {
                return Ok(Some(Err(Skip::NoAccess)));
            }
            let by: Vec<_> = changes.iter().map(|changed| &changed.by).collect();
            match self.may_unsay(me, at, &by, &gone)? {
                Ok(true) => {}
                Ok(false) => return Ok(Some(Err(Skip::NoAccess))),
                Err(other) => return Ok(Some(Err(self.changed_since(&other)))),
            }
        }
        if !puts.is_empty() && !personal && !self.may_put_back(me, at, &puts, work)? {
            return Ok(Some(Err(Skip::NoAccess)));
        }
        if !preview {
            // Before it. If the program ends in between, it is off and still says
            // that it was turned on, and not the other way round.
            self.not_turned_on(&at.place.id, changes)?;
        }
        if preview || puts.is_empty() {
            return Ok(Some(Ok(None)));
        }
        let base = base.unwrap_or(0);
        if in_folder {
            return self.folder_back(me, by, at, puts, (base, needs), work);
        }
        // Whoever works on a folder must not find the records changed.
        let own = self.is_own(&at.entry.kind);
        let what = || "a node that is busy".into();
        let turn = own.then(|| {
            let turn = self.turn_for(&at.place.id, self.patience.max(crate::own::QUEUE));
            turn.ok_or(Error::Unavailable { what: what() })
        });
        let _turn = turn.transpose()?;
        let base = Base::Whole(base);
        let saved = self.put_back(me, by, at, puts, vec![], base, needs, personal, work);
        match saved {
            Ok(change) => Ok(change.map(Ok)),
            // The driver says that this cannot be.
            Err(Error::BadInput { .. } | Error::Refused { .. } | Error::Conflict { .. }) => {
                Ok(Some(Err(Skip::CannotBeUndone)))
            }
            Err(e) => Err(e),
        }
    }

    /// Whether somebody may put these records back. An Admin of the node may take
    /// back anything, apart from what is closed: who may change that is the
    /// driver's to say, and it may be for no program. Everyone else can do what they
    /// could also do by hand, or somebody with Write could lift what only an Admin
    /// may set.
    fn may_put_back(&self, me: &Me, at: &Found, puts: &[Change], work: &Work) -> Result<bool> {
        let known = self.drivers.get(&at.entry.kind)?;
        let is_closed = |put: &Change| {
            let of = crate::acting::kind_of(put);
            let def = of.and_then(|of| known.kind.record(of));
            def.is_some_and(|def| def.closed)
        };
        if at.level >= Some(Level::Admin) && !puts.iter().any(is_closed) {
            return Ok(true);
        }
        let eyes = self.eyes(me, at)?;
        let cx = self.cx_with(me, at, eyes.clone());
        // What people said is not the driver's to decide about, and neither is
        // what is only theirs.
        let is_own = |of: &str| eyes.is_personal(of) || crate::talks::is_ours(of);
        let theirs = puts.iter().filter(|put| match put {
            Change::Put(record) | Change::Patch(record) => !is_own(&record.kind),
            Change::Remove { kind, .. } => !is_own(kind),
            Change::Contents(_) => false,
        });
        let theirs: Vec<_> = theirs.cloned().collect();
        let kind = self.kind_of(&at.place, &at.entry)?;
        // Whether they may, or `None` if it does not make sense to the driver.
        // With Read, that is only what is about themselves, such as their vote.
        let ask = |changes: Vec<Change>| {
            let outcome = Outcome {
                changes,
                ..Outcome::default()
            };
            let from = crate::acting::From::Driver;
            match self.vet(&cx, &eyes, known, &kind, outcome, from, work) {
                Ok(_) => Ok(Some(true)),
                Err(Error::NoAccess { .. }) => Ok(Some(false)),
                Err(
                    Error::BadInput { .. }
                    | Error::Refused { .. }
                    | Error::Conflict { .. }
                    | Error::NotFound { .. },
                ) => Ok(None),
                Err(e) => Err(e),
            }
        };
        if let Some(may) = ask(theirs.clone())? {
            return Ok(may);
        }
        // Whether it makes sense is asked later, with nobody as the caller. But the
        // driver may have stopped at the first one, and not have come to one that
        // is closed to them. So it is asked about each by itself.
        for one in theirs {
            if ask(vec![one])? == Some(false) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Takes back something that also happened in a folder. Only the driver knows
    /// how, and whether something else has come to depend on it.
    fn folder_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        puts: Vec<Change>,
        (seen, needs): (Rev, Option<Level>),
        work: &Work,
    ) -> Result<Option<std::result::Result<Option<i64>, Skip>>> {
        let known = self.drivers.get(&at.entry.kind)?;
        let node = &at.place.id;
        let mut late = false;
        let saved = self.change(me, by, node, None, work, |_, now, _, cx| {
            // `puts` was worked out before it was our turn. If something arrived
            // since, it would be taken back with the rest.
            let records = nbk_driver::Query::of("", 0);
            let records = self.storage.records(node.as_str(), &records);
            if records.map_err(|e| self.wrong(e))?.rev != seen {
                late = true;
                let what = "what is in there".into();
                return Err(Error::Conflict {
                    what,
                    current: None,
                });
            }
            let said = |change: &Change| {
                matches!(change, Change::Put(Record { kind, .. }) | Change::Remove { kind, .. }
                    if crate::talks::is_ours(kind))
            };
            let (said, theirs): (Vec<_>, Vec<_>) = puts.iter().cloned().partition(said);
            let undo = known.driver.undo(cx, theirs);
            let mut outcome = work.ask(self.patience_with(known), &known.kind.name, undo)?;
            outcome.changes.extend(said);
            // Who may do this was asked before. Here it is only about whether it
            // makes sense, as for every other undo.
            let vetted = self.vet_undo(now, known, outcome, work)?;
            let undo = nbk_driver::Undo::Driver;
            Ok(crate::acting::Vetted {
                undo,
                needs,
                ..vetted
            })
        });
        match saved {
            Ok(saved) => Ok(Some(Ok(saved.change))),
            Err(Error::Conflict { .. }) if late => Ok(None),
            Err(Error::NoAccess { .. }) => Ok(Some(Err(Skip::NoAccess))),
            Err(
                Error::Conflict { .. }
                | Error::BadInput { .. }
                | Error::Refused { .. }
                | Error::Unsupported { .. },
            ) => Ok(Some(Err(Skip::CannotBeUndone))),
            Err(e) => Err(e),
        }
    }

    fn contents_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: &[Changed],
        preview: bool,
        work: &Work,
    ) -> Result<std::result::Result<Option<i64>, Skip>> {
        if at.level < Some(Level::Write) {
            return Ok(Err(Skip::NoAccess));
        }
        self.again_if_late(at, true, || {
            self.try_contents_back(me, by, at, changes, preview, work)
        })
    }

    /// The same, or `None` if somebody wrote to it in the meantime.
    fn try_contents_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: &[Changed],
        preview: bool,
        work: &Work,
    ) -> Result<Option<std::result::Result<Option<i64>, Skip>>> {
        let back: BTreeSet<Rev> = changes.iter().map(|changed| changed.after).collect();
        let versions = self.storage.versions(&at.entry.id);
        let versions = versions.map_err(|e| self.wrong(e))?;
        let Some(now) = versions.first() else {
            return Ok(Some(Err(Skip::CannotBeUndone)));
        };
        if !back.contains(&now.rev) {
            // Somebody wrote after these.
            let wrote = |c: &Changed| c.what == "contents" && c.after == now.rev;
            let last = self.last_after(&at.entry.id, 0, wrote)?;
            let by = last.map_or_else(|| at.entry.changed_by.clone(), |last| last.by);
            return Ok(Some(Err(self.changed_since(&by))));
        }
        let then = versions.iter().find(|version| !back.contains(&version.rev));
        if let Some(then) = then
            && !self.can_be_had(&at.place.id, then)?
        {
            // It was on another server, and nobody kept it.
            return Ok(Some(Err(Skip::CannotBeUndone)));
        }
        if preview {
            return Ok(Some(Ok(None)));
        }
        let (blob, held) = match then {
            Some(then) => (then.blob.clone(), vec![]),
            // There was nothing in it.
            None => {
                let empty = self.storage.put_blob("contents", &mut std::io::empty());
                let empty = empty.map_err(|e| self.wrong(e))?;
                (empty.blob().clone(), vec![empty])
            }
        };
        let puts = vec![Change::Contents(blob)];
        let base = Base::Touched(now.rev);
        match self.put_back(me, by, at, puts, held, base, None, false, work) {
            Err(Error::NoAccess { .. }) => Ok(Some(Err(Skip::NoAccess))),
            saved => Ok(saved?.map(Ok)),
        }
    }

    /// Saves what was there before. The answer is the number of the change, or
    /// `None` if somebody was faster.
    #[allow(
        clippy::too_many_arguments,
        reason = "each is a different part of a save"
    )]
    fn put_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: Vec<Change>,
        held: Vec<nbk_store::Held>,
        base: Base,
        needs: Option<Level>,
        personal: bool,
        work: &Work,
    ) -> Result<Option<Option<i64>>> {
        let known = self.drivers.get(&at.entry.kind)?;
        let outcome = Outcome {
            changes,
            activity: vec![Activity {
                id: crate::drivers::UNDID.into(),
                values: Fields::new(),
                by: None,
            }],
            ..Outcome::default()
        };
        let mut vetted = self.vet_undo(at, known, outcome, work)?;
        if personal {
            vetted.outcome.activity.clear();
        }
        let _along = self.along();
        let (me, still) = &self.again(me, &at.place.id, at.level.unwrap_or(Level::Read))?;
        still.in_use(me)?;
        let saved = self.storage.save(nbk_store::Save {
            node: at.entry.id.clone(),
            kind: vetted.kind,
            by: by.clone(),
            base,
            runner: None,
            woken: None,
            outcome: vetted.outcome,
            blobs: held,
            tell: vec![],
            only_for: personal.then(|| me.id().to_string()),
            undo: nbk_driver::Undo::Automatic,
            needs,
        });
        match saved {
            Ok(saved) => {
                self.tell();
                Ok(Some(saved.change))
            }
            Err(e) if Self::is_stale(&e) => Ok(None),
            Err(e) => Err(self.wrong(e)),
        }
    }

    /// Takes back a change of place, access or settings.
    fn edit_back(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        changes: &[Changed],
        preview: bool,
    ) -> Result<std::result::Result<Option<i64>, Skip>> {
        let oldest = changes
            .last()
            .ok_or_else(|| Error::broken("nothing to undo"))?;
        let _alone = self.alone();
        let (me, at) = &match self.again(me, &at.place.id, Level::Read) {
            Err(Error::NoAccess { .. }) => return Ok(Err(Skip::NoAccess)),
            again => again?,
        };
        let needs = match &*oldest.what {
            "place" | "trashed" | "look" => Level::Write,
            _ => Level::Admin,
        };
        if at.level < Some(needs) {
            return Ok(Err(Skip::NoAccess));
        }
        // Whether somebody else changed the same since.
        let back: BTreeSet<i64> = changes.iter().map(|changed| changed.number).collect();
        let same = |changed: &Changed| {
            !back.contains(&changed.number) && aspect(changed) == aspect(oldest)
        };
        if let Some(other) = self.last_after(&at.entry.id, oldest.number, same)? {
            return Ok(Err(self.changed_since(&other.by)));
        }
        let was = |field: &str| oldest.was.get(field).cloned().unwrap_or_default();
        let to = match &*oldest.what {
            "place" => {
                let (parent, name) = (was("parent"), was("name"));
                let (Some(parent), Some(name)) = (parent.as_str(), name.as_str()) else {
                    return Ok(Err(Skip::CannotBeUndone));
                };
                let folder = match self.place(&stored::id(parent)?) {
                    Ok((folder, _)) => folder,
                    Err(Error::NotFound { .. }) => return Ok(Err(Skip::Gone)),
                    Err(e) => return Err(e),
                };
                if me.level(&folder) < Some(Level::Write) {
                    return Ok(Err(Skip::NoAccess));
                }
                if folder.in_trash().is_some() || folder.is_in(&at.place.id) {
                    return Ok(Err(Skip::CannotBeUndone));
                }
                let elsewhere = at.place.above.as_ref().is_none_or(|a| a.id != folder.id);
                let mine = |changed: &Changed| {
                    let by = &changed.by;
                    by.user.as_deref() == Some(me.id().as_str()) && by.really.is_none()
                };
                if elsewhere {
                    let last = &changes[0];
                    let back = changes.iter().all(mine)
                        && !self.lost_since(me, &at.place, last.number, last.by.at)?;
                    match self.may_go(me, &at.place, &folder, back) {
                        Err(Error::Full { .. }) => return Ok(Err(Skip::CannotBeUndone)),
                        Err(Error::Refused { .. }) => return Ok(Err(Skip::NoAccess)),
                        may => may?,
                    }
                }
                To::Place {
                    parent: parent.into(),
                    name: self.name_in(&folder.id, name, true, Some(&at.place.id))?,
                }
            }
            "share" => {
                let user = was("user").as_str().unwrap_or_default().to_owned();
                let share: Option<nbk_store::Share> =
                    serde_json::from_value(was("share")).unwrap_or_default();
                let id = stored::id(&user)?;
                let steady = |s: nbk_store::Share| {
                    s.level == Level::Admin && !s.only_here && s.until.is_none()
                };
                let stays = share.is_some_and(steady);
                if !stays
                    && self
                        .keeps_an_admin(&at.place, |other| *other != id)
                        .is_err()
                {
                    return Ok(Err(Skip::CannotBeUndone));
                }
                To::Share { user, share }
            }
            "limited" => To::Limited(was("limited") == Value::Bool(true)),
            // Every picture it ever had is still there.
            "look" => crate::look::to(&crate::look::read(&was("look")), None)?,
            "trashed" => {
                let thrown = !was("trashed").is_null();
                let may = match thrown {
                    true => self.may_throw_away(at),
                    false => self.may_come_back(at),
                };
                if may.is_err() {
                    return Ok(Err(Skip::CannotBeUndone));
                }
                To::Trashed(thrown)
            }
            "settings" if at.place.bag.user.is_none() => {
                let before = Bag::read(was("settings"))?;
                // Nobody lifts their own quota, this way either.
                if before.quota != at.place.bag.quota && self.runs_above(me, &at.place).is_err() {
                    return Ok(Err(Skip::NoAccess));
                }
                // Nor does it open the private network again for more than who could.
                let now = &at.place.bag.servers;
                let opens = before.servers.iter().any(|one| !now.contains(one));
                let may = || self.needs_top(me).is_ok() && (!opens || me.is_really_them().is_ok());
                if before.servers != *now && !may() {
                    return Ok(Err(Skip::NoAccess));
                }
                To::Settings(was("settings"))
            }
            _ => return Ok(Err(Skip::CannotBeUndone)),
        };
        if preview {
            return Ok(Ok(None));
        }
        let edit = Edit {
            node: at.entry.id.clone(),
            by: by.clone(),
            base: at.entry.rev,
            said: Vec::from_iter(crate::past::words(&to, &at.place)),
            to,
            tell: vec![],
        };
        let saved = self.edit_all(vec![edit])?.pop();
        Ok(Ok(saved.and_then(|saved| saved.change)))
    }
}

/// What a change is about, so that only changes to the same thing are in each
/// other's way.
fn aspect(changed: &Changed) -> String {
    match &*changed.what {
        "share" => {
            let user = changed.was.get("user").and_then(Value::as_str);
            format!("share {}", user.unwrap_or_default())
        }
        what => what.to_owned(),
    }
}

/// Each part of an undo is saved by itself, and has a request of its own. So if
/// the program ends in between and all of it is sent again, what is left is done,
/// and what was done is not done twice.
fn part_of(by: &By, node: &str, aspect: &str) -> By {
    let part = |request: &String| format!("{request}{PART}{node}{PART}{aspect}");
    By {
        request: by.request.as_ref().map(part),
        ..by.clone()
    }
}

fn skipped(changed: &Changed, name: &str, why: Skip) -> Skipped {
    let at = stored::id(&changed.node).map(Ref::from);
    Skipped {
        change: changed.number,
        r#ref: at.unwrap_or_else(|_| Ref::path(top(), changed.node.clone())),
        name: name.to_owned(),
        why,
    }
}

fn top() -> NodeId {
    stored::id(crate::TOP).unwrap_or_else(|_| unreachable!("the ID of the top is one"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    fn fields(value: Value) -> Fields {
        value.as_object().cloned().unwrap_or_default()
    }

    /// A record's life, made by doing something at random each time, with every
    /// state it had.
    struct Life {
        states: Vec<Option<Fields>>,
        history: Vec<Was>,
    }

    fn life(mut dice: u64, length: i64) -> Life {
        let mut roll = move |sides: u64| {
            dice = dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) % sides
        };
        let (mut states, mut history) = (vec![None], Vec::new());
        let mut now: Option<Fields> = None;
        for rev in 1..=length {
            let field = ["a", "b", "c"][roll(3) as usize];
            let (did, before) = match (&mut now, roll(6)) {
                (None, _) => {
                    now = Some(fields(json!({ "a": rev })));
                    (Did::Added, Fields::new())
                }
                (Some(_), 0) => (Did::Removed, now.take().unwrap_or_default()),
                (Some(state), 1) if state.contains_key(field) => {
                    let old = state.remove(field).unwrap_or_default();
                    (Did::Changed, Fields::from_iter([(field.to_owned(), old)]))
                }
                (Some(state), _) => {
                    let old = state
                        .insert(field.to_owned(), rev.into())
                        .unwrap_or_default();
                    (Did::Changed, Fields::from_iter([(field.to_owned(), old)]))
                }
            };
            let by = By::default();
            history.insert(
                0,
                Was {
                    rev,
                    by,
                    did,
                    before,
                },
            );
            states.push(now.clone());
        }
        Life { states, history }
    }

    /// Taking back the last few changes is going back to how it was before them.
    #[test]
    fn taking_back_the_latest_gives_what_was_there() {
        for seed in 0..3000 {
            let Life { states, history } = life(seed, 12);
            for keep in 0..=12_usize {
                let back = (keep as i64 + 1..=12).collect();
                let now = states[12].as_ref();
                let none = BTreeSet::new();
                let then = without(now, &history, &back, &none);
                let then = then.unwrap_or_else(|_| panic!("refused"));
                assert_eq!(then, states[keep], "seed {seed}, back to {keep}");
            }
        }
    }

    /// Whatever is taken back, what others wrote afterwards is still there. If it
    /// cannot be, nothing is.
    #[test]
    fn what_others_did_afterwards_stays() {
        let mut refused = 0;
        for seed in 0..3000_u64 {
            let Life { states, history } = life(seed, 8);
            for mask in 0..256_u32 {
                let back: BTreeSet<Rev> = (1..=8).filter(|n| mask >> (n - 1) & 1 == 1).collect();
                let now = states[8].as_ref();
                let Ok(then) = without(now, &history, &back, &BTreeSet::new()) else {
                    refused += 1;
                    continue;
                };
                // A field that somebody else set last keeps its value.
                for field in ["a", "b", "c"] {
                    let last = history
                        .iter()
                        .find(|was| was.did != Did::Changed || was.before.contains_key(field));
                    if last.is_some_and(|was| !back.contains(&was.rev)) {
                        let of = |state: Option<&Fields>| state.and_then(|s| s.get(field)).cloned();
                        assert_eq!(of(then.as_ref()), of(now), "seed {seed}, {back:?}, {field}");
                    }
                }
            }
        }
        assert!(refused > 1000, "nothing was ever in the way");
    }

    /// A field that keeps count changes nothing about what can be undone, and
    /// nothing about what comes out: it is as if it were not there.
    #[test]
    fn what_keeps_count_is_never_in_the_way() {
        let counts = BTreeSet::from(["c"]);
        let bare = |fields: &Fields| {
            let mut fields = fields.clone();
            fields.remove("c");
            fields
        };
        for seed in 0..3000_u64 {
            let Life { states, history } = life(seed, 8);
            // The same life, had nobody ever kept count.
            let plain: Vec<Was> = history
                .iter()
                .filter(|was| was.did != Did::Changed || !bare(&was.before).is_empty())
                .map(|was| Was {
                    rev: was.rev,
                    by: By::default(),
                    did: was.did,
                    before: bare(&was.before),
                })
                .collect();
            let now = states[8].as_ref();
            for mask in 0..256_u32 {
                let back: BTreeSet<Rev> = (1..=8).filter(|n| mask >> (n - 1) & 1 == 1).collect();
                let got = without(now, &history, &back, &counts);
                let bare_now = now.map(bare);
                let expected = without(bare_now.as_ref(), &plain, &back, &BTreeSet::new());
                match (got, expected) {
                    (Ok(got), Ok(expected)) => {
                        assert_eq!(got.as_ref().map(bare), expected, "seed {seed}, {back:?}");
                        // It stays as it is now, unless the whole record goes or
                        // comes back.
                        if let (Some(got), Some(now)) = (&got, now)
                            && history
                                .iter()
                                .all(|w| w.did == Did::Changed || !back.contains(&w.rev))
                        {
                            assert_eq!(got.get("c"), now.get("c"), "seed {seed}, {back:?}");
                        }
                    }
                    (Err(got), Err(expected)) => assert_eq!(got.rev, expected.rev),
                    (got, expected) => panic!(
                        "seed {seed}, {back:?}: {:?} and {:?}",
                        got.map_err(|w| w.rev),
                        expected.map_err(|w| w.rev)
                    ),
                }
            }
        }
    }

    #[test]
    fn it_says_who_is_in_the_way() {
        let was = |rev, did, before| Was {
            rev,
            by: By::default(),
            did,
            before: fields(before),
        };
        let history = [
            was(3, Did::Changed, json!({ "title": "Ship" })),
            was(2, Did::Changed, json!({ "title": "Boat", "place": null })),
            was(1, Did::Added, json!({})),
        ];
        let now = fields(json!({ "title": "Raft", "place": "Harbor" }));
        let back = |revs: &[Rev]| {
            let revs = revs.iter().copied().collect();
            let answer = without(Some(&now), &history, &revs, &BTreeSet::new());
            answer.map_err(|other| other.rev)
        };
        assert_eq!(back(&[2]), Err(3));
        assert_eq!(back(&[1]), Err(3));
        assert_eq!(
            back(&[3]),
            Ok(Some(fields(json!({ "title": "Ship", "place": "Harbor" }))))
        );
        assert_eq!(back(&[2, 3]), Ok(Some(fields(json!({ "title": "Boat" })))));
        assert_eq!(back(&[1, 2, 3]), Ok(None));
    }
}
