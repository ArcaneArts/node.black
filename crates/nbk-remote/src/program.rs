//! Something that goes on with a program somewhere else, such as a terminal on a
//! computer. Unlike everything else here this is for whoever is inside the runtime.

use crate::live::{Line, OPENING, SILENT, connect};
use crate::{Remote, broken, gone};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use nbk_core::{Error, Result, Target};
use nbk_driver::{Value, json};
use std::future::Future;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Bytes, Message};

/// What the program sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Bytes.
    Bytes(Bytes),
    /// Something in between them.
    Note(Value),
    /// Nothing more comes from it.
    End,
    /// It is over, and why.
    Over(String),
}

/// The way to the program.
pub struct Says(SplitSink<Line, Message>);

/// The way back.
pub struct Program {
    /// The first thing the program said.
    pub ready: Value,
    /// Its ID in the list of who uses what.
    pub id: String,
    from: SplitStream<Line>,
}

impl Says {
    async fn send(&mut self, message: Message) -> Result<()> {
        self.0.send(message).await.map_err(|_| gone())
    }

    /// Sends bytes.
    pub async fn bytes(&mut self, bytes: impl Into<Bytes>) -> Result<()> {
        self.send(Message::Binary(bytes.into())).await
    }

    /// Sends something in between them.
    pub async fn note(&mut self, note: Value) -> Result<()> {
        self.send(Message::text(json!({ "note": note }).to_string()))
            .await
    }

    /// Says that nothing more comes.
    pub async fn end(&mut self) -> Result<()> {
        self.send(Message::text(json!({ "end": true }).to_string()))
            .await
    }
}

impl Program {
    /// What comes next. An error means that the connection is gone.
    pub async fn next(&mut self) -> Result<Heard> {
        loop {
            let message = timeout(SILENT, self.from.next()).await;
            let text = match message.map_err(|_| gone())? {
                Some(Ok(Message::Binary(bytes))) => return Ok(Heard::Bytes(bytes)),
                Some(Ok(Message::Text(text))) => text,
                // A ping is answered with the next thing that is read.
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Err(gone()),
            };
            let mut said: Value = serde_json::from_str(&text).map_err(broken)?;
            if let Some(note) = said.get_mut("note") {
                return Ok(Heard::Note(note.take()));
            }
            if let Some(why) = said.get("over").and_then(Value::as_str) {
                return Ok(Heard::Over(why.to_owned()));
            }
            if said.get("end").is_some() {
                return Ok(Heard::End);
            }
        }
    }
}

impl Remote {
    /// Opens something at the program of a node, such as a terminal. Comes back once
    /// the program has said yes, or with why not.
    pub fn program(
        &self,
        node: &Target,
        what: &str,
        ask: Value,
    ) -> impl Future<Output = Result<(Says, Program)>> + Send + 'static {
        let wants = json!({ "ref": node, "what": what, "ask": ask }).to_string();
        let address = self.address.join("/v1/program").map_err(broken);
        let key = self.key.clone();
        let open = async move {
            let line = connect(address?, &key).await?;
            let (mut to, mut from) = line.split();
            to.send(Message::text(wants)).await.map_err(|_| gone())?;
            let mut said: Value = loop {
                match from.next().await {
                    Some(Ok(Message::Text(text))) => {
                        break serde_json::from_str(&text).map_err(broken)?;
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => return Err(gone()),
                }
            };
            if let Some(error) = said.get_mut("error") {
                return Err(serde_json::from_value(error.take()).unwrap_or_else(|_| gone()));
            }
            let id = said.get("id").and_then(Value::as_str).unwrap_or_default();
            let program = Program {
                id: id.to_owned(),
                ready: said.get("ready").cloned().unwrap_or_default(),
                from,
            };
            Ok((Says(to), program))
        };
        // The program gets half a minute to say yes, on top of getting there.
        async move {
            let opened = timeout(OPENING * 2, open).await;
            opened.unwrap_or_else(|_| Err::<_, Error>(gone()))
        }
    }
}
