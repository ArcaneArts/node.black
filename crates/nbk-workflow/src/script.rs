//! What a computer gets to do one job, and what it says about it at the end.
//!
//! The server works out everything that has to be known before the job begins. What is
//! left are the texts of the steps, because they can ask for what an earlier step gave.

use crate::read::{Action, Container, Defaults, Pairs, Step};
use crate::said::Mark;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Where this is among the files of a job.
pub const FILE: &str = "nbk/job.json";

/// One job, ready to run.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    /// What expressions find below `github`, `needs`, `strategy`, `matrix`, `vars` and
    /// `inputs`.
    pub contexts: BTreeMap<String, Value>,
    /// What in there somebody else wrote, next to what always is: `inputs.title`.
    pub foreign: Vec<String>,
    /// Variables of the workflow and then of the job, not worked out yet.
    pub env: Vec<Pairs>,
    /// What holds for its scripts.
    pub defaults: Defaults,
    /// The container its steps run in. Without one they run on the computer itself.
    pub container: Option<Container>,
    /// Whether that container stands for a machine of GitHub, and was not named by the
    /// job. Then its services are found at `localhost`.
    pub machine: bool,
    /// Containers next to it.
    pub services: Vec<(String, Container)>,
    /// What it does.
    pub steps: Vec<Step>,
    /// What it gives to later jobs.
    pub outputs: Pairs,
    /// Everything ready-made that a step, or something ready-made, uses. By what stands
    /// behind `uses`.
    pub actions: BTreeMap<String, Ready>,
    /// The repository, `owner/name`.
    pub repository: String,
}

/// Something ready-made.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Ready {
    /// The file with its project, packed with tar and gzip, among the files of the job.
    /// Empty for what we do ourselves.
    pub file: String,
    /// Where it is in there.
    pub path: String,
    /// The commit.
    pub commit: String,
    /// What it says about itself.
    pub action: Action,
}

/// How a step or a job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// It worked.
    #[default]
    Success,
    /// It did not.
    Failure,
    /// It was ended.
    Cancelled,
    /// It did not run.
    Skipped,
}

impl End {
    /// The word for it in an expression.
    pub fn word(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Cancelled => "cancelled",
            Self::Skipped => "skipped",
        }
    }
}

/// What a computer says about a job at its end.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// How it went.
    pub end: End,
    /// What it gives to later jobs.
    pub outputs: Vec<(String, String)>,
    /// The names of those that have words of a stranger in them.
    pub foreign: Vec<String>,
    /// Its steps.
    pub steps: Vec<Done>,
    /// What they wanted people to see.
    pub marks: Vec<Mark>,
    /// What they wrote for the page of the run, as Markdown.
    pub summary: String,
}

/// How one step went.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Done {
    /// What people see.
    pub name: String,
    /// How it ended.
    pub end: End,
    /// Whether it failed and the job went on, because it may.
    pub forgiven: bool,
    /// When it began and ended, in milliseconds since 1970.
    pub began: i64,
    /// See `began`.
    pub ended: i64,
}

/// Every line with this in front says something about a step. What a step itself
/// prints never begins like this.
pub const SIGN: &str = "##[nbk]";

/// What such a line says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Which step, the first is 0.
    pub step: usize,
    /// What it is called, when it begins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How it ended, when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
    /// When.
    pub at: i64,
}

/// The parts of `github` that nobody but the server fills in. Everything else in there
/// can have words of a stranger in it: the title of a pull request, the name of a
/// branch, the message of a commit, and what somebody calls themselves.
const OURS: &[&str] = &[
    "action",
    "action_path",
    "action_ref",
    "action_repository",
    "action_status",
    "actor_id",
    "api_url",
    "env",
    "event_name",
    "event_path",
    "graphql_url",
    "job",
    "path",
    "repository",
    "repository_id",
    "repository_owner",
    "repository_owner_id",
    "repositoryurl",
    "retention_days",
    "run_attempt",
    "run_id",
    "run_number",
    "secret_source",
    "server_url",
    "sha",
    "token",
    "workflow",
    "workflow_sha",
    "workspace",
    "ref_type",
    "ref_protected",
];
/// The same for what is at the end of a way into `github.event`.
const OURS_THERE: &[&str] = &[
    "action", "after", "before", "created", "deleted", "draft", "forced", "id", "merged", "number",
    "sha", "state",
];

/// The same with paths that somebody found out about before, such as `inputs.title`. With
/// everything below a path, it is theirs as well.
pub fn is_theirs(known: &BTreeSet<String>, path: &[String]) -> bool {
    let inside = path.join(".");
    let below = |one: &String| {
        let rest = one.strip_prefix(&*inside);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    foreign(path) || known.iter().any(below)
}

/// Whether somebody who has nothing to say here could have written what is at this path.
pub fn foreign(path: &[String]) -> bool {
    let all: Vec<&str> = path.iter().map(String::as_str).collect();
    match all[..] {
        ["github", "event", .., last] => !OURS_THERE.contains(&last),
        ["github", first, ..] => !OURS.contains(&first),
        ["github"] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::foreign;

    #[test]
    fn what_people_type_is_told_apart() {
        let is = |path: &str| {
            let path: Vec<String> = path.split('.').map(str::to_owned).collect();
            foreign(&path)
        };
        for yes in [
            "github",
            "github.event",
            "github.head_ref",
            "github.ref_name",
            "github.event.pull_request.title",
            "github.event.pull_request.head.ref",
            "github.event.head_commit.message",
            "github.event.commits.*.author.name",
            "github.event.something.new",
            "github.event.inputs.run",
            "github.actor",
        ] {
            assert!(is(yes), "{yes}");
        }
        for no in [
            "github.sha",
            "github.run_id",
            "github.event.number",
            "github.event.pull_request.head.sha",
            "matrix.os",
            "secrets.token",
        ] {
            assert!(!is(no), "{no}");
        }
    }
}
