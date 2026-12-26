//! The few questions of GitHub's API that the usual steps ask, answered the way GitHub
//! does. It is a protocol of this node like Git is, so whoever may read the repository
//! may ask, and it changes nothing.

use super::plan::Settings;
use crate::driver::kind::PULL;
use crate::driver::{open, wait};
use crate::git::{self, Id};
use nbk_driver::*;

/// Below this path.
pub const PATH: &str = "github/";
/// How many files are on a page.
const PAGE: usize = 100;

fn say(status: u16, what: &Value) -> Answer {
    Answer {
        status,
        headers: vec![(
            "content-type".into(),
            "application/json; charset=utf-8".into(),
        )],
        body: Body::of(what.to_string().into_bytes()),
    }
}

pub async fn answer(cx: &Cx, method: &str, path: &str, query: &str) -> Result<Answer> {
    let path = path
        .strip_prefix(PATH)
        .unwrap_or_default()
        .trim_matches('/');
    let unknown = || {
        let what = format!("node.black does not know this part of GitHub's API: {method} {path}");
        Ok(say(501, &json!({ "message": what })))
    };
    if method != "GET" {
        return unknown();
    }
    let settings = Settings::of(cx).await?;
    let repo = open(cx).await?;
    let used = repo.clone();
    let main = wait(move || used.default_branch()).await?;
    let (owner, name) = settings.called.split_once('/').unwrap_or(("", ""));
    let about = json!({
        "id": cx.node.id, "name": name, "full_name": settings.called, "owner": { "login": owner },
        "default_branch": main, "private": true, "fork": false,
    });
    let parts: Vec<&str> = path.split('/').collect();
    let missing = || Ok(say(404, &json!({ "message": "Not Found" })));
    match parts[..] {
        [""] => Ok(say(200, &about)),
        ["pulls", number] | ["pulls", number, "files"] => {
            let number: i64 = number.parse().unwrap_or(0);
            let pull = Query::of(PULL, 1).only("number", Is::Equal, number);
            let Some(pull) = cx.records(&pull).await?.into_iter().next() else {
                return missing();
            };
            let used = repo.clone();
            let (into, head) = (
                pull.text("into").to_owned(),
                pull.text("head").parse::<Id>().ok(),
            );
            let base = wait(move || used.branch(&into)).await?;
            let (Some(base), Some(head)) = (base, head) else {
                return missing();
            };
            if parts.len() == 2 {
                let state = if pull.text("state") == "open" {
                    "open"
                } else {
                    "closed"
                };
                return Ok(say(
                    200,
                    &json!({
                        "number": number, "title": pull.text("title"), "body": pull.text("text"), "state": state,
                        "draft": pull.yes("draft"), "merged": pull.text("state") == "merged",
                        "head": { "ref": pull.text("from"), "sha": head.to_string(), "repo": about },
                        "base": { "ref": pull.text("into"), "sha": base.to_string(), "repo": about },
                        "labels": pull.texts("labels").iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
                        "user": { "login": pull.text("author") },
                    }),
                ));
            }
            let of = |name: &str| {
                let mut all = query.split('&').filter_map(|one| one.split_once('='));
                all.find(|(known, _)| *known == name)
                    .and_then(|(_, value)| value.parse::<usize>().ok())
            };
            let size = of("per_page").unwrap_or(30).clamp(1, PAGE);
            let skip = of("page")
                .unwrap_or(1)
                .saturating_sub(1)
                .saturating_mul(size);
            let files = wait(move || {
                let split = repo.split(base, head)?;
                let changes = repo.changes(split, head, skip, size)?;
                Ok(changes
                    .files
                    .into_iter()
                    .map(|file| {
                        let status = match file.what {
                            git::What::Added => "added",
                            git::What::Removed => "removed",
                            git::What::Renamed => "renamed",
                            _ => "modified",
                        };
                        json!({
                            "filename": file.path.to_string(), "status": status,
                            "previous_filename": file.was.map(|was| was.to_string()),
                            "sha": file.new.map(|(_, id)| id.to_string()),
                        })
                    })
                    .collect::<Vec<_>>())
            });
            Ok(say(200, &json!(files.await?)))
        }
        ["commits", at] | ["git", "ref" | "refs", _, at] => {
            let at = at.to_owned();
            let found = wait(move || match repo.find(&at) {
                Ok(id) => Ok(Some(repo.commit(id)?)),
                Err(git::Error::NotFound { .. } | git::Error::BadInput { .. }) => Ok(None),
                Err(e) => Err(e),
            });
            match found.await? {
                None => missing(),
                Some(commit) if parts[0] == "commits" => Ok(say(
                    200,
                    &json!({
                        "sha": commit.id.to_string(), "commit": { "message": commit.title },
                        "parents": commit.parents.iter().map(|id| json!({ "sha": id.to_string() })).collect::<Vec<_>>(),
                    }),
                )),
                Some(commit) => Ok(say(
                    200,
                    &json!({ "object": { "sha": commit.id.to_string(), "type": "commit" } }),
                )),
            }
        }
        _ => unknown(),
    }
}
