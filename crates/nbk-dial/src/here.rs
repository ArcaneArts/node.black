//! The programs that are connected right now: how they come in, what they say
//! about themselves, and when they are gone.

use crate::using::Going;
use crate::{Dials, Inner, hold};
use nbk_core::{Error, Level, NodeId, Result, Time};
use nbk_driver::{DialNews, Fields, Value, json};
use nbk_link::shake::Joining;
use nbk_link::words::{Hello, Told, Who, tidy};
use nbk_link::{Coming, Heard, Link, Pipe, Shaken, Side, shake};
use nbk_tree::{Asker, Dialer};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

/// How long a program may take to say what it is.
const PATIENCE: Duration = Duration::from_secs(15);
/// How often to look whether its node is still there, and it still stands for it.
const LOOK: Duration = Duration::from_secs(3);
/// How long the last word gets to arrive.
const LAST_WORD: Duration = Duration::from_secs(5);
/// How often to try to tell a driver something, and how long to wait in between.
const TRIES: u32 = 8;
const PAUSE: Duration = Duration::from_millis(100);

/// A program that is connected.
#[derive(Debug)]
pub struct Here {
    /// The node it stands for.
    pub node: NodeId,
    /// The connection.
    pub link: Link,
    /// Since when.
    pub since: Time,
    hello: Mutex<Hello>,
    /// Goes up whenever it says something new about itself.
    said: std::sync::atomic::AtomicU64,
    done: Mutex<std::collections::HashSet<String>>,
}

impl Here {
    /// Something that is only the same as long as this is the same connection, and
    /// the program has said nothing new about itself.
    pub fn mark(&self) -> String {
        let said = self.said.load(std::sync::atomic::Ordering::Relaxed);
        format!("{}-{said}", self.link.id())
    }

    /// Whether this is the first time that somebody asks about something in this
    /// connection. For what is to be done once.
    pub fn once(&self, what: &str) -> bool {
        hold(&self.done).insert(what.to_owned())
    }

    /// What it last said about itself.
    pub fn hello(&self) -> Hello {
        hold(&self.hello).clone()
    }
}

/// What happens with programs.
#[derive(Debug, Clone)]
pub enum News {
    /// One came. It has said what it is.
    Came(Arc<Here>),
    /// One said something new about itself.
    Said(Arc<Here>),
    /// One is gone. Another one may stand for the same node by now.
    Gone(Arc<Here>),
}

/// When a program was last heard of, and why it went.
#[derive(Clone)]
pub(crate) struct Last {
    pub at: Time,
    pub why: String,
}

#[derive(Default)]
pub(crate) struct Everybody {
    pub here: Mutex<HashMap<NodeId, Arc<Here>>>,
    pub last: Mutex<HashMap<NodeId, Last>>,
    pub going: Mutex<HashMap<String, Arc<Going>>>,
}

/// How the other side is told who somebody is.
pub fn who(asker: &Asker) -> Who {
    Who {
        id: asker.user.to_string(),
        handle: asker.handle.clone(),
        name: tidy(&asker.name),
        person: asker.person.clone(),
    }
}

impl Dials {
    /// Somebody dialed in. Finds out who it is, and stays with them until they are
    /// gone. `known` is called once it is certain that they belong here.
    pub async fn came(&self, pipe: Pipe, known: impl FnOnce() + Send) {
        let key = match self.0.key().await {
            Ok(key) => key,
            Err(e) => return (self.0.trouble)(&format!("no program can dial in: {e}")),
        };
        // Whoever cannot show who they are is nobody we need to hear about.
        match shake::answer(pipe, key).await {
            Ok(Coming::Join(joining)) => self.joins(joining, known).await,
            Ok(Coming::Back(shaken)) => self.comes_back(shaken, known).await,
            Err(_) => {}
        }
    }

    async fn joins(&self, joining: Joining, known: impl FnOnce()) {
        let it = &self.0;
        let name = joining.code.clone();
        let Some(shared) = it.codes.shared(&name, it.now()) else {
            return joining.refuse().await;
        };
        let Ok(key) = it.key().await else { return };
        let Ok(shaken) = joining.let_in(key, &shared).await else {
            return;
        };
        let (public, short) = (shaken.them.to_string(), shaken.them.short());
        let (link, heard) = nbk_link::link::start(shaken, Side::Server, 0);
        // Only now that they showed they know all of it, and only for one of them.
        let Some(waiting) = it.codes.take(&name, it.now()) else {
            return leave(&link, "this code was used a moment ago").await;
        };
        let (node, by) = (waiting.node, waiting.by);
        match it.tree.level_of_asker(&by, &node).await {
            Ok(level) if level >= Some(Level::Write) => {}
            Ok(_) => return leave(&link, "whoever made this code has no access any more").await,
            Err(e) => return it.failed(&link, &e).await,
        }
        // The first thing it says, so we do not throw out the one before for
        // somebody who is gone already.
        let Some((hello, heard)) = first(heard).await else {
            return leave(&link, "it never said what it is").await;
        };
        let other = match it.tree.dialer_with(&public).await {
            Ok(other) => other.filter(|other| other.node != node),
            Err(e) => return it.failed(&link, &e).await,
        };
        if other.is_some() {
            let why = "this program stands for another node already. Join with a new key";
            return leave(&link, why).await;
        }
        if let Err(e) = it.tree.set_dialer(&node, Some(&public)).await {
            return it.failed(&link, &e).await;
        }
        let news = DialNews::Joined {
            by: by.user.to_string(),
            key: short,
            at: it.now(),
        };
        it.tell(&node, news).await;
        match it.tree.dialer(&node).await {
            Ok(dialer) => {
                known();
                let by = Some(who(&by));
                self.stays(dialer, link, hello, heard, by).await;
            }
            Err(e) => it.failed(&link, &e).await,
        }
    }

    async fn comes_back(&self, shaken: Shaken, known: impl FnOnce()) {
        let it = &self.0;
        let public = shaken.them.to_string();
        let (link, heard) = nbk_link::link::start(shaken, Side::Server, 0);
        // Somebody could have written down how it called earlier, and call like
        // that. They cannot say anything after it, so this comes first.
        let Some((hello, heard)) = first(heard).await else {
            return link.hang_up();
        };
        match it.tree.dialer_with(&public).await {
            Ok(Some(dialer)) if dialer.in_trash => leave(&link, IN_TRASH).await,
            Ok(Some(dialer)) => {
                known();
                self.stays(dialer, link, hello, heard, None).await;
            }
            Ok(None) => leave(&link, NOT_KNOWN).await,
            Err(e) => it.failed(&link, &e).await,
        }
    }

    /// Stays with a program for as long as it is there.
    async fn stays(
        &self,
        dialer: Dialer,
        link: Link,
        hello: Hello,
        mut heard: mpsc::Receiver<Heard>,
        by: Option<Who>,
    ) {
        let it = &self.0;
        let node = dialer.node.clone();
        let public = link.them().to_string();
        let welcome = Told::Welcome {
            node: node.to_string(),
            name: tidy(&dialer.name),
            organization: tidy(&dialer.organization),
            by,
        };
        if link.say(&welcome).await.is_err() {
            return;
        }
        let here = Arc::new(Here {
            node: node.clone(),
            link: link.clone(),
            since: it.now(),
            hello: Mutex::new(hello.clone()),
            said: Default::default(),
            done: Mutex::default(),
        });
        let before = hold(&it.everybody.here).insert(node.clone(), here.clone());
        if let Some(before) = before {
            let same = before.link.them() == link.them();
            before.link.bye(match same {
                true => "it is connected a second time",
                false => "another program joined in its place",
            });
        }
        it.tell(&node, about(&hello)).await;
        let _ = it.news.send(News::Came(here.clone()));
        it.ring(&node);

        let mut look = interval(LOOK);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let why = loop {
            tokio::select! {
                said = heard.recv() => match said {
                    Some(Heard::Said(said)) => {
                        // A newer program may say something we do not know.
                        let Some(new) = read(said) else { continue };
                        let old = std::mem::replace(&mut *hold(&here.hello), new.clone());
                        if old != new {
                            here.said.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            it.tell(&node, about(&new)).await;
                            let _ = it.news.send(News::Said(here.clone()));
                            it.ring(&node);
                        }
                    }
                    Some(Heard::Opened(..)) => {}
                    None => break link.over().await.to_string(),
                },
                _ = look.tick() => {
                    let why = match it.tree.dialer(&node).await {
                        Ok(now) if now.in_trash => IN_TRASH,
                        Ok(now) if now.key.as_ref() != Some(&public) => NOT_KNOWN,
                        Err(Error::NotFound { .. }) => NOT_KNOWN,
                        // The next look may work.
                        Ok(_) | Err(_) => continue,
                    };
                    link.bye(why);
                    break why.to_owned();
                }
            }
        };
        it.gone(&here, why);
        let _ = it.news.send(News::Gone(here));
        it.ring(&node);
        let _ = timeout(LAST_WORD, link.over()).await;
    }

    /// The program that stands for a node, if it is connected.
    pub fn here(&self, node: &NodeId) -> Option<Arc<Here>> {
        hold(&self.0.everybody.here).get(node).cloned()
    }

    /// Every program that is connected.
    pub fn all_here(&self) -> Vec<Arc<Here>> {
        hold(&self.0.everybody.here).values().cloned().collect()
    }
}

const IN_TRASH: &str = "it is in the trash";
const NOT_KNOWN: &str =
    "nobody knows this program here any more. It has to join again, with a new code";

/// Says why it cannot stay, and waits until that has arrived.
async fn leave(link: &Link, why: &str) {
    link.bye(why);
    let _ = timeout(LAST_WORD, link.over()).await;
}

fn read(said: Value) -> Option<Hello> {
    serde_json::from_value::<Hello>(said).ok().map(Hello::tidy)
}

/// What a program says about itself. Until then it is nobody.
async fn first(mut heard: mpsc::Receiver<Heard>) -> Option<(Hello, mpsc::Receiver<Heard>)> {
    match timeout(PATIENCE, heard.recv()).await {
        Ok(Some(Heard::Said(said))) => Some((read(said)?, heard)),
        _ => None,
    }
}

/// The same in the words of the driver.
fn about(hello: &Hello) -> DialNews {
    let facts = &hello.facts;
    let gives = &hello.gives;
    let it = json!({
        "system": facts.system,
        "version": facts.version,
        "processor": facts.processor,
        "host": facts.host,
        "containers": facts.containers,
        "contained": facts.contained,
        "program": hello.program,
        "cores": facts.cores,
        "memory": facts.memory,
        "own": hello.own_tags(),
        "gives": {
            "cores": gives.cores,
            "memory": gives.memory,
            "commands": gives.commands,
            "to": gives.to,
        },
    });
    let Value::Object(it) = it else {
        return DialNews::About { it: Fields::new() };
    };
    DialNews::About { it }
}

impl Inner {
    /// Takes a program off the list. Another connection may have taken its place,
    /// and then nothing is gone.
    fn gone(&self, here: &Arc<Here>, why: String) {
        let mut all = hold(&self.everybody.here);
        if all
            .get(&here.node)
            .is_some_and(|now| Arc::ptr_eq(now, here))
        {
            all.remove(&here.node);
            let last = Last {
                at: self.now(),
                why,
            };
            hold(&self.everybody.last).insert(here.node.clone(), last);
        }
    }

    async fn failed(&self, link: &Link, e: &Error) {
        (self.trouble)(&format!("a program could not be let in: {e}"));
        leave(link, "something is wrong with the server").await;
    }

    /// Tells the driver of a node. It may be busy for a moment.
    pub async fn tell(&self, node: &NodeId, news: DialNews) {
        for tries in 1.. {
            match self.tree.dial_news(node, &news).await {
                Ok(()) | Err(Error::NotFound { .. }) => return,
                Err(Error::Unavailable { .. } | Error::Conflict { .. }) if tries < TRIES => {
                    sleep(PAUSE * tries).await;
                }
                Err(e) => {
                    let what = format!("what a program says at node {node} was not kept: {e}");
                    return (self.trouble)(&what);
                }
            }
        }
    }

    /// Forgets the program of a node, and hangs up on it.
    pub async fn cut_off(&self, node: &NodeId) -> Result<()> {
        self.tree.set_dialer(node, None).await?;
        self.codes.end(node);
        if let Some(here) = hold(&self.everybody.here).get(node) {
            here.link.bye(NOT_KNOWN);
        }
        self.tell(node, DialNews::CutOff).await;
        self.ring(node);
        Ok(())
    }
}
