//! Bringing what people changed here over to the other server.
//!
//! Whoever changes something is done at once, because it is safe here. Then it is
//! carried over, usually within a second. If the server is not there, it waits,
//! and the node says so.
//!
//! What has to be done is never written down. A node is only noted as one that may
//! need something, and what that is follows from comparing the tree with what is
//! known over there. So whatever happened in between, and however often it is
//! tried, it ends with the two being the same.

use super::keep::Copied;
use super::names::{beside, can_be_reached};
use super::rules::Unwanted;
use super::{IS_HEAVY, Known, KnownFile, Lane, READ_TO, THERE, WAITS, Waits, Way, join};
use crate::drivers::Work;
use crate::live::Bell;
use crate::place::Place;
use crate::{Inner, Tree, hold, ids, stored};
use nbk_core::{Error, NodeId, NoticeKind, Result, Time};
use nbk_driver::{
    Blob, Body, Change, Error as Wrong, FileThere, Outcome, Over, Progress, Put, Seen, Source,
    Value, async_trait, json,
};
use nbk_store::{Create, Entry as Stored, Held, Keep, Lies, Line, Settled, To};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::runtime::Handle;
use tokio::sync::OwnedSemaphorePermit;

/// How many nodes are carried at once, for all servers together. Each server has
/// lines of its own on top of that.
const HANDS: usize = 16;
/// How long a node stands in one of those before another one has its turn.
const TURN: Duration = Duration::from_millis(200);
/// The longest a single step over there may take, such as writing a large file.
/// What stops moving is given up much sooner, by the connection itself.
const LONG: Duration = Duration::from_secs(24 * 60 * 60);
/// The longest pause between two tries.
const LONGEST_PAUSE: Time = 10 * 60 * 1000;
/// How often something has to fail before whoever did it is told.
const TOLD: u32 = 3;
/// How many things can go to the trash together with their folder.
const MOST: usize = 20_000;

/// How carrying one node went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Went {
    /// It is over there as it is here.
    Well,
    /// Something was different than expected. It is looked at again right away.
    Again,
    /// Others have to go first.
    Later,
}

/// What is in the way, and whether that is about the server or the thing itself.
struct Stuck {
    why: Error,
}

impl From<Error> for Stuck {
    fn from(why: Error) -> Self {
        Self { why }
    }
}

type Going = std::result::Result<Went, Stuck>;

/// Contents of a node, on their way out.
struct Ours {
    tree: Arc<Inner>,
    id: String,
    bytes: u64,
}

#[async_trait]
impl Source for Ours {
    async fn open(&self, from: u64) -> nbk_driver::Result<Body> {
        let bytes = self.tree.storage.read_blob_from(&self.id, from);
        let bytes = bytes.map_err(|e| Wrong::broken(e.to_string()))?;
        Ok(Body {
            bytes: Some(self.bytes.saturating_sub(from)),
            from: Box::new(crate::contents::Waiting(bytes)),
        })
    }
}

/// Writes down how far an upload got.
struct Far {
    tree: Arc<Inner>,
    node: NodeId,
}

#[async_trait]
impl Progress for Far {
    async fn got(&self, so_far: Value) -> nbk_driver::Result<()> {
        let noted = self.tree.write_so_far(&self.node, so_far);
        noted.map_err(|e| Wrong::broken(e.to_string()))
    }
}

/// Finding out what there is to do.
impl Inner {
    /// Reads what changed since the last time, and writes down every node that may have
    /// to be carried over.
    pub(super) fn notice_changes(&self) -> Result<()> {
        if !self.any_away()? {
            return Ok(());
        }
        let _one = hold(&self.away.noticing);
        let kept = self.storage.kept(READ_TO, "").map_err(|e| self.wrong(e))?;
        let Some(mut after) = kept.and_then(|kept| kept.value.as_i64()) else {
            return self.read_to_the_end();
        };
        let first = after;
        loop {
            let page = self.storage.changes(after, 500);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else { break };
            after = last.number;
            let mut found = Vec::new();
            let mut seen = HashSet::new();
            let back: HashSet<_> = page
                .iter()
                .filter(|changed| changed.what == "trashed")
                .map(|changed| changed.node.clone())
                .collect();
            for changed in page {
                let theirs = changed.by.through.as_deref() == Some(THERE);
                let matters = matches!(&*changed.what, "made" | "contents" | "place" | "trashed");
                if theirs || !matters || !seen.insert(changed.node.clone()) {
                    continue;
                }
                let back = back.contains(&changed.node);
                let id = stored::id(&changed.node)?;
                let place = match self.place(&id) {
                    Err(Error::NotFound { .. }) => continue,
                    place => place?.0,
                };
                if place.is_away().is_some() || self.known_there(&id)?.is_some_and(|k| k.root != id)
                {
                    let user = changed.by.user;
                    let back = back || self.waits(&id)?.is_some_and(|waits| waits.back);
                    found.push((
                        id,
                        Some(Waits {
                            user,
                            back,
                            ..Waits::default()
                        }),
                    ));
                }
            }
            self.write_waits(found)?;
        }
        match after == first {
            true => Ok(()),
            false => self.has_read_to(after),
        }
    }

    fn has_read_to(&self, number: i64) -> Result<()> {
        self.keep_away(vec![Keep {
            kind: READ_TO.into(),
            key: String::new(),
            owner: None,
            value: Some(number.into()),
        }])
    }

    /// From here on changes matter. Called before the first connected folder is
    /// made, so that nothing in it is missed.
    pub fn read_to_the_end(&self) -> Result<()> {
        if self
            .storage
            .kept(READ_TO, "")
            .map_err(|e| self.wrong(e))?
            .is_some()
        {
            return Ok(());
        }
        let last = self.storage.last_change();
        self.has_read_to(last.map_err(|e| self.wrong(e))?)
    }

    /// The nodes that can be tried now.
    fn ready(&self) -> Result<Vec<NodeId>> {
        self.notice_changes()?;
        if !self.any_away()? {
            return Ok(vec![]);
        }
        let now = (self.clock)();
        let kept = self.storage.kept_by(WAITS, None);
        let mut out = Vec::new();
        for kept in kept.map_err(|e| self.wrong(e))? {
            let waits: Waits = super::read(kept.value)?;
            let id = stored::id(&kept.key)?;
            if waits.until <= now && !hold(&self.away.carrying).contains(&id) {
                out.push(id);
            }
        }
        // If a server does not answer, one of them finds out whether it is back.
        if !hold(&self.away.trouble).is_empty() {
            let mut tried = HashSet::new();
            out.retain(|id| match self.root_of(id) {
                Ok(Some(root)) if self.trouble_away(&root).is_some() => tried.insert(root),
                _ => true,
            });
        }
        Ok(out)
    }

    /// The connected folder that a node is in, or was as far as anybody knows.
    fn root_of(&self, id: &NodeId) -> Result<Option<NodeId>> {
        if let Some(known) = self.known_there(id)? {
            return Ok(Some(known.root));
        }
        match self.place(id) {
            Ok((place, _)) => Ok(place.is_away().map(|root| root.id.clone())),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// A place in the line of the server that a node is for. What is large has one
    /// of its own. `None` if others are before it.
    fn turn_there(&self, id: &NodeId) -> Result<Option<Option<OwnedSemaphorePermit>>> {
        let Some(root) = self.root_of(id)? else {
            return Ok(Some(None));
        };
        let lanes = self.lanes(&root);
        let bytes = self
            .place(id)
            .map_or(0, |(_, entry)| entry.bytes.unwrap_or_default());
        let line = match bytes >= IS_HEAVY {
            true => lanes.heavy,
            false => lanes.light,
        };
        let wait = async { tokio::time::timeout(TURN, line.acquire_owned()).await };
        let turn = Handle::current().block_on(wait);
        Ok(turn.ok().and_then(std::result::Result::ok).map(Some))
    }

    fn write_so_far(&self, node: &NodeId, so_far: Value) -> Result<()> {
        let waits = self.waits(node)?.unwrap_or_default();
        self.write_waits(vec![(node.clone(), Some(Waits { so_far, ..waits }))])
    }
}

/// Keeps a node to one pair of hands.
struct Carrying<'a>(&'a Inner, NodeId);

impl Drop for Carrying<'_> {
    fn drop(&mut self) {
        hold(&self.0.away.carrying).remove(&self.1);
    }
}

/// Somebody at work.
struct Hand<'a>(&'a Inner);

impl Drop for Hand<'_> {
    fn drop(&mut self) {
        self.0.away.hands.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Tree {
    /// Carries over whatever can go, with nobody waiting.
    pub(crate) async fn carry_on(&self) {
        let waiting = !hold(&self.0.away.ready).is_empty();
        if !waiting {
            let ready = self.wait(|tree, _| tree.ready()).await.unwrap_or_default();
            hold(&self.0.away.ready).extend(ready);
        }
        let ready = hold(&self.0.away.ready).len();
        let hands = &self.0.away.hands;
        while hands.load(Ordering::Acquire) < HANDS.min(ready) {
            hands.fetch_add(1, Ordering::AcqRel);
            let tree = self.0.clone();
            tokio::task::spawn_blocking(move || {
                let _hand = Hand(&tree);
                while !*tree.runs.stop.borrow() {
                    let next = hold(&tree.away.ready).pop_front();
                    let Some(next) = next else { break };
                    tree.carry(&next);
                }
            });
        }
        let roots = self.wait(|tree, _| tree.roots_with_unwanted()).await;
        for root in roots.unwrap_or_default() {
            let tree = self.0.clone();
            tokio::task::spawn_blocking(move || tree.remove_unwanted(&root));
        }
    }

    /// Carries over everything that can go, and waits for it. `false` if something
    /// is left that has to wait. For tests.
    pub async fn carry_everything(&self) -> Result<bool> {
        for _ in 0..200 {
            let ready = self.wait(|tree, _| tree.ready()).await?;
            if ready.is_empty() {
                break;
            }
            for node in ready {
                let tree = self.0.clone();
                let carried = tokio::task::spawn_blocking(move || tree.carry(&node));
                carried.await.map_err(|e| Error::broken(e.to_string()))?;
            }
        }
        self.wait(|tree, _| {
            for root in tree.roots_with_unwanted()? {
                tree.remove_unwanted(&root);
            }
            let left = tree.storage.kept_by(WAITS, None);
            let left = left.map_err(|e| tree.wrong(e))?.is_empty();
            Ok(left && tree.roots_with_unwanted()?.is_empty())
        })
        .await
    }
}

impl Inner {
    /// Carries one node over, and writes down how that went.
    fn carry(&self, id: &NodeId) {
        if !hold(&self.away.carrying).insert(id.clone()) {
            return;
        }
        let _this = Carrying(self, id.clone());
        let before = match self.waits(id) {
            Ok(Some(before)) if before.until <= (self.clock)() => before,
            _ => return,
        };
        // If others are before it, it is tried again in a moment.
        let Ok(Some(_turn)) = self.turn_there(id) else {
            return;
        };
        // As long as something is different than it seemed, but not forever.
        let mut went = Ok(Went::Again);
        for _ in 0..5 {
            went = self.carry_once(id, &Work::new());
            if !matches!(went, Ok(Went::Again)) {
                break;
            }
        }
        self.tell();
        if let Err(e) = self.has_gone(id, before, went) {
            (self.trouble)(&format!("nobody knows whether {id} was carried over: {e}"));
        }
    }

    fn has_gone(&self, id: &NodeId, before: Waits, went: Going) -> Result<()> {
        let now = (self.clock)();
        let went_later = matches!(went, Ok(Went::Later));
        let (why, wait) = match went {
            Ok(Went::Well) => {
                self.is_done(id)?;
                // Whoever has it open reads that it is only here so far, and why.
                if before.why.is_some()
                    && let Some((root, _)) = self.way_there(id)?
                {
                    self.live.ring(Bell::Away(root));
                }
                return Ok(());
            }
            Ok(Went::Again) => (None, 1000),
            // Others go first, and that may take a while.
            Ok(Went::Later) => (None, 1000 << before.later.min(6)),
            Err(Stuck { why }) => (Some(why), 1000 << before.tries.min(10)),
        };
        let later = match went_later {
            true => before.later + 1,
            false => 0,
        };
        let now_noted = self.waits(id)?.unwrap_or_default();
        let tries = before.tries + u32::from(why.is_some());
        // The same reason for everything in it is told once, with the folder.
        let silent = matches!(why, Some(Error::Unavailable { .. }) | None);
        if tries == TOLD
            && !silent
            && let (Some(user), Some(why)) = (&before.user, &why)
        {
            self.tell_about(id, user, why)?;
        }
        let waits = Waits {
            tries,
            later,
            until: now + wait.min(LONGEST_PAUSE),
            why: why.map(|why| in_words(&why)),
            back: now_noted.back || before.back,
            user: now_noted.user.or(before.user),
            so_far: now_noted.so_far,
        };
        self.write_waits(vec![(id.clone(), Some(waits))])
    }

    /// Unless somebody changed it again meanwhile. Then there is a new change in the
    /// list, and it is noted again after this.
    fn is_done(&self, id: &NodeId) -> Result<()> {
        self.notice_changes()?;
        if let Ok((place, entry)) = self.place(id)
            && let Some(known) = self.known_there(id)?
        {
            let is_there = known.is_in_place(&entry)
                && place.is_away().is_some()
                && (known.is_folder() || known.is_written(&entry));
            if place.in_trash().is_some() || !is_there {
                return Ok(());
            }
        }
        self.write_waits(vec![(id.clone(), None)])
    }

    fn tell_about(&self, id: &NodeId, user: &str, why: &Error) -> Result<()> {
        let (place, entry) = self.place(id)?;
        let user = stored::id(user)?;
        // By now they may not be able to open it.
        if place.reach(&user).here.level((self.clock)()).is_none() {
            return Ok(());
        }
        let tell = self.core_tells(
            NoticeKind::Away,
            &user,
            "{name} could not be brought to the other server: {why}",
            json!({ "name": entry.name, "why": in_words(why) }),
        )?;
        self.tell_now(id, &self.there_by(), vec![tell])
    }

    fn carry_once(&self, id: &NodeId, work: &Work) -> Going {
        let known = self.known_there(id)?.filter(|known| known.root != *id);
        let (place, entry) = match self.place(id) {
            // Whoever deleted it for good said what is not wanted over there.
            Err(Error::NotFound { .. }) => {
                self.write_known(vec![(id.clone(), None)])?;
                return Ok(Went::Well);
            }
            found => found?,
        };
        let root = place.is_away().map(|root| root.id.clone());
        for root in root.iter().chain(known.iter().map(|known| &known.root)) {
            match self.place(root) {
                // Somebody let go of the whole connected folder. Over there
                // everything stays as it is.
                Ok((root, _)) if root.in_trash().is_some() => return Ok(Went::Later),
                Err(Error::NotFound { .. }) => {
                    self.write_known(vec![(id.clone(), None)])?;
                    return Ok(Went::Well);
                }
                found => found?,
            };
        }
        let thrown = place.in_trash().is_some();
        match (root, known) {
            (_, Some(known)) if thrown => self.throw_there(id, &place, &entry, &known, work),
            _ if thrown => Ok(Went::Well),
            (root, Some(known)) if root.as_ref() != Some(&known.root) => {
                self.bring_home(id, &entry, &known, work)
            }
            (None, _) => Ok(Went::Well),
            (Some(root), known) => {
                let root = self.place(&root)?.0;
                match place.holds_nodes {
                    true => self.carry_folder(id, &place, &entry, &root, known, work),
                    false => self.carry_file(id, &place, &entry, &root, known, work),
                }
            }
        }
    }
}

/// The reason, without how it is called here.
fn in_words(why: &Error) -> String {
    match why {
        Error::BadInput { why, .. } | Error::Refused { why } => why.clone(),
        why => why.to_string(),
    }
}

/// Putting something where it is in the tree.
impl Inner {
    /// Where the folder of a node is over there. If it is not there yet, or any folder
    /// on the way to it is still somewhere else, that one goes first. Otherwise
    /// something could be put into a folder that is about to come out of it.
    fn folder_there(&self, place: &Place) -> Result<Option<(NodeId, String)>> {
        let missing = || Error::broken("a node that is nowhere");
        let folder = place.above.as_ref().ok_or_else(missing)?;
        for above in folder.up().take_while(|above| above.elsewhere.is_none()) {
            let entry = self.place(&above.id)?.1;
            if self
                .known_there(&above.id)?
                .is_some_and(|known| known.is_in_place(&entry))
            {
                continue;
            }
            if self.waits(&above.id)?.is_none() {
                self.write_waits(vec![(above.id.clone(), Some(Waits::default()))])?;
            }
            return Ok(None);
        }
        self.way_there(&folder.id)
    }

    fn carry_folder(
        &self,
        id: &NodeId,
        place: &Place,
        entry: &Stored,
        root: &Place,
        known: Option<Known>,
        work: &Work,
    ) -> Going {
        if known.as_ref().is_some_and(|known| known.is_in_place(entry)) {
            // Somebody may have found it there before whoever made it heard of that.
            let deep = self.waits(id)?.is_some_and(|waits| waits.back);
            self.wait_for_all(id, deep)?;
            return Ok(Went::Well);
        }
        let Some((_, folder)) = self.folder_there(place)? else {
            return Ok(Went::Later);
        };
        let way = self.way(&root.id, Lane::Held)?;
        let at = join(&folder, &entry.name);
        if let Some(known) = known {
            return self.rename_there(id, entry, &way, &known, &at, work);
        }
        // If there is one already, that is fine, unless it only is another name for a
        // folder that whoever made this one may not open.
        if self.has_limited(&root.id)? {
            let look = way.there()?.look(&way.cx, &at);
            let there = self.ask_there(&way, work, look)?.is_some();
            if there && !self.is_listed(&way, &folder, &entry.name, work)? {
                let why = "the server takes this name for something else that it has";
                return Err(Error::bad_input("file", why).into());
            }
        }
        let made = way.there()?.make_folder(&way.cx, &at);
        match self.ask_there(&way, work, made) {
            // There is a file with that name.
            Err(Error::Conflict { .. }) => return self.step_aside(id, entry),
            Err(Error::NotFound { .. }) => return self.folder_is_gone(entry),
            made => made?,
        }
        let folder = self.folder_of(entry)?;
        self.write_known(vec![(
            id.clone(),
            Some(Known {
                root: root.id.clone(),
                folder,
                name: entry.name.clone(),
                shown: None,
                file: None,
                at: (self.clock)(),
                looked: None,
            }),
        )])?;
        Ok(Went::Again)
    }

    /// Where something should go, there is no folder any more. Looking at the one that
    /// was above it finds out what became of it.
    fn folder_is_gone(&self, entry: &Stored) -> Going {
        let folder = self.folder_of(entry)?;
        let above = self.known_there(&folder)?.map(|known| known.folder);
        self.look_soon(&above.unwrap_or(folder));
        Ok(Went::Later)
    }

    fn folder_of(&self, entry: &Stored) -> Result<NodeId> {
        let missing = || Error::broken("a node that is nowhere");
        stored::id(entry.parent.as_deref().ok_or_else(missing)?)
    }

    /// Writes down everything in a folder that is not over there, to go after it. `deep`
    /// also looks into the folders that are there.
    fn wait_for_all(&self, folder: &NodeId, deep: bool) -> Result<()> {
        let mut open = vec![folder.clone()];
        while let Some(folder) = open.pop() {
            let mut after: Option<String> = None;
            loop {
                let page = self
                    .storage
                    .all_children(folder.as_str(), after.as_deref(), 500);
                let page = page.map_err(|e| self.wrong(e))?;
                let Some(last) = page.last() else { break };
                after = Some(last.id.clone());
                let mut all = Vec::new();
                for child in page.into_iter().filter(|child| child.trashed.is_none()) {
                    let id = stored::id(&child.id)?;
                    match self.known_there(&id)? {
                        None => all.push((id, Some(Waits::default()))),
                        Some(known) if deep && known.is_folder() => open.push(id),
                        Some(_) => {}
                    }
                }
                self.write_waits(all)?;
            }
        }
        Ok(())
    }

    /// Moves or renames something over there.
    fn rename_there(
        &self,
        id: &NodeId,
        entry: &Stored,
        way: &Way,
        known: &Known,
        at: &str,
        work: &Work,
    ) -> Going {
        let gone = |tree: &Self| -> Going {
            // Somebody removed it there. It goes there again from here, as far as
            // that is possible.
            tree.write_known(vec![(id.clone(), None)])?;
            Ok(Went::Again)
        };
        let Some((_, from)) = self.way_there(id)? else {
            return gone(self);
        };
        if from != at {
            let renamed = way.there()?.rename(&way.cx, &from, at, seen(known));
            match self.ask_long(way, work, LONG, renamed) {
                Err(Error::Conflict { .. }) => return self.step_aside(id, entry),
                Err(Error::NotFound { .. }) => return gone(self),
                renamed => renamed?,
            }
            self.has_left(&way.root, &from);
        }
        let known = Known {
            folder: self.folder_of(entry)?,
            name: entry.name.clone(),
            shown: None,
            at: (self.clock)(),
            ..known.clone()
        };
        self.write_known(vec![(id.clone(), Some(known))])?;
        Ok(Went::Again)
    }

    /// Something over there has the name that ours should get. Ours takes another
    /// one, and the other shows up beside it.
    fn step_aside(&self, id: &NodeId, entry: &Stored) -> Going {
        let folder = self.folder_of(entry)?;
        let who = self.who(&self.who_wrote(id)?).user.map(|user| user.name);
        let name = match self.drivers.holds_nodes(&entry.kind) {
            // Free here, and most likely there as well.
            true => entry.name.clone(),
            false => beside(&entry.name, who.as_deref().unwrap_or("here")),
        };
        let name = match name == entry.name {
            true => nbk_core::free_name(&name, |key| {
                key == nbk_core::name_key(&entry.name)
                    || !matches!(self.child(&folder, key), Ok(None))
            }),
            false => self.name_in(&folder, &name, true, Some(id))?,
        };
        let to = To::Place {
            parent: folder.to_string(),
            name,
        };
        self.edit_there(entry, to, vec![])?;
        self.look_soon(&folder);
        Ok(Went::Again)
    }

    fn carry_file(
        &self,
        id: &NodeId,
        place: &Place,
        entry: &Stored,
        root: &Place,
        known: Option<Known>,
        work: &Work,
    ) -> Going {
        let Some((_, folder)) = self.folder_there(place)? else {
            return Ok(Went::Later);
        };
        let at = join(&folder, &entry.name);
        let way = self.way(&root.id, Lane::Held)?;
        if let Some(known) = &known
            && !known.is_in_place(entry)
        {
            return self.rename_there(id, entry, &way, known, &at, work);
        }
        // Where it has another name than here.
        let at = match &known {
            Some(known) => join(&folder, &known.name),
            None => at,
        };
        if known.as_ref().is_some_and(|known| known.is_written(entry)) {
            return Ok(Went::Well);
        }
        let versions = self.storage.versions(entry.id.as_str());
        let versions = versions.map_err(|e| self.wrong(e))?;
        let Some(now) = versions.first() else {
            // Made without anything in it. That is a file as well.
            return self.is_empty(id, entry);
        };
        if now.lies != Lies::Here {
            // It was taken back to something that only the server has, or the program
            // died before anybody noted where it is.
            return match self.bring(id, &now.blob, Lane::Held, work) {
                Ok(held) => {
                    self.is_brought(id, now, held)?;
                    Ok(Went::Again)
                }
                Err(Error::NotFound { .. }) => self.is_it_there(id, entry, &way, &at, known, work),
                Err(e) => Err(e.into()),
            };
        }
        let version = known.as_ref().and_then(|known| known.file.as_ref());
        if version.is_some_and(|file| file.version.is_empty()) {
            // Nobody knows what exactly is there, so nothing is written over it.
            return self.both_changed(id, entry, &way, &at, known.as_ref(), &now.blob, work);
        }
        // What is over there is about to be replaced.
        if let Some(file) = known.as_ref().and_then(|known| known.file.as_ref()) {
            if way.promises().versions {
                self.write_was(id, &file.blob, (&root.id, &at), &file.version)?;
            } else if let Some(old) = versions.iter().find(|old| file.is(&old.blob.id)) {
                match self.keep_copy(root, id, old, work) {
                    // Somebody changed it there. That is found out in a moment.
                    Err(Error::Conflict { .. } | Error::NotFound { .. }) => {
                        return self.both_changed(
                            id,
                            entry,
                            &way,
                            &at,
                            known.as_ref(),
                            &now.blob,
                            work,
                        );
                    }
                    kept => kept?,
                };
            }
        }
        let over = match known.as_ref().and_then(|known| known.file.as_ref()) {
            Some(file) => Over::Version(file.version.clone()),
            None => Over::Nothing,
        };
        let put = Put {
            at: at.clone(),
            over,
            bytes: now.blob.bytes,
            sha256: now.blob.id.clone(),
            from: Arc::new(Ours {
                tree: self.arc(),
                id: now.blob.id.clone(),
                bytes: now.blob.bytes,
            }),
            before: self
                .waits(id)?
                .map(|waits| waits.so_far)
                .unwrap_or_default(),
            progress: Arc::new(Far {
                tree: self.arc(),
                node: id.clone(),
            }),
        };
        let written = way.there()?.write(&way.cx, put);
        let file = match self.ask_long(&way, work, LONG, written) {
            Err(Error::Conflict { .. }) => {
                return self.both_changed(id, entry, &way, &at, known.as_ref(), &now.blob, work);
            }
            // The folder is gone over there.
            Err(Error::NotFound { .. }) => return self.folder_is_gone(entry),
            written => written?.file,
        };
        let file = file.ok_or_else(|| Error::broken("a file became a folder"))?;
        let name = known.as_ref().map_or(&entry.name, |known| &known.name);
        self.is_there(id, entry, root, name, &file, &now.blob)?;
        self.lies_now(id, now.rev, Settled::There)?;
        self.let_copy_go(root, id, now.rev)?;
        // Whatever was saved here and replaced before it ever went there.
        for old in versions.iter().skip(1).filter(|old| old.lies == Lies::Here) {
            if self.keep_copy(root, id, old, work)? == Copied::TooLarge {
                self.lies_now(id, old.rev, Settled::There)?;
            }
        }
        Ok(Went::Again)
    }

    fn lies_now(&self, id: &NodeId, rev: i64, to: Settled) -> Result<()> {
        let settled = self.storage.settle(id.as_str(), rev, to);
        settled.map_err(|e| self.wrong(e))
    }

    /// Writes down that some contents of a node are over there.
    fn is_there(
        &self,
        id: &NodeId,
        entry: &Stored,
        root: &Place,
        name: &str,
        file: &FileThere,
        blob: &Blob,
    ) -> Result<()> {
        let known = Known {
            root: root.id.clone(),
            folder: self.folder_of(entry)?,
            name: name.to_owned(),
            shown: (name != entry.name).then(|| entry.name.clone()),
            file: Some(KnownFile::new(&file.version, file.bytes, &blob.id)),
            at: (self.clock)(),
            looked: None,
        };
        self.write_known(vec![(id.clone(), Some(known))])?;
        self.write_so_far(id, Value::Null)
    }

    /// Gives a file that has no contents some, with nothing in them.
    fn is_empty(&self, id: &NodeId, entry: &Stored) -> Going {
        let held = self.storage.put_blob("contents", &mut std::io::empty());
        let held = held.map_err(|e| self.wrong(e))?;
        self.save_there(id, entry, held)?;
        Ok(Went::Again)
    }

    fn save_there(&self, id: &NodeId, entry: &Stored, held: Held) -> Result<()> {
        let outcome = Outcome {
            changes: vec![Change::Contents(Blob::clone(held.blob()))],
            ..Outcome::default()
        };
        let _along = self.along();
        let saved = self.storage.save(nbk_store::Save {
            node: id.to_string(),
            kind: self.drivers.get(&entry.kind)?.stored.clone(),
            by: self.there_by(),
            base: nbk_store::Base::Whole(entry.rev),
            runner: None,
            woken: None,
            outcome,
            blobs: vec![held],
            tell: vec![],
            only_for: None,
            undo: nbk_driver::Undo::Automatic,
            needs: None,
        });
        match saved {
            Err(e) if Self::is_stale(&e) => Ok(()),
            saved => saved.map(|_| ()).map_err(|e| self.wrong(e)),
        }
    }

    /// The tree has a file whose contents nobody has here. If it is over there, that
    /// is what it is. If not, there is nothing left of it.
    fn is_it_there(
        &self,
        id: &NodeId,
        entry: &Stored,
        way: &Way,
        at: &str,
        known: Option<Known>,
        work: &Work,
    ) -> Going {
        let look = way.there()?.look(&way.cx, at);
        let found = self.ask_there(way, work, look)?;
        match found.and_then(|thing| thing.file) {
            Some(file) => {
                let folder = self.folder_of(entry)?;
                let known = known.unwrap_or_else(|| Known {
                    root: way.root.clone(),
                    folder,
                    name: entry.name.clone(),
                    shown: None,
                    file: None,
                    at: 0,
                    looked: None,
                });
                self.take_theirs(id, entry, &known, file, true)?;
            }
            None => {
                self.write_known(vec![(id.clone(), None)])?;
                self.edit_there(entry, To::Trashed(true), vec![])?;
            }
        }
        Ok(Went::Again)
    }

    /// A file is not what it was over there, and it was changed here as well. Both
    /// stay: theirs under the name, and ours beside it.
    #[allow(clippy::too_many_arguments, reason = "it is one step of the one above")]
    fn both_changed(
        &self,
        id: &NodeId,
        entry: &Stored,
        way: &Way,
        at: &str,
        known: Option<&Known>,
        ours: &Blob,
        work: &Work,
    ) -> Going {
        let look = way.there()?.look(&way.cx, at);
        let Some(thing) = self.ask_there(way, work, look)? else {
            // They removed it, and somebody here still worked on it. It stays.
            self.write_known(vec![(id.clone(), None)])?;
            return Ok(Went::Again);
        };
        let root = self.place(&way.root)?.0;
        let Some(theirs) = thing.file else {
            return self.step_aside(id, entry);
        };
        if theirs.bytes == ours.bytes && self.is_the_same(way, at, &theirs, ours, work)? {
            // It did arrive, and nobody heard of it.
            let name = known.map_or(&entry.name, |known| &known.name);
            self.is_there(id, entry, &root, name, &theirs, ours)?;
            return Ok(Went::Again);
        }
        let Some(known) = known else {
            return self.step_aside(id, entry);
        };
        self.put_beside(id, entry, ours)?;
        self.take_theirs(id, entry, known, theirs, false)?;
        Ok(Went::Again)
    }

    /// Whether a file over there is ours, byte for byte.
    fn is_the_same(
        &self,
        way: &Way,
        at: &str,
        theirs: &FileThere,
        ours: &Blob,
        work: &Work,
    ) -> Result<bool> {
        let read = way.there()?.read(&way.cx, at, &theirs.version, 0);
        let body = match self.ask_there(way, work, read) {
            Err(Error::Conflict { .. } | Error::NotFound { .. }) => return Ok(false),
            body => body?,
        };
        let from = crate::contents::Slowly {
            // One more than it should be is enough to see that it is not.
            from: Box::new(body.from.take(ours.bytes + 1)),
            patience: self.patience,
            runtime: tokio::runtime::Handle::current(),
        };
        Ok(self.hash_there(from)?.blob().id == ours.id)
    }

    /// Makes a second file next to one, with what somebody wrote here.
    fn put_beside(&self, id: &NodeId, entry: &Stored, ours: &Blob) -> Result<()> {
        let folder = self.folder_of(entry)?;
        let wrote = self.who_wrote(id)?;
        let who = self.who(&wrote).user.map(|user| user.name);
        let name = beside(&entry.name, who.as_deref().unwrap_or("here"));
        let name = self.name_in(&folder, &name, true, None)?;
        let from = self.storage.read_blob(&ours.id);
        let mut from = from.map_err(|e| self.wrong(e))?;
        let held = self.storage.put_blob("contents", &mut from);
        let held = held.map_err(|e| self.wrong(e))?;
        // The same every time, so that a crash in between does not make two.
        let request = format!("beside\u{1f}{id}\u{1f}{}", entry.rev);
        let by = nbk_store::By {
            at: (self.clock)(),
            request: Some(request),
            ..wrote
        };
        let _along = self.along();
        let made = self.storage.create(Create {
            id: ids::node()?,
            parent: Some(folder.to_string()),
            name,
            kind: self.drivers.get(&entry.kind)?.stored.clone(),
            by,
            outcome: Outcome {
                changes: vec![Change::Contents(Blob::clone(held.blob()))],
                ..Outcome::default()
            },
            blobs: vec![held],
            also: vec![],
            said: vec![Line {
                id: "_made".into(),
                text: "changed {name} while somebody else did on the other server, so both stay"
                    .into(),
                values: json!({ "name": entry.name })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                by: None,
            }],
            tell: vec![],
            dated: None,
        });
        let made = stored::id(&made.map_err(|e| self.wrong(e))?.node)?;
        self.write_waits(vec![(made, Some(Waits::default()))])
    }

    /// Who wrote what is in a file now, and not whoever moved it since.
    fn who_wrote(&self, id: &NodeId) -> Result<nbk_store::By> {
        let mut before = None;
        loop {
            let page = self.storage.changes_of(id.as_str(), before, 200);
            let page = page.map_err(|e| self.wrong(e))?;
            let wrote = |c: &&nbk_store::Changed| {
                matches!(&*c.what, "contents" | "made") && c.by.through.as_deref() != Some(THERE)
            };
            if let Some(changed) = page.iter().find(wrote) {
                return Ok(changed.by.clone());
            }
            before = page.last().map(|last| last.number);
            if before.is_none() {
                return Ok(self.nobody());
            }
        }
    }
}

/// Taking something away over there.
impl Inner {
    /// Somebody moved a node out of its connected folder, into the tree or into
    /// another one. Its contents come here first.
    fn bring_home(&self, id: &NodeId, entry: &Stored, known: &Known, work: &Work) -> Going {
        if known.is_folder() {
            self.look_into(id, Lane::Held, work)?;
            let inside = self.known_in(id)?;
            if !inside.is_empty() {
                let waits = inside
                    .into_iter()
                    .map(|(id, _)| (id, Some(Waits::default())));
                let missing = waits.filter(|(id, _)| matches!(self.waits(id), Ok(None)));
                self.write_waits(missing.collect())?;
                return Ok(Went::Later);
            }
        } else {
            let versions = self.storage.versions(id.as_str());
            let versions = versions.map_err(|e| self.wrong(e))?;
            let file = known.file.as_ref();
            // Unless somebody wrote something else here since.
            let its = versions
                .iter()
                .find(|v| file.is_some_and(|file| file.is(&v.blob.id)));
            if let Some(version) = its.filter(|version| version.lies != Lies::Here) {
                let held = match self.bring(id, &version.blob, Lane::Held, work) {
                    Err(Error::Conflict { .. } | Error::NotFound { .. }) => {
                        return self.follow_theirs(id, entry, known, work);
                    }
                    held => held?,
                };
                self.is_brought(id, version, held)?;
            }
        }
        Ok(match self.remove_there(id, entry, known, work)? {
            // It may have to go to another server from here.
            Went::Well => Went::Again,
            other => other,
        })
    }

    /// What somebody took away was changed over there at the last moment. So the
    /// change comes along.
    fn follow_theirs(&self, id: &NodeId, entry: &Stored, known: &Known, work: &Work) -> Going {
        let Some((root, at)) = self.way_there(id)? else {
            self.write_known(vec![(id.clone(), None)])?;
            return Ok(Went::Again);
        };
        let way = self.way(&root, Lane::Held)?;
        let look = way.there()?.look(&way.cx, &at);
        let found = self.ask_there(&way, work, look)?;
        match found.and_then(|thing| thing.file) {
            Some(file) => self.take_theirs(id, entry, known, file, false)?,
            None => {
                // Somebody was faster. Only what is here is left of it.
                self.write_known(vec![(id.clone(), None)])?;
                if entry.lies != Lies::Here && entry.trashed.is_none() {
                    self.edit_there(entry, To::Trashed(true), vec![])?;
                }
            }
        }
        Ok(Went::Again)
    }

    /// Removes something over there whose contents are safe here, or that nobody
    /// wants any more. Only [`Went::Well`] means that it is gone.
    fn remove_there(&self, id: &NodeId, entry: &Stored, known: &Known, work: &Work) -> Going {
        if let Some((root, at)) = self.way_there(id)? {
            let way = self.way(&root, Lane::Held)?;
            let removed = way.there()?.remove(&way.cx, &at, seen(known));
            match self.ask_there(&way, work, removed) {
                Err(Error::Conflict { .. }) if known.is_folder() => {
                    // Something new is in it.
                    hold(&self.away.looked).remove(id);
                    return Ok(Went::Later);
                }
                Err(Error::Conflict { .. }) => return self.follow_theirs(id, entry, known, work),
                Err(Error::NotFound { .. }) => {}
                removed => removed?,
            }
            self.has_left(&root, &at);
        }
        self.write_known(vec![(id.clone(), None)])?;
        Ok(Went::Well)
    }

    /// Somebody put something in the trash. A copy of all that is in it comes here,
    /// and only then does it go over there.
    fn throw_there(
        &self,
        id: &NodeId,
        place: &Place,
        entry: &Stored,
        known: &Known,
        work: &Work,
    ) -> Going {
        let Some(root) = place.is_away() else {
            // The folder it was in went somewhere else, and to the trash there.
            return self.bring_home(id, entry, known, work);
        };
        let versions = self.way(&root.id, Lane::Held)?.promises().versions;
        // What is in it: files, and folders from the outside in.
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        let mut open = vec![(id.clone(), known.clone())];
        while let Some((id, known)) = open.pop() {
            if known.is_folder() {
                self.look_into(&id, Lane::Held, work)?;
                open.extend(self.known_in(&id)?);
                folders.push((id, known));
            } else {
                files.push((id, known));
            }
            if files.len() + folders.len() + open.len() > MOST {
                return self.comes_back_out(
                    id_of(place),
                    &format!(
                        "there are more than {MOST} things in it. Put them in the trash in smaller \
                     parts, or delete it for good"
                    ),
                );
            }
        }
        let bytes = files.iter().filter_map(|(_, known)| known.file.as_ref());
        let bytes: u64 = bytes.map(|file| file.bytes).sum();
        if !versions && bytes > self.keeps(root) {
            let thrown = place.in_trash().unwrap_or(place);
            let why = super::rules::too_large(&thrown.name, self.keeps(root));
            return self.comes_back_out(id_of(place), &why);
        }
        for (id, known) in &files {
            let Some(file) = &known.file else { continue };
            if versions {
                if let Some((root, at)) = self.way_there(id)? {
                    self.write_was(id, &file.blob, (&root, &at), &file.version)?;
                }
                continue;
            }
            let all = self.storage.versions(id.as_str());
            let all = all.map_err(|e| self.wrong(e))?;
            let Some(version) = all.iter().find(|version| file.is(&version.blob.id)) else {
                continue;
            };
            match self.keep_copy(root, id, version, work) {
                Err(Error::Conflict { .. } | Error::NotFound { .. }) => {
                    let entry = self.place(id)?.1;
                    return self.follow_theirs(id, &entry, known, work);
                }
                kept => kept?,
            };
        }
        // From the inside out.
        for (id, known) in files.iter().chain(folders.iter().rev()) {
            // Somebody may have taken it out again meanwhile.
            let (place, entry) = self.place(id)?;
            if place.in_trash().is_none() {
                return Ok(Went::Again);
            }
            match self.remove_there(id, &entry, known, work)? {
                Went::Well => {}
                other => return Ok(other),
            }
        }
        Ok(Went::Well)
    }

    /// Something could not be kept, so it is not removed either.
    fn comes_back_out(&self, thrown: NodeId, why: &str) -> Going {
        let (_, entry) = self.place(&thrown)?;
        if let Some(waits) = self.waits(&thrown)?
            && let Some(user) = waits.user
        {
            self.tell_about(&thrown, &user, &Error::refused(why))?;
        }
        if entry.trashed.is_some() {
            self.edit_there(&entry, To::Trashed(false), vec![])?;
        }
        Ok(Went::Again)
    }

    fn roots_with_unwanted(&self) -> Result<Vec<NodeId>> {
        if !self.any_away()? {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for root in self.roots_away()? {
            if !self.unwanted(&root)?.is_empty() {
                out.push(root);
            }
        }
        Ok(out)
    }

    /// Removes what somebody deleted for good. Nothing of it is kept.
    fn remove_unwanted(&self, root: &NodeId) {
        // One at a time for each server. It is tried again in a moment if the server
        // is not there.
        if !hold(&self.away.carrying).insert(root.clone()) {
            return;
        }
        let _this = Carrying(self, root.clone());
        let work = &Work::new();
        let removed = || -> Result<()> {
            for (key, unwanted) in self.unwanted(root)? {
                let way = self.way(root, Lane::Held)?;
                match self.remove_all(&way, &unwanted, work) {
                    Ok(()) => self.has_left(root, &unwanted.at),
                    // It is something else by now, so somebody wants it.
                    Err(Error::Conflict { .. } | Error::NotFound { .. }) => {}
                    Err(e) => return Err(e),
                }
                // What is there by this name from now on is another thing.
                if let Some(node) = unwanted.node {
                    self.write_known(vec![(node, None)])?;
                }
                self.keep_away(vec![Keep {
                    kind: super::UNWANTED.into(),
                    key,
                    owner: None,
                    value: None,
                }])?;
            }
            Ok(())
        };
        if let Err(e) = removed()
            && !matches!(e, Error::Unavailable { .. })
        {
            self.no_way_to(root, &e);
        }
    }

    fn remove_all(&self, way: &Way, unwanted: &Unwanted, work: &Work) -> Result<()> {
        /// How often the server is asked for a list. More would have no end.
        const LISTS: usize = 200_000;
        let there = way.there()?;
        if let Some(version) = &unwanted.version {
            let removed = there.remove(&way.cx, &unwanted.at, Seen::File(version));
            return self.ask_there(way, work, removed);
        }
        // What somebody put there after it was deleted here was not meant. That stays,
        // with the folders it is in.
        let is_new = |changed: Option<Time>| {
            unwanted.when > 0 && changed.is_some_and(|at| at > unwanted.when)
        };
        let mut stays = None;
        let mut goes = |removed: Result<()>| match removed {
            Err(e @ Error::Conflict { .. }) => {
                stays = Some(e);
                Ok(())
            }
            removed => removed,
        };
        // Folders from the outside in, and then the other way.
        let (mut open, mut folders) = (vec![unwanted.at.clone()], Vec::new());
        let mut lists = 0;
        while let Some(folder) = open.pop() {
            let mut next: Option<String> = None;
            loop {
                lists += 1;
                if lists > LISTS {
                    return Err(super::silent());
                }
                let list = there.list(&way.cx, &folder, next.as_deref());
                let page = self.ask_there(way, work, list)?;
                // One that leads out of the folder is not in it.
                let things = page.things.into_iter();
                for thing in things.filter(|thing| can_be_reached(&thing.name)) {
                    let at = join(&folder, &thing.name);
                    match thing.file {
                        None => open.push(at),
                        Some(file) if is_new(file.changed) => {}
                        Some(file) => {
                            let what = Seen::File(&file.version);
                            let removed = there.remove(&way.cx, &at, what);
                            goes(self.ask_there(way, work, removed))?;
                        }
                    }
                }
                next = page.next;
                if next.is_none() {
                    break;
                }
            }
            folders.push(folder);
        }
        for folder in folders.iter().rev() {
            let removed = there.remove(&way.cx, folder, Seen::Folder);
            goes(self.ask_there(way, work, removed))?;
        }
        stays.map_or(Ok(()), Err)
    }
}

/// What was seen of something over there.
fn seen(known: &Known) -> Seen<'_> {
    match &known.file {
        Some(file) => Seen::File(&file.version),
        None => Seen::Folder,
    }
}

/// The node that somebody put in the trash: this one, or a folder it is in.
fn id_of(place: &Place) -> NodeId {
    place.in_trash().unwrap_or(place).id.clone()
}
