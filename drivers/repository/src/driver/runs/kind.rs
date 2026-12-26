//! What a repository keeps about workflows, as plain data.

use crate::driver::kind::{any, look, many, number, one_of, text, yes};
use nbk_driver::*;

/// What an Admin decided. There is at most one.
pub const RUNS: &str = "runs";
/// One time that a workflow ran.
pub const RUN: &str = "run";
/// One job of it.
pub const JOB: &str = "run_job";
/// What was last seen of a branch or a pull request, to know what is new.
pub const SEEN: &str = "run_seen";
/// Something ready-made from GitHub, at one commit.
pub const PIN: &str = "run_action";
pub const SECRET: &str = "run_secret";
pub const VARIABLE: &str = "run_variable";
/// A file that a run left.
pub const LEFT: &str = "run_file";
/// When a workflow runs by the clock.
pub const TIMES: &str = "run_times";

/// Looks what happened, as whoever did it, and makes runs.
pub const LOOK: &str = "run_look";
/// Gets what is ready-made.
pub const FETCH: &str = "run_fetch";
/// Starts the jobs whose time has come.
pub const GO: &str = "run_go";
/// Hears how a job went.
pub const WENT: &str = "run_went";
/// Starts what runs by the clock.
pub const CLOCK: &str = "run_clock";

/// Everything in here that only actions and runners write, and never a device.
pub const OURS: [&str; 9] = [RUNS, RUN, JOB, SEEN, PIN, SECRET, VARIABLE, LEFT, TIMES];

pub const WAITING: &str = "waiting";
pub const RUNNING: &str = "running";
pub const PASSED: &str = "passed";
pub const FAILED: &str = "failed";
pub const STOPPED: &str = "stopped";
pub const SKIPPED: &str = "skipped";
const STATES: [&str; 6] = [WAITING, RUNNING, PASSED, FAILED, STOPPED, SKIPPED];

fn time(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Time)
}

fn user(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::User)
}

pub fn records() -> Vec<RecordDef> {
    vec![
        RecordDef::new(
            RUNS,
            vec![
                yes("on", "Run workflows"),
                yes("github", "Get ready-made steps from GitHub"),
                text("called", "What it is called at GitHub"),
                any("images", "Images"),
                number("cores", "Cores for each job"),
            ],
        ),
        RecordDef::new(
            RUN,
            vec![
                number("number", "Number").required().indexed(),
                text("path", "Workflow").required().indexed(),
                number("nth", "How many times this one ran").required(),
                text("name", "Name").required(),
                text("title", "Title").required(),
                text("event", "Because of").required(),
                text("action", "What happened"),
                text("ref", "Branch or tag").required(),
                text("branch", "Branch").indexed(),
                text("commit", "Commit").required().indexed(),
                text("source", "Commit of the workflow").required(),
                text("pull", "Pull request").indexed(),
                yes("changed", "The workflow is different in this pull request"),
                one_of("state", "State", &STATES).required().indexed(),
                text("why", "Why"),
                user("who", "For").required(),
                text(MARK, "How they came in"),
                time("at", "When").indexed(),
                time("began", "Began"),
                time("ended", "Ended"),
                number("attempt", "Attempt").required(),
                any("inputs", "Inputs"),
                any("notes", "Notes"),
                any("event_data", "What happened, in full"),
                yes("ready", "Everything for it is here"),
                yes("stopping", "Somebody stopped it"),
                text("group", "One at a time"),
            ],
        ),
        RecordDef::new(
            JOB,
            vec![
                text("run", "Run").required().indexed(),
                text("key", "Name in the file").required(),
                text("name", "Name").required(),
                number("place", "Place").required(),
                // The job that is a workflow of its own, which this is a part of.
                text("part_of", "Part of"),
                many("needs", "Needs", Holds::Text),
                any("matrix", "Combination"),
                // What another workflow was given, if it is one.
                any("given", "Given"),
                number("nth", "Which combination"),
                one_of("state", "State", &STATES).required(),
                text("why", "Why"),
                // What runs it on a computer.
                text("job", "Job").indexed(),
                time("began", "Began"),
                time("ended", "Ended"),
                any("outputs", "Outputs"),
                // `matrix.title`, `outputs.version`: what in there somebody else wrote.
                many("foreign", "By somebody else", Holds::Text),
                any("steps", "Steps"),
                any("marks", "Marks"),
                text("summary", "Summary"),
                yes("may_fail", "May fail"),
                text("group", "One at a time"),
                any("missing", "Secrets it did not get"),
            ],
        ),
        RecordDef::new(SEEN, vec![any("was", "How it was").required()]),
        RecordDef::new(
            PIN,
            vec![
                text("project", "Project").required().indexed(),
                text("at", "Version").required(),
                text("commit", "Commit").required(),
                FieldDef::new("file", "File", Holds::Blob).required(),
                any("says", "What is in it"),
                user("by", "First used by"),
                time("when", "When"),
            ],
        ),
        RecordDef::new(
            SECRET,
            vec![
                text("name", "Name").required().indexed(),
                many("branches", "Branches", Holds::Text),
                user("by", "Set by"),
                time("at", "When"),
            ],
        ),
        RecordDef::new(
            VARIABLE,
            vec![
                text("name", "Name").required().indexed(),
                text("value", "Value"),
            ],
        ),
        RecordDef::new(
            LEFT,
            vec![
                text("run", "Run").required().indexed(),
                text("name", "Name").required(),
                FieldDef::new("file", "File", Holds::Blob).required(),
                time("at", "When"),
                time("until", "Kept until"),
            ],
        ),
        RecordDef::new(
            TIMES,
            vec![
                text("path", "Workflow").required(),
                many("times", "Times", Holds::Text),
                user("who", "Runs for").required(),
                text(MARK, "How they came in"),
                // Which contents of the file that was about.
                text("file", "As it was"),
                time("next", "Next time").indexed(),
            ],
        ),
    ]
}

pub fn actions() -> Vec<ActionDef> {
    let admin = |id: &str, name: &str| ActionDef::new(id, name).needs(Level::Admin);
    vec![
        look(
            "workflows",
            "List workflows",
            vec![text("at", "Branch or commit")],
        ),
        admin("set_runs", "Set up workflows").now().input(vec![
            yes("on", "Run workflows"),
            yes("github", "Get ready-made steps from GitHub"),
            text("called", "What it is called at GitHub"),
            any("images", "Images"),
            number("cores", "Cores for each job"),
        ]),
        admin("set_secret", "Set a secret").outside().input(vec![
            text("name", "Name").required(),
            FieldDef::new("value", "Value", Holds::Secret).required(),
            many("branches", "Branches", Holds::Text),
        ]),
        admin("remove_secret", "Remove").on(SECRET).outside(),
        // They decide what the workflows of the main branch do, and on which computer.
        admin("set_variable", "Set a variable").input(vec![
            text("name", "Name").required(),
            text("value", "Value"),
        ]),
        admin("remove_variable", "Remove").on(VARIABLE),
        ActionDef::new("run_workflow", "Run a workflow")
            .outside()
            .input(vec![
                text("path", "Workflow").required(),
                text("at", "Branch"),
                any("inputs", "Inputs"),
            ]),
        ActionDef::new("run_again", "Run again")
            .on(RUN)
            .outside()
            .input(vec![yes("failed", "Only what failed")]),
        ActionDef::new("stop_run", "Stop").on(RUN).outside(),
        admin("update_step", "Update").on(PIN).now(),
        ActionDef::new("keep_times", "Take over").on(TIMES).now(),
    ]
}

pub fn runners() -> Vec<RunnerDef> {
    vec![
        RunnerDef::new(LOOK, When::Asked).whole(),
        // Another server can be slow, and nobody waits for it.
        RunnerDef::new(FETCH, When::Asked).beside(),
        RunnerDef::new(GO, When::Asked).whole(),
        RunnerDef::new(WENT, When::Asked),
        RunnerDef::new(CLOCK, When::Asked).whole(),
    ]
}

pub const NOTICES: [(&str, &str); 1] = [("run_failed", "ran {name} on {branch}, and it failed")];

pub const ACTIVITY: [(&str, &str); 13] = [
    ("runs_on", "turned workflows on"),
    ("runs_off", "turned workflows off"),
    ("runs_set", "changed how workflows run"),
    ("secret_set", "set the secret {name}"),
    ("secret_removed", "removed the secret {name}"),
    ("variable_set", "set the variable {name}"),
    ("variable_removed", "removed the variable {name}"),
    ("run_started", "ran {name} on {branch}"),
    ("run_again", "ran {name} again"),
    ("run_stopped", "stopped {name}"),
    ("run_failed", "ran {name} on {branch}, and it failed"),
    ("step_updated", "let {project} be updated"),
    ("times_kept", "took over when {path} runs"),
];
