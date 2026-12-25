//! Work that is not finished: edits that were not committed, and commits that
//! were not pushed. It follows a person between their own computers, and nobody
//! else ever sees it, whatever their level here.
//!
//! Each person has a repository of their own beside the shared one, where a
//! device puts what it has under `refs/heads/<device>/<branch>`. It can use the
//! commits of the shared one, so only what is new takes up room. It is a
//! repository apart, and not hidden names in the shared one, because Git gives
//! any commit to whoever knows its ID.

use super::{open, wait};
use crate::git::{Branches, Git, Repo};
use nbk_driver::*;

const FOLDER: &str = "unfinished";

/// The caller's own. Made the first time a device sends something.
pub async fn repository(cx: &Cx, make: bool) -> Result<Option<Repo>> {
    let me = cx.caller.user.clone().unwrap_or_default();
    // It becomes the name of a folder.
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if me.is_empty() || !me.chars().all(plain) {
        return Err(Error::NoAccess { needs: Level::Read });
    }
    let shared = open(cx).await?;
    wait(move || {
        let folder = shared.folder().join(FOLDER).join(&me);
        if !make && !folder.exists() {
            return Ok(None);
        }
        let mine = Git::default().beside(shared.folder(), &folder)?;
        Ok(Some(mine.used_by(&me)))
    })
    .await
}

/// What the caller has on their computers, the newest first.
pub async fn look(cx: &Cx) -> Result<Outcome> {
    let Some(mine) = repository(cx, false).await? else {
        return Ok(Outcome::default().reply(json!({ "work": [] })));
    };
    let work = wait(move || {
        let all = Branches {
            limit: 100,
            ..Branches::default()
        };
        let mut work = Vec::new();
        for branch in mine.branches(&all)?.0 {
            let commit = branch.commit;
            let (device, on) = branch.name.split_once('/').unwrap_or((&branch.name, ""));
            let changes = mine.changes(commit.parents.first().copied(), commit.id, 0, 20)?;
            let files: Vec<_> = changes
                .files
                .iter()
                .map(|file| file.path.to_string())
                .collect();
            work.push(json!({
                "device": device,
                "branch": on,
                "commit": commit.id,
                "on": commit.parents.first(),
                "at": commit.committer.time.saturating_mul(1000),
                "files": files,
                "total": changes.total,
            }));
        }
        Ok(work)
    })
    .await?;
    Ok(Outcome::default().reply(json!({ "work": work })))
}
