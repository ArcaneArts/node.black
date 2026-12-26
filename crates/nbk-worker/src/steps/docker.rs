//! The program that runs containers, and what a job with steps has of it: a network, a
//! folder, a container for the steps and one for each service.

use crate::Result;
use crate::jobs::files;
use nbk_workflow::contained;
use nbk_workflow::read::Container;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a service may take until it says that it is healthy.
const HEALTHY: Duration = Duration::from_secs(300);
/// The most that is taken of what a container says, in bytes. The programs in there
/// belong to whoever wrote the job, and this computer has only so much memory.
const MOST_SAID: u64 = 64 << 20;
const MOST_COMPLAINED: u64 = 64 << 10;
/// What nothing in a container can do: become more than it started as.
pub(super) const SAFE: [&str; 4] = [
    "--security-opt",
    "no-new-privileges",
    "--pids-limit",
    "4096",
];

#[derive(Clone, Debug)]
pub(super) struct Docker {
    /// `docker` or `podman`.
    pub program: String,
    /// Whose all of it is, so that this computer finds its own.
    pub label: String,
    /// What everything of this job is called.
    pub name: String,
    pub cores: u32,
    pub memory: Option<u64>,
    /// The address of this computer from inside, for the way back to the server.
    pub gateway: String,
    /// A folder on this computer that only we use.
    pub desk: PathBuf,
}

/// How the way back is called in there. The programs of GitHub take a name with this
/// ending for GitHub itself, and refuse to keep files anywhere else.
pub(super) const DOOR: &str = "nbk.localhost";
/// This computer, from inside.
const GATEWAY: &str = "nbk-gateway";
/// What carries connections from there to here. Small, and there for every processor.
const CARRIER: &str = "alpine:3";

impl Docker {
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        // Where to sign in is kept in a folder of this job, and not with whatever
        // whoever runs this program has.
        if self.desk.join("login").is_dir() {
            command.env("DOCKER_CONFIG", self.desk.join("login"));
        }
        command
    }

    /// Runs it. The error is what it said.
    pub fn run(&self, args: &[&str]) -> Result<()> {
        self.output(args).map(drop)
    }

    pub fn output(&self, args: &[&str]) -> Result<Vec<u8>> {
        let wrong = |e: std::io::Error| format!("{}: {e}", self.program);
        let mut command = self.command();
        command.args(args).stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(wrong)?;
        let complains = child.stderr.take().map(|mut from| {
            std::thread::spawn(move || {
                let mut said = Vec::new();
                let _ = from.by_ref().take(MOST_COMPLAINED).read_to_end(&mut said);
                // The rest is heard and forgotten, or it would wait for somebody.
                let _ = std::io::copy(&mut from, &mut std::io::sink());
                said
            })
        });
        let mut said = Vec::new();
        if let Some(from) = child.stdout.take() {
            let _ = from.take(MOST_SAID + 1).read_to_end(&mut said);
        }
        if said.len() as u64 > MOST_SAID {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the container says far too much".into());
        }
        let status = child.wait().map_err(wrong)?;
        let complains = complains.and_then(|it| it.join().ok()).unwrap_or_default();
        match status.success() {
            true => Ok(said),
            false => {
                let said = String::from_utf8_lossy(&complains);
                let said = said
                    .trim()
                    .trim_start_matches("Error response from daemon: ");
                Err(said.lines().last().unwrap_or("it failed").to_owned())
            }
        }
    }

    pub fn asks(&self, args: &[&str]) -> Option<String> {
        let said = String::from_utf8(self.output(args).ok()?).ok()?;
        Some(said.trim().to_owned())
    }

    pub fn volume(&self) -> String {
        format!("{}-work", self.name)
    }

    /// Writes something down for a container, where only this program reads it. On the
    /// computer itself, a step could have put a link there.
    pub fn note(&self, name: &str, text: &str) -> Result<PathBuf> {
        let (Some(above), Some(desk)) = (self.desk.parent(), self.desk.file_name()) else {
            return Err("there is no place for notes".into());
        };
        let place = Path::new(desk).join(name);
        files::put_new(above, &place, text.as_bytes(), 0o600, None)
            .map_err(|e| format!("{}: {e}", place.display()))?;
        Ok(above.join(place))
    }

    /// Signs in where an image is.
    pub fn sign_in(&self, image: &str, (user, password): &(String, String)) -> Result<()> {
        let folder = self.desk.join("login");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let first = image.split('/').next().unwrap_or("");
        let host = (image.contains('/') && first.contains(['.', ':'])).then_some(first);
        let mut command = self.command();
        command
            .args(["login", "--username", user, "--password-stdin", "--"])
            .args(host);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        if let Some(mut pipe) = child.stdin.take() {
            let _ = std::io::Write::write_all(&mut pipe, password.as_bytes());
        }
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        match done.status.success() {
            true => Ok(()),
            false => Err(format!("{user} cannot sign in for {image}")),
        }
    }

    /// Everything that goes for each container of a job.
    fn create(&self, name: &str, of: &Container) -> Result<Command> {
        let mut command = self.command();
        command
            .args(["create", "--name", name, "--label", &self.label])
            .args(SAFE);
        command.args(["--cpus", &self.cores.to_string()]);
        if let Some(memory) = self.memory {
            command.args(["--memory", &memory.to_string()]);
        }
        let mut text = String::new();
        for (name, value) in &of.env {
            // A name with a line of its own in it would stand for what this computer has
            // under that name.
            contained::variable(name)?;
            if value.contains(['\n', '\r']) {
                return Err(format!(
                    "{name} of a container has several lines, which does not work here"
                ));
            }
            text += &format!("{name}={value}\n");
        }
        let env = self.note(&format!("env-of-{name}"), &text)?;
        command.arg("--env-file").arg(env);
        for text in &of.volumes {
            let (volume, place) = contained::volume(text)?;
            // It is gone with the job, whatever it is called.
            let volume = if volume.is_empty() {
                String::new()
            } else {
                let volume = format!("{}-{volume}", self.name);
                // With our mark, or nobody would find it at the end.
                self.run(&["volume", "create", "--label", &self.label, &volume])?;
                volume + ":"
            };
            command.args(["--volume", &format!("{volume}{place}")]);
        }
        command.args(contained::options(&of.options)?);
        Ok(command)
    }

    fn finish(&self, mut command: Command, image: &str) -> Result<()> {
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let done = command.status().map_err(|e| e.to_string())?;
        match done.success() {
            true => Ok(()),
            false => Err(format!(
                "{} could not make a container of {image}",
                self.program
            )),
        }
    }

    /// The container for the steps. It does nothing by itself. `door` is the port where
    /// this computer waits for the job.
    pub fn for_steps(&self, of: &Container, door: Option<u16>) -> Result<()> {
        if let Some(login) = &of.login {
            self.sign_in(&of.image, login)?;
        }
        self.run(&["volume", "create", "--label", &self.label, &self.volume()])?;
        let mut command = self.create(&self.name, of)?;
        command.args(["--network", &self.name]);
        command.args(["--add-host", &format!("{DOOR}:127.0.0.1")]);
        command.args(["--add-host", &format!("{GATEWAY}:{}", self.gateway)]);
        command.args([
            "--volume",
            &format!("{}:{}", self.volume(), super::place::INSIDE),
        ]);
        command.args([
            "--workdir",
            super::place::INSIDE,
            "--entrypoint",
            "tail",
            "--",
        ]);
        command.arg(&of.image).args(["-f", "/dev/null"]);
        self.finish(command, &of.image)?;
        self.run(&["start", &self.name])
            .map_err(|why| format!("the container for the steps does not start: {why}"))?;
        // Git and curl take every name with this ending for the place they are in,
        // whatever else is said about it. So the door has to be in there.
        if let Some(port) = door {
            let port = port.to_string();
            let (name, network) = (
                format!("{}-door", self.name),
                format!("container:{}", self.name),
            );
            let mut args = vec!["run", "--detach", "--name", &name, "--label", &self.label];
            args.extend(SAFE);
            args.extend(["--network", &network, "--user", "65534", CARRIER]);
            args.extend([
                "nc",
                "-lk",
                "-s",
                "127.0.0.1",
                "-p",
                &port,
                "-e",
                "nc",
                GATEWAY,
                &port,
            ]);
            self.run(&args)
                .map_err(|why| format!("the way back to the server: {why}"))?;
        }
        Ok(())
    }

    /// Starts a service. `beside` is the container whose `localhost` it is found at.
    /// Otherwise it is found by its name, or at the ports of this computer.
    pub fn service(
        &self,
        id: &str,
        of: &Container,
        beside: Option<&str>,
        here: bool,
    ) -> Result<String> {
        if let Some(login) = &of.login {
            self.sign_in(&of.image, login)?;
        }
        let name = format!("{}-{}", self.name, id.to_lowercase());
        let mut command = self.create(&name, of)?;
        match beside {
            Some(other) => {
                command.args(["--network", &format!("container:{other}")]);
                if let Some(port) = of.ports.iter().find(|port| !is_same_port(port)) {
                    return Err(format!(
                        "the service {id} wants the port {port}. Here it can only have one that is the \
                         same on both sides"
                    ));
                }
            }
            None => {
                command.args(["--network", &self.name, "--network-alias", id]);
            }
        }
        if here {
            for port in &of.ports {
                // Only for this computer, and not for everybody around it.
                let port = if port.contains(':') {
                    port.clone()
                } else {
                    format!(":{port}")
                };
                command.args(["--publish", &format!("127.0.0.1:{port}")]);
            }
        }
        command.args(of.entrypoint.iter().flat_map(|one| ["--entrypoint", one]));
        command.arg("--").arg(&of.image);
        command.args(of.command.iter().flat_map(|one| one.split_whitespace()));
        self.finish(command, &of.image)?;
        self.run(&["start", &name])
            .map_err(|why| format!("the service {id} does not start: {why}"))?;
        Ok(name)
    }

    /// Waits until a service can be used.
    pub fn is_well(&self, id: &str, name: &str, stopped: &dyn Fn() -> bool) -> Result<()> {
        let since = Instant::now();
        loop {
            let ask = "{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}";
            let said = self
                .asks(&["inspect", "--format", ask, name])
                .unwrap_or_default();
            let (state, health) = said.split_once(' ').unwrap_or((&said, ""));
            match (state, health) {
                ("running", "" | "healthy") => return Ok(()),
                (_, "unhealthy") => return Err(format!("the service {id} is not well")),
                ("running", _) => {}
                _ => return Err(format!("the service {id} ended")),
            }
            if stopped() {
                return Err("it was ended".into());
            }
            if since.elapsed() > HEALTHY {
                return Err(format!("the service {id} takes too long to be ready"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// The ports of a service on this computer: what is asked for, and what it is here.
    pub fn ports(&self, name: &str) -> Vec<(String, String)> {
        let said = self.asks(&["port", name]).unwrap_or_default();
        let one = |line: &str| {
            let (inside, outside) = line.split_once(" -> ")?;
            let inside = inside.split('/').next()?.to_owned();
            Some((inside, outside.rsplit_once(':')?.1.to_owned()))
        };
        said.lines().filter_map(one).collect()
    }

    /// Makes the image of something that comes with a `Dockerfile`.
    pub fn build(&self, folder: &Path, file: &str, tag: &str) -> Result<()> {
        let place = folder.join(file);
        let mut command = self.command();
        command.args([
            "build",
            "--quiet",
            "--label",
            &self.label,
            "--tag",
            tag,
            "--file",
        ]);
        command.arg(place).arg(folder);
        let done = command
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        match done.status.success() {
            true => Ok(()),
            false => {
                let said = String::from_utf8_lossy(&done.stderr);
                let last: Vec<&str> = said.lines().rev().take(20).collect();
                let last: Vec<&str> = last.into_iter().rev().collect();
                Err(format!("its image cannot be made:\n{}", last.join("\n")))
            }
        }
    }

    /// Removes everything of this job.
    pub fn clear(&self) {
        let ours = format!("name={}", self.name);
        let label = format!("label={}", self.label);
        for (what, remove) in [
            ("container", &["rm", "--force", "--volumes"][..]),
            ("volume", &["volume", "rm", "--force"]),
            ("network", &["network", "rm"]),
        ] {
            let mut list = vec![what, "ls", "--quiet", "--filter", &ours, "--filter", &label];
            if what == "container" {
                list.push("--all");
            }
            let found = self.asks(&list).unwrap_or_default();
            let found: Vec<&str> = found.split_whitespace().collect();
            if !found.is_empty() {
                let _ = self.run(&[remove, &found[..]].concat());
            }
        }
    }
}

/// Whether a port is the same inside and outside.
fn is_same_port(port: &str) -> bool {
    let port = port.split('/').next().unwrap_or(port);
    let mut parts = port.rsplit(':');
    let (inside, outside) = (parts.next(), parts.next());
    outside.is_none() || inside == outside
}

#[cfg(test)]
mod tests {
    #[test]
    fn ports_are_compared() {
        for yes in ["5432", "5432:5432", "5432/tcp", "53:53/udp"] {
            assert!(super::is_same_port(yes), "{yes}");
        }
        assert!(!super::is_same_port("8080:80"));
    }
}
