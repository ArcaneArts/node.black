//! Something ready-made for a step: JavaScript, more steps, or a container. And
//! checking out, which we can do ourselves.

use super::place::{INSIDE, Place, Running, next, start_container, unpack_here};
use super::{After, Came, DEEPEST, Does, Limits, Look, Shop, What, apply, hold, note, set_all};
use crate::Result;
use crate::jobs::files;
use crate::jobs::keeper::Until;
use nbk_link::words::jobs::is_below;
use nbk_workflow::expr::{Found, shown};
use nbk_workflow::fill;
use nbk_workflow::read::{Action, Runs, Step, Uses, action};
use nbk_workflow::script::{End, Ready};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

/// Where the JavaScript for a container comes from that has none.
const NODE: &str = "node:24-bookworm-slim";
/// The oldest one that still runs what is around.
const OLDEST: u32 = 20;

/// Checking out our own repository, when nothing is fetched from GitHub. The key is in
/// a variable, and stays out of what everybody on this computer can see.
const CHECKOUT: &str = r#"
set -e
mkdir -p "$TO" && cd "$TO"
command -v git > /dev/null || { echo "There is no git here, and checking out needs it."; exit 1; }
git config --global --add safe.directory "$PWD" 2> /dev/null || true
[ -d .git ] || git init --quiet .
git config --local gc.auto 0
git remote remove origin 2> /dev/null || true
git remote add origin "$FROM"
KEY=$(printf 'x-access-token:%s' "$NBK_KEY" | { base64 -w0 2> /dev/null || base64; } | tr -d '\n')
git config --local "http.$SERVER/.extraheader" "AUTHORIZATION: basic $KEY"
if [ "$DEPTH" = 0 ]; then
  git fetch --quiet --prune --tags origin '+refs/heads/*:refs/remotes/origin/*'
  git fetch --quiet origin "$WHAT"
else
  git fetch --quiet --no-tags --depth="$DEPTH" origin "$WHAT"
fi
git checkout --quiet --force -B "$BRANCH" FETCH_HEAD 2> /dev/null || git checkout --quiet --force --detach FETCH_HEAD
[ "$SUBMODULES" != true ] || git submodule update --init --depth=1
[ "$KEEP" = true ] || git config --local --unset-all "http.$SERVER/.extraheader"
git log -1 --format='%H %s'
"#;

impl Shop {
    #[allow(clippy::too_many_arguments, reason = "a step has as many parts")]
    pub(super) fn ready_made(
        &self,
        look: &Look<'_>,
        step: &Step,
        uses: &str,
        at: usize,
        deep: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        let given: Result<Vec<_>> = step
            .with
            .iter()
            .map(|(name, value)| Ok((name.clone(), fill::found(value, look)?)))
            .collect();
        let given = given?;
        let known = Uses::read(uses)?;
        if let Uses::Image(image) = &known {
            let of = |name: &str| {
                let found = given
                    .iter()
                    .find(|(known, _)| known.eq_ignore_ascii_case(name));
                found.map(|(_, found)| shown(&found.value))
            };
            let args = of("args").unwrap_or_default();
            let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
            let entrypoint = of("entrypoint");
            return self.in_docker(
                look,
                image,
                entrypoint.as_deref(),
                &args,
                look.env.clone(),
                at,
                until,
                limits,
            );
        }
        let (folder, ready) = self.find(uses, &known)?;
        if ready.file.is_empty() && matches!(known, Uses::There { .. }) {
            return self.check_out(look, &given, at, until, limits);
        }
        let action = &ready.action;
        let mut inputs = Map::new();
        let mut inner = look.clone();
        // Whoever wrote it decides what it asks for. So it is asked as something
        // ready-made, for which there are no secrets but those it is given.
        inner.inputs = Some(Map::new());
        let mut take = |inner: &mut Look<'_>, name: &str, found: Found| {
            let path = format!("inputs.{}", name.to_lowercase());
            match found.foreign {
                true => inner.foreign.insert(path),
                false => inner.foreign.remove(&path),
            };
            inputs.insert(name.to_owned(), json!(shown(&found.value)));
        };
        for (name, default) in &action.inputs {
            let said = given
                .iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(name));
            let found = match (said, default) {
                (Some((_, found)), _) => found.clone(),
                (None, Some(text)) => fill::found(text, &inner)?,
                (None, None) => continue,
            };
            take(&mut inner, name, found);
        }
        // It gets what it does not know as well, and can say something about it.
        for (name, found) in &given {
            let known = |(known, _): &(String, _)| known.eq_ignore_ascii_case(name);
            if !action.inputs.iter().any(known) {
                take(&mut inner, name, found.clone());
            }
        }
        inner.more.insert("action_path", folder.clone());
        if let Uses::There { project, at, .. } = &known {
            inner.more.insert("action_repository", project.clone());
            inner.more.insert("action_ref", at.clone());
        }
        match &action.runs {
            Runs::Steps(steps) => {
                inner.inputs = Some(inputs);
                inner.steps = Map::new();
                self.its_steps(inner, action, steps, at, deep, until, limits)
            }
            Runs::Node { main, pre, post } => {
                let mut env = look.env.clone();
                env.extend(self.keys.clone());
                env.extend(as_variables(&inputs));
                if let Some((_, key)) = &self.conf.door {
                    keep_the_key(&mut env, key);
                }
                let args = |file: &str| -> Result<Vec<String>> {
                    let mut args = self.node(at)?;
                    args.push(format!("{folder}/{}", file.trim_start_matches("./")));
                    Ok(args)
                };
                let mut state = Vec::new();
                if let Some((file, when)) = pre
                    && fill::holds(&fill::condition(when)?, look)?
                {
                    let came = self.runs(
                        &inner,
                        &What::Command(&args(file)?),
                        env.clone(),
                        &self.workspace,
                        at,
                        until,
                        limits,
                    )?;
                    state.extend(came.state.clone());
                    if came.end != End::Success {
                        return Ok(came);
                    }
                }
                let mut with = env.clone();
                with.extend(as_state(&state));
                let mut came = self.runs(
                    &inner,
                    &What::Command(&args(main)?),
                    with,
                    &self.workspace,
                    at,
                    until,
                    limits,
                )?;
                state.append(&mut came.state);
                if let Some((file, when)) = post {
                    env.extend(as_state(&state));
                    env.insert("GITHUB_ACTION_PATH".into(), folder.clone());
                    came.after.push(After {
                        name: format!("After {}", step.name.clone().unwrap_or(uses.to_owned())),
                        when: when.clone(),
                        env,
                        does: Does::Node(format!("{folder}/{}", file.trim_start_matches("./"))),
                    });
                }
                Ok(came)
            }
            Runs::Docker {
                image,
                args,
                env,
                entrypoint,
                post,
            } => {
                inner.inputs = Some(inputs.clone());
                set_all(&mut inner, env)?;
                let args: Result<Vec<String>> =
                    args.iter().map(|arg| fill::text(arg, &inner)).collect();
                let mut with = inner.env.clone();
                with.extend(self.keys.clone());
                with.extend(as_variables(&inputs));
                let image = match image.strip_prefix("docker://") {
                    Some(image) => image.to_owned(),
                    None => self.image_of(&folder, image, &ready.commit, at)?,
                };
                let mut came = self.in_docker(
                    &inner,
                    &image,
                    entrypoint.as_deref(),
                    &args?,
                    with.clone(),
                    at,
                    until,
                    limits,
                )?;
                if let Some((entrypoint, when)) = post {
                    with.extend(as_state(&came.state));
                    came.after.push(After {
                        name: format!("After {}", step.name.clone().unwrap_or(uses.to_owned())),
                        when: when.clone(),
                        env: with,
                        does: Does::Docker {
                            image,
                            entrypoint: entrypoint.clone(),
                        },
                    });
                }
                Ok(came)
            }
        }
    }

    /// Where something ready-made is, unpacked, and what it says about itself.
    fn find(&self, uses: &str, known: &Uses) -> Result<(String, Ready)> {
        if let Uses::Here(path) = known {
            let folder = format!("{}/{path}", self.workspace);
            let places = ["action.yml", "action.yaml"].map(|name| format!("{folder}/{name}"));
            let read = self.place.read(&places);
            let text = read.into_iter().find(|text| !text.is_empty());
            let text = text.ok_or_else(|| {
                format!(
                    "there is no action.yml in {path}. It has to be checked out before this step"
                )
            })?;
            let text = String::from_utf8_lossy(&text).into_owned();
            let action = action(&text).map_err(|broken| format!("{path}/action.yml, {broken}"))?;
            return Ok((
                folder,
                Ready {
                    action,
                    ..Ready::default()
                },
            ));
        }
        let ready = self.script.actions.get(uses);
        let ready = ready.ok_or_else(|| {
            format!("{uses} was not made ready. It is only known once the job runs, and then it is too late")
        })?;
        if ready.file.is_empty() {
            return Ok((String::new(), ready.clone()));
        }
        let folder = format!("{}/_actions/{}", self.place.top(), ready.commit);
        let mut unpacked = hold(&self.unpacked);
        if unpacked.insert(ready.commit.clone()) {
            let file = self
                .folder
                .join(crate::jobs::keeper::WORK)
                .join(&ready.file);
            self.place
                .unpack(&file, &folder)
                .map_err(|why| format!("{uses} {why}"))?;
        }
        drop(unpacked);
        let inside = ready.path.trim_matches('/');
        let folder = if inside.is_empty() {
            folder
        } else {
            format!("{folder}/{inside}")
        };
        Ok((folder, ready.clone()))
    }

    #[allow(clippy::too_many_arguments, reason = "a step has as many parts")]
    fn its_steps(
        &self,
        mut look: Look<'_>,
        action: &Action,
        steps: &[Step],
        at: usize,
        deep: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        if deep >= DEEPEST {
            return Err("this uses something that uses something, without an end".into());
        }
        let mut whole = Came::default();
        look.so_far = End::Success;
        for step in steps {
            if self.stopped().is_some() {
                look.so_far = End::Cancelled;
            } else if limits.end.is_some_and(|end| Instant::now() >= end) {
                look.so_far = End::Failure;
            }
            let runs = match &step.when {
                None => look.so_far == End::Success,
                Some(when) => fill::holds(&fill::condition(when)?, &look)?,
            };
            if !runs {
                note(
                    &mut look,
                    step,
                    &Came {
                        end: End::Skipped,
                        ..Came::default()
                    },
                    false,
                );
                continue;
            }
            let name = super::called(step, &look);
            hold(&self.mouth).say(Some(at), &format!("##[group]{name}"));
            let mut came = self.step(&look, step, at, deep + 1, until, limits.cancel.clone());
            hold(&self.mouth).say(Some(at), "##[endgroup]");
            let forgiven = came.end == End::Failure && super::may_fail(step, &look);
            apply(&mut look, &came);
            note(&mut look, step, &came, forgiven);
            whole.env.append(&mut came.env);
            whole.path.append(&mut came.path);
            whole.after.append(&mut came.after);
            if came.end != End::Success && !forgiven && look.so_far == End::Success {
                look.so_far = came.end;
            }
        }
        for (name, value) in &action.outputs {
            let found = fill::found(value, &look)?;
            if found.foreign {
                whole.foreign.push(name.clone());
            }
            whole.outputs.push((name.clone(), shown(&found.value)));
        }
        whole.end = look.so_far;
        Ok(whole)
    }

    /// What runs JavaScript here.
    pub(super) fn node(&self, at: usize) -> Result<Vec<String>> {
        let mut known = hold(&self.node);
        if let Some(node) = &*known {
            return Ok(node.clone());
        }
        // Where it is, and not only its name: a step can put an older one before it, which
        // is what `actions/setup-node` is for. That one is for the project.
        let ask = "command -v node && node --version";
        let said = self.place.asks(&["sh", "-c", ask]).unwrap_or_default();
        let (place, version) = said.split_once('\n').unwrap_or_default();
        let version = version.trim().trim_start_matches('v').split('.').next();
        let version = version.and_then(|first| first.parse::<u32>().ok());
        let node = match (&self.place, version) {
            (_, Some(version)) if version >= OLDEST => vec![place.trim().to_owned()],
            (Place::Here(_), _) => {
                return Err(
                    "this computer has no Node.js, or an old one, and this step needs it".into(),
                );
            }
            (Place::Contained(it), _) => {
                hold(&self.mouth).say(
                    Some(at),
                    &format!("There is no Node.js in this image, so it comes from {NODE}."),
                );
                let (docker, helper) = (&it.docker, format!("{}-node", it.docker.name));
                if self
                    .place
                    .asks(&["test", "-e", "/etc/alpine-release"])
                    .is_some()
                {
                    return Err("this image is made of Alpine and has no Node.js, which this step needs. Take one that has it, such as node:24-alpine".into());
                }
                let label = docker.label.clone();
                docker.run(&["create", "--name", &helper, "--label", &label, NODE])?;
                let desk = it.desk.join("node");
                let copied = docker
                    .run(&[
                        "cp",
                        &format!("{helper}:/usr/local/bin/node"),
                        &desk.display().to_string(),
                    ])
                    .and_then(|()| {
                        docker.run(&[
                            "cp",
                            &desk.display().to_string(),
                            &format!("{}:{INSIDE}/_node", it.name),
                        ])
                    });
                let _ = docker.run(&["rm", "--force", &helper]);
                copied?;
                vec![format!("{INSIDE}/_node")]
            }
        };
        *known = Some(node.clone());
        Ok(node)
    }

    /// The image of something that comes with a `Dockerfile`.
    fn image_of(&self, folder: &str, file: &str, commit: &str, at: usize) -> Result<String> {
        if self.conf.program.is_empty() {
            return Err("this step runs in a container, and this computer runs none for it".into());
        }
        let tag = match commit.is_empty() {
            true => format!("{}-{}", self.conf.name, next()),
            false => format!("nbk-action:{commit}"),
        };
        // It is written by whoever made this. Outside of its folder are the files of
        // whoever owns the computer, and Docker shows a line that it does not understand.
        let file = file.trim_start_matches("./");
        if !is_below(file) {
            return Err(format!(
                "{file} is no file next to what it says about itself"
            ));
        }
        let desk = self.folder.join("desk").join(format!("image-{}", next()));
        let docker = self.docker();
        match &self.place {
            Place::Contained(it) => {
                std::fs::create_dir_all(&desk).map_err(|e| e.to_string())?;
                docker.run(&[
                    "cp",
                    &format!("{}:{folder}/.", it.name),
                    &desk.display().to_string(),
                ])?;
            }
            Place::Here(here) => {
                // Through a file that the job makes itself, so that no link in there
                // leads to something that only we can read.
                let pack = format!("{}/_temp/image-{}.tgz", here.top.display(), next());
                let args = ["tar", "-czf", &pack, "-C", folder, "."].map(str::to_owned);
                let running = self.place.start(&args, &BTreeMap::new(), folder)?;
                running.wait()?;
                unpack_here(&PathBuf::from(pack), &desk)?;
            }
        }
        // A link in there would be followed by the program that reads it.
        files::open(&desk, file).map_err(|e| format!("{file}: {e}"))?;
        hold(&self.mouth).say(Some(at), "Making the image for this step.");
        let made = docker.build(&desk, file, &tag);
        let _ = std::fs::remove_dir_all(&desk);
        made.map(|()| tag)
    }

    fn docker(&self) -> super::Docker {
        match &self.place {
            Place::Contained(it) => it.docker.clone(),
            Place::Here(_) => super::Docker {
                program: self.conf.program.clone(),
                label: self.conf.label.clone(),
                name: self.conf.name.clone(),
                cores: self.conf.cores,
                memory: self.conf.memory,
                gateway: self.conf.gateway.clone(),
                desk: self.folder.join("desk"),
            },
        }
    }

    /// Runs a container for one step. It sees the folder of the job, and nothing else of
    /// this computer.
    #[allow(clippy::too_many_arguments, reason = "a step has as many parts")]
    pub(super) fn in_docker(
        &self,
        look: &Look<'_>,
        image: &str,
        entrypoint: Option<&str>,
        args: &[String],
        env: BTreeMap<String, String>,
        at: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        if self.conf.program.is_empty() {
            return Err("this step runs in a container, and this computer runs none for it".into());
        }
        let what = What::Container {
            image,
            entrypoint,
            args,
        };
        self.runs(look, &what, env, &self.workspace, at, until, limits)
    }

    /// Starts a container of its own for a step.
    pub(super) fn start_container(
        &self,
        image: &str,
        entrypoint: Option<&str>,
        args: &[String],
        env: &BTreeMap<String, String>,
    ) -> Result<Running> {
        /// Where the actions of GitHub that are containers look for their files.
        const THEIRS: &str = "/github/workspace";
        const THEIR_TEMP: &str = "/github/runner_temp";
        let docker = self.docker();
        let number = next();
        let name = format!("{}-step-{number}", self.conf.name);
        let mut command = docker.command();
        command.args(["run", "--rm", "--name", &name, "--label", &docker.label]);
        command
            .args(super::docker::SAFE)
            .args(["--cpus", &docker.cores.to_string()]);
        if let Some(memory) = docker.memory {
            command.args(["--memory", &memory.to_string()]);
        }
        let mut workspace = THEIRS;
        match &self.place {
            Place::Contained(it) => {
                // At `localhost` it finds what the other steps find there.
                command.args(["--network", &format!("container:{}", it.name)]);
                let volume = docker.volume();
                command.args(["--volume", &format!("{volume}:{INSIDE}")]);
                let version = docker.asks(&["version", "--format", "{{.Server.Version}}"]);
                let version = version.and_then(|text| text.split('.').next()?.parse::<u32>().ok());
                let below = self
                    .workspace
                    .trim_start_matches(INSIDE)
                    .trim_start_matches('/');
                if docker.program == "docker" && version >= Some(26) {
                    // Checking out writes down the second one, for these containers.
                    for (place, below) in [(THEIRS, below), (THEIR_TEMP, "_temp")] {
                        let mount =
                            format!("type=volume,src={volume},dst={place},volume-subpath={below}");
                        command.args(["--mount", &mount]);
                    }
                } else {
                    workspace = &self.workspace;
                }
            }
            Place::Here(here) => {
                // Its files are at the same place inside, and nothing else is there.
                let top = here.top.display().to_string();
                command.args(["--volume", &format!("{top}:{top}")]);
                command.args(["--volume", &format!("{}:{THEIRS}", self.workspace)]);
                command.args(["--volume", &format!("{top}/_temp:{THEIR_TEMP}")]);
                match cfg!(target_os = "linux") {
                    true => command.args(["--network", "host"]),
                    false => command.args([
                        "--add-host",
                        &format!("{}:host-gateway", super::docker::DOOR),
                    ]),
                };
            }
        }
        let (mut lines, mut long) = (String::new(), Vec::new());
        for (name, value) in env {
            // Those of the image are right in there, and ours are not.
            if name == "PATH" || name == "HOME" || name == "GITHUB_WORKSPACE" {
                continue;
            }
            match value.contains(['\n', '\r']) {
                false => lines += &format!("{name}={value}\n"),
                true => long.push((name, value)),
            }
        }
        lines += &format!(
            "GITHUB_WORKSPACE={workspace}\nHOME={}/_home\n",
            self.place.top()
        );
        let file = docker.note(&format!("env-of-step-{number}"), &lines)?;
        command.arg("--env-file").arg(file);
        for (name, value) in long {
            // It goes through the environment of the program that makes the container, so
            // nothing that this program itself would obey.
            let odd = [
                "DOCKER",
                "LD_",
                "DYLD_",
                "BUILD",
                "SSL_",
                "HTTP",
                "NO_PROXY",
                "XDG_",
                "TMP",
                "CONTAINER",
                "PODMAN",
                "REGISTRY",
                "STORAGE_",
                "GO",
            ];
            if odd.iter().any(|odd| name.to_uppercase().starts_with(odd)) {
                return Err(format!(
                    "{name} has several lines, which does not work for this step"
                ));
            }
            command.args(["--env", name]).env(name, value);
        }
        command.args(["--workdir", workspace]);
        command.args(entrypoint.iter().flat_map(|one| ["--entrypoint", one]));
        command.arg("--").arg(image).args(args);
        start_container(docker, name, command)
    }

    /// Checks out this repository without anything from GitHub.
    fn check_out(
        &self,
        look: &Look<'_>,
        given: &[(String, Found)],
        at: usize,
        until: Option<&Until>,
        limits: &Limits,
    ) -> Result<Came> {
        let of = |name: &str| {
            let found = given
                .iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(name));
            found
                .map(|(_, found)| shown(&found.value))
                .filter(|text| !text.is_empty())
        };
        let github = self.fixed.get("github").cloned().unwrap_or_default();
        let mine = shown(&github["repository"]);
        if let Some(other) = of("repository").filter(|other| !other.eq_ignore_ascii_case(&mine)) {
            return Err(format!(
                "only this repository can be checked out here, and not {other}"
            ));
        }
        let known = [
            "repository",
            "ref",
            "path",
            "fetch-depth",
            "token",
            "submodules",
            "persist-credentials",
            "clean",
            "show-progress",
            "fetch-tags",
            "set-safe-directory",
        ];
        for (name, _) in given.iter().filter(|(name, _)| !known.contains(&&**name)) {
            self.mark(
                "warning",
                &format!("`{name}` does nothing when checking out here."),
                at,
            );
        }
        let (Some((_, key)), Some(server)) = (&self.conf.door, self.env.get("GITHUB_SERVER_URL"))
        else {
            return Err("this job has no way back to the repository".into());
        };
        let named = of("ref");
        let what = named.clone().unwrap_or_else(|| shown(&github["sha"]));
        let full = shown(&github["ref"]);
        let branch = full.strip_prefix("refs/heads/").filter(|_| named.is_none());
        let folder = format!("{}/{}", self.workspace, of("path").unwrap_or_default());
        let mut env = look.env.clone();
        for (name, value) in [
            ("TO", folder.trim_end_matches('/').to_owned()),
            ("FROM", format!("{server}/{mine}")),
            ("SERVER", server.clone()),
            ("NBK_KEY", key.clone()),
            ("WHAT", what),
            ("BRANCH", branch.unwrap_or("").to_owned()),
            ("DEPTH", of("fetch-depth").unwrap_or("1".into())),
            (
                "SUBMODULES",
                of("submodules")
                    .unwrap_or_default()
                    .replace("recursive", "true"),
            ),
            ("KEEP", of("persist-credentials").unwrap_or("true".into())),
        ] {
            env.insert(name.into(), value);
        }
        let file = format!("{}/_temp/check-out-{}.sh", self.place.top(), next());
        self.place
            .write(&[(file.clone(), CHECKOUT.as_bytes().to_vec())])?;
        self.runs(
            look,
            &What::Command(&["sh".into(), file]),
            env,
            &self.workspace,
            at,
            until,
            limits,
        )
    }
}

/// The inputs of something ready-made, as it finds them: `INPUT_FETCH-DEPTH`.
fn as_variables(inputs: &Map<String, Value>) -> BTreeMap<String, String> {
    let name = |name: &String| format!("INPUT_{}", name.replace(' ', "_").to_uppercase());
    inputs
        .iter()
        .map(|(known, value)| (name(known), shown(value)))
        .collect()
}

/// Checking out from another server hands it the key of this job, if nobody named another
/// one. GitHub refuses a key it does not know, also for what everybody can read, and it
/// is none of its business. So Git leaves the key out there.
fn keep_the_key(env: &mut BTreeMap<String, String>, key: &str) {
    let other = env.get("INPUT_GITHUB-SERVER-URL").map(|url| url.trim());
    let Some((sort, rest)) = other.and_then(|url| url.split_once("://")) else {
        return;
    };
    let host = rest.split('/').next().unwrap_or(rest).to_lowercase();
    let ours = host.split(':').next() == Some(super::docker::DOOR);
    if ours || env.get("INPUT_TOKEN").map(|token| token.trim()) != Some(key) {
        return;
    }
    // Something empty takes back every header that was there before it.
    let header = format!("http.{}://{host}/.extraheader", sort.to_lowercase());
    let before = env.get("GIT_CONFIG_COUNT").and_then(|n| n.parse().ok());
    let before: u32 = before.unwrap_or(0);
    env.insert(format!("GIT_CONFIG_KEY_{before}"), header);
    env.insert(format!("GIT_CONFIG_VALUE_{before}"), String::new());
    env.insert("GIT_CONFIG_COUNT".into(), (before + 1).to_string());
}

fn as_state(state: &[(String, String)]) -> BTreeMap<String, String> {
    state
        .iter()
        .map(|(name, value)| (format!("STATE_{name}"), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::keep_the_key;
    use std::collections::BTreeMap;
    use std::process::Command;

    fn after(server: &str, token: &str, more: &[(&str, &str)]) -> BTreeMap<String, String> {
        let given = [("INPUT_GITHUB-SERVER-URL", server), ("INPUT_TOKEN", token)];
        let all = given.iter().chain(more);
        let mut env = all.map(|(n, v)| ((*n).into(), (*v).into())).collect();
        keep_the_key(&mut env, "ours");
        env
    }

    #[test]
    fn our_key_goes_to_no_other_server() {
        let count = |env: &BTreeMap<String, String>| env.get("GIT_CONFIG_COUNT").cloned();
        // Ours, nobody's, and a key that somebody chose for that server.
        for (server, token) in [
            ("http://nbk.localhost:4000", "ours"),
            ("", "ours"),
            ("https://github.com", "theirs"),
        ] {
            assert_eq!(count(&after(server, token, &[])), None, "{server} {token}");
        }
        let env = after("https://GitHub.com/", "ours", &[("GIT_CONFIG_COUNT", "2")]);
        assert_eq!(count(&env).as_deref(), Some("3"));
        // What Git makes of it, with what `actions/checkout` writes down.
        let folder = tempfile::tempdir().unwrap();
        let git = |args: &[&str], env: &BTreeMap<String, String>| {
            let mut git = Command::new("git");
            git.current_dir(folder.path()).args(args);
            let done = git.envs(env.iter().filter(|(n, _)| n.starts_with("GIT_")));
            String::from_utf8(done.output().unwrap().stdout).unwrap()
        };
        let none = BTreeMap::new();
        git(&["init", "--quiet"], &none);
        let header = "http.https://github.com/.extraheader";
        git(
            &["config", "--local", header, "AUTHORIZATION: basic x"],
            &none,
        );
        let ask = [
            "config",
            "--get-urlmatch",
            "http.extraheader",
            "https://github.com/a/b",
        ];
        assert_eq!(git(&ask, &none), "AUTHORIZATION: basic x\n");
        assert_eq!(git(&ask, &after("https://github.com", "ours", &[])), "\n");
    }
}
