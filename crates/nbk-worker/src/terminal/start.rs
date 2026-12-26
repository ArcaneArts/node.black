//! What a terminal starts: which shell, with what in its environment, and whether
//! the folder with the key of this computer is hidden from it.

use super::family::MARK;
use crate::settings::Terminal;
use crate::{Home, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The argument that makes this program hide a folder from itself, and then become a
/// shell.
const LAUNCH: &str = "worker-shell";
/// How that ends if it could not. The same as for a shell that finds no program.
const NO_START: i32 = 127;

/// What of our own environment a shell gets. Everything else could be a secret of
/// whoever started this program, and a login shell makes the rest by itself.
const PASSED: [&str; 14] = [
    "HOME",
    "USER",
    "LOGNAME",
    "PATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TMPDIR",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "SYSTEMROOT",
    "USERPROFILE",
    "APPDATA",
];

/// Something to start.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Start {
    /// The program, and what it gets.
    pub args: Vec<OsString>,
    /// All of its environment.
    pub env: Vec<(OsString, OsString)>,
    /// Where it begins.
    pub folder: PathBuf,
}

/// Becomes a shell, if this program was started for that, and never comes back from
/// it. Call this first of all.
pub fn serve_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != LAUNCH) {
        return;
    }
    let hide = args.next().map(PathBuf::from).unwrap_or_default();
    let why = launch(&hide, args.collect());
    eprintln!("{why}");
    std::process::exit(NO_START);
}

/// Only comes back if something went wrong.
#[cfg(target_os = "linux")]
fn launch(hide: &Path, args: Vec<OsString>) -> String {
    if let Err(why) = crate::jobs::keep_out(hide) {
        return why;
    }
    let Some((program, rest)) = args.split_first() else {
        return "there is nothing to start".into();
    };
    let mut command = std::process::Command::new(program);
    let e = std::os::unix::process::CommandExt::exec(command.args(rest));
    format!("{} cannot be started: {e}", program.display())
}

#[cfg(not(target_os = "linux"))]
fn launch(_: &Path, _: Vec<OsString>) -> String {
    "this system hides folders in another way".into()
}

/// The shell of whoever runs this program.
fn usual() -> PathBuf {
    #[cfg(unix)]
    let shell = portable_pty::CommandBuilder::new_default_prog().get_shell();
    #[cfg(not(unix))]
    let shell = "powershell.exe";
    shell.into()
}

/// The shell itself, or something for it to run. As a login shell in both cases, so
/// that programs are found in the same places.
fn shell(settings: &Terminal, run: Option<&str>) -> Vec<OsString> {
    let shell = settings.shell.clone().unwrap_or_else(usual);
    let mut args = vec![shell.into_os_string()];
    match (cfg!(windows), run) {
        (true, None) => args.push("-NoLogo".into()),
        (true, Some(run)) => args.extend(["-NoLogo", "-Command", run].map(Into::into)),
        (false, None) => args.push("-l".into()),
        (false, Some(run)) => args.extend(["-l", "-c", run].map(Into::into)),
    }
    args
}

/// The same, so that nothing it starts can read the key.
fn hidden(home: &Home, program: &Path, args: Vec<OsString>) -> Result<Vec<OsString>> {
    #[cfg(unix)]
    if rustix::process::geteuid().is_root() {
        // Nothing can be hidden from root.
        return Err(
            "the program on this computer runs as root, so only whoever is in full below \
             [terminal] in its settings gets a terminal"
                .into(),
        );
    }
    let text = |it: OsString| {
        let odd = |_| "the shell of this computer has an odd name".to_owned();
        it.into_string().map_err(odd)
    };
    let args: Vec<String> = args.into_iter().map(text).collect::<Result<_>>()?;
    let (command, rest) = crate::jobs::hiding(home.path(), &args)?;
    let mut out = Vec::new();
    // Something that the shell has to hide from itself before it is one.
    if let Some(hide) = rest {
        out.extend([program.into(), LAUNCH.into(), hide.into_os_string()]);
    }
    out.push(command.get_program().to_owned());
    out.extend(command.get_args().map(ToOwned::to_owned));
    Ok(out)
}

impl Start {
    /// Whoever has all of it gets what they would have at the computer itself. For
    /// everybody else the key is hidden, which also means that `sudo` does not work.
    pub(super) fn new(
        settings: &Terminal,
        run: Option<&str>,
        full: bool,
        (home, program): (&Home, &Path),
        mark: &str,
        in_terminal: bool,
    ) -> Result<Self> {
        let args = shell(settings, run);
        let mut env: Vec<(OsString, OsString)> = PASSED
            .iter()
            .filter_map(|name| Some(((*name).into(), std::env::var_os(name)?)))
            .collect();
        let mut add = |name: &str, value: &str| env.push((name.into(), value.into()));
        if in_terminal {
            // What the browser and most terminals understand. A more special one is
            // often not known at the other end.
            add("TERM", "xterm-256color");
            add("COLORTERM", "truecolor");
            add("TERM_PROGRAM", "node.black");
        }
        add(MARK, mark);
        env.push(("SHELL".into(), args[0].clone()));
        let folder = std::env::home_dir().filter(|home| home.is_dir());
        Ok(Self {
            args: match full {
                true => args,
                false => hidden(home, program, args)?,
            },
            env,
            folder: folder.unwrap_or_else(|| "/".into()),
        })
    }
}
