//! A connection that stays open: `GET /v1/live`, for calls and for hearing what
//! changes.
//!
//! Everything is one piece of JSON with an `id` that the caller chooses, and the
//! answer has the same one. Answers come in the order they are ready.
//!
//! ```text
//! {"id": 1, "op": "list", "ref": "/"}          {"id": 1, "ok": {…}}
//! {"id": 2, "op": "list", "ref": "/legal"}     {"id": 2, "error": {…}}
//! {"id": 3, "op": "watch", "after": 123}       {"id": 3, "ok": {}}, once we are listening
//!                                              {"id": 3, "event": {…}}, again and again
//! {"id": 3, "stop": true}                      nothing more for 3
//! ```
//!
//! Whoever comes back after a break asks again for what they show once they hear
//! that we are listening. Then nothing falls in between.
//!
//! Whoever connects says the time zone of their device once, as in
//! `/v1/live?zone=Europe/Berlin`, because a browser cannot send a header here.
//!
//! Who is calling is found out again for every call, and now and then while
//! nothing happens. So a connection that was cut off is over at once.

use crate::door::{Door, short};
use crate::operations::{Asked, read_json};
use crate::reply::{Fail, Reply, error_json, is_out};
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::http::request::Parts;
use nbk_core::{Error, Op};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout};

/// The most one message may be. One connection can have many on their way, so
/// larger input has to go over plain HTTP.
const LARGEST: usize = 1 << 20;
/// What a quiet connection keeps ready to read into. The library's own choice is
/// thirty times that, which ten thousand of them would feel.
const BUFFER: usize = 4 << 10;
/// How often we make sure that somebody is there.
const BEAT: Duration = Duration::from_secs(30);
/// How long somebody may take to take in one message.
const TAKING: Duration = Duration::from_secs(30);
/// How many calls are done at once for one connection. After that we stop
/// listening until one is done.
const CALLS: usize = 32;
/// How many things one connection can watch.
const WATCHES: usize = 64;
/// How many messages wait for a slow listener. After that the core waits too, and
/// tells them that they are behind.
const WAITING: usize = 32;

/// They have to sign in again. From the range that is free for programs.
const SIGNED_OUT: u16 = 4401;
/// Somebody cut them off, or turned the account off.
const CUT_OFF: u16 = 4403;
/// They are fine, and may not open this any more.
const NO_ACCESS: u16 = 4404;
/// The server could not do its part.
const TROUBLE: u16 = 1011;
/// What they sent is no use, or they are gone.
const GOING: u16 = 1001;
pub(crate) const NONSENSE: u16 = 1008;

/// What the parts of a connection want to say.
enum Say {
    This(String),
    /// Nothing more comes, because they were cut off or we are ending.
    Over,
}

/// `/v1/live`
pub(crate) async fn live(
    State(door): State<Arc<Door>>,
    parts: Parts,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Reply {
    // key_for_live now also marks this connection as one that belongs here, so
    // it does not have to make room when the doors are full.
    let key = door.key_for_live(&parts).await?;
    let query = parts.uri.query().unwrap_or_default();
    let mut said = url::form_urlencoded::parse(query.as_bytes());
    let zone = said.find(|(name, _)| name == "zone");
    let zone = zone.and_then(|(_, zone)| short(&zone));
    let upgrade = upgraded(upgrade)?;
    Ok(upgrade.on_upgrade(move |socket| Connection::new(door, key, zone).run(socket)))
}

/// A connection that stays open, with our limits.
pub(crate) fn upgraded(
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Reply<WebSocketUpgrade> {
    let upgrade = upgrade.map_err(|_| {
        let error = Error::unsupported("a plain request. This one needs a WebSocket");
        Fail::with(error, StatusCode::UPGRADE_REQUIRED)
    })?;
    Ok(upgrade
        .read_buffer_size(BUFFER)
        .write_buffer_size(0)
        .max_message_size(LARGEST)
        .max_frame_size(LARGEST))
}

/// Rings when it is time to make sure that somebody is there.
pub(crate) fn beat() -> Interval {
    let mut beat = interval_at(Instant::now() + BEAT, BEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    beat
}

/// How long to listen after the last word.
const LINGER: Duration = Duration::from_secs(2);

/// Says why it is over, and is gone. Not at once: hanging up on something that nobody
/// read takes back what is still on its way to them.
pub(crate) async fn end(socket: &mut WebSocket, (code, reason): End) {
    let reason = reason.into();
    let bye = Message::Close(Some(CloseFrame { code, reason }));
    let _ = timeout(TAKING, socket.send(bye)).await;
    let _ = timeout(LINGER, async {
        while let Some(Ok(_)) = socket.recv().await {}
    })
    .await;
}

/// How a connection ends when this was the answer to who they are, or to what
/// they may.
pub(crate) fn out_because(error: &Error) -> End {
    match error {
        Error::CutOff => (CUT_OFF, "cut off"),
        Error::SignedOut => (SIGNED_OUT, "signed out"),
        Error::NoAccess { .. } | Error::NotFound { .. } => (NO_ACCESS, "no access any more"),
        _ => (TROUBLE, "something is wrong with the server"),
    }
}

struct Connection {
    door: Arc<Door>,
    key: String,
    /// The time zone they said when they connected.
    zone: Option<String>,
    to: mpsc::Sender<Say>,
    said: mpsc::Receiver<Say>,
    calls: JoinSet<()>,
    watches: HashMap<String, AbortHandle>,
    watching: JoinSet<()>,
}

/// How a connection ends.
pub(crate) type End = (u16, &'static str);

fn text(what: &impl Serialize) -> String {
    serde_json::to_string(what).unwrap_or_default()
}

impl Connection {
    fn new(door: Arc<Door>, key: String, zone: Option<String>) -> Self {
        let (to, said) = mpsc::channel(WAITING);
        Self {
            door,
            key,
            zone,
            to,
            said,
            calls: JoinSet::new(),
            watches: HashMap::new(),
            watching: JoinSet::new(),
        }
    }

    async fn run(mut self, mut socket: WebSocket) {
        if let Some(why) = self.talk(&mut socket).await {
            end(&mut socket, why).await;
        }
        // Watching stops with this. A change that somebody asked for is still
        // made, see `Door::run`.
    }

    /// Goes on until it is over. `None` if there is nobody left to tell.
    async fn talk(&mut self, socket: &mut WebSocket) -> Option<End> {
        let mut beat = beat();
        let mut heard = true;
        loop {
            tokio::select! {
                Some(say) = self.said.recv() => match say {
                    Say::This(text) => send(socket, Message::Text(text.into())).await?,
                    Say::Over => return Some(self.why_over().await),
                },
                message = socket.recv(), if self.calls.len() < CALLS => {
                    heard = true;
                    match message? {
                        Ok(Message::Text(text)) => {
                            if let Err(end) = self.hear(text.as_bytes()).await {
                                return Some(end);
                            }
                        }
                        Ok(Message::Binary(_)) => return Some((NONSENSE, "send text")),
                        Ok(Message::Close(_)) | Err(_) => return None,
                        Ok(Message::Ping(_) | Message::Pong(_)) => {}
                    }
                }
                Some(_) = self.calls.join_next() => {}
                Some(_) = self.watching.join_next() => {}
                _ = beat.tick() => {
                    // Nothing at all since the last one, not even an answer to it.
                    if !std::mem::take(&mut heard) {
                        return Some((GOING, "nobody seems to be there"));
                    }
                    if let Some(end) = self.is_out().await {
                        return Some(end);
                    }
                    send(socket, Message::Ping(Default::default())).await?;
                }
            }
        }
    }

    /// Whether their key has stopped working, and why.
    async fn is_out(&self) -> Option<End> {
        match self.door.accounts.enter(&self.key, None).await {
            Err(e) if is_out(&e) => Some(out_because(&e)),
            _ => None,
        }
    }

    async fn why_over(&self) -> End {
        let end = self.is_out().await;
        end.unwrap_or((GOING, "the server is ending"))
    }

    /// Something they said. An error in it is answered, unless it does not even
    /// have an ID to answer to.
    async fn hear(&mut self, bytes: &[u8]) -> Result<(), End> {
        let nonsense = (NONSENSE, "every message needs an id");
        let no_use = (NONSENSE, "that is not JSON, or too many values at once");
        let mut asked = read_json(bytes).map_err(|_| no_use)?;
        let id = asked.remove("id").ok_or(nonsense)?;
        if !(id.is_string() || id.is_number()) {
            return Err(nonsense);
        }
        if asked.get("stop") == Some(&Value::Bool(true)) {
            if let Some(watch) = self.watches.remove(&id.to_string()) {
                watch.abort();
            }
            return Ok(());
        }
        let to = self.to.clone();
        let (door, key, zone) = (self.door.clone(), self.key.clone(), self.zone.clone());
        let op = asked.remove("op");
        if op.as_ref().and_then(Value::as_str) == Some("watch") {
            self.watches.retain(|_, watch| !watch.is_finished());
            let name = id.to_string();
            let full = self.watches.len() >= WATCHES;
            if full || self.watches.contains_key(&name) {
                let why = if full {
                    "too many of these"
                } else {
                    "is in use"
                };
                // Not from here: whoever empties the queue is the one who called
                // this, and would wait for itself if it is full.
                self.calls.spawn(async move {
                    answer(&to, &id, Err(Error::bad_input("id", why))).await;
                });
                return Ok(());
            }
            let watch = self.watching.spawn(async move {
                if let Err(e) = watch(&door, (&key, zone), &id, asked, &to).await {
                    answer(&to, &id, Err(e)).await;
                }
            });
            self.watches.insert(name, watch);
            return Ok(());
        }
        self.calls.spawn(async move {
            let done = call(&door, (&key, zone), op, asked).await;
            let over = done.as_ref().is_err_and(is_out);
            answer(&to, &id, done).await;
            if over {
                let _ = to.send(Say::Over).await;
            }
        });
        Ok(())
    }
}

/// Sends one message, unless they take too long to take it in.
pub(crate) async fn send(socket: &mut WebSocket, message: Message) -> Option<()> {
    timeout(TAKING, socket.send(message)).await.ok()?.ok()
}

async fn answer(to: &mpsc::Sender<Say>, id: &Value, done: Result<Value, Error>) {
    let answer = match done {
        Ok(it) => json!({"id": id, "ok": it}),
        Err(e) => json!({"id": id, "error": error_json(&e)}),
    };
    let _ = to.send(Say::This(text(&answer))).await;
}

type Input = serde_json::Map<String, Value>;

/// Any operation, the same as over HTTP.
async fn call(
    door: &Door,
    (key, zone): (&str, Option<String>),
    op: Option<Value>,
    input: Input,
) -> Result<Value, Error> {
    let op = match op {
        Some(Value::String(op)) => op,
        _ => return Err(Error::bad_input("op", "is required")),
    };
    let asked = Asked::new(&op, input)?;
    let caller = door.caller(key, asked.act_as.as_deref(), zone).await?;
    let answer = door.run(&caller, asked.request()?).await?;
    serde_json::to_value(&answer).map_err(|e| Error::broken(format!("the answer is not JSON: {e}")))
}

/// Passes on what happens, one after the other and never faster than they take
/// it. The core notices when that is too slow, and says that they are behind.
async fn watch(
    door: &Door,
    (key, zone): (&str, Option<String>),
    id: &Value,
    input: Input,
    to: &mpsc::Sender<Say>,
) -> Result<(), Error> {
    let asked = Asked::new("watch", input)?;
    let caller = door.caller(key, asked.act_as.as_deref(), zone).await?;
    let Op::Watch(watch) = asked.request()?.op else {
        return Err(Error::broken("watching turned into something else"));
    };
    let mut events = door.core.watch(&caller, watch).await?;
    answer(to, id, Ok(json!({}))).await;
    while let Some(event) = events.next().await {
        let event = text(&json!({"id": id, "event": event}));
        if to.send(Say::This(event)).await.is_err() {
            return Ok(());
        }
    }
    let _ = to.send(Say::Over).await;
    Ok(())
}
