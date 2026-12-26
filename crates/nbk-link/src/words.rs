//! What a computer and its server say to each other, as JSON.
//!
//! Whatever comes from the other side may be a lie, or far too long. [`tidy`]
//! makes a text short and harmless, and both ends use it on everything they show.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// What [`Open::what`] can be. The names are in the settings of a computer too.
pub mod what {
    /// A job: an image or a command, with its output on the way back.
    pub const JOBS: &str = "jobs";
    /// A shell.
    pub const TERMINAL: &str = "terminal";
    /// Looking through files and changing them.
    pub const FILES: &str = "files";
    /// Seeing the screen and controlling it.
    pub const DESKTOP: &str = "desktop";
    /// All of them, in the order they are shown.
    pub const ALL: [&str; 4] = [JOBS, TERMINAL, FILES, DESKTOP];
}

/// The first thing in a stream: what it is for, and who asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Open {
    /// One of [`what`].
    pub what: String,
    /// Who asks. The computer decides by this whether it wants to.
    pub who: Who,
    /// The rest, which only this sort of stream knows.
    #[serde(default)]
    pub ask: Value,
}

/// An avatar, as the server knows it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Who {
    /// Its ID, which never changes and is never given to somebody else.
    pub id: String,
    /// The name of its folder. No two have the same, but it can change.
    pub handle: String,
    /// What people call it. Anybody can choose any.
    pub name: String,
    /// Which person signs in to it: letters that are others for every other person,
    /// and nothing if nobody does. A server from before this says none of it.
    #[serde(default)]
    pub person: Option<String>,
}

/// What a computer says about itself, once it is connected and whenever it
/// changes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Hello {
    /// The version of the program.
    #[serde(default)]
    pub program: String,
    /// What it is.
    #[serde(default)]
    pub facts: Facts,
    /// What it gives, and to whom.
    #[serde(default)]
    pub gives: Gives,
    /// The jobs it still has from before, running or done.
    #[serde(default)]
    pub jobs: Vec<Having>,
}

/// What a computer is.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    /// What it is called in its own network.
    pub host: String,
    /// `linux`, `macos` or `windows`.
    pub system: String,
    /// Its version, for people, such as `Ubuntu 24.04`.
    pub version: String,
    /// `x64` or `arm64`.
    pub processor: String,
    /// How many cores there are.
    pub cores: u32,
    /// How much memory there is, in bytes.
    pub memory: u64,
    /// What runs containers, such as `docker 27.4.0`. Empty if nothing does.
    pub containers: String,
    /// Whether the program itself runs in a container.
    pub contained: bool,
}

/// What a computer gives. Only to show, and to know whom to ask first: the
/// computer looks again itself, every time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Gives {
    /// How many cores jobs may use together.
    pub cores: u32,
    /// How much memory they may use together, in bytes.
    pub memory: u64,
    /// Whether jobs may be plain commands, next to containers.
    pub commands: bool,
    /// Tags it has by itself, on top of what is said on its page.
    pub tags: Vec<String>,
    /// For each of [`what`] that is on, for whom: handles, or `*` for everybody
    /// with Write.
    pub to: BTreeMap<String, Vec<String>>,
}

/// A job that a computer still has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Having {
    /// The job.
    pub job: String,
    /// Which try of it.
    pub turn: u32,
}

/// What a server says that is about no stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Told {
    /// The first thing, once a computer is in.
    Welcome {
        /// The ID of the node this computer is.
        node: String,
        /// What that is called.
        name: String,
        /// What the organization is called.
        organization: String,
        /// Whoever made the code, for a computer that just joined. By itself it
        /// gives everything to them, and only jobs to everybody else.
        #[serde(default)]
        by: Option<Who>,
    },
}

/// The longest text we keep that somebody else wrote.
const LONGEST: usize = 200;
/// The longest list.
const MOST: usize = 50;

/// A text in one line, without anything a terminal or a page would obey, and not
/// too long.
pub fn tidy(text: &str) -> String {
    let fine = |c: &char| {
        !c.is_control()
            && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let short: String = text.chars().filter(fine).take(LONGEST).collect();
    short.trim().to_owned()
}

/// A tag the way it is compared: small letters, digits and `-_.:`, or nothing.
pub fn tag(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let fine = |c: char| c.is_alphanumeric() || "-_.:".contains(c);
    let fits = !text.is_empty() && text.chars().count() <= 50 && text.chars().all(fine);
    fits.then_some(text)
}

/// Tags, each once, in order.
pub fn tags<'a>(all: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = all.into_iter().filter_map(tag).collect();
    out.sort();
    out.dedup();
    out.truncate(MOST);
    out
}

impl Hello {
    /// The same, with nothing in it that could do harm.
    pub fn tidy(mut self) -> Self {
        self.program = tidy(&self.program);
        for text in [
            &mut self.facts.host,
            &mut self.facts.system,
            &mut self.facts.version,
            &mut self.facts.processor,
            &mut self.facts.containers,
        ] {
            *text = tidy(text);
        }
        self.gives.tags = tags(self.gives.tags.iter().map(String::as_str));
        self.gives.cores = self.gives.cores.min(self.facts.cores);
        self.gives.memory = self.gives.memory.min(self.facts.memory);
        self.gives.to.retain(|what, _| what::ALL.contains(&&**what));
        for who in self.gives.to.values_mut() {
            who.truncate(MOST);
            who.iter_mut().for_each(|who| *who = tidy(who));
        }
        self.jobs.truncate(1000);
        self
    }

    /// The tags that follow from what it is.
    pub fn own_tags(&self) -> Vec<String> {
        let facts = &self.facts;
        let mut all = vec![&*facts.system, &*facts.processor];
        if let Some(kind) = facts.containers.split(' ').next().filter(|k| !k.is_empty()) {
            all.extend(["containers", kind]);
        }
        all.extend(self.gives.tags.iter().map(String::as_str));
        tags(all)
    }
}

/// What is said about [`JOBS`](what::JOBS).
pub mod jobs {
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    /// What a stream for a job is about.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "do", rename_all = "snake_case")]
    pub enum Ask {
        /// Do it. After the yes come its files, then [`Put::Go`].
        Start {
            /// The job.
            job: String,
            /// Which try of it.
            turn: u32,
            /// What to do.
            spec: Box<Spec>,
        },
        /// Go on telling about one that this computer has, after so many bytes of
        /// what it printed.
        Attach {
            /// The job.
            job: String,
            /// Which try of it.
            turn: u32,
            /// The bytes we have.
            have: u64,
        },
        /// Wait for the job to want something of the server, and carry that. Several of
        /// these wait at a time, because only the server can begin a stream. After the
        /// yes, all that comes are the bytes of one connection, both ways.
        Door {
            /// The job.
            job: String,
            /// Which try of it.
            turn: u32,
        },
        /// End it, if it is still there, and forget it.
        Drop {
            /// The job.
            job: String,
            /// Which try of it.
            turn: u32,
        },
    }

    impl Ask {
        /// Which try of which job.
        pub fn which(&self) -> (&str, u32) {
            match self {
                Self::Start { job, turn, .. }
                | Self::Attach { job, turn, .. }
                | Self::Door { job, turn }
                | Self::Drop { job, turn } => (job, *turn),
            }
        }
    }

    /// What to do.
    #[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Spec {
        /// The image of a container. Without one, it is a command on the computer
        /// itself.
        pub image: Option<String>,
        /// A script for the shell. It stops at the first thing that fails.
        pub run: Option<String>,
        /// A program and what it gets, if there is no script.
        pub args: Vec<String>,
        /// What it finds in its environment.
        pub env: BTreeMap<String, String>,
        /// The same for what nobody may see. Taken out of what it prints.
        pub secrets: BTreeMap<String, String>,
        /// Whether it has steps. What it does is then in one of its files, the way
        /// `nbk-workflow` writes it, and `image` only says in which container.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pub steps: bool,
        /// The key for its way back to the server, if it has one, see [`Ask::Door`].
        #[serde(skip_serializing_if = "Option::is_none")]
        pub door: Option<String>,
        /// What to give back of the files it leaves.
        pub keep: Vec<String>,
        /// How many cores it may use.
        pub cores: u32,
        /// How much memory it may use, in bytes.
        pub memory: Option<u64>,
        /// How long it may take, in milliseconds.
        pub limit: u64,
    }

    /// What the server says about a job, in notes.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "is", rename_all = "snake_case")]
    pub enum Put {
        /// A file for it. Its bytes come next.
        File {
            /// Where to put it, below the folder it works in.
            path: String,
            /// How large it is.
            bytes: u64,
        },
        /// That was all of it.
        Go,
        /// Everything was kept, and the computer can forget it.
        Kept,
    }

    /// What the computer says about a job, in notes. What it prints comes as bytes.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "is", rename_all = "snake_case")]
    pub enum Said {
        /// It takes the job.
        Yes,
        /// It is over. All it printed came before this.
        Over(Ended),
        /// A file it left. Its bytes come next.
        File {
            /// Where it was, below the folder it worked in.
            path: String,
            /// How large it is.
            bytes: u64,
        },
        /// What a job with steps says about them. Its bytes come next, as JSON.
        Report {
            /// How large it is.
            bytes: u64,
        },
        /// Something to know about it, such as a file that was not there.
        Aside {
            /// For people.
            text: String,
        },
        /// That was all of it.
        Done,
    }

    /// How a job ended.
    #[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Ended {
        /// What the program gave back at its end. 0 means that it worked.
        pub code: Option<i32>,
        /// Why there is no such number, or what else to say.
        pub why: Option<String>,
        /// Whether it took too long.
        pub too_long: bool,
        /// Whether it never began, so that nothing of it has happened.
        pub never_began: bool,
    }

    /// A path below a folder, in small steps: `dist/app.zip`. Nothing that leads
    /// out of it, and nothing that means something else on another system.
    pub fn is_below(path: &str) -> bool {
        let fine = |step: &str| {
            !step.is_empty() && step != "." && step != ".." && !step.ends_with([' ', '.'])
        };
        let odd = |c: char| c.is_control() || r#"\:*?"<>|"#.contains(c);
        path.len() <= 1000 && !path.contains(odd) && path.split('/').all(fine)
    }
}
