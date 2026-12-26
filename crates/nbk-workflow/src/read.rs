//! Reads a file into a [`Workflow`], and says in words what of it will not happen.

use crate::cron::Cron;
use crate::expr::Expr;
use crate::fill::{self, Piece};
use crate::when::{Input, On, Only};
use crate::yaml::{self, Broken, It, Node};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// Something to know about a workflow before it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The line it is about.
    pub line: usize,
    /// The job it is about, if it is about one.
    pub job: Option<String>,
    /// Whether nothing runs because of it. Otherwise something is different from what
    /// the file says.
    pub stops: bool,
    /// What it is, for people.
    pub text: String,
}

/// Names and texts, in the order of the file.
pub type Pairs = Vec<(String, String)>;

/// A workflow.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Workflow {
    /// What it is called.
    pub name: Option<String>,
    /// What each run of it is called.
    pub run_name: Option<String>,
    /// What starts it.
    pub on: Vec<On>,
    /// What to ask somebody who starts it by hand.
    pub inputs: Vec<Input>,
    /// What it takes and gives if another workflow uses it.
    pub called: Called,
    /// Variables for all of its jobs.
    pub env: Pairs,
    /// What holds for every script.
    pub defaults: Defaults,
    /// Whether the key of a run may push.
    pub pushes: Option<bool>,
    /// What it may do with caches.
    pub caches: Option<Caches>,
    /// How many of its runs there can be at a time.
    pub concurrency: Option<Concurrency>,
    /// Its jobs.
    pub jobs: Vec<Job>,
    /// What to know before it runs.
    pub notes: Vec<Note>,
}

/// What a job may do with caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caches {
    /// Whether it gets what is there.
    pub reads: bool,
    /// Whether it can leave something.
    pub writes: bool,
}

/// What a workflow takes and gives that others use.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Called {
    /// What it takes.
    pub inputs: Vec<Input>,
    /// The secrets it takes, and whether it needs them.
    pub secrets: Vec<(String, bool)>,
    /// What it gives.
    pub outputs: Pairs,
}

/// What holds for every script that does not say something else.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    /// The shell.
    pub shell: Option<String>,
    /// The folder it starts in.
    pub folder: Option<String>,
}

/// How many can run at a time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Concurrency {
    /// Of those with the same name, one runs.
    pub group: String,
    /// Whether a new one ends the one that runs.
    pub cancel: Value,
    /// Whether all of them wait in line. Otherwise only the newest does.
    pub all: bool,
}

/// The names in a matrix in the order of the file, also those that only something
/// included has.
fn order(matrix: &Node) -> Vec<String> {
    let included = matrix.get("include").map(|node| &node.it);
    let included = match included {
        Some(It::List(all)) => &**all,
        _ => &[],
    };
    let own = matrix.pairs().iter();
    let own = own.filter(|(name, _)| name != "include" && name != "exclude");
    let mut known = BTreeSet::new();
    let all = own.chain(included.iter().flat_map(Node::pairs));
    let new = all.filter(|(name, _)| known.insert(name.clone()));
    new.map(|(name, _)| name.clone()).collect()
}

/// One job.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Job {
    /// Its name in the file.
    pub id: String,
    /// The line it begins on.
    pub line: usize,
    /// What people see.
    pub name: Option<String>,
    /// The jobs that come before it.
    pub needs: Vec<String>,
    /// When it runs.
    pub when: Option<String>,
    /// Which computers.
    pub runs_on: Value,
    /// Whether its key may push.
    pub pushes: Option<bool>,
    /// What it may do with caches.
    pub caches: Option<Caches>,
    /// The container its steps run in.
    pub container: Option<Container>,
    /// Containers next to it.
    pub services: Vec<(String, Container)>,
    /// Variables for its steps.
    pub env: Pairs,
    /// What holds for its scripts.
    pub defaults: Defaults,
    /// What it gives to later jobs.
    pub outputs: Pairs,
    /// The combinations it runs in, or an expression that gives them.
    pub matrix: Value,
    /// The names in the matrix as they stand in the file, which is how the names of
    /// the combinations are put together.
    pub order: Vec<String>,
    /// Whether the others end when one combination fails.
    pub fail_fast: Value,
    /// How many combinations at a time.
    pub at_once: Value,
    /// After how many minutes it is ended.
    pub limit: Value,
    /// Whether the run goes on if it fails.
    pub may_fail: Value,
    /// How many of these there can be at a time.
    pub concurrency: Option<Concurrency>,
    /// What it does.
    pub steps: Vec<Step>,
    /// The workflow it is, in place of steps.
    pub calls: Option<Calls>,
    /// All of it as it stands there, for finding what it [asks](asks) for.
    pub raw: Value,
}

/// A job that is another workflow.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Calls {
    /// Where that is: `./.github/workflows/x.yml` or `owner/name/path@ref`.
    pub uses: String,
    /// What it is given.
    pub with: Vec<(String, Value)>,
    /// The secrets it is given. `None` for all of them.
    pub secrets: Option<Pairs>,
}

/// A container.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Container {
    /// The image.
    pub image: String,
    /// A name and a password for where the image is.
    pub login: Option<(String, String)>,
    /// Variables.
    pub env: Pairs,
    /// Ports, `6379` or `8080:80`.
    pub ports: Vec<String>,
    /// Folders that are kept outside of it.
    pub volumes: Vec<String>,
    /// More for the program that runs containers.
    pub options: String,
    /// What to start in it, in place of what the image says.
    pub entrypoint: Option<String>,
    /// What that is given.
    pub command: Option<String>,
}

/// One step.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// Its name for expressions.
    pub id: Option<String>,
    /// What people see.
    pub name: Option<String>,
    /// When it runs.
    pub when: Option<String>,
    /// A script.
    pub run: Option<String>,
    /// Something ready-made, in place of a script.
    pub uses: Option<String>,
    /// What that is given.
    pub with: Pairs,
    /// Variables.
    pub env: Pairs,
    /// The shell for a script.
    pub shell: Option<String>,
    /// The folder a script starts in.
    pub folder: Option<String>,
    /// Whether the job goes on if it fails.
    pub may_fail: Value,
    /// After how many minutes it is ended.
    pub limit: Value,
    /// Whether the next step does not wait for it.
    pub background: bool,
    /// Which of those to wait for, by their ids, and with none for all of them. Such a
    /// step does nothing else.
    pub waits: Option<Vec<String>>,
    /// Which of those to end.
    pub cancels: Option<String>,
    /// The line it begins on.
    pub line: usize,
}

/// Something ready-made for a step: what its `action.yml` says.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Action {
    /// What it is called.
    pub name: String,
    /// What it takes, with what each is if nobody says anything.
    pub inputs: Vec<(String, Option<String>)>,
    /// What it gives, if it is made of steps.
    pub outputs: Pairs,
    /// How it runs.
    pub runs: Runs,
}

/// How an [`Action`] runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
    /// JavaScript.
    Node {
        /// What to run.
        main: String,
        /// What to run before the first step, and when.
        pre: Option<(String, String)>,
        /// What to run after the last step, and when.
        post: Option<(String, String)>,
    },
    /// More steps.
    Steps(Vec<Step>),
    /// A container.
    Docker {
        /// `Dockerfile` or `docker://image`.
        image: String,
        /// What it is given.
        args: Vec<String>,
        /// Variables.
        env: Pairs,
        /// What to start in it.
        entrypoint: Option<String>,
        /// What to start in it after the last step, and when.
        post: Option<(String, String)>,
    },
}

impl Default for Runs {
    fn default() -> Self {
        Self::Steps(vec![])
    }
}

/// The most that one file can have: jobs, steps of a job, times of a schedule, patterns in
/// one list, and things that there are to say about it. More is nothing that somebody
/// wrote to be useful, and each of them keeps the server busy.
pub const MOST_JOBS: usize = 250;
const MOST_STEPS: usize = 1000;
const MOST_TIMES: usize = 100;
const MOST_PATTERNS: usize = 300;
const MOST_NOTES: usize = 200;

struct Reader {
    notes: Vec<Note>,
    job: Option<String>,
}

const WORKFLOW: &[&str] = &[
    "name",
    "run-name",
    "on",
    "env",
    "defaults",
    "permissions",
    "concurrency",
    "jobs",
    "cache-mode",
];
const JOB: &[&str] = &[
    "name",
    "needs",
    "if",
    "runs-on",
    "permissions",
    "container",
    "services",
    "env",
    "defaults",
    "outputs",
    "strategy",
    "timeout-minutes",
    "continue-on-error",
    "concurrency",
    "steps",
    "uses",
    "with",
    "secrets",
    "environment",
    "cache-mode",
];
const STEP: &[&str] = &[
    "id",
    "name",
    "if",
    "run",
    "uses",
    "with",
    "env",
    "shell",
    "working-directory",
    "continue-on-error",
    "timeout-minutes",
    "background",
    "wait",
    "wait-all",
    "cancel",
    "parallel",
];
const CONTAINER: &[&str] = &[
    "image",
    "credentials",
    "env",
    "ports",
    "volumes",
    "options",
    "command",
    "entrypoint",
];

/// What GitHub does with a pull request if a file does not say.
const PULL_TYPES: [&str; 3] = ["opened", "synchronize", "reopened"];
/// What can happen to a pull request here.
const KNOWN_TYPES: [&str; 8] = [
    "opened",
    "synchronize",
    "reopened",
    "closed",
    "edited",
    "ready_for_review",
    "converted_to_draft",
    "labeled",
];

impl Reader {
    fn note(&mut self, node: &Node, stops: bool, text: impl Into<String>) {
        let note = Note {
            line: node.line,
            job: self.job.clone(),
            stops,
            text: text.into(),
        };
        // Those that stop it are counted apart, so that none of them is ever left out.
        let same = self.notes.iter().filter(|known| known.stops == stops);
        if same.clone().count() < MOST_NOTES && !same.clone().any(|known| *known == note) {
            self.notes.push(note);
        }
    }

    fn too_many(&mut self, node: &Node, many: usize, what: &str, most: usize) {
        self.wrong(
            node,
            format!("it has {many} {what}, and {most} are the most"),
        );
    }

    fn wrong(&mut self, node: &Node, text: impl Into<String>) {
        self.note(node, true, text);
    }

    fn known(&mut self, node: &Node, what: &str, names: &[&str]) {
        if !matches!(node.it, It::Map(_)) {
            return self.wrong(node, format!("{what} has names and what they stand for"));
        }
        for (name, it) in node.pairs() {
            if !names.contains(&&**name) {
                self.note(
                    it,
                    false,
                    format!("`{name}` is not known here, so it does nothing"),
                );
            }
        }
    }

    /// Whether all expressions in it can be read.
    fn expressions(&mut self, node: &Node) {
        match &node.it {
            It::One(Value::String(text)) if text.contains("${{") => {
                if let Err(why) = fill::pieces(text) {
                    self.wrong(node, why);
                }
            }
            It::One(_) => {}
            It::List(all) => all.iter().for_each(|one| self.expressions(one)),
            It::Map(all) => {
                for (name, one) in all {
                    match (name.as_str(), &one.it) {
                        ("if", It::One(_)) => {
                            if let Err(why) = fill::condition(&one.text().unwrap_or_default()) {
                                self.wrong(one, why);
                            }
                        }
                        _ => self.expressions(one),
                    }
                }
            }
        }
    }

    fn text(&mut self, node: Option<&Node>, what: &str) -> Option<String> {
        let node = node?;
        let text = node.text();
        if text.is_none() {
            self.wrong(node, format!("{what} is a text"));
        }
        text.filter(|text| !text.is_empty())
    }

    fn texts(&mut self, node: Option<&Node>, what: &str) -> Option<Vec<String>> {
        let node = node?;
        let texts = node.texts();
        if texts.is_none() {
            self.wrong(node, format!("{what} is a text, or a list of them"));
        }
        texts
    }

    fn pairs(&mut self, node: Option<&Node>, what: &str) -> Pairs {
        let Some(node) = node else { return vec![] };
        let mut out = Vec::new();
        match &node.it {
            It::One(Value::Null) => {}
            It::Map(all) => {
                for (name, one) in all {
                    match one.text() {
                        Some(text) => out.push((name.clone(), text)),
                        None => self.wrong(one, format!("{name} in {what} is a text")),
                    }
                }
            }
            _ => self.wrong(node, format!("{what} has names and what they stand for")),
        }
        out
    }

    fn only(&mut self, node: &Node, name: &str) -> Only {
        let these = node.get(name);
        let not = node.get(&format!("{name}-ignore"));
        if let (Some(_), Some(not)) = (these, not) {
            self.wrong(
                not,
                format!("{name} and {name}-ignore cannot be used together"),
            );
        }
        let mut patterns = |node: Option<&Node>| {
            let all = self.texts(node, name)?;
            if let Some(node) = node.filter(|_| all.len() > MOST_PATTERNS) {
                self.too_many(node, all.len(), "patterns", MOST_PATTERNS);
                return Some(vec![]);
            }
            Some(all)
        };
        Only {
            these: patterns(these),
            not: patterns(not),
        }
    }

    fn inputs(&mut self, node: Option<&Node>) -> Vec<Input> {
        let all = node.map(Node::pairs).unwrap_or_default();
        let read = |(name, it): &(String, Node)| Input {
            name: name.clone(),
            about: self
                .text(it.get("description"), "a description")
                .unwrap_or_default(),
            kind: self
                .text(it.get("type"), "a type")
                .unwrap_or("string".into()),
            required: it.get("required").is_some_and(|it| it.value() == true),
            default: it.get("default").map(Node::value).unwrap_or_default(),
            options: self.texts(it.get("options"), "options").unwrap_or_default(),
        };
        all.iter().map(read).collect()
    }

    fn on(&mut self, on: &Node, out: &mut Workflow) {
        let nothing = Node {
            line: on.line,
            it: It::One(Value::Null),
        };
        let all: Vec<(String, &Node)> = match &on.it {
            It::Map(all) => all.iter().map(|(name, it)| (name.clone(), it)).collect(),
            _ => {
                let all = self.texts(Some(on), "on").unwrap_or_default();
                all.into_iter().map(|name| (name, &nothing)).collect()
            }
        };
        for (name, it) in all {
            let one = match &*name {
                "push" => On::Push {
                    branches: self.only(it, "branches"),
                    tags: self.only(it, "tags"),
                    paths: self.only(it, "paths"),
                },
                "pull_request" | "pull_request_target" => {
                    let types = self.texts(it.get("types"), "types");
                    for one in types.iter().flatten() {
                        if !KNOWN_TYPES.contains(&&**one) {
                            let text = format!("{one} never happens to a pull request here");
                            self.note(it, false, text);
                        }
                    }
                    On::Pull {
                        types: types.unwrap_or(PULL_TYPES.map(str::to_owned).to_vec()),
                        branches: self.only(it, "branches"),
                        paths: self.only(it, "paths"),
                        target: name == "pull_request_target",
                    }
                }
                "workflow_dispatch" => {
                    out.inputs = self.inputs(it.get("inputs"));
                    On::Hand
                }
                "schedule" => {
                    let mut times = Vec::new();
                    let It::List(all) = &it.it else {
                        self.wrong(it, "schedule is a list of times, each with `cron`");
                        continue;
                    };
                    if all.len() > MOST_TIMES {
                        self.too_many(it, all.len(), "times", MOST_TIMES);
                        continue;
                    }
                    for one in all {
                        let text = self.text(one.get("cron"), "cron").unwrap_or_default();
                        match Cron::read(&text) {
                            Ok(cron) => times.push((text, cron)),
                            Err(why) => self.wrong(one, why),
                        }
                        if one.get("timezone").is_some() {
                            self.note(one, false, "the times of a schedule are in UTC here");
                        }
                    }
                    On::Times(times)
                }
                "workflow_call" => {
                    let secrets = it.get("secrets").map(Node::pairs).unwrap_or_default();
                    let needed =
                        |it: &Node| it.get("required").is_some_and(|it| it.value() == true);
                    let secrets = secrets.iter().map(|(name, it)| (name.clone(), needed(it)));
                    let outputs = it.get("outputs").map(Node::pairs).unwrap_or_default();
                    let outputs = outputs
                        .iter()
                        .filter_map(|(name, it)| Some((name.clone(), it.get("value")?.text()?)));
                    out.called = Called {
                        inputs: self.inputs(it.get("inputs")),
                        secrets: secrets.collect(),
                        outputs: outputs.collect(),
                    };
                    On::Called
                }
                "workflow_run" => {
                    let types = self.texts(it.get("types"), "types");
                    let types = types.unwrap_or(vec!["requested".into(), "completed".into()]);
                    if types.iter().all(|one| one != "completed") {
                        self.note(
                            it,
                            false,
                            "a workflow only hears here that another is completed",
                        );
                    }
                    On::After {
                        workflows: self
                            .texts(it.get("workflows"), "workflows")
                            .unwrap_or_default(),
                        types,
                        branches: self.only(it, "branches"),
                    }
                }
                other => {
                    self.note(it, false, format!("{other} starts nothing here"));
                    continue;
                }
            };
            out.on.push(one);
        }
        if out.on.is_empty() && self.notes.is_empty() {
            self.wrong(on, "nothing starts this workflow");
        }
    }

    fn defaults(&mut self, node: Option<&Node>) -> Defaults {
        let run = node.and_then(|node| node.get("run"));
        Defaults {
            shell: self.text(run.and_then(|run| run.get("shell")), "a shell"),
            folder: self.text(run.and_then(|run| run.get("working-directory")), "a folder"),
        }
    }

    fn permissions(&mut self, node: Option<&Node>) -> Option<bool> {
        let node = node?;
        if node.get("id-token").and_then(Node::text).as_deref() == Some("write") {
            let text = "there are no tokens here for signing in at a cloud (`id-token`)";
            self.note(node, false, text);
        }
        for (name, it) in node.pairs() {
            let known = ["contents", "id-token"].contains(&&**name);
            if !known && it.text().as_deref() == Some("write") {
                let text = format!("nobody can write {name} with the key of a run here");
                self.note(it, false, text);
            }
        }
        Some(match &node.it {
            It::One(all) => *all == "write-all",
            _ => node.get("contents").and_then(Node::text).as_deref() == Some("write"),
        })
    }

    fn caches(&mut self, node: Option<&Node>) -> Option<Caches> {
        let node = node?;
        let (reads, writes) = match node.text().as_deref() {
            Some("read") => (true, false),
            Some("write") => (true, true),
            Some("write-only") => (false, true),
            Some("none") => (false, false),
            _ => {
                self.wrong(node, "cache-mode is read, write, write-only or none");
                return None;
            }
        };
        Some(Caches { reads, writes })
    }

    fn concurrency(&mut self, node: Option<&Node>) -> Option<Concurrency> {
        let node = node?;
        if let It::One(_) = &node.it {
            return Some(Concurrency {
                group: self.text(Some(node), "concurrency")?,
                ..Concurrency::default()
            });
        }
        self.known(
            node,
            "concurrency",
            &["group", "cancel-in-progress", "queue"],
        );
        let group = self.text(node.get("group"), "a group");
        if group.is_none() {
            self.wrong(node, "concurrency needs a group");
        }
        Some(Concurrency {
            group: group?,
            cancel: node
                .get("cancel-in-progress")
                .map(Node::value)
                .unwrap_or_default(),
            all: node.get("queue").and_then(Node::text).as_deref() == Some("max"),
        })
    }

    fn container(&mut self, node: &Node) -> Container {
        if let It::One(_) = &node.it {
            return Container {
                image: node.text().unwrap_or_default(),
                ..Container::default()
            };
        }
        self.known(node, "a container", CONTAINER);
        let image = self.text(node.get("image"), "an image");
        if image.is_none() {
            self.wrong(node, "a container needs an image");
        }
        let login = node.get("credentials").map(|it| {
            let mut text = |name| self.text(it.get(name), name).unwrap_or_default();
            (text("username"), text("password"))
        });
        let it = Container {
            image: image.unwrap_or_default(),
            login,
            env: self.pairs(node.get("env"), "env"),
            ports: self.texts(node.get("ports"), "ports").unwrap_or_default(),
            volumes: self
                .texts(node.get("volumes"), "volumes")
                .unwrap_or_default(),
            options: self
                .text(node.get("options"), "options")
                .unwrap_or_default(),
            entrypoint: self.text(node.get("entrypoint"), "an entrypoint"),
            command: self.text(node.get("command"), "a command"),
        };
        for why in crate::contained::refused(&it) {
            self.wrong(node, why);
        }
        it
    }

    fn step(&mut self, node: &Node) -> Step {
        self.known(node, "a step", STEP);
        let mut text = |name| self.text(node.get(name), name);
        let step = Step {
            id: text("id"),
            name: text("name"),
            when: text("if"),
            run: text("run"),
            uses: text("uses"),
            shell: text("shell"),
            folder: text("working-directory"),
            with: self.pairs(node.get("with"), "with"),
            env: self.pairs(node.get("env"), "env"),
            may_fail: node
                .get("continue-on-error")
                .map(Node::value)
                .unwrap_or_default(),
            limit: node
                .get("timeout-minutes")
                .map(Node::value)
                .unwrap_or_default(),
            background: node.get("background").is_some_and(|it| it.value() == true),
            waits: match (node.get("wait"), node.get("wait-all")) {
                (None, None) => None,
                (None, Some(_)) => Some(vec![]),
                (some, _) => self.texts(some, "wait"),
            },
            cancels: self.text(node.get("cancel"), "cancel"),
            line: node.line,
        };
        match (&step.run, &step.uses) {
            (None, None) if step.waits.is_some() || step.cancels.is_some() => {}
            (None, None) => self.wrong(node, "a step needs `run` or `uses`"),
            (Some(_), Some(_)) => self.wrong(node, "a step has `run` or `uses`, and not both"),
            (None, Some(uses)) => {
                if let Err(why) = Uses::read(uses) {
                    self.wrong(node, why);
                }
            }
            _ => {}
        }
        step
    }

    fn steps(&mut self, node: Option<&Node>) -> Vec<Step> {
        let Some(node) = node else { return vec![] };
        let It::List(all) = &node.it else {
            self.wrong(node, "steps are a list");
            return vec![];
        };
        if all.len() > MOST_STEPS {
            self.too_many(node, all.len(), "steps", MOST_STEPS);
            return vec![];
        }
        let mut steps = Vec::new();
        for one in all {
            let Some(group) = one.get("parallel") else {
                steps.push(self.step(one));
                continue;
            };
            // The same as a few steps in the background, and one that waits for them.
            let It::List(inside) = &group.it else {
                self.wrong(group, "parallel is a list of steps");
                continue;
            };
            let mut ids = Vec::new();
            for (at, one) in inside.iter().enumerate() {
                let mut step = self.step(one);
                let id = step.id.clone();
                let id = id.unwrap_or_else(|| format!("_{}_{at}", group.line));
                ids.push(id.clone());
                (step.id, step.background) = (Some(id), true);
                steps.push(step);
            }
            steps.push(Step {
                name: Some("Wait for these steps".into()),
                waits: Some(ids),
                line: group.line,
                ..Step::default()
            });
        }
        let (mut known, mut behind) = (BTreeSet::new(), BTreeSet::new());
        for step in &steps {
            let node = Node {
                line: step.line,
                it: It::One(Value::Null),
            };
            for id in step.waits.iter().flatten().chain(&step.cancels) {
                if !behind.contains(&id.to_lowercase()) {
                    self.wrong(
                        &node,
                        format!("no step before it runs in the background as {id}"),
                    );
                }
            }
            if let Some(id) = &step.id {
                if !known.insert(id.to_lowercase()) {
                    self.wrong(&node, format!("two steps have the id {id}"));
                }
                if step.background {
                    behind.insert(id.to_lowercase());
                }
            }
        }
        steps
    }

    fn job(&mut self, id: &str, node: &Node) -> Job {
        self.known(node, "a job", JOB);
        let strategy = node.get("strategy");
        let of_strategy = |name| strategy.and_then(|it| it.get(name));
        let services = node.get("services").map(Node::pairs).unwrap_or_default();
        let services = services
            .iter()
            .map(|(name, it)| (name.clone(), self.container(it)));
        let services = services.collect();
        let value = |name| node.get(name).map(Node::value).unwrap_or_default();
        let mut job = Job {
            id: id.to_owned(),
            line: node.line,
            name: self.text(node.get("name"), "a name"),
            needs: self.texts(node.get("needs"), "needs").unwrap_or_default(),
            when: self.text(node.get("if"), "if"),
            runs_on: value("runs-on"),
            pushes: self.permissions(node.get("permissions")),
            caches: self.caches(node.get("cache-mode")),
            container: node.get("container").map(|it| self.container(it)),
            services,
            env: self.pairs(node.get("env"), "env"),
            defaults: self.defaults(node.get("defaults")),
            outputs: self.pairs(node.get("outputs"), "outputs"),
            matrix: of_strategy("matrix").map(Node::value).unwrap_or_default(),
            order: of_strategy("matrix").map(order).unwrap_or_default(),
            fail_fast: of_strategy("fail-fast")
                .map(Node::value)
                .unwrap_or(true.into()),
            at_once: of_strategy("max-parallel")
                .map(Node::value)
                .unwrap_or_default(),
            limit: value("timeout-minutes"),
            may_fail: value("continue-on-error"),
            concurrency: self.concurrency(node.get("concurrency")),
            steps: self.steps(node.get("steps")),
            calls: None,
            raw: node.value(),
        };
        if job.container.as_ref().is_some_and(|it| it.image.is_empty()) {
            job.container = None;
        }
        if let Some(it) = node.get("environment") {
            let text = "an environment has no rules, no reviewers and no secrets of its own here. \
                        A secret says which branches it is for";
            self.note(it, false, text);
        }
        if node
            .get("runs-on")
            .is_some_and(|it| it.get("group").is_some())
        {
            self.note(
                node,
                false,
                "there are no groups of runners here. Only labels count",
            );
        }
        if let Some(uses) = self.text(node.get("uses"), "uses") {
            if let Some(steps) = node.get("steps") {
                self.wrong(steps, "a job has `uses` or `steps`, and not both");
            }
            match Uses::read(&uses) {
                Ok(Uses::Here(_) | Uses::Same(_) | Uses::There { .. }) => {}
                Ok(Uses::Image(_)) => self.wrong(node, "a job cannot use an image like this"),
                Err(why) => self.wrong(node, why),
            }
            let secrets = node.get("secrets");
            let inherit = secrets.and_then(Node::text).as_deref() == Some("inherit");
            let with = node.get("with").map(Node::pairs).unwrap_or_default();
            job.calls = Some(Calls {
                uses,
                with: with
                    .iter()
                    .map(|(name, it)| (name.clone(), it.value()))
                    .collect(),
                secrets: (!inherit).then(|| self.pairs(secrets, "secrets")),
            });
        } else {
            if job.steps.is_empty() {
                self.wrong(node, "this job has no steps");
            }
            if job.runs_on.is_null() {
                self.wrong(node, "this job does not say where it runs (`runs-on`)");
            }
        }
        job
    }

    /// Whether every job that another one waits for is there, and none waits for
    /// itself.
    fn order(&mut self, jobs: &[Job], node: &Node) {
        let all: HashMap<&str, &Job> = jobs.iter().map(|job| (&*job.id, job)).collect();
        for job in jobs {
            self.job = Some(job.id.clone());
            for need in &job.needs {
                if !all.contains_key(&**need) {
                    let line = Node {
                        line: job.line,
                        ..node.clone()
                    };
                    self.wrong(&line, format!("it needs {need}, and there is no such job"));
                }
            }
        }
        self.job = None;
        let mut done: BTreeSet<&str> = BTreeSet::new();
        loop {
            let fits = |need: &String| done.contains(&**need) || !all.contains_key(&**need);
            let next: Vec<&str> = jobs
                .iter()
                .filter(|job| !done.contains(&*job.id) && job.needs.iter().all(fits))
                .map(|job| &*job.id)
                .collect();
            if next.is_empty() {
                break;
            }
            done.extend(next);
        }
        if let Some(job) = jobs.iter().find(|job| !done.contains(&*job.id)) {
            self.job = Some(job.id.clone());
            let line = Node {
                line: job.line,
                ..node.clone()
            };
            self.wrong(&line, "it waits for a job that waits for it");
            self.job = None;
        }
    }
}

/// Reads a workflow. What is wrong with it is in its [notes](Workflow::notes). An
/// error is only for a file that is no YAML at all.
pub fn workflow(text: &str) -> Result<Workflow, Broken> {
    let node = yaml::read(text)?;
    let mut reader = Reader {
        notes: vec![],
        job: None,
    };
    let mut out = Workflow::default();
    reader.known(&node, "a workflow", WORKFLOW);
    out.name = reader.text(node.get("name"), "a name");
    out.run_name = reader.text(node.get("run-name"), "run-name");
    match node.get("on") {
        Some(on) => reader.on(on, &mut out),
        None => reader.wrong(&node, "it does not say when it runs (`on`)"),
    }
    out.env = reader.pairs(node.get("env"), "env");
    out.defaults = reader.defaults(node.get("defaults"));
    out.pushes = reader.permissions(node.get("permissions"));
    out.caches = reader.caches(node.get("cache-mode"));
    out.concurrency = reader.concurrency(node.get("concurrency"));
    let others = node.pairs().iter().filter(|(name, _)| name != "jobs");
    others.for_each(|(_, it)| reader.expressions(it));
    let jobs = node.get("jobs");
    let mut all = jobs.map(Node::pairs).unwrap_or_default();
    if let Some(node) = jobs.filter(|_| all.len() > MOST_JOBS) {
        reader.too_many(node, all.len(), "jobs", MOST_JOBS);
        all = &all[..MOST_JOBS];
    }
    for (id, it) in all {
        reader.job = Some(id.clone());
        let fine = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if !id.chars().all(fine) || !id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            reader.wrong(it, format!("{id} cannot be the name of a job"));
        }
        let job = reader.job(id, it);
        reader.expressions(it);
        out.jobs.push(job);
    }
    reader.job = None;
    if out.jobs.is_empty() {
        reader.wrong(&node, "it has no jobs");
    }
    reader.order(&out.jobs, &node);
    out.notes = reader.notes;
    out.notes.sort_by_key(|note| (note.line, !note.stops));
    Ok(out)
}

/// Reads the `action.yml` of something ready-made.
pub fn action(text: &str) -> Result<Action, Broken> {
    let node = yaml::read(text)?;
    let mut reader = Reader {
        notes: vec![],
        job: None,
    };
    let inputs = node.get("inputs").map(Node::pairs).unwrap_or_default();
    let default = |it: &Node| it.get("default").and_then(Node::text);
    let inputs = inputs.iter().map(|(name, it)| (name.clone(), default(it)));
    let inputs = inputs.collect();
    let outputs = node.get("outputs").map(Node::pairs).unwrap_or_default();
    let outputs = outputs
        .iter()
        .filter_map(|(name, it)| Some((name.clone(), it.get("value")?.text()?)));
    let outputs = outputs.collect();
    let runs = node.get("runs").ok_or(Broken {
        line: node.line,
        why: "it does not say how it runs (`runs`)".into(),
    })?;
    let mut text = |name| reader.text(runs.get(name), name);
    let using = text("using").unwrap_or_default();
    let when = |what: Option<String>, when: Option<String>| {
        what.map(|what| (what, when.unwrap_or("always()".into())))
    };
    let wrong = |why: String| Broken {
        line: runs.line,
        why,
    };
    let runs = match &*using {
        "composite" => Runs::Steps(reader.steps(runs.get("steps"))),
        "docker" => Runs::Docker {
            image: text("image").unwrap_or_default(),
            entrypoint: text("entrypoint"),
            post: when(text("post-entrypoint"), text("post-if")),
            args: reader.texts(runs.get("args"), "args").unwrap_or_default(),
            env: reader.pairs(runs.get("env"), "env"),
        },
        node if node.starts_with("node") => Runs::Node {
            main: text("main").ok_or_else(|| wrong("it has no `main`".into()))?,
            pre: when(text("pre"), text("pre-if")),
            post: when(text("post"), text("post-if")),
        },
        other => return Err(wrong(format!("nobody here knows how to run {other:?}"))),
    };
    if let Some(note) = reader.notes.iter().find(|note| note.stops) {
        return Err(Broken {
            line: note.line,
            why: note.text.clone(),
        });
    }
    Ok(Action {
        name: node.get("name").and_then(Node::text).unwrap_or_default(),
        inputs,
        outputs,
        runs,
    })
}

/// What `uses` can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Uses {
    /// A folder or a file, in what the job has checked out.
    Here(String),
    /// The same in the project that this stands in, at the commit it is from. Nothing
    /// has to be checked out for it.
    Same(String),
    /// Something of a project at GitHub.
    There {
        /// `owner/name`.
        project: String,
        /// Where in there.
        path: String,
        /// A branch, a tag or a commit.
        at: String,
    },
    /// An image of a container.
    Image(String),
}

impl Uses {
    /// Reads it.
    pub fn read(text: &str) -> Result<Self, String> {
        let steps_out = |path: &str| path.split('/').any(|step| step == "..");
        if let Some(image) = text.strip_prefix("docker://") {
            return Ok(Self::Image(image.into()));
        }
        let same = text.strip_prefix("$/");
        if let Some(path) = same.or(text.strip_prefix("./")) {
            let path = path.trim_end_matches('/');
            return match steps_out(path) {
                true => Err(format!("{text} leads out of the repository")),
                false if same.is_some() => Ok(Self::Same(path.into())),
                false => Ok(Self::Here(path.into())),
            };
        }
        let wrong = || {
            format!(
                "{text:?} names nothing. It is written like actions/checkout@v4, ./folder or docker://image"
            )
        };
        let (what, at) = text.split_once('@').ok_or_else(wrong)?;
        let mut parts = what.splitn(3, '/');
        let (Some(owner), Some(name)) = (parts.next(), parts.next()) else {
            return Err(wrong());
        };
        let fine = |text: &str| {
            let sign = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
            !text.is_empty() && !text.starts_with('.') && text.chars().all(sign)
        };
        let odd = |c: char| c.is_whitespace() || c.is_control() || "?*[]~^:\\".contains(c);
        let path = parts.next().unwrap_or("").trim_end_matches('/');
        if !fine(owner) || !fine(name) || at.is_empty() || at.contains(odd) || steps_out(path) {
            return Err(wrong());
        }
        Ok(Self::There {
            project: format!("{owner}/{name}"),
            path: path.into(),
            at: at.into(),
        })
    }
}

/// Everything that the expressions in something ask for, such as `secrets.TOKEN`.
pub fn asks(value: &Value) -> BTreeSet<String> {
    fn collect(value: &Value, out: &mut BTreeSet<String>) {
        match value {
            Value::String(text) if text.contains("${{") => {
                for piece in fill::pieces(text).unwrap_or_default() {
                    if let Piece::Expr(one) = piece {
                        out.extend(Expr::asks(&one));
                    }
                }
            }
            Value::Array(all) => all.iter().for_each(|one| collect(one, out)),
            Value::Object(all) => {
                for (name, one) in all {
                    collect(&Value::String(name.clone()), out);
                    match one {
                        Value::String(text) if name == "if" => {
                            out.extend(fill::condition(text).iter().flat_map(Expr::asks));
                        }
                        one => collect(one, out),
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    collect(value, &mut out);
    out
}

/// The secrets that something names. `None` if it can use any of them, because it
/// takes all or works out the name.
pub fn secrets(of: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for ask in of {
        match ask.strip_prefix("secrets.") {
            Some(name) if name != "*" && !name.is_empty() => {
                let name = name.split('.').next().unwrap_or(name);
                out.insert(name.to_uppercase());
            }
            Some(_) => return None,
            None if ask == "secrets" => return None,
            None => {}
        }
    }
    Some(out)
}
