//! Streams to the files of computers. One stays open for a moment after it was used,
//! so that going through folders is one use in the log and not a hundred, and nobody
//! waits for a new one each time.

use crate::{Hands, hold};
use nbk_core::{Caller, Error, NodeId, Result, Target, UserId};
use nbk_dial::Session;
use nbk_driver::json;
use nbk_link::Piece;
use nbk_link::files::{Ask, Do, Said, Why};
use nbk_link::words::what;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

/// How long a stream stays open that nobody uses.
const IDLE: Duration = Duration::from_secs(20);
/// How many of them somebody has at once to one computer: for contents, and for
/// everything that is quick. So a few films do not hold up a folder.
const LONG: usize = 6;
const QUICK: usize = 3;

/// Who uses which computer. Never shared with another connection of the same person:
/// one can be cut off, and the other not.
type Key = (NodeId, UserId, Option<String>, Option<UserId>);

#[derive(Default)]
pub(crate) struct Lines(Mutex<HashMap<Key, One>>);

struct One {
    idle: Vec<(Instant, Session)>,
    long: Arc<Semaphore>,
    quick: Arc<Semaphore>,
}

/// One stream, for as long as somebody uses it.
pub(crate) struct Line {
    hands: Hands,
    key: Key,
    session: Session,
    _turn: OwnedSemaphorePermit,
}

/// Why there is no answer.
pub(crate) enum Not {
    /// The other side said no.
    No(Why, String),
    /// The stream is over, and why.
    Over(String),
}

impl Hands {
    /// A stream to the files of a computer. This looks whether they may, and so does
    /// the computer.
    pub(crate) async fn line(&self, caller: &Caller, node: &NodeId, long: bool) -> Result<Line> {
        let key = (
            node.clone(),
            caller.user.clone(),
            caller.connection.clone(),
            caller.really.clone(),
        );
        let turns = {
            let mut lines = hold(&self.0.lines.0);
            let one = lines.entry(key.clone()).or_insert_with(|| One {
                idle: vec![],
                long: Arc::new(Semaphore::new(LONG)),
                quick: Arc::new(Semaphore::new(QUICK)),
            });
            if long {
                one.long.clone()
            } else {
                one.quick.clone()
            }
        };
        let turn = turns.acquire_owned().await;
        let turn = turn.map_err(|_| Error::broken("nobody waits any more"))?;
        let idle = || {
            let mut lines = hold(&self.0.lines.0);
            lines.get_mut(&key)?.idle.pop().map(|(_, session)| session)
        };
        // One that was cut off says so before anything else.
        let alive = std::iter::from_fn(idle).find_map(|mut session| {
            use tokio::sync::mpsc::error::TryRecvError;
            matches!(session.from.try_recv(), Err(TryRecvError::Empty)).then_some(session)
        });
        let session = match alive {
            Some(session) => {
                self.0
                    .dials
                    .tree()
                    .may_use(caller, &node.clone().into())
                    .await?;
                session
            }
            None => {
                let ask = json!(Ask {});
                let node = Target::from(node.clone());
                self.0
                    .dials
                    .open_to(caller, &node, what::FILES, ask)
                    .await?
            }
        };
        Ok(Line {
            hands: self.clone(),
            key,
            session,
            _turn: turn,
        })
    }

    /// Lets go of streams that nobody used for a while.
    fn tidy_lines(&self) {
        let mut lines = hold(&self.0.lines.0);
        lines.retain(|_, one| {
            one.idle.retain(|(since, _)| since.elapsed() < IDLE);
            let free = one.long.available_permits() + one.quick.available_permits();
            !one.idle.is_empty() || free < LONG + QUICK
        });
    }
}

impl Line {
    pub(crate) async fn ask(&self, what: &Do) -> std::result::Result<(), Not> {
        self.send(Piece::Note(json!(what))).await
    }

    pub(crate) async fn send(&self, piece: Piece) -> std::result::Result<(), Not> {
        let sent = self.session.to.send(piece).await;
        sent.map_err(|_| Not::Over(String::new()))
    }

    /// What comes next. A no is an error.
    pub(crate) async fn next(&mut self) -> std::result::Result<Piece, Not> {
        match self.session.from.recv().await {
            Some(Ok(piece)) => Ok(piece),
            Some(Err(why)) => Err(Not::Over(why)),
            None => Err(Not::Over(String::new())),
        }
    }

    pub(crate) async fn said(&mut self) -> std::result::Result<Said, Not> {
        let Piece::Note(note) = self.next().await? else {
            return Err(odd());
        };
        match serde_json::from_value(note).map_err(|_| odd())? {
            Said::No { why, text } => Err(Not::No(why, nbk_link::words::tidy(&text))),
            said => Ok(said),
        }
    }

    /// Nothing more comes, so somebody else can have it. Without this it is closed.
    pub(crate) fn done(self) {
        let Self {
            hands,
            key,
            session,
            ..
        } = self;
        if let Some(one) = hold(&hands.0.lines.0).get_mut(&key) {
            one.idle.push((Instant::now(), session));
        }
        let hands = hands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(IDLE + Duration::from_millis(100)).await;
            hands.tidy_lines();
        });
    }
}

fn odd() -> Not {
    Not::Over("the computer gave an answer nobody knows".into())
}

impl Not {
    /// The same for whoever asked. `at` is the path it was about.
    pub(crate) fn told(self, at: &str) -> Error {
        let name = || at.rsplit('/').next().unwrap_or_default().to_owned();
        match self {
            Self::No(Why::Missing, _) => Error::not_found(name()),
            Self::No(Why::Taken, _) => Error::Taken { name: name() },
            Self::No(Why::Changed, _) => Error::Conflict {
                what: name(),
                current: None,
            },
            Self::No(Why::Full, _) => Error::Full {
                what: "this computer".into(),
            },
            Self::No(Why::Closed | Why::Other, text) => Error::refused(text),
            Self::Over(why) if why.is_empty() => Error::Unavailable {
                what: "this computer".into(),
            },
            Self::Over(why) => Error::refused(why),
        }
    }
}
