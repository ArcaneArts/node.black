//! Starting `git`, always in the same way.

use super::{Error, Git, Repo, Result};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The name that Git notes next to a branch when we move it. The mail address
/// next to it is the ID of whoever wanted that.
pub(super) const US: &str = "node.black";
/// The same for something that a job pushed with its key.
pub(super) const JOB: &str = "node.black job";
/// The address if it was nobody in particular.
pub(super) const NOBODY: &str = "node.black@localhost";
/// How long most things may take.
pub(super) const SOON: Duration = Duration::from_secs(60);
/// How long a big job may take: an import, an archive, tidying up.
pub(super) const LONG: Duration = Duration::from_secs(60 * 60);
/// How much an answer may be, if it is read in one go.
const MOST: u64 = 256 * 1024 * 1024;
/// How long Git gets to clean up after it is told to stop.
const GRACE: Duration = Duration::from_secs(2);
/// The same for a push, which can have a lot to clean up.
#[cfg(unix)]
const TIDY: Duration = Duration::from_secs(20);

/// Settings for every run. They win over those in the repository.
const SETTINGS: &[(&str, &str)] = &[
    // Who moved a branch, also for one that was made by a push. Git leaves this
    // out in a bare repository.
    ("core.logAllRefUpdates", "always"),
    // Only our own hooks, and only while serving.
    ("core.hooksPath", "/dev/null"),
    // The folder belongs to us, whoever owns it on disk.
    ("safe.directory", "*"),
    // What we confirm has to survive losing power.
    ("core.fsync", "all"),
    ("core.fsyncMethod", "fsync"),
    // Two changes to one branch at the same moment wait for each other. Flushing
    // can take a while on a busy disk, and Git by itself waits a tenth of a
    // second.
    ("core.filesRefLockTimeout", "5000"),
    ("core.packedRefsTimeout", "5000"),
    // Names stay the way they were pushed, on every computer.
    ("core.precomposeUnicode", "false"),
    ("core.ignoreCase", "false"),
    ("core.quotePath", "false"),
    // We decide when to tidy up.
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("receive.autogc", "false"),
    // Check what comes in. The three exceptions are harmless mistakes in the
    // history of many old projects.
    ("transfer.fsckObjects", "true"),
    ("fetch.fsck.badTimezone", "ignore"),
    ("fetch.fsck.missingSpaceBeforeDate", "ignore"),
    ("fetch.fsck.zeroPaddedFilemode", "ignore"),
    ("receive.fsck.badTimezone", "ignore"),
    ("receive.fsck.missingSpaceBeforeDate", "ignore"),
    ("receive.fsck.zeroPaddedFilemode", "ignore"),
    // One file to flush for a push, and not hundreds.
    ("transfer.unpackLimit", "1"),
    // Lets people clone without the big files.
    ("uploadpack.allowFilter", "true"),
];

/// A `git` command that knows its place, its limits and its excuses.
pub(super) struct Run {
    git: Git,
    command: Command,
    name: String,
    settings: Vec<(String, String)>,
    input: Vec<u8>,
    needs: Option<(u32, u32)>,
    good: &'static [i32],
    limit: Duration,
}

impl Git {
    /// A command that is not about one repository.
    pub(super) fn run(&self, name: &str) -> Run {
        let mut command = Command::new(&*self.program);
        command.env_clear();
        for keep in ["PATH", "TMPDIR", "SYSTEMROOT", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(keep) {
                command.env(keep, value);
            }
        }
        let letters = if cfg!(target_os = "macos") {
            "UTF-8"
        } else {
            "C.UTF-8"
        };
        let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
        command
            .env("LC_CTYPE", letters)
            .env("LC_MESSAGES", "C")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", nothing)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ADVICE", "0")
            // The only way to reach another repository is through the disk.
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_NO_LAZY_FETCH", "1")
            // Someone could push a "replacement" that shows other contents
            // under a known ID.
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_COMMITTER_NAME", US)
            .env("GIT_COMMITTER_EMAIL", NOBODY)
            .arg(name);
        Run {
            git: self.clone(),
            command,
            name: format!("git {name}"),
            settings: Vec::new(),
            input: Vec::new(),
            needs: None,
            good: &[0],
            limit: SOON,
        }
    }
}

impl Repo {
    /// A command about this repository.
    pub(super) fn run(&self, name: &str) -> Run {
        let mut run = self.git.run(name);
        run.command.current_dir(&self.folder).env("GIT_DIR", ".");
        if let Some(who) = &self.who {
            run.command.env("GIT_COMMITTER_EMAIL", who);
            if self.by_job {
                run.command.env("GIT_COMMITTER_NAME", JOB);
            }
        }
        run
    }
}

impl Run {
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.command.arg(arg);
        self
    }
    pub fn args<A: AsRef<OsStr>>(mut self, args: impl IntoIterator<Item = A>) -> Self {
        self.command.args(args);
        self
    }
    pub fn env(mut self, name: &str, value: impl AsRef<OsStr>) -> Self {
        self.command.env(name, value);
        self
    }
    pub fn without_env(mut self, name: &str) -> Self {
        self.command.env_remove(name);
        self
    }
    /// A setting for this run. It wins over all others.
    pub fn set(mut self, name: &str, value: &str) -> Self {
        self.settings.push((name.into(), value.into()));
        self
    }
    /// What it reads.
    pub fn input(mut self, input: Vec<u8>) -> Self {
        self.input = input;
        self
    }
    /// The first Git that can do this. Only looked at if it fails.
    pub fn needs(mut self, major: u32, minor: u32) -> Self {
        self.needs = Some((major, minor));
        self
    }
    /// The exit codes that are answers. Zero is one unless left out.
    pub fn accepts(mut self, codes: &'static [i32]) -> Self {
        self.good = codes;
        self
    }
    /// How long it may take.
    pub fn within(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }

    /// Runs it to the end and gives what it printed.
    pub fn output(self) -> Result<Vec<u8>> {
        self.answer().map(|(_, out)| out)
    }

    /// Runs it to the end and gives its exit code too.
    pub fn answer(self) -> Result<(i32, Vec<u8>)> {
        let mut stream = self.stream()?;
        let mut out = Vec::new();
        let read = (&mut stream).take(MOST + 1).read_to_end(&mut out);
        if out.len() as u64 > MOST {
            return Err(Error::TooBig {
                what: format!("the answer of {}", stream.name),
                bytes: out.len() as u64,
                limit: MOST,
            });
        }
        let code = stream.finish()?;
        read.map_err(|e| Error::disk(Path::new("git"), &e))?;
        Ok((code, out))
    }

    /// Starts it, to read what it prints while it works.
    pub fn stream(mut self) -> Result<Stream> {
        let said = temporary()?;
        let copy = said
            .try_clone()
            .map_err(|e| Error::disk(Path::new("a temporary file"), &e))?;
        self.command.stdout(Stdio::piped()).stderr(copy);
        if self.input.is_empty() {
            self.command.stdin(Stdio::null());
        } else {
            let mut input = temporary()?;
            let written = input.write_all(&self.input).and_then(|()| input.rewind());
            written.map_err(|e| Error::disk(Path::new("a temporary file"), &e))?;
            self.command.stdin(input);
        }
        let mut child = self.start()?;
        let out = child.stdout.take().expect("asked for above");
        let child = Arc::new(Mutex::new(child));
        let late = Arc::new(AtomicBool::new(false));
        let watch = watch(Arc::clone(&child), Arc::clone(&late), self.limit);
        Ok(Stream {
            git: self.git,
            name: self.name,
            needs: self.needs,
            good: self.good,
            out,
            child,
            late,
            said,
            _watch: watch,
            done: false,
        })
    }

    /// Starts it with whatever input and output the command was given.
    pub fn start(&mut self) -> Result<Child> {
        let settings = SETTINGS.iter().map(|(n, v)| (*n, *v));
        let own = self.settings.iter().map(|(n, v)| (n.as_str(), v.as_str()));
        let all: Vec<_> = settings.chain(own).collect();
        self.command.env("GIT_CONFIG_COUNT", all.len().to_string());
        for (at, (name, value)) in all.iter().enumerate() {
            self.command
                .env(format!("GIT_CONFIG_KEY_{at}"), name)
                .env(format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        // Git starts others for the real work. In a group of its own, they can
        // be stopped together.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut self.command, 0);
        self.command.spawn().map_err(|e| {
            // The same error comes back for a missing program and for a missing
            // folder to run it in.
            match self.command.get_current_dir() {
                Some(folder) if !folder.is_dir() => Error::NotARepository {
                    folder: folder.display().to_string(),
                },
                _ if e.kind() == io::ErrorKind::InvalidInput => {
                    Error::bad(&self.name, "a name cannot have a zero byte in it")
                }
                _ => Error::NoGit {
                    program: self.git.program.display().to_string(),
                    why: e.to_string(),
                },
            }
        })
    }

    /// For commands that are connected to something else than us.
    pub fn command(&mut self) -> &mut Command {
        &mut self.command
    }
}

fn temporary() -> Result<std::fs::File> {
    tempfile::tempfile().map_err(|e| Error::disk(&std::env::temp_dir(), &e))
}

/// Stops a command when its time is up. Dropping what this returns calls it
/// off.
fn watch(child: Arc<Mutex<Child>>, late: Arc<AtomicBool>, limit: Duration) -> Sender<()> {
    let (watch, over) = channel::<()>();
    std::thread::spawn(move || {
        if over.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
            late.store(true, Ordering::SeqCst);
            stop(&child);
        }
    });
    watch
}

/// Asks Git and everything it started to stop, so that they can remove their lock
/// files, and ends them if they do not.
pub(super) fn stop(child: &Mutex<Child>) {
    #[cfg(unix)]
    let tell = |signal| {
        let mut child = hold(child);
        // Still ours: it has not been waited for.
        if let (Ok(None), Ok(id)) = (child.try_wait(), i32::try_from(child.id()))
            && let Some(id) = rustix::process::Pid::from_raw(id)
        {
            let _ = rustix::process::kill_process_group(id, signal);
        }
    };
    #[cfg(unix)]
    {
        tell(rustix::process::Signal::TERM);
        let mut waited = Duration::ZERO;
        while waited < GRACE {
            if !matches!(hold(child).try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            waited += Duration::from_millis(5);
        }
        tell(rustix::process::Signal::KILL);
    }
    let _ = hold(child).kill();
    let _ = hold(child).wait();
}

/// Stops a push. Git gets the objects with a second program, in a folder that it
/// removes if something goes wrong. If both ended at the same moment, that folder
/// would stay, because one still writes while the other one tidies up. So the
/// second goes first, and Git finds out by itself.
pub(super) fn stop_push(child: &Mutex<Child>) {
    #[cfg(unix)]
    {
        let id = hold(child).id();
        for other in in_group(id).into_iter().filter(|other| *other != id) {
            let other = i32::try_from(other).ok();
            if let Some(other) = other.and_then(rustix::process::Pid::from_raw) {
                let _ = rustix::process::kill_process(other, rustix::process::Signal::TERM);
            }
        }
        let mut waited = Duration::ZERO;
        while waited < TIDY {
            if !matches!(hold(child).try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            waited += Duration::from_millis(5);
        }
    }
    stop(child);
}

/// The programs in a process group. None if the system does not tell.
#[cfg(unix)]
fn in_group(group: u32) -> Vec<u32> {
    let listed = Command::new("ps").args(["-A", "-o", "pid=,pgid="]).output();
    let Ok(listed) = listed else {
        return Vec::new();
    };
    let listed = String::from_utf8_lossy(&listed.stdout);
    let both = listed.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
    });
    both.filter(|(_, of): &(u32, u32)| *of == group)
        .map(|(id, _)| id)
        .collect()
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Waits for a child without keeping others from stopping it.
pub(super) fn wait(child: &Mutex<Child>) -> io::Result<std::process::ExitStatus> {
    let mut pause = Duration::from_micros(100);
    loop {
        if let Some(status) = hold(child).try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    }
}

/// A command that is running. Read what it prints, then call `finish`. Dropping
/// it stops the command.
pub(super) struct Stream {
    git: Git,
    name: String,
    needs: Option<(u32, u32)>,
    good: &'static [i32],
    out: ChildStdout,
    child: Arc<Mutex<Child>>,
    late: Arc<AtomicBool>,
    said: std::fs::File,
    _watch: Sender<()>,
    done: bool,
}

impl Read for Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.out.read(into)
    }
}

impl Stream {
    /// Waits for the end, and says whether it went well.
    pub fn finish(mut self) -> Result<i32> {
        self.end()
    }

    /// As [`finish`](Self::finish), for when it is still needed.
    pub fn end(&mut self) -> Result<i32> {
        let status = wait(&self.child).map_err(|e| Error::disk(Path::new("git"), &e))?;
        self.done = true;
        if self.late.load(Ordering::SeqCst) {
            return Err(Error::TookTooLong {
                what: self.name.clone(),
            });
        }
        match status.code() {
            Some(code) if self.good.contains(&code) => Ok(code),
            _ => Err(self.excuse(&status.to_string())),
        }
    }

    fn excuse(&mut self, status: &str) -> Error {
        let mut said = Vec::new();
        let _ = self.said.rewind();
        let _ = (&mut self.said).take(64 * 1024).read_to_end(&mut said);
        excuse(&self.git, &self.name, self.needs, &said, status)
    }
}

/// Why a command failed. If it needs a newer Git than this one, that is why.
pub(super) fn excuse(
    git: &Git,
    name: &str,
    needs: Option<(u32, u32)>,
    said: &[u8],
    status: &str,
) -> Error {
    if let Some(needs) = needs
        && let Ok((has, known)) = version(git)
        && known < needs
    {
        return Error::OldGit {
            program: git.program.display().to_string(),
            has,
            needs: format!("{}.{}", needs.0, needs.1),
        };
    }
    let said = String::from_utf8_lossy(said);
    let lines = said.lines().map(|l| {
        let l = l.strip_prefix("fatal: ").unwrap_or(l);
        l.strip_prefix("error: ").unwrap_or(l).trim()
    });
    let why = lines
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    Error::Git {
        what: name.into(),
        why: if why.is_empty() { status.into() } else { why },
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.done {
            stop(&self.child);
        }
    }
}

/// What this Git calls itself, and its first two numbers.
pub(super) fn version(git: &Git) -> Result<(String, (u32, u32))> {
    let out = git.run("--version").output()?;
    let text = String::from_utf8_lossy(&out);
    let text = text.trim().trim_start_matches("git version ").to_owned();
    let mut numbers = text.split(['.', ' ', '-']).map_while(|n| n.parse().ok());
    let known = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    Ok((text, known))
}

/// Takes apart what Git separated with zero bytes.
pub(super) struct Pieces<'a> {
    rest: &'a [u8],
}

impl<'a> Pieces<'a> {
    pub fn of(all: &'a [u8]) -> Self {
        Self { rest: all }
    }
    /// The next piece, or an error if Git stopped early.
    pub fn need(&mut self) -> Result<&'a [u8]> {
        self.next()
            .ok_or_else(|| Error::damaged("Git's answer ends early"))
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        if self.rest.is_empty() {
            return None;
        }
        let end = self
            .rest
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(self.rest.len());
        let piece = &self.rest[..end];
        self.rest = self.rest.get(end + 1..).unwrap_or_default();
        Some(piece)
    }
}

/// Numbers and IDs that Git wrote.
pub(super) fn word(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap_or_default().trim()
}

/// An argument made of a word and a value, such as `--author=Sam`.
pub(super) fn joined(word: &str, value: impl AsRef<OsStr>) -> OsString {
    let mut arg = OsString::from(word);
    arg.push(value);
    arg
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use rustix::process::{Pid, test_kill_process};

    /// Git leaves the real work to others, and ending only Git would leave them
    /// running.
    #[test]
    fn what_it_started_is_stopped_with_it() {
        let git = Git::default();
        let mut run = git.run("version");
        run.command = Command::new("/bin/sh");
        run.command.args(["-c", "sleep 600 & echo $!; wait"]);
        run.command.stdout(Stdio::piped());
        let mut child = run.start().unwrap();
        let mut said = [0; 32];
        let read = child.stdout.as_mut().unwrap().read(&mut said).unwrap();
        let other = word(&said[..read]).trim().parse().unwrap();
        let other = Pid::from_raw(other).unwrap();
        assert!(test_kill_process(other).is_ok());
        stop(&Mutex::new(child));
        let mut left = 200;
        while test_kill_process(other).is_ok() {
            left -= 1;
            assert!(left > 0, "it is still at work");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
