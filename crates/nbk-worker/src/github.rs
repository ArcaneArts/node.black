//! This computer as a runner of a repository at GitHub.
//!
//! That is GitHub's own program, in a container on this computer. We do not speak its
//! language and need no account there: whoever looks after the repository makes a token
//! on its page, which is good for an hour and for this one thing, and types it in here.
//! From then on the two talk to each other, and we only start and stop the container.
//!
//! What the jobs of that repository get is this one container: no folder of this
//! computer, no way to Docker, and no more cores and memory than jobs may have here.
//! Unlike our own jobs, one can find there what the one before it left.

use crate::Result;
use crate::settings::Settings;
use std::io::Write as _;
use std::process::{Command, Stdio};

/// GitHub's program, in the image that they make of it.
const IMAGE: &str = "ghcr.io/actions/actions-runner:latest";
/// What each of these containers is marked with.
const LABEL: &str = "black.node.github";
/// It waits until it was let in, and then it works until somebody stops it.
const WORKS: &str = "until [ -f .runner ]; do sleep 1; done; exec ./run.sh";
/// The token comes in where nobody else on this computer can read it.
const JOINS: &str = "read -r ACTIONS_RUNNER_INPUT_TOKEN && export ACTIONS_RUNNER_INPUT_TOKEN && \
                     ./config.sh --unattended --replace --url \"$1\" --name \"$2\" --labels \"$3\" 2>&1";

/// Somewhere this computer works for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// `https://github.com/owner/name`, or only the owner for a whole organization.
    pub address: String,
    /// The container.
    pub container: String,
    /// How that is, in the words of Docker.
    pub state: String,
}

/// What a container for an address is called.
fn called(address: &str) -> Result<String> {
    let wrong = || {
        let how = "https://github.com/owner/name";
        format!("{address:?} is not the address of a repository, such as {how}")
    };
    let rest = address.strip_prefix("https://").ok_or_else(wrong)?;
    let fine = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    let parts: Vec<&str> = rest.split('/').collect();
    let whole = (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|part| !part.is_empty() && !part.starts_with(['.', '-']));
    if !whole || !rest.chars().all(fine) {
        return Err(wrong());
    }
    Ok(format!(
        "nbk-github-{}",
        rest.replace(['/', '_'], "-").to_lowercase()
    ))
}

fn docker(program: &str, args: &[&str]) -> Result<String> {
    let done = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output();
    let done = done.map_err(|e| format!("{program}: {e}"))?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned()),
        false => Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()),
    }
}

/// Lets this computer work for a repository. `program` is what runs containers here,
/// and `name` what GitHub shows for this computer.
pub fn join(
    program: &str,
    settings: &Settings,
    address: &str,
    token: &str,
    name: &str,
    labels: &[String],
) -> Result<()> {
    let address = address
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let container = called(address)?;
    let token = token.trim();
    if token.is_empty() || token.contains(char::is_whitespace) {
        return Err("that is no token".into());
    }
    let label = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if let Some(wrong) = labels
        .iter()
        .find(|one| one.is_empty() || !one.chars().all(label))
    {
        return Err(format!("{wrong:?} is no label"));
    }
    let _ = docker(program, &["rm", "--force", "--volumes", &container]);
    let mark = format!("{LABEL}={address}");
    let mut args = vec![
        "run",
        "--detach",
        "--name",
        &container,
        "--label",
        &mark,
        "--restart",
        "unless-stopped",
    ];
    // The same as for our own jobs. Nothing in there becomes more than it is.
    args.extend([
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "4096",
    ]);
    let cores = settings.cores.map(|cores| cores.to_string());
    args.extend(cores.iter().flat_map(|cores| ["--cpus", cores]));
    let memory = settings.memory.map(|memory| memory.0.to_string());
    args.extend(memory.iter().flat_map(|memory| ["--memory", memory]));
    args.extend(["--entrypoint", "bash", IMAGE, "-c", WORKS]);
    docker(program, &args)?;

    let labels = [&["node.black".to_owned()], labels].concat().join(",");
    let mut command = Command::new(program);
    command.args([
        "exec",
        "--interactive",
        &container,
        "bash",
        "-c",
        JOINS,
        "bash",
        address,
        name,
        &labels,
    ]);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| format!("{program}: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        // If it is gone already, it says why at its end.
        let _ = writeln!(pipe, "{token}");
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if done.status.success() {
        return Ok(());
    }
    let _ = docker(program, &["rm", "--force", "--volumes", &container]);
    let said = String::from_utf8_lossy(&done.stdout).replace(token, "***");
    let said: Vec<&str> = said
        .lines()
        .map(str::trim)
        .filter(|line| line.chars().any(char::is_alphanumeric) && !line.starts_with("[RUNNER "))
        .collect();
    let last = said[said.len().saturating_sub(5)..].join("\n");
    Err(format!("GitHub did not let it in:\n{last}"))
}

/// Everything this computer works for at GitHub.
pub fn all(program: &str) -> Result<Vec<Place>> {
    let mark = format!("label={LABEL}");
    let how = format!("{{{{.Label \"{LABEL}\"}}}}\t{{{{.Names}}}}\t{{{{.Status}}}}");
    let said = docker(
        program,
        &["ps", "--all", "--filter", &mark, "--format", &how],
    )?;
    let one = |line: &str| {
        let mut parts = line.split('\t').map(str::to_owned);
        Some(Place {
            address: parts.next()?,
            container: parts.next()?,
            state: parts.next()?,
        })
    };
    Ok(said.lines().filter_map(one).collect())
}

/// Stops working for a repository. GitHub still has it in its list, as away.
pub fn leave(program: &str, address: &str) -> Result<()> {
    let container = called(
        address
            .trim()
            .trim_end_matches('/')
            .trim_end_matches(".git"),
    )?;
    let known = all(program)?
        .into_iter()
        .any(|place| place.container == container);
    match known {
        true => docker(program, &["rm", "--force", "--volumes", &container]).map(drop),
        false => Err(format!("this computer does not work for {address}")),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    /// Something that stands in for Docker, and writes down what it was asked.
    fn stand_in(folder: &std::path::Path, lets_in: bool) -> String {
        let path = folder.join("docker");
        let end = if lets_in {
            "exit 0"
        } else {
            "echo 'Http response code: NotFound for tok-123'; exit 1"
        };
        let log = folder.join("log");
        let text = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{0}'\nif [ \"$1\" = exec ]; then read -r it; echo \"stdin $it\" >> '{0}'; {end}; fi\n",
            log.display()
        );
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    #[test]
    fn the_token_is_never_where_others_can_read_it() {
        let folder = tempfile::tempdir().unwrap();
        let program = stand_in(folder.path(), true);
        let settings = Settings::parse("cores = 3\nmemory = \"4 GB\"").unwrap();
        let address = "https://github.com/acme/boat.git/";
        join(
            &program,
            &settings,
            address,
            "tok-123\n",
            "workshop",
            &["gpu".into()],
        )
        .unwrap();
        let log = std::fs::read_to_string(folder.path().join("log")).unwrap();
        let with_token: Vec<_> = log
            .lines()
            .filter(|line| line.contains("tok-123"))
            .collect();
        assert_eq!(with_token, ["stdin tok-123"], "{log}");
        for wanted in [
            "--cpus 3",
            "--memory 4294967296",
            "no-new-privileges",
            "https://github.com/acme/boat workshop node.black,gpu",
        ] {
            assert!(log.contains(wanted), "{wanted}: {log}");
        }
        for never in ["docker.sock", "--privileged", "--volume ", "-v "] {
            assert!(!log.contains(never), "{never}: {log}");
        }
    }

    #[test]
    fn it_says_what_github_said() {
        let folder = tempfile::tempdir().unwrap();
        let program = stand_in(folder.path(), false);
        let no = join(
            &program,
            &Settings::default(),
            "https://github.com/acme/boat",
            "tok-123",
            "x",
            &[],
        );
        let no = no.unwrap_err();
        assert!(no.contains("NotFound for ***"), "{no}");
        // Nothing is left that would wait for ever.
        let log = std::fs::read_to_string(folder.path().join("log")).unwrap();
        assert!(
            log.lines().last().unwrap().starts_with("rm --force"),
            "{log}"
        );
    }

    #[test]
    fn only_an_address_is_one() {
        assert_eq!(
            called("https://github.com/Acme/my_boat").unwrap(),
            "nbk-github-github.com-acme-my-boat"
        );
        assert!(called("https://github.com/acme").is_ok());
        for no in [
            "github.com/a/b",
            "http://github.com/a/b",
            "https://github.com",
            "https://github.com/a/b/c/d",
            "https://github.com/a/$(x)",
            "https://github.com/a/--x",
            "https://github.com/a/../b",
        ] {
            assert!(called(no).is_err(), "{no}");
        }
    }
}
