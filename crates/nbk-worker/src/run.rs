//! Staying connected, and giving people what they may have.

use crate::home::Alone;
use crate::rules::{Allowed, Rules};
use crate::settings::Settings;
use crate::{Home, Joined, Log, Result, address, dial};
use async_trait::async_trait;
use nbk_link::words::{Facts, Having, Hello, Open, Told, Who, tidy, what};
use nbk_link::{Code, Error as Line, Heard, Link, Pair, Pipe, Side, Stream, link, shake};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

/// How many things people can do here at once.
const AT_ONCE: usize = 64;
/// How long the server may take to say hello.
const PATIENCE: Duration = Duration::from_secs(20);
/// How often the settings are looked at.
const LOOK: Duration = Duration::from_secs(1);
/// How often to find out again what this computer is, such as whether Docker runs
/// by now.
const FACTS: Duration = Duration::from_secs(60);
/// The first pause before dialing again, and the longest.
const SOON: Duration = Duration::from_secs(1);
const LATER: Duration = Duration::from_secs(60);
/// The pause after the server said that it does not want us.
const MUCH_LATER: Duration = Duration::from_secs(600);
/// Being connected for this long means that it worked, and the pauses begin again.
const WORKED: Duration = Duration::from_secs(30);

/// Tells whoever sits here what goes on.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// Something that somebody asked for and may have.
pub struct Asked {
    /// Who, and what.
    pub open: Open,
    /// What the settings say about it.
    pub allowed: Allowed,
    /// What this computer is.
    pub facts: Facts,
    /// The folder of this program, to keep others out of.
    pub home: Home,
}

/// One thing a computer can give, such as a terminal. See [`what`].
///
/// The first thing it says is a note, which means that it goes on. To refuse, it
/// returns an error before that, in words for whoever asked. When the stream ends,
/// or this future is dropped, whatever it started has to be over as well.
#[async_trait]
pub trait Gives: Send + Sync {
    /// Does it until it is over. An error is what the other side hears.
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()>;

    /// The jobs it still has, for the server to go on with.
    fn having(&self) -> Vec<Having> {
        vec![]
    }

    /// The server was last heard of so long ago. Not called while there is no
    /// connection.
    fn heard(&self, _ago: Duration) {}

    /// Called once a second, with a connection or without.
    fn look(&self) {}

    /// The settings closed something that is open. Only needed by what goes on without
    /// its stream. Comes back once it is over: the server hears of it after that, and
    /// may give it to somebody else.
    async fn closed(&self, _open: &Open, _why: &str) {}
}

/// The program, before it runs.
pub struct Worker {
    home: Home,
    joined: Joined,
    rules: Arc<Rules>,
    gives: BTreeMap<&'static str, Arc<dyn Gives>>,
    say: Say,
    _alone: Alone,
}

/// Joins with a code, and remembers it. Whoever made the code is asked for nothing
/// more: the settings start with them as the owner, unless there are some already.
pub async fn join(home: &Home, server: &str, code: &str, say: &Say) -> Result<()> {
    let _alone = home.alone()?;
    let code = Code::parse(code).ok_or("that is no code. One is 20 letters and digits long")?;
    let server = address(server)?;
    let me = Pair::new().map_err(|e| e.to_string())?;
    let pipe = dial::dial(&server).await?;
    let shaken = shake::join(pipe, &me, &code).await;
    let shaken = shaken.map_err(|e| e.to_string())?;
    let key = shaken.them;
    let (link, mut heard) = link::start(shaken, Side::Computer, 0);
    let facts = crate::facts().await;
    let hello = Hello {
        program: env!("CARGO_PKG_VERSION").into(),
        facts,
        ..Hello::default()
    };
    link.say(&hello).await.map_err(|e| e.to_string())?;
    let Told::Welcome {
        name,
        organization,
        by,
        ..
    } = welcome(&link, &mut heard)
        .await
        .map_err(|e| e.to_string())?;
    let joined = Joined {
        server: server.as_str().trim_end_matches('/').to_owned(),
        key,
        me,
    };
    home.set_joined(&joined)?;
    if let Some(by) = &by
        && !home.settings().exists()
    {
        home.write("settings.toml", Settings::first(&by.handle).as_bytes())?;
    }
    if let Some(by) = &by {
        Rules::open(home)?.knows(by)?;
    }
    say(&format!(
        "This computer is {} in {} now. Its key is {}, the server's is {}.",
        tidy(&name),
        tidy(&organization),
        joined.me.public().short(),
        key.short(),
    ));
    say(&format!(
        "What it gives, and to whom, is in {}",
        home.settings().display()
    ));
    Ok(())
}

async fn welcome(link: &Link, heard: &mut mpsc::Receiver<Heard>) -> Result<Told, Line> {
    match timeout(PATIENCE, heard.recv()).await {
        Ok(Some(Heard::Said(said))) => {
            serde_json::from_value(said).map_err(|_| Line::Nonsense("that is no welcome"))
        }
        Ok(Some(Heard::Opened(..))) => Err(Line::Nonsense("something before the welcome")),
        Ok(None) => Err(link.over().await),
        Err(_) => Err(Line::Gone),
    }
}

/// How long to wait before dialing again. Not all at the same moment, or a server
/// that comes back would hear from everybody at once.
fn pause(tries: u32) -> Duration {
    let long = SOON.saturating_mul(1 << tries.min(10)).min(LATER);
    let mut random = [0_u8; 1];
    let _ = getrandom::fill(&mut random);
    long.mul_f64(0.5 + f64::from(random[0]) / 512.0)
}

impl Worker {
    /// Gets ready. An error if this computer has not joined yet, or its settings
    /// cannot be read.
    pub fn open(home: &Home, say: Say) -> Result<Self> {
        let alone = home.alone()?;
        let joined = home.joined()?;
        let joined = joined.ok_or(
            "this computer has not joined yet. Get a code from its page, and then: \
             nbk worker join <address> <code>",
        )?;
        if let Some(open) = home.open_to_others() {
            say(&format!(
                "Warning: {} can be changed by others on this computer, who could then \
                 open it to themselves. Close it to your account alone.",
                open.display()
            ));
        }
        Ok(Self {
            rules: Arc::new(Rules::open(home)?),
            home: home.clone(),
            joined,
            gives: BTreeMap::new(),
            say,
            _alone: alone,
        })
    }

    /// What it can give. Without this, it says that it cannot.
    pub fn giving(mut self, name: &'static str, it: Arc<dyn Gives>) -> Self {
        self.gives.insert(name, it);
        self
    }

    /// Stays connected for as long as the program runs. It never gives up.
    pub async fn run(self) -> Result<()> {
        let server = address(&self.joined.server)?;
        let gives: Vec<_> = self.gives.values().cloned().collect();
        let looking = async move {
            loop {
                gives.iter().for_each(|one| one.look());
                sleep(LOOK).await;
            }
        };
        tokio::select! {
            done = self.stay(&server) => done,
            () = looking => Ok(()),
        }
    }

    async fn stay(&self, server: &url::Url) -> Result<()> {
        let mut tries = 0;
        let mut last = String::new();
        loop {
            let since = Instant::now();
            let why = match self.once(server).await {
                Err(why) => why,
                Ok(()) => "the connection ended".to_owned(),
            };
            if since.elapsed() > WORKED {
                (tries, last) = (0, String::new());
            }
            // Once is enough while nothing else happens.
            if why != last {
                (self.say)(&format!("{why}. Trying again."));
                last = why;
            }
            sleep(pause(tries)).await;
            tries += 1;
        }
    }

    /// Dials once, and stays for as long as it lasts.
    async fn once(&self, server: &url::Url) -> Result<()> {
        self.on(dial::dial(server).await?).await
    }

    /// The same, on a line that somebody else made.
    pub async fn on(&self, pipe: Pipe) -> Result<()> {
        let shaken = shake::come_back(pipe, &self.joined.me, &self.joined.key).await;
        let shaken = shaken.map_err(|e| match e {
            // It answered, and is not the one we joined.
            Line::Stranger => format!(
                "whoever answers at {} is not the server this computer joined",
                self.joined.server
            ),
            e => e.to_string(),
        })?;
        let (link, mut heard) = link::start(shaken, Side::Computer, AT_ONCE);
        let mut facts = crate::facts().await;
        let mut hello = self.hello(&facts);
        link.say(&hello).await.map_err(|e| e.to_string())?;
        let first = welcome(&link, &mut heard).await;
        let Told::Welcome {
            name, organization, ..
        } = match first {
            Ok(told) => told,
            Err(Line::Bye(why)) => {
                // It knows us, and does not want us. Asking every second would
                // change nothing.
                (self.say)(&tidy(&why));
                sleep(MUCH_LATER).await;
                return Err(tidy(&why));
            }
            Err(e) => return Err(e.to_string()),
        };
        (self.say)(&format!(
            "Connected to {} as {}.",
            tidy(&organization),
            tidy(&name)
        ));

        // Everything that is open hears when the settings change.
        let changed = watch::Sender::new(());
        let (mut look, mut again) = (interval(LOOK), interval(FACTS));
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        again.set_missed_tick_behavior(MissedTickBehavior::Delay);
        again.tick().await;
        let mut asking = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                it = heard.recv() => match it {
                    Some(Heard::Opened(open, stream)) => {
                        let one = One {
                            rules: self.rules.clone(),
                            changed: changed.subscribe(),
                            gives: self.gives.get(&*open.what).cloned(),
                            log: Log::new(&self.home),
                            facts: facts.clone(),
                            home: self.home.clone(),
                        };
                        asking.spawn(one.serve(open, stream));
                    }
                    // A newer server may say more than we know.
                    Some(Heard::Said(_)) => {}
                    None => return match link.over().await {
                        Line::Bye(why) => Err(tidy(&why)),
                        _ => Err("the connection to the server ended".into()),
                    },
                },
                Some(_) = asking.join_next() => {}
                _ = again.tick() => facts = crate::facts().await,
                _ = look.tick() => {
                    let ago = link.heard().elapsed();
                    self.gives.values().for_each(|one| one.heard(ago));
                    if self.rules.read_again() {
                        changed.send_replace(());
                        (self.say)(&match self.rules.trouble() {
                            None => "The settings are different now.".to_owned(),
                            Some(e) => format!(
                                "The settings have a mistake in them. Until it is gone, nobody \
                                 gets anything.\n{e}"
                            ),
                        });
                    }
                    let new = self.hello(&facts);
                    let same = Hello { jobs: hello.jobs.clone(), ..new.clone() } == hello;
                    if !same {
                        hello = new;
                        link.say(&hello).await.map_err(|e| e.to_string())?;
                    }
                }
            }
        }
    }

    fn hello(&self, facts: &Facts) -> Hello {
        Hello {
            program: env!("CARGO_PKG_VERSION").into(),
            facts: facts.clone(),
            gives: self.rules.gives(facts),
            jobs: self.gives.values().flat_map(|it| it.having()).collect(),
        }
    }
}

/// One thing that somebody asked for.
struct One {
    rules: Arc<Rules>,
    changed: watch::Receiver<()>,
    gives: Option<Arc<dyn Gives>>,
    log: Log,
    facts: Facts,
    home: Home,
}

impl One {
    async fn serve(mut self, open: Open, mut stream: Stream) {
        let allowed = match self.rules.may(&open) {
            Ok(allowed) => allowed,
            Err(why) => {
                self.log.write(&open, &format!("refused: {why}"));
                return stream.stop(why);
            }
        };
        let Some(gives) = self.gives.take() else {
            let name = tidy(&open.what);
            self.log
                .write(&open, "refused: this program cannot do that");
            return stream.stop(format!("the program on this computer has no {name} yet"));
        };
        // A job asks for something of the server many times a second. That it runs is in
        // the log already.
        let quiet = open.what == what::JOBS && open.ask["do"] == "door";
        if !quiet {
            self.log.write(&open, "began");
        }
        let asked = Asked {
            open: open.clone(),
            allowed: allowed.clone(),
            facts: self.facts.clone(),
            home: self.home.clone(),
        };
        let done = {
            let giving = gives.give(asked, &mut stream);
            tokio::pin!(giving);
            loop {
                tokio::select! {
                    done = &mut giving => break done,
                    Ok(()) = self.changed.changed() => match self.rules.may(&open) {
                        // The same as before, so it goes on.
                        Ok(now) if self.still(&open, &allowed, &now) => {}
                        Ok(_) => {
                            let why = "the settings of this computer changed";
                            gives.closed(&open, why).await;
                            break Err(why.to_owned());
                        }
                        Err(why) => {
                            gives.closed(&open, &why).await;
                            break Err(why);
                        }
                    },
                }
            }
        };
        match done {
            Ok(()) if quiet => {}
            Ok(()) => self.log.write(&open, "ended"),
            Err(why) => {
                if !quiet {
                    self.log.write(&open, &format!("ended: {why}"));
                }
                stream.stop(why);
            }
        }
    }

    /// Whether new settings leave something that is open as it is.
    fn still(&self, open: &Open, before: &Allowed, now: &Allowed) -> bool {
        let (old, new) = (&before.settings, &now.settings);
        match &*open.what {
            what::JOBS => {
                before.commands == now.commands && old.jobs.containers == new.jobs.containers
            }
            what::TERMINAL => before.full == now.full,
            what::FILES => old.files.folders == new.files.folders,
            what::DESKTOP => {
                (old.desktop.control, old.desktop.clipboard)
                    == (new.desktop.control, new.desktop.clipboard)
            }
            _ => false,
        }
    }
}

/// How somebody is shown in a message.
impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Who { handle, .. } = &self.open.who;
        write!(f, "{} for {handle}", self.open.what)
    }
}
