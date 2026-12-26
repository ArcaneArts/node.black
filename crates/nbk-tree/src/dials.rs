//! Nodes that are programs somewhere else, for whoever holds the connections to
//! them.
//!
//! Which program stands for a node is a key, and never a name. It is kept next to
//! the tree and not in the node, so nobody can write it: not with an action, not
//! from a device, not by undoing something.
//!
//! Everything about who may do what is decided here, the same as for any other
//! operation. Whoever holds the connections asks again while something goes on,
//! because access can be taken away in the middle.

use crate::live::Bell;
use crate::own::New;
use crate::people::Me;
use crate::runs::Told;
use crate::{Inner, TOP, Tree, stored};
use nbk_core::{Caller, Error, Hidden, Level, NodeId, Op, Result, Target, UserId, Who};
use nbk_driver::DialNews;
use nbk_store::{By, Keep};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the keys are kept under.
const KEYS: &str = "dial";

/// A node that a program somewhere else stands for, or could.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialer {
    /// The node.
    pub node: NodeId,
    /// Its name.
    pub name: String,
    /// What the organization is called.
    pub organization: String,
    /// The key of the program, if one has joined.
    pub key: Option<String>,
    /// Whether it is in the trash, where nobody uses it.
    pub in_trash: bool,
}

/// Somebody who asked for something, to look at again later. What they may do is
/// never remembered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asker {
    /// The user whose access counts.
    pub user: UserId,
    /// The connection they came through, if that one may do less than they may, or
    /// is an AI or a script.
    #[serde(default)]
    pub through: Option<String>,
    /// How to find them again, if that is something else. For a person it is what
    /// they sign in with, so that it ends when they leave the avatar.
    #[serde(default)]
    pub way: Option<String>,
    /// Who it really was, if someone acted as that user.
    #[serde(default)]
    pub really: Option<UserId>,
    /// The name of their folder, when they asked.
    pub handle: String,
    /// What people called them then.
    pub name: String,
    /// Which person signed in to that avatar then, for a program that was told to
    /// trust them: letters that say nothing else, and none if nobody did.
    #[serde(default)]
    pub person: Option<String>,
}

/// What an operation is about, once it is certain that the caller may do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    /// Who asked.
    pub who: Asker,
    /// The node.
    pub node: NodeId,
    /// What they may do there.
    pub level: Level,
}

impl Asker {
    fn new(me: &Me) -> Self {
        let by = me.by(None);
        Self {
            user: me.id().clone(),
            through: by.through,
            way: by.way,
            really: me.really.clone(),
            handle: me.person.handle.clone(),
            name: me.person.account.name.clone(),
            person: Some(me.person.mark()),
        }
    }

    /// Somebody the core looks up again at every call, as whoever asked.
    pub fn caller(&self) -> Caller {
        Caller {
            user: self.user.clone(),
            connection: self.way.clone().or_else(|| self.through.clone()),
            // That is in there as well.
            really: None,
            zone: None,
            proved: None,
        }
    }

    fn by(&self) -> By {
        By {
            user: Some(self.user.to_string()),
            through: self.through.clone(),
            really: self.really.as_ref().map(NodeId::to_string),
            ..By::default()
        }
    }
}

impl Inner {
    fn dialer(&self, node: &NodeId) -> Result<Dialer> {
        let (place, entry) = self.place(node)?;
        let known = self.drivers.get(&entry.kind)?;
        if known.kind.dials.is_none() {
            let why = format!("nothing dials in to a {}", known.kind.name);
            return Err(Error::unsupported(why));
        }
        let kept = self.storage.kept_by(KEYS, Some(node.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?;
        Ok(Dialer {
            node: node.clone(),
            name: entry.name,
            organization: self.top()?.name.clone(),
            key: kept.into_iter().next().map(|kept| kept.key),
            in_trash: place.in_trash().is_some(),
        })
    }

    fn set_dialer(&self, node: &NodeId, key: Option<&str>) -> Result<()> {
        let old = self.storage.kept_by(KEYS, Some(node.as_str()));
        let old = old.map_err(|e| self.wrong(e))?;
        let forget = old.into_iter().map(|old| Keep {
            kind: KEYS.into(),
            key: old.key,
            owner: None,
            value: None,
        });
        let new = key.map(|key| Keep {
            kind: KEYS.into(),
            key: key.to_owned(),
            owner: Some(node.to_string()),
            value: Some(json!({ "at": (self.clock)() })),
        });
        let all = forget.chain(new).collect();
        self.storage.keep(all).map_err(|e| self.wrong(e))
    }

    /// A key of the server's own, made the first time it is needed.
    fn own_key(&self, name: &str, make: impl FnOnce() -> String) -> Result<Hidden> {
        // Whoever sets a secret of a node by hand can only use small letters,
        // digits and underscores in its name.
        let name = format!("own-{name}");
        if let Some(known) = self.owned(TOP, &name)?.secret {
            return Ok(known);
        }
        let by = By {
            at: (self.clock)(),
            ..By::default()
        };
        let new = New::Typed(Hidden::new(make()), None);
        self.set_secret(&by, &stored::id(TOP)?, &name, &new)?;
        let made = self.owned(TOP, &name)?.secret;
        made.ok_or_else(|| Error::broken("a key was made and is not there"))
    }

    /// What somebody may do at a node now. Nothing if it is in the trash, or they
    /// are signed out.
    fn level_now(&self, me: Result<Me>, node: &NodeId) -> Result<Option<Level>> {
        let me = match me {
            Ok(me) => me,
            Err(Error::SignedOut | Error::CutOff) => return Ok(None),
            Err(e) => return Err(e),
        };
        match self.place(node) {
            Ok((place, _)) if place.in_trash().is_some() => Ok(None),
            Ok((place, _)) => Ok(me.level(&place)),
            Err(Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Something in a node that a program stands for, such as a file on a computer. The
/// tree does not know what is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    /// Who asked.
    pub who: Asker,
    /// The node.
    pub node: NodeId,
    /// The path in it, or an empty one for all of it.
    pub path: String,
    /// What they may do there.
    pub level: Level,
}

/// For whoever holds the connections to programs somewhere else. None of these
/// asks who is calling, apart from [`pass`](Tree::pass), so nothing of them may
/// reach a door as it is.
impl Tree {
    /// Checks an operation the way the tree checks its own: who is calling, what
    /// they need for it, and the node it is about.
    pub async fn pass(&self, caller: &Caller, op: &Op) -> Result<Passed> {
        let (caller, op) = (caller.clone(), op.clone());
        self.wait(move |tree, _| {
            let me = tree.me(&caller)?;
            let at = tree.gate(&me, &op);
            let at = at.inspect_err(|e| tree.refused(&me, &op, e))?;
            let at = at.ok_or_else(|| Error::broken("an operation about nothing"))?;
            at.whole()?;
            Ok(Passed {
                who: Asker::new(&me),
                node: at.place.id.clone(),
                level: at.level.unwrap_or(Level::Read),
            })
        })
        .await
    }

    /// Checks that somebody may use the program of a node, which takes Write.
    pub async fn may_use(&self, caller: &Caller, node: &Target) -> Result<Passed> {
        // It asks for the same, and is about the node as well.
        let op = nbk_core::op::EndUse {
            r#ref: node.clone(),
            id: String::new(),
        };
        self.pass(caller, &op.into()).await
    }

    /// What a caller may do at a node by now.
    pub async fn level_of(&self, caller: &Caller, node: &NodeId) -> Result<Option<Level>> {
        let (caller, node) = (caller.clone(), node.clone());
        self.wait(move |tree, _| tree.level_now(tree.me(&caller), &node))
            .await
    }

    /// The same for somebody who asked earlier and may be gone since.
    pub async fn level_of_asker(&self, who: &Asker, node: &NodeId) -> Result<Option<Level>> {
        let (who, node) = (who.clone(), node.clone());
        self.wait(move |tree, _| tree.level_now(tree.me(&who.caller()), &node))
            .await
    }

    /// How people are shown who that is.
    pub async fn who_is(&self, who: &Asker) -> Result<Who> {
        let who = who.clone();
        self.wait(move |tree, _| Ok(tree.who(&who.by()))).await
    }

    /// A node that a program can stand for. An error for every other kind.
    pub async fn dialer(&self, node: &NodeId) -> Result<Dialer> {
        let node = node.clone();
        self.wait(move |tree, _| tree.dialer(&node)).await
    }

    /// The node that the program with this key stands for.
    pub async fn dialer_with(&self, key: &str) -> Result<Option<Dialer>> {
        let key = key.to_owned();
        self.wait(move |tree, _| {
            let kept = tree.storage.kept(KEYS, &key).map_err(|e| tree.wrong(e))?;
            let Some(node) = kept.and_then(|kept| kept.owner) else {
                return Ok(None);
            };
            match tree.dialer(&stored::id(&node)?) {
                Ok(dialer) => Ok(Some(dialer)),
                Err(Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e),
            }
        })
        .await
    }

    /// Lets the program with this key stand for a node, and no other. Or nobody.
    pub async fn set_dialer(&self, node: &NodeId, key: Option<&str>) -> Result<()> {
        let (node, key) = (node.clone(), key.map(str::to_owned));
        self.wait(move |tree, _| tree.set_dialer(&node, key.as_deref()))
            .await
    }

    /// Every node a program can stand for that a caller can open, by its path.
    pub async fn dialers(&self, caller: &Caller) -> Result<Vec<NodeId>> {
        let caller = caller.clone();
        self.wait(move |tree, _| {
            let me = tree.me(&caller)?;
            let kinds = tree.drivers.that_dial();
            let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
            let mut out = Vec::new();
            let mut after: Option<(String, String)> = None;
            while !kinds.is_empty() {
                let from = after.as_ref().map(|(kind, id)| (&**kind, &**id));
                let page = tree.storage.of_kinds(&kinds, from, 500);
                let page = page.map_err(|e| tree.wrong(e))?;
                let Some(last) = page.last() else { break };
                after = Some((last.kind.clone(), last.id.clone()));
                for entry in &page {
                    let (place, _) = match tree.place(&stored::id(&entry.id)?) {
                        Ok(found) => found,
                        Err(Error::NotFound { .. }) => continue,
                        Err(e) => return Err(e),
                    };
                    if place.in_trash().is_none() && me.sees(&place) {
                        out.push(place.id.clone());
                    }
                }
            }
            Ok(out)
        })
        .await
    }

    /// A key that belongs to the whole organization and that nobody ever sees. It
    /// is made the first time, and is in the backups.
    pub async fn own_key(
        &self,
        name: &'static str,
        make: impl FnOnce() -> String + Send + 'static,
    ) -> Result<Hidden> {
        self.wait(move |tree, _| tree.own_key(name, make)).await
    }

    /// Passes on what a program said, or what somebody does with it, to the driver
    /// of its node.
    pub async fn dial_news(&self, node: &NodeId, news: &DialNews) -> Result<()> {
        let written = serde_json::to_value(news);
        let news =
            written.map_err(|e| Error::broken(format!("news that cannot be written: {e}")))?;
        let node = node.clone();
        self.wait(move |tree, _| {
            let (_, entry) = tree.place(&node)?;
            let known = tree.drivers.get(&entry.kind)?;
            let dials = known.kind.dials.as_ref();
            let dials = dials.ok_or_else(|| Error::unsupported("news"))?;
            tree.tell_runner(Told {
                user: None,
                files: vec![],
                node: node.to_string(),
                runner: dials.news.clone(),
                it: news,
            })
        })
        .await
    }

    /// Where something leads that is in a node which a program stands for. `None` for
    /// everything else, also for what is not there or closed: the tree itself says
    /// that best.
    pub async fn inside(&self, caller: &Caller, at: &Target) -> Result<Option<Inside>> {
        let (caller, at) = (caller.clone(), at.clone());
        self.wait(move |tree, _| {
            let Ok(me) = tree.me(&caller) else {
                return Ok(None);
            };
            let Ok(found) = tree.find(&me, &at, true) else {
                return Ok(None);
            };
            let known = tree.drivers.find(&found.entry.kind);
            let dials = known.is_some_and(|known| known.kind.dials.is_some());
            let (Some(level), true) = (found.level, dials) else {
                return Ok(None);
            };
            let path = match &found.part {
                None => String::new(),
                Some(nbk_core::Part::Path(path)) => path.clone(),
                Some(nbk_core::Part::Record { .. }) => return Ok(None),
            };
            if found.place.in_trash().is_some() {
                return Ok(None);
            }
            // Read shows the node. What the program gives takes Write.
            if !path.is_empty() && level < Level::Write {
                let needs = Level::Write;
                return Err(Error::NoAccess { needs });
            }
            Ok(Some(Inside {
                who: Asker::new(&me),
                node: found.place.id.clone(),
                path,
                level,
            }))
        })
        .await
    }

    /// What a program says is in its node, the way anything else in the tree is shown.
    pub async fn show_things(
        &self,
        caller: &Caller,
        node: &NodeId,
        things: Vec<nbk_driver::Thing>,
    ) -> Result<Vec<nbk_core::Entry>> {
        let (caller, at) = (caller.clone(), Target::from(node.clone()));
        self.wait(move |tree, _| {
            let me = tree.me(&caller)?;
            let found = tree.find_open(&me, &at, false)?;
            let things = things.into_iter();
            Ok(things.map(|one| tree.thing(&me, &found, one)).collect())
        })
        .await
    }

    /// Tells whoever watches that something about the program of a node is
    /// different now.
    pub fn ring_program(&self, node: &NodeId) {
        self.0.live.ring(Bell::Program(node.clone()));
    }
}
