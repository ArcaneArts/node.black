//! Nodes that sync in their own way: a real folder, requests in a protocol of
//! their own, and bringing the records in line with the folder afterwards.

use crate::drivers::{Known, Work};
use crate::find::Found;
use crate::people::Me;
use crate::{Inner, Tree, hold, ids, stored};
use nbk_core::{Caller, Error, Hidden, Level, NodeId, Result, Target};
use nbk_driver::secret::stand_in;
use nbk_driver::{Answer, Ask, Outcome, Query, Stream, SyncWay, Undo};
use nbk_store::{Base, By, Save, Secret, To};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::io::{AsyncRead, ReadBuf};

/// How long a driver may work on a folder. A large one takes a while.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long the end of an answer waits for the records to be in line. After
/// that they get there without anybody waiting.
const LAST_WORD: Duration = Duration::from_secs(10);
/// When to look again after a driver took too long. It may still be at work.
const LATER: [Duration; 2] = [Duration::from_secs(20), Duration::from_secs(10 * 60)];
/// How often to look again when something was saved in the meantime.
const TRIES: usize = 20;

/// Something typed in a field that holds a secret, on its way to storage.
pub(crate) type Typed = (String, Hidden);

/// What it takes to answer one request.
struct Asked {
    tree: Tree,
    driver: std::sync::Arc<dyn nbk_driver::Driver>,
    cx: nbk_driver::Cx,
    ask: Ask,
    /// Who asked and where, if something may have changed afterwards.
    settle: Option<(NodeId, Caller)>,
}

impl Tree {
    /// Passes on a request in a protocol of the node's own.
    pub(crate) async fn pass_on(&self, caller: &Caller, node: &Target, ask: Ask) -> Result<Answer> {
        let (tree, caller, node) = (self.clone(), caller.clone(), node.clone());
        let asked = self
            .wait(move |inner, _| inner.may_ask(tree, caller, &node, ask))
            .await?;
        let Asked {
            tree,
            driver,
            cx,
            ask,
            settle,
        } = asked;
        let settle = settle.map(|(node, caller)| Settle {
            tree,
            node,
            caller,
            started: false,
        });
        // On its own, so that a panic is an error of this request, and so that it
        // comes to an end if whoever asked goes away. It may take as long as they
        // have a connection.
        let answer = tokio::spawn(async move {
            // If this goes wrong, `settle` is dropped here, and that settles too.
            let settle = settle;
            let mut answer = driver.answer(&cx, ask).await?;
            answer.body.from = Box::new(Settling {
                from: answer.body.from,
                settle,
                settled: None,
            });
            Ok(answer)
        });
        match answer.await {
            Ok(answer) => answer,
            Err(e) => Err(Error::broken(format!("the driver panicked: {e}"))),
        }
    }
}

/// Settles a node after a request, once, and however the request ends. A driver
/// that fails, or whose answer nobody reads, may have changed something all the
/// same.
struct Settle {
    tree: Tree,
    node: NodeId,
    caller: Caller,
    started: bool,
}

impl Settle {
    /// Settles now, on a thread that may wait.
    fn start(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        if std::mem::replace(&mut self.started, true) {
            return None;
        }
        let (tree, node) = (self.tree.0.clone(), self.node.clone());
        let caller = self.caller.clone();
        let settle = move || {
            // They pushed while they could. What came of it is theirs, even if
            // they were turned off a moment later.
            let me = tree.me(&caller).ok();
            if let Err(e) = tree.settle(&node, me.as_ref()) {
                (tree.trouble)(&format!("node {node} could not be settled: {e}"));
            }
        };
        // Without a runtime the program is ending, and it settles at the start.
        let runtime = tokio::runtime::Handle::try_current().ok()?;
        Some(runtime.spawn_blocking(settle))
    }
}

impl Drop for Settle {
    fn drop(&mut self) {
        self.start();
    }
}

/// The bytes of an answer, and what happens after them. Their end is only given
/// once the records are in line, so that whoever pushed something finds it there.
struct Settling {
    from: Stream,
    /// Until it was done.
    settle: Option<Settle>,
    /// While it is being done.
    settled: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
}

impl AsyncRead for Settling {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        if this.settled.is_none() {
            let (room, before) = (into.remaining(), into.filled().len());
            ready!(Pin::new(&mut this.from).poll_read(cx, into))?;
            let over = room > 0 && into.filled().len() == before;
            let Some(mut settle) = this.settle.take_if(|_| over) else {
                return Poll::Ready(Ok(()));
            };
            let settling = settle.start();
            this.settled = Some(Box::pin(async move {
                if let Some(settling) = settling {
                    let _ = tokio::time::timeout(LAST_WORD, settling).await;
                }
            }));
        }
        if let Some(settled) = &mut this.settled {
            ready!(settled.as_mut().poll(cx));
        }
        // From now on this is the end, however often somebody asks.
        this.settled = Some(Box::pin(std::future::ready(())));
        Poll::Ready(Ok(()))
    }
}

impl Inner {
    /// Checks a request before the driver gets it.
    fn may_ask(&self, tree: Tree, caller: Caller, node: &Target, ask: Ask) -> Result<Asked> {
        let me = self.me(&caller)?;
        let no = |needs| Error::NoAccess { needs };
        let at = match self.find(&me, node, true) {
            // An ID that is not there gets the same answer as one they cannot
            // open. Otherwise anybody could try which ones exist.
            Err(Error::NotFound { .. }) if matches!(node, Target::Ref(_)) => {
                return Err(no(Level::Read));
            }
            found => found?,
        };
        let level = at.level.ok_or(no(Level::Read))?;
        at.whole()?;
        let known = self.drivers.get(&at.entry.kind)?;
        let needs = catch_unwind(AssertUnwindSafe(|| known.driver.answers(&ask)));
        let panicked = |_| Error::broken(format!("{} panicked", known.kind.name));
        let missing = || Error::not_found(ask.path.clone());
        let needs = needs.map_err(panicked)?.ok_or_else(missing)?;
        if level < needs {
            return Err(no(needs));
        }
        if let Some(thrown) = at.place.in_trash() {
            return Err(Error::refused(format!("{} is in the trash", thrown.name)));
        }
        if needs >= Level::Write {
            // How much will arrive is not known, but whether it is full already.
            self.has_room(&at.place, 1)?;
        }
        self.storage.opened(nbk_store::Opened {
            node: at.entry.id.clone(),
            item: None,
            by: me.by(None),
        });
        Ok(Asked {
            tree,
            driver: known.driver.clone(),
            cx: self.cx(&me, &at)?,
            ask,
            settle: (needs >= Level::Write).then(|| (at.place.id.clone(), caller)),
        })
    }

    /// Whether a node has a folder of its own, so that actions, runners and
    /// settling take turns on it.
    pub fn is_own(&self, kind: &str) -> bool {
        let known = self.drivers.find(kind);
        known.is_some_and(|known| known.kind.sync == SyncWay::Own)
    }

    /// Brings the records of a node in line with its folder. `me` is whoever may
    /// have changed something in there.
    pub fn settle(&self, node: &NodeId, me: Option<&Me>) -> Result<()> {
        let busy = || Error::Unavailable {
            what: "a node that is busy".into(),
        };
        let _turn = self.turn_for(node, PATIENCE).ok_or_else(busy)?;
        self.settle_now(node, me)
    }

    /// The same for whoever has the turn already.
    pub fn settle_now(&self, node: &NodeId, me: Option<&Me>) -> Result<()> {
        for tries in 0.. {
            let (place, entry) = self.place(node)?;
            let known = self.drivers.get(&entry.kind)?;
            let base = self.storage.records(node.as_str(), &Query::of("", 0));
            let base = base.map_err(|e| self.wrong(e))?.rev;
            let eyes = self.host(&entry.id, known, me, false);
            let new = nbk_driver::Node {
                id: entry.id.clone(),
                kind: entry.kind.clone(),
                name: entry.name.clone(),
            };
            let caller = match me {
                // Their level was checked when they did it.
                Some(me) => self.driver_caller(me, Level::Write),
                None => nbk_driver::Caller::nobody(),
            };
            let cx = nbk_driver::Cx::new(new, caller, (self.clock)(), eyes.clone());
            let work = Work::new();
            let outcome = work.ask(PATIENCE, &known.kind.name, known.driver.settle(&cx))?;
            self.measure(node)?;
            if outcome == Outcome::default() {
                return Ok(());
            }
            let kind = self.kind_of(&place, &entry)?;
            let from = crate::acting::From::Folder;
            let vetted = self.vet(&cx, &eyes, known, &kind, outcome, from, &work)?;
            let doer = me.filter(|me| !me.ai).map(Me::id);
            let notices = &vetted.notices;
            let tell = self.tells(doer, &place, &cx.node, known, &kind, notices, &work)?;
            let told: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
            let saved = self.storage.save(Save {
                node: node.to_string(),
                kind: vetted.kind,
                by: me.map_or_else(|| self.nobody(), |me| me.by(None)),
                base: Base::Whole(base),
                runner: None,
                woken: None,
                outcome: vetted.outcome,
                blobs: eyes.held(),
                tell,
                only_for: None,
                // The driver knows how to put the folder back.
                undo: Undo::Driver,
            });
            match saved {
                Ok(_) => {
                    self.tell();
                    self.live.told(told);
                    return Ok(());
                }
                Err(e) if Self::is_stale(&e) && tries < TRIES => {}
                Err(e) => return Err(self.wrong(e)),
            }
        }
        Ok(())
    }

    /// How long the driver of a kind may take. Nobody can stop what a driver
    /// started in a folder, so it gets the time to finish.
    pub fn patience_with(&self, known: &Known) -> Duration {
        match known.kind.sync {
            SyncWay::Own => self.patience.max(PATIENCE),
            _ => self.patience,
        }
    }

    /// Something went wrong after the driver was at its folder, and nobody knows
    /// how far it came. For whoever has the turn.
    pub fn after_trouble(&self, me: &Me, node: &NodeId, e: &Error) {
        self.settle_quietly(node, Some(me));
        if !matches!(e, Error::Unavailable { .. }) {
            return;
        }
        // It was given up on, and may still be at work.
        let tree = self.arc();
        let node = node.clone();
        tokio::runtime::Handle::current().spawn(async move {
            for later in LATER {
                tokio::time::sleep(later).await;
                let (tree, node) = (tree.clone(), node.clone());
                let settle = move || {
                    if let Err(e) = tree.settle(&node, None) {
                        (tree.trouble)(&format!("node {node} could not be settled: {e}"));
                    }
                };
                let _ = tokio::task::spawn_blocking(settle).await;
            }
        });
    }

    /// Settles where another error matters more.
    pub fn settle_quietly(&self, node: &NodeId, me: Option<&Me>) {
        if let Err(e) = self.settle_now(node, me) {
            (self.trouble)(&format!("node {node} could not be settled: {e}"));
        }
    }

    /// Counts a folder after something was saved. That it was saved matters more
    /// than the number.
    pub fn measure_quietly(&self, node: &NodeId) {
        if let Err(e) = self.measure(node) {
            (self.trouble)(&format!(
                "the folder of node {node} could not be measured: {e}"
            ));
        }
    }

    /// Counts what is in the folder of a node.
    pub fn measure(&self, node: &NodeId) -> Result<()> {
        let measured = self.storage.measure(node.as_str());
        measured.map(drop).map_err(|e| self.wrong(e))
    }

    /// Settles every node that has a folder. The program may have ended between
    /// a change in a folder and saying so.
    pub fn settle_all(&self) -> Result<()> {
        let kinds = self.drivers.of_way(SyncWay::Own);
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let mut after: Option<(String, String)> = None;
        loop {
            let from = after
                .as_ref()
                .map(|(kind, id)| (kind.as_str(), id.as_str()));
            let page = self.storage.of_kinds(&kinds, from, 100);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(());
            };
            after = Some((last.kind.clone(), last.id.clone()));
            for entry in &page {
                // One that cannot be settled must not keep the others waiting.
                let settled = stored::id(&entry.id).and_then(|id| self.settle(&id, None));
                if let Err(e) = settled {
                    (self.trouble)(&format!("node {} could not be settled: {e}", entry.id));
                }
            }
        }
    }
}

/// Secrets. A driver only ever gets a text that stands for one.
impl Inner {
    /// What makes the stand-ins of this organization impossible to guess.
    fn salt(&self) -> Result<String> {
        let mut salt = hold(&self.salt);
        if let Some(salt) = &*salt {
            return Ok(salt.clone());
        }
        let kept = self.storage.kept("salt", "secrets");
        let kept = kept.map_err(|e| self.wrong(e))?;
        let known = kept.and_then(|kept| kept.value.as_str().map(str::to_owned));
        let new = match known {
            Some(known) => known,
            None => {
                let new = ids::key("s")?;
                self.keep("salt", "secrets".into(), None, Some(new.as_str().into()))?;
                new
            }
        };
        *salt = Some(new.clone());
        Ok(new)
    }

    /// The text that stands for a secret of one node, and nowhere else.
    pub fn stand_in(&self, node: &str, name: &str) -> Result<String> {
        let salt = ids::hash(&format!("{}/{node}", self.salt()?));
        Ok(stand_in(name, &salt[..32]))
    }

    /// Keeps the secrets that came with something that has worked.
    pub fn keep_secrets(&self, by: &By, node: &NodeId, typed: Vec<Typed>) -> Result<()> {
        // The request belongs to what they came with.
        let by = By {
            request: None,
            ..by.clone()
        };
        for (name, secret) in typed {
            self.set_secret(&by, node, name, Some(&secret))?;
        }
        Ok(())
    }

    pub fn set_secret(
        &self,
        by: &By,
        node: &NodeId,
        name: String,
        secret: Option<&Hidden>,
    ) -> Result<()> {
        for _ in 0..TRIES {
            let (place, entry) = self.place(node)?;
            let secret = secret.map(|secret| Secret::new(secret.reveal()));
            let to = To::Secret {
                name: name.clone(),
                secret,
            };
            match self.edit(&place, by, entry.rev, to) {
                Err(Error::Conflict { .. }) => {}
                done => return done.map(drop),
            }
        }
        Err(Error::Unavailable {
            what: "a node that is busy".into(),
        })
    }

    /// Keeps a secret somebody typed for a node.
    pub fn type_secret(&self, by: &By, at: &Found, ask: &nbk_core::op::SetSecret) -> Result<()> {
        at.whole()?;
        let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if ask.name.is_empty() || ask.name.len() > 64 || !ask.name.chars().all(fine) {
            let why = "is the ID of a field: lowercase letters, digits and underscores";
            return Err(Error::bad_input("name", why));
        }
        self.set_secret(by, &at.place.id, ask.name.clone(), ask.secret.as_ref())
    }
}
