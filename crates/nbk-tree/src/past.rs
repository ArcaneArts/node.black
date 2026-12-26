//! What happened, and who looked.

use crate::bag::Bag;
use crate::contents::HOW;
use crate::drivers::Work;
use crate::find::Found;
use crate::people::{Me, Rights};
use crate::place::Place;
use crate::{Inner, hold, limit, stored};
use nbk_core::{
    CaughtUp, Error, Event, Happened, Label, Level, NodeId, Opened, Page, Part, Result, Rev, Said,
    Settings, Size, Time, Usage, UserState, What, Who, op,
};
use nbk_driver::{Fields, Holds, Value};
use nbk_store::{Changed, Entry, Line, Logged, Opening};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// A place in the logs: the time and number of a line.
fn place_in_log(after: Option<&str>) -> Result<Option<(Time, i64)>> {
    let Some(after) = after else { return Ok(None) };
    let wrong = || Error::bad_input("after", "is not from this list");
    let (at, number) = after.split_once('/').ok_or_else(wrong)?;
    let at = at.parse().map_err(|_| wrong())?;
    Ok(Some((at, number.parse().map_err(|_| wrong())?)))
}

/// What the key for marks is kept under.
const MARK: &str = "mark";

impl Inner {
    /// What happened lately in everything somebody can open.
    pub fn activity(&self, me: &Me, ask: &op::Activity) -> Result<Page<Happened>> {
        let below = self.under(me, ask.under.as_ref())?;
        let user = match &ask.user {
            Some(user) => Some(self.anybody(user)?.id.to_string()),
            None => None,
        };
        let limit = limit(ask.limit);
        let mut query = nbk_store::Ask {
            below: below.map(|id| id.to_string()),
            user,
            through: ask.through.clone(),
            before: place_in_log(ask.after.as_deref())?,
            limit: 500,
            ..Default::default()
        };
        if query.below.is_none()
            && let Some(places) = self.only_in(me)?
        {
            query.within = places;
            query.limit = limit.max(50);
        }
        let mut items = Vec::new();
        loop {
            let page = self.storage.activity(&query);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(Page { items, next: None });
            };
            query.before = Some((last.by.at, last.number));
            for logged in &page {
                let Some((place, entry)) = self.still_open(me, &logged.node)? else {
                    continue;
                };
                if !self.could_see(me, &place, &logged.above)? {
                    continue;
                }
                items.push(self.said(me, &place, &entry, logged));
                if items.len() == limit {
                    let next = Some(format!("{}/{}", logged.by.at, logged.number));
                    return Ok(Page { items, next });
                }
            }
        }
    }

    /// The places that everything somebody can open is in, if they cannot open
    /// most of it anyway. Whoever has a few folders would else wait while what
    /// happened in the whole organization is read, only to be left out.
    ///
    /// This decides nothing about access. What is found in there is still looked
    /// at one by one.
    fn only_in(&self, me: &Me) -> Result<Option<Vec<String>>> {
        let limits = me.connection.as_ref().map(|connection| &connection.limits);
        let places = match limits.and_then(|limits| limits.only.as_ref()) {
            Some(only) => only.iter().cloned().collect::<Vec<_>>(),
            None => {
                let top = self.top()?;
                if top.reach(me.id()).inside().level(me.now).is_some() {
                    return Ok(None);
                }
                let shared = self.storage.shared_with(me.id().as_str());
                let shared = shared.map_err(|e| self.wrong(e))?;
                let shared = shared.iter().map(|(id, _)| stored::id(id));
                let mut all = shared.collect::<Result<Vec<_>>>()?;
                // Their own folder is theirs without a share.
                all.push(me.id().clone());
                all
            }
        };
        let known: HashSet<&NodeId> = places.iter().collect();
        let mut out = Vec::new();
        for id in &places {
            let (place, _) = match self.place(id) {
                Ok(found) => found,
                Err(Error::NotFound { .. }) => continue,
                Err(e) => return Err(e),
            };
            // What is in another one of them is found there.
            if !place.up().skip(1).any(|above| known.contains(&above.id)) {
                out.push(id.to_string());
            }
        }
        Ok(Some(out))
    }

    /// A node that is still there, and that somebody can open now.
    fn still_open(&self, me: &Me, node: &str) -> Result<Option<(Arc<Place>, Entry)>> {
        match self.place(&stored::id(node)?) {
            Ok((place, entry)) => Ok(me.sees(&place).then_some((place, entry))),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether somebody can look into the folder that something was in when it
    /// happened. Moving something does not bring its past along. `above` is the
    /// node and every folder it was in, from the inside out.
    fn could_see(&self, me: &Me, place: &Place, above: &[String]) -> Result<bool> {
        let now = place.up().map(|place| place.id.as_str());
        // It is still there, or nobody wrote it down back then.
        if above.len() < 2 || now.eq(above.iter().map(String::as_str)) {
            return Ok(true);
        }
        for (steps, folder) in above[1..].iter().enumerate() {
            match self.place(&stored::id(folder)?) {
                Ok((folder, _)) if steps == 0 => return Ok(me.sees(&folder)),
                // The folder it was in is gone, and who could open that is not
                // known any more. Whoever ran the one above could.
                Ok((folder, _)) => return Ok(me.level(&folder) == Some(Level::Admin)),
                Err(Error::NotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    }

    /// The number of the last change that is before somebody's time: up to there,
    /// a node was in a folder that they cannot open. It is 0 if they may know
    /// everything.
    pub fn known_since(&self, me: &Me, place: &Place) -> Result<i64> {
        let mut since = 0;
        for at in place.up() {
            let here = at.above.as_ref().map(|above| above.id.as_str());
            let moves = self.storage.moves(at.id.as_str());
            for moved in moves.map_err(|e| self.wrong(e))? {
                let from = moved.was.get("parent").and_then(Value::as_str);
                // With only a new name it stayed where it is.
                let Some(from) = from.filter(|from| Some(*from) != here) else {
                    continue;
                };
                if moved.number <= since {
                    break;
                }
                let opens = match self.place(&stored::id(from)?) {
                    Ok((from, _)) => me.sees(&from),
                    Err(Error::NotFound { .. }) => me.level(&*self.top()?) == Some(Level::Admin),
                    Err(e) => return Err(e),
                };
                if !opens {
                    since = moved.number;
                    break;
                }
            }
        }
        Ok(since)
    }

    /// When the change happened that [`Self::known_since`] gives. For what has a time
    /// and no number: up to that moment it is before their time as well.
    pub fn time_of(&self, since: i64) -> Result<Option<Time>> {
        if since == 0 {
            return Ok(None);
        }
        let came = self.storage.change(since).map_err(|e| self.wrong(e))?;
        Ok(came.map(|came| came.by.at))
    }

    /// The versions of a node's contents that somebody may read, newest first:
    /// none that were replaced while it was somewhere they cannot open.
    pub fn versions_for(&self, me: &Me, at: &Found) -> Result<Vec<nbk_store::Version>> {
        let node = at.entry.id.as_str();
        let all = self.storage.versions(node);
        let mut all = all.map_err(|e| self.wrong(e))?;
        let since = self.known_since(me, &at.place)?;
        let mut before = Some(since.saturating_add(1)).filter(|_| since > 0);
        while before.is_some() {
            let page = self.storage.changes_of(node, before, 200);
            let page = page.map_err(|e| self.wrong(e))?;
            // Its revision when it came here. Records count by themselves.
            if let Some(last) = page.iter().find(|changed| changed.what != "inside") {
                let then = all.iter().position(|version| version.rev <= last.after);
                all.truncate(then.map_or(all.len(), |then| then + 1));
                break;
            }
            before = page.last().map(|last| last.number);
        }
        Ok(all)
    }

    /// The first revision of the records in a node that somebody may read: how they
    /// were when it came here from a folder that they cannot open.
    pub fn records_since(&self, me: &Me, at: &Found) -> Result<Rev> {
        let since = self.known_since(me, &at.place)?;
        let mut before = Some(since.saturating_add(1)).filter(|_| since > 0);
        while before.is_some() {
            let page = self.storage.changes_of(&at.entry.id, before, 200);
            let page = page.map_err(|e| self.wrong(e))?;
            if let Some(last) = page.iter().find(|changed| changed.what == "inside") {
                return Ok(last.after);
            }
            before = page.last().map(|last| last.number);
        }
        Ok(0)
    }

    fn said(&self, me: &Me, place: &Place, entry: &Entry, logged: &Logged) -> Happened {
        Happened {
            change: None,
            r#ref: place.id.clone().into(),
            name: self.called(me, place, entry),
            who: self.who(&logged.by),
            at: logged.by.at,
            what: What::Nothing,
            rev: None,
            said: vec![self.sentence(&entry.kind, &logged.line)],
            can_undo: false,
        }
    }

    /// A line with what its values are, so that a reader sees times in their own
    /// time zone and people by their names.
    pub fn sentence(&self, kind: &str, line: &Line) -> Said {
        let known = self.drivers.find(kind);
        let kinds = known.into_iter().map(|known| &known.kind);
        let mut holds = BTreeMap::new();
        for kind in kinds {
            let records = kind.records.iter().flat_map(|record| &record.fields);
            let inputs = kind.actions.iter().flat_map(|action| &action.input);
            for field in records.chain(inputs) {
                let plain = matches!(field.holds, Holds::Text | Holds::OneOf(_));
                if !plain && line.values.contains_key(&field.id) {
                    let known = holds.entry(field.id.clone());
                    known.or_insert_with(|| field.holds.clone());
                }
            }
        }
        if line.id.starts_with('_') && line.values.contains_key("user") {
            holds.insert("user".into(), Holds::User);
        }
        Said {
            id: line.id.clone(),
            text: line.text.clone(),
            values: line.values.clone(),
            holds,
            who: None,
        }
    }

    /// Everything that was changed in one node, or in one record of it.
    pub fn history(
        &self,
        me: &Me,
        at: &Found,
        ask: &op::History,
        work: &Work,
    ) -> Result<Page<Happened>> {
        if let Some(Part::Path(path)) = &at.part {
            return self.past_of(me, at, path, ask, work);
        }
        let limit = limit(ask.limit);
        let wrong = |_| Error::bad_input("after", "is not from this list");
        let after = ask.after.as_deref().map(str::parse::<i64>);
        let mut before = after.transpose().map_err(wrong)?;
        let node = at.entry.id.as_str();
        // Only the changes that touched this record, if it is about one.
        let only = match &at.part {
            None | Some(Part::Path(_)) => None,
            Some(Part::Record { kind, id }) => {
                let eyes = self.eyes(me, at)?;
                let was = self.history_of(at, &eyes, kind, id)?;
                Some(was.into_iter().map(|was| was.rev).collect::<Vec<_>>())
            }
        };
        let since = self.known_since(me, &at.place)?;
        let mut items = Vec::new();
        loop {
            let page = self.storage.changes_of(node, before, 200);
            let mut page = page.map_err(|e| self.wrong(e))?;
            let all = page.len();
            page.retain(|changed| changed.number > since);
            let Some(last) = page.last() else {
                return self.with_words(at, Page { items, next: None }, since);
            };
            before = Some(last.number);
            for changed in &page {
                if !self.concerns(me, changed) {
                    continue;
                }
                let touched =
                    |revs: &Vec<Rev>| changed.what == "inside" && revs.contains(&changed.after);
                if !only.as_ref().is_none_or(touched) {
                    continue;
                }
                let mut it = self.happened(me, changed, self.called(me, &at.place, &at.entry))?;
                it.r#ref = at.at();
                items.push(it);
                if items.len() == limit {
                    let next = Some(changed.number.to_string());
                    return self.with_words(at, Page { items, next }, since);
                }
            }
            if only.as_ref().is_some_and(|only| {
                let first = only.last().copied().unwrap_or(Rev::MAX);
                page.iter().any(|c| c.what == "inside" && c.after <= first)
            }) {
                return self.with_words(at, Page { items, next: None }, since);
            }
            if all < 200 {
                return self.with_words(at, Page { items, next: None }, since);
            }
        }
    }

    /// What happened to something that a driver lists, as the driver tells it.
    fn past_of(
        &self,
        me: &Me,
        at: &Found,
        path: &str,
        ask: &op::History,
        work: &Work,
    ) -> Result<Page<Happened>> {
        let limit = limit(ask.limit);
        let known = self.drivers.get(&at.entry.kind)?;
        let cx = self.cx(me, at)?;
        let past = known.driver.past(&cx, path, ask.after.as_deref(), limit);
        let mut past = work.ask(self.patience, &known.kind.name, past)?;
        past.truncate(limit);
        let full = past.len() == limit;
        let next = past.last().filter(|_| full).map(|last| last.id.clone());
        let name = path.rsplit('/').next().unwrap_or(path);
        let everybody = self.everybody();
        let items = past.into_iter().map(|past| {
            let user = past.who.user.and_then(|id| id.parse().ok());
            let user = user.and_then(|id| everybody.all.get(&id));
            // The words are a value, because there may be braces in them.
            let values = [("id", past.id), ("text", past.text)];
            let values = values.map(|(id, value)| (id.to_owned(), Value::from(value)));
            Happened {
                change: None,
                r#ref: at.at(),
                name: name.to_owned(),
                who: Who {
                    name: user.is_none().then_some(past.who.name),
                    user: user.map(|user| user.name()),
                    through: None,
                    really: None,
                },
                at: past.at,
                what: What::Contents,
                rev: None,
                said: vec![Said {
                    id: "past".into(),
                    text: "{text}".into(),
                    values: values.into_iter().collect(),
                    holds: BTreeMap::new(),
                    who: None,
                }],
                can_undo: false,
            }
        });
        let items = items.collect();
        Ok(Page { items, next })
    }

    /// Whether a change is any business of somebody who can open the node.
    pub fn concerns(&self, me: &Me, changed: &Changed) -> bool {
        let mine = |user: &String| user == me.id().as_str();
        changed.only_for.as_ref().is_none_or(mine)
    }

    /// Adds what was said about each change. A save writes its lines with the
    /// same time, and with the same avatar unless one is about somebody else. A line
    /// from up to `since` can have the same time as a later change, and is left out.
    fn with_words(
        &self,
        at: &Found,
        mut page: Page<Happened>,
        since: i64,
    ) -> Result<Page<Happened>> {
        let came = self.time_of(since)?;
        // Not the first and the last. A change has the time when somebody began
        // with it, and another one may have been done sooner.
        let times = || page.items.iter().map(|it| it.at);
        let (Some(newest), Some(oldest)) = (times().max(), times().min()) else {
            return Ok(page);
        };
        let mut query = nbk_store::Ask {
            node: Some(at.entry.id.clone()),
            before: Some((newest + 1, 0)),
            limit: 500,
            ..Default::default()
        };
        loop {
            let lines = self.storage.activity(&query);
            let lines = lines.map_err(|e| self.wrong(e))?;
            let Some(end) = lines.last() else { break };
            query.before = Some((end.by.at, end.number));
            let done = end.by.at < oldest || lines.len() < 500;
            let known = |logged: &&Logged| came.is_none_or(|came| logged.by.at > came);
            for logged in lines.iter().filter(known) {
                let same = |it: &Happened| it.at == logged.by.at;
                let theirs = |it: &Happened| {
                    let who = it.who.user.as_ref().map(|user| user.id.as_str());
                    same(it) && who == logged.by.user.as_deref()
                };
                // A driver talks about what is in the node. A password that was
                // kept in the same step is another change, with no words.
                let ours = logged.line.id.starts_with('_');
                let about = |it: &Happened| theirs(it) && (ours || it.what != What::Settings);
                let find = |fits: &dyn Fn(&Happened) -> bool| page.items.iter().position(fits);
                let own = find(&about).or_else(|| find(&theirs));
                let found = own.or_else(|| find(&same));
                if let Some(found) = found {
                    page.items[found].said.push(Said {
                        who: own.is_none().then(|| self.who(&logged.by)),
                        ..self.sentence(&at.entry.kind, &logged.line)
                    });
                }
            }
            if done {
                break;
            }
        }
        Ok(page)
    }

    /// Everything that happened since a number, for a device that was away.
    pub fn changes(&self, me: &Me, ask: &op::Changes) -> Result<CaughtUp> {
        let limit = limit(ask.limit);
        let mut out = CaughtUp {
            items: vec![],
            entries: vec![],
            last: 0,
            more: false,
            access: false,
            mark: String::new(),
            restored: false,
            lost_access: false,
            started: self.this_start.clone(),
        };
        let newest = self.storage.last_change();
        let newest = newest.map_err(|e| self.wrong(e))?;
        let known = match ask.after {
            Some(after) if self.is_our_past(after, ask.seen.as_deref(), newest)? => Some(after),
            _ => None,
        };
        let Some(after) = known else {
            out.last = newest;
            out.mark = self.mark(newest)?;
            out.restored = ask.after.is_some();
            // For a device that does not know about the other yet.
            out.access = out.restored;
            return Ok(out);
        };
        let mine = self.storage.shared_with(me.id().as_str());
        let mine = mine.map_err(|e| self.wrong(e))?;
        // A share that ran out in the meantime leaves no line in the list.
        let known = self.storage.change(after);
        let since = known.map_err(|e| self.wrong(e))?;
        let since = since.map_or(0, |change| change.by.at);
        let over = |until: Time| until > since && until <= me.now;
        out.access = mine.iter().any(|(_, share)| share.until.is_some_and(over));
        let mut shared = Vec::new();
        for (id, _) in &mine {
            shared.extend(self.place(&stored::id(id)?).ok().map(|(place, _)| place));
        }
        out.last = after;
        let mut seen = BTreeSet::new();
        loop {
            let page = self.storage.changes(out.last, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let full = page.len() == 500;
            let end = page.last().map_or(out.last, |last| last.number);
            for changed in page {
                out.last = changed.number;
                for event in self.about_late(me, &[], &changed)? {
                    if let Event::Changed { it, parent, from } = event {
                        seen.insert(it.r#ref.node.clone());
                        // Those two may be empty now, or not any more.
                        if !matches!(it.what, What::Contents | What::Records | What::Look) {
                            seen.extend(parent.into_iter().chain(from));
                        }
                        out.items.push(*it);
                    }
                }
                out.access |= self.may_open_or_close(me, &changed, &shared)?;
                out.lost_access |= self.may_have_closed(me, &changed, &shared)?;
                if out.items.len() >= limit {
                    break;
                }
            }
            out.more = full || out.last < end;
            if out.items.len() >= limit || !full {
                break;
            }
        }
        for id in seen {
            let Ok((place, entry)) = self.place(&id) else {
                continue;
            };
            // What is in the trash is only there for people who may change it.
            let needs = match place.in_trash() {
                Some(_) => Level::Write,
                None => Level::Read,
            };
            if me.level(&place) >= Some(needs) {
                out.entries.push(self.trashed_entry(me, &place, &entry)?);
            }
        }
        out.mark = self.mark(out.last)?;
        Ok(out)
    }

    /// Whether the change with this number is still the one that a device was told
    /// about. It is not if the server was put back from a backup since: then the
    /// number is not given out yet, or was given to something else.
    fn is_our_past(&self, number: i64, seen: Option<&str>, newest: i64) -> Result<bool> {
        Ok(number <= newest
            && match seen {
                Some(seen) => self.mark(number)? == seen,
                None => true,
            })
    }

    /// Stands for one change, and is never the same for two. It can be a change that
    /// somebody may not see, so it is made with a key that only the server has, and
    /// nobody can find out what it stands for by guessing.
    fn mark(&self, number: i64) -> Result<String> {
        let change = self.storage.change(number);
        Ok(match change.map_err(|e| self.wrong(e))? {
            None => String::new(),
            Some(it) => {
                let (what, at) = (&it.what, it.by.at);
                let key = self.mark_key()?;
                let its = format!(
                    "{key}/{number}/{}/{what}/{}/{}/{at}",
                    it.node, it.before, it.after
                );
                crate::ids::hash(&its)[..32].to_owned()
            }
        })
    }

    /// Kept with everything else, so a backup from after it was made has the same.
    /// One from before gets another, and then no mark fits, which is right.
    fn mark_key(&self) -> Result<String> {
        let mut known = hold(&self.mark_key);
        if let Some(key) = &*known {
            return Ok(key.clone());
        }
        let kept = self.storage.kept(MARK, MARK).map_err(|e| self.wrong(e))?;
        let kept = kept.and_then(|kept| kept.value.as_str().map(str::to_owned));
        let key = match kept {
            Some(key) => key,
            None => {
                let key = crate::ids::key(MARK)?;
                let keep = nbk_store::Keep {
                    kind: MARK.into(),
                    key: MARK.into(),
                    owner: None,
                    value: Some(key.as_str().into()),
                };
                self.storage.keep(vec![keep]).map_err(|e| self.wrong(e))?;
                key
            }
        };
        *known = Some(key.clone());
        Ok(key)
    }

    /// Whether a change may have opened or closed something to somebody, other
    /// than what it was made to. Better once too often than not.
    fn may_open_or_close(&self, me: &Me, changed: &Changed, shared: &[Arc<Place>]) -> Result<bool> {
        let was = |field: &str| changed.was.get(field).and_then(Value::as_str);
        if !matches!(&*changed.what, "share" | "limited" | "place" | "trashed") {
            return Ok(false);
        }
        if changed.what == "share" {
            return Ok(was("user") == Some(me.id().as_str()));
        }
        let place = match self.place(&stored::id(&changed.node)?) {
            Ok((place, _)) => place,
            // It was deleted for good since. Whoever was away for all of it still
            // has it, and nothing else tells them.
            Err(Error::NotFound { .. }) => return Ok(true),
            Err(e) => return Err(e),
        };
        // Something in it was shared with them by itself, or somewhere above.
        let within = shared.iter().any(|one| one.is_in(&place.id));
        let level = me.level(&place);
        let above = place.above.as_ref().and_then(|above| me.level(above));
        Ok(match &*changed.what {
            "limited" => within || above.is_some(),
            // Whoever can open the folder hears that it was thrown away. That says nothing
            // about what is further in, behind something they cannot open.
            "trashed" => shared.iter().any(|one| {
                let mut way = one.up().take_while(|up| up.id != place.id);
                one.is_in(&place.id) && (level.is_none() || way.any(|up| me.level(up).is_none()))
            }),
            _ => {
                let from = was("parent").map(str::parse::<NodeId>);
                let from = match from {
                    Some(Ok(from)) => self.place(&from).ok().and_then(|(from, _)| me.level(&from)),
                    // It was only renamed.
                    _ => return Ok(false),
                };
                within || from != above
            }
        })
    }

    /// Whether somebody else may have lost access with a change, to something that
    /// `me` can open or that is above it. They could find out by asking who has access
    /// to it, so this tells them nothing new. What ended by the clock does not count,
    /// because it is over in any backup as well.
    fn may_have_closed(&self, me: &Me, changed: &Changed, shared: &[Arc<Place>]) -> Result<bool> {
        let was = |field: &str| changed.was.get(field).filter(|was| !was.is_null());
        let is_ours = |place: &Place| {
            me.level(place).is_some() || shared.iter().any(|one| one.is_in(&place.id))
        };
        let find = |id: &str| match self.place(&stored::id(id)?) {
            Ok((place, _)) => Ok(Some(place)),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        };
        // Whether they get in there now.
        let is_in = |place: &Place, user: &NodeId| place.reach(user).here.level(me.now).is_some();
        match &*changed.what {
            "share" => {
                let user = was("user").and_then(Value::as_str);
                let Some(user) = user.filter(|_| was("share").is_some()) else {
                    return Ok(false); // They had nothing before.
                };
                let user = stored::id(user)?;
                let place = find(&changed.node)?;
                Ok(user != *me.id() && place.is_some_and(|p| is_ours(&p) && !is_in(&p, &user)))
            }
            "limited" => {
                let was_open = changed.was.get("limited") == Some(&Value::Bool(false));
                Ok(was_open && find(&changed.node)?.is_some_and(|place| is_ours(&place)))
            }
            // Into a folder that not everybody can open who could open the old one.
            "place" => {
                let Some(from) = was("parent").and_then(Value::as_str) else {
                    return Ok(false); // It was only renamed.
                };
                let Some(place) = find(&changed.node)?.filter(|place| is_ours(place)) else {
                    return Ok(false);
                };
                let Some(from) = find(from)? else {
                    return Ok(true); // Nobody knows any more who could open that.
                };
                let everybody = self.everybody();
                let mut all = everybody.all.keys();
                Ok(all.any(|user| is_in(&from, user) && !is_in(&place, user)))
            }
            "settings" => self.may_have_ended(changed, is_ours),
            _ => Ok(false),
        }
    }

    /// The same for an account that was turned off, or a link that was ended.
    fn may_have_ended(&self, changed: &Changed, is_ours: impl Fn(&Place) -> bool) -> Result<bool> {
        let user = stored::id(&changed.node)?;
        let everybody = self.everybody();
        let now = everybody.all.get(&user).map(|person| &person.account);
        let mut ended = Vec::new();
        // Only the node of a user has one.
        let before = changed.was.get("settings").cloned().unwrap_or_default();
        let before = Bag::read(before).unwrap_or_default().user;
        let was_on = before.as_ref().is_some_and(|it| it.state != UserState::Off);
        let is_on = now.is_some_and(|now| now.state != UserState::Off);
        if was_on && !is_on {
            let theirs = self.storage.shared_with(user.as_str());
            let theirs = theirs.map_err(|e| self.wrong(e))?;
            ended.extend(theirs.into_iter().map(|(place, _)| place));
        }
        // Links are kept with whoever made them.
        let links = before.iter().flat_map(|before| &before.connections);
        for link in links.filter(|one| one.on) {
            let mut left = now.into_iter().flat_map(|now| &now.connections);
            if let Some(to) = crate::people::leads_to(link)
                && !left.any(|one| one.id == link.id && one.on)
            {
                ended.push(to.to_string());
            }
        }
        for place in ended {
            match self.place(&stored::id(&place)?) {
                Ok((place, _)) if is_ours(&place) => return Ok(true),
                Ok(_) | Err(Error::NotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    }

    pub fn opened(&self, ask: &op::Opened, at: &Found, me: &Me) -> Result<Page<Opened>> {
        at.whole()?;
        let user = match &ask.user {
            Some(user) => Some(self.person(user)?.id.to_string()),
            None => None,
        };
        let query = nbk_store::Ask {
            below: Some(at.entry.id.clone()),
            user,
            before: place_in_log(ask.after.as_deref())?,
            limit: 500,
            ..Default::default()
        };
        self.openings(me, query, limit(ask.limit), false)
    }

    /// What somebody opened. Whoever only manages avatars sees no more of it than
    /// what they can open themselves, and nothing from that person's own folder.
    /// The same goes for an AI that was only given some folders, and for whoever runs
    /// an avatar: others may have given it something that is closed to them.
    pub fn opened_by(&self, me: &Me, ask: &op::OpenedBy) -> Result<Page<Opened>> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        let themselves = me.id() == &person.id && !me.is_small();
        let query = nbk_store::Ask {
            user: Some(person.id.to_string()),
            through: ask.through.clone(),
            since: ask.since,
            before: place_in_log(ask.after.as_deref())?,
            limit: 500,
            ..Default::default()
        };
        self.openings(me, query, limit(ask.limit), themselves)
    }

    fn openings(
        &self,
        me: &Me,
        mut query: nbk_store::Ask,
        limit: usize,
        all: bool,
    ) -> Result<Page<Opened>> {
        // Written down now, or the last minutes would be missing.
        self.storage.tidy().map_err(|e| self.wrong(e))?;
        let mut items = Vec::new();
        loop {
            let page = self.storage.openings(&query);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(Page { items, next: None });
            };
            query.before = Some((last.first, last.number));
            for opening in &page {
                let Some(it) = self.opening(me, opening, all)? else {
                    continue;
                };
                items.push(it);
                if items.len() == limit {
                    let next = Some(format!("{}/{}", opening.first, opening.number));
                    return Ok(Page { items, next });
                }
            }
        }
    }

    fn opening(&self, me: &Me, it: &Opening, all: bool) -> Result<Option<Opened>> {
        let id = stored::id(&it.node)?;
        let name = match self.place(&id) {
            Ok((place, entry)) if me.sees(&place) => self.called(me, &place, &entry),
            Ok(_) if !all => return Ok(None),
            // It may have another name by now, and that is not theirs to know.
            Ok((place, _)) if me.level(&place).is_none() => "Something closed".into(),
            Ok(_) => "Something that is gone".into(),
            Err(Error::NotFound { .. }) if all => "Something that is gone".into(),
            Err(Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        let item = it.item.as_deref().unwrap_or_default();
        let (item, how) = item.split_once(HOW).unwrap_or((item, ""));
        let at = item.parse().ok();
        let who = self.who(&nbk_store::By {
            user: it.user.clone(),
            through: it.through.clone(),
            really: it.really.clone(),
            ..Default::default()
        });
        let did = self.how_it_was_opened(&id, how);
        Ok(Some(Opened {
            r#ref: at.unwrap_or_else(|| id.into()),
            name,
            who,
            did,
            at: it.first,
            last: it.last,
            times: u32::try_from(it.times).unwrap_or(u32::MAX),
        }))
    }

    /// What they did with it, if its driver says more than that it was opened.
    fn how_it_was_opened(&self, node: &NodeId, how: &str) -> Option<String> {
        if how.is_empty() {
            return None;
        }
        let (_, entry) = self.place(node).ok()?;
        let known = self.drivers.find(&entry.kind)?;
        let def = known.kind.activity.iter().find(|def| def.id == how)?;
        Some(def.text.clone())
    }

    /// What a node takes up. With something in it that is closed to them, only
    /// what they can open all of counts, because the rest would tell how much
    /// that is.
    pub fn usage(&self, me: &Me, at: &Found) -> Result<Usage> {
        at.whole()?;
        let id = at.entry.id.as_str();
        let wrong = |e| self.wrong(e);
        let hidden = self.hidden(me);
        let hides = |id: &NodeId| hidden.is_none_or(|hidden| hidden.contains(id));
        let partly = at.place.holds_nodes && hides(&at.place.id);
        let mut total = self.storage.total(id).map_err(wrong)?;
        let labels = self.storage.usage(id).map_err(wrong)?.into_iter();
        let mut labels: Vec<_> = labels
            .map(|(label, usage)| Label {
                label,
                now: usage.now,
                old: usage.old,
            })
            .collect();
        labels.sort_by_key(|label| std::cmp::Reverse(label.now + label.old));
        if partly {
            total.now = labels.iter().map(|label| label.now).sum();
            total.old = labels.iter().map(|label| label.old).sum();
        }
        let (mut inside, mut trash, mut after) = (Vec::new(), 0, None::<String>);
        loop {
            let page = self.storage.all_children(id, after.as_deref(), 500);
            let page = page.map_err(wrong)?;
            let Some(last) = page.last() else { break };
            after = Some(last.id.clone());
            for child in page {
                if partly {
                    let place = self.place_of(&child)?;
                    if me.level(&place).is_none() || place.holds_nodes && hides(&place.id) {
                        continue;
                    }
                    total.now += child.total.now;
                    total.old += child.total.old;
                }
                let bytes = child.total.now + child.total.old;
                if child.trashed.is_some() {
                    trash += bytes;
                    continue;
                }
                inside.push(Size {
                    r#ref: stored::id(&child.id)?.into(),
                    name: child.name,
                    bytes,
                });
            }
        }
        inside.sort_by_key(|size| std::cmp::Reverse(size.bytes));
        inside.truncate(100);
        Ok(Usage {
            r#ref: at.at(),
            now: total.now,
            old: total.old,
            trash,
            labels,
            quota: at.place.bag.quota,
            inside,
        })
    }

    pub fn set_quota(
        &self,
        me: &Me,
        by: &nbk_store::By,
        at: &Found,
        bytes: Option<u64>,
    ) -> Result<Settings> {
        at.whole()?;
        if !at.place.holds_nodes {
            return Err(Error::bad_input("ref", "only a folder has a quota"));
        }
        let _alone = self.alone();
        let me = &self.me(&me.caller)?;
        // They may not be able to open it, such as the folder of a person.
        let (place, entry) = self.place(&at.place.id)?;
        self.runs_above(me, &place)?;
        let mut bag = place.bag.clone();
        bag.quota = bytes;
        let rev = self.set_bag(&place, by, entry.rev, &bag)?;
        let mut out = bag.settings(rev);
        if me.level(&place).is_none() {
            out.own = Value::Null;
        }
        // Those are for whoever runs the organization.
        out.servers.clear();
        Ok(out)
    }

    /// Admin on the folder above. A quota is not lifted from the inside.
    pub fn runs_above(&self, me: &Me, place: &Place) -> Result<()> {
        let above = place.above.as_deref().unwrap_or(place);
        match me.level(above) >= Some(Level::Admin) {
            true => Ok(()),
            false => {
                let needs = Level::Admin;
                Err(Error::NoAccess { needs })
            }
        }
    }

    /// An error if so many more bytes do not fit in a folder, or in one above it.
    pub fn has_room(&self, me: &Me, place: &Place, more: u64) -> Result<()> {
        place.up().try_for_each(|folder| {
            self.fits_in(me, folder, more)?;
            self.fits_with_maker(folder, more)
        })
    }

    /// The same for something from outside. Nobody there has to know which folder is
    /// full.
    pub fn has_room_for_door(&self, place: &Place, more: u64) -> Result<()> {
        for folder in place.up() {
            self.fits_with_maker(folder, more).map_err(|e| match e {
                Error::Full { .. } => Error::Full {
                    what: "where this goes".into(),
                },
                e => e,
            })?;
            let Some(quota) = folder.bag.quota else {
                continue;
            };
            let total = self.storage.total(folder.id.as_str());
            let total = total.map_err(|e| self.wrong(e))?;
            if (total.now + total.old).saturating_add(more) > quota {
                return Err(Error::Full {
                    what: "where this goes".into(),
                });
            }
        }
        Ok(())
    }

    /// An error if so many more bytes in the folder of an avatar are more than there is
    /// room for: that of whoever made it, with all the others they made and their own.
    pub fn fits_with_maker(&self, folder: &Place, more: u64) -> Result<()> {
        if more == 0 || folder.bag.user.is_none() {
            return Ok(());
        }
        let everybody = self.everybody();
        let pays = everybody.pays_for(&folder.id);
        let home = self.place(&pays)?.0;
        let Some(quota) = home.bag.quota else {
            return Ok(());
        };
        let mut all = more;
        for one in everybody.all.keys() {
            if everybody.pays_for(one) == pays {
                let total = self.storage.total(one.as_str());
                let total = total.map_err(|e| self.wrong(e))?;
                all = all.saturating_add(total.now + total.old);
            }
        }
        match all > quota {
            true => Err(Error::Full {
                what: format!("the room of {} and the avatars they made", home.name),
            }),
            false => Ok(()),
        }
    }

    /// An error if so many more bytes do not fit in this one folder.
    pub fn fits_in(&self, me: &Me, folder: &Place, more: u64) -> Result<()> {
        let Some(quota) = folder.bag.quota.filter(|_| more > 0) else {
            return Ok(());
        };
        let total = self.storage.total(folder.id.as_str());
        let total = total.map_err(|e| self.wrong(e))?;
        if (total.now + total.old).saturating_add(more) > quota {
            let what = me.calls(folder);
            return Err(Error::Full { what });
        }
        Ok(())
    }
}

/// What the core itself says about a change to a node.
pub(crate) fn words(to: &nbk_store::To, was: &Place) -> Option<Line> {
    use nbk_store::To;
    let mut values = Fields::new();
    let (id, text) = match to {
        To::Place { parent, name } => {
            let here = was.above.as_ref().is_some_and(|a| a.id.as_str() == parent);
            if here {
                values.insert("name".into(), Value::from(was.name.as_str()));
            }
            match here {
                true => ("_renamed", "renamed it from {name}"),
                // Whoever reads this may never have known what it was called where
                // it came from.
                false if *name == was.name => ("_moved", "moved it here"),
                false => ("_moved", "moved it here, and renamed it"),
            }
        }
        To::Share { user, share } => {
            values.insert("user".into(), user.as_str().into());
            match share {
                Some(share) => {
                    let level = match share.level {
                        Level::Read => "Read",
                        Level::Write => "Write",
                        Level::Admin => "Admin",
                    };
                    values.insert("level".into(), level.into());
                    ("_shared", "gave {user} {level}")
                }
                None => ("_unshared", "took back what {user} had here"),
            }
        }
        To::Trashed(true) => ("_trashed", "put it in the trash"),
        To::Trashed(false) => ("_restored", "took it out of the trash"),
        To::Limited(true) => ("_limited", "limited it to its own list of people"),
        To::Limited(false) => ("_opened", "opened it to everybody who can open the folder"),
        To::Look { look, .. } => {
            let now = crate::look::read(look);
            if let Some(emoji) = &now.emoji {
                values.insert("emoji".into(), emoji.as_str().into());
            }
            ("_look", crate::look::words(&was.look, &now))
        }
        To::Secret { .. } => ("_secret", "changed a password"),
        // What is kept about an account is between them and the core.
        To::Settings(_) if was.bag.user.is_some() => return None,
        To::Settings(_) => ("_settings", "changed the settings"),
        To::Account(_) | To::Link(_) => return None,
    };
    Some(Line {
        id: id.into(),
        text: text.into(),
        values,
        by: None,
    })
}
