//! The keeper: a process that stands between this program and what a job starts.
//!
//! A job must never go on without anybody knowing. If this program is killed, or
//! crashes, the job has to be over as well, because its server will let another
//! computer try it. So each job gets a keeper. It is this same program, started
//! again, and holds a pipe to the one that started it. Once that pipe ends, for
//! whatever reason, the keeper ends everything the job started.
//!
//! What a keeper does comes in through the pipe and never as an argument, because
//! everybody on a computer can read the arguments of a program.

use crate::Result;
use nbk_link::words::jobs::Ended;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// The argument that makes a program a keeper.
pub(crate) const ARGUMENT: &str = "worker-keeper";
/// The file in the folder of a job that its keeper has locked for as long as
/// anything of the job is left.
pub(crate) const HELD: &str = "held";
/// Where the end of a job is written down.
pub(crate) const ENDED: &str = "ended.json";
/// What a job gets to work in, inside its folder and inside a container.
pub(crate) const WORK: &str = "work";
const INSIDE: &str = "/work";
/// Who the process of a command is, for whoever has to end it when the keeper is
/// gone.
pub(crate) const GROUP: &str = "group";
/// How long something may take to end by itself once it was asked to.
const GENTLY: Duration = Duration::from_secs(5);
/// How often to look whether it has ended.
const LOOK: Duration = Duration::from_millis(50);

/// What a keeper has to do.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Task {
    /// The folder of the job.
    pub folder: PathBuf,
    /// How long it may take.
    pub limit: Duration,
    /// Everything the job finds in its environment, secrets as well.
    pub env: BTreeMap<String, String>,
    pub how: How,
}

/// What is started.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum How {
    /// A container.
    Container {
        /// `docker` or `podman`.
        program: String,
        /// What the container is called, so that it can be ended.
        name: String,
        /// Whose it is, so that this computer finds its own.
        label: String,
        image: String,
        args: Vec<String>,
        cores: u32,
        memory: Option<u64>,
        /// What to take out of it at the end.
        keep: Vec<String>,
    },
    /// A command, as whoever runs this program.
    Command {
        args: Vec<String>,
        /// The folder nobody gets to see. Without it, nothing is hidden.
        hide: Option<PathBuf>,
        /// Who to run it as, if this program is root.
        user: Option<(u32, u32)>,
    },
}

fn never(why: impl Into<String>) -> Ended {
    Ended {
        why: Some(why.into()),
        never_began: true,
        ..Ended::default()
    }
}

fn with(status: ExitStatus) -> Ended {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    let signal: Option<i32> = None;
    Ended {
        code: status.code().or(signal.map(|signal| 128 + signal)),
        why: signal.map(|signal| format!("it was ended by signal {signal}")),
        ..Ended::default()
    }
}

/// Why something has to end before it is done.
#[derive(PartialEq)]
enum Stop {
    /// Whoever started the keeper let go of it.
    LetGo,
    /// They said that there is no time to lose.
    Now,
    TooLong,
}

/// The pipe to whoever started this, and the clock.
struct Until {
    pipe: Receiver<()>,
    end: Instant,
}

impl Until {
    /// Waits a moment. An answer if it has to end.
    fn wait(&self) -> Option<Stop> {
        if Instant::now() >= self.end {
            return Some(Stop::TooLong);
        }
        match self.pipe.recv_timeout(LOOK) {
            Err(RecvTimeoutError::Timeout) => None,
            Ok(()) => Some(Stop::Now),
            Err(RecvTimeoutError::Disconnected) => Some(Stop::LetGo),
        }
    }
}

/// Is a keeper, if this program was started as one, and never comes back from it.
/// Call this first of all.
pub fn serve_if_asked() {
    if std::env::args_os().nth(1).is_some_and(|one| one == ARGUMENT) {
        std::process::exit(match keep() {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("{why}");
                1
            }
        });
    }
}

fn keep() -> Result<()> {
    let mut pipe = BufReader::new(std::io::stdin());
    let mut line = String::new();
    pipe.read_line(&mut line).map_err(|e| e.to_string())?;
    let task: Task = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    let held = File::create(task.folder.join(HELD)).map_err(|e| e.to_string())?;
    held.try_lock().map_err(|e| format!("this job has a keeper: {e}"))?;
    let (to, waits) = channel();
    std::thread::spawn(move || {
        // Whatever comes means the same. Otherwise this waits until it ends.
        if pipe.read(&mut [0; 1]).is_ok_and(|read| read > 0) {
            let _ = to.send(());
        }
    });
    let until = Until {
        pipe: waits,
        end: Instant::now() + task.limit,
    };
    let ended = match &task.how {
        How::Command { args, hide, user } => command(&task, args, hide.as_deref(), *user, &until),
        How::Container { .. } => container(&task, &until),
    };
    let text = serde_json::to_vec(&ended).map_err(|e| e.to_string())?;
    // Whole or not at all, because whoever reads it believes it.
    let (new, place) = (task.folder.join("ended.new"), task.folder.join(ENDED));
    let done = File::create(&new).and_then(|mut file| {
        file.write_all(&text)?;
        file.sync_all()
    });
    done.and_then(|()| std::fs::rename(&new, &place))
        .map_err(|e| e.to_string())
}

/// Starts something in a group of its own, so that everything it starts can be
/// ended with it.
fn start(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    command.stdin(Stdio::null()).spawn()
}

/// Ends everything in the group of a process.
#[cfg(unix)]
fn end_group(child: &Child, gently: bool) {
    use rustix::process::{Pid, Signal, kill_process_group};
    let signal = if gently { Signal::TERM } else { Signal::KILL };
    if let Some(pid) = Pid::from_raw(child.id() as i32) {
        let _ = kill_process_group(pid, signal);
    }
}

#[cfg(not(unix))]
fn end_group(child: &Child, _gently: bool) {
    let mut kill = Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &child.id().to_string()]);
    let _ = kill.stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Waits until it is done, or ends it.
fn follow(child: &mut Child, until: &Until) -> std::result::Result<ExitStatus, Stop> {
    let stop = loop {
        if let Ok(Some(status)) = child.try_wait() {
            // Whatever it left running goes as well.
            end_group(child, false);
            return Ok(status);
        }
        if let Some(stop) = until.wait() {
            break stop;
        }
    };
    if stop != Stop::Now {
        end_group(child, true);
        let asked = Instant::now();
        while asked.elapsed() < GENTLY && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(LOOK);
        }
    }
    end_group(child, false);
    let _ = child.kill();
    let _ = child.wait();
    Err(stop)
}

fn stopped(stop: &Stop, limit: Duration) -> Ended {
    Ended {
        code: None,
        why: Some(match stop {
            // Whoever wanted it to end says why themselves. So this is only read if
            // there is nobody left to do that.
            Stop::LetGo | Stop::Now => "the program on the computer ended in the middle of it".into(),
            Stop::TooLong => format!("it took longer than {} seconds", limit.as_secs()),
        }),
        too_long: *stop == Stop::TooLong,
        ..Ended::default()
    }
}

/// What of our own environment a command gets. Everything else could be a secret of
/// whoever started this program.
const PASSED: [&str; 9] = [
    "PATH", "LANG", "LC_ALL", "TZ", "TERM", "SHELL", "USER", "LOGNAME", "SYSTEMROOT",
];

fn command(
    task: &Task,
    args: &[String],
    hide: Option<&Path>,
    user: Option<(u32, u32)>,
    until: &Until,
) -> Ended {
    let mut command = match hide {
        None => plain(args),
        Some(hide) => match hiding(hide, args) {
            Ok(command) => command,
            Err(why) => return never(why),
        },
    };
    command.current_dir(task.folder.join(WORK)).env_clear();
    for name in PASSED {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    if let Some(home) = std::env::home_dir() {
        command.env("HOME", home);
    }
    command.envs(&task.env);
    #[cfg(unix)]
    if let Some((user, group)) = user {
        use std::os::unix::process::CommandExt;
        command.uid(user).gid(group);
        command.env("HOME", task.folder.join(WORK));
        command.env_remove("USER").env_remove("LOGNAME");
    }
    #[cfg(not(unix))]
    let _ = user;
    let mut child = match start(&mut command) {
        Ok(child) => child,
        Err(e) => return never(format!("{} cannot be started: {e}", args[0])),
    };
    let _ = std::fs::write(task.folder.join(GROUP), child.id().to_string());
    match follow(&mut child, until) {
        Ok(status) => with(status),
        Err(stop) => stopped(&stop, task.limit),
    }
}

fn plain(args: &[String]) -> Command {
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]);
    command
}

/// A command that cannot see a folder, whoever runs it.
#[cfg(target_os = "macos")]
fn hiding(hide: &Path, args: &[String]) -> Result<Command> {
    let hide = hide.to_str().ok_or("the folder of this program has an odd name")?;
    // Written as a text in that language: only these two mean something there.
    let hide = hide.replace('\\', "\\\\").replace('"', "\\\"");
    let rules = format!(
        "(version 1)(allow default)\
         (deny file-read* file-write* (subpath \"{hide}\"))\
         (deny mach-priv-task-port)"
    );
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.args(["-p", &rules]).args(args);
    Ok(command)
}

/// The same on Linux: an empty folder is put over it, in a view of the disk that
/// only this command has. The second `unshare` gives up the right to take that away
/// again.
#[cfg(target_os = "linux")]
fn hiding(hide: &Path, args: &[String]) -> Result<Command> {
    if rustix::process::geteuid().is_root() {
        // Root runs it as somebody else, who cannot read the folder.
        return Ok(plain(args));
    }
    const COVER: &str = "mount -t tmpfs -o size=4k,mode=000 none \"$1\" && u=$2 g=$3 && shift 3 && \
         exec unshare --user --mount --map-user=\"$u\" --map-group=\"$g\" -- \"$@\"";
    let (user, group) = (rustix::process::geteuid(), rustix::process::getegid());
    let mut command = Command::new("unshare");
    command
        .args(["--user", "--map-root-user", "--mount", "--", "sh", "-c", COVER, "sh"])
        .arg(hide)
        .args([user.as_raw().to_string(), group.as_raw().to_string()])
        .args(args);
    Ok(command)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn hiding(_: &Path, _: &[String]) -> Result<Command> {
    Err("commands cannot be kept away from the key of this computer here yet".into())
}

/// Runs the program that runs containers, and shows what it says.
fn step(program: &str, args: &[&str], until: &Until) -> std::result::Result<ExitStatus, Ended> {
    let mut command = Command::new(program);
    command.args(args);
    // It says that it worked, and what went wrong is said by whoever asked.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = start(&mut command)
        .map_err(|e| never(format!("{program} cannot be started: {e}")))?;
    follow(&mut child, until).map_err(|stop| stopped(&stop, Duration::ZERO))
}

/// What it says, in one piece.
fn asks(program: &str, args: &[&str]) -> Option<String> {
    let said = Command::new(program).args(args).output().ok()?;
    let text = String::from_utf8(said.stdout).ok()?;
    said.status.success().then(|| text.trim().to_owned())
}

fn container(task: &Task, until: &Until) -> Ended {
    let How::Container { program, name, .. } = &task.how else {
        return never("that is no container");
    };
    let ended = in_container(task, until);
    // In every case, also if it was never started. What is in it goes too.
    let _ = asks(program, &["rm", "--force", "--volumes", name]);
    ended
}

fn in_container(task: &Task, until: &Until) -> Ended {
    let How::Container {
        program,
        name,
        label,
        image,
        args,
        cores,
        memory,
        keep,
    } = &task.how
    else {
        return never("that is no container");
    };
    let mut create = Command::new(program);
    create.args(["create", "--name", name, "--label", label]);
    create.args(["--workdir", INSIDE, "--cpus", &cores.to_string()]);
    // Nothing in it can become more than it started as, or fill the computer with
    // processes. No folder of this computer is in it, and no way to Docker.
    create.args(["--security-opt", "no-new-privileges", "--pids-limit", "4096"]);
    if let Some(memory) = memory {
        create.args(["--memory", &memory.to_string()]);
    }
    for (variable, value) in &task.env {
        // Only the name is in the arguments. The value goes along unseen.
        create.args(["--env", variable]).env(variable, value);
    }
    create.arg("--").arg(image).args(args).stdout(Stdio::null());
    let made = match start(&mut create) {
        Ok(mut child) => follow(&mut child, until),
        Err(e) => return never(format!("{program} cannot be started: {e}")),
    };
    match made {
        Ok(status) if status.success() => {}
        Ok(_) => return never(format!("{program} could not make a container of {image}")),
        Err(stop) => {
            return Ended {
                never_began: true,
                ..stopped(&stop, task.limit)
            };
        }
    }
    let work = task.folder.join(WORK);
    let from = format!("{}/.", work.display());
    let into = format!("{name}:{INSIDE}");
    match step(program, &["cp", &from, &into], until) {
        Ok(status) if status.success() => {}
        Ok(_) => return never("its files could not be put in the container"),
        Err(ended) => return ended,
    }
    let mut run = Command::new(program);
    run.args(["start", "--attach", name]);
    let mut child = match start(&mut run) {
        Ok(child) => child,
        Err(e) => return never(format!("{program} cannot be started: {e}")),
    };
    if let Err(stop) = follow(&mut child, until) {
        if stop != Stop::Now {
            let _ = asks(program, &["stop", "--time", "5", name]);
        }
        return stopped(&stop, task.limit);
    }
    // What the container gave back, and not the program that showed it.
    let about = "{{.State.Status}} {{.State.ExitCode}} {{.State.OOMKilled}} {{.State.Error}}";
    let Some(about) = asks(program, &["inspect", "--format", about, name]) else {
        return Ended {
            why: Some(format!("{program} does not say how it ended")),
            ..Ended::default()
        };
    };
    let mut about = about.splitn(4, ' ');
    let (state, code) = (about.next(), about.next().and_then(|code| code.parse().ok()));
    let no_memory = about.next() == Some("true");
    let error = about.next().filter(|error| !error.is_empty());
    if state == Some("created") {
        return never(error.unwrap_or("the container did not start").to_owned());
    }
    for path in keep {
        let from = format!("{name}:{INSIDE}/{path}");
        let to = task.folder.join("out").join(path);
        let above = to.parent().map(std::fs::create_dir_all);
        if matches!(above, Some(Ok(()))) {
            // One that is not there is no reason for the job to have failed. The
            // program says so in the output.
            let _ = step(program, &["cp", &from, &to.display().to_string()], until);
        }
    }
    Ended {
        code,
        why: no_memory.then(|| "it needed more memory than it may have".into()),
        ..Ended::default()
    }
}

