//! `nbk sync`: a real folder on this computer and a folder on a server, kept in
//! step for as long as this runs.
//!
//! The first time it asks who you are, and gets a key of its own from the server.
//! That key and everything this device knows are in a folder that only you can
//! read, one for each server and person.

use crate::keep;
use clap::Args;
use nbk_core::op::{Answer, GetMe, Op};
use nbk_core::{Error, Request, Target, UserId};
use nbk_remote::{How, Remote, client, sign_in};
use nbk_sync::{Away, Decision, Folder, FolderState, Line, Note, Server, Why};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, IsTerminal, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use url::{Host, Url};

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub struct Sync {
    /// The folder on this computer
    folder: PathBuf,
    /// Where it belongs: your server, and the path of a folder there, such as
    /// `https://files.example.org/work/plans`. If there is no such folder yet, it
    /// is made
    to: Url,
    /// Who you are there. Left out, it asks
    #[arg(long, env = "NBK_USER")]
    user: Option<String>,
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
    /// What to call this computer, for your list of devices and in the names of
    /// second versions. Left out, the name it has
    #[arg(long)]
    computer: Option<String>,
    /// Where it keeps what it knows. Left out, a folder for programs in your home
    #[arg(long, env = "NBK_STATE")]
    state: Option<PathBuf>,
}

/// Whose key it is, in a file next to what the device holds.
#[derive(Serialize, Deserialize)]
struct Account {
    user: UserId,
    name: String,
    key: String,
}

impl Sync {
    pub fn run(self) -> Result<()> {
        let to = place(&self.to)?;
        let mut server = self.to.clone();
        server.set_path("/");
        server.set_query(None);
        server.set_fragment(None);
        is_private(&server)?;

        let state = match &self.state {
            Some(state) => state.clone(),
            None => crate::serve::home()?.join("sync"),
        };
        let state = state.join(folder_name(&server));
        keep::make(&state).map_err(|e| format!("{}: {e}", state.display()))?;
        let runtime = tokio::runtime::Runtime::new();
        let runtime = runtime.map_err(|e| format!("it cannot start: {e}"))?;
        let how = |notes: Option<PathBuf>| How {
            http: client(),
            runtime: runtime.handle().clone(),
            notes,
        };
        let computer = self.computer.clone().unwrap_or_else(computer);
        let account = self.account(&server, &state, &how, &computer)?;
        // Each person has a device of their own, because it holds what they can open.
        let device = state.join(account.user.as_str());
        keep::make(&device).map_err(|e| format!("{}: {e}", device.display()))?;
        let remote = Remote::new(server, account.key, how(Some(device.clone())));

        let stop = Arc::new(AtomicBool::new(false));
        let asked = stop.clone();
        runtime.spawn(async move {
            // The second time it ends at once. Nothing is lost by that.
            while tokio::signal::ctrl_c().await.is_ok() {
                if asked.swap(true, Ordering::Relaxed) {
                    std::process::exit(130);
                }
            }
        });
        let what = nbk_sync::Sync {
            state: device,
            folder: self.folder.clone(),
            node: to,
            once: self.once,
            decide: match (self.put_back, self.throw_away) {
                (true, _) => Some(Decision::PutBack),
                (_, true) => Some(Decision::ThrowAway),
                _ => None,
            },
            name: computer,
        };
        say(&format!(
            "Keeping {} in step with {} for {}. Stop with Ctrl-C.",
            self.folder.display(),
            self.to,
            account.name
        ));
        let mut told = Told::default();
        let done = nbk_sync::sync(Arc::new(remote), &what, &stop, &mut |line| told.say(line));
        match done {
            Ok(()) => Ok(()),
            Err(e @ (Error::SignedOut | Error::CutOff)) => {
                // The key is of no use any more.
                let _ = std::fs::remove_file(state.join("account.json"));
                Err(format!("{} Start it again to sign in.", words(&e)))
            }
            Err(e) => Err(words(&e)),
        }
    }

    /// The key to use: one that was given, the one from the last time, or a new one.
    fn account(
        &self,
        server: &Url,
        state: &Path,
        how: &dyn Fn(Option<PathBuf>) -> How,
        computer: &str,
    ) -> Result<Account> {
        let file = state.join("account.json");
        let kept = std::fs::read(&file).ok();
        let kept: Option<Account> = kept.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if let Some(key) = std::env::var("NBK_KEY").ok().filter(|key| !key.is_empty()) {
            // Whose it is has to be known, so this needs a connection each time.
            let remote = Remote::new(server.clone(), &key, how(None));
            let me = remote.run(Request::from(Op::from(GetMe {})));
            return match me {
                Ok(Answer::GetMe(me)) => Ok(Account {
                    user: me.user.id,
                    name: me.user.name,
                    key,
                }),
                Ok(_) => Err("the server gave the answer to something else".into()),
                Err(e) => Err(words(&e)),
            };
        }
        let same = |kept: &Account| {
            let user = self.user.as_deref();
            user.is_none_or(|user| user == kept.name || user == kept.user.as_str())
        };
        if let Some(kept) = kept.filter(same) {
            return Ok(kept);
        }
        let user = match &self.user {
            Some(user) => user.clone(),
            None => ask("Who are you there? ", false)?,
        };
        let password = match std::env::var("NBK_PASSWORD") {
            Ok(password) => password,
            Err(_) => ask("Your password: ", true)?,
        };
        let (who, key) = sign_in(server, &how(None), &user, &password, computer)
            .map_err(|e| format!("signing in: {}", words(&e)))?;
        let account = Account {
            user: who.id,
            // As it was typed, to know it again.
            name: user,
            key,
        };
        write_for_me(&file, &serde_json::to_vec(&account).unwrap_or_default())
            .map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(account)
    }
}

/// Writes a file that only its owner can read, from the first byte on.
fn write_for_me(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut to = options.open(&new)?;
    to.write_all(bytes)?;
    to.sync_all()?;
    std::fs::rename(&new, file)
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

/// The path in an address, as the path of a node.
fn place(address: &Url) -> Result<Target> {
    let parts = address.path_segments().into_iter().flatten();
    let parts = parts.filter(|part| !part.is_empty()).map(|part| {
        let part = percent_encoding::percent_decode_str(part).decode_utf8();
        part.map(|part| part.into_owned())
            .map_err(|_| format!("{address} is not written right"))
    });
    let parts = parts.collect::<Result<Vec<_>>>()?;
    let path = format!("/{}", parts.join("/"));
    path.parse().map_err(|e: Error| words(&e))
}

/// A key that goes over the internet has to be encrypted. In the same house it may
/// be without, because many servers at home have no certificate.
fn is_private(server: &Url) -> Result<()> {
    let near = |ip: IpAddr| match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    };
    let near = match server.host() {
        Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".local"),
        Some(Host::Ipv4(ip)) => near(ip.into()),
        Some(Host::Ipv6(ip)) => near(ip.into()),
        None => false,
    };
    match server.scheme() {
        "https" => Ok(()),
        "http" if near => Ok(()),
        "http" => Err(format!(
            "{server} is not encrypted, and everybody on the way could read your password. Use https"
        )),
        other => Err(format!("{other} is not a way to reach a server. Use https")),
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

/// Asks for something in the terminal. A password is not shown.
fn ask(what: &str, hidden: bool) -> Result<String> {
    let input = std::io::stdin();
    if !input.is_terminal() {
        let how = match hidden {
            true => "Put your password in NBK_PASSWORD, or a key in NBK_KEY",
            false => "Say who you are with --user",
        };
        return Err(format!("nobody is here to ask. {how}"));
    }
    eprint!("{what}");
    let _ = std::io::stderr().flush();
    let _hides = if hidden { Some(Hides::new()?) } else { None };
    let mut line = String::new();
    input
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// While this exists, the terminal does not show what somebody types.
struct Hides {
    #[cfg(unix)]
    before: rustix::termios::Termios,
}

impl Hides {
    #[cfg(unix)]
    fn new() -> Result<Self> {
        use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
        let input = std::io::stdin();
        let before = tcgetattr(&input).map_err(|e| e.to_string())?;
        let mut hidden = before.clone();
        hidden.local_modes.remove(LocalModes::ECHO);
        tcsetattr(&input, OptionalActions::Flush, &hidden).map_err(|e| e.to_string())?;
        Ok(Self { before })
    }

    #[cfg(not(unix))]
    fn new() -> Result<Self> {
        Err(
            "this system would show your password. Put it in NBK_PASSWORD, or a key in NBK_KEY"
                .into(),
        )
    }
}

impl Drop for Hides {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use rustix::termios::{OptionalActions, tcsetattr};
            let _ = tcsetattr(std::io::stdin(), OptionalActions::Flush, &self.before);
            eprintln!();
        }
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
        FolderState::Away(Away::TakenBy(who)) => {
            format!("{who} keeps {path} in step already. It has to stop there first.")
        }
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
        Note::Kept { name, .. } => format!(
            "{name} has no place on the server any more. What you wrote is kept on this computer."
        ),
        Note::Refused { name, why, .. } => {
            format!("The server did not take a change to {name}: {}", words(why))
        }
    })
}

/// An error, for the person who started this.
fn words(e: &Error) -> String {
    match e {
        Error::SignedOut => "You are signed out.".into(),
        Error::CutOff => "This computer was cut off from your account.".into(),
        Error::Unavailable { .. } => "The server is not answering.".into(),
        e => {
            let text = e.to_string();
            match text.ends_with(['.', '!', '?']) {
                true => text,
                false => text + ".",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        text.parse().unwrap()
    }

    #[test]
    fn an_address_says_the_server_and_the_folder() {
        let at = |text| place(&url(text)).unwrap().to_string();
        assert_eq!(at("https://files.example.org"), "/");
        assert_eq!(at("https://files.example.org/work/plans/"), "/work/plans");
        assert_eq!(at("https://files.example.org/Caf%C3%A9 1"), "/Caf\u{e9} 1");
        assert_eq!(
            folder_name(&url("https://files.example.org")),
            "files.example.org"
        );
        assert_eq!(folder_name(&url("http://[::1]:4747")), "___1__4747");
    }

    #[test]
    fn a_password_is_never_sent_in_the_open() {
        for fine in [
            "https://files.example.org",
            "http://localhost:4747",
            "http://127.0.0.1:4747",
            "http://192.168.1.20",
            "http://nas.local",
            "http://[::1]:4747",
        ] {
            assert_eq!(is_private(&url(fine)), Ok(()), "{fine}");
        }
        for open in [
            "http://files.example.org",
            "http://8.8.8.8",
            "ftp://nas.local",
        ] {
            assert!(is_private(&url(open)).is_err(), "{open}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_read_the_key() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("account.json");
        for text in ["one", "two"] {
            write_for_me(&file, text.as_bytes()).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
    }
}
