//! `nbk sync`: a real folder on this computer and a folder on a server, kept in
//! step for as long as this runs.
//!
//! It uses the key that `nbk login` keeps. What it knows about a folder is in a
//! folder of its own that only its owner can read, so that several can run at once.
//!
//! Other computers in the same private network that keep the same files in step pass
//! large ones on directly, see `nbk-direct`. `--no-direct` turns that off.

use crate::keep;
use crate::there::{There, ask, runtime, shown, words};
use clap::Args;
use clap::builder::FalseyValueParser;
use nbk_core::op::GetMe;
use nbk_core::{Target, UserId};
use nbk_direct::{Direct, Place};
use nbk_remote::{How, Remote, Url, client};
use nbk_sync::{Away, Decision, Folder, FolderState, Line, NoPlace, Note, Why};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub struct Sync {
    #[command(flatten)]
    there: There,
    /// The folder on this computer
    folder: PathBuf,
    /// The folder on the server, such as /work/plans. If there is none yet, it is
    /// made
    to: Target,
    /// Stop as soon as both sides are the same, and do not go on
    #[arg(long)]
    once: bool,
    /// If half of the folder is gone: put it back from the server. Without this or
    /// the next one, it says so and waits
    #[arg(long, conflicts_with = "throw_away")]
    put_back: bool,
    /// If half of the folder is gone: it was meant that way, so it goes to the trash
    /// on the server too
    #[arg(long)]
    throw_away: bool,
    /// Do not keep it in step any more, for good. Both sides stay as they are
    #[arg(long, conflicts_with_all = ["once", "put_back", "throw_away"])]
    forget: bool,
    /// Get everything from the server, and give nothing to anybody else. Otherwise
    /// computers in the same private network, such as the one at home or in an office,
    /// pass large files straight to each other. For that this one listens there, on
    /// port 4746 or any other if that is taken, while such a computer is there. It
    /// gives a file only to whoever the server says may read it at that moment
    #[arg(long, env = "NBK_NO_DIRECT", value_parser = FalseyValueParser::new())]
    no_direct: bool,
    /// The smallest file to ask other computers for, in bytes. For measuring
    #[arg(long, env = "NBK_DIRECT_FROM", default_value_t = nbk_direct::LEAST, hide = true)]
    direct_from: u64,
    /// Only among programs on this very computer, for trying it out
    #[arg(long, env = "NBK_DIRECT_ALONE", value_parser = FalseyValueParser::new(), hide = true)]
    direct_alone: bool,
    /// After the server was put back from a backup: give it what only this computer
    /// has. Look first who can open the folder, because somebody may be in it again
    /// who had lost access since the backup
    #[arg(long, conflicts_with = "forget")]
    give_back: bool,
    /// What to call this computer in the names of second versions. Left out, the
    /// name it has
    #[arg(long)]
    computer: Option<String>,
    /// Where it keeps what it knows. Left out, a folder for programs in your home
    #[arg(long, env = "NBK_STATE")]
    state: Option<PathBuf>,
}

/// Whose key it was the last time, so that it can start without the server.
#[derive(Serialize, Deserialize)]
struct Whose {
    /// Not the key itself, which is in one place only.
    key_hash: String,
    user: UserId,
}

impl Sync {
    pub fn run(self) -> Result<()> {
        let (server, key) = self.there.login()?;
        let folder = self.folder.canonicalize();
        let folder = folder.map_err(|e| format!("{}: {e}", self.folder.display()))?;
        let state = match &self.state {
            Some(state) => state.clone(),
            None => crate::serve::home()?.join("sync"),
        };
        let state = state.join(folder_name(&server));
        let make = |folder: &Path| {
            let made = keep::make(folder);
            made.map_err(|e| format!("{}: {e}", folder.display()))
        };
        make(&state)?;
        let how = |notes: Option<PathBuf>| -> Result<How> {
            Ok(How {
                http: client(),
                runtime: runtime()?,
                notes,
            })
        };
        let user = whose(&state, &key, || {
            let me = ask(&Remote::new(server.clone(), &key, how(None)?), GetMe {});
            me.map(|me| me.user.id).map_err(words)
        })?;
        // Each person has their own, because it holds what they can open. And each
        // folder, because only one program at a time can use it.
        let name = hash(folder.as_os_str().as_encoded_bytes());
        let device = state.join(user.as_str()).join(&name[..16]);
        make(&device)?;
        let remote = Remote::new(server.clone(), key, how(Some(device.clone()))?);

        let stop = Arc::new(AtomicBool::new(false));
        let asked = stop.clone();
        runtime()?.spawn(async move {
            // The second time it ends at once. Nothing is lost by that.
            while tokio::signal::ctrl_c().await.is_ok() {
                if asked.swap(true, Ordering::Relaxed) {
                    std::process::exit(130);
                }
            }
        });
        let what = nbk_sync::Sync {
            state: device,
            folder,
            node: self.to.clone(),
            once: self.once,
            decide: match (self.put_back, self.throw_away) {
                (true, _) => Some(Decision::PutBack),
                (_, true) => Some(Decision::ThrowAway),
                _ => None,
            },
            forget: self.forget,
            give_back: self.give_back,
            name: self.computer.clone().unwrap_or_else(computer),
        };
        let (path, to, at) = (what.folder.display(), &self.to, shown(&server));
        if !self.forget {
            say(&format!(
                "Keeping {path} in step with {to} at {at}. Stop with Ctrl-C."
            ));
        }
        let server = self.straight(remote)?;
        let mut told = Told::default();
        let done = nbk_sync::sync(server, &what, &stop, &mut |line| told.say(line));
        done.map_err(words)?;
        if self.forget {
            say(&format!(
                "{path} is not kept in step with {to} at {at} any more."
            ));
        }
        Ok(())
    }
}

impl Sync {
    /// The way to the server, and past it if somebody nearer has something.
    fn straight(&self, remote: Remote) -> Result<Arc<Direct>> {
        let (on, alone) = (!self.no_direct, self.direct_alone);
        if on && !self.forget {
            say(
                "Computers in the same private network pass large files straight to each other. \
                 --no-direct turns that off here.",
            );
        }
        let direct = Direct::new(nbk_direct::Setup {
            server: Arc::new(remote),
            runtime: runtime()?,
            on,
            networks: Arc::new(move || match alone {
                true => vec![Place::loopback()],
                false => nbk_direct::here(),
            }),
            least: self.direct_from,
            port: nbk_direct::PORT,
            // Nobody who tries it out waits for half a minute.
            often: match alone {
                true => Duration::from_secs(2),
                false => nbk_direct::OFTEN,
            },
            tell: Arc::new(|at| say(&listens(at))),
        });
        direct.map(Arc::new).map_err(words)
    }
}

/// Where this computer can be reached by others, for whoever wonders about an open
/// port.
fn listens(at: &[SocketAddr]) -> String {
    let all: Vec<String> = at.iter().map(SocketAddr::to_string).collect();
    match all.is_empty() {
        true => "No other computer is near. This one does not listen any more.".into(),
        false => format!(
            "Another computer is near. This one listens for it at {}.",
            all.join(" and ")
        ),
    }
}

/// Whose key it is. The server is only asked about one that is new here.
fn whose(state: &Path, key: &str, ask: impl FnOnce() -> Result<UserId>) -> Result<UserId> {
    let file = state.join("whose.json");
    let key_hash = hash(key.as_bytes());
    let kept = std::fs::read(&file).ok();
    let kept: Option<Whose> = kept.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if let Some(kept) = kept.filter(|kept| kept.key_hash == key_hash) {
        return Ok(kept.user);
    }
    let user = ask()?;
    let whose = Whose {
        key_hash,
        user: user.clone(),
    };
    let text = serde_json::to_vec(&whose).map_err(|e| e.to_string())?;
    // Half of a file counts as none, and then the server is asked again.
    std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(user)
}

fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A folder for everything about one server.
fn folder_name(server: &Url) -> String {
    let host = server.host_str().unwrap_or("server");
    let host: String = host
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' => c,
            _ => '_',
        })
        .collect();
    match server.port() {
        Some(port) => format!("{host}_{port}"),
        None => host,
    }
}

/// What people call this computer.
fn computer() -> String {
    #[cfg(unix)]
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    #[cfg(not(unix))]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let name = name.trim_end_matches(".local").trim();
    match name.is_empty() {
        true => "this computer".into(),
        false => name.to_owned(),
    }
}

fn say(line: &str) {
    // Whoever reads this may be gone, and that is no reason to stop.
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// What was said already, so that nothing is said twice.
#[derive(Default)]
struct Told {
    problems: Vec<String>,
}

impl Told {
    fn say(&mut self, line: Line) {
        match line {
            Line::Folder(folder) => {
                if let Some(text) = state(&folder) {
                    say(&text);
                }
            }
            Line::Problems(problems) => {
                let now: Vec<String> = problems
                    .iter()
                    .map(|one| format!("{}: {}", one.path.display(), why(&one.why)))
                    .collect();
                for new in now.iter().filter(|one| !self.problems.contains(one)) {
                    say(new);
                }
                self.problems = now;
            }
            Line::Online(true) => say("The server is there."),
            Line::Online(false) => say("The server is not answering. What you change waits."),
            Line::Progress(text) => say(&text),
            Line::Held(many) => say(&format!(
                "The server was put back from a backup, and does not have {} from this computer. \
                 Somebody may have access again who had lost it since, so nothing of that goes \
                 back by itself. Look who can open the folder. Then start this again with \
                 --give-back.",
                match many {
                    1 => "one change".into(),
                    many => format!("{many} changes"),
                }
            )),
            Line::Note(one) => {
                if let Some(text) = note(&one) {
                    say(&text);
                }
            }
            Line::Trouble(text) => say(&format!(
                "Something did not work, and is tried again: {text}"
            )),
        }
    }
}

fn state(folder: &Folder) -> Option<String> {
    let path = folder.path.display();
    Some(match &folder.state {
        FolderState::New | FolderState::Fine => return None,
        FolderState::Away(Away::Missing) => {
            format!("{path} is not there. Nothing is changed until it is back.")
        }
        FolderState::Away(Away::Another) => format!(
            "{path} is not the folder it was. Nothing is changed in it or on the server until \
             the right one is back."
        ),
        FolderState::Away(Away::NotAllowed) => {
            format!("This computer does not let nbk look into {path}.")
        }
        FolderState::Away(Away::TakenBy(who)) => format!(
            "{path} is kept in step by {who} already, or was before it had this place. Nothing is \
             changed in it."
        ),
        FolderState::Away(Away::Broken(said)) => {
            format!("The disk with {path} does not answer the way it should: {said}")
        }
        FolderState::Asks { gone, of } => format!(
            "{gone} of {of} files are gone from {path}. Nothing is deleted on the server until you \
             say what to do. Start this again with --put-back to get them back, or with \
             --throw-away if you meant to delete them."
        ),
        FolderState::Lost => format!("You cannot open this folder on the server any more: {path}"),
        FolderState::Leaving => format!("Taking {path} off this computer."),
        FolderState::PutAway { kept: 0 } => format!("{path} is off this computer."),
        FolderState::PutAway { kept } => format!(
            "{path} is off this computer, but for {kept} files that the server does not have."
        ),
    })
}

fn why(why: &Why) -> String {
    match why {
        Why::Name(why) => format!("not every computer can have this name. It {why}"),
        Why::TooLong => "the path to it is too long for this computer".into(),
        Why::Link => "this only leads to another place, and stays here".into(),
        Why::NotAFile => "there is nothing in it to send".into(),
        Why::InTheCloud => {
            "it is in another cloud and not on this disk. Opening it once helps".into()
        }
        Why::NotAllowed => "this computer does not let nbk open it".into(),
        Why::Repository => "this is a Git repository, and Git keeps those in step".into(),
        Why::AnotherDisk => "another disk begins here, so it is left alone".into(),
        Why::InTheWay => {
            "it was removed elsewhere, and something in it is only on this computer".into()
        }
        Why::Closed => {
            "you cannot open the folder it is in on the server any more. It is only here".into()
        }
        Why::Full => "the disk is full, so it is only on the server".into(),
        Why::Disk(said) => format!("the disk says: {said}"),
    }
}

fn note(note: &Note) -> Option<String> {
    Some(match note {
        Note::BothKept { name, fresh, .. } => {
            format!("{name} was changed here and elsewhere. Yours is {fresh} now.")
        }
        Note::Spared { name, .. } => {
            format!("{name} was removed here and changed elsewhere, so it is still there.")
        }
        Note::Kept {
            name,
            why: NoPlace::Restored,
            ..
        } => format!(
            "The server was put back from a backup without {name}, and it cannot go back there \
             without showing it to others. It is kept on this computer."
        ),
        Note::Kept { name, .. } => format!(
            "{name} has no place on the server any more. What you wrote is kept on this computer."
        ),
        Note::Refused { name, why, .. } => {
            format!(
                "The server did not take a change to {name}: {}",
                words(why.clone())
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_server_has_a_folder_that_any_disk_takes() {
        let name = |text: &str| folder_name(&text.parse().unwrap());
        assert_eq!(name("https://files.example.org"), "files.example.org");
        assert_eq!(name("http://[::1]:4747"), "___1__4747");
    }

    #[test]
    fn the_server_is_only_asked_about_a_new_key() {
        let state = tempfile::tempdir().unwrap();
        let sam = || Ok("sam".parse::<UserId>().unwrap());
        let gone = || Err("it is not answering".to_owned());
        assert!(whose(state.path(), "one", gone).is_err());
        assert_eq!(whose(state.path(), "one", sam), sam());
        assert_eq!(whose(state.path(), "one", gone), sam());
        assert!(whose(state.path(), "two", gone).is_err());
        let kept = std::fs::read_to_string(state.path().join("whose.json")).unwrap();
        assert!(!kept.contains("one"), "{kept}");
    }
}
