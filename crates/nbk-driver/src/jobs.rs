use crate::Time;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Something to run on a computer, whichever fits and is free. In
/// [`Outcome::jobs`](crate::Outcome::jobs), so it is saved with everything else or
/// not at all, and begins after that. Start from [`JobAsk::new`].
///
/// It runs for whoever called the driver: on computers where they have Write, and
/// that want to work for them. A runner has no caller. It can start one if somebody
/// stands behind the node, see [`Outcome::stand`](crate::Outcome::stand). Then the
/// job runs for them, in the places they gave the node, and ends when they do not
/// stand behind it any more. Otherwise it asks for a run as somebody first, with
/// [`Wake::mine`](crate::Wake::mine).
///
/// The job belongs to this node. Whoever can open the node sees it, with all it
/// prints, and whoever has Write can stop it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct JobAsk {
    /// From [`Cx::new_id`](crate::Cx::new_id). Keep it in a record to know the job
    /// again.
    pub id: String,
    /// What people read in a list.
    pub title: String,
    /// The image of a container. Without one it is a command on the computer itself,
    /// which few computers allow.
    pub image: Option<String>,
    /// A script for the shell, which stops at the first thing that fails.
    pub run: Option<String>,
    /// A program and what it gets, if there is no script. With neither, the image
    /// does what it does by itself.
    pub args: Vec<String>,
    /// What it finds in its environment. Everybody who sees the job can read it.
    pub env: BTreeMap<String, String>,
    /// The same for secrets. Each value is a stand-in from
    /// [`Cx::secret`](crate::Cx::secret). The job gets the real one, and it is taken
    /// out of what the job prints.
    pub secrets: BTreeMap<String, String>,
    /// Files for it.
    pub files: Vec<JobFile>,
    /// Which files it leaves to keep, by their paths. They go in a new folder
    /// in [`into`](JobAsk::into).
    pub keep: Vec<String>,
    /// The folder for what it leaves, as a ref. Whoever it runs for needs Write
    /// there.
    pub into: Option<String>,
    /// Only computers that have all of these.
    pub tags: Vec<String>,
    /// Only this computer, as a ref.
    pub computer: Option<String>,
    /// How many cores it needs. 0 means one.
    pub cores: u32,
    /// How much memory it needs, in bytes.
    pub memory: Option<u64>,
    /// After how many seconds it is ended. Left out, an hour.
    pub limit: Option<u32>,
    /// How often it is tried, all in all. 0 means once. It is tried again if it
    /// ends with anything but 0, takes too long, or its computer goes away in the
    /// middle. It never runs twice at once.
    pub tries: u32,
    /// How many seconds to wait before the second try. After that it is twice as long
    /// each time. Left out, ten.
    pub wait: Option<u32>,
    /// The runner that hears how it went. In place of its memo it gets a
    /// [`JobOver`], and nobody else can give it one. It is one that runs when
    /// [`Asked`](crate::When::Asked). It may hear the same twice.
    pub over: Option<String>,
    /// Whom it runs for if there was no caller. The core fills this in, whatever a
    /// driver says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_for: Option<JobFor>,
}

/// Whom a job runs for that a node started by itself.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct JobFor {
    /// The user.
    pub user: String,
    /// What limits them to the places they gave the node.
    pub through: Option<String>,
}

/// A file for a job.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct JobFile {
    /// Where the job finds it, below the folder it starts in: `src/main.rs`.
    pub to: String,
    /// The ID of a saved [`Blob`](crate::Blob) of this node, or of one that was just
    /// saved.
    pub blob: String,
}

/// How a job went, for the runner in [`JobAsk::over`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobOver {
    /// The [ID](JobAsk::id) of the job.
    pub id: String,
    /// What became of it.
    pub state: JobState,
    /// What the program gave back at its end, the last time.
    pub code: Option<i32>,
    /// What went wrong, in words.
    pub why: Option<String>,
    /// How many computers tried, or how often one did.
    pub tries: u32,
    /// When it first began, if it did.
    pub began: Option<Time>,
    /// When it was over.
    pub ended: Time,
}

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// It waits for a computer, or for its next try.
    Waiting,
    /// A computer has it.
    Running,
    /// It worked.
    Done,
    /// It did not work, as often as it was to be tried.
    Failed,
    /// Somebody stopped it, or it was not allowed to go on.
    Stopped,
}

impl JobAsk {
    /// A job with an ID and a title, and nothing to do yet.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    /// Runs a script in a container.
    pub fn in_image(mut self, image: &str, run: &str) -> Self {
        self.image = Some(image.into());
        self.run = Some(run.into());
        self
    }

    /// Tells this runner how it went.
    pub fn then(mut self, runner: &str) -> Self {
        self.over = Some(runner.into());
        self
    }
}
