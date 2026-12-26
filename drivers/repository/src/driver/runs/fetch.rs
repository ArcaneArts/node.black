//! Getting ready-made steps from GitHub: which commit a version is, and the project at
//! that commit. Each only once. After that it is pinned, so nobody can put something
//! else in its place, whoever that project belongs to.

use super::kind::*;
use super::plan::{self, Settings, needs, pin, pin_id, read_action};
use super::{go, pack};
use crate::driver::{open, wait};
use crate::git::{self, Id, Repo};
use nbk_driver::*;
use nbk_workflow::read::Uses;
use nbk_workflow::{Workflow, workflow};
use std::collections::{BTreeMap, BTreeSet};
use tokio::io::AsyncReadExt as _;

/// How large a list of versions can be, and a project.
const LIST: u64 = 64 << 20;
const PROJECT: u64 = 512 << 20;
/// How often something ready-made can lead to something else.
const ROUNDS: usize = 20;

fn is_commit(at: &str) -> bool {
    at.len() == 40 && at.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn get(cx: &Cx, address: String, most: u64) -> Result<Vec<u8>> {
    let ask = Ask {
        method: "GET".into(),
        path: address,
        query: String::new(),
        headers: vec![],
        body: Body::empty(),
    };
    let answer = cx.fetch(ask).await?;
    match answer.status {
        200 => {}
        404 | 401 | 403 => return Err(Error::not_found("this project")),
        other => {
            return Err(Error::Unavailable {
                what: format!("github.com, which said {other}"),
            });
        }
    }
    let mut bytes = Vec::new();
    let read = answer
        .body
        .from
        .take(most + 1)
        .read_to_end(&mut bytes)
        .await;
    read.map_err(|e| Error::Unavailable {
        what: format!("github.com: {e}"),
    })?;
    match bytes.len() as u64 > most {
        true => Err(Error::bad_input("uses", "is far too large")),
        false => Ok(bytes),
    }
}

/// The commit that a branch or a tag is at, in the list that Git gives.
pub fn commit_in(list: &[u8], at: &str) -> Option<String> {
    let text = String::from_utf8_lossy(list);
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for line in text.split('\n') {
        // Four digits for how long it is, sometimes four zeros before that.
        let line = line.split('\0').next().unwrap_or(line);
        let Some((left, name)) = line.rsplit_once(' ') else {
            continue;
        };
        let commit = left
            .get(left.len().saturating_sub(40)..)
            .unwrap_or_default();
        if is_commit(commit) {
            found.insert(name.trim().to_owned(), commit.to_owned());
        }
    }
    // A tag with a message leads to a commit, which is the one with the odd ending.
    let names = [
        format!("refs/tags/{at}^{{}}"),
        format!("refs/tags/{at}"),
        format!("refs/heads/{at}"),
    ];
    names.iter().find_map(|name| found.get(name).cloned())
}

/// Gets a project, or reads more of one that is here.
async fn bring(
    cx: &Cx,
    project: &str,
    path: &str,
    at: &str,
    known: Option<Record>,
) -> Result<Record> {
    let mut pin = match known {
        Some(pin) => pin,
        None => {
            let commit = match is_commit(at) {
                true => at.to_lowercase(),
                false => {
                    let list =
                        format!("https://github.com/{project}/info/refs?service=git-upload-pack");
                    let list = get(cx, list, LIST).await?;
                    let missing = || Error::not_found(format!("{project} has no {at}"));
                    commit_in(&list, at).ok_or_else(missing)?
                }
            };
            let bytes = get(
                cx,
                format!("https://codeload.github.com/{project}/tar.gz/{commit}"),
                PROJECT,
            )
            .await?;
            let blob = cx.put_blob("steps from GitHub", bytes).await?;
            let mut pin = Record::new(PIN, pin_id(project, at))
                .with("project", project)
                .with("at", at)
                .with("commit", commit)
                .with("file", blob.id)
                .with("says", json!({}))
                .with("when", cx.now);
            if let Some(me) = &cx.caller.user {
                pin = pin.with("by", me.as_str());
            }
            pin
        }
    };
    let blob = pin.text("file").to_owned();
    if !path.ends_with(".yml") && !path.ends_with(".yaml") {
        let mut wants: BTreeSet<String> = plan::action_files(path).into();
        wants.insert(if path.is_empty() {
            "Dockerfile".into()
        } else {
            format!("{path}/Dockerfile")
        });
        let bytes = cx.blob(&blob).await?;
        let found = wait(move || {
            let read = pack::files(&*bytes, |path| wants.contains(path));
            Ok(read.unwrap_or_default())
        });
        let text =
            |(path, bytes): (String, Vec<u8>)| (path, String::from_utf8_lossy(&bytes).into_owned());
        let found: Vec<_> = found.await?.into_iter().map(text).collect();
        let action =
            read_action(&found, path, project, at).map_err(|why| Error::bad_input("uses", why))?;
        let key = if path.is_empty() { "." } else { path };
        let mut says = pin.fields.get("says").cloned().unwrap_or_else(|| json!({}));
        says[key] = serde_json::to_value(action).unwrap_or_default();
        pin = pin.with("says", says);
    }
    Ok(pin)
}

/// The text of a workflow that another one uses, and the project it is from.
pub async fn text_of(
    cx: &Cx,
    repo: &Repo,
    source: Id,
    from: Option<&(String, String)>,
    uses: &str,
) -> Result<Option<(String, Option<(String, String)>)>> {
    let read = Uses::read(uses).map_err(|why| Error::bad_input("uses", why))?;
    let (project, path, at) = match (read, from) {
        (Uses::Here(path) | Uses::Same(path), None) => {
            let repo = repo.clone();
            let text = wait(move || plan::file(&repo, source, &path)).await?;
            return Ok(text.map(|text| (text, None)));
        }
        (Uses::Here(path) | Uses::Same(path), Some((project, at))) => {
            (project.clone(), path, at.clone())
        }
        (Uses::There { project, path, at }, _) => (project, path, at),
        (Uses::Image(_), _) => return Ok(None),
    };
    let Some(pin) = pin(cx, &project, &at).await? else {
        return Ok(None);
    };
    let blob = pin.text("file").to_owned();
    let found = plan::out_of(cx, &blob, BTreeSet::from([path])).await?;
    Ok(found
        .into_iter()
        .next()
        .map(|(_, text)| (text, Some((project, at)))))
}

/// Everything that the jobs of a workflow use, with the workflows that it uses.
async fn all_of(
    cx: &Cx,
    repo: &Repo,
    source: Id,
    commit: Id,
    first: Workflow,
    github: bool,
) -> Result<std::result::Result<BTreeSet<(String, String, String)>, String>> {
    let (mut missing, mut left) = (BTreeSet::new(), vec![(first, None::<(String, String)>)]);
    let mut seen = 0;
    while let Some((it, from)) = left.pop() {
        seen += 1;
        if seen > 50 {
            return Ok(Err("workflows use each other without an end".into()));
        }
        for job in &it.jobs {
            let mut steps = job.steps.clone();
            if let Some((project, at)) = &from {
                for step in &mut steps {
                    if let Some(Ok(Uses::Same(path))) = step.uses.as_deref().map(Uses::read) {
                        step.uses = Some(format!("{project}/{path}@{at}"));
                    }
                }
            }
            missing.extend(needs(cx, repo, &steps, commit, github).await?.missing);
            let Some(calls) = &job.calls else { continue };
            match text_of(cx, repo, source, from.as_ref(), &calls.uses).await? {
                Some((text, from)) => match workflow(&text) {
                    Ok(read) => {
                        if let Some(note) = read.notes.iter().find(|note| note.stops) {
                            return Ok(Err(format!(
                                "{}, line {}: {}",
                                calls.uses, note.line, note.text
                            )));
                        }
                        left.push((read, from));
                    }
                    Err(broken) => return Ok(Err(format!("{}, {broken}", calls.uses))),
                },
                None => match (Uses::read(&calls.uses), &from) {
                    (Ok(Uses::There { project, path, at }), _) => {
                        missing.insert((project, path, at));
                    }
                    _ => return Ok(Err(format!("there is no {}", calls.uses))),
                },
            }
        }
    }
    Ok(Ok(missing))
}

/// Brings everything that the runs of whoever is asking need, and lets them go on.
pub async fn run(cx: &Cx) -> Result<Outcome> {
    let settings = Settings::of(cx).await?;
    let Some(me) = cx
        .caller
        .user
        .clone()
        .filter(|_| cx.caller.level >= Level::Write)
    else {
        return Ok(Outcome::default());
    };
    let repo = open(cx).await?;
    let waiting = cx
        .all(Query::of(RUN, 0).only("state", Is::Equal, WAITING))
        .await?;
    for run in waiting
        .into_iter()
        .filter(|run| run.text("who") == me && !run.yes("ready"))
    {
        let done = one(cx, &repo, &settings, &run).await;
        let now = run.clone();
        let out = match done {
            Ok(Ok(())) => Outcome::default().put(now.with("ready", true)),
            Ok(Err(why)) => go::cannot_begin(cx, now, &why).await?,
            // Somebody has to know, and pressing "Run again" tries it again.
            Err(e) => go::cannot_begin(cx, now, &e.to_string()).await?,
        };
        cx.save(out).await?;
    }
    Ok(Outcome::default().wake_me(GO, cx.now))
}

async fn one(
    cx: &Cx,
    repo: &Repo,
    settings: &Settings,
    run: &Record,
) -> Result<std::result::Result<(), String>> {
    let (Ok(source), Ok(commit)) = (
        run.text("source").parse::<Id>(),
        run.text("commit").parse::<Id>(),
    ) else {
        return Ok(Err("its commit is gone".into()));
    };
    let (used, path) = (repo.clone(), run.text("path").to_owned());
    let text = wait(move || plan::file(&used, source, &path)).await?;
    let Some(Ok(first)) = text.map(|text| workflow(&text)) else {
        return Ok(Err("its file is gone".into()));
    };
    for _ in 0..ROUNDS {
        let missing = match all_of(cx, repo, source, commit, first.clone(), settings.github).await?
        {
            Ok(missing) => missing,
            Err(why) => return Ok(Err(why)),
        };
        if missing.is_empty() {
            return Ok(Ok(()));
        }
        for (project, path, at) in missing {
            if !settings.github {
                return Ok(Err(format!(
                    "it uses {project} from GitHub, and nothing is taken from there. An Admin of this repository can allow that"
                )));
            }
            let known = pin(cx, &project, &at).await?;
            let named = |e: Error| match e {
                Error::NotFound { .. } => {
                    format!("{project}@{at} is not there, or not for everybody")
                }
                Error::BadInput { why, .. } => why,
                e => format!("{project}@{at}: {e}"),
            };
            let pin = match bring(cx, &project, &path, &at, known).await {
                Ok(pin) => pin,
                Err(e) => return Ok(Err(named(e))),
            };
            cx.save(Outcome::default().put(pin)).await?;
        }
    }
    Ok(Err(
        "what it uses leads to something else again and again".into()
    ))
}

/// The files of this repository that some steps name with `$/`, packed.
pub async fn packed(cx: &Cx, repo: &Repo, at: Id, path: &str) -> Result<Blob> {
    let (repo, path) = (repo.clone(), path.to_owned());
    let bytes = wait(move || {
        let path = path.parse()?;
        let mut from = repo.archive(at, &path, "repository", git::Format::TarGz)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut from, &mut bytes).map_err(|e| git::Error::Disk {
            file: "a folder for a step".into(),
            why: e.to_string(),
        })?;
        Ok(bytes)
    })
    .await?;
    cx.put_blob("workflows", bytes).await
}

#[cfg(test)]
mod tests {
    use super::commit_in;

    #[test]
    fn versions_lead_to_commits() {
        let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        let list = format!(
            "001e# service=git-upload-pack\n0000015{a} HEAD\0multi_ack symref=HEAD:refs/heads/main\n\
             003f{a} refs/heads/main\n003d{b} refs/tags/v4\n0040{c} refs/tags/v4^{{}}\n003e{b} refs/tags/v40\n0000"
        );
        let find = |at: &str| commit_in(list.as_bytes(), at);
        assert_eq!(find("v4"), Some(c));
        assert_eq!(find("v40"), Some(b));
        assert_eq!(find("main"), Some(a));
        assert_eq!(find("v"), None);
        assert_eq!(commit_in(b"<html>nothing of that", "v4"), None);
    }
}
