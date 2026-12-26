//! What this computer gives, and to whom: `settings.toml`, for a person to change.
//!
//! Something that is not in the file is not given. A name in it that nobody knows
//! is an error, and as long as there is one nothing is given at all. Otherwise a
//! typing mistake could leave something open that somebody meant to close.

use crate::Result;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Everybody who has Write where this computer is in the organization.
pub const EVERYBODY: &str = "*";

/// All of it.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// How many cores jobs may use together. Left out, all of them.
    pub cores: Option<u32>,
    /// How much memory they may use together, such as `8 GB`. Left out, half of it.
    pub memory: Option<Bytes>,
    /// Words that jobs choose computers by, on top of what is said on its page.
    pub tags: Vec<String>,
    /// Running things and giving back what they print.
    pub jobs: Jobs,
    /// A shell.
    pub terminal: Terminal,
    /// Looking through files and changing them.
    pub files: Files,
    /// Seeing the screen and controlling it.
    pub desktop: Desktop,
}

/// Running things.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Jobs {
    /// Whether there are any.
    pub on: bool,
    /// For whom.
    pub to: Vec<String>,
    /// Whether they may run in containers, if there is Docker or Podman.
    pub containers: bool,
    /// Who may also run plain commands, which can do whatever this program can.
    pub commands: Vec<String>,
    /// Who commands run as, if this program is root. Left out, nobody.
    pub user: Option<String>,
    /// Whether the folder with the key of this computer is hidden from commands.
    /// Without that, whoever runs one can become this computer.
    pub hide_key: bool,
}

/// A shell.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Terminal {
    /// Whether there is one.
    pub on: bool,
    /// For whom.
    pub to: Vec<String>,
    /// Who gets all that whoever runs this program can do. For everybody else the
    /// folder with the key of this computer is hidden, and `sudo` does not work.
    pub full: Vec<String>,
    /// Which shell. Left out, the usual one of whoever runs this program.
    pub shell: Option<PathBuf>,
    /// Where the SSH server of this computer listens, for `nbk shell --ssh`.
    pub ssh: u16,
}

/// Looking through files.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Files {
    /// Whether it is on.
    pub on: bool,
    /// For whom.
    pub to: Vec<String>,
    /// Which folders, with everything in them. Nothing else can be reached.
    pub folders: Vec<Folder>,
}

/// A folder that is given.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "Written")]
pub struct Folder {
    /// Where it is. `~` is the home folder.
    pub path: PathBuf,
    /// Whether what is in it can be changed.
    pub change: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Path(PathBuf),
    Whole(Whole),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Whole {
    path: PathBuf,
    #[serde(default = "yes")]
    change: bool,
}

/// The screen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Desktop {
    /// Whether it is on.
    pub on: bool,
    /// For whom.
    pub to: Vec<String>,
    /// Whether they can also use the mouse and the keyboard.
    pub control: bool,
    /// Whether a text that is copied on one side can be pasted on the other. Only for
    /// those who control it.
    pub clipboard: bool,
}

/// An amount of memory, written as `8 GB` or as a number of bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Amount")]
pub struct Bytes(pub u64);

#[derive(Deserialize)]
#[serde(untagged)]
enum Amount {
    Number(u64),
    Text(String),
}

fn yes() -> bool {
    true
}

impl TryFrom<Amount> for Bytes {
    type Error = String;

    fn try_from(amount: Amount) -> Result<Self> {
        let text = match amount {
            Amount::Number(bytes) => return Ok(Self(bytes)),
            Amount::Text(text) => text,
        };
        let wrong = || format!("{text:?} is no amount of memory. Write it like \"8 GB\"");
        let end = text.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (number, unit) = text.split_at(end.unwrap_or(text.len()));
        let number: f64 = number.parse().map_err(|_| wrong())?;
        let unit = match unit.trim().to_ascii_uppercase().as_str() {
            "" | "B" => 0,
            "KB" | "KIB" | "K" => 10,
            "MB" | "MIB" | "M" => 20,
            "GB" | "GIB" | "G" => 30,
            "TB" | "TIB" | "T" => 40,
            _ => return Err(wrong()),
        };
        Ok(Self(
            (number * f64::from(1_u32 << 10).powi(unit / 10)) as u64,
        ))
    }
}

impl From<Written> for Folder {
    fn from(written: Written) -> Self {
        let (path, change) = match written {
            Written::Path(path) => (path, true),
            Written::Whole(Whole { path, change }) => (path, change),
        };
        let path = match path.strip_prefix("~") {
            Ok(rest) => std::env::home_dir().map_or(path.clone(), |home| home.join(rest)),
            Err(_) => path,
        };
        Self { path, change }
    }
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            on: true,
            to: vec![],
            containers: true,
            commands: vec![],
            user: None,
            hide_key: true,
        }
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            on: true,
            to: vec![],
            full: vec![],
            shell: None,
            ssh: 22,
        }
    }
}

impl Default for Files {
    fn default() -> Self {
        Self {
            on: true,
            to: vec![],
            folders: vec![],
        }
    }
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            on: true,
            to: vec![],
            control: true,
            clipboard: true,
        }
    }
}

impl Settings {
    /// Reads them from a text.
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| e.to_string().trim_end().to_owned())
    }

    /// Reads them from a file. If there is none, nothing is given.
    pub fn read(file: &Path) -> Result<Self> {
        let wrong = |e: String| format!("{}\n{e}", file.display());
        match std::fs::read_to_string(file) {
            Ok(text) => Self::parse(&text).map_err(wrong),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(wrong(e.to_string())),
        }
    }

    /// The file a computer starts with: everything for whoever added it, and jobs
    /// in containers for everybody else.
    pub fn first(owner: &str) -> String {
        // Written as TOML writes it, whatever is in the name.
        let owner = toml::Value::from(owner).to_string();
        format!(
            r#"# What this computer gives to the organization it joined, and to whom.
#
# Whoever has Write where this computer is can ask for anything. What is not
# allowed here they do not get, whatever the organization says. Changes count at
# once, also for what is open.
#
# "to" is a list of avatars, by the name of their folder. "*" is everybody who has
# Write. Take a name out, or set on = false, and it is closed.

# How many cores and how much memory jobs may use together. Without these, all of
# the cores and half of the memory.
#cores = 4
#memory = "8 GB"

# Words that jobs choose computers by, next to linux, macos, windows, x64, arm64
# and containers, which it has by itself.
tags = []

[jobs]
on = true
to = ["*"]
# In containers, with Docker or Podman, where a job sees nothing of this computer.
containers = true
# Who may also run commands without a container. Those can read and change
# everything that you can.
commands = [{owner}]

[terminal]
on = true
to = [{owner}]
# Who of them gets everything that you can do yourself, such as sudo. From the
# others this folder is hidden, because whoever reads the key in it can pretend to
# be this computer.
full = [{owner}]

[files]
on = true
to = [{owner}]
# Nothing outside of these can be reached. To only look:
#   folders = [{{ path = "~/Pictures", change = false }}]
folders = ["~"]

[desktop]
on = true
to = [{owner}]
# false is only looking.
control = true
# Whether a text that is copied on one side can be pasted on the other.
clipboard = true
"#
        )
    }
}
