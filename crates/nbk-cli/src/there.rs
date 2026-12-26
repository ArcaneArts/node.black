//! The server that a command talks to, and the key for it.
//!
//! `nbk login` leaves both in one file that only its owner can read. `NBK_SERVER`
//! and `NBK_KEY` come before that, for a script. The key is never an option,
//! because everybody on a computer can read the options of a running program.

use clap::Args;
use nbk_core::op::{Answer, Ask, Op};
use nbk_core::{Error, Request};
use nbk_remote::{How, Remote, Url};
use nbk_sync::Server as _;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::runtime::{Handle, Runtime};

type Result<T> = std::result::Result<T, String>;

#[derive(Args, Clone, Default)]
pub struct There {
    /// The address of the server. Left out, the one you signed in to last
    #[arg(long, env = "NBK_SERVER", global = true, value_name = "ADDRESS")]
    server: Option<String>,
}

/// What `nbk login` leaves behind.
#[derive(Default, Serialize, Deserialize)]
pub struct Kept {
    /// The address of the one that was signed in to last.
    pub last: Option<String>,
    /// Keys, by address.
    pub servers: BTreeMap<String, Login>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Login {
    /// The name of whoever signed in.
    pub user: String,
    pub key: String,
}

/// An address the way it is kept: only the server, without a slash at the end.
pub fn address(text: &str) -> Result<Url> {
    let whole = match text.contains("://") {
        true => text.to_owned(),
        // Nobody types it, and only a computer at home has none.
        false if text.starts_with("localhost") || text.starts_with("127.") => {
            format!("http://{text}")
        }
        false => format!("https://{text}"),
    };
    let url = Url::parse(&whole).map_err(|e| format!("{text} is no address: {e}"))?;
    match (url.scheme(), url.host_str()) {
        ("http" | "https", Some(_)) => {
            let origin = url.origin().ascii_serialization();
            Url::parse(&origin).map_err(|e| e.to_string())
        }
        _ => Err(format!("{text} is no address of a server")),
    }
}

/// How an address is written.
pub fn shown(url: &Url) -> String {
    url.as_str().trim_end_matches('/').to_owned()
}

impl Kept {
    /// The file it is in.
    fn place() -> Result<PathBuf> {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        if let Some(place) = var("NBK_LOGINS") {
            return Ok(place.into());
        }
        let folder = if cfg!(windows) {
            var("APPDATA").map(PathBuf::from)
        } else {
            let own = var("XDG_CONFIG_HOME").map(PathBuf::from);
            own.or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")))
        };
        let folder = folder.ok_or("there is no home folder to keep a key in. Use NBK_KEY")?;
        Ok(folder.join("nbk").join("logins.json"))
    }

    pub fn read() -> Result<Self> {
        let place = Self::place()?;
        match std::fs::read(&place) {
            Ok(all) => serde_json::from_slice(&all)
                .map_err(|e| format!("{} cannot be read: {e}", place.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", place.display())),
        }
    }

    /// Writes it for its owner alone, and never half.
    pub fn write(&self) -> Result<()> {
        let place = Self::place()?;
        let wrong = |e: std::io::Error| format!("{}: {e}", place.display());
        let folder = place.parent().ok_or("the logins need a folder")?;
        crate::keep::make(folder).map_err(wrong)?;
        let new = place.with_extension("new");
        // One that is left from before could be open to others.
        let _ = std::fs::remove_file(&new);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&new).map_err(wrong)?;
        let all = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        file.write_all(&all).map_err(wrong)?;
        file.sync_all().map_err(wrong)?;
        std::fs::rename(&new, &place).map_err(wrong)
    }
}

/// The one runtime of a command that talks to a server.
pub fn runtime() -> Result<Handle> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| Runtime::new().ok());
    let runtime = runtime.as_ref().ok_or("it cannot start any threads")?;
    Ok(runtime.handle().clone())
}

impl There {
    /// The address and the key.
    pub fn login(&self) -> Result<(Url, String)> {
        let kept = Kept::read()?;
        let wanted = self.server.clone().or_else(|| kept.last.clone());
        let wanted = wanted.ok_or("sign in first, with nbk login <address of the server>")?;
        let url = address(&wanted)?;
        let from_outside = std::env::var("NBK_KEY").ok().filter(|key| !key.is_empty());
        let own = || {
            kept.servers
                .get(&shown(&url))
                .map(|login| login.key.clone())
        };
        let key = from_outside.or_else(own);
        let first = || format!("sign in first, with nbk login {}", shown(&url));
        Ok((url.clone(), key.ok_or_else(first)?))
    }

    /// The server, for whoever is signed in.
    pub fn remote(&self) -> Result<Remote> {
        let (address, key) = self.login()?;
        let how = How {
            http: nbk_remote::client(),
            runtime: runtime()?,
            notes: None,
        };
        Ok(Remote::new(address, key, how))
    }
}

/// Asks something and gives its own type of answer.
pub fn ask<A: Ask>(remote: &Remote, ask: A) -> std::result::Result<A::Answer, Error> {
    let answer = remote.run(Request::from(ask.into()))?;
    A::answer(answer).ok_or_else(|| Error::broken("the answer of another operation"))
}

/// Does any operation.
pub fn run(remote: &Remote, op: Op) -> std::result::Result<Answer, Error> {
    remote.run(Request::from(op))
}

/// What went wrong, for somebody at a terminal.
pub fn words(e: Error) -> String {
    match e {
        Error::SignedOut => "you are signed out. Sign in again with nbk login".into(),
        Error::CutOff => "this was cut off from your account. Sign in again with nbk login".into(),
        Error::Unavailable { what } => format!("{what} is not answering"),
        Error::Prove => {
            "this needs you to show that it is you. Run nbk prove, and try again".into()
        }
        Error::BadInput { field, why } => format!("{field} {why}"),
        e => e.to_string(),
    }
}
