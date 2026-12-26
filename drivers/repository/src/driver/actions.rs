//! Everything people can change.

use super::access::Rules;
use super::door::Arriving;
use super::kind::{ABOUT, RULE, TIP};
use super::tips::{self, HEADS, TAGS};
use super::{below, mirroring, open, person, releases, reviewing, unfinished, used_by, wait};
use crate::git::{self, Content, EntryKind, Git, Id, NewCommit, RefChange, Repo, RepoPath, Tidy};
use nbk_driver::*;
use std::io;
use tokio::runtime::Handle;

/// Packs to collect before they are put together.
const PACKS: usize = 20;
/// How long until everything is gone through again.
const MONTH: Time = 30 * 24 * 60 * 60 * 1000;

fn text<'a>(input: &'a Fields, field: &str) -> Option<&'a str> {
    let text = input.get(field).and_then(Value::as_str);
    text.filter(|text| !text.is_empty())
}

fn need<'a>(input: &'a Fields, field: &str) -> Result<&'a str> {
    text(input, field).ok_or_else(|| Error::bad_input(field, "is required"))
}

fn commit_id(input: &Fields, field: &str) -> Result<Option<Id>> {
    let id = text(input, field).map(str::parse).transpose();
    id.map_err(|_| Error::bad_input(field, "is not the ID of a commit"))
}

/// Makes a new repository: an empty one, one with a first file, or one from a
/// Git bundle.
pub async fn create(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let folder = cx.folder().await?;
    let main = text(input, "main").unwrap_or("main").to_owned();
    let who = cx.caller.user.clone();
    if let Some(bundle) = text(input, "bundle") {
        let mut from = Arriving {
            handle: Handle::current(),
            from: cx.open_blob(bundle).await?.from,
            stop: None,
        };
        let repo = wait(move || {
            let trouble = |e: io::Error| git::Error::Disk {
                file: "the bundle".into(),
                why: e.to_string(),
            };
            let mut file = tempfile::NamedTempFile::new().map_err(trouble)?;
            io::copy(&mut from, &mut file).map_err(trouble)?;
            Git::default().import(file.path(), &folder)
        })
        .await?;
        let out = tips::all(cx, repo).await?;
        let heads = out
            .changes
            .iter()
            .filter(|change| matches!(change, Change::Put(r) if r.text("name").starts_with(HEADS)));
        let count = Record::new(TIP, "").with("branches", heads.count() as u64);
        return Ok(out.say("imported", &count));
    }
    let readme = input.get("readme").and_then(Value::as_bool) == Some(true);
    let (by, name) = (person(cx), cx.node.name.clone());
    let repo = wait(move || {
        let repo = used_by(Git::default().make(&folder, &main)?, who.as_deref());
        if readme {
            let edits = [git::Edit {
                path: "README.md".parse()?,
                to: Content::Bytes(format!("# {name}\n").into_bytes()),
            }];
            repo.commit_files(&NewCommit {
                branch: &main,
                seen: None,
                author: &by,
                committer: &by,
                message: "Start",
                edits: &edits,
            })?;
        }
        Ok(repo)
    })
    .await?;
    Ok(tips::all(cx, repo)
        .await?
        .say("made", &Record::new(TIP, "")))
}

pub async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let input = &call.input;
    match (call.action.as_str(), &call.on) {
        ("write_file" | "remove_file" | "move_file", _) => one_file(cx, call).await,
        ("write_files", _) => several_files(cx, input).await,
        ("add_rule", _) => {
            let rule = Record {
                fields: input.clone(),
                ..Record::new(RULE, cx.new_id())
            };
            Ok(Outcome::default().say("protected", &rule).put(rule))
        }
        ("change_rule", Some(rule)) => {
            let rule = Record {
                fields: input.clone(),
                ..rule.clone()
            };
            Ok(Outcome::default().say("changed_rule", &rule).put(rule))
        }
        ("remove_rule", Some(rule)) => Ok(Outcome::default().say("unprotected", rule).remove(rule)),
        (
            "make_branch" | "rename_branch" | "remove_branch" | "make_tag" | "remove_tag"
            | "set_main",
            _,
        ) => names(cx, call).await,
        (
            "make_release"
            | "change_release"
            | "remove_release"
            | "add_release_file"
            | "remove_release_file"
            | "release_notes",
            _,
        ) => releases::act(cx, call).await,
        ("set_mirror" | "remove_mirror", _) => mirroring::act(cx, call).await,
        ("unfinished", _) => unfinished::look(cx).await,
        _ => reviewing::act(cx, call).await,
    }
}

/// Branches and tags themselves.
async fn names(cx: &Cx, call: &Call) -> Result<Outcome> {
    let (repo, rules, by) = (open(cx).await?, Rules::of(cx).await?, person(cx));
    let (action, input) = (call.action.clone(), call.input.clone());
    let name = need(&input, "name")?.to_owned();
    let used = repo.clone();
    let there = name.clone();
    let (touched, main) = wait(move || {
        let text = |field| text(&input, field).unwrap_or_default().to_owned();
        let on = |field| match text(field).as_str() {
            "" => used.find("HEAD"),
            name => used.find(name),
        };
        let missing = |what: &str| git::Error::NotFound { what: what.into() };
        let main = used.default_branch()?;
        let (changes, new_main) = match action.as_str() {
            "make_branch" => (
                vec![RefChange::branch(&there, None, Some(on("from")?))],
                None,
            ),
            "make_tag" => {
                let message = text("message");
                let message = Some(message.as_str()).filter(|m| !m.trim().is_empty());
                let id = used.tag(&there, on("on")?, message, &by)?;
                (vec![RefChange::tag(&there, None, Some(id))], None)
            }
            "remove_tag" => {
                let old = used.pointer(&format!("{TAGS}{there}"))?;
                let old = old.ok_or_else(|| missing(&there))?;
                (vec![RefChange::tag(&there, Some(old), None)], None)
            }
            "set_main" => {
                used.branch(&there)?.ok_or_else(|| missing(&there))?;
                (vec![], Some(there))
            }
            action => {
                let old = used.branch(&there)?.ok_or_else(|| missing(&there))?;
                let mut changes = vec![RefChange::branch(&there, Some(old), None)];
                let renamed = (action == "rename_branch").then(|| text("to"));
                if let Some(to) = &renamed {
                    changes.push(RefChange::branch(to, None, Some(old)));
                } else if there == main {
                    let why = "is the main branch. Choose another one first".into();
                    return Err(git::Error::BadInput { what: there, why });
                }
                (changes, renamed.filter(|_| there == main))
            }
        };
        rules.check(&used, &changes)?;
        // Making the tag was the change.
        if action != "make_tag" {
            used.change(&changes, &action)?;
        }
        if let Some(main) = &new_main {
            used.set_default_branch(main)?;
        }
        let touched = changes.into_iter().map(|change| change.name);
        Ok((touched.collect::<Vec<_>>(), new_main))
    })
    .await?;

    let mut out = tips::after(cx, repo, &touched).await?;
    let to = text(&call.input, "to").unwrap_or_default();
    let mut values = Record::new(ABOUT, ABOUT)
        .with("name", name.as_str())
        .with("to", to);
    if let Some(main) = main {
        values = values.with("main", main.as_str());
        out = out.put(Record::new(ABOUT, ABOUT).with("main", main));
    }
    let line = match call.action.as_str() {
        "make_branch" => "made_branch",
        "remove_branch" => "removed_branch",
        "rename_branch" => "renamed_branch",
        "make_tag" => "made_tag",
        "remove_tag" => "removed_tag",
        _ => "set_main",
    };
    Ok(out.say(line, &values))
}

/// A path such as `main/src/lib.rs`, on a branch that exists or, in an empty
/// repository, on the one it will start with.
fn on_branch(repo: &Repo, at: &str) -> git::Result<(String, Option<Id>, RepoPath)> {
    match below(repo, at) {
        Ok((name, id, path)) if repo.branch(&name)? == Some(id) => Ok((name, Some(id), path)),
        Ok((name, ..)) => Err(git::Error::BadInput {
            what: name,
            why: "is a commit, and those never change. Name a branch".into(),
        }),
        Err(e) => {
            let main = repo.default_branch()?;
            let path = at.strip_prefix(&main).and_then(|p| p.strip_prefix('/'));
            match path {
                Some(path) if repo.refs()?.is_empty() => Ok((main, None, path.parse()?)),
                _ => Err(e),
            }
        }
    }
}

async fn one_file(cx: &Cx, call: &Call) -> Result<Outcome> {
    let at = call.at.clone().unwrap_or_default();
    let input = &call.input;
    let bytes = match (
        text(input, "file"),
        input.get("text").and_then(Value::as_str),
    ) {
        (Some(blob), _) => cx.blob(blob).await?,
        (None, text) => text.unwrap_or_default().as_bytes().to_vec(),
    };
    let to = text(input, "to").map(str::to_owned);
    let (repo, action) = (open(cx).await?, call.action.clone());
    let (branch, message, edits) = wait(move || {
        let (branch, tip, path) = on_branch(&repo, &at)?;
        let before = tip.map(|tip| repo.entry(tip, &path));
        let gone = git::Edit {
            path: path.clone(),
            to: Content::Gone,
        };
        let (message, edits) = match (action.as_str(), before.transpose()) {
            ("write_file", before) => {
                let verb = if matches!(before, Ok(Some(_))) {
                    "Change"
                } else {
                    "Add"
                };
                let to = Content::Bytes(bytes);
                (format!("{verb} {path}"), vec![git::Edit { path, to }])
            }
            ("remove_file", before) => {
                before?;
                (format!("Remove {path}"), vec![gone])
            }
            (_, before) => {
                let what = path.to_string();
                let before = before?.ok_or(git::Error::NotFound { what })?;
                let new: RepoPath = to.unwrap_or_default().parse()?;
                let message = format!("Move {path} to {new}");
                let to = Content::Known(before.kind, before.id);
                (message, vec![gone, git::Edit { path: new, to }])
            }
        };
        Ok((branch, message, edits))
    })
    .await?;
    commit(cx, branch, input, &message, edits).await
}

/// Files as people send them: a list of `{"path", "text"}`, `{"path", "file"}`
/// with a saved blob, `{"path", "contents"}` with the ID of contents that are in
/// the repository, or `{"path", "gone": true}`.
pub async fn edits(cx: &Cx, field: &str, files: &Value) -> Result<Vec<git::Edit>> {
    let wrong = |why: &str| Error::bad_input(field, why);
    let mut edits = Vec::new();
    for file in files.as_array().into_iter().flatten() {
        let file = file
            .as_object()
            .ok_or_else(|| wrong("has something in it that is no file"))?;
        let path = need(file, "path")?
            .parse()
            .map_err(|_| wrong("has a path that is none"))?;
        let to = if file.get("gone").and_then(Value::as_bool) == Some(true) {
            Content::Gone
        } else if let Some(blob) = text(file, "file") {
            Content::Bytes(cx.blob(blob).await?)
        } else if let Some(id) = commit_id(file, "contents")? {
            let kind = match file.get("kind").and_then(Value::as_str) {
                Some("program") => EntryKind::Program,
                Some("link") => EntryKind::Link,
                Some("submodule") => EntryKind::Submodule,
                _ => EntryKind::File,
            };
            Content::Known(kind, id)
        } else {
            let text = file.get("text").and_then(Value::as_str);
            let text = text.ok_or_else(|| wrong("needs something for each path"))?;
            Content::Bytes(text.into())
        };
        edits.push(git::Edit { path, to });
    }
    Ok(edits)
}

async fn several_files(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let edits = edits(cx, "files", &input["files"]).await?;
    let message = format!("Change {}", files_text(&edits));
    let branch = need(input, "branch")?.into();
    commit(cx, branch, input, &message, edits).await
}

fn files_text(edits: &[git::Edit]) -> String {
    match edits {
        [one] => one.path.to_string(),
        _ => format!("{} files", edits.len()),
    }
}

async fn commit(
    cx: &Cx,
    branch: String,
    input: &Fields,
    message: &str,
    edits: Vec<git::Edit>,
) -> Result<Outcome> {
    let (repo, rules, by) = (open(cx).await?, Rules::of(cx).await?, person(cx));
    let seen = commit_id(input, "seen")?;
    let message = text(input, "message").unwrap_or(message).to_owned();
    let values = Record::new(TIP, "")
        .with("files", files_text(&edits))
        .with("name", branch.as_str());
    let name = format!("{HEADS}{branch}");
    let used = repo.clone();
    let id = wait(move || {
        let tip = used.branch(&branch)?;
        // The new commit comes on top, so only the branch matters here.
        if tip.is_some() {
            rules.check(&used, &[RefChange::branch(&branch, tip, tip)])?;
        }
        used.commit_files(&NewCommit {
            branch: &branch,
            seen: seen.or(tip),
            author: &by,
            committer: &by,
            message: &message,
            edits: &edits,
        })
    })
    .await?;
    let out = tips::after(cx, repo, &[name]).await?;
    Ok(out.say("wrote", &values).reply(json!({ "commit": id })))
}

/// Keeps the folder small and fast. The memo is when everything was gone through
/// last.
pub async fn tidy(cx: &Cx, memo: Value) -> Result<Outcome> {
    let repo = open(cx).await?;
    let last = memo.as_i64().unwrap_or(cx.now);
    let full = cx.now - last > MONTH;
    wait(move || {
        if full {
            repo.tidy(Tidy::Full)
        } else if repo.packs()? > PACKS {
            repo.tidy(Tidy::Quick)
        } else {
            Ok(())
        }
    })
    .await?;
    let out = Outcome {
        memo: if full { cx.now } else { last }.into(),
        ..Outcome::default()
    };
    super::runs::tidy(cx, out).await
}
