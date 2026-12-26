//! Terminals that go on while nobody looks.
//!
//! The shell is on the computer and stays there. What is here is only its stream,
//! which has to stay open for two reasons: `nbk-dial` looks once a second whether
//! somebody still has access to what they have a stream to, and the list of who uses
//! a computer has to be true. When the computer itself is gone for a while, this
//! takes the stream up again once it is back.

use crate::{Hands, hold};
use nbk_core::{Caller, Error, NodeId, OpenTerminal, Result, Target, Time, UserId};
use nbk_dial::Session;
use nbk_driver::{Value, json};
use nbk_link::Piece;
use nbk_link::terminal::{Ask, Said, Size, Tell};
use nbk_link::words::what;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

/// How many pieces wait on either side of us.
const WAITING: usize = 2;
/// How long to wait for a computer that is gone, such as one that sleeps.
const GONE: Duration = Duration::from_secs(24 * 60 * 60);
/// Nobody looks, so nobody cares.
const SIZE: Size = Size { rows: 24, cols: 80 };

/// Every terminal that is open through us, by its ID.
#[derive(Default)]
pub(crate) struct Open {
    all: Mutex<HashMap<String, One>>,
    next: AtomicU64,
}

struct One {
    node: NodeId,
    user: UserId,
    at: Time,
    used: Time,
    title: String,
    /// Which stream leads to it now. An older one has nothing to say any more.
    stream: u64,
    /// The same, in the list of who uses what.
    r#use: String,
    looking: bool,
}

/// One stream to a terminal.
struct Holding {
    hands: Hands,
    caller: Caller,
    node: NodeId,
    /// The terminal, and which stream this is.
    id: String,
    stream: u64,
}

/// Why a stream is over.
#[derive(PartialEq)]
enum Done {
    /// Whoever looked is gone, and the terminal is not.
    Left,
    /// There is nothing to come back to, or somebody else has it.
    Over,
    /// The computer is gone. It may come back.
    Lost,
}

impl Hands {
    pub(crate) async fn terminal(
        &self,
        caller: &Caller,
        node: &Target,
        ask: Value,
    ) -> Result<Session> {
        let wants: Ask = serde_json::from_value(ask)
            .map_err(|_| Error::bad_input("ask", "is nothing that a terminal knows"))?;
        // Only we say that nobody looks. From somebody else it would be a terminal
        // that is in no list.
        let away = matches!(&wants, Ask::Again { away: true, .. });
        if away {
            return Err(Error::bad_input("ask", "cannot be away from the start"));
        }
        let ask = serde_json::to_value(&wants).map_err(|e| Error::broken(e.to_string()))?;
        let it = &self.0;
        let passed = it.dials.tree().may_use(caller, node).await?;
        let session = it.dials.open_to(caller, node, what::TERMINAL, ask).await?;
        let Some(id) = id_of(&session.ready) else {
            // It ends with its stream, and needs nobody to hold it.
            return Ok(session);
        };
        let holding = Holding {
            hands: self.clone(),
            caller: caller.clone(),
            node: passed.node.clone(),
            stream: it.terminals.next.fetch_add(1, Ordering::Relaxed),
            id,
        };
        holding.write_down(passed.who.user, &session.id, true);
        let (to, theirs) = mpsc::channel(WAITING);
        let (ours, from) = mpsc::channel(WAITING);
        let shown = Session {
            id: session.id.clone(),
            ready: session.ready.clone(),
            to,
            from,
        };
        tokio::spawn(holding.hold(session, theirs, ours));
        Ok(shown)
    }

    /// The terminals that somebody has open on a computer.
    pub(crate) fn terminals_of(&self, user: &UserId, node: &NodeId) -> Vec<OpenTerminal> {
        let all = hold(&self.0.terminals.all);
        let theirs = all
            .iter()
            .filter(|(_, one)| one.user == *user && one.node == *node);
        let mut out: Vec<_> = theirs
            .map(|(id, one)| OpenTerminal {
                id: id.clone(),
                title: one.title.clone(),
                at: one.at,
                used: one.used,
                looking: one.looking,
                r#use: one.r#use.clone(),
            })
            .collect();
        out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        out
    }
}

/// What a terminal is called, if it is one that stays.
fn id_of(ready: &Value) -> Option<String> {
    match serde_json::from_value(ready.clone()) {
        Ok(Said::Open { id, .. }) => id,
        _ => None,
    }
}

impl Holding {
    fn write_down(&self, user: UserId, r#use: &str, looking: bool) {
        let it = &self.hands.0;
        let mut all = hold(&it.terminals.all);
        let one = all.entry(self.id.clone()).or_insert_with(|| One {
            node: self.node.clone(),
            user,
            at: it.now(),
            used: it.now(),
            title: String::new(),
            stream: self.stream,
            r#use: String::new(),
            looking,
        });
        if one.stream <= self.stream {
            (one.stream, one.looking) = (self.stream, looking);
            r#use.clone_into(&mut one.r#use);
        }
    }

    /// Changes what is known about the terminal, if this stream still leads there.
    fn change(&self, change: impl FnOnce(&mut One)) {
        let mut all = hold(&self.hands.0.terminals.all);
        if let Some(one) = all
            .get_mut(&self.id)
            .filter(|one| one.stream == self.stream)
        {
            change(one);
        }
    }

    /// Looks at what goes by. Says whether that was the end of it.
    fn heard(&self, piece: &Piece) -> bool {
        let Piece::Note(note) = piece else {
            return false;
        };
        match serde_json::from_value(note.clone()) {
            Ok(Said::Title(title)) => {
                let title = nbk_link::words::tidy(&title);
                self.change(|one| one.title = title);
                false
            }
            Ok(Said::Over { .. } | Said::Taken {}) => true,
            _ => false,
        }
    }

    async fn hold(
        self,
        session: Session,
        theirs: mpsc::Receiver<Piece>,
        ours: mpsc::Sender<std::result::Result<Piece, String>>,
    ) {
        let mut done = self.show(session, theirs, ours).await;
        let until = Instant::now() + GONE;
        while done != Done::Over {
            // The computer may be there again already.
            let Some(session) = self.back(until).await else {
                break;
            };
            self.change(|one| one.r#use.clone_from(&session.id));
            done = self.keep(session).await;
        }
        let mut all = hold(&self.hands.0.terminals.all);
        if all
            .get(&self.id)
            .is_some_and(|one| one.stream == self.stream)
        {
            all.remove(&self.id);
        }
    }

    /// Passes on what both say for as long as somebody looks, and keeps it after
    /// that.
    async fn show(
        &self,
        session: Session,
        mut theirs: mpsc::Receiver<Piece>,
        ours: mpsc::Sender<std::result::Result<Piece, String>>,
    ) -> Done {
        let Session {
            id,
            ready,
            to,
            mut from,
        } = session;
        let there = async {
            while let Some(piece) = theirs.recv().await {
                if matches!(piece, Piece::Bytes(_)) {
                    let now = self.hands.0.now();
                    self.change(|one| one.used = now);
                }
                if to.send(piece).await.is_err() {
                    // The other direction hears why.
                    return std::future::pending().await;
                }
            }
            Done::Left
        };
        let back = async {
            let mut over = false;
            while let Some(piece) = from.recv().await {
                over |= piece.as_ref().is_ok_and(|piece| self.heard(piece));
                let last = piece.is_err();
                if ours.send(piece).await.is_err() && !over {
                    return Done::Left;
                }
                if last {
                    break;
                }
            }
            self.why(over)
        };
        let done = tokio::select! {
            done = there => done,
            done = back => done,
        };
        // Whoever looks hears that it is over, and does not wait for us.
        drop((ours, theirs));
        match done {
            Done::Left => {
                let session = Session {
                    id,
                    ready,
                    to,
                    from,
                };
                self.keep(session).await
            }
            done => done,
        }
    }

    /// Goes on with it while nobody looks.
    async fn keep(&self, session: Session) -> Done {
        let Session { to, mut from, .. } = session;
        self.change(|one| one.looking = false);
        let away = async {
            let away = json!(Tell::Away {});
            let _ = to.send(Piece::Note(away)).await;
            // As long as we have this, the stream is open.
            std::future::pending::<Done>().await
        };
        let back = async {
            let mut over = false;
            while let Some(Ok(piece)) = from.recv().await {
                over |= self.heard(&piece);
            }
            self.why(over)
        };
        tokio::select! {
            done = away => done,
            done = back => done,
        }
    }

    /// Why nothing more comes.
    fn why(&self, over: bool) -> Done {
        let here = self.hands.0.dials.here(&self.node);
        let lost = here.is_none_or(|here| here.link.is_over().is_some());
        match lost && !over {
            true => Done::Lost,
            false => Done::Over,
        }
    }

    /// Waits until the computer is there, and takes the terminal up again. That
    /// looks whether they still may.
    async fn back(&self, until: Instant) -> Option<Session> {
        let dials = &self.hands.0.dials;
        let mut news = dials.listen();
        loop {
            let here = dials.here(&self.node);
            if here.is_some_and(|here| here.link.is_over().is_none()) {
                break;
            }
            match timeout_at(until, news.recv()).await {
                Ok(Ok(_) | Err(RecvError::Lagged(_))) => {}
                Ok(Err(RecvError::Closed)) | Err(_) => return None,
            }
        }
        let again = json!(Ask::Again {
            id: self.id.clone(),
            size: SIZE,
            have: None,
            away: true,
        });
        let node = Target::from(self.node.clone());
        let session = dials.open_to(&self.caller, &node, what::TERMINAL, again);
        session.await.ok()
    }
}
