//! Using actions, and checking everything a driver returns before it is saved.

use crate::drivers::{EDITED, Known, Work, stored as with_ours};
use crate::find::Found;
use crate::host::Eyes;
use crate::people::Me;
use crate::{Inner, hold};
use nbk_core::*;
use nbk_driver::{
    Activity, Call, Change, Cx, Driver, Edit, FieldDef, Fields, Holds, Kind, Notice, Outcome,
    Query, Record, RecordDef, SyncWay, Undo, Value, check_change, check_fields,
};
use nbk_store::{Base, By, Save, Saved};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;

/// Kinds of nodes whose fields people define, with the revision they were worked
/// out at.
pub(crate) type Defined = Mutex<HashMap<NodeId, (Rev, Arc<Kind>)>>;

/// One turn for each node that several want to change at once.
pub(crate) type Turns = Mutex<HashMap<NodeId, Arc<tokio::sync::Mutex<()>>>>;

/// How often to try again when somebody else was first.
const TRIES: usize = 20;

/// Who says what should change.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum From {
    /// A driver, when somebody or a runner asked it to do something.
    Driver,
    /// A device that was away. It only knows records.
    Device,
    /// A driver that looked at its folder. Only then does it know who did
    /// something earlier.
    Folder,
}

/// What somebody is doing with a node that has a folder of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Working {
    /// Making it. Whoever does has the turn already, and if it goes wrong there
    /// will be no node.
    Making,
    /// Changing it, so it takes a turn.
    Changing,
    /// Most likely only looking. Nobody waits for that.
    Looking,
}

/// One action somebody asked for.
pub(crate) struct Asked<'a> {
    pub action: &'a str,
    pub on: Option<&'a str>,
    pub input: Fields,
    /// What in the node it is about, from its ref.
    pub part: Option<&'a Part>,
    /// The revision they have seen, if they said so. Counts here only for one that
    /// lets the node act for them.
    pub base: Option<Rev>,
}

/// Something a driver returned, checked and ready to be saved.
pub(crate) struct Vetted {
    pub outcome: Outcome,
    /// The kind it was checked with, with what the core adds.
    pub kind: Arc<Kind>,
    /// Whether it only changes what is the caller's own, which is nobody else's
    /// business.
    pub personal: bool,
    /// Whom the driver wants to tell.
    pub notices: Vec<Notice>,
    /// Whom the core itself has something to tell.
    pub also: Vec<nbk_store::Tell>,
    /// How it can be taken back.
    pub undo: Undo,
    /// The level the action needed, which taking it back needs as well.
    pub needs: Option<Level>,
    /// For a kind that acts for somebody: everything it goes by, as it will be.
    pub goes_by: Vec<Record>,
    /// Who stands behind the node from then on, if the action decides that.
    pub stand: Option<crate::errands::Standing>,
}

impl Inner {
    /// The kind of one node, with the fields people defined in it.
    pub fn kind_of(
        &self,
        place: &crate::place::Place,
        entry: &nbk_store::Entry,
    ) -> Result<Arc<Kind>> {
        let known = self.drivers.get(&entry.kind)?;
        let Some(by) = &known.kind.defined_by else {
            return Ok(known.kind.clone());
        };
        let rev = entry.inside.unwrap_or_default();
        if let Some((at, kind)) = hold(&self.defined).get(&place.id)
            && *at == rev
        {
            return Ok(kind.clone());
        }
        let eyes = self.host(&entry.id, known, None, false);
        let kind = Arc::new(defined(known, all(&eyes, by)?)?);
        let mut kept = hold(&self.defined);
        if kept.len() > 10_000 {
            kept.clear();
        }
        kept.insert(place.id.clone(), (rev, kind.clone()));
        Ok(kind)
    }

    /// The revisions a driver is about to look at: of the contents, and of the
    /// records. They are kept apart, and one save is about one of them.
    pub fn revs_now(&self, node: &str) -> Result<(Rev, Rev)> {
        let contents = self.storage.contents(node).map(|seen| seen.rev);
        let records = self.storage.records(node, &Query::of("", 0));
        let records = records.map(|seen| seen.rev);
        let wrong = |e| self.wrong(e);
        Ok((contents.map_err(wrong)?, records.map_err(wrong)?))
    }

    /// Works out a change and saves it. If somebody else changes the node in the
    /// meantime, it is worked out again from what is there then.
    ///
    /// `base` is for callers who would rather hear about that.
    pub fn change(
        &self,
        me: &Me,
        by: &By,
        node: &NodeId,
        base: Option<Base>,
        work: &Work,
        work_out: impl FnMut(&Me, &Found, &Arc<Eyes>, &Cx) -> Result<Vetted>,
    ) -> Result<Saved> {
        self.change_by(me, by, node, base, Working::Changing, work, work_out)
    }

    /// The same, for what may turn out to change nothing.
    #[allow(
        clippy::too_many_arguments,
        reason = "each is another thing to work with"
    )]
    pub fn change_by(
        &self,
        me: &Me,
        by: &By,
        node: &NodeId,
        base: Option<Base>,
        working: Working,
        work: &Work,
        mut work_out: impl FnMut(&Me, &Found, &Arc<Eyes>, &Cx) -> Result<Vetted>,
    ) -> Result<Saved> {
        // Before the driver does its work again, which may reach outside.
        if let Some(request) = &by.request {
            let answered = self.storage.answered(node.as_str(), request);
            if let Some(before) = answered.map_err(|e| self.wrong(e))? {
                return Ok(before);
            }
        }
        let mut turn = None;
        // A folder cannot be worked on by two at once, and what happened in it
        // does not go away when an answer is thrown away. So everyone takes turns
        // there, apart from those who only look.
        let own = self.is_own(&self.place(node)?.1.kind);
        let my_turn = || {
            let what = "a node that is busy".into();
            let turn = self.turn_for(node, self.patience.max(crate::own::QUEUE));
            turn.ok_or(Error::Unavailable { what })
        };
        if own && working == Working::Changing {
            turn = Some(my_turn()?);
        } else if working == Working::Changing && self.has_a_line(node) {
            // Somebody did not get through and waits for a turn. If everybody new
            // went first, many at once would never let that one through.
            turn = self.turn(node);
        }
        for tries in 0.. {
            // Looked at each time, because it may have been taken away.
            let (me, at) = self.again(me, node, Level::Read)?;
            at.in_use(&me)?;
            let me = &me;
            let (contents, records) = self.revs_now(node.as_str())?;
            let eyes = self.eyes_to_act(me, &at)?;
            let cx = self.cx_with(me, &at, eyes.clone());
            let vetted = work_out(me, &at, &eyes, &cx);
            let noticed = vetted.as_ref().is_ok_and(changes_something);
            let looking = working == Working::Looking && turn.is_none();
            if own && looking && noticed {
                // It did more than look, such as a review by somebody who may
                // only read. Whoever works on the folder must not find the
                // records changed under them.
                turn = Some(my_turn()?);
                continue;
            }
            let nothing = |vetted: &Vetted| !changes_something(vetted);
            // What shows something hidden never gets to storage, whatever came with
            // it. The answer would be kept there with its request.
            let shows = vetted.as_ref().is_ok_and(|v| !v.outcome.opened.is_empty());
            if shows
                || working == Working::Looking
                    && base.is_none()
                    && vetted.as_ref().is_ok_and(nothing)
                    && eyes.typed().is_empty()
            {
                // Nothing to keep, so the disk has nothing to do.
                let of_a_file = self.drivers.get(&at.entry.kind)?.kind.sync == SyncWay::File;
                return vetted.map(|vetted| Saved {
                    node: node.to_string(),
                    rev: if of_a_file { contents } else { records },
                    change: None,
                    reply: vetted.outcome.reply,
                    repeated: false,
                    shown: true,
                });
            }
            // From here on something may be different in the folder, whatever
            // comes of this.
            let in_folder = own && eyes.was_at_folder();
            let trouble = |e: Error| {
                if in_folder && working != Working::Making {
                    self.after_trouble(me, node, &e);
                }
                e
            };
            let Vetted {
                outcome,
                kind,
                personal,
                notices,
                also,
                undo,
                needs,
                ..
            } = vetted.map_err(trouble)?;
            // What somebody with a link may do is in the action they use. Whatever
            // looks around saves nothing, whoever began it.
            let looks = me.looking || (me.only_looks() && !me.is_link());
            if looks && (noticed || !eyes.typed().is_empty()) {
                let needs = Level::Write;
                return Err(trouble(Error::NoAccess { needs }));
            }
            let known = self.drivers.get(&at.entry.kind)?;
            // A stranger is not whoever made the link, who wants to hear of it.
            let doer = (!me.ai && !me.is_link()).then(|| me.id());
            let mut tell = self
                .tells(doer, &at.place, &cx.node, known, &kind, &notices, work)
                .map_err(trouble)?;
            tell.extend(also);
            let told: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
            // What changes no record of a file is saved with its contents, also if
            // it changes nothing at all.
            let inside = known.kind.sync != SyncWay::File
                || outcome.changes.iter().any(|c| record_of(c).is_some());
            let rev = if inside { records } else { contents };
            self.has_room(me, &at.place, weight(&outcome, &eyes.held()))
                .map_err(trouble)?;
            // Whoever took something away in the meantime was told that it is
            // done. With another level it is worked out again, and refused if it
            // is not enough. In a folder it has happened already, and must not
            // happen twice.
            let along = self.along();
            let still = self.again(me, node, Level::Read);
            let still = still.and_then(|(me, still)| still.in_use(&me).map(|()| (me, still)));
            let me = match still {
                Ok((me, still)) if still.level >= at.level => me,
                Ok(_) if !in_folder && tries < TRIES => continue,
                gone => {
                    drop(along);
                    let needs = at.level.unwrap_or(Level::Read);
                    return Err(trouble(gone.err().unwrap_or(Error::NoAccess { needs })));
                }
            };
            let saved = self.storage.save(Save {
                node: node.to_string(),
                kind,
                by: by.clone(),
                base: base.unwrap_or(Base::Whole(rev)),
                runner: None,
                woken: None,
                tell,
                undo,
                needs,
                outcome,
                blobs: eyes.held(),
                only_for: personal.then(|| me.id().to_string()),
            });
            drop(along);
            match saved {
                Ok(saved) => {
                    self.tell();
                    self.live.told(told);
                    self.keep_secrets(by, node, eyes.typed())?;
                    self.forget_secrets(by, node, &eyes.forgotten())?;
                    if in_folder {
                        self.measure_quietly(node);
                    }
                    return Ok(saved);
                }
                // What happened in a folder must not happen twice.
                Err(e) if Self::is_stale(&e) && base.is_none() && tries < TRIES && !in_folder => {
                    // From now on one after the other, or with many at once
                    // nobody would get through.
                    if turn.is_none() {
                        turn = self.turn(node);
                    }
                }
                Err(e) => return Err(trouble(self.wrong(e))),
            }
        }
        Err(Error::broken("ran out of numbers"))
    }

    /// Waits for a turn at a node, but not for longer than a driver may take.
    fn turn(&self, node: &NodeId) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        self.turn_for(node, self.patience)
    }

    /// Whether somebody has a turn at a node, or waits for one.
    fn has_a_line(&self, node: &NodeId) -> bool {
        let turns = hold(&self.turns);
        turns
            .get(node)
            .is_some_and(|turn| Arc::strong_count(turn) > 1)
    }

    /// What has to be locked for a turn.
    pub fn turn_of(&self, node: &NodeId) -> Arc<tokio::sync::Mutex<()>> {
        let mut turns = hold(&self.turns);
        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        turns.entry(node.clone()).or_default().clone()
    }

    /// The same, with more patience.
    pub fn turn_for(
        &self,
        node: &NodeId,
        patience: Duration,
    ) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        let turn = self.turn_of(node);
        let wait = async { tokio::time::timeout(patience, turn.lock_owned()).await };
        Handle::current().block_on(wait).ok()
    }

    pub fn call(&self, me: &Me, by: &By, at: &Found, ask: op::Call, work: &Work) -> Result<Called> {
        let known = self.drivers.get(&at.entry.kind)?;
        let node = &at.place.id;
        let def = known.kind.action(&ask.action);
        // It saves nothing, so nobody can be in its way. And what it saw is not
        // kept, not even as the answer to a request that comes again.
        let around = def.is_some_and(|def| def.looks_around);
        // Of a node that acts for somebody, only what it goes by counts. What it
        // writes down about its own work is no reason to look at it again.
        let stands = def.is_some_and(|def| def.stands);
        let base = ask.base.filter(|_| !around && !stands);
        let base = base.map(Base::Whole);
        let working = match around || def.is_some_and(|def| def.needs == Level::Read) {
            true => Working::Looking,
            false => Working::Changing,
        };
        let mut standing = None;
        let mut opened = Vec::new();
        let saved = self.change_by(me, by, node, base, working, work, |me, now, eyes, cx| {
            standing = None;
            let kind = self.kind_of(&now.place, &now.entry)?;
            let one = Asked {
                action: &ask.action,
                on: ask.on.as_deref(),
                input: ask.input.clone(),
                part: at.part.as_ref(),
                base: ask.base,
            };
            let mut vetted = self.one_call(me, now, known, &kind, one, (cx, eyes), work)?;
            standing = vetted.stand.take();
            opened.clone_from(&vetted.outcome.opened);
            Ok(vetted)
        })?;
        if !opened.is_empty() {
            self.was_shown(me, at, &opened)?;
            return Ok(Called {
                change: None,
                reply: saved.reply,
                rev: saved.rev,
            });
        }
        // After it. If the program ends in between, nobody stands behind the new
        // version, and it does nothing.
        if let Some(standing) = standing {
            self.stand(node, standing, (saved.rev, saved.change))?;
        }
        // An action that shows what is in there, and nothing else.
        if working == Working::Looking && !saved.reply.is_null() && !me.is_link() {
            self.was_read(me, at);
        }
        Ok(Called {
            change: saved.change,
            reply: saved.reply,
            rev: saved.rev,
        })
    }

    /// Asks a driver for one action, and checks what it returns.
    #[allow(clippy::too_many_arguments, reason = "each decides what may happen")]
    pub fn one_call(
        &self,
        me: &Me,
        now: &Found,
        known: &Known,
        kind: &Arc<Kind>,
        ask: Asked,
        (cx, eyes): (&Cx, &Arc<Eyes>),
        work: &Work,
    ) -> Result<Vetted> {
        let missing = || Error::not_found(format!("action {}", ask.action));
        let def = kind.action(ask.action).ok_or_else(missing)?;
        if now.level < Some(def.needs) {
            let needs = def.needs;
            return Err(Error::NoAccess { needs });
        }
        if def.looks_around && me.looking {
            // One that looks at one that looks would never end.
            let why = format!("{} while looking around", def.id);
            return Err(Error::unsupported(why));
        }
        if let Some(base) = ask.base.filter(|_| def.stands) {
            self.goes_by_the_same(known, now, base)?;
        }
        eyes.may_look(def.looks_around);
        let by_link = def.by_link && me.is_link();
        eyes.may_add(def.adds.as_deref().filter(|_| by_link));
        let typed = eyes.typed().len();
        eyes.begins(&ask.input);
        let mut call = Call {
            action: ask.action.to_owned(),
            input: self.input(me, &def.input, ask.input, eyes)?,
            ..Call::default()
        };
        match (&def.on, ask.on, ask.part) {
            (Some(kind), Some(id), _) => call.on = Some(there(eyes, kind, id)?),
            // `node:k29x#event/ev1` says it as well.
            (Some(kind), None, Some(Part::Record { kind: other, id })) if kind == other => {
                call.on = Some(there(eyes, kind, id)?);
            }
            (Some(kind), None, _) => {
                let why = format!("say which {kind}, by its ID");
                return Err(Error::bad_input("on", why));
            }
            (None, Some(_), _) => {
                return Err(Error::bad_input(
                    "on",
                    "this action works on the node itself",
                ));
            }
            (None, None, Some(Part::Path(path))) if def.below => {
                call.at = Some(path.clone());
            }
            (None, None, _) if def.below => {
                let why = "say which one, by its path below the node";
                return Err(Error::bad_input("ref", why));
            }
            (None, None, None) => {}
            (None, None, Some(_)) => {
                return Err(Error::bad_input(
                    "ref",
                    "this action works on the node itself",
                ));
            }
        }
        let act = known.driver.act(cx, &call);
        let outcome = work.ask(self.patience_with(known), &kind.name, act);
        eyes.ends();
        let mut outcome = outcome?;
        let stand = outcome.stand.take_if(|_| def.stands);
        if matches!(stand, Some(nbk_driver::Stand::Behind { .. })) && ask.base.is_none() {
            // Somebody may have changed it a moment ago, and then they would stand
            // behind something they never saw.
            let why = "say which version you have seen, by the revision that came with it";
            return Err(Error::bad_input("base", why));
        }
        let mut vetted = self.vet(cx, eyes, known, kind, outcome, From::Driver, work)?;
        let keeps = changes_something(&vetted) || eyes.typed().len() > typed;
        if !vetted.outcome.opened.is_empty() && (keeps || stand.is_some()) {
            // The answer would be kept with the request that changed something.
            let why = format!("{} shows something hidden, and may only reply", def.id);
            return Err(Error::broken(why));
        }
        if def.looks_around && (keeps || stand.is_some()) {
            let why = format!("{} looks around, and may only reply", def.id);
            return Err(Error::broken(why));
        }
        if let Some(stand) = stand {
            let goes_by = std::mem::take(&mut vetted.goes_by);
            vetted.stand = Some(self.may_stand(me, &now.place.id, stand, goes_by)?);
        }
        Ok(Vetted {
            undo: def.undo.clone(),
            needs: Some(def.needs),
            ..vetted
        })
    }

    /// Checks what somebody sent for an action, and puts IDs where they used
    /// names and paths.
    pub fn input(
        &self,
        me: &Me,
        defs: &[FieldDef],
        mut input: Fields,
        eyes: &Eyes,
    ) -> Result<Fields> {
        for def in defs {
            if let Some(value) = input.get_mut(&def.id).filter(|v| !v.is_null()) {
                self.value(me, &def.id, &def.holds, value, eyes)?;
            }
        }
        check_fields(defs, &input)?;
        Ok(input)
    }

    fn value(
        &self,
        me: &Me,
        field: &str,
        holds: &Holds,
        value: &mut Value,
        eyes: &Eyes,
    ) -> Result<()> {
        if let Holds::Many(one) = holds {
            let mut all = value.as_array_mut().into_iter().flatten();
            return all.try_for_each(|value| self.value(me, field, one, value, eyes));
        }
        // Anything else of the wrong type is refused right after this.
        let Some(text) = value.as_str() else {
            return Ok(());
        };
        // Any of these would say what there is in here, or bring it along.
        let inside = matches!(holds, Holds::User | Holds::Node | Holds::Secret);
        let from_here = *holds == Holds::Blob && (text.starts_with('/') || text.contains(':'));
        if me.is_link() && (inside || from_here) {
            let why = "is only for people with an account";
            return Err(Error::bad_input(field, why));
        }
        let new = match holds {
            Holds::User => {
                // Somebody who left can stay where they were named before.
                let found = self.anybody(text);
                let wrong = |_| Error::bad_input(field, format!("there is no user {text}"));
                found.map_err(wrong)?.id.to_string()
            }
            Holds::Node => {
                let target: Target = text.parse().map_err(|e: Error| match e {
                    Error::BadInput { why, .. } => Error::bad_input(field, why),
                    e => e,
                })?;
                // Pointing at something would tell whether it is there.
                self.find_open(me, &target, false)?.at().to_string()
            }
            Holds::Blob => {
                if text.starts_with('/') || text.starts_with("node:") {
                    self.attached(me, field, text, eyes)?
                } else {
                    // Not just any blob whose name somebody knows.
                    eyes.hold(self.uploads.find(me, text)?);
                    return Ok(());
                }
            }
            Holds::Secret if me.is_errand() => {
                let why = "a password is typed by a person";
                return Err(Error::refused(why));
            }
            Holds::Secret => eyes.type_secret(field, text)?,
            _ => return Ok(()),
        };
        *value = new.into();
        Ok(())
    }

    /// Checks everything a driver wants to happen, or a device. The driver has
    /// its own say about the whole step as well.
    #[allow(
        clippy::too_many_arguments,
        reason = "each is another thing to check with"
    )]
    pub fn vet(
        &self,
        cx: &Cx,
        eyes: &Eyes,
        known: &Known,
        kind: &Arc<Kind>,
        mut outcome: Outcome,
        from: From,
        work: &Work,
    ) -> Result<Vetted> {
        let mut step = Step {
            cx,
            eyes,
            known,
            kind: kind.clone(),
            touched: BTreeMap::new(),
            changes: Vec::new(),
        };
        if outcome.stand.is_some() {
            let why = "only an action that says so lets a node act for somebody";
            return Err(Error::broken(why));
        }
        step.apply(std::mem::take(&mut outcome.changes))?;
        // A device has only changed records. What follows from that is the
        // driver's to say, and saved with it.
        if from == From::Device {
            let edits = step.edits();
            let follow = known.driver.follow(cx, &edits);
            let more = work.ask(self.patience, &step.kind.name, follow)?;
            step.apply(more.changes)?;
            outcome.activity.extend(more.activity);
            outcome.notices.extend(more.notices);
            outcome.wakes.extend(more.wakes);
            outcome.jobs.extend(more.jobs);
        }
        let edits = step.edits();
        if !edits.is_empty() {
            let check = known.driver.check(cx, &edits);
            work.ask(self.patience, &step.kind.name, check)?;
        }
        let touched = step.touched.keys();
        let personal = !step.touched.is_empty()
            && step
                .changes
                .iter()
                .all(|change| record_of(change).is_some())
            && touched.into_iter().all(|(of, _)| eyes.is_personal(of));
        outcome.changes = std::mem::take(&mut step.changes);
        let goes_by = step.goes_by()?;
        let kind = step.kind;
        let notices = self.vet_words(cx, &kind, &mut outcome, from)?;
        self.vet_jobs(cx, eyes, &kind, &mut outcome)?;
        // What is only theirs is in no list that others read, whatever the driver
        // has to say about it.
        if personal {
            outcome.activity.clear();
        }
        // Only the kind of a node with fields of its own is different from the
        // one that is there already.
        let kind = if Arc::ptr_eq(&kind, &known.kind) {
            known.stored.clone()
        } else {
            Arc::new(with_ours(&kind))
        };
        Ok(Vetted {
            outcome,
            kind,
            personal,
            notices,
            also: vec![],
            undo: Undo::Automatic,
            needs: None,
            stand: None,
            goes_by,
        })
    }

    /// The same for putting back what was there before. The driver is asked with
    /// nobody as the caller, because whether it is valid is all that matters now.
    /// Whether they may was asked before. What is personal was valid when its
    /// owner wrote it.
    pub fn vet_undo(
        &self,
        at: &Found,
        known: &Known,
        mut outcome: Outcome,
        work: &Work,
    ) -> Result<Vetted> {
        let eyes = self.host(&at.entry.id, known, None, false);
        let node = nbk_driver::Node {
            id: at.entry.id.clone(),
            kind: at.entry.kind.clone(),
            name: at.entry.name.clone(),
        };
        let nobody = nbk_driver::Caller::nobody();
        let cx = Cx::new(node, nobody, (self.clock)(), eyes.clone());
        let is_own = |change: &Change| {
            // The core's own records are no business of the driver either.
            kind_of(change).is_some_and(|of| eyes.is_personal(of) || crate::talks::is_ours(of))
        };
        let changes = std::mem::take(&mut outcome.changes);
        let (own, shared): (Vec<_>, Vec<_>) = changes.into_iter().partition(is_own);
        outcome.changes = shared;
        let kind = self.kind_of(&at.place, &at.entry)?;
        let mut vetted = self.vet(&cx, &eyes, known, &kind, outcome, From::Driver, work)?;
        vetted.outcome.changes.extend(own);
        Ok(vetted)
    }

    /// Checks what a driver wants to say, and to whom.
    fn vet_words(
        &self,
        cx: &Cx,
        kind: &Kind,
        outcome: &mut Outcome,
        from: From,
    ) -> Result<Vec<Notice>> {
        let missing =
            |what: &str, id: &str| Error::broken(format!("{} has no {what} called {id}", kind.id));
        for line in &outcome.activity {
            let ours = line.id.starts_with('_');
            if let Some(by) = &line.by
                && from == From::Folder
            {
                // Whoever it was may have left since. That must not keep the
                // folder from being settled.
                if !by.is_empty() && by.parse::<NodeId>().is_err() {
                    let why = format!("{by} is not the ID of a user");
                    return Err(Error::broken(why));
                }
            } else if line.by.is_some() {
                let why = "only something that was found out later can be by somebody else";
                return Err(Error::broken(why));
            }
            let def = kind.activity.iter().find(|def| def.id == line.id);
            match def {
                Some(def) => all_there(&def.text, &line.values)?,
                None if ours => {}
                None => return Err(missing("line", &line.id)),
            }
        }
        for opened in &outcome.opened {
            let def = kind.activity.iter().find(|def| def.id == opened.id);
            // The log has no place for a value, so nothing hidden gets in there.
            let plain = |def: &nbk_driver::ActivityDef| !def.text.contains('{');
            if !def.is_some_and(plain) {
                return Err(missing("line without a value", &opened.id));
            }
        }
        let notices = std::mem::take(&mut outcome.notices);
        for notice in &notices {
            let def = kind.notices.iter().find(|def| def.id == notice.id);
            let def = def.ok_or_else(|| missing("notice", &notice.id))?;
            all_there(&def.text, &notice.values)?;
        }
        for wake in &outcome.wakes {
            if kind.runners.iter().all(|def| def.id != wake.runner) {
                return Err(missing("runner", &wake.runner));
            }
            if wake.mine && cx.caller.user.is_none() {
                return Err(Error::broken("a wake of nobody"));
            }
        }
        Ok(notices)
    }

    /// Checks what a driver wants to run on a computer. In place of a stand-in for a
    /// secret comes the name of the secret, so nothing in there can be used by whoever
    /// reads it later.
    fn vet_jobs(&self, cx: &Cx, eyes: &Eyes, kind: &Kind, outcome: &mut Outcome) -> Result<()> {
        if outcome.jobs.is_empty() {
            return Ok(());
        }
        let mut runs_for = None;
        if cx.caller.user.is_none() {
            runs_for = self.job_for(&crate::stored::id(&cx.node.id)?)?;
            if runs_for.is_none() {
                let why = "a job of nobody. Somebody has to stand behind the node, or a runner \
                           asks for a run as somebody first";
                return Err(Error::broken(why));
            }
        }
        if cx.caller.level < Level::Write {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        let stand_ins = eyes.stand_ins()?;
        let held = eyes.held();
        for job in &mut outcome.jobs {
            job.runs_for = runs_for.clone();
            if job.id.is_empty() {
                return Err(Error::broken(format!("{}: a job without an ID", kind.id)));
            }
            if let Some(over) = &job.over {
                let asked = |def: &nbk_driver::RunnerDef| {
                    def.id == *over && def.when == nbk_driver::When::Asked
                };
                if !kind.runners.iter().any(asked) {
                    let why = format!("{} has no runner called {over} that is asked", kind.id);
                    return Err(Error::broken(why));
                }
            }
            if job.stop {
                continue;
            }
            for file in &job.files {
                let here = held.iter().any(|held| held.blob().id == file.blob);
                let known = || self.storage.mentions(&cx.node.id, &file.blob);
                if !here && !known().map_err(|e| self.wrong(e))? {
                    let why = format!("a file for a job that was never saved: {}", file.to);
                    return Err(Error::broken(why));
                }
            }
            for secret in job.secrets.values_mut() {
                let found = stand_ins.iter().find(|(_, fake)| fake == secret);
                let missing = || Error::broken("a secret for a job that is no stand-in");
                *secret = found.ok_or_else(missing)?.0.clone();
            }
        }
        Ok(())
    }

    /// The contents of a file somebody can open, to go with something else.
    fn attached(&self, me: &Me, field: &str, text: &str, eyes: &Eyes) -> Result<String> {
        let target: Target = text.parse()?;
        let found = self.find_open(me, &target, true)?;
        found.whole()?;
        let contents = self.storage.contents(&found.entry.id);
        let contents = contents.map_err(|e| self.wrong(e))?.it;
        let empty = || Error::bad_input(field, format!("{text} is not a file with contents"));
        let blob = contents.ok_or_else(empty)?;
        // Storing it again takes no room, and holds it for this node.
        let mut bytes = self.bytes_of(&found.place.id, &blob, 0, &Work::new())?;
        let held = self.storage.put_blob("attachments", &mut bytes);
        let held = held.map_err(|e| self.wrong(e))?;
        // Not the name it had, which can be a mark for something elsewhere.
        let id = held.blob().id.clone();
        eyes.hold(held);
        Ok(id)
    }

    /// Saves changes a device made while it was away.
    pub fn merge(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::Merge,
        work: &Work,
    ) -> Result<Merged> {
        at.whole()?;
        let known = self.drivers.get(&at.entry.kind)?;
        if known.kind.sync == SyncWay::File {
            return Err(Error::unsupported("merging into a file. Write it instead"));
        }
        let saved = self.change(me, by, &at.place.id, None, work, |me, now, eyes, cx| {
            let mut met = Merged {
                rev: 0,
                replaced: vec![],
                kept: vec![],
            };
            let kind = self.kind_of(&now.place, &now.entry)?;
            let mut outcome = Outcome::default();
            let mut shared = false;
            let mut left_out = Vec::new();
            for change in ask.changes.clone() {
                if let Some(of) = kind_of(&change) {
                    self.only_open(&kind, of)?;
                }
                shared |= !kind_of(&change).is_some_and(|of| eyes.is_personal(of));
                self.hold_blobs(me, now, &kind, &change, eyes)?;
                let kept = met.kept.len();
                let merged = self.merged(me, now, eyes, change.clone(), &ask, &mut met)?;
                outcome.changes.extend(merged);
                if met.kept.len() > kept {
                    left_out.push(change);
                }
            }
            // The driver was not asked, so it cannot say what happened.
            if shared && !outcome.changes.is_empty() {
                outcome.activity.push(Activity {
                    id: EDITED.into(),
                    by: None,
                    values: Fields::new(),
                });
            }
            if !left_out.is_empty() {
                // Whoever may not remove something hears that, and not that it was
                // kept.
                let mut all = outcome.clone();
                all.changes.extend(left_out);
                self.vet(cx, eyes, known, &kind, all, From::Device, work)?;
            }
            // Kept with the request. A device that asks again because the answer
            // got lost has to hear all of this as well.
            let wrong = |e| Error::broken(format!("an answer cannot be written: {e}"));
            outcome.reply = serde_json::to_value(&met).map_err(wrong)?;
            self.vet(cx, eyes, known, &kind, outcome, From::Device, work)
        })?;
        let wrong = |e| Error::broken(format!("an answer cannot be read: {e}"));
        Ok(Merged {
            rev: saved.rev,
            ..serde_json::from_value(saved.reply).map_err(wrong)?
        })
    }

    /// Finds the blobs a device uploaded for a change. One that the same record
    /// has or had is fine too. Any other has to be uploaded, also if this node
    /// has it already: it may be in something of somebody else's.
    fn hold_blobs(
        &self,
        me: &Me,
        now: &Found,
        kind: &Kind,
        change: &Change,
        eyes: &Eyes,
    ) -> Result<()> {
        let (Change::Put(record) | Change::Patch(record)) = change else {
            return Ok(());
        };
        let Some(def) = kind.record(&record.kind) else {
            return Ok(());
        };
        let mut before: Option<BTreeSet<String>> = None;
        for blob in def.blobs(&record.fields) {
            match self.uploads.find(me, blob) {
                Ok(held) => eyes.hold(held),
                Err(missing) => {
                    let known = match &before {
                        Some(known) => known,
                        None => before.insert(self.blobs_before(now, def, record, eyes)?),
                    };
                    if !known.contains(blob) {
                        return Err(missing);
                    }
                }
            }
        }
        Ok(())
    }

    /// Every blob that a record has or had.
    fn blobs_before(
        &self,
        now: &Found,
        def: &RecordDef,
        record: &Record,
        eyes: &Eyes,
    ) -> Result<BTreeSet<String>> {
        let there = eyes.one(&record.kind, &record.id)?.1;
        let history = self.history_of(now, eyes, &record.kind, &record.id)?;
        let fields = there.into_iter().map(|record| record.fields);
        let fields = fields.chain(history.into_iter().map(|was| was.before));
        let mut out = BTreeSet::new();
        for fields in fields {
            out.extend(def.blobs(&fields).into_iter().map(ToString::to_string));
        }
        Ok(out)
    }

    /// One change from a device, on top of what happened since. Whatever it sets
    /// stays, field by field, because it came last.
    fn merged(
        &self,
        me: &Me,
        now: &Found,
        eyes: &Eyes,
        change: Change,
        ask: &op::Merge,
        met: &mut Merged,
    ) -> Result<Option<Change>> {
        let Merged { replaced, kept, .. } = met;
        let (Change::Put(sent) | Change::Patch(sent)) = &change else {
            if let Change::Remove { kind, id } = &change {
                // Somebody else removed it as well.
                if eyes.one(kind, id)?.1.is_none() {
                    return Ok(None);
                }
                // An edit that this device did not know of is worth more. If the
                // device does not say which ones were its own, those of the same
                // person count as known.
                let history = self.history_of(now, eyes, kind, id)?;
                let unknown = |was: &nbk_store::Was| match &ask.mine {
                    Some(mine) => !mine.contains(&was.rev),
                    None => was.by.user.as_deref() != Some(me.id().as_str()),
                };
                if history.iter().any(|was| was.rev > ask.base && unknown(was)) {
                    let (kind, id) = (kind.clone(), id.clone());
                    kept.push(Ref::record(now.place.id.clone(), kind, id));
                    return Ok(None);
                }
                return Ok(Some(change));
            }
            return Err(Error::bad_input("changes", "only records can be merged"));
        };
        let Some(there) = eyes.one(&sent.kind, &sent.id)?.1 else {
            if matches!(change, Change::Put(_)) {
                return Ok(Some(change));
            }
            // Somebody removed what was edited here. The edit is worth more, so
            // the record comes back the way it was, with the edit in it.
            let history = self.history_of(now, eyes, &sent.kind, &sent.id)?;
            let Some(last) = history.into_iter().next() else {
                let what = format!("{} {}", sent.kind, sent.id);
                return Err(Error::not_found(what));
            };
            let mut record = sent.clone();
            for (field, value) in last.before {
                record.fields.entry(field).or_insert(value);
            }
            return Ok(Some(Change::Put(record)));
        };
        // What others changed since the device last looked.
        let history = self.history_of(now, eyes, &sent.kind, &sent.id)?;
        for was in history.iter().filter(|was| was.rev > ask.base) {
            for field in was.before.keys() {
                let (new, old) = (sent.fields.get(field), there.fields.get(field));
                let known = |r: &Replaced| r.field == *field && r.r#ref.part == part_of(sent);
                if new.is_some() && new != old && !replaced.iter().any(known) {
                    replaced.push(Replaced {
                        r#ref: Ref {
                            node: now.place.id.clone(),
                            part: part_of(sent),
                        },
                        field: field.clone(),
                        was: old.cloned().unwrap_or_default(),
                        by: self.who(&was.by),
                    });
                }
            }
        }
        Ok(Some(Change::Patch(sent.clone())))
    }

    /// Everything that happened to a record, as whoever looks knows it.
    pub fn history_of(
        &self,
        now: &Found,
        eyes: &Eyes,
        kind: &str,
        id: &str,
    ) -> Result<Vec<nbk_store::Was>> {
        let remove = Change::Remove {
            kind: kind.into(),
            id: id.into(),
        };
        let Change::Remove { id, .. } = eyes.stored(remove)? else {
            return Ok(vec![]);
        };
        let history = self.storage.history(&now.entry.id, kind, &id);
        let mut history = history.map_err(|e| self.wrong(e))?;
        for was in &mut history {
            was.before.remove(crate::drivers::OWNER);
        }
        Ok(history)
    }
}

fn part_of(record: &Record) -> Option<Part> {
    Some(Part::Record {
        kind: record.kind.clone(),
        id: record.id.clone(),
    })
}

/// What one save does to records, worked out before it is saved.
struct Step<'a> {
    cx: &'a Cx,
    eyes: &'a Eyes,
    known: &'a Known,
    kind: Arc<Kind>,
    /// Every record that is touched, as it was and as it will be.
    touched: BTreeMap<(String, String), Edit>,
    /// The changes, the way storage wants them.
    changes: Vec<Change>,
}

impl Step<'_> {
    /// Makes changes, after everything the core checks by itself.
    fn apply(&mut self, mut changes: Vec<Change>) -> Result<()> {
        let by = self.known.kind.defined_by.clone();
        let defines = |change: &Change| by.is_some() && kind_of(change) == by.as_deref();
        // What people define comes first, because the rest is checked by it.
        changes.sort_by_key(|change| !defines(change));
        let mut defined = false;
        for change in changes {
            if defined && !defines(&change) {
                self.define()?;
                defined = false;
            }
            defined |= defines(&change);
            self.one(&change)?;
            self.changes.push(self.eyes.stored(change)?);
        }
        if defined {
            self.define()?;
        }
        Ok(())
    }

    fn one(&mut self, change: &Change) -> Result<()> {
        let kind = self.kind.clone();
        let Some((of, id)) = record_of(change) else {
            if kind.sync != SyncWay::File || kind.holds_nodes {
                let why = format!("a {} has no contents of its own", kind.name);
                return Err(Error::broken(why));
            }
            return self.may_write();
        };
        let missing = || Error::broken(format!("{} has no records called {of}", kind.id));
        let def = kind.record(of).ok_or_else(missing)?;
        let key = (of.to_owned(), id.to_owned());
        if !self.touched.contains_key(&key) {
            let before = self.eyes.one(of, id)?.1;
            let after = before.clone();
            self.touched.insert(key.clone(), Edit { before, after });
        }
        let now = self.touched.get(&key).and_then(|edit| edit.after.clone());
        let adds = self.eyes.adds(of) && !matches!(change, Change::Remove { .. });
        if !adds && !self.eyes.is_personal(of) && !self.is_of(def, now.as_ref(), change) {
            self.may_write()?;
        }
        let gone = || Error::not_found(format!("{of} {id}"));
        let after = match change {
            Change::Put(record) => Some(record.clone()),
            Change::Patch(patch) => {
                let mut record = now.clone().ok_or_else(gone)?;
                record.fields.extend(patch.fields.clone());
                Some(record)
            }
            _ => {
                now.as_ref().ok_or_else(gone)?;
                None
            }
        };
        let after = match after {
            None => None,
            Some(mut record) => {
                let before = now.map(|record| record.fields).unwrap_or_default();
                check_change(&def.fields, &before, &record.fields)?;
                for field in &def.fields {
                    if let Some(value) = record.fields.get(&field.id) {
                        points_somewhere(&field.holds, value)
                            .map_err(|why| Error::bad_input(&field.id, why))?;
                    }
                }
                record.fields.retain(|_, value| !value.is_null());
                Some(record)
            }
        };
        if let Some(edit) = self.touched.get_mut(&key) {
            edit.after = after;
        }
        Ok(())
    }

    fn may_write(&self) -> Result<()> {
        if self.cx.caller.level < Level::Write {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        Ok(())
    }

    /// Whether a change is to something about the caller, before and after, such
    /// as their own vote. They may do that with Read.
    fn is_of(&self, def: &RecordDef, now: Option<&Record>, change: &Change) -> bool {
        let (Some(of), Some(me)) = (&def.of, self.cx.caller.user.as_deref()) else {
            return false;
        };
        let theirs = |record: &Record| record.text(of) == me;
        let was = now.is_none_or(theirs);
        match change {
            Change::Put(record) => was && theirs(record),
            Change::Patch(record) => {
                let stays = record
                    .fields
                    .get(of)
                    .is_none_or(|to| to.as_str() == Some(me));
                now.is_some_and(theirs) && stays
            }
            Change::Remove { .. } => now.is_some_and(theirs),
            Change::Contents(_) => false,
        }
    }

    /// Everything that is different after this step, each record once.
    fn edits(&self) -> Vec<Edit> {
        let all = self.touched.values();
        all.filter(|edit| edit.before != edit.after)
            .cloned()
            .collect()
    }

    /// Everything a node that acts for somebody goes by, after this step.
    fn goes_by(&self) -> Result<Vec<Record>> {
        let mut out = Vec::new();
        for by in &self.known.kind.acts_by {
            let touched = |id: &str| self.touched.get(&(by.clone(), id.to_owned()));
            let there = all(self.eyes, by)?.into_iter();
            out.extend(there.filter(|record| touched(&record.id).is_none()));
            let here = self.touched.iter().filter(|((of, _), _)| of == by);
            out.extend(here.filter_map(|(_, edit)| edit.after.clone()));
        }
        Ok(out)
    }

    /// Works out the kind again, now that what people define has changed.
    fn define(&mut self) -> Result<()> {
        let Some(by) = &self.known.kind.defined_by else {
            return Ok(());
        };
        let there = all(self.eyes, by)?.into_iter();
        let mut there: BTreeMap<_, _> = there.map(|r| (r.id.clone(), r)).collect();
        for ((of, id), edit) in &self.touched {
            if of == by {
                match &edit.after {
                    Some(record) => drop(there.insert(id.clone(), record.clone())),
                    None => drop(there.remove(id)),
                }
            }
        }
        let kind = defined(self.known, there.into_values().collect())?;
        self.kind = Arc::new(kind);
        Ok(())
    }
}

/// Every record of a type, by ID. For what people define, of which there is
/// little.
pub(crate) fn all(eyes: &Eyes, kind: &str) -> Result<Vec<Record>> {
    let mut query = Query::of(kind, 500);
    let mut out = Vec::new();
    loop {
        let page = eyes.several(&query)?.1;
        let full = page.len() == query.limit;
        query.after = page.last().map(|last| query.place(last));
        out.extend(page);
        if !full {
            return Ok(out);
        }
    }
}

pub(crate) fn defined(known: &Known, records: Vec<Record>) -> Result<Kind> {
    let ask = || Driver::kind(&*known.driver, &known.kind, &records);
    match catch_unwind(AssertUnwindSafe(ask)) {
        Ok(kind) => Ok(kind?),
        Err(panic) => {
            let (kind, said) = (&known.kind.name, crate::drivers::said(&*panic));
            Err(Error::broken(format!("{kind} panicked: {said}")))
        }
    }
}

fn there(eyes: &Eyes, kind: &str, id: &str) -> Result<Record> {
    let missing = || Error::not_found(format!("{kind} {id}"));
    eyes.one(kind, id)?.1.ok_or_else(missing)
}

/// Whether there is anything in it that somebody else could notice.
fn changes_something(vetted: &Vetted) -> bool {
    let outcome = &vetted.outcome;
    !outcome.changes.is_empty()
        || !outcome.activity.is_empty()
        || !outcome.wakes.is_empty()
        || !outcome.jobs.is_empty()
        || !vetted.notices.is_empty()
}

pub(crate) fn kind_of(change: &Change) -> Option<&str> {
    record_of(change).map(|(kind, _)| kind)
}

pub(crate) fn record_of(change: &Change) -> Option<(&str, &str)> {
    match change {
        Change::Put(record) | Change::Patch(record) => Some((&record.kind, &record.id)),
        Change::Remove { kind, id } => Some((kind, id)),
        Change::Contents(_) => None,
    }
}

/// Whether every value that should be a ref is one.
fn points_somewhere(holds: &Holds, value: &Value) -> std::result::Result<(), String> {
    match (holds, value) {
        (Holds::Node, Value::String(text)) => match text.parse::<Ref>() {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        (Holds::Many(one), Value::Array(all)) => all
            .iter()
            .try_for_each(|value| points_somewhere(one, value)),
        _ => Ok(()),
    }
}

/// Whether a sentence has a value for every place in it.
fn all_there(text: &str, values: &Fields) -> Result<()> {
    for name in text.split('{').skip(1) {
        let name = name.split('}').next().unwrap_or_default();
        if values.get(name).is_none_or(Value::is_null) {
            return Err(Error::broken(format!("{text:?} has no value for {name}")));
        }
    }
    Ok(())
}

/// About how many bytes a change adds. Older versions are kept, so what it
/// replaces does not count against that.
pub(crate) fn weight(outcome: &Outcome, held: &[nbk_store::Held]) -> u64 {
    let blobs: u64 = held.iter().map(|held| held.blob().bytes).sum();
    let records = outcome.changes.iter().filter_map(|change| match change {
        Change::Put(record) | Change::Patch(record) => Some(&record.fields),
        _ => None,
    });
    let text = records.map(|fields| serde_json::to_string(fields).map_or(0, |text| text.len()));
    blobs + text.sum::<usize>() as u64
}
