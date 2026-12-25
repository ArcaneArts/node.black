//! Programs somewhere else that stand for a node, such as the one on a computer.
//!
//! `GET /dial` is where they dial in. Nobody has to be signed in for that, because
//! a program shows who it is in what it says, and nothing of that is read here.
//!
//! `GET /v1/program` is for people who want something of one, such as a terminal.
//! It stays open for as long as that goes on:
//!
//! ```text
//! they say first     {"ref": "node:k29x", "what": "terminal", "ask": {…}}
//! then we say        {"ready": {…}, "id": "…"}    or {"error": {…}} and it is over
//! both, from then on bytes as they are, in binary messages
//!                    {"note": {…}}                something in between them
//!                    {"end": true}                nothing more comes from this side
//! at the end         {"over": "access was taken away"}
//! ```

use crate::crowd::Seat;
use crate::door::Door;
use crate::live::{NONSENSE, beat, end, out_because, send, upgraded};
use crate::reply::{Reply, error_json};
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::request::Parts;
use nbk_core::{Caller, Error, Target};
use nbk_driver::async_trait;
use nbk_link::{Piece, Pipe};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::timeout;

/// How long somebody may take to say what they want.
const ASKING: Duration = Duration::from_secs(15);
/// How long the other side may take to take in one message.
const TAKING: Duration = Duration::from_secs(30);
/// How the end of a program's own connection is told.
const GOING: u16 = 1001;
const DONE: u16 = 1000;

/// Whoever holds the connections to programs.
#[async_trait]
pub trait Programs: Send + Sync {
    /// Somebody dialed in. Stays with them until they are gone. `known` is called
    /// once it is certain that they belong here.
    async fn came(&self, pipe: Pipe, known: Box<dyn FnOnce() + Send>);

    /// Opens a stream to the program of a node, if the caller may use it and the
    /// program wants to.
    async fn open(
        &self,
        caller: &Caller,
        node: &Target,
        what: &str,
        ask: Value,
    ) -> Result<Opened, Error>;
}

/// A stream to a program. Dropping it ends it.
#[derive(Debug)]
pub struct Opened {
    /// Its ID in the list of who uses what.
    pub id: String,
    /// The first thing the program said.
    pub ready: Value,
    /// To the program.
    pub to: mpsc::Sender<Piece>,
    /// From the program. An error is the last thing, and says why it ended.
    pub from: mpsc::Receiver<Result<Piece, String>>,
}

fn programs(door: &Door) -> Result<Arc<dyn Programs>, Error> {
    let there = door.programs.get().cloned();
    there.ok_or_else(|| Error::unsupported("programs that dial in"))
}

/// `/dial`
pub(crate) async fn came(
    State(door): State<Arc<Door>>,
    parts: Parts,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Reply {
    let programs = programs(&door)?;
    let upgrade = upgraded(upgrade)?.max_message_size(nbk_link::LARGEST);
    let seat = parts.extensions.get::<Seat>().cloned();
    Ok(upgrade.on_upgrade(move |socket| async move {
        let (ours, theirs) = Pipe::pair();
        let known = Box::new(move || {
            if let Some(seat) = &seat {
                seat.belongs();
            }
        });
        // Whichever is over first ends the other.
        tokio::join!(carry(socket, ours), programs.came(theirs, known));
    }))
}

/// Carries whole messages between a socket and whoever understands them. Whether
/// the other side is still there, they find out themselves.
async fn carry(mut socket: WebSocket, mut pipe: Pipe) {
    loop {
        tokio::select! {
            // As long as they take nothing in, we do not either.
            place = pipe.to.reserve() => {
                let Ok(place) = place else { break };
                let said = tokio::select! {
                    said = socket.recv() => said,
                    out = pipe.from.recv() => {
                        let Some(out) = out else { break };
                        if send(&mut socket, Message::Binary(out.into())).await.is_none() {
                            return;
                        }
                        continue;
                    }
                };
                match said {
                    Some(Ok(Message::Binary(bytes))) => place.send(bytes.into()),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    Some(Ok(Message::Text(_) | Message::Close(_)) | Err(_)) | None => return,
                }
            }
            out = pipe.from.recv() => {
                let Some(out) = out else { break };
                if send(&mut socket, Message::Binary(out.into())).await.is_none() {
                    return;
                }
            }
        }
    }
    end(&mut socket, (GOING, "")).await;
}

/// What somebody wants of which program.
#[derive(Deserialize)]
struct Wants {
    r#ref: Target,
    what: String,
    #[serde(default)]
    ask: Value,
    /// Somebody to act as, for an Admin.
    #[serde(default)]
    act_as: Option<String>,
}

/// What a message in between says.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Says {
    Note { note: Value },
    End { end: bool },
}

/// `/v1/program`
pub(crate) async fn open(
    State(door): State<Arc<Door>>,
    parts: Parts,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Reply {
    let key = door.key_for_live(&parts).await?;
    let programs = programs(&door)?;
    let upgrade = upgraded(upgrade)?;
    Ok(upgrade.on_upgrade(move |mut socket| async move {
        match begin(&door, &*programs, &key, &mut socket).await {
            Ok(Some(opened)) => pass_on(opened, socket).await,
            Ok(None) => {}
            Err(e) => {
                let error = json!({ "error": error_json(&e) }).to_string();
                let _ = send(&mut socket, Message::Text(error.into())).await;
                end(&mut socket, out_because(&e)).await;
            }
        }
    }))
}

/// Hears what somebody wants, and asks the program. `None` if they are gone.
async fn begin(
    door: &Door,
    programs: &dyn Programs,
    key: &str,
    socket: &mut WebSocket,
) -> Result<Option<Opened>, Error> {
    let wants = loop {
        match timeout(ASKING, socket.recv()).await {
            Ok(Some(Ok(Message::Text(text)))) => {
                let read = serde_json::from_str::<Wants>(&text);
                break read.map_err(|e| Error::bad_input("message", e.to_string()))?;
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
            _ => return Ok(None),
        }
    };
    let caller = door.accounts.enter(key, wants.act_as.as_deref()).await?;
    let opened = programs.open(&caller, &wants.r#ref, &wants.what, wants.ask);
    let opened = opened.await?;
    let ready = json!({ "ready": opened.ready, "id": opened.id }).to_string();
    let told = send(socket, Message::Text(ready.into())).await;
    Ok(told.map(|()| opened))
}

/// Passes on what both say until one of them is done.
async fn pass_on(opened: Opened, mut socket: WebSocket) {
    let Opened { to, mut from, .. } = opened;
    let mut beat = beat();
    let mut heard = true;
    // What they said and the program has no room for yet. Until then we take in
    // nothing more from them, and go on telling them what comes back.
    let mut waits: Option<Piece> = None;
    let code = loop {
        tokio::select! {
            place = to.reserve(), if waits.is_some() => {
                // If nobody takes it any more, the other direction says why.
                if let (Ok(place), Some(piece)) = (place, waits.take()) {
                    place.send(piece);
                }
            }
            said = socket.recv(), if waits.is_none() => {
                heard = true;
                waits = match said {
                    Some(Ok(Message::Binary(bytes))) => Some(Piece::Bytes(bytes)),
                    Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                        Ok(Says::Note { note }) => Some(Piece::Note(note)),
                        Ok(Says::End { end: true }) => Some(Piece::End),
                        Ok(Says::End { end: false }) => None,
                        Err(_) => break NONSENSE,
                    },
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => None,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                };
            }
            piece = from.recv() => {
                let say = match piece {
                    Some(Ok(Piece::Bytes(bytes))) => Message::Binary(bytes),
                    Some(Ok(Piece::Note(note))) => {
                        Message::Text(json!({ "note": note }).to_string().into())
                    }
                    Some(Ok(Piece::End)) => Message::Text(json!({ "end": true }).to_string().into()),
                    Some(Err(why)) => {
                        let over = json!({ "over": why }).to_string();
                        let _ = send(&mut socket, Message::Text(over.into())).await;
                        break GOING;
                    }
                    None => break DONE,
                };
                if send(&mut socket, say).await.is_none() {
                    return;
                }
            }
            _ = beat.tick() => {
                // While something waits we do not listen, so they may well be there.
                if !std::mem::replace(&mut heard, waits.is_some()) {
                    return;
                }
                if send(&mut socket, Message::Ping(Default::default())).await.is_none() {
                    return;
                }
            }
        }
    };
    let _ = timeout(TAKING, end(&mut socket, (code, ""))).await;
}
