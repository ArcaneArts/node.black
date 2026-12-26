//! Git's own protocol, over HTTP and SSH.
//!
//! The Git module waits, and the core does not. So each connection gets two
//! threads that carry bytes between them.

use super::access::Rules;
use super::{open, unfinished, wait};
use crate::git::{Door, Output, RefChange, Repo, Service, Session, Style, gunzip};
use nbk_driver::*;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, DuplexStream, ReadBuf};
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};

/// How much is under way in each direction.
const PART: usize = 64 * 1024;

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// What a request wants.
enum Wants {
    /// `GET info/refs?service=…`, the start of everything over HTTP.
    Greeting(Service),
    /// `POST git-upload-pack` and `POST git-receive-pack`.
    Answer(Service),
    /// The same as a command over SSH.
    Talk(Service),
}

/// Below this path, everyone finds their own unfinished work.
const UNFINISHED: &str = "unfinished/";

fn wants(ask: &Ask) -> Option<Wants> {
    let path = ask.path.strip_prefix(UNFINISHED).unwrap_or(&ask.path);
    match ask.method.as_str() {
        "GET" if path == "info/refs" => {
            let mut words = ask.query.split('&');
            let name = words.find_map(|word| word.strip_prefix("service="))?;
            Service::from_name(name).map(Wants::Greeting)
        }
        "POST" => Service::from_name(path).map(Wants::Answer),
        "SSH" => Service::from_name(path).map(Wants::Talk),
        _ => None,
    }
}

/// The mark on what a job of a workflow sends, with the key of its run. Whoever else
/// writes it here only keeps their own push from starting anything.
const BY_JOB: &str = "x-nbk-job";

pub fn answers(ask: &Ask) -> Option<Level> {
    if ask.path.starts_with(super::runs::github::PATH) {
        return Some(Level::Read);
    }
    let (Wants::Greeting(service) | Wants::Answer(service) | Wants::Talk(service)) = wants(ask)?;
    Some(match service {
        // It is theirs, so nobody has to let them.
        _ if ask.path.starts_with(UNFINISHED) => Level::Read,
        Service::Fetch => Level::Read,
        Service::Push => Level::Write,
    })
}

pub async fn answer(cx: &Cx, ask: Ask, left: &Arc<Left>) -> Result<Answer> {
    let wants = wants(&ask).ok_or_else(|| Error::not_found(&ask.path))?;
    let style = match wants {
        Wants::Talk(_) => Style::Talk,
        _ => Style::Ask,
    };
    let door = Door {
        protocol: ask.header("git-protocol").map(Into::into),
        ..Door::new(style)
    };
    let own = ask.path.starts_with(UNFINISHED);
    // A job runs what somebody else may have written, as whoever let it run. Their own
    // unfinished work is nobody else's, and so not for a job either.
    if own && ask.header(BY_JOB).is_some() {
        return Err(Error::not_found(&ask.path));
    }
    let repo = if own {
        let mine = unfinished::repository(cx, true).await?;
        mine.ok_or_else(|| Error::not_found(&ask.path))?
    } else {
        let repo = open(cx).await?;
        if ask.header(BY_JOB).is_some() {
            repo.by_job()
        } else {
            repo
        }
    };
    let reply = |kind: String, body| Answer {
        status: 200,
        headers: vec![
            ("content-type".into(), kind),
            ("cache-control".into(), "no-cache".into()),
        ],
        body,
    };
    let service = match wants {
        Wants::Greeting(service) => {
            let greeting = wait(move || repo.greet(service, &door)).await?;
            return Ok(reply(service.greeting_type(), Body::of(greeting)));
        }
        Wants::Answer(service) | Wants::Talk(service) => service,
    };
    let zipped = style == Style::Ask && ask.header("content-encoding") == Some("gzip");
    let session = match service {
        Service::Fetch => wait(move || repo.fetch(&door)).await?,
        Service::Push if own => {
            let may = |_: &Repo, change: &RefChange| match change.branch_name() {
                Some(_) => Ok(()),
                None => Err("only branches can be put here".into()),
            };
            // They may have lost access while it arrived.
            let (cx, handle) = (cx.clone(), Handle::current());
            let last = move || {
                let still = handle.block_on(cx.still(Level::Read));
                still.map_err(|_| "you cannot push here any more".to_owned())
            };
            wait(move || repo.push_and_look_again(&door, may, last)).await?
        }
        Service::Push => {
            // Asked once everything has arrived, and not before. Somebody decides
            // how long that takes, and by then they may have lost access, or an
            // Admin may have protected something.
            let (cx, handle) = (cx.clone(), Handle::current());
            let look = move || {
                let rules = handle.block_on(async {
                    cx.still(Level::Write).await?;
                    Rules::of(&cx).await
                });
                rules.map_err(|e| match e {
                    Error::NoAccess { .. } => "you cannot push here any more".to_owned(),
                    e => e.to_string(),
                })
            };
            let rules = Arc::new(OnceLock::new());
            let (first, again, asked) = (look.clone(), look, rules.clone());
            let may = move |repo: &Repo, change: &RefChange| {
                let rules = rules.get_or_init(&first).as_ref();
                rules.map_err(Clone::clone)?.allow(repo, change)
            };
            // And right before the first branch moves.
            let last = move || match (asked.get(), again()?) {
                (Some(Ok(then)), now) if *then != now => {
                    Err("somebody protected something just now. Push again".into())
                }
                _ => Ok(()),
            };
            wait(move || repo.push_and_look_again(&door, may, last)).await?
        }
    };
    let push = Arc::new(Push {
        left: Arc::clone(left),
        node: cx.node.id.clone(),
        state: Mutex::new(State::Going),
    });
    Ok(reply(
        service.answer_type(),
        connect(session, ask.body, zipped, push),
    ))
}

/// Carries what the client says to Git, and what Git says to the client.
fn connect(session: Session, body: Body, zipped: bool, push: Arc<Push>) -> Body {
    let (mut input, output) = session.split();
    let (tell, hear) = tokio::io::duplex(PART);
    let (over, stop) = watch::channel(());
    let handle = Handle::current();
    let from = Arriving {
        handle: handle.clone(),
        from: body.from,
        stop: Some(stop),
    };
    std::thread::spawn(move || {
        let mut from: Box<dyn Read> = if zipped {
            Box::new(gunzip(from))
        } else {
            Box::new(from)
        };
        let mut part = vec![0; PART];
        while let Ok(read @ 1..) = from.read(&mut part) {
            // Git stops listening when it has heard enough.
            let sent = input.write_all(&part[..read]);
            if sent.and_then(|()| input.flush()).is_err() {
                break;
            }
        }
    });
    let telling = Arc::clone(&push);
    std::thread::spawn(move || {
        pass_on(output, tell, &handle);
        // The client can keep its side open for as long as it likes.
        drop(over);
        telling.done();
    });
    Body {
        bytes: None,
        from: Box::new(Hearing { from: hear, push }),
    }
}

fn pass_on(mut output: Output, mut tell: DuplexStream, to: &Handle) {
    let mut part = vec![0; PART];
    loop {
        let read = match output.read(&mut part) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        if to.block_on(tell.write_all(&part[..read])).is_err() {
            break;
        }
    }
    // If the client is gone, this still waits for a push to be done. What went
    // wrong is in the answer already, or nobody is there to hear it.
    let _ = output.finish();
}

/// Bytes from the core, for a thread that waits.
pub struct Arriving {
    pub handle: Handle,
    pub from: Stream,
    /// When the other end of this goes away, nothing more is read.
    pub stop: Option<watch::Receiver<()>>,
}

impl Read for Arriving {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let (from, stop) = (&mut self.from, &mut self.stop);
        self.handle.block_on(async {
            let Some(stop) = stop else {
                return from.read(into).await;
            };
            tokio::select! {
                biased;
                _ = stop.changed() => Ok(0),
                read = from.read(into) => read,
            }
        })
    }
}

/// Pushes whose client went away before Git was done, by node.
///
/// The core settles as soon as the client is gone. Git may be about to move the
/// branch just then, and `settle` would not see it.
#[derive(Default)]
pub struct Left {
    nodes: Mutex<HashMap<String, usize>>,
    fewer: Notify,
}

impl Left {
    /// Waits until Git is done with them. They have nothing to wait for
    /// themselves, so this is short.
    pub async fn wait(&self, node: &str) {
        loop {
            let fewer = self.fewer.notified();
            tokio::pin!(fewer);
            fewer.as_mut().enable();
            if !hold(&self.nodes).contains_key(node) {
                return;
            }
            fewer.await;
        }
    }
}

enum State {
    Going,
    Left,
    Done,
}

struct Push {
    left: Arc<Left>,
    node: String,
    state: Mutex<State>,
}

impl Push {
    /// Nobody listens to the answer any more.
    fn leave(&self) {
        let mut state = hold(&self.state);
        if matches!(*state, State::Going) {
            *state = State::Left;
            *hold(&self.left.nodes).entry(self.node.clone()).or_default() += 1;
        }
    }

    /// Git is done.
    fn done(&self) {
        let mut state = hold(&self.state);
        if matches!(*state, State::Left) {
            let mut nodes = hold(&self.left.nodes);
            if let Some(count) = nodes.get_mut(&self.node) {
                *count -= 1;
                if *count == 0 {
                    nodes.remove(&self.node);
                }
            }
            self.left.fewer.notify_waiters();
        }
        *state = State::Done;
    }
}

/// The answer on its way to the client.
struct Hearing {
    from: DuplexStream,
    push: Arc<Push>,
}

impl AsyncRead for Hearing {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.from).poll_read(cx, into)
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.push.leave();
    }
}

/// Bytes from a thread that waits, for the core.
pub fn leaving(mut from: impl Read + Send + 'static, bytes: Option<u64>) -> Body {
    let (mut tell, hear) = tokio::io::duplex(PART);
    let handle = Handle::current();
    std::thread::spawn(move || {
        let mut part = vec![0; PART];
        while let Ok(read @ 1..) = from.read(&mut part) {
            if handle.block_on(tell.write_all(&part[..read])).is_err() {
                break;
            }
        }
    });
    Body {
        bytes,
        from: Box::new(hear),
    }
}
