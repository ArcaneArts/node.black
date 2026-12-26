//! Running the Git of this computer, without getting in the way of the person whose checkout it is.

use base64::Engine;
use nbk_core::{Error, Result};
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use url::Url;

/// How often to look whether Git is done, or should end.
const LOOKS: Duration = Duration::from_millis(30);
/// The most that is kept of what Git says about its work.
const TALK: usize = 64 * 1024;

/// What counts for every command of ours, and for none of theirs.
const SETTINGS: &[(&str, &str)] = &[
    // Their hooks are for what they do, and not for what we do.
    ("core.hooksPath", "/dev/null"),
    ("core.fsmonitor", "false"),
    ("core.quotePath", "false"),
    ("submodule.recurse", "false"),
    ("fetch.recurseSubmodules", "false"),
    // They tidy up by themselves, whenever they do something.
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("commit.gpgSign", "false"),
    // The key would go along to wherever that leads.
    ("http.followRedirects", "false"),
    // Nothing may ask for our key, or keep it.
    ("credential.helper", ""),
];

/// The Git of this computer.
#[derive(Debug, Clone)]
pub(crate) struct Git {
    program: PathBuf,
    /// The address that the key is for, and the header with the key.
    key: Option<(String, String)>,
}

/// What Git said.
pub(crate) struct Said {
    pub out: Vec<u8>,
    /// What it said about its work, or about what is wrong.
    pub talk: String,
    pub fine: bool,
}

impl Said {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).trim().to_owned()
    }

    /// What is wrong, for people. Nobody answering is no mistake, and is tried again.
    pub fn wrong(&self) -> Error {
        let gone = [
            "Could not resolve host",
            "Failed to connect",
            "Couldn't connect",
            "Connection refused",
            "Connection reset",
            "Connection timed out",
            "Operation timed out",
            "Recv failure",
            "Send failure",
            "Empty reply from server",
            "the remote end hung up",
            "early EOF",
            "RPC failed",
            "returned error: 429",
            "returned error: 502",
            "returned error: 503",
            "returned error: 504",
        ];
        if gone.iter().any(|one| self.talk.contains(one)) {
            return offline();
        }
        let lines = self.talk.lines().map(str::trim);
        let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with("hint:"));
        let first = lines
            .clone()
            .find(|line| line.starts_with("fatal:") || line.starts_with("error:"));
        let line = first.or_else(|| lines.next()).unwrap_or("it did not work");
        let line = line
            .trim_start_matches("fatal: ")
            .trim_start_matches("error: ");
        Error::refused(format!("Git says: {line}"))
    }
}

/// The same as no connection.
pub(crate) fn offline() -> Error {
    Error::Unavailable {
        what: "the server".into(),
    }
}

/// Where Git can be. An app that was not started from a terminal has almost no `PATH`.
fn places() -> Vec<PathBuf> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let mut all: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    for more in ["/opt/homebrew/bin", "/usr/local/bin"] {
        all.push(more.into());
    }
    for (var, more) in [
        ("ProgramFiles", "Git\\cmd"),
        ("LOCALAPPDATA", "Programs\\Git\\cmd"),
    ] {
        all.extend(std::env::var_os(var).map(|at| Path::new(&at).join(more)));
    }
    if cfg!(target_os = "macos") {
        // What is at /usr/bin/git only leads to one of these. If there is none, it opens a window
        // that offers to install something, and nobody asked for that.
        all.retain(|at| at != Path::new("/usr/bin"));
        all.push("/Library/Developer/CommandLineTools/usr/bin".into());
        all.push("/Applications/Xcode.app/Contents/Developer/usr/bin".into());
    }
    all.into_iter().map(|at| at.join(name)).collect()
}

impl Git {
    /// Finds it, and gives it the key for one server.
    pub fn new(address: &Url, user: &str, key: &str) -> Result<Self> {
        let program = places().into_iter().find(|one| one.is_file());
        let program = program.ok_or_else(|| {
            Error::refused(match cfg!(target_os = "macos") {
                true => "Git is not on this Mac. `xcode-select --install` in a terminal gets it",
                false => "Git is not on this computer. It is at git-scm.com",
            })
        })?;
        let both = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{key}"));
        Ok(Self {
            program,
            key: Some((
                format!("http.{address}.extraHeader"),
                format!("Authorization: Basic {both}"),
            )),
        })
    }

    fn command(&self, at: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command
            .current_dir(at)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS", "")
            .env("GIT_ALLOW_PROTOCOL", "http:https")
            // Looking takes no lock, or their own Git would find one at a bad moment.
            .env("GIT_OPTIONAL_LOCKS", "0");
        for theirs in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_CONFIG_PARAMETERS",
        ] {
            command.env_remove(theirs);
        }
        // Settings go through the environment, and not through the command, which everybody on this
        // computer can see.
        let key = self.key.iter().map(|(name, value)| (&**name, &**value));
        let mut count = 0;
        for (name, value) in SETTINGS.iter().copied().chain(key) {
            command.env(format!("GIT_CONFIG_KEY_{count}"), name);
            command.env(format!("GIT_CONFIG_VALUE_{count}"), value);
            count += 1;
        }
        command.env("GIT_CONFIG_COUNT", count.to_string());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            // Or a black window comes up for a moment, each time.
            const NO_WINDOW: u32 = 0x0800_0000;
            std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
        }
        command
    }

    /// Runs it in a folder. Ends it early if `stop` says so, which counts as no connection.
    pub fn run<A: AsRef<OsStr>>(
        &self,
        at: &Path,
        args: impl IntoIterator<Item = A>,
        more: &[(&str, &OsStr)],
        stop: &dyn Fn() -> bool,
        heard: &dyn Fn(&str),
    ) -> Result<Said> {
        let mut command = self.command(at);
        command.args(args);
        for (name, value) in more {
            command.env(name, value);
        }
        let broken = |e: std::io::Error| Error::refused(format!("Git does not start: {e}"));
        let mut child = command.spawn().map_err(broken)?;
        let mut from = child.stdout.take();
        let out = thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(from) = &mut from {
                let _ = from.read_to_end(&mut all);
            }
            all
        });
        let talk = Arc::new(Mutex::new(Vec::new()));
        let (to, mut from) = (talk.clone(), child.stderr.take());
        let talks = thread::spawn(move || {
            let mut part = [0; 4096];
            while let Some(from) = &mut from {
                match from.read(&mut part) {
                    Ok(read) if read > 0 => {
                        let mut all = to.lock().unwrap_or_else(PoisonError::into_inner);
                        all.extend_from_slice(&part[..read]);
                        let over = all.len().saturating_sub(TALK);
                        all.drain(..over);
                    }
                    _ => return,
                }
            }
        });
        let mut last = String::new();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(broken)? {
                break Some(status);
            }
            if stop() {
                #[cfg(unix)]
                if let Some(group) = rustix::process::Pid::from_raw(child.id().cast_signed()) {
                    let _ =
                        rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
                }
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            let now = {
                let all = talk.lock().unwrap_or_else(PoisonError::into_inner);
                let all = String::from_utf8_lossy(&all).into_owned();
                let line = all
                    .rsplit(['\r', '\n'])
                    .find(|line| !line.trim().is_empty());
                line.unwrap_or_default().to_owned()
            };
            if now != last {
                heard(&now);
                last = now;
            }
            thread::sleep(LOOKS);
        };
        let out = out.join().unwrap_or_default();
        let _ = talks.join();
        let Some(status) = status else {
            return Err(offline());
        };
        let talk = talk.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(Said {
            out,
            talk: String::from_utf8_lossy(&talk).into_owned(),
            fine: status.success(),
        })
    }

    /// The same for something short. An error if Git says no.
    pub fn ok<A: AsRef<OsStr>>(
        &self,
        at: &Path,
        args: impl IntoIterator<Item = A>,
        stop: &dyn Fn() -> bool,
    ) -> Result<String> {
        let said = self.run(at, args, &[], stop, &|_| {})?;
        match said.fine {
            true => Ok(said.text()),
            false => Err(said.wrong()),
        }
    }

    /// The same, where no is an answer.
    pub fn maybe<A: AsRef<OsStr>>(
        &self,
        at: &Path,
        args: impl IntoIterator<Item = A>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<String>> {
        let said = self.run(at, args, &[], stop, &|_| {})?;
        Ok(said.fine.then(|| said.text()))
    }
}
