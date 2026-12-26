//! Backups on another server, as somebody types them: an address in place of a folder,
//! and a password that is asked for and never on the command line.

use clap::Args;
use crossterm::terminal;
use nbk_offsite::{Address, Offsite};
use nbk_safe::{Place, Way};
use nbk_store::Secret;
use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

type Result<T> = std::result::Result<T, String>;

/// How to sign in at the server with the backup. Not needed for a folder.
#[derive(Args, Default)]
pub struct SignIn {
    /// The access key of a bucket, or the name to sign in with. It can be in the
    /// address as well: sftp://sam@nas.home/srv/backup
    #[arg(long)]
    user: Option<String>,
    /// A file with the password or the secret key in it. Left out, it asks for it
    #[arg(long, value_name = "FILE")]
    password_file: Option<PathBuf>,
    /// For SFTP, a file with a private key, in place of a password
    #[arg(long, value_name = "FILE", conflicts_with = "password_file")]
    identity: Option<PathBuf>,
    /// The region of a bucket. Usually it is found by itself
    #[arg(long)]
    region: Option<String>,
    /// The key that an SFTP server has to show: SHA256:… Left out, the first one it
    /// shows is taken
    #[arg(long)]
    server_key: Option<String>,
}

/// Knows the way to other servers, until this is true.
pub fn doors(stop: Arc<AtomicBool>) -> Arc<Offsite> {
    Arc::new(Offsite::new(stop))
}

/// Whether somebody typed the address of a server and not a folder.
pub fn is_address(place: &Path) -> Option<&str> {
    place.to_str().filter(|text| Address::is_one(text))
}

impl SignIn {
    /// How to get to this address. Asks for what is missing. With `known`, there may be
    /// a password from before.
    pub fn way(&self, address: &str, known: bool) -> Result<Way> {
        let mut address = Address::read(address)
            .map_err(|e| e.to_string())?
            .and("user", self.user.clone())
            .and("region", self.region.clone())
            .and("server_key", self.server_key.clone());
        let is_s3 = address.get("way") == Some("s3");
        let (user, password) = match is_s3 {
            true => ("Access key", "Secret key"),
            false => ("Name", "Password"),
        };
        if address.get("user").is_none() {
            address = address.and("user", Some(shown(user)?));
        }
        let mut way = address.way();
        let mut keep = |name: &str, text: String| {
            if !text.is_empty() {
                way.secrets.insert(name.into(), Secret::new(text));
            }
        };
        let read = |file: &Path| {
            let text = std::fs::read_to_string(file);
            text.map_err(|e| format!("{}: {e}", file.display()))
        };
        match (&self.identity, &self.password_file) {
            (Some(file), _) => {
                let key = read(file)?;
                // An old one says so. A newer one only shows it when it is opened.
                let locked = key.contains("ENCRYPTED") || key.contains("OPENSSH");
                keep("key", key);
                if locked {
                    let ask = "Password of the private key, or nothing if it has none";
                    keep("phrase", hidden(ask)?);
                }
            }
            (_, Some(file)) => keep("password", read(file)?.trim_end().to_owned()),
            _ => {
                let ask = match known {
                    true => format!("{password}, or nothing to keep the one from before"),
                    false => password.to_owned(),
                };
                keep("password", hidden(&ask)?);
            }
        }
        Ok(way)
    }
}

/// The command that brings a backup back from here, for whoever has nothing but paper.
pub fn how_to_restore(place: &Place) -> String {
    let settings = place.away.as_ref().map(|away| &away.settings);
    let user = settings.and_then(|settings| {
        let user = settings.get("user")?;
        (settings.get("way")? == "s3").then(|| format!(" --user '{user}'"))
    });
    format!(
        "nbk restore '{}'{}",
        place.path.display(),
        user.unwrap_or_default()
    )
}

fn ask(what: &str) {
    if std::io::stdin().is_terminal() {
        let _ = write!(std::io::stderr(), "{what}: ");
        let _ = std::io::stderr().flush();
    }
}

fn line() -> Result<String> {
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    read.map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn shown(what: &str) -> Result<String> {
    ask(what);
    line()
}

/// The terminal, while it does not show what is typed.
struct Quiet;

impl Drop for Quiet {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
        let _ = writeln!(std::io::stderr());
    }
}

/// Asks for something that nobody may read over a shoulder. From a pipe it is a line.
fn hidden(what: &str) -> Result<String> {
    ask(what);
    if !std::io::stdin().is_terminal() {
        return line();
    }
    terminal::enable_raw_mode().map_err(|e| format!("this terminal: {e}"))?;
    let _quiet = Quiet;
    typed(&mut std::io::stdin().lock())
}

/// Reads keys until Enter, with what they mean.
fn typed(from: &mut impl Read) -> Result<String> {
    let mut text: Vec<u8> = Vec::new();
    let mut key = [0];
    loop {
        if from.read(&mut key).map_err(|e| e.to_string())? == 0 {
            break;
        }
        match key[0] {
            b'\r' | b'\n' => break,
            // Ctrl-C, and Ctrl-D on an empty line.
            3 => return Err("nothing was changed".into()),
            4 if text.is_empty() => return Err("nothing was changed".into()),
            // Backspace takes a whole letter, also one of several bytes.
            8 | 127 => while text.pop().is_some_and(|byte| byte & 0xc0 == 0x80) {},
            // Ctrl-U takes everything.
            21 => text.clear(),
            byte => text.push(byte),
        }
    }
    String::from_utf8(text).map_err(|_| "that is not a text".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_mean_what_they_always_do() {
        let typed = |keys: &str| typed(&mut keys.as_bytes());
        assert_eq!(typed("secret\rmore").unwrap(), "secret");
        assert_eq!(typed("sü\u{7f}ecret\n").unwrap(), "secret");
        assert_eq!(typed("wrong\u{15}right\r").unwrap(), "right");
        assert_eq!(typed("\u{7f}\r").unwrap(), "");
        assert!(typed("half\u{3}").is_err());
    }

    #[test]
    fn a_folder_is_no_address() {
        assert!(is_address(Path::new("/mnt/copies")).is_none());
        assert!(is_address(Path::new("sftp://sam@nas/x")).is_some());
    }
}
