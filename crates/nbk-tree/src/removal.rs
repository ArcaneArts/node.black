//! Removing a user, and taking that back.
//!
//! What they had goes to somebody else as one folder. Their account stays behind
//! in the trash, where nobody can open it, because its ID is on everything they
//! ever did. So history still has their name.

use crate::people::{Me, Person};
use crate::place::Place;
use crate::{Inner, TOP, USERS, ids, stored};
use nbk_core::*;
use nbk_driver::{Value, json};
use nbk_store::{By, Changed, Edit, Entry as Stored, Line, To};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Users who were removed, by ID.
const LEFT: &str = "left";
/// How often to try again if something changes at the same moment.
const TRIES: usize = 10;

/// How a user was removed.
#[derive(Serialize, Deserialize)]
struct Left {
    request: String,
    /// The folder with what they had.
    folder: Option<NodeId>,
    answer: Removal,
    /// How it was taken back, if it was, and by which request.
    #[serde(default)]
    back: Option<(String, BroughtBack)>,
}

/// Everything that has to happen, worked out before any of it does.
struct Plan {
    edits: Vec<Edit>,
    answer: Removal,
}

/// What came of taking a removal back.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct BroughtBack {
    /// The changes it was made of.
    pub done: Vec<i64>,
    pub by: Vec<i64>,
    pub skipped: Vec<Skipped>,
}

impl Inner {
    pub fn remove_user(&self, me: &Me, by: &By, ask: &op::RemoveUser) -> Result<Removal> {
        if let Some(before) = self.removed_before(by, &ask.user)? {
            return Ok(before);
        }
        let (user, to) = (self.person(&ask.user)?, self.person(&ask.to)?);
        if user.id == *me.id() || Some(&user.id) == me.really.as_ref() {
            return Err(Error::refused("somebody else has to remove you"));
        }
        if to.id == user.id || to.account.avatar || to.account.state == UserState::Off {
            let why = "choose another person, who can use their account";
            return Err(Error::bad_input("to", why));
        }
        let _alone = self.alone();
        // Again, now that nobody else is changing who may do what.
        self.needs_top(&self.me(&me.caller)?)?;
        self.keeps_an_admin(&*self.top()?, |other| *other != user.id)?;
        if ask.preview {
            return Ok(self.plan_removal(me, by, &user, &to, None)?.answer);
        }
        let by = By {
            // Taking it back starts from the changes this request made.
            request: Some(match &by.request {
                Some(request) => request.clone(),
                None => format!("{}/{}", me.id(), ids::record(by.at)?),
            }),
            ..by.clone()
        };
        let mut folder = None;
        for _ in 0..TRIES {
            if folder.is_none() && !self.all_in(&user.id)?.is_empty() {
                folder = Some(self.folder_from(&user, &to, &by)?);
            }
            let mut plan = self.plan_removal(me, &by, &user, &to, folder.as_ref())?;
            let left = Left {
                request: by.request.clone().unwrap_or_default(),
                folder: folder.clone(),
                answer: plan.answer.clone(),
                back: None,
            };
            let wrong = |e| Error::broken(format!("a removal cannot be written: {e}"));
            let left = serde_json::to_value(&left).map_err(wrong)?;
            // It says nothing for as long as they are still here.
            self.keep(LEFT, user.id.to_string(), None, Some(left))?;
            match self.edit_all(plan.edits) {
                Err(Error::Conflict { .. }) => continue,
                other => other?,
            };
            self.meet_everybody()?;
            self.let_go(&user.id)?;
            self.live.accounts_changed();
            self.live.people_changed();
            self.live.told(vec![to.id.to_string()]);
            if let Some(folder) = &folder {
                self.take_what_came_late(&user.id, folder, &by)?;
                plan.answer.folder = Some(self.entry_now(me, folder)?);
            }
            return Ok(plan.answer);
        }
        let what = user.account.name.clone();
        Err(Error::Conflict {
            what,
            current: None,
        })
    }

    /// The answer, if this very request has removed them already.
    fn removed_before(&self, by: &By, user: &str) -> Result<Option<Removal>> {
        let Some(request) = &by.request else {
            return Ok(None);
        };
        let everybody = self.everybody();
        for person in everybody.left.values() {
            if person.id.as_str() != user && person.handle != user {
                continue;
            }
            if let Some(left) = self.how_left(&person.id)?
                && left.request == *request
            {
                return Ok(Some(left.answer));
            }
        }
        Ok(None)
    }

    fn how_left(&self, user: &NodeId) -> Result<Option<Left>> {
        let kept = self.storage.kept(LEFT, user.as_str());
        let kept = kept.map_err(|e| self.wrong(e))?;
        Ok(kept.and_then(|kept| serde_json::from_value(kept.value).ok()))
    }

    /// Everything straight in a node, also what is in the trash.
    fn all_in(&self, node: &NodeId) -> Result<Vec<Stored>> {
        let (mut out, mut after) = (Vec::new(), None::<String>);
        loop {
            let page = self
                .storage
                .all_children(node.as_str(), after.as_deref(), 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(out);
            };
            after = Some(last.id.clone());
            out.extend(page);
        }
    }

    /// The folder "From Sam", with everybody in it who could open theirs. It is
    /// limited, so what Sam had does not open to those who can open the folder of
    /// the other person.
    fn folder_from(&self, user: &Person, to: &Person, by: &By) -> Result<NodeId> {
        let (theirs, _) = self.place(&user.id)?;
        let mut also = vec![To::Limited(true)];
        for (other, share) in &theirs.shares {
            if *other != user.id && *other != to.id {
                also.push(To::Share {
                    user: other.to_string(),
                    share: Some(stored::share(*share)),
                });
            }
        }
        let name = format!("From {}", user.account.name.replace('/', "-"));
        let name = match check_name(&name) {
            Ok(()) => name,
            Err(_) => format!("From {}", user.handle),
        };
        let name = self.name_in(&to.id, &name, true, None)?;
        let quiet = By {
            request: None,
            ..by.clone()
        };
        self.make_plain(&to.id, &name, &self.kinds.top, also, &quiet, None)
    }

    /// What somebody put in their folder at the very last moment.
    fn take_what_came_late(&self, user: &NodeId, folder: &NodeId, by: &By) -> Result<()> {
        for late in self.all_in(user)? {
            let place = self.place_of(&late)?;
            let to = To::Place {
                parent: folder.to_string(),
                name: self.name_in(folder, &late.name, true, None)?,
            };
            let quiet = By {
                request: None,
                ..by.clone()
            };
            self.edit(&place, &quiet, late.rev, to)?;
        }
        Ok(())
    }

    /// Works out what removing somebody means. Without a folder, only to say so.
    fn plan_removal(
        &self,
        me: &Me,
        by: &By,
        user: &Arc<Person>,
        to: &Arc<Person>,
        folder: Option<&NodeId>,
    ) -> Result<Plan> {
        let edit = |place: &Place, base: Rev, to: To, said: Option<Line>| Edit {
            node: place.id.to_string(),
            by: by.clone(),
            base,
            said: Vec::from_iter(said),
            to,
            tell: vec![],
        };
        let mut edits = Vec::new();
        let (theirs, entry) = self.place(&user.id)?;
        let inside = self.all_in(&user.id)?;

        // Their things.
        let (new_owner, new_entry) = self.place(&to.id)?;
        let total = entry.total.now + entry.total.old;
        let there = new_entry.total.now + new_entry.total.old;
        if let Some(quota) = new_owner.bag.quota
            && total > 0
            && there + total > quota
        {
            let what = new_owner.name.clone();
            return Err(Error::Full { what });
        }
        if let Some(folder) = folder {
            for child in &inside {
                let place = self.place_of(child)?;
                let to = To::Place {
                    parent: folder.to_string(),
                    name: child.name.clone(),
                };
                // One line for the folder says it for all of them.
                edits.push(edit(&place, child.rev, to, None));
            }
            let (place, entry) = self.place(folder)?;
            let values = json!({ "name": user.account.name });
            let line = Line {
                id: "_received".into(),
                text: "put in here what {name} had".into(),
                values: values.as_object().cloned().unwrap_or_default(),
                by: None,
            };
            let text = "gave you what {name} had";
            let tell = self.core_tells(NoticeKind::Transferred, &to.id, text, values)?;
            // It says the same as before, and carries the line and the notice.
            let mut bag = place.bag.clone();
            bag.own = json!({ "from": user.id });
            edits.push(Edit {
                tell: vec![tell],
                ..edit(&place, entry.rev, To::Settings(bag.write()?), Some(line))
            });
        }

        // What was shared with them.
        let mut answer = Removal {
            user: user.name(),
            to: to.name(),
            folder: None,
            things: inside.iter().filter(|e| e.trashed.is_none()).count() as u64,
            bytes: entry.total.now,
            admin_of: vec![],
            closed: 0,
            shares: 0,
            connections: user.account.connections.iter().filter(|c| c.on).count() as u64,
            avatars: vec![],
        };
        let shared = self.storage.shared_with(user.id.as_str());
        for (node, share) in shared.map_err(|e| self.wrong(e))? {
            let (place, entry) = self.place(&stored::id(&node)?)?;
            let end = To::Share {
                user: user.id.to_string(),
                share: None,
            };
            let line = crate::past::words(&end, &place);
            edits.push(edit(&place, entry.rev, end, line));
            let is_over = share.until.is_some_and(|end| end <= me.now);
            if is_over {
                continue;
            }
            answer.shares += 1;
            let share = Share {
                level: share.level,
                only_here: share.only_here,
                until: share.until,
            };
            if !self.passes_on(&place, share, &user.id, &to.id) {
                continue;
            }
            match me.level(&place) {
                Some(_) => answer.admin_of.push(place.crumb()),
                None => answer.closed += 1,
            }
            let gets = To::Share {
                user: to.id.to_string(),
                share: Some(stored::share(share)),
            };
            let line = crate::past::words(&gets, &place);
            edits.push(edit(&place, entry.rev, gets, line));
        }

        // Every way in they have, also the AIs they connected to an avatar. They
        // still have the keys of those.
        let everybody = self.everybody();
        for other in everybody.all.values().filter(|other| other.id != user.id) {
            let theirs = |one: &crate::bag::Conn| one.on && one.made_by == user.id;
            if !other.account.connections.iter().any(theirs) {
                continue;
            }
            let (place, entry) = self.place(&other.id)?;
            let mut bag = place.bag.clone();
            let all = bag.user.iter_mut().flat_map(|a| &mut a.connections);
            for one in all.filter(|one| theirs(one)) {
                one.on = false;
                answer.connections += 1;
            }
            answer.avatars.push(other.name());
            let to = To::Settings(bag.write()?);
            edits.push(edit(&place, entry.rev, to, None));
        }

        // The account itself. The name stays, and what was connected to it.
        let mut bag = theirs.bag.clone();
        if let Some(account) = &mut bag.user {
            account.left = Some(by.at);
            account.state = UserState::Off;
            // A laptop that asks with its key hears that it was cut off, and removes
            // what it has. If nobody knew the key any more, it would keep all of it
            // and ask to sign in again.
            for one in &mut account.connections {
                one.on = false;
            }
            account.secrets.clear();
            account.way_in = WayIn::default();
            account.invited = None;
            account.email = None;
        }
        let off = nbk_store::Account {
            avatar: user.account.avatar,
            disabled: Some(by.at),
        };
        for to in [
            To::Settings(bag.write()?),
            To::Account(Some(off)),
            // This gives up the name of their folder.
            To::Trashed(true),
        ] {
            edits.push(edit(&theirs, entry.rev, to, None));
        }
        Ok(Plan { edits, answer })
    }

    /// Whether the other person becomes Admin where somebody was who leaves.
    fn passes_on(&self, place: &Place, share: Share, from: &NodeId, to: &NodeId) -> bool {
        // Running the organization, or its users, is not a thing that somebody
        // has. Whoever should do that is told so by sharing it.
        let runs_it = place.id.as_str() == TOP || place.id.as_str() == USERS;
        if share.level != Level::Admin || runs_it {
            return false;
        }
        let everybody = self.everybody();
        // In the folder of another person there is an Admin already, and what is
        // in it is theirs to share. An avatar cannot do that.
        let is_avatar = |id: &NodeId| everybody.all.get(id).is_some_and(|p| p.account.avatar);
        if place.owner().is_some_and(|o| o == from || !is_avatar(o)) {
            return false;
        }
        if place.reach(to).here.admin == Lasts::Always {
            return false;
        }
        // One person has one share at a node. A better one is not replaced by one
        // that ends.
        let steady = !share.only_here && share.until.is_none();
        steady || !place.shares.contains_key(to)
    }
}

/// Taking it back.
impl Inner {
    /// Which users were removed by some changes.
    pub fn removed_by(&self, changes: &[Changed]) -> Result<Vec<NodeId>> {
        let mut out = Vec::new();
        for changed in changes.iter().filter(|changed| changed.what == "account") {
            let user = stored::id(&changed.node)?;
            let Some(left) = self.how_left(&user)? else {
                continue;
            };
            let numbers = self.storage.changed_by_request(&left.request);
            if numbers
                .map_err(|e| self.wrong(e))?
                .contains(&changed.number)
            {
                out.push(user);
            }
        }
        Ok(out)
    }

    /// Lets a user back in, with everything that nobody has changed since. What
    /// was connected to them stays cut off, and is let in again one by one.
    pub fn bring_back(
        &self,
        me: &Me,
        by: &By,
        user: &NodeId,
        preview: bool,
    ) -> Result<BroughtBack> {
        let missing = || Error::not_found("how they were removed");
        let mut left = self.how_left(user)?.ok_or_else(missing)?;
        if let Some((request, before)) = &left.back {
            // This was done already, by this very request or by another one.
            return Ok(match by.request.as_ref() == Some(request) {
                true => before.clone(),
                false => BroughtBack::default(),
            });
        }
        let numbers = self.storage.changed_by_request(&left.request);
        let numbers = numbers.map_err(|e| self.wrong(e))?;
        let mut changes = Vec::new();
        for number in &numbers {
            let found = self.storage.change(*number);
            changes.extend(found.map_err(|e| self.wrong(e))?);
        }
        let mut out = BroughtBack {
            done: numbers,
            ..BroughtBack::default()
        };
        let skip = |changed: &Changed, name: &str, why: Skip| Skipped {
            change: changed.number,
            r#ref: stored::id(&changed.node).map_or_else(|_| user.clone().into(), Ref::from),
            name: name.to_owned(),
            why,
        };
        let _alone = self.alone();
        let allowed = self.needs_top(&self.me(&me.caller)?);
        let (theirs, entry) = self.place(user)?;
        let was = changes
            .iter()
            .find(|c| c.node == user.as_str() && c.what == "settings");
        let was = was.and_then(|changed| changed.was.get("settings").cloned());
        let (Ok(()), Some(was)) = (allowed, was) else {
            // Somebody who may not do this does not learn more about it either.
            let first = changes.iter().find(|c| c.node == user.as_str());
            let name = self
                .everybody()
                .left
                .get(user)
                .map(|p| p.account.name.clone());
            let name = name.unwrap_or_default();
            out.skipped = first
                .map(|c| skip(c, &name, Skip::NoAccess))
                .into_iter()
                .collect();
            out.done.clear();
            return Ok(out);
        };
        let edit = |place: &Place, base: Rev, to: To| Edit {
            node: place.id.to_string(),
            by: by.clone(),
            base,
            said: Vec::from_iter(crate::past::words(&to, place)),
            to,
            tell: vec![],
        };

        // The account comes first: what goes in a folder needs the folder.
        let mut bag = crate::bag::Bag::read(was)?;
        if let Some(account) = &mut bag.user {
            account.left = None;
            account.invited = None;
            account
                .connections
                .iter_mut()
                .for_each(|one| one.on = false);
        }
        let avatar = bag.user.as_ref().is_some_and(|account| account.avatar);
        let back = nbk_store::Account {
            avatar,
            disabled: None,
        };
        let mut edits = vec![
            edit(&theirs, entry.rev, To::Settings(bag.write()?)),
            edit(&theirs, entry.rev, To::Account(Some(back))),
        ];
        let handle = self.free_handle(&entry.name)?;
        if handle != entry.name {
            let to = To::Place {
                parent: USERS.into(),
                name: handle,
            };
            edits.push(edit(&theirs, entry.rev, to));
        }
        edits.push(edit(&theirs, entry.rev, To::Trashed(false)));

        // Their things, wherever they still are.
        if let Some(folder) = &left.folder
            && let Ok((from, from_entry)) = self.place(folder)
        {
            let mut stays = 0;
            for child in self.all_in(folder)? {
                let place = self.place_of(&child)?;
                let last = self.last_of(&child.id, |c| c.what == "place")?;
                let field = |name: &str| {
                    let last = last.as_ref()?;
                    last.was.get(name).and_then(Value::as_str)
                };
                let (Some(parent), Some(name)) = (field("parent"), field("name")) else {
                    stays += 1;
                    continue;
                };
                if parent != user.as_str() {
                    // It was given another name since, or came from elsewhere.
                    stays += 1;
                    if let Some(ours) = changes.iter().find(|c| c.node == child.id) {
                        let why = self.since(last.as_ref().unwrap_or(ours));
                        out.skipped.push(skip(ours, &child.name, why));
                    }
                    continue;
                }
                let to = To::Place {
                    parent: user.to_string(),
                    name: name.to_owned(),
                };
                edits.push(edit(&place, child.rev, to));
            }
            if stays == 0 && from.trashed.is_none() {
                edits.push(edit(&from, from_entry.rev, To::Trashed(true)));
            }
        }

        // What was shared with them, and what the other person got for that.
        let shares = || changes.iter().filter(|changed| changed.what == "share");
        let whose = |changed: &Changed| {
            let user = changed.was.get("user").and_then(Value::as_str);
            user.unwrap_or_default().to_owned()
        };
        for ended in shares().filter(|changed| whose(changed) == user.as_str()) {
            let node = stored::id(&ended.node)?;
            let Ok((place, entry)) = self.place(&node) else {
                out.skipped
                    .push(skip(ended, "Something that is gone", Skip::Gone));
                continue;
            };
            let same = |of: String| {
                let is_it = move |c: &Changed| c.what == "share" && whose(c) == of;
                self.last_of(ended.node.as_str(), is_it)
            };
            // Whoever may not open it does not learn what it is called.
            let name = match me.level(&place) {
                Some(_) => place.name.clone(),
                None => "Something closed".into(),
            };
            let last = same(user.to_string())?;
            if let Some(last) = last.filter(|last| last.number != ended.number) {
                out.skipped.push(skip(ended, &name, self.since(&last)));
                continue;
            }
            let share = |changed: &Changed| {
                let share = changed.was.get("share").cloned().unwrap_or_default();
                serde_json::from_value::<Option<nbk_store::Share>>(share).unwrap_or_default()
            };
            let to = To::Share {
                user: user.to_string(),
                share: share(ended),
            };
            edits.push(edit(&place, entry.rev, to));
            let given = shares().find(|c| c.node == ended.node && whose(c) != user.as_str());
            let Some(given) = given else { continue };
            let last = same(whose(given))?;
            if let Some(last) = last.filter(|last| last.number != given.number) {
                out.skipped.push(skip(given, &name, self.since(&last)));
                continue;
            }
            let to = To::Share {
                user: whose(given),
                share: share(given),
            };
            edits.push(edit(&place, entry.rev, to));
        }
        let skipped: Vec<_> = out.skipped.iter().map(|it| it.change).collect();
        out.done.retain(|number| !skipped.contains(number));
        if preview {
            return Ok(out);
        }
        let saved = self.edit_all(edits)?;
        out.by = saved.into_iter().filter_map(|saved| saved.change).collect();
        self.meet_everybody()?;
        self.live.accounts_changed();
        left.back = Some((by.request.clone().unwrap_or_default(), out.clone()));
        let wrong = |e| Error::broken(format!("a removal cannot be written: {e}"));
        let left = serde_json::to_value(&left).map_err(wrong)?;
        self.keep(LEFT, user.to_string(), None, Some(left))?;
        Ok(out)
    }

    fn since(&self, changed: &Changed) -> Skip {
        Skip::ChangedSince {
            who: self.who(&changed.by),
            at: changed.by.at,
        }
    }

    /// The last change of some sort to a node.
    fn last_of(&self, node: &str, is_it: impl Fn(&Changed) -> bool) -> Result<Option<Changed>> {
        let mut before = None;
        loop {
            let page = self.storage.changes_of(node, before, 200);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(None);
            };
            before = Some(last.number);
            if let Some(found) = page.into_iter().find(&is_it) {
                return Ok(Some(found));
            }
        }
    }

    /// The name of somebody's folder, or one like it if another user has it.
    fn free_handle(&self, handle: &str) -> Result<String> {
        let users = stored::id(USERS)?;
        let mut free = handle.to_owned();
        let mut number = 1;
        while self.child(&users, &free)?.is_some() {
            number += 1;
            free = format!("{handle}-{number}");
        }
        Ok(free)
    }
}
