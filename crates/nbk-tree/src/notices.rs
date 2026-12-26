//! Telling people: whom, what gets through to them, and who wants access.

use crate::drivers::{Known, Work};
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use crate::{Inner, limit, stored};
use nbk_core::*;
use nbk_driver::{Fields, Kind, Value, json};
use nbk_store::{By, Entry as Stored, Keep, Line, Which};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Someone's choices about notices, by user.
const CHOICES: &str = "notices";
/// Who asked for access, by node.
const ASKED: &str = "asked";

/// What somebody was told, the way storage keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Told {
    what: NoticeKind,
    id: String,
    text: String,
    values: Fields,
    /// What comes after the node in the ref.
    #[serde(default)]
    about: Option<String>,
}

/// Someone's choices.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Choices {
    pub hours: Vec<QuietHours>,
    pub until: Option<Time>,
    nodes: BTreeMap<NodeId, Tell>,
}

/// Someone who asked for access.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Wish {
    user: NodeId,
    connection: Option<String>,
    level: Level,
    message: String,
    at: Time,
    times: u32,
}

/// The kind of node that something somebody was told is about, for an app that is
/// about that kind. None is for the app with everything.
///
/// Who asks for access is about who gets in, whatever it is they want to open. And
/// somebody who cannot open a node learns its kind only if its driver told them
/// something, because then the words of the notice say it already.
fn kind_told(me: &Me, what: NoticeKind, (place, entry): &(Arc<Place>, Stored)) -> Option<String> {
    let tells = match what {
        NoticeKind::Asked => false,
        NoticeKind::Driver => true,
        _ => me.sees(place),
    };
    tells.then(|| entry.kind.clone())
}

impl Told {
    fn tell(self, user: &NodeId, group: String) -> Result<nbk_store::Tell> {
        let wrong = |e| Error::broken(format!("a notice cannot be written: {e}"));
        Ok(nbk_store::Tell {
            user: user.to_string(),
            group: Some(group),
            value: serde_json::to_value(self).map_err(wrong)?,
            blob: None,
        })
    }
}

impl Inner {
    pub fn choices(&self, user: &NodeId) -> Result<Choices> {
        let kept = self.storage.kept(CHOICES, user.as_str());
        let kept = kept.map_err(|e| self.wrong(e))?;
        Ok(kept.map_or_else(Choices::default, |kept| {
            serde_json::from_value(kept.value).unwrap_or_default()
        }))
    }

    /// Whether something gets through to somebody. What they chose for a folder
    /// counts for everything in it, until they chose something else further down.
    pub fn gets_through(&self, user: &NodeId, place: &Place, personal: bool) -> Result<bool> {
        let choices = self.choices(user)?;
        let choice = place.up().find_map(|up| choices.nodes.get(&up.id));
        Ok(match choice.copied().unwrap_or(Tell::All) {
            Tell::All => true,
            Tell::Mine => personal,
            Tell::Nothing => false,
        })
    }

    /// Works out who is told what a driver has to say. `doer` is whoever did it
    /// by hand. What an AI does on somebody's account was not them, and neither
    /// was what a runner does.
    #[allow(clippy::too_many_arguments, reason = "each decides who hears it")]
    pub fn tells(
        &self,
        doer: Option<&NodeId>,
        place: &Place,
        node: &nbk_driver::Node,
        known: &Known,
        kind: &Kind,
        notices: &[nbk_driver::Notice],
        work: &Work,
    ) -> Result<Vec<nbk_store::Tell>> {
        use nbk_driver::To;
        let mut out = Vec::new();
        // Each person gets the first of several about the same thing.
        let mut heard: BTreeSet<(NodeId, String)> = BTreeSet::new();
        let now = (self.clock)();
        let everybody = self.everybody();
        for notice in notices {
            let def = kind.notices.iter().find(|def| def.id == notice.id);
            let def = def.ok_or_else(|| Error::broken("a notice that is not in the manifest"))?;
            for person in everybody.all.values() {
                if person.account.state != UserState::On || doer == Some(&person.id) {
                    continue;
                }
                let level = place.reach(&person.id).here.level(now);
                let named = matches!(&notice.to, To::User(user) if user == person.id.as_str());
                let meant = match &notice.to {
                    To::User(_) => named,
                    To::Everyone => level.is_some(),
                    To::Here => level.is_some() && self.live.is_online(&person.id),
                    To::Admins => level == Some(Level::Admin),
                };
                // Somebody who cannot open the node hears of it only if the
                // notice is made for that.
                let outside = level.is_none();
                if !meant || (outside && !def.reaches) {
                    continue;
                }
                if !self.gets_through(&person.id, place, named)? {
                    continue;
                }
                if let Some(level) = level {
                    let me = Me::of(person.clone(), now);
                    let host = self.host(&node.id, known, Some(&me), false);
                    let cx = self.context(&me, node.clone(), level, host);
                    let wants = known.driver.wants(&cx, notice);
                    // Not knowing counts as yes.
                    if let Ok(false) = work.ask(self.patience, &kind.name, wants) {
                        continue;
                    }
                }
                let about = notice.about.clone();
                if let Some(about) = &about
                    && !heard.insert((person.id.clone(), about.clone()))
                {
                    continue;
                }
                let group = format!("{} {}", notice.id, about.as_deref().unwrap_or_default());
                let told = Told {
                    what: NoticeKind::Driver,
                    id: notice.id.clone(),
                    text: def.text.clone(),
                    values: mentioned(&def.text, &notice.values),
                    about,
                };
                let mut tell = told.tell(&person.id, group)?;
                tell.blob = notice.file.clone();
                out.push(tell);
            }
        }
        Ok(out)
    }

    /// Tells one person something the core has to say.
    pub fn core_tells(
        &self,
        what: NoticeKind,
        user: &NodeId,
        text: &str,
        values: Value,
    ) -> Result<nbk_store::Tell> {
        let id = serde_json::to_value(what).unwrap_or_default();
        let id = id.as_str().unwrap_or_default().to_owned();
        let told = Told {
            what,
            id: id.clone(),
            text: text.into(),
            values: values.as_object().cloned().unwrap_or_default(),
            about: None,
        };
        told.tell(user, id)
    }

    /// Tells somebody something that did not come with a change.
    pub fn tell_now(&self, node: &NodeId, by: &By, tell: Vec<nbk_store::Tell>) -> Result<()> {
        let users: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
        let told = self.storage.tell(node.as_str(), by.clone(), tell);
        told.map_err(|e| self.wrong(e))?;
        self.live.told(users);
        Ok(())
    }

    fn notice(&self, me: &Me, it: nbk_store::Notice) -> Result<Notice> {
        let wrong = |e| Error::broken(format!("a notice cannot be read: {e}"));
        let told: Told = serde_json::from_value(it.value).map_err(wrong)?;
        let node = stored::id(&it.node)?;
        let place = self.place(&node).ok();
        // Only to know which of the values are times or people, also for somebody
        // who cannot open the node. The values themselves are theirs already.
        let kind = place.as_ref().map(|(_, entry)| entry.kind.clone());
        let shown = place.as_ref().and_then(|it| kind_told(me, told.what, it));
        let open = place.filter(|(place, _)| me.sees(place));
        let mut values = told.values;
        if matches!(told.what, NoticeKind::Mentioned | NoticeKind::Commented) {
            self.with_what_was_said(&node, open.is_some(), &mut values);
        }
        let line = Line {
            id: told.id,
            text: told.text,
            values,
            by: None,
        };
        let about = format!("node:{node}{}", told.about.unwrap_or_default());
        Ok(Notice {
            id: it.number.to_string(),
            who: Some(self.who(&it.by)).filter(|who| who.user.is_some()),
            r#ref: about.parse().ok().or(Some(node.into())),
            name: open.map(|(place, entry)| self.called(me, &place, &entry)),
            kind: shown,
            what: told.what,
            said: self.sentence(kind.as_deref().unwrap_or_default(), &line),
            file: it.blob,
            at: it.by.at,
            times: u32::try_from(it.times).unwrap_or(u32::MAX),
            seen: it.seen.is_some(),
            quiet: self.is_quiet(&me.person, it.by.at),
        })
    }

    pub fn notices(&self, me: &Me, ask: &op::Notices) -> Result<Page<Notice>> {
        let limit = limit(ask.limit);
        let wrong = |_| Error::bad_input("after", "is not from this list");
        let before = ask.after.as_deref().map(str::parse::<i64>);
        let mut before = before.transpose().map_err(wrong)?;
        let user = me.id().as_str();
        let kinds = ask.kinds.as_deref();
        let mut items = Vec::new();
        loop {
            let found = self.storage.notices(user, ask.unseen, kinds, before, limit);
            let found = found.map_err(|e| self.wrong(e))?;
            let full = found.len() == limit;
            for it in found {
                before = Some(it.number);
                if !self.is_for(me, &it, kinds)? {
                    continue;
                }
                items.push(self.notice(me, it)?);
                if items.len() == limit {
                    let next = before.map(|number| number.to_string());
                    return Ok(Page { items, next });
                }
            }
            if !full {
                return Ok(Page { items, next: None });
            }
        }
    }

    /// Whether what a user was told is for whoever asks. An AI that was given some
    /// folders hears of those, and not of everything its owner is told. An app that
    /// is about some `kinds` hears of those.
    fn is_for(&self, me: &Me, it: &nbk_store::Notice, kinds: Option<&[String]>) -> Result<bool> {
        if !me.is_small() && kinds.is_none() {
            return Ok(true);
        }
        let place = match self.place(&stored::id(&it.node)?) {
            Ok(place) => place,
            Err(Error::NotFound { .. }) => return Ok(false),
            Err(e) => return Err(e),
        };
        if me.is_small() && !(me.sees(&place.0) && self.was_told_here(me, &place.0, it)?) {
            return Ok(false);
        }
        let Some(kinds) = kinds else {
            return Ok(true);
        };
        let wrong = |e| Error::broken(format!("a notice cannot be read: {e}"));
        let what = NoticeKind::deserialize(&it.value["what"]).map_err(wrong)?;
        Ok(kind_told(me, what, &place).is_some_and(|kind| kinds.contains(&kind)))
    }

    /// Whether a node was where somebody can look by the time of a notice about it.
    /// What a notice says stays as it was then, such as what the node was called. If
    /// it was somewhere else, that is as little for them as its history from there.
    fn was_told_here(&self, me: &Me, place: &Place, it: &nbk_store::Notice) -> Result<bool> {
        let since = match self.known_since(me, place)? {
            0 => return Ok(true),
            since => self.storage.change(since).map_err(|e| self.wrong(e))?,
        };
        Ok(since.is_none_or(|came| it.by.at > came.by.at))
    }

    /// How many notices somebody has not seen.
    pub fn unseen(&self, me: &Me) -> Result<u64> {
        let user = me.id().as_str();
        if !me.is_small() {
            return self.storage.count_unseen(user).map_err(|e| self.wrong(e));
        }
        let (mut count, mut before) = (0, None);
        loop {
            let found = self.storage.notices(user, true, None, before, 500);
            let found = found.map_err(|e| self.wrong(e))?;
            let Some(last) = found.last() else {
                return Ok(count);
            };
            before = Some(last.number);
            for it in &found {
                count += u64::from(self.is_for(me, it, None)?);
            }
        }
    }

    /// The notices somebody got after a number, oldest first.
    pub fn news(&self, me: &Me, after: i64) -> Result<(Vec<Notice>, i64)> {
        let found = self
            .storage
            .notices(me.id().as_str(), false, None, None, 50);
        let mut found = found.map_err(|e| self.wrong(e))?;
        found.retain(|it| it.number > after);
        let last = found.first().map_or(after, |it| it.number);
        let mut out = Vec::new();
        for it in found.into_iter().rev() {
            if self.is_for(me, &it, None)? {
                out.push(self.notice(me, it)?);
            }
        }
        Ok((out, last))
    }

    /// The file that came with a notice. Whoever was told may read it.
    pub fn read_notice(&self, me: &Me, id: &str) -> Result<Contents> {
        let missing = || Error::not_found(format!("notice {id}"));
        let number: i64 = id.parse().map_err(|_| missing())?;
        let before = Some(number.saturating_add(1));
        let found = self
            .storage
            .notices(me.id().as_str(), false, None, before, 1);
        let found = found.map_err(|e| self.wrong(e))?.pop();
        let it = found.filter(|it| it.number == number).ok_or_else(missing)?;
        if !self.is_for(me, &it, None)? {
            return Err(missing());
        }
        let no_file = || Error::refused("nothing came with this notice");
        let blob = it.blob.ok_or_else(no_file)?;
        let bytes = self
            .storage
            .read_blob(&blob.id)
            .map_err(|e| self.wrong(e))?;
        let mut contents = Contents {
            name: "file".into(),
            rev: None,
            bytes: Some(blob.bytes),
            blob: Some(blob),
            text: None,
        };
        contents.text = crate::contents::short_text(bytes)?;
        Ok(contents)
    }

    pub fn see_notices(
        &self,
        me: &Me,
        ids: Option<Vec<String>>,
        kinds: Option<&[String]>,
    ) -> Result<Done> {
        let which = match ids {
            None => Which::All,
            Some(ids) => {
                let wrong = |_| Error::bad_input("ids", "are not from the list of notices");
                let ids = ids.iter().map(|id| id.parse());
                Which::These(ids.collect::<std::result::Result<_, _>>().map_err(wrong)?)
            }
        };
        me.may_change_own()?;
        let which = match me.is_small() || kinds.is_some() {
            true => self.for_some(me, which, kinds)?,
            false => which,
        };
        // Somebody who acts as them has seen it, and not they. Otherwise it would
        // hide that somebody did.
        if me.really.is_none() {
            let seen = self.storage.see(me.id().as_str(), which, me.now);
            seen.map_err(|e| self.wrong(e))?;
        }
        Ok(Done {})
    }

    /// Those of some notices that whoever asks hears of. An AI with a few folders
    /// must not hide the others from whoever it works for, and neither must an app
    /// for one job hide what the other apps have to tell.
    fn for_some(&self, me: &Me, which: Which, kinds: Option<&[String]>) -> Result<Which> {
        let wanted = |number: &i64| match &which {
            Which::These(all) => all.contains(number),
            _ => true,
        };
        let (mut before, mut theirs) = (None, Vec::new());
        loop {
            let user = me.id().as_str();
            let page = self.storage.notices(user, true, kinds, before, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(Which::These(theirs));
            };
            before = Some(last.number);
            for it in page.iter().filter(|it| wanted(&it.number)) {
                if self.is_for(me, it, kinds)? {
                    theirs.push(it.number);
                }
            }
        }
    }

    pub fn notice_settings(&self, me: &Me) -> Result<NoticeSettings> {
        let choices = self.choices(me.id())?;
        let mut nodes = Vec::new();
        for (id, tell) in choices.nodes {
            // What they cannot open any more says nothing to them either.
            if let Ok((place, _)) = self.place(&id)
                && me.sees(&place)
            {
                let node = place.crumb();
                nodes.push(Silenced { node, tell });
            }
        }
        Ok(NoticeSettings {
            hours: choices.hours,
            zone: me.person.zone(),
            until: choices.until,
            nodes,
        })
    }

    pub fn choose(&self, me: &Me, choose: impl FnOnce(&mut Choices)) -> Result<NoticeSettings> {
        me.may_change_own()?;
        let mut choices = self.choices(me.id())?;
        choose(&mut choices);
        let wrong = |e| Error::broken(format!("choices cannot be written: {e}"));
        self.keep(
            CHOICES,
            me.id().to_string(),
            Some(me.id()),
            Some(serde_json::to_value(&choices).map_err(wrong)?),
        )?;
        self.notice_settings(me)
    }

    /// Keeps something of the core's own, or forgets it.
    pub fn keep(
        &self,
        kind: &str,
        key: String,
        owner: Option<&NodeId>,
        value: Option<Value>,
    ) -> Result<()> {
        let kept = self.storage.keep(vec![Keep {
            kind: kind.into(),
            key,
            owner: owner.map(NodeId::to_string),
            value,
        }]);
        kept.map_err(|e| self.wrong(e))
    }

    pub fn silence(&self, me: &Me, at: &Found, tell: Option<Tell>) -> Result<NoticeSettings> {
        at.whole()?;
        let node = at.place.id.clone();
        self.choose(me, |choices| match tell {
            Some(tell) => drop(choices.nodes.insert(node, tell)),
            None => drop(choices.nodes.remove(&node)),
        })
    }
}

/// Asking for access.
impl Inner {
    pub fn ask_access(&self, me: &Me, ask: &op::AskAccess) -> Result<Done> {
        let level = ask.level.unwrap_or(Level::Read);
        if ask.message.chars().count() > 1000 {
            return Err(Error::bad_input("message", "is too long"));
        }
        // Whether there is something or not, they are told the same.
        match self.find(me, &ask.r#ref, true) {
            Ok(found) => self.wishes(me, &found, level, &ask.message)?,
            Err(Error::NotFound { .. } | Error::NoAccess { .. }) => {}
            Err(e) => return Err(e),
        }
        Ok(Done {})
    }

    /// An AI ran into something it cannot open. Whoever can change that hears of
    /// it once, and the AI goes on with something else.
    pub fn ran_into(&self, me: &Me, op: &Op, needs: Level) {
        // Admin is never given to an AI by asking.
        if !me.ai || needs == Level::Admin {
            return;
        }
        let Some(target) = op.target() else { return };
        if let Ok(found) = self.find(me, target, true) {
            // If this does not work out, nothing is lost but a notice.
            let _ = self.wishes(me, &found, needs, "");
        }
    }

    fn wishes(&self, me: &Me, at: &Found, level: Level, message: &str) -> Result<()> {
        if at.level >= Some(level) || at.place.in_trash().is_some() {
            return Ok(());
        }
        // Ten files in one folder are one question.
        let place = match &at.place.above {
            Some(above) if !at.place.holds_nodes && me.level(above) < Some(level) => above,
            _ => &at.place,
        };
        let on_a_person = me.ai && !me.person.account.avatar;
        let connection = me.connection.as_ref().filter(|_| on_a_person);
        let key = {
            let connection = connection.map_or("", |one| one.id.as_str());
            format!("{}/{}/{connection}", place.id, me.id())
        };
        let before = self.storage.kept(ASKED, &key).map_err(|e| self.wrong(e))?;
        let before = before.and_then(|kept| serde_json::from_value::<Wish>(kept.value).ok());
        let wish = Wish {
            user: me.id().clone(),
            connection: connection.map(|one| one.id.clone()),
            level: before.as_ref().map_or(level, |wish| wish.level.max(level)),
            message: match (message, &before) {
                ("", Some(before)) => before.message.clone(),
                (message, _) => message.to_owned(),
            },
            at: me.now,
            times: before.map_or(1, |wish| wish.times.saturating_add(1)),
        };
        // An AI on somebody's account has at most what they have. If they can
        // open it, they are the one to ask. If they cannot, it is no business of
        // the AI to ask for them.
        let to: Vec<NodeId> = if on_a_person {
            let own = place.reach(me.id()).here.level(me.now);
            Vec::from_iter((own >= Some(level)).then(|| me.id().clone()))
        } else {
            self.admins(place, me.now)
        };
        if to.is_empty() {
            return Ok(());
        }
        // Everybody's page of notices begins a line with who it was. For a program
        // on their own account that would be themselves, so its name comes first.
        let program = connection.map(|one| one.name.as_str());
        let to_do = match wish.level {
            Level::Read => "open",
            Level::Write | Level::Admin => "change",
        };
        let text = match program {
            Some(_) => format!("{{title}} would like to {to_do} this, on your account"),
            None => format!("would like to {to_do} this"),
        };
        let mut values = json!({ "level": wish.level, "message": wish.message });
        if let Some(program) = program {
            values["title"] = program.into();
        }
        let wrong = |e| Error::broken(format!("a wish cannot be written: {e}"));
        let value = serde_json::to_value(&wish).map_err(wrong)?;
        self.keep(ASKED, key, Some(&place.id), Some(value))?;
        let mut tells = Vec::new();
        for admin in &to {
            let mut tell = self.core_tells(NoticeKind::Asked, admin, &text, values.clone())?;
            let who = connection.map_or(me.id().as_str(), |one| one.id.as_str());
            tell.group = Some(format!("asked {who}"));
            tells.push(tell);
        }
        self.tell_now(&place.id, &me.by(None), tells)
    }

    /// Everybody who decides who can open a node: people, not AIs.
    pub fn admins(&self, place: &Place, now: Time) -> Vec<NodeId> {
        let everybody = self.everybody();
        let people = everybody.all.values().filter(|person| {
            !person.account.avatar
                && person.account.state == UserState::On
                && place.reach(&person.id).here.level(now) == Some(Level::Admin)
        });
        people.map(|person| person.id.clone()).collect()
    }

    /// Who asked for access to a node. Not the programs on somebody's account: what
    /// those may do is for that person to say, on the page of their account.
    pub fn asked(&self, node: &NodeId) -> Result<Vec<Asked>> {
        let everybody = self.everybody();
        let kept = self.storage.kept_by(ASKED, Some(node.as_str()));
        let mut out = Vec::new();
        for kept in kept.map_err(|e| self.wrong(e))? {
            let Ok(wish) = serde_json::from_value::<Wish>(kept.value) else {
                continue;
            };
            let Some(person) = everybody.all.get(&wish.user) else {
                continue;
            };
            if wish.connection.is_some() {
                continue;
            }
            out.push(Asked {
                user: person.name(),
                level: wish.level,
                message: wish.message,
                at: wish.at,
                times: wish.times,
            });
        }
        out.sort_by_key(|asked| std::cmp::Reverse(asked.at));
        Ok(out)
    }

    /// Forgets that somebody asked, because they got an answer.
    pub fn answered(&self, node: &NodeId, user: &NodeId) -> Result<()> {
        let kept = self.storage.kept_by(ASKED, Some(node.as_str()));
        for kept in kept.map_err(|e| self.wrong(e))? {
            if kept.key.starts_with(&format!("{node}/{user}/")) {
                self.keep(ASKED, kept.key, None, None)?;
            }
        }
        Ok(())
    }

    /// The notice that goes with a share, unless they did it themselves.
    pub fn shared_notice(
        &self,
        me: &Me,
        user: &NodeId,
        stored: &Stored,
        share: Option<Share>,
        before: Option<Level>,
    ) -> Result<Vec<nbk_store::Tell>> {
        let Some(share) = share.filter(|share| before < Some(share.level)) else {
            return Ok(vec![]);
        };
        if me.id() == user && !me.ai {
            return Ok(vec![]);
        }
        // Its own app shows it, and what is said in it is the notice.
        if self.is_tucked(stored) {
            return Ok(vec![]);
        }
        let values = json!({ "name": stored.name, "level": share.level });
        let text = "shared {name} with you";
        Ok(vec![self.core_tells(
            NoticeKind::Shared,
            user,
            text,
            values,
        )?])
    }
}

/// Only the values a sentence mentions. A driver may hand over a whole record.
fn mentioned(text: &str, values: &Fields) -> Fields {
    let names = text
        .split('{')
        .skip(1)
        .filter_map(|part| part.split('}').next());
    let known = names.filter_map(|name| Some((name.to_owned(), values.get(name)?.clone())));
    known.collect()
}
