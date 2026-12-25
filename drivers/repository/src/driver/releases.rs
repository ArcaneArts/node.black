//! Releases: a tag with a page of its own, and files to download.

use super::kind::{PULL, RELEASE, RELEASE_FILE};
use super::pulls::commit;
use super::tips::{self, TAGS};
use super::{open, person, wait};
use crate::git::{self, Id};
use nbk_driver::*;

fn text(input: &Fields, field: &str) -> String {
    let text = input.get(field).and_then(Value::as_str);
    text.unwrap_or_default().trim().to_owned()
}

pub async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let input = &call.input;
    let on = || {
        let on = call.on.as_ref();
        on.ok_or_else(|| Error::bad_input("on", "is required"))
    };
    match call.action.as_str() {
        "make_release" => make(cx, input).await,
        "change_release" => {
            let mut after = on()?.clone();
            after.fields.extend(input.clone());
            Ok(Outcome::default().say("changed_release", &after).put(after))
        }
        "remove_release" => remove(cx, on()?).await,
        "add_release_file" => {
            let release = on()?;
            let file = Record {
                fields: input.clone(),
                ..Record::new(RELEASE_FILE, cx.new_id())
            };
            let file = file.with("release", release.id.as_str()).with("at", cx.now);
            let said = release.clone().with("name", text(input, "name"));
            Ok(Outcome::default().say("added_file", &said).put(file))
        }
        "remove_release_file" => {
            let file = on()?;
            Ok(Outcome::default().say("removed_file", file).remove(file))
        }
        _ => notes(cx, input).await,
    }
}

/// Makes a release, and its tag if there is none yet.
async fn make(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let tag = text(input, "tag");
    let same = Query::of(RELEASE, 1).only("tag", Is::Equal, tag.as_str());
    if !cx.records(&same).await?.is_empty() {
        return Err(Error::bad_input("tag", "has a release already"));
    }
    let (repo, used, by) = (open(cx).await?, open(cx).await?, person(cx));
    let (name, on, title) = (tag.clone(), text(input, "on"), text(input, "title"));
    let title = if title.is_empty() { tag.clone() } else { title };
    let message = title.clone();
    let commit = wait(move || {
        let full = format!("{TAGS}{name}");
        if used.pointer(&full)?.is_none() {
            let on = used.find(if on.is_empty() { "HEAD" } else { &on })?;
            used.tag(&name, on, Some(&message), &by)?;
        }
        used.find(&full)
    })
    .await?;
    let release = Record {
        fields: input.clone(),
        ..Record::new(RELEASE, cx.new_id())
    };
    let mut release = release
        .with("tag", tag.as_str())
        .with("title", title)
        .with("commit", commit.to_string())
        .with("at", cx.now);
    release.fields.remove("on");
    if let Some(me) = &cx.caller.user {
        release = release.with("author", me.as_str());
    }
    let out = tips::after(cx, repo, &[format!("{TAGS}{tag}")]).await?;
    Ok(out
        .reply(json!({ "id": release.id }))
        .say("released", &release)
        .put(release))
}

/// The tag stays.
async fn remove(cx: &Cx, release: &Record) -> Result<Outcome> {
    let files = Query::of(RELEASE_FILE, 0).only("release", Is::Equal, release.id.as_str());
    let mut out = Outcome::default().say("removed_release", release);
    for file in cx.all(files).await? {
        out = out.remove(&file);
    }
    Ok(out.remove(release))
}

/// Tags that a release is about, which stay where they are.
pub async fn tags(cx: &Cx) -> Result<Vec<String>> {
    let all = cx.all(Query::of(RELEASE, 0)).await?;
    let out = all.iter().filter(|r| !r.yes("draft"));
    Ok(out.map(|r| r.text("tag").to_owned()).collect())
}

/// What went in since the release before, as a text to start from.
async fn notes(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let merged = Query::of(PULL, 0).only("state", Is::Equal, "merged");
    let pulls: Vec<_> = cx.all(merged).await?.into_iter().rev().collect();
    let mut before = cx.all(Query::of(RELEASE, 0)).await?;
    before.retain(|r| !r.yes("draft"));
    let (repo, on, since) = (open(cx).await?, text(input, "on"), text(input, "since"));
    let found = wait(move || {
        let tip = repo.find(if on.is_empty() { "HEAD" } else { &on })?;
        let since = if since.is_empty() {
            // The newest release that is part of this one.
            before.sort_by_key(|r| std::cmp::Reverse(r.number("at")));
            let mut last = None;
            for id in before.iter().filter_map(|r| commit(r, "commit")) {
                if last.is_none() && id != tip && repo.is_part_of(id, tip)? {
                    last = Some(id);
                }
            }
            last
        } else {
            Some(repo.find(&since)?)
        };
        let is_in = |id: Id, all: Option<Id>| -> git::Result<bool> {
            all.map_or(Ok(false), |all| repo.is_part_of(id, all))
        };
        let mut lines = Vec::new();
        for pull in pulls {
            let Some(id) = commit(&pull, "merged").filter(|id| repo.contains(*id)) else {
                continue;
            };
            if is_in(id, Some(tip))? && !is_in(id, since)? {
                let number = pull.number("number").unwrap_or_default();
                let by = pull.text("author");
                lines.push(format!("- {} (#{number}) by node:{by}", pull.text("title")));
            }
        }
        Ok((since, lines.join("\n")))
    })
    .await?;
    let (since, text) = found;
    Ok(Outcome::default().reply(json!({ "text": text, "since": since })))
}
