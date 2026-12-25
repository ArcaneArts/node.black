//! Taking changes back, and leaving alone what somebody else changed since.

use crate::bag::Bag;
use crate::drivers::Work;
use crate::find::Found;
use crate::people::Me;
use crate::{Inner, stored};
use nbk_core::*;
use nbk_driver::{Activity, Change, Fields, Outcome, Record, SyncWay, Value};
use nbk_store::{Base, By, Changed, Did, Edit, To, Was};
use std::collections::{BTreeMap, BTreeSet};

/// The most changes that are taken back at once.
const MOST: usize = 10_000;

/// What a record becomes if some revisions had not happened. `history` is
/// everything that happened to it, newest first, and `now` is what it is.
///
/// Whatever somebody else did afterwards stays. If that is in the way, the
/// answer has the one that is, and nothing changes: half of an undo would leave
/// something nobody ever wrote.
pub(crate) fn without<'a>(
    now: Option<&Fields>,
    history: &'a [Was],
    back: &BTreeSet<Rev>,
) -> std::result::Result<Option<Fields>, &'a Was> {
    let mut state = now.cloned();
    // What others changed after the point we have come to.
    let mut others: BTreeMap<&str, &Was> = BTreeMap::new();
    let mut anybody: Option<&Was> = None;
    // Set once somebody else added or removed the record. What came before that
    // was another life of it.
    let mut other_life: Option<&Was> = None;
    for was in history {
        if !back.contains(&was.rev) {
            for field in was.before.keys() {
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
                for (field, value) in &was.before {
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
            Some(user) => self.person(user)?.id.clone(),
            None => me.id().clone(),
        };
        let through = ask.through.as_deref();
        let all = self
            .storage
            .changes_by(user.as_str(), through, ask.since, MOST);
        let mut all = all.map_err(|e| self.wrong(e))?;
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
        all: Vec<Changed>,
        preview: bool,
        work: &Work,
    ) -> Result<Undone> {
        if me.only_looks() {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        let mut nodes: BTreeMap<String, Vec<Changed>> = BTreeMap::new();
        for changed in all.into_iter().filter(|changed| self.concerns(me, changed)) {
            nodes.entry(changed.node.clone()).or_default().push(changed);
        }
        // What was done last goes first: a file is moved back before the folder
        // that was made for it goes.
        let mut nodes: Vec<_> = nodes.into_iter().collect();
        for (_, changes) in &mut nodes {
            changes.sort_by_key(|changed| std::cmp::Reverse(changed.number));
        }
        nodes.sort_by_key(|(_, changes)| std::cmp::Reverse(changes[0].number));
        let mut undoing = Undoing::default();
        // The request belongs to the first thing that is saved. Sending it again
        // finds everything undone already.
        let mut by = by.clone();
        for (node, changes) in nodes {
            self.take_back_in(me, &by, &node, changes, preview, &mut undoing, work)?;
            if !undoing.by.is_empty() {
                by.request = None;
            }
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
            return self.unmake(me, by, &at, &made[0], &theirs, preview, undoing);
        }
        for (aspect, changes) in aspects {
            let result = match aspect.as_str() {
                "inside" => self.records_back(me, by, &at, &changes, preview, work),
                "contents" => self.contents_back(me, by, &at, &changes, preview, work),
                _ => self.edit_back(me, by, &at, &changes, preview),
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
        let since = self.storage.changes_of(&at.entry.id, None, 1000);
        let since = since.map_err(|e| self.wrong(e))?;
        let mut others = since.iter().filter(|changed| {
            let taken_back = changed.number == made.number || theirs.contains(&changed.number);
            !taken_back && changed.only_for.is_none()
        });
        if let Some(other) = others.next() {
            let why = self.changed_since(&other.by);
            undoing.skipped.push(skipped(made, name, why));
            return Ok(());
        }
        if at.place.holds_nodes {
            // What was made in it by the same changes went before it.
            let inside = self.storage.children(&at.entry.id, None, 1000);
            let inside = inside.map_err(|e| self.wrong(e))?;
            let mut others = inside.iter().filter(|e| !undoing.unmade.contains(&e.id));
            if let Some(other) = others.next() {
                let why = self.changed_since(&other.changed_by);
                undoing.skipped.push(skipped(made, name, why));
                return Ok(());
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

    fn changed_since(&self, by: &By) -> Skip {
        Skip::ChangedSince {
            who: self.who(by),
            at: by.at,
        }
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
        let personal = changes.iter().all(|changed| changed.only_for.is_some());
        for changed in changes {
            if changed.undo != nbk_driver::Undo::Automatic {
                return Ok(Err(Skip::CannotBeUndone));
            }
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
        for (kind, id) in records {
            let now = self.storage.record(node, &kind, &id);
            let now = now.map_err(|e| self.wrong(e))?;
            base = base.or(Some(now.rev)).map(|base: Rev| base.min(now.rev));
            let history = self.storage.history(node, &kind, &id);
            let history = history.map_err(|e| self.wrong(e))?;
            let fields = now.it.map(|record| record.fields);
            let then = match without(fields.as_ref(), &history, &back) {
                Ok(then) => then,
                Err(other) => return Ok(Err(self.changed_since(&other.by))),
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
                return Ok(Err(Skip::NoAccess));
            }
            let by: Vec<_> = changes.iter().map(|changed| &changed.by).collect();
            match self.may_unsay(me, at, &by, &gone)? {
                Ok(true) => {}
                Ok(false) => return Ok(Err(Skip::NoAccess)),
                Err(other) => return Ok(Err(self.changed_since(&other))),
            }
        }
        if puts.is_empty() {
            return Ok(Ok(None));
        }
        let base = Base::Whole(base.unwrap_or(0));
        let by = (!preview).then_some(by);
        let saved = self.put_back(me, by, at, puts, vec![], base, personal, work);
        match saved {
            Ok(change) => Ok(Ok(change)),
            // With Read, they may still take back what was about themselves.
            Err(Error::NoAccess { .. }) => Ok(Err(Skip::NoAccess)),
            // The driver says that this cannot be, or somebody was faster.
            Err(Error::BadInput { .. } | Error::Refused { .. } | Error::Conflict { .. }) => {
                Ok(Err(Skip::CannotBeUndone))
            }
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
        let back: BTreeSet<Rev> = changes.iter().map(|changed| changed.after).collect();
        let versions = self.storage.versions(&at.entry.id);
        let versions = versions.map_err(|e| self.wrong(e))?;
        let Some(now) = versions.first() else {
            return Ok(Err(Skip::CannotBeUndone));
        };
        if !back.contains(&now.rev) {
            // Somebody wrote after these.
            let all = self.storage.changes_of(&at.entry.id, None, 1000);
            let all = all.map_err(|e| self.wrong(e))?;
            let last = all
                .iter()
                .find(|c| c.what == "contents" && c.after == now.rev);
            let by = last.map_or(&at.entry.changed_by, |last| &last.by);
            return Ok(Err(self.changed_since(by)));
        }
        let then = versions.iter().find(|version| !back.contains(&version.rev));
        if preview {
            return Ok(Ok(None));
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
        match self.put_back(me, Some(by), at, puts, held, base, false, work) {
            Err(Error::NoAccess { .. }) => Ok(Err(Skip::NoAccess)),
            saved => saved.map(Ok),
        }
    }

    /// Saves what was there before, or with nobody to save it for, only checks
    /// whether it could be.
    #[allow(
        clippy::too_many_arguments,
        reason = "each is a different part of a save"
    )]
    fn put_back(
        &self,
        me: &Me,
        by: Option<&By>,
        at: &Found,
        changes: Vec<Change>,
        held: Vec<nbk_store::Held>,
        base: Base,
        personal: bool,
        work: &Work,
    ) -> Result<Option<i64>> {
        let known = self.drivers.get(&at.entry.kind)?;
        if known.kind.sync == SyncWay::Own {
            return crate::not_yet("undo in a node that syncs its own way");
        }
        let outcome = Outcome {
            changes,
            activity: vec![Activity {
                id: crate::drivers::UNDID.into(),
                values: Fields::new(),
                by: None,
            }],
            ..Outcome::default()
        };
        let mut vetted = self.vet_undo(me, at, known, outcome, work)?;
        if personal {
            vetted.outcome.activity.clear();
        }
        let Some(by) = by else { return Ok(None) };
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
        });
        let saved = saved.map_err(|e| self.wrong(e))?;
        self.tell();
        Ok(saved.change)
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
            "place" | "trashed" => Level::Write,
            _ => Level::Admin,
        };
        if at.level < Some(needs) {
            return Ok(Err(Skip::NoAccess));
        }
        // Whether somebody else changed the same since.
        let back: BTreeSet<i64> = changes.iter().map(|changed| changed.number).collect();
        let all = self.storage.changes_of(&at.entry.id, None, 1000);
        let all = all.map_err(|e| self.wrong(e))?;
        let same = |changed: &&Changed| {
            changed.number > oldest.number
                && !back.contains(&changed.number)
                && aspect(changed) == aspect(oldest)
        };
        if let Some(other) = all.iter().find(same) {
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
                    let back = changes.iter().all(mine);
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
            "trashed" => To::Trashed(!was("trashed").is_null()),
            "settings" if at.place.bag.user.is_none() => {
                let before = Bag::read(was("settings"))?;
                // Nobody lifts their own quota, this way either.
                if before.quota != at.place.bag.quota && self.runs_above(me, &at.place).is_err() {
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
        let saved = self.storage.edit(edit);
        self.places.forget();
        let saved = saved.map_err(|e| self.wrong(e))?;
        self.tell();
        Ok(Ok(saved.change))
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
                let then = without(now, &history, &back).unwrap_or_else(|_| panic!("refused"));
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
                let Ok(then) = without(now, &history, &back) else {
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
            let answer = without(Some(&now), &history, &revs.iter().copied().collect());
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
