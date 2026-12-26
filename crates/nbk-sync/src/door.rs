//! What apps ask of the device. It is the same list of operations as the
//! server's, so an app does not have to know which of the two it talks to.

use crate::clash::free_in;
use crate::db::{Tx, all, id, one};
use crate::device::{Device, Inner};
use crate::hear::{self, From};
use crate::nodes::{self, Keep, Node, find};
use crate::server::ask;
use crate::waiting::{self, Unsent, What};
use crate::{Error, Result, about, clash, query, records};
use nbk_core::op::{self, Answer, Op};
use nbk_core::{
    Bytes, Contents, Description, Entry, Found, Made, Merged, Needs, NodeId, OPERATIONS, Page,
    Part, Request, Target, check_name, name_key,
};
use nbk_driver::{Blob, Level, Record};
use rusqlite::Connection;
use std::io::{Read, Seek, SeekFrom};

/// What came of an operation on a device.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant, reason = "there is one at a time")]
pub enum Ran {
    /// It is done here. If the server has not heard of it yet, it will.
    Done(Answer),
    /// It waits for a connection, under this request ID. What comes of it is not
    /// known before that.
    Waits(String),
}

/// How many entries or records to give if nobody says.
const PAGE: usize = 200;

/// The most of a text that is sent inside an answer.
const LONGEST_TEXT: u64 = 1024 * 1024;

/// Operations that change something small and personal, or can be taken back, so
/// it does no harm if they arrive later. Who has access never waits.
const CAN_WAIT: &[&str] = &[
    "link",
    "restore",
    "comment",
    "set_comment",
    "resolve",
    "see_notices",
    "set_quiet",
    "set_choices",
    "silence",
];

/// What in a node something is about, if it is not the node itself.
fn part_of(target: &Target) -> Option<&Part> {
    match target {
        Target::Ref(it) => it.part.as_ref(),
        Target::Path(_) => None,
    }
}

fn offline() -> Error {
    let what = "the server".into();
    nbk_core::Error::Unavailable { what }.into()
}

impl Device {
    /// Does one operation, whichever it is. What this device holds is answered at
    /// once, and what it can change is changed at once. Everything else goes to
    /// the server, and needs a connection.
    pub fn run(&self, request: Request) -> nbk_core::Result<Ran> {
        Ok(self.it.at_the_door(|it| it.run(request, None))?)
    }

    /// The same with bytes, for something that takes them.
    pub fn send(&self, request: Request, bytes: Bytes) -> nbk_core::Result<Ran> {
        Ok(self.it.at_the_door(|it| it.run(request, Some(bytes)))?)
    }

    /// The same with contents that are in a file. If this works, the file belongs to
    /// the device from then on and is gone from where it was, without anything of it
    /// in memory. If it does not work, the file is still there.
    pub fn send_file(&self, request: Request, file: &std::path::Path) -> nbk_core::Result<Ran> {
        Ok(self.it.at_the_door(|it| it.run_with_file(request, file))?)
    }

    /// Opens contents to read them bit by bit.
    pub fn open_contents(&self, read: op::Read) -> nbk_core::Result<(Contents, Bytes)> {
        Ok(self.it.at_the_door(|it| it.open(read))?)
    }

    /// Chooses whether to always sync a node, with everything in it. What was
    /// synced stays for now, and may be cleared to make room.
    pub fn always(&self, node: &Target, on: bool) -> nbk_core::Result<()> {
        self.it.may_show()?;
        let id = self.it.learn(node)?;
        self.it.save(|tx| {
            let mut it = nodes::get(tx, &id)?;
            it.chosen = on;
            if on && it.used == 0 {
                it.used = tx.tick()?;
            }
            it.store(tx)?;
            match on {
                true => nodes::settle(tx, &id),
                // They want the room, and it is one press to have it here again.
                false => nodes::let_rest(tx, &id),
            }
        })?;
        self.it.ring();
        Ok(())
    }

    /// The nodes that somebody chose to always sync on this device, by name. What
    /// is in them is not listed.
    pub fn chosen(&self) -> nbk_core::Result<Vec<Entry>> {
        self.it.may_show()?;
        let chosen = self.it.db.read(|c| {
            let sql = "SELECT id FROM nodes WHERE chosen = 1 AND gone = 0 ORDER BY key, id";
            let mut out = Vec::new();
            for id in all(c, sql, &[], |r| id(r, 0))? {
                let node = nodes::get(c, &id)?;
                if !node.is_closed() && nodes::is_live(c, &id)? {
                    out.push(nodes::entry(c, &node)?);
                }
            }
            Ok(out)
        })?;
        Ok(chosen)
    }

    /// How much of a node this device keeps.
    pub fn keeps(&self, node: &NodeId) -> nbk_core::Result<Keep> {
        self.it.may_show()?;
        let find = |c: &Connection| find(c, &nodes::resolve(c, node)?);
        let found = self.it.db.read(find)?;
        Ok(found.map_or(Keep::Online, |node| node.keep))
    }
}

impl Inner {
    /// Does something that somebody asked for, unless nobody is signed in.
    fn at_the_door<T>(&self, work: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.may_show()?;
        let done = work(self);
        if let Err(e) = &done
            && e.is_out()
        {
            self.signed_out(e.clone())?;
            self.forget_if_cut_off()?;
        }
        done
    }

    fn run(&self, request: Request, bytes: Option<Bytes>) -> Result<Ran> {
        let Request { op, id } = request;
        let done = match op {
            Op::Get(it) => Answer::Get(self.get(&it.r#ref)?),
            Op::Describe(it) => match self.describe(&it.r#ref)? {
                Some(answer) => Answer::Describe(answer),
                None => return self.pass_on(Op::Describe(it), id, bytes),
            },
            Op::List(it) if part_of(&it.r#ref).is_none() => Answer::List(self.list_here(it)?),
            Op::Records(it) => match self.records(&it)? {
                Some(answer) => Answer::Records(answer),
                None => return self.pass_on(Op::Records(it), id, bytes),
            },
            Op::CountRecords(it) => match self.tally(&it)? {
                Some(answer) => Answer::CountRecords(answer),
                None => return self.pass_on(Op::CountRecords(it), id, bytes),
            },
            Op::GetRecord(it) => match self.record(&it.r#ref)? {
                Some(answer) => Answer::GetRecord(answer),
                None => return self.pass_on(Op::GetRecord(it), id, bytes),
            },
            Op::Read(it) => Answer::Read(self.read(it)?),
            Op::Upload(it) => match bytes {
                Some(mut bytes) => Answer::Upload(self.store(&mut bytes)?),
                None => return self.pass_on(Op::Upload(it), id, None),
            },
            Op::Create(it) => return self.create(it, id, bytes),
            Op::Write(it) if part_of(&it.r#ref).is_none() => return self.write(it, id, bytes),
            Op::Move(it) => return self.move_node(it, id),
            Op::Trash(it) => return self.trash(it, id),
            Op::Merge(it) => return self.merge(it, id),
            Op::GetMe(it) => match self.db.read(about::me)? {
                Some(me) if !self.live().online => Answer::GetMe(me),
                _ => return self.pass_on(Op::GetMe(it), id, bytes),
            },
            Op::Kinds(it) => match self.db.read(about::kinds)? {
                kinds if !kinds.is_empty() => Answer::Kinds(kinds),
                _ => return self.pass_on(Op::Kinds(it), id, bytes),
            },
            Op::Find(it) if !self.live().online => Answer::Find(self.find_here(&it)?),
            other => return self.pass_on(other, id, bytes),
        };
        Ok(Ran::Done(done))
    }

    fn run_with_file(&self, mut request: Request, file: &std::path::Path) -> Result<Ran> {
        let about = |e: std::io::Error| Error::io(file, &e);
        let storing = self.storing.read();
        let mut from = std::fs::File::open(file).map_err(about)?;
        // Where a disk can share the bytes of two files, this takes no room.
        let (hash, size) = self.cache.put_file(file, &mut from)?;
        drop(from);
        self.save(|tx| self.keep_handed(tx, &hash, size))?;
        drop(storing);
        let blob = Some(hash.clone());
        match &mut request.op {
            Op::Create(ask) => ask.blob = blob,
            Op::Write(ask) => ask.blob = blob,
            Op::Upload(_) => {
                std::fs::remove_file(file).map_err(about)?;
                let blob = Blob {
                    id: hash,
                    bytes: size,
                };
                return Ok(Ran::Done(Answer::Upload(blob)));
            }
            other => {
                let what = format!("a file for {}", other.about().id);
                return Err(nbk_core::Error::unsupported(what).into());
            }
        }
        let ran = self.run(request, None)?;
        std::fs::remove_file(file).map_err(about)?;
        Ok(ran)
    }

    /// The node something is about, as far as this device knows it.
    fn known(&self, target: &Target) -> Result<Option<Node>> {
        self.db.read(|c| {
            let id = match target {
                Target::Ref(it) => nodes::resolve(c, &it.node)?,
                Target::Path(path) => {
                    let Some(me) = about::me(c)? else {
                        return Ok(None);
                    };
                    let mut at = me.top.r#ref.node;
                    for name in path.names() {
                        let Some(next) = nodes::named(c, &at, name)?.into_iter().next() else {
                            return Ok(None);
                        };
                        at = next.id;
                    }
                    at
                }
            };
            Ok(find(c, &id)?.filter(|node| !node.is_closed()))
        })
    }

    /// The same, and asks the server if this device does not know it yet.
    pub(crate) fn learn(&self, target: &Target) -> Result<NodeId> {
        if let Some(node) = self.known(target)? {
            return Ok(node.id);
        }
        let whole = match target {
            Target::Ref(it) => Target::from(it.node.clone()),
            path => path.clone(),
        };
        let entry = ask(&*self.server, op::Get { r#ref: whole }, None)?;
        let id = entry.r#ref.node.clone();
        let here = self.here();
        self.note(|tx| hear::tell(tx, &here, entry, From::FirstLook))?;
        Ok(id)
    }

    fn get(&self, target: &Target) -> Result<Entry> {
        if part_of(target).is_some() {
            return ask(
                &*self.server,
                op::Get {
                    r#ref: target.clone(),
                },
                None,
            );
        }
        let id = self.learn(target)?;
        self.db.read(|c| {
            let node = nodes::get(c, &id)?;
            let mut entry = nodes::entry(c, &node)?;
            if entry.trashed.is_none() && !nodes::is_live(c, &id)? {
                // It was thrown away here, and the server will hear of it.
                let me = about::me(c)?.map(|me| nbk_core::UserName {
                    id: me.user.id,
                    name: me.user.name,
                    avatar: me.user.avatar,
                });
                let (through, really) = (None, None);
                let user = me;
                entry.trashed = Some(nbk_core::Trashed {
                    by: nbk_core::Who {
                        user,
                        through,
                        really,
                        name: None,
                    },
                    at: self.clock.now(),
                });
            }
            Ok(entry)
        })
    }

    /// What can be done with a node, if its kind is known here.
    fn describe(&self, target: &Target) -> Result<Option<Description>> {
        let Some(node) = self.known(target)?.filter(|_| part_of(target).is_none()) else {
            return Ok(None);
        };
        self.db.read(|c| {
            let Some(kind) = records::kind_of(c, &node)? else {
                return Ok(None);
            };
            let own = "SELECT 1 FROM kinds WHERE node = ?1";
            let own = one(c, own, &[&node.id.as_str()], |_| Ok(()))?.is_some();
            if kind.defined_by.is_some() && !own {
                return Ok(None);
            }
            let entry = nodes::entry(c, &node)?;
            let may = |needs: Level| entry.level >= Some(needs);
            let fits = |op: &&&nbk_core::Operation| match op.needs {
                Needs::Level(needs) => may(needs),
                Needs::Action => true,
                _ => false,
            };
            let operations = OPERATIONS.iter().filter(fits);
            let actions = kind.actions.iter().filter(|action| may(action.needs));
            Ok(Some(Description {
                operations: operations.map(|op| op.id.to_owned()).collect(),
                actions: actions.map(|action| action.id.clone()).collect(),
                entry,
                kind: Some(kind),
            }))
        })
    }

    /// What is in a folder. The first time, the server is asked.
    fn list_here(&self, ask: op::List) -> Result<Page<Entry>> {
        let folder = self.learn(&ask.r#ref)?;
        let node = self.db.read(|c| nodes::get(c, &folder))?;
        if !node.holds {
            let answer = self.server.run(Op::List(ask).into())?;
            let Answer::List(page) = answer else {
                return Err(Error::broken("a list was something else"));
            };
            return Ok(page);
        }
        if !node.listed && node.told.is_some() {
            self.look(&folder)?;
        }
        self.db.read(|c| {
            let mut found = nodes::children(c, &folder)?;
            if let Some(after) = &ask.after {
                let after = name_key(after);
                found.retain(|node| name_key(&node.name) > after);
            }
            let limit = ask.limit.unwrap_or(PAGE).max(1);
            let next = found.get(limit - 1).map(|last| last.name.clone());
            let next = next.filter(|_| found.len() > limit);
            found.truncate(limit);
            let items = found.iter().map(|node| nodes::entry(c, node));
            let items = items.collect::<Result<_>>()?;
            Ok(Page { items, next })
        })
    }

    /// Every node of one kind that this device knows of, for when there is no
    /// connection.
    fn find_here(&self, ask: &op::Find) -> Result<Page<Entry>> {
        let under = match &ask.under {
            Some(under) => Some(self.known(under)?.ok_or_else(offline)?.id),
            None => None,
        };
        self.db.read(|c| {
            let kinds = about::kinds(c)?;
            let kinds = kinds.iter().flat_map(|driver| &driver.kinds);
            let fits = |kind: &&nbk_driver::Kind| {
                let shape = |shape: &String| kind.provides.iter().any(|p| p.shape == *shape);
                ask.kind.as_ref().is_none_or(|id| kind.id == *id)
                    && ask.shape.as_ref().is_none_or(shape)
            };
            let kinds: Vec<_> = kinds.filter(fits).map(|kind| kind.id.as_str()).collect();
            let sql = "SELECT id FROM nodes WHERE gone = 0 ORDER BY key, id";
            let mut items = Vec::new();
            for id in all(c, sql, &[], |r| id(r, 0))? {
                let node = nodes::get(c, &id)?;
                let below = match &under {
                    Some(under) => nodes::is_in(c, &id, under)?,
                    None => true,
                };
                let fits = kinds.contains(&node.kind.as_str()) && below && !node.is_closed();
                if fits && nodes::is_live(c, &id)? {
                    items.push(nodes::entry(c, &node)?);
                }
            }
            Ok(Page { items, next: None })
        })
    }

    /// A node whose records are all here.
    fn with_records(&self, target: &Target) -> Result<Option<Node>> {
        let Some(node) = self.known(target)? else {
            // The next time they are here.
            if self.live().online {
                let id = self.learn(target)?;
                self.note(|tx| hear::use_node(tx, &id))?;
                self.ring();
            }
            return Ok(None);
        };
        self.note(|tx| hear::use_node(tx, &node.id))?;
        if !node.whole {
            self.ring();
        }
        // None on the server is all of them as well.
        let told = node.told.as_ref();
        let none = told.is_none_or(|told| told.inside.is_none());
        Ok((node.whole || none).then_some(node))
    }

    fn records(&self, ask: &op::Records) -> Result<Option<nbk_core::Records>> {
        let Some(node) = self.with_records(&ask.r#ref)? else {
            return Ok(None);
        };
        self.db.read(|c| {
            let mut query = ask.query.clone();
            let limit = if query.limit == 0 { PAGE } else { query.limit };
            query.limit = limit.saturating_add(1);
            let mut items = query::records(c, &node.id, &query)?;
            let more = items.len() > limit;
            items.truncate(limit);
            let rev = node.have.unwrap_or(0);
            Ok(Some(nbk_core::Records { items, rev, more }))
        })
    }

    fn tally(&self, ask: &op::CountRecords) -> Result<Option<Vec<nbk_driver::Tally>>> {
        let Some(node) = self.with_records(&ask.r#ref)? else {
            return Ok(None);
        };
        let tally =
            |c: &Connection| query::tally(c, &node.id, &ask.query, ask.by.as_deref(), &ask.sums);
        self.db.read(tally).map(Some)
    }

    fn record(&self, target: &Target) -> Result<Option<Found>> {
        let Some(Part::Record { kind, id }) = part_of(target).cloned() else {
            return Ok(None);
        };
        let Some(node) = self.with_records(target)? else {
            return Ok(None);
        };
        let sql = "SELECT fields FROM records WHERE node = ?1 AND kind = ?2 AND id = ?3
                   AND fields IS NOT NULL";
        let fields = self.db.read(|c| {
            one(c, sql, &[&node.id.as_str(), &kind, &id], |r| {
                Ok(serde_json::from_str(&r.get::<_, String>(0)?)?)
            })
        })?;
        let missing = || nbk_core::Error::not_found(format!("{kind} {id}"));
        let fields = fields.ok_or_else(missing)?;
        Ok(Some(Found {
            record: Record { kind, id, fields },
            rev: node.have.unwrap_or(0),
        }))
    }

    /// Contents as text, if they are short text.
    fn read(&self, ask: op::Read) -> Result<Contents> {
        let (mut contents, bytes) = self.open(ask)?;
        if contents.bytes.is_some_and(|size| size <= LONGEST_TEXT) {
            let mut text = Vec::new();
            let mut bytes = bytes.take(LONGEST_TEXT + 1);
            bytes.read_to_end(&mut text).map_err(|_| offline())?;
            contents.text = String::from_utf8(text).ok();
        }
        Ok(contents)
    }

    /// Opens contents, here if they are here.
    fn open(&self, read: op::Read) -> Result<(Contents, Bytes)> {
        let plain = part_of(&read.r#ref).is_none()
            && read.rev.is_none()
            && read.r#as.is_none()
            && read.blob.is_none();
        if !plain {
            return Ok(self.server.open(read)?);
        }
        let id = self.learn(&read.r#ref)?;
        self.note(|tx| hear::use_node(tx, &id))?;
        self.ring();
        let node = self.db.read(|c| nodes::get(c, &id))?;
        let missing = || nbk_core::Error::not_found(format!("the contents of {}", node.name));
        let hash = node.hash.clone().ok_or_else(missing)?;
        // Small things come down first and are read from here. Large ones start
        // at once, and arrive in the background.
        if self.held(&hash)?.is_none() && node.bytes.unwrap_or(0) <= 4 * LONGEST_TEXT {
            self.fetch(&id)?;
        }
        if self.held(&hash)?.is_none() {
            return Ok(self.server.open(read)?);
        }
        let place = self.find_contents(&hash)?.ok_or_else(offline)?;
        let mut file = std::fs::File::open(&place).map_err(|e| Error::io(&place, &e))?;
        let about = |e: std::io::Error| Error::io(&place, &e);
        let size = file.metadata().map_err(about)?.len();
        let from = read.from.unwrap_or(0).min(size);
        let to = read.to.unwrap_or(size).clamp(from, size);
        file.seek(SeekFrom::Start(from)).map_err(about)?;
        let contents = Contents {
            name: node.name.clone(),
            rev: node.told.as_ref().and_then(|told| told.rev),
            blob: Some(Blob {
                id: hash,
                bytes: size,
            }),
            bytes: Some(to - from),
            text: None,
        };
        Ok((contents, Box::new(file.take(to - from))))
    }

    /// Stores bytes on this device.
    fn store(&self, bytes: &mut dyn Read) -> Result<Blob> {
        let storing = self.storing.read();
        let (hash, size) = self.cache.put(bytes)?;
        self.save(|tx| self.keep_handed(tx, &hash, size))?;
        drop(storing);
        Ok(Blob {
            id: hash,
            bytes: size,
        })
    }

    /// The contents somebody gave, in one of three ways.
    fn given(
        &self,
        text: Option<String>,
        blob: Option<String>,
        bytes: Option<Bytes>,
    ) -> Result<Option<Blob>> {
        match (text, blob, bytes) {
            (None, None, None) => Ok(None),
            (Some(text), None, None) => self.store(&mut text.as_bytes()).map(Some),
            (None, None, Some(mut bytes)) => self.store(&mut bytes).map(Some),
            (None, Some(id), None) => {
                let bytes = self.held(&id)?;
                let missing = || nbk_core::Error::bad_input("blob", "upload it first");
                let bytes = bytes.ok_or_else(missing)?;
                Ok(Some(Blob { id, bytes }))
            }
            _ => Err(nbk_core::Error::bad_input(
                "blob",
                "send bytes, text or a blob, and only one of them",
            )
            .into()),
        }
    }

    fn create(&self, ask: op::Create, id: Option<String>, bytes: Option<Bytes>) -> Result<Ran> {
        check_name(&ask.name)?;
        let folder = match self.known(&ask.r#in)? {
            Some(folder) => folder,
            None => {
                let id = self.learn(&ask.r#in)?;
                self.db.read(|c| nodes::get(c, &id))?
            }
        };
        if !folder.holds {
            let why = format!("nothing can be put in {}", folder.name);
            return Err(nbk_core::Error::refused(why).into());
        }
        if self.db.read(about::kinds)?.is_empty() {
            // The very first thing somebody does. Without a connection it is made all
            // the same, and shown the right way once we know more.
            match ask_kinds(&*self.server) {
                Ok(kinds) => self.note(|tx| about::set_kinds(tx, &kinds))?,
                Err(e) if e.is_offline() => {}
                Err(e) => return Err(e),
            }
        }
        let storing = self.storing.read();
        let contents = self.given(ask.text, ask.blob, bytes)?;
        let now = self.clock.now();
        let entry = self.save(|tx| {
            if let Some(entry) = already(tx, id.as_deref())? {
                return Ok(entry);
            }
            is_there(tx, &folder.id)?;
            let kind = match &ask.kind {
                Some(kind) => kind.clone(),
                None => self.kind_by_name(tx, &ask.name)?,
            };
            // What a folder is, we know without having heard of any kinds.
            let holds = match about::kind(tx, &kind)? {
                Some(kind) => kind.holds_nodes,
                None => kind == self.settings.folder,
            };
            let name = a_name(tx, &folder.id, &ask.name, ask.rename, None)?;
            let node = match ask.id {
                Some(id) => id,
                None => nodes::new_id(tx)?,
            };
            let what = What::Make {
                name,
                say_kind: ask.kind.is_some(),
                kind,
                input: ask.input,
                holds,
                hash: contents.as_ref().map(|blob| blob.id.clone()),
                bytes: contents.as_ref().map(|blob| blob.bytes),
                unsent: Unsent::default(),
            };
            waiting::add(tx, id, Some(&node), Some(&folder.id), &what, now)?;
            let mut new = Node::new(node.clone(), None, "", "", holds);
            // Whatever is in it, this device put there.
            new.listed = holds;
            new.used = tx.tick()?;
            nodes::rebase(tx, &mut new)?;
            nodes::settle(tx, &node)?;
            nodes::entry(tx, &nodes::get(tx, &node)?)
        })?;
        drop(storing);
        self.make_room()?;
        self.ring();
        let reply = Default::default();
        Ok(Ran::Done(Answer::Create(Made { entry, reply })))
    }

    pub(crate) fn kind_by_name(&self, conn: &Connection, name: &str) -> Result<String> {
        let ending = name
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_lowercase());
        let kinds = about::kinds(conn)?;
        let mut kinds = kinds.iter().flat_map(|driver| &driver.kinds);
        let found = kinds.find(|kind| {
            ending
                .as_ref()
                .is_some_and(|ending| kind.extensions.contains(ending))
        });
        Ok(found.map_or_else(|| self.settings.file.clone(), |kind| kind.id.clone()))
    }

    fn write(&self, ask: op::Write, id: Option<String>, bytes: Option<Bytes>) -> Result<Ran> {
        let node = self.learn(&ask.r#ref)?;
        let storing = self.storing.read();
        let missing = || nbk_core::Error::bad_input("text", "send bytes, text or a blob");
        let blob = self.given(ask.text, ask.blob, bytes)?.ok_or_else(missing)?;
        let now = self.clock.now();
        let entry = self.save(|tx| {
            if let Some(entry) = already(tx, id.as_deref())? {
                return Ok(entry);
            }
            let node = is_there(tx, &node)?;
            if node.holds {
                let what = format!("contents in {}", node.name);
                return Err(nbk_core::Error::unsupported(what).into());
            }
            // Somebody else may have changed it while this was being written.
            // Then it is not on top of what is here now. The same if they saw it
            // before the server was put back from a backup, and it counts from an
            // earlier revision now.
            let told = node.told.as_ref().and_then(|told| told.rev);
            let newest = told.unwrap_or(0).max(node.since);
            let stale = |base| base < node.since || base > newest;
            let stale = ask.base.is_some_and(stale);
            if node.hash.as_ref() != Some(&blob.id) {
                let what = What::Write {
                    hash: blob.id.clone(),
                    bytes: blob.bytes,
                    on: node.hash.clone().filter(|_| !stale),
                };
                waiting::add(tx, id, Some(&node.id), None, &what, now)?;
                nodes::refresh(tx, &node.id)?;
            }
            hear::use_node(tx, &node.id)?;
            nodes::entry(tx, &nodes::get(tx, &node.id)?)
        })?;
        drop(storing);
        self.make_room()?;
        self.ring();
        Ok(Ran::Done(Answer::Write(entry)))
    }

    fn move_node(&self, ask: op::Move, id: Option<String>) -> Result<Ran> {
        if let Some(name) = &ask.name {
            check_name(name)?;
        }
        let node = self.learn(&ask.r#ref)?;
        let to = ask.to.as_ref().map(|to| self.learn(to)).transpose()?;
        let here = self.here();
        let now = here.now;
        let entry = self.save(|tx| {
            if let Some(entry) = already(tx, id.as_deref())? {
                return Ok(entry);
            }
            let node = is_there(tx, &node)?;
            let Some(from) = node.parent.clone() else {
                let why = format!("{} has to stay where it is", node.name);
                return Err(nbk_core::Error::refused(why).into());
            };
            let into = to.clone().filter(|to| *to != from);
            if let Some(into) = &into {
                let folder = is_there(tx, into)?;
                if !folder.holds {
                    let why = format!("nothing can be put in {}", folder.name);
                    return Err(nbk_core::Error::refused(why).into());
                }
                if nodes::is_in(tx, into, &node.id)? {
                    let why = format!("{} cannot be moved into itself", node.name);
                    return Err(nbk_core::Error::refused(why).into());
                }
            }
            let folder = into.as_ref().unwrap_or(&from);
            let name = ask.name.unwrap_or_else(|| node.name.clone());
            if into.is_none() && name == node.name {
                return nodes::entry(tx, &node);
            }
            let name = a_name(tx, folder, &name, ask.rename, Some(&node.id))?;
            let what = What::Move {
                name: (name != node.name).then_some(name),
                was: Some((from, node.name.clone())),
            };
            waiting::add(tx, id, Some(&node.id), into.as_ref(), &what, now)?;
            nodes::refresh(tx, &node.id)?;
            let waits = waiting::of_node(tx, &node.id)?;
            if waits.iter().any(|wait| wait.stuck.is_some()) {
                clash::make_it_there(tx, &node.id)?;
            }
            clash::come_back(tx, &here)?;
            nodes::entry(tx, &nodes::get(tx, &node.id)?)
        })?;
        self.ring();
        Ok(Ran::Done(Answer::Move(entry)))
    }

    fn trash(&self, ask: op::Trash, id: Option<String>) -> Result<Ran> {
        let node = self.learn(&ask.r#ref)?;
        let here = self.here();
        self.save(|tx| {
            if already(tx, id.as_deref())?.is_some() {
                return Ok(());
            }
            let node = is_there(tx, &node)?;
            throw_away(tx, &here, &node, id)
        })?;
        self.ring();
        Ok(Ran::Done(Answer::Trash(nbk_core::Done {})))
    }

    fn merge(&self, ask: op::Merge, id: Option<String>) -> Result<Ran> {
        let node = self.learn(&ask.r#ref)?;
        let only_records = |change: &nbk_driver::Change| waiting::record_of(change).is_some();
        if !ask.changes.iter().all(only_records) {
            let why = "only records can be merged";
            return Err(nbk_core::Error::bad_input("changes", why).into());
        }
        let now = ask.at.unwrap_or_else(|| self.clock.now());
        let rev = self.save(|tx| {
            if already(tx, id.as_deref())?.is_none() {
                // A revision that is not there yet is from before the server was put
                // back. Then nothing that is there was seen.
                let it = nodes::get(tx, &node)?;
                let told = it.told.as_ref().and_then(|told| told.inside);
                let known = ask.base <= told.max(it.have).unwrap_or(0);
                let what = What::Merge {
                    base: if known { ask.base } else { 0 },
                    changes: ask.changes.clone(),
                    again: false,
                };
                waiting::add(tx, id, Some(&node), None, &what, now)?;
                for change in &ask.changes {
                    records::rebase(tx, &node, change)?;
                }
            }
            hear::use_node(tx, &node)?;
            tx.touch(&node);
            Ok(nodes::get(tx, &node)?.have.unwrap_or(ask.base))
        })?;
        self.ring();
        Ok(Ran::Done(Answer::Merge(Merged {
            rev,
            replaced: Vec::new(),
            kept: Vec::new(),
        })))
    }

    /// Something that only the server can do. If it may wait and there is no
    /// connection, or something before it waits as well, it joins the queue.
    fn pass_on(&self, op: Op, id: Option<String>, bytes: Option<Bytes>) -> Result<Ran> {
        let about = op.about().id;
        let node = match op.target() {
            Some(target) => self.known(target)?,
            None => None,
        };
        let can_wait = match &op {
            Op::Call(call) => match &node {
                Some(node) => {
                    let kind = self.db.read(|c| records::kind_of(c, node))?;
                    let action = kind.as_ref().and_then(|kind| kind.action(&call.action));
                    action.is_some_and(|action| action.can_wait)
                }
                None => false,
            },
            _ => CAN_WAIT.contains(&about),
        };
        let behind = match &node {
            Some(node) => !self.db.read(|c| waiting::of_node(c, &node.id))?.is_empty(),
            None => false,
        };
        let id = match id {
            Some(id) => id,
            None => self.db.read(nodes::random_id)?,
        };
        if !(can_wait && behind) {
            let request = Request {
                op: op.clone(),
                id: Some(id.clone()),
            };
            let answer = self.upload_handed(&op).and_then(|()| match bytes {
                Some(bytes) => Ok(self.server.send(request, bytes)?),
                None => Ok(self.server.run(request)?),
            });
            match answer {
                Ok(answer) => {
                    self.learn_from(&answer)?;
                    return Ok(Ran::Done(answer));
                }
                Err(e) => {
                    if !e.is_offline() || !can_wait {
                        return Err(e);
                    }
                }
            }
        }
        let input = op.input()?;
        let what = What::Ask {
            op: about.to_owned(),
            input,
        };
        let now = self.clock.now();
        let node = node.map(|node| node.id);
        self.save(|tx| {
            if already(tx, Some(&id))?.is_none() {
                waiting::add(tx, Some(id.clone()), node.as_ref(), None, &what, now)?;
            }
            Ok(())
        })?;
        self.ring();
        Ok(Ran::Waits(id))
    }

    /// Files that were given to this device are only here until something mentions
    /// them. An operation that goes to the server at once needs them there.
    fn upload_handed(&self, op: &Op) -> Result<()> {
        let mut found = Vec::new();
        waiting::hashes(&op.input()?, &mut found);
        for hash in found {
            let sql = "SELECT 1 FROM handed WHERE hash = ?1";
            let handed = self.db.read(|c| one(c, sql, &[&hash], |_| Ok(())))?;
            if let (Some(()), Some(bytes)) = (handed, self.held(&hash)?) {
                let moving = self.moving("", crate::Way::Up, bytes, 0);
                self.upload("", &hash, bytes, &moving)?;
            }
        }
        Ok(())
    }

    /// An answer that passes through says what something is now.
    fn learn_from(&self, answer: &Answer) -> Result<()> {
        let entry = match answer {
            Answer::Link(entry) | Answer::Restore(entry) => entry,
            Answer::Kinds(kinds) => return self.note(|tx| about::set_kinds(tx, kinds)),
            Answer::GetMe(me) => return self.note(|tx| about::set_me(tx, me)),
            // Everything else is heard about with the next news.
            _ => return Ok(()),
        };
        let here = self.here();
        self.note(|tx| {
            if hear::follows(tx, entry)? {
                hear::tell(tx, &here, entry.clone(), From::Us)?;
            }
            Ok(())
        })
    }
}

fn ask_kinds(server: &dyn crate::Server) -> Result<Vec<nbk_driver::Manifest>> {
    ask(server, op::Kinds {}, None)
}

/// Throws something away here. The server hears of it later.
pub(crate) fn throw_away(
    tx: &Tx<'_>,
    here: &clash::Here,
    node: &Node,
    id: Option<String>,
) -> Result<()> {
    let waits = waiting::of_node(tx, &node.id)?;
    if node.told.is_none() && waits.iter().any(|wait| wait.stuck.is_some()) {
        // It never got away from here. What was in it is kept, because there is no
        // trash it could be in.
        for inside in nodes::below(tx, &node.id)?.into_iter().rev() {
            for wait in waiting::of_node(tx, &inside)? {
                clash::set_aside(tx, here, &wait)?;
            }
        }
        return Ok(());
    }
    let what = What::Trash {
        on: node.hash.clone(),
        was: node.parent.clone().map(|from| (from, node.name.clone())),
    };
    waiting::add(tx, id, Some(&node.id), None, &what, here.now)?;
    nodes::refresh(tx, &node.id)
}

/// What a request did that was made before.
fn already(tx: &Tx<'_>, request: Option<&str>) -> Result<Option<Entry>> {
    let Some(request) = request else {
        return Ok(None);
    };
    let sql = "SELECT node FROM waiting WHERE request = ?1 AND node IS NOT NULL";
    let node = one(tx, sql, &[&request], |r| id(r, 0))?;
    let Some(node) = node else { return Ok(None) };
    Ok(Some(nodes::entry(tx, &nodes::get(tx, &node)?)?))
}

/// A node that can be used, and not one that somebody threw away a moment ago.
fn is_there(tx: &Tx<'_>, node: &NodeId) -> Result<Node> {
    let node = nodes::get(tx, &nodes::resolve(tx, node)?)?;
    if node.is_closed() || !nodes::is_live(tx, &node.id)? {
        return Err(nbk_core::Error::not_found(node.name).into());
    }
    Ok(node)
}

/// The name something gets in a folder: this one, or a free one like it.
fn a_name(
    tx: &Tx<'_>,
    folder: &NodeId,
    name: &str,
    rename: bool,
    of: Option<&NodeId>,
) -> Result<String> {
    let there = nodes::named(tx, folder, name)?;
    let Some(taken) = there.into_iter().find(|node| Some(&node.id) != of) else {
        return Ok(name.to_owned());
    };
    if rename {
        return free_in(tx, folder, name, of);
    }
    Err(nbk_core::Error::Taken { name: taken.name }.into())
}

impl Device {
    /// Whether everything in a node can be opened without a connection: its
    /// contents, or its records.
    pub fn is_here(&self, node: &NodeId) -> nbk_core::Result<bool> {
        self.it.may_show()?;
        let here = self.it.db.read(|c| {
            let Some(node) = find(c, &nodes::resolve(c, node)?)? else {
                return Ok(false);
            };
            let inside = node.told.as_ref().and_then(|told| told.inside);
            let records = node.whole || inside.is_none();
            Ok(match &node.hash {
                Some(hash) => nodes::is_near(c, hash)? && records,
                None => records && (!node.holds || node.listed),
            })
        })?;
        Ok(here)
    }
}
