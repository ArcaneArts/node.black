//! The one place that decides whether somebody gets something.

use crate::settings::{EVERYBODY, Settings};
use crate::{Home, Result};
use nbk_link::words::jobs::Ask;
use nbk_link::words::{Facts, Gives, Open, Who, what};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// Decides by the settings, which can change at any time.
#[derive(Debug)]
pub struct Rules {
    home: Home,
    now: Mutex<Now>,
}

#[derive(Debug)]
struct Now {
    settings: Result<Settings>,
    /// Who was behind a handle when it first asked for something. Somebody else who is
    /// called the same later is somebody else, and so is whoever signs in to the same
    /// avatar after them.
    people: BTreeMap<String, Known>,
}

/// Who was behind a handle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Kept")]
pub(crate) struct Known {
    /// The avatar.
    id: String,
    /// Which person signed in to it, if the server said so. See [`Who::person`].
    pub(crate) person: Option<String>,
}

/// The same, or only the ID, which was all there was at first.
#[derive(Deserialize)]
#[serde(untagged)]
enum Kept {
    Id(String),
    Whole { id: String, person: Option<String> },
}

impl From<Kept> for Known {
    fn from(kept: Kept) -> Self {
        let (id, person) = match kept {
            Kept::Id(id) => (id, None),
            Kept::Whole { id, person } => (id, person),
        };
        Self { id, person }
    }
}

impl Known {
    pub(crate) fn of(who: &Who) -> Self {
        Self {
            id: who.id.clone(),
            person: who.person.clone(),
        }
    }

    /// Whether this is the same avatar, with the same person, as far as anybody said.
    pub(crate) fn is(&self, who: &Who) -> bool {
        let same = self.person.is_none() || who.person.is_none() || self.person == who.person;
        self.id == who.id && same
    }
}

/// What somebody may do, for as long as the settings stay as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct Allowed {
    /// The settings that allowed it.
    pub settings: Settings,
    /// Whether they may run commands without a container.
    pub commands: bool,
    /// Whether nothing is hidden from them in a terminal.
    pub full: bool,
}

/// How somebody is shown who asked.
fn called(who: &Who) -> String {
    nbk_link::words::tidy(&who.handle)
}

impl Rules {
    /// Reads the settings. An error in them is one here only at the start: later
    /// on, everything is closed until it is gone.
    pub fn open(home: &Home) -> Result<Self> {
        Ok(Self {
            now: Mutex::new(Now {
                settings: Ok(Settings::read(&home.settings())?),
                people: home.people(),
            }),
            home: home.clone(),
        })
    }

    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the file again. Whether something is different now.
    pub fn read_again(&self) -> bool {
        let new = Settings::read(&self.home.settings());
        let mut now = self.now();
        let different = now.settings != new;
        now.settings = new;
        different
    }

    /// What is wrong with the settings, if something is.
    pub fn trouble(&self) -> Option<String> {
        self.now().settings.as_ref().err().cloned()
    }

    /// The settings, or nothing at all if they cannot be read.
    pub fn settings(&self) -> Settings {
        self.now().settings.clone().unwrap_or_default()
    }

    /// Remembers who somebody is before they first ask, such as whoever let this
    /// computer in.
    pub fn knows(&self, who: &Who) -> Result<()> {
        let handle = who.handle.to_lowercase();
        let bound = self.home.remember(&handle, who)?;
        self.now().people.insert(handle, bound);
        Ok(())
    }

    /// Whether somebody is on a list. A handle can be given to somebody else, and an
    /// ID never is. Whoever writes an ID means that avatar, and not who signs in to it.
    fn is_on(now: &mut Now, home: &Home, list: &[String], who: &Who) -> Result<bool> {
        if who.id.is_empty() || who.handle.is_empty() {
            return Err("nobody said who asks".into());
        }
        if list.iter().any(|one| one == EVERYBODY || *one == who.id) {
            return Ok(true);
        }
        let handle = who.handle.to_lowercase();
        if !list.iter().any(|one| one.to_lowercase() == handle) {
            return Ok(false);
        }
        // The one we already know is ours needs no file. Otherwise the file decides,
        // so that two parts of the program agree and a reused handle is refused.
        let known = now.people.get(&handle);
        if known.is_some_and(|known| known.is(who) && known.person.is_some()) {
            return Ok(true);
        }
        let bound = home.remember(&handle, who)?;
        let same = bound.is(who);
        now.people.insert(handle, bound);
        match same {
            true => Ok(true),
            false => Err(format!(
                "{} was somebody else here before. If this is right, put {} in the settings of \
                 this computer",
                called(who),
                nbk_link::words::tidy(&who.id)
            )),
        }
    }

    /// Whether somebody gets what they ask for. If not, the answer says why, for
    /// them to read.
    pub fn may(&self, open: &Open) -> Result<Allowed> {
        let mut now = self.now();
        // Ending a job this computer already has only stops work, never starts or
        // shows any. The server sends it with no avatar, and it has to go through
        // even while the settings have a mistake, or a job could run twice.
        if open.what == what::JOBS
            && matches!(
                serde_json::from_value::<Ask>(open.ask.clone()),
                Ok(Ask::Drop { .. })
            )
        {
            let settings = now.settings.clone().unwrap_or_default();
            return Ok(Allowed {
                settings,
                commands: false,
                full: false,
            });
        }
        let settings = match &now.settings {
            Ok(settings) => settings.clone(),
            // What is wrong is for whoever sits here, and has paths in it.
            Err(_) => return Err("the settings of this computer have a mistake in them".into()),
        };
        let (on, to) = match &*open.what {
            what::JOBS => (settings.jobs.on, &settings.jobs.to),
            what::TERMINAL => (settings.terminal.on, &settings.terminal.to),
            what::FILES => (settings.files.on, &settings.files.to),
            what::DESKTOP => (settings.desktop.on, &settings.desktop.to),
            _ => return Err("this computer does not know what that is".into()),
        };
        let name = &open.what;
        if !on {
            return Err(format!("{name} is switched off on this computer"));
        }
        if !Self::is_on(&mut now, &self.home, to, &open.who)? {
            let who = called(&open.who);
            return Err(format!("this computer does not give {name} to {who}"));
        }
        let commands = open.what == what::JOBS
            && Self::is_on(&mut now, &self.home, &settings.jobs.commands, &open.who)?;
        let full = open.what == what::TERMINAL
            && Self::is_on(&mut now, &self.home, &settings.terminal.full, &open.who)?;
        Ok(Allowed {
            settings,
            commands,
            full,
        })
    }

    /// What is told to the server, for people to see.
    pub fn gives(&self, facts: &Facts) -> Gives {
        let settings = match &self.now().settings {
            Ok(settings) => settings.clone(),
            Err(_) => return Gives::default(),
        };
        let mut to = BTreeMap::new();
        for (what, on, who) in [
            (what::JOBS, settings.jobs.on, &settings.jobs.to),
            (what::TERMINAL, settings.terminal.on, &settings.terminal.to),
            (what::FILES, settings.files.on, &settings.files.to),
            (what::DESKTOP, settings.desktop.on, &settings.desktop.to),
        ] {
            if on && !who.is_empty() {
                to.insert(what.to_owned(), who.clone());
            }
        }
        Gives {
            cores: settings.cores.unwrap_or(facts.cores).min(facts.cores),
            memory: match settings.memory {
                Some(some) => some.0.min(facts.memory),
                None => facts.memory / 2,
            },
            commands: !settings.jobs.commands.is_empty(),
            tags: settings.tags,
            to,
        }
    }
}
