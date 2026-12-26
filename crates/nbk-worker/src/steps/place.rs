//! Where steps run: in a container that only this job has, or on the computer itself.
//!
//! Everything a step touches goes through here, so the rest does not know which of the
//! two it is.

use super::docker::Docker;
use crate::Result;
use crate::jobs::files;
use crate::jobs::keeper::{Prepared, prepared};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The most that is read from a file that a step wrote for us.
const MOST: usize = 1 << 20;
/// Where everything of a job is in its container.
pub(super) const INSIDE: &str = "/__w";

pub(super) enum Place {
    /// On the computer, as whoever runs this program or somebody else.
    Here(Here),
    /// In a container.
    Contained(Contained),
}

pub(super) struct Here {
    /// The folder of the job.
    pub top: PathBuf,
    pub hide: Option<PathBuf>,
    pub user: Option<(u32, u32)>,
    pub path: String,
}

pub(super) struct Contained {
    pub docker: Docker,
    /// The container that the steps run in.
    pub name: String,
    /// What the image has as its `PATH` and its `HOME`.
    pub path: String,
    pub home: String,
    /// Who the steps are in there, as numbers: `0:0`.
    pub user: String,
    /// A folder on the computer for what goes in and out.
    pub desk: PathBuf,
}

/// Something that runs, and how to end it.
pub(super) struct Running {
    pub child: Child,
    /// The file in the container with the number of its process.
    pid: Option<String>,
    /// The container that it is, if it is one of its own.
    container: Option<(Docker, String)>,
}

impl Running {
    /// Waits for something short that prints nothing anybody wants.
    pub fn wait(mut self) -> Result<()> {
        let mut said = String::new();
        if let Some(mut from) = take_pipe(&self) {
            let _ = std::io::Read::read_to_string(&mut from, &mut said);
        }
        match self.child.wait().map_err(words)?.success() {
            true => Ok(()),
            false => Err(said.trim().to_owned()),
        }
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(1);

/// A number for a file that nobody else has.
pub(super) fn next() -> usize {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Whether a shell can have a variable with this name.
fn is_plain(name: &str) -> bool {
    let mut signs = name.chars();
    let first = signs
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first && signs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Place {
    /// The folder with everything of this job, as its steps see it.
    pub fn top(&self) -> String {
        match self {
            Self::Here(here) => here.top.display().to_string(),
            Self::Contained(_) => INSIDE.into(),
        }
    }

    pub fn path(&self) -> &str {
        match self {
            Self::Here(here) => &here.path,
            Self::Contained(it) => &it.path,
        }
    }

    pub fn system(&self) -> &'static str {
        match self {
            Self::Here(_) if cfg!(target_os = "macos") => "macOS",
            Self::Here(_) if cfg!(windows) => "Windows",
            _ => "Linux",
        }
    }

    /// Writes files where steps find them. Everybody in there can change them.
    pub fn write(&self, all: &[(String, Vec<u8>)]) -> Result<()> {
        match self {
            _ if all.is_empty() => Ok(()),
            Self::Here(here) => {
                for (path, bytes) in all {
                    let mut file = std::fs::OpenOptions::new();
                    // Never through a link that a step left there.
                    file.write(true).create_new(true);
                    let mut file = file.open(path).map_err(|e| format!("{path}: {e}"))?;
                    file.write_all(bytes).map_err(words)?;
                    here.give(Path::new(path))?;
                }
                Ok(())
            }
            Self::Contained(it) => {
                let desk = it.desk.join(format!("put-{}", next()));
                for (path, bytes) in all {
                    let path = path
                        .strip_prefix(INSIDE)
                        .ok_or("a file outside of the job")?;
                    let to = desk.join(path.trim_start_matches('/'));
                    let above = to.parent().unwrap_or(&desk);
                    std::fs::create_dir_all(above).map_err(words)?;
                    // What is copied takes its folders along, and those in there become
                    // like them.
                    for folder in above.ancestors().take_while(|one| one.starts_with(&desk)) {
                        open_to_all(folder, 0o777)?;
                    }
                    std::fs::write(&to, bytes).map_err(words)?;
                    open_to_all(&to, 0o777)?;
                }
                let from = format!("{}/.", desk.display());
                let to = format!("{}:{INSIDE}", it.name);
                let done = it.docker.run(&["cp", &from, &to]);
                let _ = std::fs::remove_dir_all(&desk);
                done
            }
        }
    }

    /// What a step wrote in some files. One that is not there is empty.
    pub fn read(&self, all: &[String]) -> Vec<Vec<u8>> {
        match self {
            Self::Here(here) => {
                let read = |path: &String| {
                    use std::io::Read as _;
                    let mut out = Vec::new();
                    // A step could have put a link there, to something that only we can
                    // read, such as the key of this computer.
                    let below = Path::new(path).strip_prefix(&here.top).ok()?.to_str()?;
                    let file = files::open(&here.top, below).ok()?;
                    file.take(MOST as u64).read_to_end(&mut out).ok()?;
                    Some(out)
                };
                all.iter()
                    .map(|path| read(path).unwrap_or_default())
                    .collect()
            }
            Self::Contained(it) => {
                const SHOW: &str = "for f; do if [ -f \"$f\" ]; then wc -c < \"$f\"; \
                                    head -c 1048576 \"$f\"; else echo 0; fi; done";
                let mut args = vec!["exec", &it.name, "sh", "-c", SHOW, "sh"];
                args.extend(all.iter().map(String::as_str));
                let said = it.docker.output(&args).unwrap_or_default();
                let (mut out, mut rest) = (Vec::new(), &said[..]);
                for _ in all {
                    let end = rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
                    let long = String::from_utf8_lossy(&rest[..end]);
                    let long = long.trim().parse::<usize>().unwrap_or(0).min(MOST);
                    rest = rest.get(end + 1..).unwrap_or(&[]);
                    let (one, more) = rest.split_at(long.min(rest.len()));
                    out.push(one.to_vec());
                    rest = more;
                }
                out
            }
        }
    }

    /// Makes folders.
    pub fn folders(&self, all: &[String]) -> Result<()> {
        match self {
            Self::Here(here) => all.iter().try_for_each(|path| {
                std::fs::create_dir_all(path).map_err(|e| format!("{path}: {e}"))?;
                here.give(Path::new(path))
            }),
            Self::Contained(it) => {
                let mut args = vec!["exec", "--user", "0", &it.name, "sh", "-c"];
                // Git wants nothing to do with a folder of somebody else.
                let make =
                    "u=$1; shift; mkdir -p \"$@\" && chmod 777 \"$@\" && chown \"$u\" \"$@\"";
                args.extend([make, "sh", &it.user]);
                args.extend(all.iter().map(String::as_str));
                it.docker.run(&args)
            }
        }
    }

    /// Unpacks a file of this job into a folder, without the folder that everything in
    /// it is in.
    pub fn unpack(&self, file: &Path, to: &str) -> Result<()> {
        self.folders(&[to.to_owned()])?;
        match self {
            Self::Here(here) => {
                // As the job, and not as us: whoever packed it is a stranger.
                let args = [
                    "tar",
                    "-xzf",
                    &file.display().to_string(),
                    "-C",
                    to,
                    "--strip-components=1",
                ];
                let args = args.map(str::to_owned);
                let running =
                    self.start(&args, &BTreeMap::new(), &here.top.display().to_string())?;
                running
                    .wait()
                    .map_err(|why| format!("cannot be unpacked: {why}"))
            }
            Self::Contained(it) => {
                // The container may have no tar. So it is unpacked here, into a folder
                // of its own, and copied over.
                let desk = it.desk.join(format!("open-{}", next()));
                unpack_here(file, &desk)?;
                let done = it.docker.run(&[
                    "cp",
                    &format!("{}/.", desk.display()),
                    &format!("{}:{to}", it.name),
                ]);
                let _ = std::fs::remove_dir_all(&desk);
                done
            }
        }
    }

    /// Starts something. What it prints, on both ways, comes from one pipe.
    pub fn start(
        &self,
        args: &[String],
        env: &BTreeMap<String, String>,
        folder: &str,
    ) -> Result<Running> {
        let (from, to) = std::io::pipe().map_err(words)?;
        // Every copy of the way in has to be gone here, or nobody notices the end.
        let both = |command: &mut Command| -> Result<()> {
            command
                .stdout(to.try_clone().map_err(words)?)
                .stderr(to.try_clone().map_err(words)?);
            Ok(())
        };
        let running = match self {
            Self::Here(here) => {
                let Prepared { mut command, says } =
                    prepared(args, env, here.hide.as_deref(), here.user, &here.top)?;
                command.current_dir(folder).stdin(Stdio::piped());
                both(&mut command)?;
                #[cfg(unix)]
                std::os::unix::process::CommandExt::process_group(&mut command, 0);
                let mut child = command.spawn().map_err(|e| format!("{}: {e}", args[0]))?;
                if let Some(mut pipe) = child.stdin.take() {
                    let _ = pipe.write_all(&says);
                }
                Running {
                    child,
                    pid: None,
                    container: None,
                }
            }
            Self::Contained(it) => {
                let number = next();
                let desk = it.desk.join(format!("env-{number}"));
                std::fs::create_dir_all(&desk).map_err(words)?;
                let pid = format!("{INSIDE}/_temp/.nbk-{number}");
                let one_line = |value: &str| !value.contains(['\n', '\r']);
                let (mut short, mut before, mut odd) =
                    (String::new(), String::new(), String::new());
                let mut put = Vec::new();
                for (at, (name, value)) in env.iter().enumerate() {
                    // A shell forgets every variable whose name it could not have
                    // itself, such as INPUT_FETCH-DEPTH.
                    if one_line(value) && is_plain(name) {
                        short += &format!("{name}={value}\n");
                        continue;
                    }
                    let file = format!("{pid}-{at}");
                    let read = format!("$(cat {file}; echo x)");
                    before += &format!("V{at}=\"{read}\"; V{at}=\"${{V{at}%x}}\"; ");
                    match is_plain(name) {
                        true => before += &format!("export {name}=\"$V{at}\"; "),
                        false => odd += &format!(" {}\"$V{at}\"", quoted(&format!("{name}="))),
                    }
                    put.push((file, value.clone().into_bytes()));
                }
                let files: Vec<&str> = put.iter().map(|(file, _)| &**file).collect();
                if !files.is_empty() {
                    before += &format!("rm -f {}; ", files.join(" "));
                }
                let exec = if odd.is_empty() {
                    String::new()
                } else {
                    format!("env{odd} ")
                };
                let script = format!("echo $$ > {pid}; {before}exec {exec}\"$@\"");
                let short_file = desk.join("env");
                std::fs::write(&short_file, short).map_err(words)?;
                self.write(&put)?;
                let mut command = it.docker.command();
                command
                    .args(["exec", "--workdir", folder, "--env-file"])
                    .arg(&short_file);
                command
                    .args([&it.name, "sh", "-c", &script, "sh"])
                    .args(args);
                command.stdin(Stdio::null());
                both(&mut command)?;
                let child = command.spawn().map_err(words)?;
                Running {
                    child,
                    pid: Some(pid),
                    container: None,
                }
            }
        };
        drop(to);
        PIPES
            .lock()
            .unwrap_or_else(|broken| broken.into_inner())
            .insert(running.child.id(), from);
        Ok(running)
    }

    /// Ends something, with everything it started.
    pub fn end(&self, running: &Running, gently: bool) {
        if let Some((docker, name)) = &running.container {
            let how = if gently {
                ["stop", "--time", "5"].as_slice()
            } else {
                &["rm", "--force"]
            };
            let _ = docker.run(&[how, &[name]].concat());
            return;
        }
        match (self, &running.pid) {
            (Self::Contained(it), Some(pid)) => {
                const END: &str = "p=$(cat \"$1\" 2>/dev/null) || exit 0; all=$p; next=$p; \
                    while [ -n \"$next\" ]; do more=; for q in $next; do \
                    for s in /proc/[0-9]*/stat; do read -r line < \"$s\" 2>/dev/null || continue; \
                    id=${line%% *}; rest=${line##*) }; set -- $rest; \
                    [ \"$2\" = \"$q\" ] && more=\"$more $id\"; done; done; \
                    next=$more; all=\"$all $more\"; done; kill -SIGN $all 2>/dev/null; true";
                let end = END.replace("SIGN", if gently { "TERM" } else { "KILL" });
                let _ = it
                    .docker
                    .run(&["exec", "--user", "0", &it.name, "sh", "-c", &end, "sh", pid]);
            }
            _ => crate::jobs::keeper::end_group(&running.child, gently),
        }
    }

    /// Every ordinary file below a folder, by its path from there.
    pub fn below(&self, folder: &str) -> Vec<String> {
        match self {
            Self::Here(here) => {
                let Ok(at) = Path::new(folder).strip_prefix(&here.top) else {
                    return vec![];
                };
                files::all_below(&here.top.join(at))
            }
            Self::Contained(it) => {
                let find = "cd \"$1\" 2>/dev/null && find . -type f";
                let args = ["exec", &it.name, "sh", "-c", find, "sh", folder];
                let said = it.docker.output(&args).unwrap_or_default();
                let said = String::from_utf8_lossy(&said).into_owned();
                said.lines()
                    .filter_map(|line| line.strip_prefix("./").map(str::to_owned))
                    .collect()
            }
        }
    }

    /// A hash of some files below a folder, and of what they are called.
    pub fn hash(&self, folder: &str, files: &[String]) -> Result<String> {
        use sha2::{Digest as _, Sha256};
        let mut hash = Sha256::new();
        for file in files {
            hash.update(file.as_bytes());
            hash.update([0]);
        }
        match self {
            Self::Here(here) => {
                let at = Path::new(folder).strip_prefix(&here.top).map_err(words)?;
                for file in files {
                    let path = at.join(file);
                    let path = path.to_str().ok_or("a file with an odd name")?;
                    let mut file =
                        files::open(&here.top, path).map_err(|e| format!("{path}: {e}"))?;
                    std::io::copy(&mut file, &mut Wrap(&mut hash)).map_err(words)?;
                }
            }
            Self::Contained(it) => {
                let list = format!("{INSIDE}/_temp/.nbk-list-{}", next());
                self.write(&[(list.clone(), (files.join("\n") + "\n").into_bytes())])?;
                let show = "cd \"$1\" && while IFS= read -r f; do cat \"$f\" || exit 1; done < \"$2\"; rm -f \"$2\"";
                let mut command = it.docker.command();
                command.args(["exec", &it.name, "sh", "-c", show, "sh", folder, &list]);
                command
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .stdout(Stdio::piped());
                let mut child = command.spawn().map_err(words)?;
                if let Some(mut from) = child.stdout.take() {
                    std::io::copy(&mut from, &mut Wrap(&mut hash)).map_err(words)?;
                }
                if !child.wait().map_err(words)?.success() {
                    return Err("the files could not be read".into());
                }
            }
        }
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Whether a program is there, and what it says about its version.
    pub fn asks(&self, args: &[&str]) -> Option<String> {
        let args: Vec<String> = args.iter().map(|one| (*one).to_owned()).collect();
        let env = BTreeMap::from([("PATH".to_owned(), self.path().to_owned())]);
        let running = self.start(&args, &env, &self.top()).ok()?;
        let mut from = take_pipe(&running)?;
        let mut child = running.child;
        let mut said = String::new();
        std::io::Read::read_to_string(&mut from, &mut said).ok()?;
        child.wait().ok()?.success().then(|| said.trim().to_owned())
    }
}

/// The way out of the pipe of everything that runs.
static PIPES: std::sync::Mutex<BTreeMap<u32, std::io::PipeReader>> =
    std::sync::Mutex::new(BTreeMap::new());

/// What something prints. Only once.
pub(super) fn take_pipe(of: &Running) -> Option<std::io::PipeReader> {
    PIPES
        .lock()
        .unwrap_or_else(|broken| broken.into_inner())
        .remove(&of.child.id())
}

struct Wrap<'a, H>(&'a mut H);

impl<H: sha2::Digest> std::io::Write for Wrap<'_, H> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
fn open_to_all(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(words)
}

#[cfg(not(unix))]
fn open_to_all(_: &Path, _: u32) -> Result<()> {
    Ok(())
}

/// Unpacks something into a new folder on this computer, with the `tar` that it has.
/// That one never follows a link out of there, and takes no path that leads out.
pub(super) fn unpack_here(file: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).map_err(words)?;
    let mut tar = Command::new("tar");
    tar.arg("-xzf").arg(file).arg("-C").arg(to);
    tar.args(["--strip-components=1", "--no-same-owner"]);
    let done = tar
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("tar: {e}"))?;
    match done.status.success() {
        true => Ok(()),
        false => Err(format!(
            "cannot be unpacked: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        )),
    }
}

impl Here {
    /// Lets whoever runs the steps have something.
    fn give(&self, path: &Path) -> Result<()> {
        #[cfg(unix)]
        if let Some((user, group)) = self.user {
            std::os::unix::fs::lchown(path, Some(user), Some(group)).map_err(words)?;
        }
        let _ = path;
        Ok(())
    }
}

/// Starts a container of its own for a step.
pub(super) fn start_container(
    docker: Docker,
    name: String,
    mut command: Command,
) -> Result<Running> {
    let (from, to) = std::io::pipe().map_err(words)?;
    command
        .stdin(Stdio::null())
        .stdout(to.try_clone().map_err(words)?)
        .stderr(to);
    let child = command.spawn().map_err(words)?;
    // It holds the other ends of the pipe as well.
    drop(command);
    PIPES
        .lock()
        .unwrap_or_else(|broken| broken.into_inner())
        .insert(child.id(), from);
    Ok(Running {
        child,
        pid: None,
        container: Some((docker, name)),
    })
}
