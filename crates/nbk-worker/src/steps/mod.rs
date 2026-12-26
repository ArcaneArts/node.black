//! Running a job with steps: one of a workflow, written the way GitHub Actions wants it.
//!
//! This is a part of the keeper, so it ends with everything it started when the program
//! that started it does. The server has worked out what can be known before the job
//! begins. What is left here are the texts of the steps, which can ask for what an
//! earlier step said.
//!
//! What a step can do here is not decided by what is in the workflow. A container never
//! gets a folder of this computer or a way to Docker, whatever it asks for, and a
//! command on the computer itself is kept away from the key like every other one.

mod docker;
mod ear;
pub(crate) mod listen;
mod look;
mod place;
mod ready;

use crate::Result;
use crate::jobs::files;
use crate::jobs::keeper::{Steps, Stop, Task, Until, WORK};
use docker::Docker;
use ear::{Ear, Mouth};
use look::Look;
use nbk_link::words::jobs::Ended;
use nbk_workflow::expr::{is_yes, shown};
use nbk_workflow::fill;
use nbk_workflow::read::{Pairs, Step};
use nbk_workflow::said::{Mark, pairs};
use nbk_workflow::script::{Done, End, FILE, Report, Script};
use place::{Contained, Here, Place, next, take_pipe};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Where the report of a job is, in its folder.
pub(crate) const REPORT: &str = "report.json";
/// How often to look whether something has ended.
const LOOK: Duration = Duration::from_millis(40);
/// How long something may take to end by itself once it was asked to.
const GENTLY: Duration = Duration::from_secs(5);
/// How long the steps that run in any case may take after a job was ended, and after it
/// took too long. Whoever started us waits a little longer than the first.
const LAST_STEPS: Duration = Duration::from_secs(15);
const LAST_STEPS_LATE: Duration = Duration::from_secs(60);
/// How long to listen to what a step prints once it is over.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// How deep something ready-made can use something else.
const DEEPEST: usize = 10;
/// How many steps can run beside each other.
const BESIDE: usize = 10;
/// The most that is kept of what steps say for the page of the run.
const LONGEST_SUMMARY: usize = 1 << 20;
const MOST_MARKS: usize = 200;
/// The most that a job can give to later ones, the same as at GitHub.
const LONGEST_OUTPUTS: usize = 1 << 20;

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

/// One job on its way.
struct Shop {
    conf: Steps,
    folder: std::path::PathBuf,
    script: Script,
    place: Place,
    workspace: String,
    fixed: BTreeMap<String, Value>,
    /// What every step has in its environment.
    env: BTreeMap<String, String>,
    /// More for what is ready-made, such as the key to where caches are.
    keys: BTreeMap<String, String>,
    mouth: Mutex<Mouth>,
    marks: Mutex<Vec<Mark>>,
    summary: Mutex<String>,
    /// Why everything has to end, and until when.
    stop: Mutex<Option<(Stop, Instant)>>,
    /// What was unpacked already.
    unpacked: Mutex<BTreeSet<String>>,
    /// What runs JavaScript.
    node: Mutex<Option<Vec<String>>>,
}

/// What came of a step.
#[derive(Debug, Clone, Default)]
struct Came {
    end: End,
    env: Vec<(String, String)>,
    path: Vec<String>,
    outputs: Vec<(String, String)>,
    /// The names of those that have words of somebody else in them.
    foreign: Vec<String>,
    /// What something ready-made wants to know again at the end.
    state: Vec<(String, String)>,
    after: Vec<After>,
}

/// Something to do after the last step.
#[derive(Debug, Clone)]
struct After {
    name: String,
    when: String,
    env: BTreeMap<String, String>,
    does: Does,
}

#[derive(Debug, Clone)]
enum Does {
    Node(String),
    Docker { image: String, entrypoint: String },
}

/// What is started for a step.
enum What<'a> {
    /// A program, where all steps run.
    Command(&'a [String]),
    /// A container of its own.
    Container {
        image: &'a str,
        entrypoint: Option<&'a str>,
        args: &'a [String],
    },
}

/// What the wait for a step may be cut short by.
#[derive(Clone, Default)]
struct Limits {
    end: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Came {
    fn failed() -> Self {
        Self {
            end: End::Failure,
            ..Self::default()
        }
    }
}

fn ended(why: String, never_began: bool) -> Ended {
    Ended {
        why: Some(why),
        never_began,
        ..Ended::default()
    }
}

/// Does the job. Everything it started is gone when this comes back.
pub(crate) fn run(task: &Task, conf: &Steps, until: &Until) -> Ended {
    let mut docker = Docker {
        program: conf.program.clone(),
        label: conf.label.clone(),
        name: conf.name.clone(),
        cores: conf.cores,
        memory: conf.memory,
        gateway: conf.gateway.clone(),
        desk: task.folder.join("desk"),
    };
    if !conf.program.is_empty() {
        // On a Mac, containers are in a machine of their own, which often has less than
        // the Mac. Docker refuses one that wants more than there is.
        let there = docker.asks(&["info", "--format", "{{.NCPU}}"]);
        let there = there.and_then(|text| text.parse::<u32>().ok());
        docker.cores = docker.cores.min(there.unwrap_or(docker.cores)).max(1);
    }
    let done = with_docker(task, conf, &docker, until);
    if !conf.program.is_empty() {
        docker.clear();
    }
    done.unwrap_or_else(|why| ended(why, true))
}

fn with_docker(task: &Task, conf: &Steps, docker: &Docker, until: &Until) -> Result<Ended> {
    let words = |e: std::io::Error| e.to_string();
    let work = task.folder.join(WORK).canonicalize().map_err(words)?;
    let script =
        std::fs::read(work.join(FILE)).map_err(|e| format!("what to do is missing: {e}"))?;
    let mut script: Script = serde_json::from_slice(&script).map_err(|e| e.to_string())?;
    // What is in there can be secret, and what strangers packed is opened in it.
    crate::jobs::new_folder(&docker.desk).map_err(words)?;

    let secrets: Map<String, Value> = conf
        .secrets
        .iter()
        .map(|(n, v)| (n.clone(), json!(v)))
        .collect();
    let mut hidden: Vec<String> = conf.secrets.values().cloned().collect();
    hidden.extend(conf.door.iter().map(|(_, key)| key.clone()));
    let mut fixed = std::mem::take(&mut script.contexts);
    let mut secrets = secrets;
    if let Some((_, key)) = &conf.door {
        secrets.insert("GITHUB_TOKEN".into(), json!(key));
        secrets.insert("github_token".into(), json!(key));
    }
    fixed.insert("secrets".into(), Value::Object(secrets));

    if script.container.is_none() && !conf.commands {
        return Err(
            "this computer does not run commands without a container for this person".into(),
        );
    }
    let needs_docker = script.container.is_some() || !script.services.is_empty();
    if needs_docker && conf.program.is_empty() {
        return Err("containers are switched off on this computer, or nothing runs them".into());
    }
    let mouth = Mouth::new(hidden);
    let place = Place::Here(Here {
        top: work.clone(),
        hide: conf.hide.clone(),
        user: conf.user,
        path: std::env::var("PATH").unwrap_or_default(),
    });
    let mut shop = Shop {
        conf: conf.clone(),
        folder: task.folder.clone(),
        workspace: String::new(),
        place,
        fixed,
        env: BTreeMap::new(),
        keys: BTreeMap::new(),
        mouth: Mutex::new(mouth),
        marks: Mutex::default(),
        summary: Mutex::default(),
        stop: Mutex::default(),
        unpacked: Mutex::default(),
        node: Mutex::default(),
        script,
    };
    // It says what somebody wrote for a container, and that can have a secret in it.
    let ready = shop.get_ready(docker, until);
    ready.map_err(|why| hold(&shop.mouth).masked(&why))?;
    let report = shop.all(until);
    let text = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    // Not through a link: a step may be the same account, and point this at the key.
    let mut file = files::make(&task.folder.join(REPORT)).map_err(words)?;
    std::io::Write::write_all(&mut file, &text).map_err(words)?;
    let too_long = matches!(*hold(&shop.stop), Some((Stop::TooLong, _)));
    let failed = report
        .steps
        .iter()
        .find(|step| step.end == End::Failure && !step.forgiven);
    Ok(Ended {
        code: (!too_long && report.end != End::Cancelled)
            .then_some(i32::from(report.end != End::Success)),
        why: match report.end {
            End::Success => None,
            _ if too_long => Some(format!(
                "it took longer than {} minutes",
                task.limit.as_secs().div_ceil(60)
            )),
            End::Cancelled => Some("it was ended".into()),
            _ => failed.map(|step| format!("{} failed", step.name)),
        },
        too_long,
        never_began: false,
    })
}

impl Shop {
    /// Makes the containers and the folders, and what never changes.
    fn get_ready(&mut self, docker: &Docker, until: &Until) -> Result<()> {
        let look = self.look();
        let container = self.script.container.clone();
        let container = container.map(|of| self.filled(&of, &look)).transpose()?;
        let mut services = Vec::new();
        for (id, of) in &self.script.services {
            let of = self.filled(of, &look)?;
            // An expression can leave one out.
            if !of.image.is_empty() {
                services.push((id.clone(), of));
            }
        }
        drop(look);
        let say = |text: String| hold(&self.mouth).say(None, &text);
        let mut job = json!({ "services": {}, "container": {} });
        if let Some(of) = &container {
            say(format!("##[group]Getting {} ready", of.image));
            docker.for_steps(of, self.conf.door.as_ref().map(|(port, _)| *port))?;
            let ask = "printf '%s\\n%s\\n%s:%s\\n' \"$PATH\" \"$HOME\" \"$(id -u)\" \"$(id -g)\"";
            let said = docker.asks(&["exec", &docker.name, "sh", "-c", ask]);
            let said =
                said.ok_or("there is no `sh` in the container for the steps, and they need one")?;
            let mut said = said.lines().map(str::to_owned);
            self.place = Place::Contained(Contained {
                docker: docker.clone(),
                name: docker.name.clone(),
                path: said.next().unwrap_or_default(),
                home: said.next().unwrap_or("/root".into()),
                user: said.next().unwrap_or("0:0".into()),
                desk: docker.desk.clone(),
            });
            job["container"] = json!({ "id": docker.name, "network": docker.name });
        }
        let beside = (container.is_some() && self.script.machine).then_some(&*docker.name);
        for (id, of) in &services {
            say(format!("Starting the service {id} from {}", of.image));
            let name = docker.service(id, of, beside, container.is_none())?;
            let ports: Map<String, Value> = match container.is_none() {
                true => docker
                    .ports(&name)
                    .into_iter()
                    .map(|(a, b)| (a, json!(b)))
                    .collect(),
                false => of
                    .ports
                    .iter()
                    .map(|port| {
                        let port = port.split('/').next().unwrap_or(port);
                        let port = port.rsplit(':').next().unwrap_or(port);
                        (port.to_owned(), json!(port))
                    })
                    .collect(),
            };
            job["services"][id] = json!({ "id": name, "network": docker.name, "ports": ports });
        }
        for (id, _) in &services {
            let name = job["services"][id]["id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let stopped = || until.wait().is_some();
            if let Err(why) = docker.is_well(id, &name, &stopped) {
                let said = docker
                    .asks(&["logs", "--tail", "50", &name])
                    .unwrap_or_default();
                say(said);
                return Err(why);
            }
        }
        if container.is_some() {
            say("##[endgroup]".into());
        }

        let top = self.place.top();
        let repository = match self.script.repository.split_once('/') {
            Some((_, name)) if !name.is_empty() => name.to_owned(),
            _ => "work".into(),
        };
        self.workspace = format!("{top}/{repository}/{repository}");
        let folder = |name: &str| format!("{top}/{name}");
        let mut folders = vec![self.workspace.clone()];
        folders.extend(["_temp", "_actions", "_tool", "_github", "_home"].map(&folder));
        self.place.folders(&folders)?;
        let event = folder("_github/event.json");
        let github = self.fixed.get("github").cloned().unwrap_or_default();
        let text = serde_json::to_vec_pretty(&github["event"]).unwrap_or_default();
        self.place.write(&[(event.clone(), text)])?;
        self.fixed.insert("job".into(), job);
        self.surroundings(&github, &event, &folder);
        Ok(())
    }

    /// The variables that every step has, and `runner`.
    fn surroundings(&mut self, github: &Value, event: &str, folder: &dyn Fn(&str) -> String) {
        let arch = if cfg!(target_arch = "aarch64") {
            "ARM64"
        } else {
            "X64"
        };
        let runner = json!({
            "name": self.conf.computer,
            "os": self.place.system(),
            "arch": arch,
            "temp": folder("_temp"),
            "tool_cache": folder("_tool"),
            "workspace": folder(""),
            "environment": "self-hosted",
            "debug": "",
        });
        let mut env = BTreeMap::from([("CI".to_owned(), "true".to_owned())]);
        env.insert("GITHUB_ACTIONS".into(), "true".into());
        for name in ["name", "os", "arch", "temp", "tool_cache", "environment"] {
            env.insert(
                format!("RUNNER_{}", name.to_uppercase()),
                shown(&runner[name]),
            );
        }
        for name in [
            "actor",
            "actor_id",
            "base_ref",
            "event_name",
            "head_ref",
            "job",
            "ref",
            "ref_name",
            "ref_protected",
            "ref_type",
            "repository",
            "repository_id",
            "repository_owner",
            "repository_owner_id",
            "retention_days",
            "run_attempt",
            "run_id",
            "run_number",
            "sha",
            "triggering_actor",
            "workflow",
            "workflow_ref",
            "workflow_sha",
            "server_url",
            "api_url",
            "graphql_url",
        ] {
            env.insert(
                format!("GITHUB_{}", name.to_uppercase()),
                shown(&github[name]),
            );
        }
        env.insert("GITHUB_WORKSPACE".into(), self.workspace.clone());
        env.insert("GITHUB_EVENT_PATH".into(), event.into());
        if let Place::Contained(it) = &self.place {
            // What the image says itself is right for a machine. A container that a job
            // names has a home of its own at GitHub.
            let home = if self.script.machine {
                it.home.clone()
            } else {
                folder("_home")
            };
            env.insert("HOME".into(), home);
        }
        let mut more = BTreeMap::new();
        if let Some((port, key)) = &self.conf.door {
            let door = format!("http://{}:{port}", docker::DOOR);
            // Programs ask there. The address in `github.server_url` is the one for people.
            env.insert("GITHUB_SERVER_URL".into(), door.clone());
            env.insert("GITHUB_API_URL".into(), format!("{door}/api/v3"));
            env.insert("GITHUB_GRAPHQL_URL".into(), format!("{door}/api/graphql"));
            for name in [
                "ACTIONS_RUNTIME_URL",
                "ACTIONS_RESULTS_URL",
                "ACTIONS_CACHE_URL",
            ] {
                self.keys.insert(name.into(), format!("{door}/"));
            }
            self.keys
                .insert("ACTIONS_RUNTIME_TOKEN".into(), key.clone());
            more.insert("token", key.clone());
            more.insert("api_url", format!("{door}/api/v3"));
            more.insert("graphql_url", format!("{door}/api/graphql"));
        }
        if let Some(mode) = github.get("cache_mode").and_then(Value::as_str) {
            self.keys.insert("ACTIONS_CACHE_MODE".into(), mode.into());
        }
        more.insert("workspace", self.workspace.clone());
        more.insert("event_path", event.into());
        if let Some(Value::Object(github)) = self.fixed.get_mut("github") {
            github.extend(
                more.into_iter()
                    .map(|(name, value)| (name.to_owned(), json!(value))),
            );
        }
        self.fixed.insert("runner".into(), runner);
        self.env = env;
    }

    fn look(&self) -> Look<'_> {
        Look {
            place: &self.place,
            fixed: &self.fixed,
            foreign: self.script.foreign.iter().cloned().collect(),
            env: BTreeMap::new(),
            steps: Map::new(),
            inputs: None,
            more: BTreeMap::new(),
            so_far: End::Success,
            workspace: self.workspace.clone(),
        }
    }

    fn filled(
        &self,
        of: &nbk_workflow::read::Container,
        look: &Look,
    ) -> Result<nbk_workflow::read::Container> {
        let text = |text: &String| fill::text(text, look);
        let all = |all: &[String]| all.iter().map(text).collect::<Result<Vec<_>>>();
        let env = of
            .env
            .iter()
            .map(|(name, value)| Ok((name.clone(), text(value)?)));
        let login = of
            .login
            .as_ref()
            .map(|(user, password)| Ok::<_, String>((text(user)?, text(password)?)));
        Ok(nbk_workflow::read::Container {
            image: text(&of.image)?.trim_start_matches("docker://").to_owned(),
            login: login.transpose()?.filter(|(user, _)| !user.is_empty()),
            env: env.collect::<Result<_>>()?,
            ports: all(&of.ports)?,
            volumes: all(&of.volumes)?,
            options: text(&of.options)?,
            entrypoint: of.entrypoint.as_ref().map(text).transpose()?,
            command: of.command.as_ref().map(text).transpose()?,
        })
    }

    /// Waits a moment. Only the one that has the pipe hears that all of it has to end,
    /// and tells the others.
    fn moment(&self, until: Option<&Until>) {
        // Asked first, because the lock must not be held in there.
        let goes_on = self.stopped().is_none();
        if let Some(until) = until.filter(|_| goes_on) {
            if let Some(why) = until.wait() {
                let left = match why {
                    Stop::Now => Duration::ZERO,
                    Stop::LetGo => LAST_STEPS,
                    Stop::TooLong => LAST_STEPS_LATE,
                };
                hold(&self.stop).get_or_insert((why, Instant::now() + left));
            }
            return;
        }
        std::thread::sleep(LOOK);
    }

    fn stopped(&self) -> Option<Instant> {
        hold(&self.stop).map(|(_, end)| end)
    }

    /// All steps, and what comes after them.
    fn all(&self, until: &Until) -> Report {
        let mut look = self.look();
        let mut report = Report::default();
        for all in &self.script.env {
            if let Err(why) = set_all(&mut look, all) {
                self.wrong(0, &why);
                report.end = End::Failure;
                return self.finish(report, &look);
            }
        }
        let mut after: Vec<(usize, After)> = Vec::new();
        std::thread::scope(|scope| {
            // What runs beside the others: which step, how to end it, and what comes of it.
            let mut beside: Vec<(
                usize,
                Arc<AtomicBool>,
                std::thread::ScopedJoinHandle<'_, Came>,
            )> = vec![];
            for (at, step) in self.script.steps.iter().enumerate() {
                let began = now();
                let name = called(step, &look);
                if self.stopped().is_some() {
                    look.so_far = End::Cancelled;
                }
                let waits = step.waits.is_some() || step.cancels.is_some();
                let runs = match &step.when {
                    _ if waits => Ok(true),
                    None => Ok(look.so_far == End::Success),
                    Some(when) => fill::condition(when).and_then(|when| fill::holds(&when, &look)),
                };
                let mut done = Done {
                    name: name.clone(),
                    end: End::Skipped,
                    began,
                    ended: began,
                    ..Done::default()
                };
                let runs = runs.unwrap_or_else(|why| {
                    self.wrong(at, &why);
                    look.so_far = End::Failure;
                    done.end = End::Failure;
                    false
                });
                if !runs {
                    report.steps.push(done);
                    note(
                        &mut look,
                        step,
                        &Came {
                            end: report.steps[at].end,
                            ..Came::default()
                        },
                        false,
                    );
                    continue;
                }
                hold(&self.mouth).begins(at, &name);
                if step.background {
                    while beside
                        .iter()
                        .filter(|(_, _, running)| !running.is_finished())
                        .count()
                        >= BESIDE
                    {
                        self.moment(Some(until));
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    let (look, stop) = (look.clone(), cancel.clone());
                    let running =
                        scope.spawn(move || self.step(&look, step, at, 0, None, Some(stop)));
                    beside.push((at, cancel, running));
                    done.end = End::Success;
                    report.steps.push(done);
                    continue;
                }
                let mut came = Came::default();
                if waits {
                    let is = |other: usize, id: &String| {
                        let known = self.script.steps[other].id.as_ref();
                        known.is_some_and(|known| known.eq_ignore_ascii_case(id))
                    };
                    let wanted = |other: usize| match (&step.waits, &step.cancels) {
                        (_, Some(id)) => is(other, id),
                        (Some(ids), _) => ids.is_empty() || ids.iter().any(|id| is(other, id)),
                        _ => false,
                    };
                    let (these, others) =
                        beside.into_iter().partition(|(other, _, _)| wanted(*other));
                    beside = others;
                    let ends = step.cancels.is_some();
                    let end = self.join(these, ends, &mut look, &mut report, &mut after, until);
                    came.end = if ends { End::Success } else { end };
                } else {
                    came = self.step(&look, step, at, 0, Some(until), None);
                }
                let forgiven = came.end == End::Failure && may_fail(step, &look);
                after.extend(came.after.drain(..).map(|one| (at, one)));
                apply(&mut look, &came);
                note(&mut look, step, &came, forgiven);
                (done.end, done.forgiven, done.ended) = (came.end, forgiven, now());
                hold(&self.mouth).ends(at, came.end);
                report.steps.push(done);
                if came.end != End::Success && !forgiven && look.so_far == End::Success {
                    look.so_far = came.end;
                }
            }
            // Whatever still runs is waited for, as if the last step said so.
            if !beside.is_empty() {
                let end = self.join(beside, false, &mut look, &mut report, &mut after, until);
                if end != End::Success && look.so_far == End::Success {
                    look.so_far = end;
                }
            }
        });
        for (at, one) in after.into_iter().rev() {
            if self.stopped().is_some() {
                look.so_far = End::Cancelled;
            }
            let began = now();
            let holds = fill::condition(&one.when).and_then(|when| fill::holds(&when, &look));
            if !holds.unwrap_or(true) {
                continue;
            }
            let number = report.steps.len();
            hold(&self.mouth).begins(number, &one.name);
            let end = self.afterwards(&one, number, until);
            hold(&self.mouth).ends(number, end);
            if end != End::Success && look.so_far == End::Success {
                look.so_far = end;
            }
            let _ = at;
            report.steps.push(Done {
                name: one.name,
                end,
                began,
                ended: now(),
                ..Done::default()
            });
        }
        report.end = match self.stopped() {
            Some(_) => End::Cancelled,
            None => look.so_far,
        };
        self.finish(report, &look)
    }

    /// Waits for steps that run beside the others.
    #[allow(clippy::type_complexity, reason = "it is only this list")]
    fn join(
        &self,
        these: Vec<(
            usize,
            Arc<AtomicBool>,
            std::thread::ScopedJoinHandle<'_, Came>,
        )>,
        cancel: bool,
        look: &mut Look<'_>,
        report: &mut Report,
        after: &mut Vec<(usize, After)>,
        until: &Until,
    ) -> End {
        let mut end = End::Success;
        for (at, stop, running) in these {
            if cancel {
                stop.store(true, Ordering::Release);
            }
            while !running.is_finished() {
                self.moment(Some(until));
            }
            let mut came = running.join().unwrap_or_else(|_| Came::failed());
            let step = &self.script.steps[at];
            let forgiven = came.end == End::Failure && may_fail(step, look);
            if cancel {
                came.end = End::Cancelled;
            }
            after.extend(came.after.drain(..).map(|one| (at, one)));
            apply(look, &came);
            note(look, step, &came, forgiven);
            let done = &mut report.steps[at];
            (done.end, done.forgiven, done.ended) = (came.end, forgiven, now());
            hold(&self.mouth).ends(at, came.end);
            if came.end != End::Success && !forgiven {
                end = came.end;
            }
        }
        end
    }

    fn finish(&self, mut report: Report, look: &Look) -> Report {
        let mut long = 0;
        for (name, value) in &self.script.outputs {
            let found = fill::found(value, look);
            let foreign = found.as_ref().is_ok_and(|found| found.foreign);
            match found.map(|found| shown(&found.value)) {
                Ok(value) if value.is_empty() => {}
                // Outputs are kept with the run, for everybody who can open it.
                Ok(value) if hold(&self.mouth).hides(&value) => {
                    let text = format!("The output {name} has a secret in it, so it is left out.");
                    self.mark("warning", &text, 0);
                }
                Ok(value) if long + value.len() > LONGEST_OUTPUTS => {
                    let text = format!("The output {name} is too long, so it is left out.");
                    self.mark("warning", &text, 0);
                }
                Ok(value) => {
                    long += value.len();
                    if foreign {
                        report.foreign.push(name.clone());
                    }
                    report.outputs.push((name.clone(), value));
                }
                Err(why) => self.mark("warning", &format!("The output {name}: {why}"), 0),
            }
        }
        // An expression in the name of a step can come to a secret as well.
        for step in &mut report.steps {
            step.name = hold(&self.mouth).masked(&step.name);
        }
        report.marks = std::mem::take(&mut *hold(&self.marks));
        report.summary = hold(&self.mouth).masked(&hold(&self.summary));
        report
    }

    fn mark(&self, level: &str, text: &str, step: usize) {
        hold(&self.mouth).say(Some(step), &format!("##[{level}]{text}"));
        self.keep_mark(Mark {
            level: level.into(),
            text: text.into(),
            step,
            ..Mark::default()
        });
    }

    fn keep_mark(&self, mut mark: Mark) {
        let mouth = hold(&self.mouth);
        mark.text = mouth.masked(&mark.text).chars().take(4000).collect();
        mark.title = mark
            .title
            .map(|title| mouth.masked(&title).chars().take(200).collect());
        // A path in the repository, however the step wrote it.
        mark.path = mark.path.map(|path| {
            let path = mouth.masked(&path);
            let below = path.strip_prefix(&*self.workspace).unwrap_or(&path);
            let below = below.trim_start_matches("./").trim_start_matches('/');
            below.chars().take(1000).collect()
        });
        drop(mouth);
        let mut marks = hold(&self.marks);
        if marks.len() < MOST_MARKS {
            marks.push(mark);
        }
    }

    fn wrong(&self, step: usize, why: &str) {
        self.mark("error", why, step);
    }

    /// One step, or one of something ready-made.
    fn step(
        &self,
        look: &Look<'_>,
        step: &Step,
        at: usize,
        deep: usize,
        until: Option<&Until>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Came {
        let done = self.try_step(look, step, at, deep, until, cancel);
        done.unwrap_or_else(|why| {
            self.wrong(at, &why);
            Came::failed()
        })
    }

    fn try_step(
        &self,
        look: &Look<'_>,
        step: &Step,
        at: usize,
        deep: usize,
        until: Option<&Until>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Came> {
        if deep > DEEPEST {
            return Err("this uses something that uses something, without an end".into());
        }
        let mut look = look.clone();
        set_all(&mut look, &step.env)?;
        let minutes = fill::value(&step.limit, &look)?;
        let minutes = shown(&minutes)
            .parse::<f64>()
            .ok()
            .filter(|minutes| *minutes > 0.0);
        let limits = Limits {
            end: minutes
                .map(|minutes| Instant::now() + Duration::from_secs_f64(minutes.min(1e6) * 60.0)),
            cancel,
        };
        match (&step.run, &step.uses) {
            (Some(run), _) => self.script_step(&look, step, run, at, until, &limits),
            (None, Some(uses)) => self.ready_made(&look, step, uses, at, deep, until, &limits),
            _ => Ok(Came::default()),
        }
    }

    fn script_step(
        &self,
        look: &Look<'_>,
        step: &Step,
        run: &str,
        at: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        let shell = match step.shell.as_ref().or(self.script.defaults.shell.as_ref()) {
            Some(shell) => Some(fill::text(shell, look)?),
            None => None,
        };
        let (ending, args) = self.shell(shell.as_deref());
        let posix = matches!(
            args.first()
                .map(|first| first.rsplit('/').next().unwrap_or(first)),
            Some("bash" | "sh" | "dash" | "zsh")
        );
        let script = fill::script(run, look, posix)?;
        let number = next();
        let file = format!("{}/_temp/{number}{ending}", self.place.top());
        let folder = step
            .folder
            .as_ref()
            .or(self.script.defaults.folder.as_ref());
        let folder = folder.map(|folder| fill::text(folder, look)).transpose()?;
        let folder = match folder {
            Some(folder) if folder.starts_with('/') => folder,
            Some(folder) => format!("{}/{folder}", self.workspace),
            None => self.workspace.clone(),
        };
        let text = match (ending, cfg!(windows)) {
            (".ps1", _) => format!(
                "$ErrorActionPreference = 'stop'\n{}\nif ((Test-Path -LiteralPath variable:\\LASTEXITCODE)) {{ exit $LASTEXITCODE }}\n",
                script.text
            ),
            _ => script.text,
        };
        self.place.write(&[(file.clone(), text.into_bytes())])?;
        let args = args
            .iter()
            .map(|arg| arg.replace("{0}", &file))
            .collect::<Vec<_>>();
        {
            let mouth = &mut *hold(&self.mouth);
            mouth.say(Some(at), "##[group]What it runs");
            run.lines()
                .for_each(|line| mouth.say(Some(at), &format!("\u{1b}[36m{line}\u{1b}[0m")));
            mouth.say(Some(at), "##[endgroup]");
        }
        let mut env = look.env.clone();
        env.extend(script.env);
        self.runs(look, &What::Command(&args), env, &folder, at, until, limits)
    }

    /// The ending of a file for a shell, and how to run it.
    fn shell(&self, shell: Option<&str>) -> (&'static str, Vec<String>) {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let windows = matches!(self.place, Place::Here(_)) && cfg!(windows);
        match shell {
            None if windows => (".ps1", words("pwsh -command . '{0}'")),
            None if self.place.asks(&["bash", "-c", "true"]).is_some() => {
                (".sh", words("bash -e {0}"))
            }
            None => (".sh", words("sh -e {0}")),
            Some("bash") => (".sh", words("bash --noprofile --norc -eo pipefail {0}")),
            Some("sh") => (".sh", words("sh -e {0}")),
            Some("python") => (".py", words("python {0}")),
            Some(shell @ ("pwsh" | "powershell")) => (
                ".ps1",
                vec![shell.into(), "-command".into(), ". '{0}'".into()],
            ),
            Some("cmd") => (".cmd", words("cmd /D /E:ON /V:OFF /S /C {0}")),
            Some(other) => {
                let mut words = words(other);
                if !words.iter().any(|word| word.contains("{0}")) {
                    words.push("{0}".into());
                }
                (".sh", words)
            }
        }
    }

    /// Runs something with everything a step has around it, and listens to it.
    #[allow(clippy::too_many_arguments, reason = "a step has as many parts")]
    fn runs(
        &self,
        look: &Look<'_>,
        what: &What<'_>,
        more: BTreeMap<String, String>,
        folder: &str,
        at: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        let mut env = self.env.clone();
        for (name, value) in &look.more {
            env.insert(format!("GITHUB_{}", name.to_uppercase()), value.clone());
        }
        env.extend(more);
        let path = env
            .get("PATH")
            .cloned()
            .unwrap_or_else(|| self.place.path().to_owned());
        env.insert("PATH".into(), path);
        let files = ["env", "output", "path", "state", "step_summary"];
        let folder_for_us = format!("{}/_temp/nbk-{}", self.place.top(), next());
        self.place.folders(std::slice::from_ref(&folder_for_us))?;
        let files = files.map(|name| (name, format!("{folder_for_us}/{name}")));
        let empty: Vec<_> = files
            .iter()
            .map(|(_, path)| (path.clone(), vec![]))
            .collect();
        self.place.write(&empty)?;
        for (name, path) in &files {
            env.insert(format!("GITHUB_{}", name.to_uppercase()), path.clone());
        }
        // Names that no environment can have would end the whole step.
        env.retain(|name, value| {
            !name.is_empty() && !name.contains(['=', '\0', '\n']) && !value.contains('\0')
        });
        let mut ear = Ear::new(at);
        let code = self.follow(what, &env, folder, &mut ear, until, limits)?;
        let read = self.place.read(&files.map(|(_, path)| path));
        let text = |at: usize| String::from_utf8_lossy(&read[at]).into_owned();
        let mut came = Came {
            end: match code {
                Some(0) => End::Success,
                Some(_) => End::Failure,
                None if self.stopped().is_some() => End::Cancelled,
                None => End::Failure,
            },
            ..Came::default()
        };
        // Some of them mean something to us, or to every program.
        let ours = |name: &str| {
            let name = name.to_uppercase();
            name.starts_with("GITHUB_") || name.starts_with("RUNNER_") || name == "NODE_OPTIONS"
        };
        came.env = pairs(&text(0)).map_err(|why| format!("GITHUB_ENV: {why}"))?;
        came.env.retain(|(name, _)| !ours(name));
        came.outputs = pairs(&text(1)).map_err(|why| format!("GITHUB_OUTPUT: {why}"))?;
        came.outputs.extend(ear.outputs);
        came.path = text(2)
            .lines()
            .map(str::to_owned)
            .filter(|line| !line.is_empty())
            .collect();
        came.state = pairs(&text(3)).map_err(|why| format!("GITHUB_STATE: {why}"))?;
        came.state.extend(ear.state);
        let said = text(4);
        let mut summary = hold(&self.summary);
        if !said.trim().is_empty() && summary.len() + said.len() < LONGEST_SUMMARY {
            *summary += said.trim_end();
            *summary += "\n\n";
        }
        if let Some(code) = code.filter(|code| *code != 0) {
            drop(summary);
            self.mark("error", &format!("It ended with {code}."), at);
        }
        Ok(came)
    }

    /// Runs something, hands on every line, and ends it when it has to end. Gives what it
    /// gave back, or nothing if it was ended.
    fn follow(
        &self,
        what: &What<'_>,
        env: &BTreeMap<String, String>,
        folder: &str,
        ear: &mut Ear,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Option<i32>> {
        // Something that begins after the end has a little time of its own.
        let late = self.stopped();
        if late.is_some_and(|end| Instant::now() >= end) {
            return Ok(None);
        }
        let mut running = match what {
            What::Command(args) => self.place.start(args, env, folder)?,
            What::Container {
                image,
                entrypoint,
                args,
            } => self.start_container(image, *entrypoint, args, env)?,
        };
        let mut from = take_pipe(&running).ok_or("nobody can hear it")?;
        let (tell, hear) = sync_channel::<Vec<u8>>(256);
        std::thread::spawn(move || {
            let mut piece = vec![0; 64 << 10];
            while let Ok(read @ 1..) = from.read(&mut piece) {
                if tell.send(piece[..read].to_vec()).is_err() {
                    return;
                }
            }
        });
        let (mut asked, mut status) = (None::<Instant>, None);
        while status.is_none() {
            while let Ok(piece) = hear.try_recv() {
                ear.hears(self, &piece);
            }
            status = running.child.try_wait().map_err(|e| e.to_string())?;
            if status.is_some() {
                break;
            }
            let stop = self.stopped();
            let cancelled = limits
                .cancel
                .as_ref()
                .is_some_and(|cancel| cancel.load(Ordering::Acquire));
            let late_now = limits.end.is_some_and(|end| Instant::now() >= end);
            let over =
                late.is_none() && stop.is_some() || late.is_some_and(|end| Instant::now() >= end);
            if over || cancelled || late_now {
                match asked {
                    None => {
                        if late_now {
                            self.mark("error", "It took longer than it may.", ear.step);
                        }
                        self.place.end(&running, true);
                        asked = Some(Instant::now());
                    }
                    Some(since) if since.elapsed() > GENTLY => {
                        self.place.end(&running, false);
                        let _ = running.child.kill();
                        let _ = running.child.wait();
                        break;
                    }
                    Some(_) => {}
                }
            }
            self.moment(until);
        }
        // Whatever it left running on the computer itself goes as well. In a container a
        // server may be meant to stay.
        if let Place::Here(_) = self.place
            && asked.is_some()
        {
            self.place.end(&running, false);
        }
        let since = Instant::now();
        loop {
            match hear.recv_timeout(LOOK) {
                Ok(piece) => ear.hears(self, &piece),
                Err(RecvTimeoutError::Timeout) if since.elapsed() < LAST_WORDS => {}
                Err(_) => break,
            }
        }
        ear.ends(self);
        Ok(status
            .filter(|_| asked.is_none())
            .map(|status| status.code().unwrap_or(1)))
    }

    /// What something ready-made wanted to do at the end.
    fn afterwards(&self, one: &After, at: usize, until: &Until) -> End {
        let look = self.look();
        let done = match &one.does {
            Does::Node(file) => self.node(at).and_then(|mut args| {
                args.push(file.clone());
                self.runs(
                    &look,
                    &What::Command(&args),
                    one.env.clone(),
                    &self.workspace,
                    at,
                    Some(until),
                    &Limits::default(),
                )
            }),
            Does::Docker { image, entrypoint } => self.in_docker(
                &look,
                image,
                Some(entrypoint),
                &[],
                one.env.clone(),
                at,
                Some(until),
                &Limits::default(),
            ),
        };
        done.map(|came| came.end).unwrap_or_else(|why| {
            self.wrong(at, &why);
            End::Failure
        })
    }
}

fn set_all(look: &mut Look<'_>, all: &Pairs) -> Result<()> {
    for (name, value) in all {
        let found = fill::found(value, look)?;
        look.set(name, shown(&found.value), found.foreign);
    }
    Ok(())
}

/// What people see for a step.
fn called(step: &Step, look: &Look<'_>) -> String {
    let name = match (&step.name, &step.run, &step.uses) {
        (Some(name), _, _) => fill::text(name, look).unwrap_or_else(|_| name.clone()),
        (_, Some(run), _) => {
            let line = run.lines().map(str::trim).find(|line| !line.is_empty());
            let line = line.unwrap_or("");
            format!(
                "Run {}",
                fill::text(line, look).unwrap_or_else(|_| line.to_owned())
            )
        }
        (_, _, Some(uses)) => format!("Run {uses}"),
        _ if step.cancels.is_some() => "End a step".into(),
        _ => "Wait for other steps".into(),
    };
    let short: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    short
}

fn may_fail(step: &Step, look: &Look<'_>) -> bool {
    fill::value(&step.may_fail, look).is_ok_and(|value| is_yes(&value) && value != "false")
}

/// What a step changed for those after it.
fn apply(look: &mut Look<'_>, came: &Came) {
    for (name, value) in &came.env {
        // Nobody knows what a script put in there.
        look.set(name, value.clone(), false);
    }
    if !came.path.is_empty() {
        let before = look
            .env
            .get("PATH")
            .cloned()
            .unwrap_or_else(|| look.place.path().to_owned());
        let sign = if look.place.system() == "Windows" {
            ";"
        } else {
            ":"
        };
        let mut all: Vec<&str> = came.path.iter().rev().map(String::as_str).collect();
        all.push(&before);
        let path = all.join(sign);
        look.env.insert("PATH".into(), path);
    }
}

/// What later steps find below `steps`.
fn note(look: &mut Look<'_>, step: &Step, came: &Came, forgiven: bool) {
    let Some(id) = &step.id else { return };
    let outputs: Map<String, Value> = came
        .outputs
        .iter()
        .map(|(n, v)| (n.clone(), json!(v)))
        .collect();
    let it = json!({
        "outputs": outputs,
        "outcome": came.end.word(),
        "conclusion": if forgiven { "success" } else { came.end.word() },
    });
    look.steps.insert(id.clone(), it);
    for name in &came.foreign {
        let path = format!("steps.{id}.outputs.{name}").to_lowercase();
        look.foreign.insert(path);
    }
}
