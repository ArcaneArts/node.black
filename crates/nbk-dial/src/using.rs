//! Using a program: somebody opens a stream to it, and it is passed on for as long
//! as they may.

use crate::here::{Here, who};
use crate::{Dials, Inner, LOOK, Use, hold, not_here};
use nbk_core::{Caller, Error, Level, NodeId, Result, Target, Time};
use nbk_driver::Value;
use nbk_link::words::Open;
use nbk_link::{Error as Line, Piece, Stream};
use nbk_tree::Asker;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval, timeout};

/// How long a program may take to say whether it wants to.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many pieces wait on either side of us. Little, so that whoever is slow is
/// felt at the other end.
const WAITING: usize = 2;
/// Why somebody is cut off who may not do this any more.
const TAKEN: &str = "access was taken away";

/// Something that goes on with a program right now.
pub(crate) struct Going {
    pub id: String,
    pub node: NodeId,
    pub what: String,
    pub who: Asker,
    pub at: Time,
    pub about: Option<String>,
    /// Set once it has to end, with why.
    pub stop: watch::Sender<Option<String>>,
}

/// As long as this is there, somebody uses a program: it is in the list of what
/// goes on, and its end is written down when it is dropped.
pub struct Using {
    dials: Arc<Inner>,
    going: Arc<Going>,
    how: Option<String>,
}

impl Using {
    /// Its ID.
    pub fn id(&self) -> &str {
        &self.going.id
    }

    /// Waits until somebody ends it, and says why.
    pub async fn stopped(&self) -> String {
        let mut stop = self.going.stop.subscribe();
        let why = stop.wait_for(Option::is_some).await;
        why.ok().and_then(|why| why.clone()).unwrap_or_default()
    }

    /// What to write down about its end.
    pub fn because(&mut self, how: impl Into<String>) {
        self.how.get_or_insert(how.into());
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        let it = &self.dials;
        hold(&it.everybody.going).remove(&self.going.id);
        if let Err(e) = it.log.end(&self.going.id, it.now(), self.how.as_deref()) {
            (it.trouble)(&e.to_string());
        }
        it.ring(&self.going.node);
    }
}

/// A stream to a program, for whoever opened it. When this is dropped, it is over.
#[derive(Debug)]
pub struct Session {
    /// Its ID, the same as in the list of what goes on.
    pub id: String,
    /// The first thing the program said, which means that it wants to.
    pub ready: Value,
    /// To the program.
    pub to: mpsc::Sender<Piece>,
    /// From the program. An error is the last thing, and says why it ended.
    pub from: mpsc::Receiver<std::result::Result<Piece, String>>,
}

impl Dials {
    /// Writes down that somebody uses a program. Whoever calls this has looked
    /// whether they may, and goes on looking.
    pub fn using(
        &self,
        who: &Asker,
        node: &NodeId,
        what: &str,
        id: Option<String>,
        about: Option<String>,
    ) -> Result<Using> {
        let it = &self.0;
        let made =
            || nbk_link::Code::new().map(|code| code.shown().replace('-', "").to_lowercase());
        let id = match id {
            Some(id) => id,
            None => made().map_err(|e| Error::broken(e.to_string()))?,
        };
        let going = Arc::new(Going {
            id: id.clone(),
            node: node.clone(),
            what: what.to_owned(),
            who: who.clone(),
            at: it.now(),
            about: about.clone(),
            stop: watch::Sender::new(None),
        });
        // First, so that nothing happens that nobody wrote down.
        it.log.begin(&Use {
            id: id.clone(),
            node: node.clone(),
            what: what.to_owned(),
            who: who.clone(),
            at: going.at,
            ended: None,
            how: None,
            about,
        })?;
        hold(&it.everybody.going).insert(id, going.clone());
        it.ring(node);
        Ok(Using {
            dials: it.clone(),
            going,
            how: None,
        })
    }

    /// Opens a stream to the program of a node, for somebody who has Write there.
    /// Comes back once the program has said that it wants to, or why not.
    pub async fn open_to(
        &self,
        caller: &Caller,
        node: &Target,
        what: &str,
        ask: Value,
    ) -> Result<Session> {
        let passed = self.0.tree.may_use(caller, node).await?;
        let here = self.here(&passed.node);
        let here = here.ok_or_else(|| not_here("this computer"))?;
        let mut using = self.using(&passed.who, &passed.node, what, None, None)?;
        let open = Open {
            what: what.to_owned(),
            who: who(&passed.who),
            ask,
        };
        let begun = begin(&here, &open).await;
        let (ready, stream) = begun.inspect_err(|e| using.because(e.to_string()))?;
        let (to, theirs) = mpsc::channel(WAITING);
        let (ours, from) = mpsc::channel(WAITING);
        let id = using.id().to_owned();
        let passing = Passing {
            dials: self.clone(),
            caller: caller.clone(),
            node: passed.node,
            using,
        };
        tokio::spawn(passing.run(stream, theirs, ours));
        Ok(Session {
            id,
            ready,
            to,
            from,
        })
    }
}

/// Opens a stream, and waits for the first word of the program.
async fn begin(here: &Here, open: &Open) -> Result<(Value, Stream)> {
    let gone = |e: Line| not_here(format!("this computer ({e})"));
    let mut stream = here.link.open(open).await.map_err(gone)?;
    match timeout(PATIENCE, stream.into.next()).await {
        Ok(Ok(Piece::Note(ready))) => Ok((ready, stream)),
        Ok(Err(Line::Stopped(why))) => Err(Error::refused(nbk_link::words::tidy(&why))),
        Ok(Err(e)) => Err(gone(e)),
        Ok(Ok(_)) => Err(Error::refused("the computer gave an answer nobody knows")),
        Err(_) => Err(not_here("this computer")),
    }
}

/// Stands between somebody and a program.
struct Passing {
    dials: Dials,
    caller: Caller,
    node: NodeId,
    using: Using,
}

impl Passing {
    async fn run(
        mut self,
        stream: Stream,
        mut theirs: mpsc::Receiver<Piece>,
        ours: mpsc::Sender<std::result::Result<Piece, String>>,
    ) {
        let Stream { out, mut into } = stream;
        let there = async {
            while let Some(piece) = theirs.recv().await {
                let sent = match &piece {
                    Piece::Bytes(bytes) => out.send(bytes).await,
                    Piece::Note(note) => out.note(note).await,
                    Piece::End => out.end().await,
                };
                if sent.is_err() {
                    // The other direction hears why.
                    return std::future::pending().await;
                }
            }
        };
        let back = async {
            loop {
                match into.next().await {
                    Ok(piece) => {
                        let last = piece == Piece::End;
                        if ours.send(Ok(piece)).await.is_err() || last {
                            return None;
                        }
                    }
                    Err(e) => return Some(e.to_string()),
                }
            }
        };
        let over = tokio::select! {
            // They left.
            () = there => None,
            why = back => why,
            why = self.may_not() => Some(why),
            why = self.using.stopped() => Some(why),
        };
        if let Some(why) = over {
            let why = nbk_link::words::tidy(&why);
            out.because(why.clone());
            self.using.because(why.clone());
            // They may not take anything in any more.
            let _ = timeout(LOOK, ours.send(Err(why))).await;
        }
    }

    /// Waits until they may not do this any more.
    async fn may_not(&self) -> String {
        let mut look = interval(LOOK);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            look.tick().await;
            let level = self.dials.0.tree.level_of(&self.caller, &self.node).await;
            match level {
                Ok(level) if level >= Some(Level::Write) => {}
                Ok(_) => return TAKEN.into(),
                // Whoever cannot be looked up may have lost it.
                Err(e) => return e.to_string(),
            }
        }
    }
}
