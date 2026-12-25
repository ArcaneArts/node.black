//! Nodes that sync in their own way: a real folder, requests in a protocol of
//! their own, and bringing the records in line with the folder afterwards.

use crate::drivers::Work;
use crate::find::Found;
use crate::people::Me;
use crate::{Inner, Tree, hold, ids, stored};
use nbk_core::{Caller, Error, Hidden, Level, NodeId, Result, Target};
use nbk_driver::secret::stand_in;
use nbk_driver::{Answer, Ask, Outcome, Query, Stream, SyncWay, Undo};
use nbk_store::{Base, By, Save, Secret, To};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, ReadBuf};

/// How long a driver may look at a folder. A large one takes a while.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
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
        let settle = settle.map(|(node, caller)| Settle { tree, node, caller });
        // On its own, so that a panic is an error of this request. It may take
        // as long as whoever asked has a connection.
        let answer = tokio::spawn(async move { driver.answer(&cx, ask).await });
        let mut answer = match answer.await {
            Ok(answer) => answer?,
            Err(e) => return Err(Error::broken(format!("the driver panicked: {e}"))),
        };
        // It settles once all of the answer is sent, or whoever asked is gone.
        let from = answer.body.from;
        answer.body.from = Box::new(Settling {
            from,
            _settle: settle,
        });
        Ok(answer)
    }
}

/// Settles a node when it is dropped, also if that is because of an error.
struct Settle {
    tree: Tree,
    node: NodeId,
    caller: Caller,
}

impl Drop for Settle {
    fn drop(&mut self) {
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
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn_blocking(settle);
        }
    }
}

/// The bytes of an answer, and what happens after them.
struct Settling {
    from: Stream,
    _settle: Option<Settle>,
}

impl AsyncRead for Settling {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.from).poll_read(cx, into)
    }
}

impl Inner {
    /// Checks a request before the driver gets it.
    fn may_ask(&self, tree: Tree, caller: Caller, node: &Target, ask: Ask) -> Result<Asked> {
        let me = self.me(&caller)?;
        let at = self.find(&me, node, true)?;
        let no = |needs| Error::NoAccess { needs };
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
                // The folder has it, and the records only say so.
                undo: Undo::Never,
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
