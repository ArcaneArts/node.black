//! Running jobs: an image in a container, or a command where that is allowed.
//!
//! A job outlives the stream it came through. When the line to the server breaks,
//! the job goes on, what it prints is kept in a file, and the server asks for the
//! rest once the computer is back. But not for long: if nothing was heard of the
//! server for [`ALONE`], the job is ended here. The server waits longer than that
//! before it lets another computer try. So one job never runs twice at once, and
//! nobody has to know what the other side is thinking.
//!
//! Each job is held by a keeper (`keeper.rs`), a process of its own, so it also ends
//! when this program does.

#[cfg(target_os = "linux")]
mod fence;
pub(crate) mod files;
pub(crate) mod keeper;
pub(crate) mod mask;

#[cfg(target_os = "linux")]
pub(crate) use fence::keep_out;
pub(crate) use keeper::hiding;
pub use keeper::serve_if_asked;
pub use mask::SHORTEST;

use crate::rules::Allowed;
use crate::steps::{REPORT, listen};
use crate::{Asked, Gives, Home, Result, Say};
use async_trait::async_trait;
use keeper::{How, Task};
use mask::Mask;
use nbk_link::words::jobs::{Ask, Ended, Put, Said, Spec, is_below};
use nbk_link::words::{Having, Open};
use nbk_link::{Error as Line, In, Out, Piece, Stream};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tokio::io::AsyncWriteExt as _;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

/// How long a job goes on without a word from the server.
pub const ALONE: Duration = Duration::from_secs(60);
/// How much of what one job prints is kept.
const MOST_PRINTED: u64 = 64 << 20;
/// How large a file for a job, or from one, can be.
const LARGEST_FILE: u64 = 4 << 30;
/// How much is read from a file at once.
const PIECE: usize = 64 << 10;
/// The most that a job says about itself. The server takes no more.
const MOST_SAID: u64 = 4 << 20;
/// How long a keeper may still take after it was told to end its job, and after the job
/// took as long as it may. Whatever it asks a container is answered by programs that
/// belong to whoever wrote the job. They can take for ever, and the keeper with them.
const PATIENCE: Duration = Duration::from_secs(60);
const PATIENCE_LATE: Duration = Duration::from_secs(120);
/// Longer than any job may take.
const LONGEST: Duration = Duration::from_secs(30 * 24 * 3600);
/// How long to listen to what a job prints once it is over. Something it left
/// running could keep that open forever.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// How long the keepers of an earlier run may take to end their jobs.
const BEFORE: Duration = Duration::from_secs(30);
/// What a job prints is in this file of its folder.
const PRINTED: &str = "printed";
/// Nobody, on every system that has root.
const NOBODY: (u32, u32) = (65534, 65534);

type Which = (String, u32);

/// Where the jobs of a computer have their folders.
pub(crate) fn folder_of(home: &Home) -> PathBuf {
    let mut beside = home.path().file_name().unwrap_or_default().to_os_string();
    beside.push("-jobs");
    home.path().with_file_name(beside)
}

/// Runs jobs.
pub struct Jobs(Arc<Here>);

struct Here {
    /// Where each job has a folder.
    folder: PathBuf,
    /// This program, to start keepers with.
    program: PathBuf,
    /// What the containers of this computer are marked with.
    label: String,
    all: Mutex<BTreeMap<Which, Arc<One>>>,
    /// When the server was last heard of, by two clocks. One of them stands still
    /// while a computer sleeps.
    heard: Mutex<(Instant, SystemTime)>,
    /// See [`ALONE`].
    alone: Duration,
    say: Say,
}

/// One try of one job.
struct One {
    which: Which,
    /// Connections from the job back to the server, for whoever carries them.
    calls: Option<listen::Calls>,
    folder: PathBuf,
    spec: Spec,
    /// How many bytes it printed so far.
    printed: watch::Sender<u64>,
    /// How it ended, once all it printed is in the file.
    ended: watch::Sender<Option<Ended>>,
    /// Set once it has to end, with why, and whether there is time.
    stop: watch::Sender<Option<(String, bool)>>,
}

/// How long to go on without the server. `NBK_WORKER_ALONE` can only make it
/// shorter, in seconds. Longer than a minute, and the server might have given the
/// job to somebody else by then.
fn alone() -> Duration {
    at_most(ALONE, "NBK_WORKER_ALONE")
}

/// The same for [`PATIENCE`] and `NBK_WORKER_PATIENCE`.
fn at_most(usual: Duration, name: &str) -> Duration {
    let wanted = std::env::var(name).ok();
    let wanted = wanted.and_then(|text| text.parse().ok());
    wanted.map_or(usual, |seconds| usual.min(Duration::from_secs(seconds)))
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Does something that waits for the disk, on a thread that may.
async fn disk<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(words)?
}

/// Makes a folder that nobody else can look into.
pub(crate) fn new_folder(folder: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut new = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.create(folder)
}

/// A name for a folder or a container that only has signs which mean nothing.
fn named((job, turn): &Which) -> Result<String> {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
    match !job.is_empty() && job.len() <= 64 && job.chars().all(fine) {
        true => Ok(format!("{job}.{turn}")),
        false => Err("that is no name for a job".into()),
    }
}

impl Jobs {
    /// Gets ready. Whatever is left of an earlier run of this program is ended
    /// first, and what had ended by itself is kept for the server.
    pub async fn open(home: &Home, program: PathBuf, say: Say) -> Result<Self> {
        // Next to our own folder and not in it, because nobody gets to see that.
        let folder = folder_of(home);
        if !folder.is_dir() {
            new_folder(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let me = home.joined()?.ok_or("this computer has not joined yet")?;
        let here = Arc::new(Here {
            folder,
            program,
            label: format!("black.node.computer={}", me.me.public().short()),
            all: Mutex::default(),
            heard: Mutex::new((Instant::now(), SystemTime::now())),
            alone: alone(),
            say,
        });
        here.clean_up().await?;
        Ok(Self(here))
    }
}

impl Here {
    async fn clean_up(self: &Arc<Self>) -> Result<()> {
        let mut found = std::fs::read_dir(&self.folder).map_err(words)?;
        while let Some(Ok(entry)) = found.next() {
            let folder = entry.path();
            self.free(&folder).await?;
            // A keeper that was killed the hard way could not end a command it ran.
            // Its processes would go on, and the server would give the job to another
            // computer: so end them before this one takes anything new.
            end_leftover_group(&folder);
            match Self::left_before(&folder) {
                Some(one) => {
                    hold(&self.all).insert(one.which.clone(), Arc::new(one));
                }
                None => remove(&folder),
            }
        }
        // A keeper that was killed the hard way could not end its container.
        for program in ["docker", "podman"] {
            let mut find = tokio::process::Command::new(program);
            let label = format!("label={}", self.label);
            find.args(["ps", "--all", "--quiet", "--filter", &label]);
            find.stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let Ok(Ok(found)) = timeout(BEFORE, find.output()).await else {
                continue;
            };
            let found = String::from_utf8_lossy(&found.stdout).into_owned();
            let ids: Vec<&str> = found.split_whitespace().collect();
            if !ids.is_empty() {
                let mut end = tokio::process::Command::new(program);
                end.args(["rm", "--force", "--volumes"]).args(ids);
                end.stdin(Stdio::null()).stdout(Stdio::null());
                let ended = end.stderr(Stdio::null()).status().await;
                ended.map_err(|e| format!("containers from before: {e}"))?;
            }
            listen::clear(program, "nbk-", &self.label).await;
        }
        Ok(())
    }

    /// Waits until the keeper of a job from before is gone. Until then something of
    /// it may still run.
    async fn free(&self, folder: &Path) -> Result<()> {
        let since = Instant::now();
        let Ok(held) = files::read(&folder.join(keeper::HELD)) else {
            return Ok(());
        };
        while held.try_lock().is_err() {
            if since.elapsed() > BEFORE {
                let folder = folder.display();
                return Err(format!("a job from before does not end: {folder}"));
            }
            sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    /// A job that ended before this program did, and that the server may not have
    /// heard of.
    fn left_before(folder: &Path) -> Option<One> {
        let name = folder.file_name()?.to_str()?;
        let (job, turn) = name.rsplit_once('.')?;
        let ended = files::read_all(&folder.join(keeper::ENDED), MOST_SAID).ok()?;
        let ended: Ended = serde_json::from_slice(&ended).ok()?;
        let spec = files::read_all(&folder.join("spec.json"), LARGEST_FILE).ok()?;
        let spec = serde_json::from_slice(&spec).ok()?;
        let printed = folder.join(PRINTED).metadata().ok()?.len();
        Some(One {
            which: (job.to_owned(), turn.parse().ok()?),
            calls: None,
            folder: folder.to_owned(),
            spec,
            printed: watch::Sender::new(printed),
            ended: watch::Sender::new(Some(ended)),
            stop: watch::Sender::new(None),
        })
    }

    /// The job, if there is room for it and it may run here.
    fn begin(
        &self,
        which: &Which,
        spec: Spec,
        allowed: &Allowed,
        asked: &Asked,
        calls: Option<listen::Calls>,
    ) -> Result<Arc<One>> {
        if let Some(path) = spec.keep.iter().find(|path| !is_below(path)) {
            return Err(format!("{path:?} is no path below the folder of a job"));
        }
        let folder = self.folder.join(named(which)?);
        let gives = &allowed.settings;
        let cores = gives.cores.unwrap_or(asked.facts.cores).max(1);
        let memory = match gives.memory {
            Some(some) => some.0,
            None => asked.facts.memory / 2,
        };
        let mut all = hold(&self.all);
        if all.contains_key(which) {
            return Err("this computer has that job already".into());
        }
        let running = || all.values().filter(|one| one.ended.borrow().is_none());
        let used: u32 = running().map(|one| one.spec.cores).sum();
        let filled: u64 = running().filter_map(|one| one.spec.memory).sum();
        if used + spec.cores > cores || filled + spec.memory.unwrap_or(0) > memory {
            return Err("this computer has no room for it right now".into());
        }
        // Without what is secret, which nobody needs any more after this.
        let kept = Spec {
            secrets: BTreeMap::new(),
            door: None,
            ..spec
        };
        let one = Arc::new(One {
            which: which.clone(),
            calls,
            folder,
            spec: kept,
            printed: watch::Sender::new(0),
            ended: watch::Sender::new(None),
            stop: watch::Sender::new(None),
        });
        // Takes its room now. It is given back if this goes no further.
        all.insert(which.clone(), one.clone());
        Ok(one)
    }

    fn find(&self, which: &Which) -> Option<Arc<One>> {
        hold(&self.all).get(which).cloned()
    }

    fn forget(&self, which: &Which) {
        let one = hold(&self.all).remove(which);
        if let Some(one) = one {
            remove(&one.folder);
        }
    }
}

fn remove(folder: &Path) {
    // Something a container left can belong to root. It is in the way of nobody,
    // and is tried again at the next start.
    let _ = std::fs::remove_dir_all(folder);
}

/// Ends what a command left running when its keeper could not. The keeper wrote down
/// which process that is.
///
/// The number alone says little. After a restart of the computer, or much later, it
/// belongs to something else, which is none of our business. So only a process that
/// was there before the number was written down is ended.
#[cfg(unix)]
fn end_leftover_group(folder: &Path) {
    use rustix::process::{Pid, Signal, kill_process_group};
    // Its keeper came to the end, and leaves nothing behind.
    if folder.join(keeper::ENDED).exists() {
        return;
    }
    let Ok(mut file) = files::read(&folder.join(keeper::GROUP)) else {
        return;
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return;
    }
    let written = file.metadata().and_then(|about| about.modified());
    let written = written.map(|at| at.duration_since(SystemTime::UNIX_EPOCH));
    let (Ok(Ok(written)), Ok(number)) = (written, text.trim().parse::<i32>()) else {
        return;
    };
    let is_the_same = began(number).is_some_and(|began| began <= written.as_secs() + 1);
    if let Some(group) = Pid::from_raw(number).filter(|_| number > 1 && is_the_same) {
        let _ = kill_process_group(group, Signal::KILL);
    }
}

/// When the process with this number began, in seconds since 1970.
#[cfg(unix)]
fn began(number: i32) -> Option<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(u32::try_from(number).ok()?);
    let mut all = System::new();
    let only = ProcessesToUpdate::Some(&[pid]);
    all.refresh_processes_specifics(only, true, ProcessRefreshKind::nothing());
    all.process(pid).map(sysinfo::Process::start_time)
}

#[cfg(not(unix))]
fn end_leftover_group(_folder: &Path) {}

/// What to start for a job, or why it cannot be started here.
fn how(here: &Here, which: &Which, spec: &Spec, asked: &Asked) -> Result<How> {
    let script = |shell: &[&str]| -> Vec<String> {
        match &spec.run {
            Some(run) => {
                let shell = shell.iter().map(|one| (*one).to_owned());
                shell.chain([run.clone()]).collect()
            }
            None => spec.args.clone(),
        }
    };
    let settings = &asked.allowed.settings.jobs;
    let who = nbk_link::words::tidy(&asked.open.who.handle);
    if spec.steps {
        return steps(here, which, spec, asked, &who);
    }
    if let Some(image) = &spec.image {
        if !settings.containers {
            return Err("containers are switched off on this computer".into());
        }
        let program = asked.facts.containers.split(' ').next();
        let program = program.filter(|program| !program.is_empty());
        let program = program.ok_or("nothing on this computer runs containers")?;
        let fine = |c: char| c.is_ascii_alphanumeric() || "-_./:@".contains(c);
        if image.starts_with('-') || image.is_empty() || !image.chars().all(fine) {
            return Err("that is no name of an image".into());
        }
        return Ok(How::Container {
            program: program.to_owned(),
            name: format!("nbk-{}", named(which)?),
            label: here.label.clone(),
            image: image.clone(),
            args: script(&["sh", "-ec"]),
            cores: spec.cores.max(1),
            memory: spec.memory,
            keep: spec.keep.clone(),
        });
    }
    if !asked.allowed.commands {
        return Err(format!(
            "this computer runs commands without a container for others, and not for {who}"
        ));
    }
    let args = script(match cfg!(windows) {
        true => &["powershell", "-NoProfile", "-NonInteractive", "-Command"],
        false => &["sh", "-ec"],
    });
    if args.first().is_none_or(String::is_empty) {
        return Err("there is nothing to run".into());
    }
    let user = user(settings.user.as_deref())?;
    Ok(How::Command {
        args,
        hide: settings.hide_key.then(|| asked.home.path().to_owned()),
        user,
    })
}

/// The same for a job with steps.
fn steps(here: &Here, which: &Which, spec: &Spec, asked: &Asked, who: &str) -> Result<How> {
    let settings = &asked.allowed.settings.jobs;
    let program = asked.facts.containers.split(' ').next().unwrap_or("");
    let program = if settings.containers { program } else { "" };
    if spec.image.is_some() && program.is_empty() {
        return Err("containers are switched off on this computer, or nothing runs them".into());
    }
    let commands = asked.allowed.commands && spec.image.is_none();
    if spec.image.is_none() && !commands {
        return Err(format!(
            "this computer runs steps without a container for others, and not for {who}"
        ));
    }
    Ok(How::Steps(Box::new(keeper::Steps {
        program: program.to_owned(),
        name: format!("nbk-{}", named(which)?).replace('.', "-"),
        label: here.label.clone(),
        cores: spec.cores.max(1),
        memory: spec.memory,
        commands,
        hide: settings.hide_key.then(|| asked.home.path().to_owned()),
        user: if commands {
            user(settings.user.as_deref())?
        } else {
            None
        },
        secrets: BTreeMap::new(),
        door: None,
        gateway: "host-gateway".into(),
        computer: asked.facts.host.clone(),
    })))
}

/// Who a command runs as. Only root can choose, and as root the key would be open
/// to it. So without a choice it is nobody.
#[cfg(unix)]
fn user(wanted: Option<&str>) -> Result<Option<(u32, u32)>> {
    if !rustix::process::geteuid().is_root() {
        return match wanted {
            Some(_) => Err("only root can run commands as somebody else".into()),
            None => Ok(None),
        };
    }
    let Some(wanted) = wanted else {
        return Ok(Some(NOBODY));
    };
    let ask = |what: &str| {
        let said = std::process::Command::new("id")
            .args([what, wanted])
            .output();
        let said = said.map_err(words)?;
        let text = String::from_utf8_lossy(&said.stdout);
        let missing = |_| format!("there is no user {wanted} on this computer");
        text.trim().parse::<u32>().map_err(missing)
    };
    Ok(Some((ask("-u")?, ask("-g")?)))
}

#[cfg(not(unix))]
fn user(_: Option<&str>) -> Result<Option<(u32, u32)>> {
    let _ = NOBODY;
    Ok(None)
}

#[async_trait]
impl Gives for Jobs {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()> {
        let ask: Ask = serde_json::from_value(asked.open.ask.clone())
            .map_err(|_| "this program does not understand that job".to_owned())?;
        let (job, turn) = ask.which();
        let which = (job.to_owned(), turn);
        let here = &self.0;
        match ask {
            Ask::Start { spec, .. } => {
                let one = here.start(&which, *spec, &asked, stream).await?;
                one.tell(here, stream, 0).await
            }
            Ask::Attach { have, .. } => {
                let one = here.find(&which);
                let one = one.ok_or("this computer does not have that job any more")?;
                stream.out.note(&Said::Yes).await.map_err(words)?;
                one.tell(here, stream, have).await
            }
            Ask::Door { .. } => {
                let one = here.find(&which);
                let one = one.ok_or("this computer does not have that job any more")?;
                let calls = one.calls.as_ref().ok_or("this job has no door")?;
                stream.out.note(&Said::Yes).await.map_err(words)?;
                let mut over = one.ended.subscribe();
                tokio::select! {
                    done = calls.carry(stream) => done,
                    _ = over.wait_for(Option::is_some) => Ok(()),
                }
            }
            Ask::Drop { .. } => {
                stream.out.note(&Said::Yes).await.map_err(words)?;
                if let Some(one) = here.find(&which) {
                    one.end("nobody needs it any more", true);
                    one.over().await;
                    here.forget(&which);
                }
                stream.out.end().await.map_err(words)
            }
        }
    }

    fn having(&self) -> Vec<Having> {
        let all = hold(&self.0.all);
        let which = all.keys().cloned();
        which.map(|(job, turn)| Having { job, turn }).collect()
    }

    fn heard(&self, ago: Duration) {
        // Not since now: the line can be silent for a while before it counts as
        // broken, and the server may have given up on us in that time.
        let one = Instant::now().checked_sub(ago);
        let other = SystemTime::now().checked_sub(ago);
        if let (Some(one), Some(other)) = (one, other) {
            *hold(&self.0.heard) = (one, other);
        }
    }

    fn look(&self) {
        let (one, other) = *hold(&self.0.heard);
        // The clock on the wall can be set back, and then the other one counts.
        let silent = one.elapsed().max(other.elapsed().unwrap_or_default());
        if silent < self.0.alone {
            return;
        }
        for one in hold(&self.0.all).values() {
            if one.ended.borrow().is_none() && one.end("the server was gone for too long", false) {
                (self.0.say)("The server is gone. Jobs end here, so that others can do them.");
            }
        }
    }

    async fn closed(&self, open: &Open, why: &str) {
        let ask = serde_json::from_value::<Ask>(open.ask.clone());
        if let Ok(ask) = ask {
            let (job, turn) = ask.which();
            let which = (job.to_owned(), turn);
            if let Some(one) = self.0.find(&which) {
                one.end(why, true);
                one.over().await;
                self.0.forget(&which);
            }
        }
    }
}

impl Here {
    /// Takes a job, with its files, and starts it.
    async fn start(
        self: &Arc<Self>,
        which: &Which,
        spec: Spec,
        asked: &Asked,
        stream: &mut Stream,
    ) -> Result<Arc<One>> {
        let mut how = how(self, which, &spec, asked)?;
        let hidden = spec.secrets.values().chain(&spec.door);
        let mask = Mask::new(hidden.map(String::as_str));
        let mut env = spec.env.clone();
        let mut calls = None;
        match &mut how {
            // They are no variables there, unless a step makes one of them.
            How::Steps(steps) => {
                steps.secrets.clone_from(&spec.secrets);
                if let Some(key) = &spec.door {
                    let contained = spec.image.is_some();
                    let door = listen::open(steps, contained).await?;
                    steps.door = Some((door.port, key.clone()));
                    calls = Some(door);
                }
            }
            _ => env.extend(spec.secrets.clone()),
        }
        let task = Task {
            folder: self.folder.join(named(which)?),
            limit: Duration::from_millis(spec.limit.max(1)),
            env,
            how,
        };
        let one = self.begin(which, spec, &asked.allowed, asked, calls)?;
        let ready = self.get_ready(&one, &task, stream).await;
        if let Err(why) = ready {
            self.forget(which);
            return Err(why);
        }
        let (here, running) = (self.clone(), one.clone());
        // Not part of the stream, because it goes on without it.
        tokio::spawn(async move {
            let ended = running.run(&here, &task, mask).await;
            running.ended.send_replace(Some(ended));
        });
        Ok(one)
    }

    async fn get_ready(&self, one: &One, task: &Task, stream: &mut Stream) -> Result<()> {
        let (folder, spec) = (one.folder.clone(), one.spec.clone());
        let user = match &task.how {
            How::Command { user, .. } => *user,
            How::Steps(steps) => steps.user.filter(|_| steps.commands),
            How::Container { .. } => None,
        };
        disk(move || {
            // From before, and nobody knows it any more.
            remove(&folder);
            new_folder(&folder).map_err(words)?;
            new_folder(&folder.join(keeper::WORK)).map_err(words)?;
            let spec = serde_json::to_vec(&spec).map_err(words)?;
            std::fs::write(folder.join("spec.json"), spec).map_err(words)
        })
        .await?;
        // From here on it is ours, whatever happens to the line.
        stream.out.note(&Said::Yes).await.map_err(words)?;
        let work = one.folder.join(keeper::WORK);
        let mut file: Option<(File, u64)> = None;
        loop {
            match stream.into.next().await.map_err(words)? {
                Piece::Bytes(bytes) => {
                    let (to, left) = file.as_mut().ok_or("bytes that belong to no file")?;
                    let long = bytes.len() as u64;
                    *left = left
                        .checked_sub(long)
                        .ok_or("a file longer than it was said to be")?;
                    // Small enough to be done before anybody notices.
                    to.write_all(&bytes).map_err(words)?;
                }
                Piece::Note(note) => {
                    if file.take().is_some_and(|(_, left)| left > 0) {
                        return Err("a file ended too soon".into());
                    }
                    match serde_json::from_value(note).map_err(words)? {
                        Put::File { path, bytes } if bytes <= LARGEST_FILE && is_below(&path) => {
                            let place = work.join(&path);
                            let above = place.parent().unwrap_or(&work);
                            std::fs::create_dir_all(above).map_err(words)?;
                            let new = File::create_new(&place);
                            file = Some((new.map_err(|e| format!("{path}: {e}"))?, bytes));
                        }
                        Put::File { path, .. } => {
                            return Err(format!("{path:?} cannot be a file of a job"));
                        }
                        Put::Go => break,
                        Put::Kept => return Err("a word out of place".into()),
                    }
                }
                Piece::End => return Err("the server ended it before it began".into()),
            }
        }
        #[cfg(unix)]
        if let Some((user, group)) = user {
            // Whoever runs it has to get in, and to write there.
            let folder = one.folder.clone();
            disk(move || give_to(&folder, user, group).map_err(words)).await?;
        }
        #[cfg(not(unix))]
        let _ = user;
        Ok(())
    }
}

/// Gives what a job works in to whoever it runs as.
#[cfg(unix)]
fn give_to(folder: &Path, user: u32, group: u32) -> std::io::Result<()> {
    use std::os::unix::fs::{PermissionsExt, lchown};
    // Everybody can go through these two, and nobody can look around in them.
    for one in [folder.parent().unwrap_or(folder), folder] {
        std::fs::set_permissions(one, std::fs::Permissions::from_mode(0o711))?;
    }
    let mut left = vec![folder.join(keeper::WORK)];
    while let Some(next) = left.pop() {
        lchown(&next, Some(user), Some(group))?;
        if next.symlink_metadata()?.is_dir() {
            for inside in std::fs::read_dir(&next)? {
                left.push(inside?.path());
            }
        }
    }
    Ok(())
}

impl One {
    /// Asks it to end. Whether this was the first time.
    fn end(&self, why: &str, gently: bool) -> bool {
        self.stop.send_if_modified(|stop| {
            let first = stop.is_none();
            stop.get_or_insert((why.to_owned(), gently));
            first
        })
    }

    async fn over(&self) -> Ended {
        let mut ended = self.ended.subscribe();
        let ended = ended.wait_for(Option::is_some).await;
        ended
            .ok()
            .and_then(|ended| ended.clone())
            .unwrap_or_default()
    }

    /// Runs it, and keeps what it prints.
    async fn run(&self, here: &Here, task: &Task, mask: Mask) -> Ended {
        match self.try_run(here, task, mask).await {
            Ok(ended) => ended,
            Err(why) => Ended {
                why: Some(why),
                never_began: true,
                ..Ended::default()
            },
        }
    }

    async fn try_run(&self, here: &Here, task: &Task, mut mask: Mask) -> Result<Ended> {
        let line = serde_json::to_string(task).map_err(words)? + "\n";
        let (mut from, to) = std::io::pipe().map_err(words)?;
        let mut command = tokio::process::Command::new(&here.program);
        command.arg(keeper::ARGUMENT);
        // Both in one, so that they stay in the order they were printed.
        command.stdout(to.try_clone().map_err(words)?).stderr(to);
        // It ends when we let go of this, and not before.
        // In a group with the programs that it asks, so that all of them can be ended.
        #[cfg(unix)]
        command.process_group(0);
        let mut keeper = command.stdin(Stdio::piped()).spawn().map_err(words)?;
        // The command holds the other ends of the pipe as well.
        drop(command);
        let mut pipe = keeper.stdin.take().ok_or("the keeper has no pipe")?;
        pipe.write_all(line.as_bytes()).await.map_err(words)?;

        // Not through a link: a plain command runs as the same account and could
        // point this at the key of the computer.
        let mut file = files::make(&self.folder.join(PRINTED)).map_err(words)?;
        let printed = self.printed.clone();
        let (done, mut all) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let (mut piece, mut long) = (vec![0; PIECE], 0);
            let mut keep = |bytes: &[u8]| {
                let left = MOST_PRINTED.saturating_sub(long) as usize;
                let mut some = bytes[..bytes.len().min(left)].to_vec();
                if left > 0 && bytes.len() >= left {
                    let more = format!(
                        "\n[more than {} MB. The rest is not kept.]\n",
                        MOST_PRINTED >> 20
                    );
                    some.extend(more.into_bytes());
                }
                if file.write_all(&some).is_ok() && !some.is_empty() {
                    long += some.len() as u64;
                    printed.send_replace(long);
                }
            };
            while let Ok(read @ 1..) = from.read(&mut piece) {
                keep(&mask.next(&piece[..read]));
            }
            keep(&mask.end());
            let _ = done.send(());
        });

        let mut stop = self.stop.subscribe();
        let (mut pipe, mut why) = (Some(pipe), None);
        let mut most = Instant::now() + task.limit.min(LONGEST) + PATIENCE_LATE;
        let status = loop {
            // Out of its lock right away, which must not be held while we wait.
            let asked = async {
                let asked = stop.wait_for(Option::is_some).await;
                asked.ok().and_then(|asked| asked.clone())
            };
            tokio::select! {
                status = keeper.wait() => break status,
                () = tokio::time::sleep_until(most.into()) => {
                    end_keeper(&mut keeper).await;
                    break keeper.wait().await;
                }
                Some((because, gently)) = asked, if pipe.is_some() => {
                    why = Some(because);
                    most = most.min(Instant::now() + at_most(PATIENCE, "NBK_WORKER_PATIENCE"));
                    if let Some(mut pipe) = pipe.take().filter(|_| !gently) {
                        let _ = pipe.write_all(b"!").await;
                    }
                }
            }
        };
        drop(pipe);
        let _ = timeout(LAST_WORDS, &mut all).await;
        let read = files::read_all(&self.folder.join(keeper::ENDED), MOST_SAID).ok();
        let read = read.and_then(|text| serde_json::from_slice::<Ended>(&text).ok());
        let mut ended = match read {
            Some(ended) => ended,
            // It cannot have ended the job then, so that is left to us.
            None => {
                self.end_without_keeper(task).await;
                let status = status.map_or_else(words, |status| status.to_string());
                Ended {
                    why: Some(format!("what kept it was ended ({status})")),
                    ..Ended::default()
                }
            }
        };
        if why.is_some() && ended.code.is_none() {
            ended.why = why;
        }
        Ok(ended)
    }

    /// Ends what is left of a job whose keeper is gone.
    async fn end_without_keeper(&self, task: &Task) {
        match &task.how {
            How::Container { program, name, .. } => {
                let mut end = tokio::process::Command::new(program);
                end.args(["rm", "--force", "--volumes", name]);
                end.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let _ = end.status().await;
            }
            How::Steps(steps) => {
                let (program, name, label) = (&steps.program, &steps.name, &steps.label);
                listen::clear(program, name, label).await;
            }
            How::Command { .. } => end_leftover_group(&self.folder),
        }
    }

    /// Tells the server everything about it, up to its end, and forgets it once the
    /// server has kept all of that. If the line breaks, this ends and the job does
    /// not.
    async fn tell(&self, here: &Here, stream: &mut Stream, have: u64) -> Result<()> {
        let Stream { out, into } = stream;
        let kept = tokio::select! {
            told = self.tell_all(out, have) => match told {
                Ok(()) => kept(into).await,
                Err(e) => Err(e),
            },
            // It says nothing more until the end, unless it wants this to end.
            Err(e) = stopped(into) => Err(e),
        };
        match kept {
            Ok(()) => {
                here.forget(&self.which);
                Ok(())
            }
            Err(Line::Stopped(why)) => {
                self.end(&why, true);
                self.over().await;
                here.forget(&self.which);
                Err(why)
            }
            // The line is there, and we cannot go on. Whatever we say now, the server
            // takes as the end of this job, so that has to be true.
            Err(e @ Line::Nonsense(_)) => {
                self.end(&words(&e), true);
                self.over().await;
                here.forget(&self.which);
                Err(words(e))
            }
            Err(e) => Err(words(e)),
        }
    }

    async fn tell_all(&self, out: &Out, mut have: u64) -> Result<(), Line> {
        let gone = |_| Line::Nonsense("what a job left cannot be read");
        let (mut printed, mut over) = (self.printed.subscribe(), self.ended.subscribe());
        let mut file: Option<File> = None;
        let mut piece = vec![0; PIECE];
        let ended = loop {
            // First, so that nothing is printed after it that we would miss.
            let ended = over.borrow_and_update().clone();
            let size = *printed.borrow_and_update();
            while have < size {
                if file.is_none() {
                    let mut opened = files::read(&self.folder.join(PRINTED)).map_err(gone)?;
                    opened.seek(SeekFrom::Start(have)).map_err(gone)?;
                    file = Some(opened);
                }
                let Some(file) = &mut file else { break };
                let some = (size - have).min(PIECE as u64) as usize;
                file.read_exact(&mut piece[..some]).map_err(gone)?;
                out.send(&piece[..some]).await?;
                have += some as u64;
            }
            if let Some(ended) = ended {
                break ended;
            }
            tokio::select! {
                _ = printed.changed() => {}
                _ = over.changed() => {}
            }
        };
        out.note(&Said::Over(ended)).await?;
        if self.spec.steps {
            // The job could have put a link there, or something without an end.
            match files::read_all(&self.folder.join(REPORT), MOST_SAID) {
                Ok(text) => {
                    let bytes = text.len() as u64;
                    out.note(&Said::Report { bytes }).await?;
                    out.send(&text).await?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    let text = format!("what it says about its steps {e}");
                    out.note(&Said::Aside { text }).await?;
                }
            }
        }
        let from = match self.spec.image {
            Some(_) => self.folder.join("out"),
            None => self.folder.join(keeper::WORK),
        };
        for wanted in &self.spec.keep {
            let found = files::below(&from, wanted);
            if found.is_empty() {
                let text = format!("{wanted} was not there at the end");
                out.note(&Said::Aside { text }).await?;
            }
            for path in found {
                let Ok(mut file) = files::open(&from, &path) else {
                    continue;
                };
                let bytes = file.metadata().map_err(gone)?.len();
                if bytes > LARGEST_FILE {
                    let text = format!("{path} is too large to give back");
                    out.note(&Said::Aside { text }).await?;
                    continue;
                }
                out.note(&Said::File { path, bytes }).await?;
                let mut left = bytes;
                while left > 0 {
                    let some = left.min(PIECE as u64) as usize;
                    file.read_exact(&mut piece[..some]).map_err(gone)?;
                    out.send(&piece[..some]).await?;
                    left -= some as u64;
                }
            }
        }
        out.note(&Said::Done).await
    }
}

/// Ends a keeper that does not come to an end, with every program that it asked
/// something. What the job itself started is ended after that.
async fn end_keeper(keeper: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(id) = keeper.id().and_then(|id| i32::try_from(id).ok()) {
        use rustix::process::{Pid, Signal, kill_process_group};
        if let Some(group) = Pid::from_raw(id) {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
    let _ = keeper.start_kill();
}

/// Waits until the server has kept everything.
async fn kept(into: &mut In) -> Result<(), Line> {
    match into.note::<Put>().await? {
        Some(Put::Kept) => Ok(()),
        _ => Err(Line::Nonsense("a word out of place")),
    }
}

/// Waits until the other side ends it. A word before its time is kept for whoever
/// listens next, so this only ever comes back with an error.
async fn stopped(into: &mut In) -> Result<(), Line> {
    match into.over_early().await {
        Err(e) => Err(e),
        Ok(()) => std::future::pending().await,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt as _;

    /// The number of a process that somebody else has by now, such as after the
    /// computer was started again, ends nothing.
    #[test]
    fn only_what_the_job_started_is_ended() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join(keeper::GROUP);
        let start = || {
            let mut sleep = std::process::Command::new("sleep");
            sleep.arg("60").process_group(0).spawn().unwrap()
        };
        let note = |number: u32, ago: u64| {
            std::fs::write(&place, number.to_string()).unwrap();
            let at = SystemTime::now() - Duration::from_secs(ago);
            File::open(&place).unwrap().set_modified(at).unwrap();
        };

        let mut other = start();
        note(other.id(), 3600);
        end_leftover_group(folder.path());
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            other.try_wait().unwrap().is_none(),
            "it ended somebody else"
        );

        note(other.id(), 0);
        end_leftover_group(folder.path());
        assert!(!other.wait().unwrap().success());
    }
}
