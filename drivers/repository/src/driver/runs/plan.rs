//! What is known before a job begins: the files, what expressions find, and which code
//! goes along.

use super::kind::{LEFT, PIN, RUNS, SECRET, VARIABLE};
use super::pack;
use crate::driver::{open, wait};
use crate::git::{self, Id, Repo, RepoPath};
use nbk_driver::*;
use nbk_workflow::expr::Scope;
use nbk_workflow::fill;
use nbk_workflow::read::{Action, Runs, Step, Uses, action};
use nbk_workflow::script::is_theirs;
use std::collections::{BTreeMap, BTreeSet};

/// Where workflows are. The second is for those that should not run at GitHub.
const FOLDERS: [&str; 2] = [".github/workflows", ".node.black/workflows"];
/// How many of them are looked at, and how large one can be.
const MOST: usize = 100;
const LARGEST: u64 = 512 * 1024;
/// What we can do ourselves, without the code from GitHub.
pub const CHECKOUT: &str = "actions/checkout";

/// What an Admin decided.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub on: bool,
    pub github: bool,
    /// `owner/name`.
    pub called: String,
    pub images: Vec<(String, String)>,
    pub cores: u32,
}

/// Something that goes in a name at GitHub.
fn plain(text: &str) -> String {
    let fine = |c: char| {
        if c.is_ascii_alphanumeric() || "-_.".contains(c) {
            c
        } else {
            '-'
        }
    };
    let text: String = text.chars().map(fine).collect();
    text.trim_matches(['-', '.']).to_owned()
}

/// `owner/name`, if a text is that.
pub fn full_name(text: &str) -> Option<String> {
    let (owner, name) = text.trim().split_once('/')?;
    let fine = |part: &str| !part.is_empty() && plain(part) == part;
    (fine(owner) && fine(name)).then(|| format!("{owner}/{name}"))
}

impl Settings {
    pub async fn of(cx: &Cx) -> Result<Self> {
        let Some(known) = cx.find(RUNS, RUNS).await? else {
            return Ok(Self::default());
        };
        let images = known.fields.get("images").and_then(Value::as_array);
        let one = |it: &Value| {
            Some((
                it["label"].as_str()?.to_owned(),
                it["image"].as_str()?.to_owned(),
            ))
        };
        let name = plain(&cx.node.name);
        let name = if name.is_empty() {
            "repository".into()
        } else {
            name
        };
        Ok(Self {
            on: known.yes("on"),
            github: known.yes("github"),
            called: full_name(known.text("called")).unwrap_or(format!("node.black/{name}")),
            images: images.into_iter().flatten().filter_map(one).collect(),
            cores: known
                .number("cores")
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .unwrap_or(2),
        })
    }
}

/// Every workflow at a commit: its path and its text.
pub fn files(repo: &Repo, at: Id) -> git::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for folder in FOLDERS {
        let folder: RepoPath = folder.parse()?;
        let found = match repo.folder_at(at, &folder, 0, MOST) {
            Err(git::Error::NotFound { .. }) => continue,
            found => found?,
        };
        for entry in found.entries {
            let path = entry.path.to_string();
            if entry.kind.has_contents() && (path.ends_with(".yml") || path.ends_with(".yaml")) {
                let bytes = match repo.read(entry.id, LARGEST) {
                    Err(git::Error::TooBig { .. }) => continue,
                    bytes => bytes?,
                };
                out.push((path, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    Ok(out)
}

/// One file at a commit, if it is there.
pub fn file(repo: &Repo, at: Id, path: &str) -> git::Result<Option<String>> {
    let Ok(path) = path.parse::<RepoPath>() else {
        return Ok(None);
    };
    let entry = match repo.entry(at, &path) {
        Err(git::Error::NotFound { .. }) => return Ok(None),
        entry => entry?,
    };
    if !entry.kind.has_contents() {
        return Ok(None);
    }
    let bytes = repo.read(entry.id, LARGEST)?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The two names that the file of something ready-made can have.
pub fn action_files(folder: &str) -> [String; 2] {
    let below = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    [format!("{below}action.yml"), format!("{below}action.yaml")]
}

/// What expressions find here, before a job is on a computer.
pub struct Here {
    pub contexts: BTreeMap<String, Value>,
    /// Whether everything before it worked, something failed, and somebody stopped it.
    pub so_far: Option<(bool, bool, bool)>,
    /// What in there somebody else wrote, next to what always is.
    pub foreign: BTreeSet<String>,
}

impl Scope for Here {
    fn context(&self, name: &str) -> Option<Value> {
        self.contexts.get(name).cloned()
    }
    fn status(&self, which: &str) -> Option<bool> {
        let (success, failure, cancelled) = self.so_far?;
        Some(match which {
            "success" => success,
            "failure" => failure,
            _ => cancelled,
        })
    }
    fn foreign(&self, path: &[String]) -> bool {
        is_theirs(&self.foreign, path)
    }
}

/// The names of a matrix that have something in them that somebody else wrote.
pub fn theirs(matrix: &Value, scope: &Here) -> BTreeSet<String> {
    fn is(value: &Value, scope: &Here) -> bool {
        match value {
            Value::String(text) => fill::found(text, scope).is_ok_and(|found| found.foreign),
            Value::Array(all) => all.iter().any(|one| is(one, scope)),
            Value::Object(all) => all.values().any(|one| is(one, scope)),
            _ => false,
        }
    }
    let mut out = BTreeSet::new();
    match matrix {
        Value::Object(all) => {
            for (name, value) in all {
                let several = matches!(name.as_str(), "include" | "exclude");
                match value {
                    Value::Array(inside) if several => {
                        out.extend(inside.iter().flat_map(|one| theirs(one, scope)));
                    }
                    // A whole list by somebody else. Nobody knows yet which names it has.
                    value if several && is(value, scope) => {
                        out.insert("*".into());
                    }
                    value if is(value, scope) => {
                        out.insert(name.to_lowercase());
                    }
                    _ => {}
                }
            }
        }
        value if is(value, scope) => {
            out.insert("*".into());
        }
        _ => {}
    }
    out
}

/// The variables that people set.
pub async fn variables(cx: &Cx) -> Result<Value> {
    let all = cx.all(Query::of(VARIABLE, 0)).await?;
    let all = all
        .iter()
        .map(|one| (one.text("name").to_owned(), json!(one.text("value"))));
    Ok(Value::Object(all.collect()))
}

/// The secrets of the repository, and which branches each is for.
pub async fn secrets(cx: &Cx) -> Result<Vec<(String, Vec<String>)>> {
    let all = cx.all(Query::of(SECRET, 0)).await?;
    let one = |one: &Record| {
        let branches = one
            .texts("branches")
            .into_iter()
            .map(str::to_owned)
            .collect();
        (one.text("name").to_owned(), branches)
    };
    Ok(all.iter().map(one).collect())
}

/// What the name of a secret is with the core.
pub fn secret_name(name: &str) -> String {
    format!("secret/{}", name.to_uppercase())
}

pub fn pin_id(project: &str, at: &str) -> String {
    crate::driver::reviewing::id_of(&["action", &project.to_lowercase(), at])
}

pub async fn pin(cx: &Cx, project: &str, at: &str) -> Result<Option<Record>> {
    cx.find(PIN, &pin_id(project, at)).await
}

/// Reads some files out of a project that was kept.
pub async fn out_of(cx: &Cx, blob: &str, wants: BTreeSet<String>) -> Result<Vec<(String, String)>> {
    let bytes = cx.blob(blob).await?;
    wait(move || {
        let found = pack::files(&*bytes, |path| wants.contains(path));
        let found = found.map_err(|e| git::Error::BadInput {
            what: "a project from GitHub".into(),
            why: format!("cannot be read: {e}"),
        })?;
        let text =
            |(path, bytes): (String, Vec<u8>)| (path, String::from_utf8_lossy(&bytes).into_owned());
        Ok(found.into_iter().map(text).collect())
    })
    .await
}

/// Steps with every `$/…` in them named in full, because it means the project that they
/// are from.
fn named(steps: &mut [Step], project: &str, at: &str) {
    for step in steps {
        if let Some(Ok(Uses::Same(path))) = step.uses.as_deref().map(Uses::read) {
            step.uses = Some(format!("{project}/{path}@{at}"));
        }
    }
}

/// Reads something ready-made out of the files of a project.
pub fn read_action(
    files: &[(String, String)],
    path: &str,
    project: &str,
    at: &str,
) -> std::result::Result<Action, String> {
    let places = action_files(path);
    let found = files.iter().find(|(name, _)| places.contains(name));
    let Some((name, text)) = found else {
        let docker = if path.is_empty() {
            "Dockerfile".to_owned()
        } else {
            format!("{path}/Dockerfile")
        };
        if files.iter().any(|(name, _)| *name == docker) {
            let runs = Runs::Docker {
                image: "Dockerfile".into(),
                args: vec![],
                env: vec![],
                entrypoint: None,
                post: None,
            };
            return Ok(Action {
                name: project.into(),
                runs,
                ..Action::default()
            });
        }
        return Err(format!(
            "{project} has no action.yml at {}",
            if path.is_empty() { "its top" } else { path }
        ));
    };
    let mut read = action(text).map_err(|broken| format!("{project}, {name}, {broken}"))?;
    if let Runs::Steps(steps) = &mut read.runs {
        named(steps, project, at);
    }
    Ok(read)
}

/// What something ready-made says, by its path in a kept project.
pub fn said(pin: &Record, path: &str) -> Option<Action> {
    let says = pin
        .fields
        .get("says")?
        .get(if path.is_empty() { "." } else { path })?;
    serde_json::from_value(says.clone()).ok()
}

/// What steps use, directly and through each other, as far as it is known by now.
pub struct Needs {
    /// `project`, `path` and `at`, of what is not here yet.
    pub missing: BTreeSet<(String, String, String)>,
    /// What is here, by the word behind `uses`.
    pub there: BTreeMap<String, (Record, String, Action)>,
    /// Folders of this repository, by the same.
    pub same: BTreeMap<String, (String, Action)>,
    /// Those that we do ourselves.
    pub ours: BTreeSet<String>,
}

/// Finds everything that some steps need. `at` is the commit that they are checked out
/// from.
pub async fn needs(cx: &Cx, repo: &Repo, steps: &[Step], at: Id, github: bool) -> Result<Needs> {
    let mut out = Needs {
        missing: BTreeSet::new(),
        there: BTreeMap::new(),
        same: BTreeMap::new(),
        ours: BTreeSet::new(),
    };
    let mut left: Vec<String> = steps.iter().filter_map(|step| step.uses.clone()).collect();
    let mut known = BTreeSet::new();
    while let Some(uses) = left.pop() {
        if !known.insert(uses.clone()) || known.len() > 500 {
            continue;
        }
        let found = match Uses::read(&uses) {
            Ok(Uses::There { project, path, at }) => {
                if !github && project.eq_ignore_ascii_case(CHECKOUT) {
                    out.ours.insert(uses);
                    continue;
                }
                let pin = pin(cx, &project, &at).await?;
                let action = pin.as_ref().and_then(|pin| said(pin, &path));
                let (Some(pin), Some(action)) = (pin, action) else {
                    out.missing.insert((project, path, at));
                    continue;
                };
                out.there.insert(uses, (pin, path, action.clone()));
                action
            }
            Ok(is @ (Uses::Here(_) | Uses::Same(_))) => {
                let same = matches!(is, Uses::Same(_));
                let (Uses::Here(path) | Uses::Same(path)) = is else {
                    continue;
                };
                let (repo, folder) = (repo.clone(), path.clone());
                let text = wait(move || {
                    for place in action_files(&folder) {
                        if let Some(text) = file(&repo, at, &place)? {
                            return Ok(Some(text));
                        }
                    }
                    Ok(None)
                });
                // One that is only there once the job runs is found by the job.
                let Some(Ok(mut action)) = text.await?.map(|text| action(&text)) else {
                    continue;
                };
                if same {
                    out.same.insert(uses, (path, action.clone()));
                }
                if let Runs::Steps(steps) = &mut action.runs {
                    left.extend(steps.iter().filter_map(|step| step.uses.clone()));
                }
                continue;
            }
            _ => continue,
        };
        if let Runs::Steps(steps) = &found.runs {
            left.extend(steps.iter().filter_map(|step| step.uses.clone()));
        }
    }
    Ok(out)
}

/// The files of a run that people still can have.
pub async fn left(cx: &Cx, run: &str) -> Result<Vec<Record>> {
    cx.all(Query::of(LEFT, 0).only("run", Is::Equal, run)).await
}

/// The repository, and what a name in it leads to.
pub async fn at(cx: &Cx, name: &str) -> Result<(Repo, String, Id)> {
    let (repo, name) = (open(cx).await?, name.trim().to_owned());
    wait(move || {
        let name = if name.is_empty() {
            repo.default_branch()?
        } else {
            name
        };
        let id = repo.branch(&name)?;
        let id = id.ok_or_else(|| git::Error::NotFound {
            what: format!("the branch {name}"),
        })?;
        Ok((repo, name, id))
    })
    .await
}
