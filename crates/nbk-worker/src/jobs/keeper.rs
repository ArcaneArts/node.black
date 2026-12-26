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
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// The argument that makes a program a keeper.
pub(crate) const ARGUMENT: &str = "worker-keeper";
/// The argument that makes a program become a command, see [`launch`].
const LAUNCH: &str = "worker-launch";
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
    /// Steps, one after the other. What they are is among the files of the job.
    Steps(Box<Steps>),
}

/// What steps need to know about this computer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Steps {
    /// `docker` or `podman`, if they may use one. Empty otherwise.
    pub program: String,
    /// What the containers of this job are called.
    pub name: String,
    /// Whose they are.
    pub label: String,
    pub cores: u32,
    pub memory: Option<u64>,
    /// Whether whoever started this may run something on the computer itself.
    pub commands: bool,
    /// The folder nobody gets to see.
    pub hide: Option<PathBuf>,
    pub user: Option<(u32, u32)>,
    pub secrets: BTreeMap<String, String>,
    /// The way back to the server: the port, and the key.
    pub door: Option<(u16, String)>,
    /// The address of this computer from inside a container.
    pub gateway: String,
    /// What this computer is called.
    pub computer: String,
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
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Stop {
    /// Whoever started the keeper let go of it.
    LetGo,
    /// They said that there is no time to lose.
    Now,
    TooLong,
}

/// The pipe to whoever started this, and the clock.
pub(crate) struct Until {
    pipe: Receiver<()>,
    pub(crate) end: Instant,
}

impl Until {
    /// Waits a moment. An answer if it has to end.
    pub(crate) fn wait(&self) -> Option<Stop> {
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
    let asked = std::env::args_os().nth(1);
    let done = match asked.as_ref().and_then(|asked| asked.to_str()) {
        Some(ARGUMENT) => keep(),
        Some(LAUNCH) => launch(),
        _ => return,
    };
    std::process::exit(match done {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("{why}");
            NO_START
        }
    });
}

/// How a launcher ends if it could not become the command. The same as for a shell
/// that does not find a program.
const NO_START: i32 = 127;

/// What a launcher becomes.
#[derive(Serialize, Deserialize)]
struct Launch {
    args: Vec<String>,
    env: BTreeMap<String, String>,
    /// A folder to stay out of, if that is up to the launcher.
    hide: Option<PathBuf>,
    /// Whether it stays who it is. A container of the same job is root, and can leave a
    /// program in the folder of the job that makes whoever starts it root as well.
    #[serde(default)]
    stays: bool,
}

/// Becomes a command, with the environment that somebody chose for it.
///
/// That environment must not reach anything before this. With `LD_PRELOAD` or `PATH`
/// in it, somebody could have their own code run by the program that hides the key,
/// before it is hidden.
fn launch() -> Result<()> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let Launch {
        args,
        env,
        hide,
        stays,
    } = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    if stays {
        rustix::thread::set_no_new_privs(true).map_err(|e| e.to_string())?;
    }
    let _ = stays;
    #[cfg(target_os = "linux")]
    if let Some(hide) = &hide {
        super::fence::keep_out(hide)?;
    }
    #[cfg(not(target_os = "linux"))]
    if hide.is_some() {
        return Err("this system hides folders in another way".into());
    }
    let mut command = plain(&args);
    command.env_clear().envs(env).stdin(Stdio::null());
    #[cfg(unix)]
    {
        let e = std::os::unix::process::CommandExt::exec(&mut command);
        Err(format!("{} cannot be started: {e}", args[0]))
    }
    #[cfg(not(unix))]
    {
        let done = command.status().map_err(|e| e.to_string())?;
        std::process::exit(done.code().unwrap_or(NO_START));
    }
}

/// Whether something can be the name of a variable. The server has looked already,
/// and is not believed.
fn is_name(name: &str) -> bool {
    let mut signs = name.chars();
    signs
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && signs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn keep() -> Result<()> {
    let mut pipe = BufReader::new(std::io::stdin());
    let mut line = String::new();
    pipe.read_line(&mut line).map_err(|e| e.to_string())?;
    let task: Task = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    // Not through a link: the job may run as the same account and point these at
    // the key of the computer, which this program can read.
    let held = super::files::make(&task.folder.join(HELD)).map_err(|e| e.to_string())?;
    held.try_lock()
        .map_err(|e| format!("this job has a keeper: {e}"))?;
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
    if let Some(name) = task.env.keys().find(|name| !is_name(name)) {
        return Err(format!("{name:?} is no name for a variable"));
    }
    let ended = match &task.how {
        How::Command { args, hide, user } => command(&task, args, hide.as_deref(), *user, &until),
        How::Container { .. } => container(&task, &until),
        How::Steps(steps) => crate::steps::run(&task, steps, &until),
    };
    let text = serde_json::to_vec(&ended).map_err(|e| e.to_string())?;
    // Whole or not at all, because whoever reads it believes it.
    let (new, place) = (task.folder.join("ended.new"), task.folder.join(ENDED));
    let done = super::files::make(&new).and_then(|mut file| {
        file.write_all(&text)?;
        file.sync_all()
    });
    done.and_then(|()| std::fs::rename(&new, &place))
        .map_err(|e| e.to_string())
}

/// Starts something in a group of its own, so that everything it starts can be
/// ended with it.
fn start(command: &mut Command) -> std::io::Result<Child> {
    start_with(command, Stdio::null())
}

fn start_with(command: &mut Command, stdin: Stdio) -> std::io::Result<Child> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    command.stdin(stdin).spawn()
}

/// Ends everything in the group of a process.
#[cfg(unix)]
pub(crate) fn end_group(child: &Child, gently: bool) {
    use rustix::process::{Pid, Signal, kill_process_group};
    let signal = if gently { Signal::TERM } else { Signal::KILL };
    if let Some(pid) = Pid::from_raw(child.id() as i32) {
        let _ = kill_process_group(pid, signal);
    }
}

#[cfg(not(unix))]
pub(crate) fn end_group(child: &Child, _gently: bool) {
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
            Stop::LetGo | Stop::Now => {
                "the program on the computer ended in the middle of it".into()
            }
            Stop::TooLong => format!("it took longer than {} seconds", limit.as_secs()),
        }),
        too_long: *stop == Stop::TooLong,
        ..Ended::default()
    }
}

/// What of our own environment a command gets. Everything else could be a secret of
/// whoever started this program.
const PASSED: [&str; 9] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "TZ",
    "TERM",
    "SHELL",
    "USER",
    "LOGNAME",
    "SYSTEMROOT",
];

fn command(
    task: &Task,
    args: &[String],
    hide: Option<&Path>,
    user: Option<(u32, u32)>,
    until: &Until,
) -> Ended {
    let work = task.folder.join(WORK);
    let Prepared { mut command, says } = match prepared(args, &task.env, hide, user, &work) {
        Ok(ready) => ready,
        Err(why) => return never(why),
    };
    command.current_dir(&work);
    let mut child = match start_with(&mut command, Stdio::piped()) {
        Ok(child) => child,
        Err(e) => return never(format!("a command cannot be started: {e}")),
    };
    if let Some(mut pipe) = child.stdin.take() {
        // If it is gone already, it says why at its end.
        let _ = pipe.write_all(&says);
    }
    if let Ok(mut file) = super::files::make(&task.folder.join(GROUP)) {
        let _ = file.write_all(child.id().to_string().as_bytes());
    }
    match follow(&mut child, until) {
        Ok(status) => with(status),
        Err(stop) => stopped(&stop, task.limit),
    }
}

/// A command that is ready to start, and what it has to be told first.
pub(crate) struct Prepared {
    pub command: Command,
    pub says: Vec<u8>,
}

/// Gets a command ready that cannot see the folder `hide`. Nothing that somebody chose,
/// neither its environment nor its arguments, reaches anything before it is the command.
/// `home` is where it is at home if it runs as somebody else.
pub(crate) fn prepared(
    args: &[String],
    env: &BTreeMap<String, String>,
    hide: Option<&Path>,
    user: Option<(u32, u32)>,
    home: &Path,
) -> Result<Prepared> {
    let more = env;
    let ours: BTreeMap<String, String> = PASSED
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), std::env::var(name).ok()?)))
        .collect();
    let mut env = ours.clone();
    match user {
        None => {
            let home = std::env::home_dir();
            env.extend(home.map(|home| ("HOME".to_owned(), home.display().to_string())));
        }
        // Whoever that is has no home here, and is not us.
        Some(_) => {
            env.insert("HOME".to_owned(), home.display().to_string());
            env.retain(|name, _| name != "USER" && name != "LOGNAME");
        }
    }
    env.extend(more.clone());
    // This program once more, which becomes the command at the very end.
    let program = std::env::current_exe().map_err(|e| format!("this program: {e}"))?;
    let program = program.display().to_string();
    let launcher = [program, LAUNCH.to_owned()];
    let (mut command, hide) = match hide {
        None => (plain(&launcher), None),
        Some(hide) => hiding(hide, &launcher)?,
    };
    command.env_clear().envs(ours);
    #[cfg(unix)]
    if let Some((user, group)) = user {
        use std::os::unix::process::CommandExt;
        command.uid(user).gid(group);
    }
    let launch = Launch {
        args: args.to_vec(),
        env,
        hide,
        stays: user.is_some(),
    };
    let says = serde_json::to_vec(&launch).map_err(|e| e.to_string())?;
    Ok(Prepared { command, says })
}

fn plain(args: &[String]) -> Command {
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]);
    command
}

/// A command that cannot see a folder, whoever runs it, and what the launcher still
/// has to hide by itself.
#[cfg(target_os = "macos")]
pub(crate) fn hiding(hide: &Path, args: &[String]) -> Result<(Command, Option<PathBuf>)> {
    let written = |path: &Path| {
        let path = path.to_str();
        let path = path.ok_or("the folder of this program has an odd name")?;
        // As a text in that language: only these two mean something there.
        Ok::<_, String>(path.replace('\\', "\\\\").replace('"', "\\\""))
    };
    let above = hide.ancestors().skip(1);
    let above: Result<String> = above
        .map(|one| Ok(format!("(literal \"{}\")", written(one)?)))
        .collect();
    // The rules are about paths. If a folder above it could be moved, the key would
    // have another one, and could be read there.
    let rules = format!(
        "(version 1)(allow default)\
         (deny file-read* file-write* (subpath \"{}\"))\
         (deny file-write-unlink {})\
         (deny mach-priv-task-port)",
        written(hide)?,
        above?,
    );
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.args(["-p", &rules]).args(args);
    Ok((command, None))
}

/// The same on Linux. Most of the time the launcher does it. Where the system has no
/// Landlock, an empty folder is put over it, in a view of the disk that only this
/// command has. The second `unshare` gives up the right to take that away again.
#[cfg(target_os = "linux")]
pub(crate) fn hiding(hide: &Path, args: &[String]) -> Result<(Command, Option<PathBuf>)> {
    if rustix::process::geteuid().is_root() {
        // Root runs it as somebody else, who cannot read the folder.
        return Ok((plain(args), None));
    }
    if super::fence::is_there() {
        return Ok((plain(args), Some(hide.to_owned())));
    }
    const COVER: &str = "mount -t tmpfs -o size=4k,mode=000 none \"$1\" && u=$2 g=$3 && shift 3 && \
         exec unshare --user --mount --map-user=\"$u\" --map-group=\"$g\" -- \"$@\"";
    let (user, group) = (rustix::process::geteuid(), rustix::process::getegid());
    let mut command = Command::new("unshare");
    command
        .args(["--user", "--map-root-user", "--mount", "--"])
        .args(["sh", "-c", COVER, "sh"])
        .arg(hide)
        .args([user.as_raw().to_string(), group.as_raw().to_string()])
        .args(args);
    Ok((command, None))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn hiding(_: &Path, _: &[String]) -> Result<(Command, Option<PathBuf>)> {
    Err("commands cannot be kept away from the key of this computer here yet".into())
}

/// Runs the program that runs containers, and shows what it says.
fn step(program: &str, args: &[&str], until: &Until) -> std::result::Result<ExitStatus, Ended> {
    let mut command = Command::new(program);
    command.args(args);
    // It says that it worked, and what went wrong is said by whoever asked.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child =
        start(&mut command).map_err(|e| never(format!("{program} cannot be started: {e}")))?;
    follow(&mut child, until).map_err(|stop| stopped(&stop, Duration::ZERO))
}

/// What it says, in one piece.
fn asks(program: &str, args: &[&str]) -> Option<String> {
    let said = Command::new(program).args(args).output().ok()?;
    let text = String::from_utf8(said.stdout).ok()?;
    said.status.success().then(|| text.trim().to_owned())
}

/// Where values with several lines are in a container, until its script has read
/// them.
const ENV_INSIDE: &str = "/nbk-env";

/// The environment of a container, written so that the program which makes the
/// container never has it in its own. With `PATH`, `DOCKER_HOST` or `LD_PRELOAD` in
/// there, somebody could have it run their code on this computer.
struct Env {
    /// Everything that fits in one line.
    file: PathBuf,
    /// A folder with everything else, a file for each.
    lines: PathBuf,
    /// What to run. A script reads that folder first.
    args: Vec<String>,
}

impl Env {
    fn write(task: &Task, args: &[String]) -> Result<Self> {
        let wrong = |e: std::io::Error| e.to_string();
        let it = Self {
            file: task.folder.join("env"),
            lines: task.folder.join("lines"),
            args: args.to_vec(),
        };
        let one_line = |value: &str| !value.contains(['\n', '\r']);
        let short = task.env.iter().filter(|(_, value)| one_line(value));
        let short: String = short
            .map(|(name, value)| format!("{name}={value}\n"))
            .collect();
        std::fs::write(&it.file, short).map_err(wrong)?;
        let long: Vec<_> = task
            .env
            .iter()
            .filter(|(_, value)| !one_line(value))
            .collect();
        if long.is_empty() {
            return Ok(it);
        }
        let script = match args {
            [shell, how, script] if shell == "sh" && how == "-ec" => script,
            _ => {
                let name = long[0].0;
                let why = "has several lines, which only works with a script";
                return Err(format!("{name} {why}"));
            }
        };
        std::fs::create_dir(&it.lines).map_err(wrong)?;
        let mut before = String::new();
        for (name, value) in long {
            std::fs::write(it.lines.join(name), value).map_err(wrong)?;
            // The x keeps the empty lines at the end, which a shell would drop.
            before += &format!(
                "{name}=$(cat {ENV_INSIDE}/{name}; echo x); {name}=${{{name}%x}}; export {name}; "
            );
        }
        before += &format!("rm -rf {ENV_INSIDE} 2>/dev/null || true; ");
        Ok(Self {
            args: vec!["sh".into(), "-ec".into(), before + script],
            ..it
        })
    }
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
    create.args([
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "4096",
    ]);
    if let Some(memory) = memory {
        create.args(["--memory", &memory.to_string()]);
    }
    let env = match Env::write(task, args) {
        Ok(env) => env,
        Err(why) => return never(why),
    };
    create.arg("--env-file").arg(&env.file);
    create
        .arg("--")
        .arg(image)
        .args(&env.args)
        .stdout(Stdio::null());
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
    let _ = std::fs::remove_file(&env.file);
    let copies = [(task.folder.join(WORK), INSIDE), (env.lines, ENV_INSIDE)];
    for (from, to) in copies {
        if !from.is_dir() {
            continue;
        }
        let from_all = format!("{}/.", from.display());
        match step(program, &["cp", &from_all, &format!("{name}:{to}")], until) {
            Ok(status) if status.success() => {}
            Ok(_) => return never("its files could not be put in the container"),
            Err(ended) => return ended,
        }
    }
    // Secrets with several lines do not stay on this computer for longer than this.
    let _ = std::fs::remove_dir_all(task.folder.join("lines"));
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
    let (state, code) = (
        about.next(),
        about.next().and_then(|code| code.parse().ok()),
    );
    let no_memory = about.next() == Some("true");
    let error = about.next().filter(|error| !error.is_empty());
    if state == Some("created") {
        return never(error.unwrap_or("the container did not start").to_owned());
    }
    let out = task.folder.join("out");
    for path in keep {
        let from = format!("{name}:{INSIDE}/{path}");
        let to = out.join(path);
        // The folders of the way there, with no link among them. A job can leave one
        // that leads out, and then what is copied would land somewhere else on the
        // computer.
        let rel = Path::new(path).parent().unwrap_or(Path::new(""));
        if super::files::make_dirs(&out, rel).is_ok() {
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_folder_cannot_be_moved_to_where_it_is_not_hidden() {
        let folder = tempfile::tempdir().unwrap();
        let top = folder.path().canonicalize().unwrap();
        let hide = top.join("a/b \"c\"/worker");
        std::fs::create_dir_all(&hide).unwrap();
        std::fs::write(hide.join("key"), "sesame").unwrap();
        let run = |script: &str| {
            let args = ["sh", "-c", script].map(str::to_owned);
            let (mut command, rest) = hiding(&hide, &args).unwrap();
            assert_eq!(rest, None);
            let done = command.current_dir(&top).output().unwrap();
            String::from_utf8_lossy(&done.stdout).into_owned()
        };
        for attack in [
            "cat a/b*/worker/key",
            "mv a z; cat z/b*/worker/key",
            "mv a/b* z; cat z/worker/key",
            "mv a/b*/worker z; cat z/key",
            "ln a/b*/worker/key z; cat z",
            "ln -s a/b*/worker z; cat z/key",
            "cp -R a z; cat z/b*/worker/key",
        ] {
            assert_eq!(run(attack), "", "{attack}");
            let _ = std::fs::remove_dir_all(top.join("z"));
            let _ = std::fs::remove_file(top.join("z"));
            assert!(hide.join("key").exists(), "{attack}");
        }
        // Everything next to it is as it was.
        assert_eq!(
            run("echo fine > a/new; mv a/new a/newer; cat a/newer"),
            "fine\n"
        );
    }
}
