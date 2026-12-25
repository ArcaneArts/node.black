//! Several people in one text: `GET /v1/text?ref=…`, a connection for each text
//! that somebody has open. What is said on it belongs to `nbk-live`.
//!
//! This finds out who is there and what they may do, and keeps finding out: the
//! core tells when the file was changed in another way, when somebody's access
//! changed, and when they were cut off.

use crate::door::Door;
use crate::input;
use crate::live::{End, NONSENSE, beat, end, out_because, send, upgraded};
use crate::operations::Asked;
use crate::reply::Reply;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{RawQuery, State};
use axum::http::request::Parts;
use nbk_core::op::{Get, GetMe, Read, Watch, Write};
use nbk_core::{
    Answer, Caller, ConnectionKind, Core, Entry, Error, Event, Level, Limits, Me, NodeId, Op,
    Operation, Target, UserId, What,
};
use nbk_live::{File, Files, Join, Live, Pace, Save, Seat, Trouble, Who};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;

/// More than this is not read. The text itself has a lower limit, and says so.
const MOST: u64 = 64 << 20;
/// How long somebody may take to say who they are.
const JOINING: Duration = Duration::from_secs(30);
/// How many messages wait for a slow reader. Then they have to come again, and
/// get what they missed in one piece.
const WAITING: usize = 256;
/// How long somebody may go on hearing what others type before we look again
/// whether they still may. Access can end by the clock, and nobody says so then.
const TRUSTED: Duration = Duration::from_millis(250);
/// How many people are remembered for one text, to read it as one of them.
const REMEMBERED: usize = 20;

/// Every text that people have open.
pub(crate) struct Texts {
    live: Live,
    files: Arc<InTheTree>,
}

/// The files, read and written in the name of people who were in them.
struct InTheTree {
    core: Arc<dyn Core>,
    runtime: Handle,
    /// Where it says who was in which text, for after a crash.
    folder: PathBuf,
    readers: Mutex<HashMap<String, Vec<UserId>>>,
}

/// Somebody as a text remembers them: `u-sam`, `u-sam~c12` for the AI on Sam's
/// account with that connection, or `u-sam~~u-dana` for Dana acting as Sam. No ID
/// has a `~` in it.
fn author(user: &UserId, through: Option<&str>, really: Option<&UserId>) -> String {
    match (through, really) {
        (None, None) => user.to_string(),
        (Some(through), None) => format!("{user}~{through}"),
        (through, Some(really)) => format!("{user}~{}~{really}", through.unwrap_or_default()),
    }
}

/// The same, back again.
///
/// The only [`Caller`] that is made by hand. A text is saved a moment after
/// somebody typed, and they may have closed the window by then. The core still
/// checks whether they may.
fn as_they_were(author: &str) -> Option<Caller> {
    let mut parts = author.split('~');
    let user = parts.next()?.parse().ok()?;
    let connection = parts.next().filter(|id| !id.is_empty());
    let connection = connection.map(str::to_owned);
    let really = match parts.next() {
        Some(really) => Some(really.parse().ok()?),
        None => None,
    };
    Some(Caller {
        user,
        connection,
        really,
        zone: None,
        proved: None,
    })
}

fn trouble(e: Error) -> Trouble {
    match e {
        Error::Conflict { .. } => Trouble::Stale,
        Error::NotFound { .. } => Trouble::Gone,
        e => Trouble::Other(e.to_string()),
    }
}

/// Whether somebody else may still be able to.
fn not_them(e: &Error) -> bool {
    matches!(e, Error::NoAccess { .. } | Error::SignedOut | Error::CutOff)
}

impl InTheTree {
    fn list(&self, node: &str) -> PathBuf {
        self.folder.join(format!("{node}.who"))
    }

    /// Who was in a text, the last one first.
    fn readers(&self, node: &str) -> Vec<UserId> {
        let mut all = self.readers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = all.get(node) {
            return known.clone();
        }
        let kept = std::fs::read(self.list(node)).ok();
        let kept: Vec<UserId> = kept
            .and_then(|kept| serde_json::from_slice(&kept).ok())
            .unwrap_or_default();
        all.insert(node.to_owned(), kept.clone());
        kept
    }

    fn remember(&self, node: &str, user: &UserId) -> io::Result<()> {
        let mut readers = self.readers(node);
        if readers.first() == Some(user) {
            return Ok(());
        }
        readers.retain(|one| one != user);
        readers.insert(0, user.clone());
        readers.truncate(REMEMBERED);
        std::fs::write(self.list(node), serde_json::to_vec(&readers)?)?;
        let mut all = self.readers.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(node.to_owned(), readers);
        Ok(())
    }

    fn read_as(&self, node: &NodeId, user: &UserId) -> Result<File, Error> {
        // What comes back goes to nobody who may not read it, so it does not
        // matter through what they came.
        let caller = Caller {
            user: user.clone(),
            connection: None,
            really: None,
            zone: None,
            proved: None,
        };
        let get = Get {
            r#ref: node.clone().into(),
        };
        let read = Read {
            r#ref: node.clone().into(),
            rev: None,
            blob: None,
            r#as: None,
            from: None,
            to: None,
        };
        let (entry, (contents, bytes)) = self.runtime.block_on(async {
            let entry = nbk_core::ask(&*self.core, &caller, get).await?;
            Ok::<_, Error>((entry, self.core.open(&caller, read).await?))
        })?;
        let mut all = Vec::new();
        let read = bytes.take(MOST).read_to_end(&mut all);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        let by = entry.changed_by.and_then(|who| {
            let (through, really) = (who.through, who.really);
            let through = through.as_ref().map(|one| one.id.as_str());
            Some(author(
                &who.user?.id,
                through,
                really.as_ref().map(|r| &r.id),
            ))
        });
        Ok(File {
            bytes: all,
            revision: contents.rev.unwrap_or_default(),
            by: by.unwrap_or_default(),
        })
    }
}

impl Files for InTheTree {
    fn read(&self, node: &str) -> Result<File, Trouble> {
        let id: NodeId = node.parse().map_err(|_| Trouble::Gone)?;
        let mut last = Trouble::Gone;
        for user in self.readers(node) {
            match self.read_as(&id, &user) {
                Err(e) if not_them(&e) => last = trouble(e),
                done => return done.map_err(trouble),
            }
        }
        Err(last)
    }

    fn write(&self, node: &str, save: &Save) -> Result<i64, Trouble> {
        let id: NodeId = node.parse().map_err(|_| Trouble::Gone)?;
        for author in save.by.iter().rev() {
            let Some(caller) = as_they_were(author) else {
                continue;
            };
            let write = Write {
                r#ref: id.clone().into(),
                text: None,
                blob: None,
                base: Some(save.base),
            };
            let bytes = Box::new(io::Cursor::new(save.bytes.clone()));
            let request = save.request.clone();
            let done = self.core.write_late(&caller, write, request, bytes);
            match self.runtime.block_on(done) {
                Ok(entry) => return Ok(entry.rev.unwrap_or_default()),
                Err(e) if not_them(&e) => {}
                Err(e) => return Err(trouble(e)),
            }
        }
        let why = "whoever typed this may not write here any more";
        Err(Trouble::Refused(why.into()))
    }
}

impl Texts {
    /// Opens what was not saved when the server stopped, and saves it. Has to be
    /// called inside the runtime.
    pub(crate) fn open(folder: &Path, core: Arc<dyn Core>) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let files = Arc::new(InTheTree {
            core,
            runtime: Handle::current(),
            folder: folder.to_owned(),
            readers: Mutex::default(),
        });
        let live = Live::open(folder, files.clone(), Pace::default())?;
        Ok(Self { live, files })
    }

    /// Saves what somebody is typing right now, before anybody else reads or
    /// changes the file in another way. Only for somebody who can open it: the
    /// others must not decide when a version is made, or find out from how long
    /// this takes that somebody is typing.
    pub(crate) async fn settle(&self, core: &dyn Core, caller: &Caller, op: &Op) {
        let about = matches!(
            op,
            Op::Read(_) | Op::Write(_) | Op::Call(_) | Op::History(_) | Op::Comment(_)
        );
        let (Some(target), true, true) = (op.target(), about, self.live.is_open(None)) else {
            return;
        };
        let at = match target {
            Target::Ref(at) if !self.live.is_open(Some(at.node.as_str())) => return,
            Target::Ref(at) => at.node.clone().into(),
            Target::Path(_) => target.clone(),
        };
        // Whatever is wrong with it, the operation itself will say.
        let Ok(entry) = nbk_core::ask(core, caller, Get { r#ref: at }).await else {
            return;
        };
        let node = entry.r#ref.node;
        if self.live.is_open(Some(node.as_str())) {
            let live = self.live.clone();
            let _ = crate::wait(move || live.settle(node.as_str())).await;
        }
    }

    /// Saves everything. Nobody comes in after this.
    pub(crate) fn stop(&self) {
        self.live.stop();
    }
}

/// `/v1/text?ref=node:k29x`
pub(crate) async fn text(
    State(door): State<Arc<Door>>,
    RawQuery(query): RawQuery,
    parts: Parts,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Reply {
    let key = door.key_for_live(&parts).await?;
    let get = Operation::find("get").ok_or_else(|| Error::broken("there is no get"))?;
    let input = input::from_query(get, query.as_deref().unwrap_or_default())?;
    let asked = Asked::new(get.id, input)?;
    let act_as = asked.act_as.clone();
    let caller = door.accounts.enter(&key, act_as.as_deref()).await?;
    let Answer::Get(entry) = door.core.run(&caller, asked.request()?).await? else {
        return Err(Error::broken("getting turned into something else").into());
    };
    if entry.holds_nodes || entry.r#ref.part.is_some() {
        return Err(Error::unsupported(format!("writing together in {}", entry.name)).into());
    }
    let me = nbk_core::ask(&*door.core, &caller, GetMe {}).await?;
    let through = me.through.as_ref();
    let through = through.filter(|_| me.really.is_none() && !by_hand(&me));
    let really = me.really.as_ref().map(|really| &really.id);
    let guest = Guest {
        node: entry.r#ref.node.clone(),
        who: Who {
            id: author(&me.user.id, through.map(|one| one.id.as_str()), really),
            name: name(&me),
            // So that the history never says that Sam wrote what an AI wrote, or
            // what somebody else wrote as Sam.
            apart: through.is_some() || really.is_some(),
        },
        caller,
        key,
        act_as,
    };
    Ok(upgraded(upgrade)?.on_upgrade(move |mut socket| async move {
        if let Some(why) = guest.stay(&door, &mut socket).await {
            end(&mut socket, why).await;
        }
    }))
}

/// Whether this is a person in a browser or an app, and not an AI, a program or
/// something else that may only do a part of what they may. The core writes down
/// the same difference.
fn by_hand(me: &Me) -> bool {
    me.through.as_ref().is_none_or(|one| {
        let speaks = matches!(one.kind, ConnectionKind::Mcp | ConnectionKind::Key);
        !speaks && one.limits == Limits::NONE
    })
}

/// "Sam", "Sam, through a script" or "Dana, as Sam". What comes over MCP is what the
/// avatar does, so there is nothing to add.
fn name(me: &Me) -> String {
    let user = &me.user.name;
    match (&me.really, &me.through) {
        (Some(really), _) => format!("{}, as {user}", really.name),
        (None, Some(through)) if !by_hand(me) && through.kind != ConnectionKind::Mcp => {
            format!("{user}, through {}", through.name)
        }
        _ => user.clone(),
    }
}

fn may_write(entry: &Entry) -> bool {
    entry.level >= Some(Level::Write) && entry.trashed.is_none()
}

/// Whether a message is more than where a cursor is. What nobody understands
/// counts as well.
fn changes_something(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Kind {
        r#type: String,
    }
    serde_json::from_str::<Kind>(text).map_or(true, |kind| kind.r#type != "at")
}

/// Somebody with a text open.
struct Guest {
    node: NodeId,
    who: Who,
    caller: Caller,
    key: String,
    act_as: Option<String>,
}

impl Guest {
    /// Until they go, or have to.
    async fn stay(&self, door: &Arc<Door>, socket: &mut WebSocket) -> Option<End> {
        let first = timeout(JOINING, socket.recv()).await.ok()??;
        let join: Join = match first.ok()? {
            Message::Text(text) => match serde_json::from_str(&text) {
                Ok(join) => join,
                Err(_) => return Some((NONSENSE, "say who you are first")),
            },
            _ => return Some((NONSENSE, "say who you are first")),
        };

        // Before anything else, so that nothing is missed.
        let watch = Watch {
            on: vec![self.node.clone().into()],
            after: None,
        };
        let mut events = match door.core.watch(&self.caller, watch).await {
            Ok(events) => events,
            Err(e) => return Some(out_because(&e)),
        };
        // In a task of its own: waiting for an event must not be cut short, or it
        // could be lost.
        let (tell, mut happens) = mpsc::channel(16);
        let listening = tokio::spawn(async move {
            while let Some(event) = events.next().await {
                if tell.send(event).await.is_err() {
                    break;
                }
            }
        });
        let _listening = Stops(listening.abort_handle());

        let entry = match self.look(door).await {
            Ok(entry) => entry,
            Err(why) => return Some(why),
        };
        let (to, mut said) = mpsc::channel::<Arc<str>>(WAITING);
        let slow = Arc::new(Notify::new());
        let too_slow = slow.clone();
        let reply = Box::new(move |text: &Arc<str>| {
            if to.try_send(text.clone()).is_err() {
                too_slow.notify_one();
            }
        });
        let (files, node, user) = (
            door.texts.files.clone(),
            self.node.clone(),
            self.caller.user.clone(),
        );
        let kept = crate::wait(move || files.remember(node.as_str(), &user)).await;
        if !matches!(kept, Ok(Ok(()))) {
            return Some((1011, "the server could not write to its disk"));
        }
        let live = &door.texts.live;
        let (node, who) = (self.node.as_str(), self.who.clone());
        let seat = live.join(node, join, who, may_write(&entry), reply);

        let mut beat = beat();
        let mut heard = true;
        let mut looked = Instant::now();
        loop {
            tokio::select! {
                // What happened to their access counts before anything else.
                biased;
                event = happens.recv() => match event {
                    Some(event) => {
                        if let Err(why) = self.happened(door, &seat, event).await {
                            return Some(why);
                        }
                    }
                    None => return Some(match self.look(door).await {
                        Err(why) => why,
                        Ok(_) => (1001, "the server is ending"),
                    }),
                },
                () = slow.notified() => return Some((1013, "too slow. Come again")),
                Some(text) = said.recv() => {
                    if looked.elapsed() > TRUSTED {
                        if let Err(why) = self.look_again(door, &seat).await {
                            return Some(why);
                        }
                        looked = Instant::now();
                    }
                    send(socket, Message::Text(text.as_ref().into())).await?;
                }
                message = socket.recv() => {
                    heard = true;
                    match message?.ok()? {
                        Message::Text(text) => {
                            // Looked at each time, with nothing in between. A
                            // change that was on its way while their access was
                            // taken must not get in.
                            if changes_something(&text) {
                                if let Err(why) = self.look_again(door, &seat).await {
                                    return Some(why);
                                }
                                looked = Instant::now();
                            }
                            if seat.ask(&text).is_err() {
                                return Some((NONSENSE, "nobody understands that"));
                            }
                        }
                        Message::Binary(_) => return Some((NONSENSE, "send text")),
                        Message::Close(_) => return None,
                        _ => {}
                    }
                }
                _ = beat.tick() => {
                    if !std::mem::take(&mut heard) {
                        return Some((1001, "nobody seems to be there"));
                    }
                    if let Err(why) = self.look_again(door, &seat).await {
                        return Some(why);
                    }
                    send(socket, Message::Ping(Default::default())).await?;
                }
            }
        }
    }

    /// Whether they still may, asked with their key as if they came again.
    async fn look(&self, door: &Door) -> Result<Entry, End> {
        let get = Get {
            r#ref: self.node.clone().into(),
        };
        let caller = door.accounts.enter(&self.key, self.act_as.as_deref()).await;
        let caller = caller.map_err(|e| out_because(&e))?;
        let entry = nbk_core::ask(&*door.core, &caller, get).await;
        entry.map_err(|e| out_because(&e))
    }

    /// The same, and tells the text whether they may still write.
    async fn look_again(&self, door: &Door, seat: &Seat) -> Result<Entry, End> {
        let entry = self.look(door).await?;
        seat.allow(may_write(&entry));
        Ok(entry)
    }

    async fn happened(&self, door: &Door, seat: &Seat, event: Event) -> Result<(), End> {
        let behind = matches!(event, Event::Behind);
        let (rev, access) = match event {
            Event::Changed { it, .. } if it.r#ref.node == self.node => match it.what {
                What::Contents => (it.rev, false),
                What::Records | What::Nothing => (None, false),
                // Its place, its access, the trash: what they may can differ now.
                _ => (None, true),
            },
            Event::Access | Event::Behind => (None, true),
            _ => (None, false),
        };
        if let Some(rev) = rev {
            door.texts.live.changed(self.node.as_str(), rev);
        }
        if access {
            let entry = self.look_again(door, seat).await?;
            // Something may have been missed. The text compares it with its own.
            if let Some(rev) = entry.rev.filter(|_| behind) {
                door.texts.live.changed(self.node.as_str(), rev);
            }
        }
        Ok(())
    }
}

/// Stops a task when it is dropped.
struct Stops(tokio::task::AbortHandle);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.abort();
    }
}
