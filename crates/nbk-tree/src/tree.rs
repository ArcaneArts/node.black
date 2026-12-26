//! The tree itself: setting it up, and doing one operation after another.

use crate::access::is_steady_admin;
use crate::bag::Account;
use crate::drivers::{Drivers, Work};
use crate::find::Found;
use crate::people::{Me, Person, handle_for, said_name};
use crate::place::Place;
use crate::{Inner, Setup, TOP, USERS, live, not_yet, stored};
use nbk_core::*;
use nbk_driver::async_trait;
use nbk_store::{By, Create, Edit, Error as Stored, To};
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

/// The whole organization. Cheap to clone: every clone is the same tree.
#[derive(Clone)]
pub struct Tree(pub(crate) Arc<Inner>);

impl Tree {
    /// Opens what is in storage. Call this and everything else inside a tokio
    /// runtime.
    pub fn open(setup: Setup) -> Result<Self> {
        let inner = Inner {
            drivers: Drivers::new(&setup)?,
            started: (setup.clock)(),
            storage: setup.storage,
            kinds: setup.kinds,
            clock: setup.clock,
            patience: setup.patience,
            trouble: crate::disk::without_echoes(setup.trouble),
            places: Default::default(),
            people: Default::default(),
            uploads: Default::default(),
            live: live::Live::new(),
            calls: Default::default(),
            sharing: Default::default(),
            defined: Default::default(),
            runs: Default::default(),
            listening: Default::default(),
            reach: Default::default(),
            salt: Default::default(),
            turns: Default::default(),
            passages: Default::default(),
            statuses: Default::default(),
            choosing: Default::default(),
            index: Default::default(),
            safe: Default::default(),
            away: Default::default(),
            disk: crate::disk::Watched::new(),
            this_start: crate::ids::key("start")?,
            mark_key: Default::default(),
            this: Default::default(),
        };
        let inner = Arc::new(inner);
        let _ = inner.this.set(Arc::downgrade(&inner));
        inner.start_listening()?;
        inner.meet_everybody()?;
        inner.read_statuses()?;
        Ok(Self(inner))
    }

    /// Whether there is no organization in here yet.
    pub fn is_new(&self) -> bool {
        matches!(self.0.top(), Err(Error::Refused { .. }))
    }

    /// A way in for whoever starts the server, as long as nobody who is Admin of
    /// everything can sign in. The first time it makes the organization, with its
    /// first person. Whoever has the code can still name both of them, with
    /// [`begin`](Accounts::begin). If this was interrupted, doing it again finishes
    /// it.
    ///
    /// [`Error::Refused`] if there is an Admin who can sign in. Then only they let
    /// somebody in.
    pub async fn found(&self, name: &str, first: &str) -> Result<Invitation> {
        let (name, first) = (name.to_owned(), first.to_owned());
        self.wait(move |tree, _| tree.found(&name, &first)).await
    }

    /// An invitation for one person, whoever they are. Only for whoever runs the
    /// server and can read everything on it anyway, such as for the only Admin,
    /// who lost every way in. No door may offer this.
    pub async fn let_in(&self, who: &str) -> Result<Invitation> {
        let who = who.to_owned();
        self.wait(move |tree, _| {
            let person = tree.person(&who)?;
            if person.account.state == UserState::Off {
                let why = format!("{} is turned off", person.account.name);
                return Err(Error::refused(why));
            }
            tree.invitation(&person.id, 1, &tree.nobody(), None)
        })
        .await
    }

    /// Runs something on a thread that may wait. If a driver hangs in there, it
    /// is left behind, and whatever it does later is not saved.
    pub(crate) async fn wait<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner, &Work) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tree, now) = (self.0.clone(), Arc::new(Work::new()));
        let doing = now.clone();
        let mut done = tokio::task::spawn_blocking(move || work(&tree, &doing));
        // A driver that waits forever is stopped sooner than this. One that never
        // pauses cannot be stopped at all.
        let more = Duration::from_millis(500);
        loop {
            tokio::select! {
                done = &mut done => return done.unwrap_or_else(|e| {
                    (self.0.trouble)(&format!("an operation panicked: {e}"));
                    Err(Error::broken("the server made a mistake"))
                }),
                () = tokio::time::sleep(Duration::from_millis(250)) => {
                    if now.give_up(more) {
                        return Err(Error::Unavailable { what: "the driver".into() });
                    }
                }
            }
        }
    }
}

impl Inner {
    fn found(&self, name: &str, first: &str) -> Result<Invitation> {
        check_name(name)?;
        let by = self.nobody();
        for (id, parent, name, kind) in [
            (TOP, None, name, &self.kinds.top),
            (USERS, Some(TOP), "avatars", &self.kinds.users),
        ] {
            let made = self.storage.create(Create {
                id: id.into(),
                parent: parent.map(str::to_owned),
                name: name.into(),
                kind: self.drivers.get(kind)?.stored.clone(),
                by: by.clone(),
                outcome: Default::default(),
                blobs: vec![],
                also: vec![],
                said: vec![],
                tell: vec![],
                dated: None,
            });
            match made {
                Ok(_) => {}
                // It was there already.
                Err(Stored::Refused { .. }) if self.storage.entry(id).is_ok() => {}
                Err(e) => return Err(self.wrong(e)),
            }
        }
        self.places.forget();
        let everybody = self.everybody();
        let top = stored::id(TOP)?;
        let admins = self.place(&top)?.0.shares.clone();
        let admins = admins.iter().filter(|(_, share)| is_steady_admin(**share));
        let admins: Vec<_> = admins.filter_map(|(id, _)| everybody.all.get(id)).collect();
        if admins.iter().any(|person| person.can_sign_in()) {
            return Err(Error::refused("somebody here can sign in already"));
        }
        let able = |p: &&&Arc<Person>| p.account.state != UserState::Off;
        if let Some(admin) = admins.iter().find(able) {
            return self.invitation(&admin.id, 7, &by, None);
        }
        if !self.nobody_came() {
            let why = "nobody here can sign in and is Admin of everything";
            return Err(Error::refused(why));
        }
        let person = match everybody.all.values().next() {
            Some(person) => person.clone(),
            None => {
                let account = Account {
                    name: first.to_owned(),
                    state: UserState::New,
                    never_came: false,
                    left: None,
                    picture: None,
                    email: None,
                    zone: None,
                    zone_chosen: false,
                    invited: None,
                    invited_by: None,
                    maker: None,
                    connections: vec![],
                    way_in: WayIn::default(),
                    came: by.at,
                    before: None,
                    secrets: BTreeMap::new(),
                };
                let handle = handle_for(first);
                self.make_user(&handle, account, None, &by)?
            }
        };
        let (place, entry) = self.place(&top)?;
        let share = Share {
            level: Level::Admin,
            only_here: false,
            until: None,
        };
        let to = To::Share {
            user: person.id.to_string(),
            share: Some(stored::share(share)),
        };
        let alone = self.alone();
        self.edit(&place, &by, entry.rev, to)?;
        drop(alone);
        self.invitation(&person.id, 7, &by, None)
    }

    /// Names the organization and its first person, while nobody has come yet.
    pub(crate) fn begin(&self, code: &str, name: &str, first: &str) -> Result<User> {
        let name = name.trim();
        check_name(name).map_err(|e| match e {
            Error::BadInput { why, .. } => Error::bad_input("organization", why),
            other => other,
        })?;
        let first = said_name(first)?;
        let alone = self.alone();
        let person = self.invited(code)?;
        if !self.nobody_came() {
            return Err(Error::refused("somebody has signed in here already"));
        }
        let by = self.nobody();
        let mut edits = Vec::new();
        let mut edit = |place: &Place, base: Rev, to: To| {
            edits.push(Edit {
                node: place.id.to_string(),
                by: by.clone(),
                base,
                to,
                said: vec![],
                tell: vec![],
            });
        };
        let (top, entry) = self.place(&stored::id(TOP)?)?;
        if entry.name != name {
            let (parent, name) = (String::new(), name.to_owned());
            edit(&top, entry.rev, To::Place { parent, name });
        }
        let (place, entry) = self.place(&person.id)?;
        let handle = handle_for(&first);
        if entry.name != handle {
            let (parent, name) = (USERS.to_owned(), handle);
            edit(&place, entry.rev, To::Place { parent, name });
        }
        let mut bag = place.bag.clone();
        if let Some(account) = &mut bag.user {
            account.name = first;
        }
        if bag != place.bag {
            edit(&place, entry.rev, To::Settings(bag.write()?));
        }
        if !edits.is_empty() {
            self.edit_all(edits)?;
        }
        drop(alone);
        let person = self.meet_again(&person.id)?;
        self.live.people_changed();
        Ok(person.user())
    }

    /// Does one operation. Everything a door can ask for comes through here.
    pub(crate) fn run(
        &self,
        caller: &Caller,
        request: Request,
        bytes: Option<Bytes>,
        work: &Work,
    ) -> Result<Answer> {
        let mut me = self.me_or_link(caller)?;
        if self.follow_zone(&me, &request.op) {
            me = self.me_or_link(caller)?;
        }
        self.run_as(&me, request, bytes, work)
    }

    /// The same for a driver that looks around for somebody. It gets what they
    /// can open, and nothing changes.
    pub(crate) fn look_for(&self, caller: &Caller, op: Op, work: &Work) -> Result<Answer> {
        let looks = op.about().does == Does::Looks && op.about().body != Body::Events;
        if !looks && !matches!(op, Op::Call(_)) {
            let why = format!("{} while looking around", op.about().id);
            return Err(Error::unsupported(why));
        }
        // Somebody showed who they are to open one thing, and not so that a driver
        // could look into others for them.
        let caller = Caller {
            proved: None,
            ..caller.clone()
        };
        let me = Me {
            looking: true,
            ..self.me(&caller)?
        };
        self.run_as(&me, Request::from(op), None, work)
    }

    fn run_as(
        &self,
        me: &Me,
        request: Request,
        bytes: Option<Bytes>,
        work: &Work,
    ) -> Result<Answer> {
        // Everybody who has a link shares it. With an ID that somebody else comes up
        // with as well, they would get the answer to that.
        let short = |id: &String| id.chars().count() < 16;
        if me.is_link() && request.id.as_ref().is_some_and(short) {
            let why = "needs at least 16 random letters";
            return Err(Error::bad_input("request", why));
        }
        // What a stranger does with a link, nobody here has done. It is noted as
        // "Somebody with a link", and not as the person who made the link.
        let by = me.by(request.id.as_deref());
        if let Some(before) = self.done_before(me, &by, &request.op)? {
            return Ok(before);
        }
        let op = me.ai.then(|| request.op.clone());
        let done = self.gate(me, &request.op);
        let done = done.and_then(|at| self.act(me, &by, request.op, at, bytes, work));
        if let (Some(op), Err(e)) = (op, &done) {
            self.refused(me, &op, e);
        }
        match (done, &me.really) {
            // They could show who they are as often as they like.
            (Err(Error::Prove), Some(_)) => {
                let why = "you are acting as somebody else, and only they can open this";
                Err(Error::refused(why))
            }
            (done, _) => done,
        }
    }

    /// Only an AI is let off asking for access by itself. Whoever can give it
    /// hears that it ran into something.
    pub(crate) fn refused(&self, me: &Me, op: &Op, e: &Error) {
        // Something that looks around for them is not them asking.
        if let (true, Error::NoAccess { needs }) = (me.ai && !me.looking, e) {
            // If it is closed, they only hear that. Whoever decides hears what it
            // was for.
            let needs = match op.about().needs {
                Needs::Level(level) => level.max(*needs),
                _ => *needs,
            };
            self.ran_into(me, op, needs);
        }
    }

    /// What every operation has to pass. It goes by the list of operations, so
    /// one that is added there is checked here from the start.
    pub(crate) fn gate(&self, me: &Me, op: &Op) -> Result<Option<Found>> {
        // A picture that a thing looks like is a part of looking at it. Which one that
        // is, is known once the thing is found.
        let picture = match op {
            Op::Read(it) if it.rev.is_none() && it.r#as.is_none() => it.blob.as_deref(),
            _ => None,
        };
        if me.is_link() && picture.is_none() {
            self.may_by_link(me, op)?;
        }
        let at = match op.target() {
            None => None,
            Some(target) => Some(match picture {
                // A link can look like something of its own, and that is not where it
                // leads.
                Some(blob) => {
                    let own = self.find(me, target, false)?;
                    let look = own.place.look.picture.as_deref();
                    match own.part.is_none() && look == Some(blob) {
                        true => own,
                        false => self.find(me, target, true)?,
                    }
                }
                None => self.find(me, target, follows(op))?,
            }),
        };
        let looks_so =
            |at: &Found| at.part.is_none() && at.place.look.picture.as_deref() == picture;
        if me.is_link() && picture.is_some() && !at.as_ref().is_some_and(looks_so) {
            self.may_by_link(me, op)?;
        }
        let has = |level: Option<Level>, needs: Level| match level >= Some(needs) {
            true => Ok(()),
            false => Err(Error::NoAccess { needs }),
        };
        let level = at.as_ref().and_then(|at| at.level);
        // Everybody here may see what everybody looks like.
        if let (Op::Read(it), Some(found)) = (op, &at)
            && found.part.is_none()
            && let (Some(account), Some(_)) = (&found.place.bag.user, &it.blob)
            && account.picture == it.blob
        {
            return Ok(at);
        }
        if let Some(at) = &at {
            // For whoever cannot open it, that is all there is to say. Anything
            // more would tell what is there. Whoever looks after the folder above
            // sees that it is there, and decides how much it may take up.
            let above = at.place.above.as_deref();
            let from = match op.about().needs {
                Needs::Above => above.and_then(|above| me.level(above)).max(level),
                _ => level,
            };
            has(from, Level::Read)?;
            // A record is for people. Somebody with a link does not even hear
            // whether there is one with this ID.
            if me.is_link() && at.part.is_some() {
                has(None, Level::Read)?;
            }
            // An action is only for what the link itself leads to, and not for one
            // that happens to be in a folder.
            if let (true, Op::Call(it)) = (me.is_link(), op) {
                let known = self.drivers.get(&at.entry.kind)?;
                let action = known.kind.action(&it.action);
                let open = action.is_some_and(|action| action.by_link);
                if !open || me.link() != Some(&at.place.id) {
                    has(None, Level::Read)?;
                }
            }
            self.not_closed(op, at)?;
            self.not_in_the_trash(me, op, at)?;
        }
        match op.about().needs {
            Needs::SignIn | Needs::Account => {}
            Needs::Level(needs) => has(level, needs)?,
            // The action says how much it needs. Seeing it is the least.
            Needs::Action => has(level, Level::Read)?,
            Needs::Above => at
                .iter()
                .try_for_each(|at| self.runs_above(me, &at.place))?,
            Needs::Users => {
                if !self.manages_users(me)? {
                    has(None, Level::Admin)?;
                }
            }
            Needs::Top => self.needs_top(me)?,
        }
        Ok(at)
    }

    /// What somebody who only has a link may do besides looking: use the actions
    /// that a driver opens to strangers, and send a file for one.
    fn may_by_link(&self, me: &Me, op: &Op) -> Result<()> {
        let sends = |action: &nbk_driver::ActionDef| {
            let file = |field: &nbk_driver::FieldDef| match &field.holds {
                nbk_driver::Holds::Many(one) => **one == nbk_driver::Holds::Blob,
                one => *one == nbk_driver::Holds::Blob,
            };
            action.by_link && action.input.iter().any(file)
        };
        match op {
            // Which action, and on what, is looked at once it is found.
            Op::Call(_) => return Ok(()),
            Op::Upload(_) => {
                let to = me.link().and_then(|to| self.place(to).ok());
                if let Some((to, entry)) = to.filter(|(to, _)| me.sees(to))
                    && self
                        .drivers
                        .get(&entry.kind)?
                        .kind
                        .actions
                        .iter()
                        .any(sends)
                {
                    return to.in_trash().map_or(Ok(()), |_| only_looks(op));
                }
            }
            _ => {}
        }
        only_looks(op)
    }

    /// A record that only its driver reads is not there for any operation, whether
    /// or not there is one with this ID. An action of the driver may take it.
    fn not_closed(&self, op: &Op, at: &Found) -> Result<()> {
        let Some(Part::Record { kind, id }) = at.part.as_ref() else {
            return Ok(());
        };
        let known = self.drivers.find(&at.entry.kind);
        let closed = known.and_then(|known| known.kind.record(kind));
        match closed.is_some_and(|def| def.closed) && !matches!(op, Op::Call(_)) {
            true => Err(Error::not_found(format!("{kind} {id}"))),
            false => Ok(()),
        }
    }

    pub(crate) fn act(
        &self,
        me: &Me,
        by: &By,
        op: Op,
        at: Option<Found>,
        bytes: Option<Bytes>,
        work: &Work,
    ) -> Result<Answer> {
        // The gate has found it, if the operation is about something.
        let at = || at.ok_or_else(|| Error::broken("an operation about nothing"));
        Ok(match op {
            Op::Get(_) => Answer::Get(self.get(me, &at()?, work)?),
            Op::Describe(_) => Answer::Describe(self.describe(me, &at()?)?),
            Op::List(it) => Answer::List(self.list(me, &at()?, it, work)?),
            Op::Search(it) => Answer::Search(self.search(me, it)?),
            Op::Suggest(it) => Answer::Suggest(self.suggest(me, it)?),
            Op::Kinds(_) => Answer::Kinds(self.drivers.manifests.clone()),
            Op::Create(it) => Answer::Create(self.create(me, by, &at()?, it, bytes, work)?),
            Op::Link(it) => Answer::Link(self.link(me, by, &at()?, it)?),
            Op::Move(it) => Answer::Move(self.move_node(me, by, &at()?, it)?),
            Op::Customize(it) => Answer::Customize(self.customize(me, by, &at()?, &it)?),
            Op::GetSettings(_) => Answer::GetSettings(self.settings(&at()?)?),
            Op::SetSettings(it) => {
                Answer::SetSettings(self.set_settings(me, by, &at()?, it, work)?)
            }

            Op::Read(it) => Answer::Read(self.read_text(me, &at()?, &it, work)?),
            Op::Write(it) => Answer::Write(self.write(me, by, &at()?, it, bytes, work)?),
            Op::Upload(it) => Answer::Upload(self.upload(me, it, bytes)?),
            Op::GetRecord(_) => Answer::GetRecord(self.get_record(me, &at()?, work)?),
            Op::Records(it) => Answer::Records(self.query(me, &at()?, it.query, work)?),
            Op::CountRecords(it) => Answer::CountRecords(self.tally(me, &at()?, &it)?),
            Op::Call(it) => Answer::Call(self.call(me, by, &at()?, it, work)?),
            Op::CallAll(it) => Answer::CallAll(self.call_all(me, by, &at()?, it, work)?),
            Op::Merge(it) => Answer::Merge(self.merge(me, by, &at()?, it, work)?),
            Op::GetStatus(_) => Answer::GetStatus(self.status(me, &at()?, work)?),

            Op::MakeLink(it) => Answer::MakeLink(self.make_link(me, &at()?, it, by)?),
            Op::EndLink(it) => Answer::EndLink(self.end_link(&at()?, &it.id, by)?),
            // Done by whoever stands around the tree, with the operations of the
            // tree. See `nbk-import`.
            Op::ReadExport(_) | Op::Imports(_) | Op::RunImport(_) | Op::StopImport(_) => {
                return Err(Error::unsupported("bringing things in"));
            }

            // The same. See `nbk-dial`, and `nbk-jobs` for the others.
            Op::JoinCode(_) | Op::Programs(_) | Op::CutOff(_) | Op::Uses(_) | Op::EndUse(_) => {
                return Err(Error::unsupported("programs that dial in"));
            }
            Op::StartJob(_)
            | Op::Jobs(_)
            | Op::GetJob(_)
            | Op::JobOutput(_)
            | Op::StopJob(_)
            | Op::RunJobAgain(_) => return Err(Error::unsupported("jobs")),
            Op::RunCommand(_)
            | Op::Terminals(_)
            | Op::SeeScreen(_)
            | Op::UseScreen(_)
            | Op::Copy(_)
            | Op::Copies(_)
            | Op::StopCopy(_) => {
                return Err(Error::unsupported("using computers"));
            }

            // The same. See `nbk-near`.
            Op::Meet(_) | Op::Near(_) | Op::PieceHashes(_) | Op::MayGive(_) => {
                return Err(Error::unsupported("devices in the same network"));
            }

            Op::GetAccess(_) => Answer::GetAccess(self.get_access(me, &at()?)?),
            Op::Share(it) => Answer::Share(self.share(me, by, &at()?, it)?),
            Op::Unshare(it) => Answer::Unshare(self.unshare(me, by, &at()?, &it)?),
            Op::Limit(it) => Answer::Limit(self.limit(me, by, &at()?, it.on)?),

            Op::GetMe(_) => Answer::GetMe(self.get_me(me)?),
            Op::Avatars(it) => Answer::Avatars(self.users(it)),
            Op::SetStatus(it) => Answer::SetStatus(self.set_status(me, it)?),
            Op::AddAvatar(it) => Answer::AddAvatar(self.add_avatar(me, it, by)?),
            Op::SetAvatar(it) => Answer::SetAvatar(self.set_avatar(me, it, by)?),
            Op::Invite(it) => Answer::Invite(self.invite(me, it, by)?),
            Op::TurnAvatar(it) => Answer::TurnAvatar(self.turn_avatar(it, by)?),
            Op::Connections(it) => Answer::Connections(self.connections(me, it)?),
            Op::Connect(it) => Answer::Connect(self.add_connection(me, it, by)?),
            Op::TakeWayIn(it) => Answer::TakeWayIn(self.take_way_in(me, it, by)?),
            Op::AddSshKey(it) => Answer::AddSshKey(self.add_ssh_key(me, it, by)?),
            Op::SetConnection(it) => Answer::SetConnection(self.set_connection(me, it, by)?),

            Op::Here(_) => Answer::Here(self.here(&at()?)),
            Op::Arrive(it) => Answer::Arrive(self.arrive(me, &at()?, it)?),
            Op::Visit(_) => Answer::Visit(self.visit(me, &at()?)?),
            Op::Leave(it) => Answer::Leave(self.leave(me, &it)),
            Op::Signal(it) => Answer::Signal(self.signal(me, &at()?, it)?),
            Op::Calls(_) => Answer::Calls(self.calls(me)?),
            Op::JoinCall(it) => Answer::JoinCall(self.join_call(me, &at()?, it)?),
            Op::LeaveCall(it) => Answer::LeaveCall(self.leave_call(me, &it)?),
            Op::SignalCall(it) => Answer::SignalCall(self.signal_call(me, &at()?, it)?),
            Op::Watch(_) => {
                let why = "watching over a connection that ends with the answer";
                return Err(Error::unsupported(why));
            }

            Op::UploadPart(_) => return not_yet("uploading in parts"),
            Op::RecordChanges(it) => {
                Answer::RecordChanges(self.record_changes(me, &at()?, &it, work)?)
            }
            Op::Find(it) => Answer::Find(self.find_nodes(me, &it)?),
            Op::Shared(it) => Answer::Shared(self.shared(me, &it)?),
            Op::Given(it) => Answer::Given(self.given(me, &it)?),
            Op::Trash(it) => Answer::Trash(self.trash(me, by, &at()?, it.base)?),
            Op::ListTrash(it) => Answer::ListTrash(self.list_trash(me, &it)?),
            Op::Restore(it) => Answer::Restore(self.restore(me, by, &at()?, &it)?),
            Op::Delete(_) => Answer::Delete(self.delete(me, by, &at()?)?),
            Op::SetQuota(it) => Answer::SetQuota(self.set_quota(me, by, &at()?, it.bytes)?),
            Op::GetUsage(_) => Answer::GetUsage(self.usage(me, &at()?)?),
            Op::History(it) => Answer::History(self.history(me, &at()?, &it, work)?),
            Op::Activity(it) => Answer::Activity(self.activity(me, &it)?),
            Op::Changes(it) => Answer::Changes(self.changes(me, &it)?),
            Op::Opened(it) => Answer::Opened(self.opened(&it, &at()?, me)?),
            Op::OpenedBy(it) => Answer::OpenedBy(self.opened_by(me, &it)?),
            Op::OpenedIn(it) => Answer::OpenedIn(self.opened_in(me, &it)?),
            Op::Undo(it) => Answer::Undo(self.undo(me, by, &it, work)?),
            Op::UndoSince(it) => Answer::UndoSince(self.undo_since(me, by, &it, work)?),

            Op::Backlinks(it) => Answer::Backlinks(self.backlinks(me, &at()?, &it)?),
            Op::AllowServers(it) => Answer::AllowServers(self.allow_servers(me, by, it.servers)?),
            Op::GetBackups(_) => {
                let backups = self.safekeeping(me)?.backups();
                Answer::GetBackups(backups.map_err(Error::broken)?)
            }
            Op::BackupNow(_) => {
                let asked = self.safekeeping(me)?.make_one();
                asked.map_err(Error::broken)?;
                Answer::BackupNow(Done {})
            }
            Op::AddBackup(it) => {
                let safe = self.safekeeping_of(me)?;
                safe.add(it)?;
                Answer::AddBackup(safe.backups().map_err(Error::broken)?)
            }
            Op::RemoveBackup(it) => {
                let safe = self.safekeeping_of(me)?;
                safe.remove(&it.path)?;
                Answer::RemoveBackup(safe.backups().map_err(Error::broken)?)
            }
            Op::SetSecret(it) => {
                self.type_secret(me, by, &at()?, &it)?;
                Answer::SetSecret(Done {})
            }
            Op::AskAccess(it) => Answer::AskAccess(self.ask_access(me, &it)?),
            Op::RefuseAccess(it) => Answer::RefuseAccess(self.refuse(me, &at()?, &it.user)?),
            Op::RemoveAvatar(it) => Answer::RemoveAvatar(self.remove_avatar(me, by, &it)?),
            Op::Comments(it) => Answer::Comments(self.comments(me, &at()?, &it, work)?),
            Op::Comment(it) => Answer::Comment(self.comment(me, by, &at()?, it, work)?),
            Op::SetComment(it) => {
                Answer::SetComment(self.set_comment(me, by, &at()?, &it, work)?)
            }
            Op::React(it) => Answer::React(self.react(me, by, &at()?, &it, work)?),
            Op::Resolve(it) => Answer::Resolve(self.resolve(me, by, &at()?, &it, work)?),
            Op::Notices(it) => Answer::Notices(self.notices(me, &it)?),
            Op::SeeNotices(it) => {
                Answer::SeeNotices(self.see_notices(me, it.ids, it.kinds.as_deref())?)
            }
            Op::ReadNotice(it) => Answer::ReadNotice(self.read_notice(me, &it.id)?),
            Op::GetNoticeSettings(_) => Answer::GetNoticeSettings(self.notice_settings(me)?),
            Op::SetQuiet(it) => Answer::SetQuiet(self.set_quiet(me, it)?),
            Op::GetChoices(_) => Answer::GetChoices(self.get_choices(me)?),
            Op::SetChoices(it) => Answer::SetChoices(self.set_choices(me, it)?),
            Op::SetDefaults(it) => Answer::SetDefaults(self.set_defaults(me, by, it)?),
            Op::Silence(it) => Answer::Silence(self.silence(me, &at()?, it.tell)?),
        })
    }
}

/// Whether an operation on a link is about what it leads to. The ones that
/// change the tree are about the link itself.
fn follows(op: &Op) -> bool {
    !matches!(
        op,
        Op::Get(_) | Op::Move(_) | Op::Customize(_) | Op::Trash(_) | Op::Restore(_) | Op::Delete(_)
    )
}

/// What anybody may do who only has a link: look at what is there now, and take it
/// along. What it said before may be the reason why it was changed.
fn only_looks(op: &Op) -> Result<()> {
    match op {
        Op::Get(_) | Op::List(_) => Ok(()),
        Op::Read(read) if read.rev.is_none() && read.blob.is_none() => Ok(()),
        _ => {
            let needs = Level::Read;
            Err(Error::NoAccess { needs })
        }
    }
}

#[async_trait]
impl Core for Tree {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let caller = caller.clone();
        self.wait(move |tree, work| tree.run(&caller, request, None, work))
            .await
    }

    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer> {
        if request.op.about().body != Body::BytesIn {
            let id = request.op.about().id;
            return Err(Error::unsupported(format!("bytes with {id}")));
        }
        let caller = caller.clone();
        self.wait(move |tree, work| tree.run(&caller, request, Some(bytes), work))
            .await
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: op::Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        let caller = caller.clone();
        let request = Request {
            op: write.into(),
            id: Some(id),
        };
        let done = self.wait(move |tree, work| {
            tree.run_as(&tree.me_late(&caller)?, request, Some(bytes), work)
        });
        match done.await? {
            Answer::Write(entry) => Ok(entry),
            _ => Err(Error::broken("writing got the answer of something else")),
        }
    }

    async fn open(&self, caller: &Caller, read: op::Read) -> Result<(Contents, Bytes)> {
        let caller = caller.clone();
        self.wait(move |tree, work| {
            let me = tree.me_or_link(&caller)?;
            let op = Op::from(read.clone());
            let at = tree.gate(&me, &op);
            let at = at.inspect_err(|e| tree.refused(&me, &op, e))?;
            let at = at.ok_or_else(|| Error::broken("reading nothing"))?;
            tree.read(&me, &at, &read, work)
        })
        .await
    }

    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        self.pass_on(caller, node, ask).await
    }

    async fn watch(&self, caller: &Caller, watch: op::Watch) -> Result<Box<dyn Events>> {
        live::watch(self.clone(), caller.clone(), watch).await
    }
}

impl Inner {
    /// This tree, for something that outlives a borrow.
    pub(crate) fn arc(&self) -> Arc<Self> {
        let this = self.this.get().and_then(std::sync::Weak::upgrade);
        this.expect("it is set before anybody can ask")
    }

    /// What is in the trash can be looked at by whoever may put it back, and
    /// nothing else can be done with it.
    fn not_in_the_trash(&self, me: &Me, op: &Op, at: &Found) -> Result<()> {
        let fine = matches!(op, Op::Trash(_) | Op::Restore(_) | Op::Delete(_));
        match op.about().does == Does::Changes && !fine {
            true => at.in_use(me),
            false => Ok(()),
        }
    }

    /// Waits until nobody saves anything or changes who has access, and keeps it
    /// that way. For whatever changes who can open what.
    ///
    /// Take this or [`along`](Inner::along) once, around the last look at whether
    /// somebody may and the save. Never call a driver meanwhile.
    pub(crate) fn alone(&self) -> Alone<'_> {
        Alone(self.sharing.write().unwrap_or_else(PoisonError::into_inner))
    }

    /// Keeps who has access the way it is, next to others who save something. For
    /// whatever else is saved.
    pub(crate) fn along(&self) -> RwLockReadGuard<'_, ()> {
        self.sharing.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at a node again, right before something is saved. By now, whoever
    /// asked may have less than when they did, or nothing. Hold one of the two
    /// locks, so that it stays like this until it is saved.
    pub(crate) fn again(&self, me: &Me, id: &NodeId, needs: Level) -> Result<(Me, Found)> {
        let me = self.me_again(me)?;
        let (place, entry) = self.place(id)?;
        let level = me.level(&place);
        if level < Some(needs) {
            let needs = if level.is_none() { Level::Read } else { needs };
            return Err(Error::NoAccess { needs });
        }
        let at = Found {
            place,
            entry,
            part: None,
            level,
        };
        Ok((me, at))
    }
}

/// Nobody else saves anything as long as this is there.
pub(crate) struct Alone<'a>(
    #[expect(dead_code, reason = "it is only held")] RwLockWriteGuard<'a, ()>,
);
