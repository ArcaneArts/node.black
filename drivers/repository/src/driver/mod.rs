//! The `repository` kind.
//!
//! # Where the truth is
//!
//! Branches, tags and commits are in the node's folder, which is an ordinary
//! bare repository. The records say what was last seen there: one `tip` for each
//! branch and tag. So everything that lives on records works for branches too:
//! live updates, history, undo, the activity list. After every change to the
//! folder the records are brought in line, either by the action that made it or
//! by [`settle`](Driver::settle).
//!
//! # Paths below the node
//!
//! `main/src/lib.rs` is a file on a branch, and `9fceb02…/src/lib.rs` the same
//! file at one commit, for links that must not change. A branch name can have a
//! `/` in it. That is never unclear, because Git allows no branch `fix` next to
//! `fix/login`.

mod access;
mod actions;
mod door;
mod kind;
mod look;
mod mirroring;
mod pulls;
mod releases;
mod reviewing;
mod runs;
mod tips;
mod unfinished;

use crate::git::{self, Git, Id, Person, Repo, RepoPath};
use nbk_driver::*;
use std::sync::Arc;
use std::time::Duration;

/// Adds the `repository` kind.
#[derive(Default)]
pub struct Repositories {
    /// Pushes whose client went away. Not state: it only makes `settle` wait for
    /// the few that Git is still finishing.
    left: Arc<door::Left>,
}

impl From<git::Error> for Error {
    fn from(e: git::Error) -> Self {
        use git::Error as G;
        let why = e.to_string();
        match e {
            G::NotFound { what } => Self::NotFound { what },
            G::Changed { name, .. } => Self::Conflict {
                what: tips::short(&name).to_owned(),
            },
            G::BadInput { what, why } => Self::bad_input(what, why),
            G::Taken { .. } => Self::bad_input("name", why),
            G::Unrelated | G::TooBig { .. } => Self::bad_input("commit", why),
            G::NoGit { .. } | G::OldGit { .. } | G::TookTooLong { .. } | G::Connection { .. } => {
                Self::Unavailable { what: why }
            }
            G::NotARepository { .. } | G::Damaged { .. } | G::Disk { .. } | G::Git { .. } => {
                Self::broken(why)
            }
        }
    }
}

/// Does something that waits for the disk or for Git, where waiting is allowed.
async fn wait<T: Send + 'static>(
    work: impl FnOnce() -> git::Result<T> + Send + 'static,
) -> Result<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => Ok(done?),
        Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        Err(_) => Err(Error::broken("the program is ending")),
    }
}

/// The repository of this node, used by whoever is calling.
async fn open(cx: &Cx) -> Result<Repo> {
    let folder = cx.folder().await?;
    let who = cx.caller.user.clone();
    wait(move || Ok(used_by(Git::default().open(&folder)?, who.as_deref()))).await
}

/// With whoever is calling noted next to every branch that moves.
fn used_by(repo: Repo, who: Option<&str>) -> Repo {
    match who {
        Some(who) => repo.used_by(who),
        None => repo,
    }
}

/// The caller as Git knows people.
fn person(cx: &Cx) -> Person {
    let time = cx.now.div_euclid(1000);
    let moment = jiff::Timestamp::from_second(time).unwrap_or_default();
    let zone = moment.in_tz(&cx.caller.zone).ok();
    Person {
        name: cx.caller.name.clone(),
        email: cx.caller.email.clone(),
        time,
        offset: zone.map_or(0, |z| z.offset().seconds() / 60),
    }
}

/// Splits `feature/x/src/lib.rs` into the commit of the branch and the rest.
fn below(repo: &Repo, at: &str) -> git::Result<(String, Id, RepoPath)> {
    let nothing = || git::Error::NotFound { what: at.into() };
    let ends = at.match_indices('/').map(|(end, _)| end).chain([at.len()]);
    for end in ends {
        let (name, rest) = at.split_at(end);
        let id = match name.parse::<Id>() {
            Ok(id) if repo.commit(id).is_ok() => Some(id),
            _ => repo.branch(name)?,
        };
        if let Some(id) = id {
            let path = rest.trim_start_matches('/').parse();
            let path = path.map_err(|_| nothing())?;
            return Ok((name.to_owned(), id, path));
        }
    }
    Err(nothing())
}

#[async_trait]
impl Driver for Repositories {
    fn manifest(&self) -> Manifest {
        kind::manifest()
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        actions::create(cx, &input).await
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        if runs::is_action(&call.action) {
            return runs::act(cx, call).await;
        }
        if look::is_look(&call.action) {
            return look::look(cx, call).await;
        }
        let out = pulls::touched(cx, actions::act(cx, call).await?);
        runs::after(cx, out).await
    }

    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        runs::follow(edits)?;
        tips::follow(edits)?;
        // What a device changed was changed by whoever has it, whatever it says.
        let pulls = edits.iter().filter_map(|edit| edit.after.clone());
        let pulls = pulls.filter(|it| it.kind == kind::PULL);
        let out = pulls.fold(Outcome::default(), |out, it| {
            out.put(it.with("changed", cx.now))
        });
        runs::after(cx, pulls::touched(cx, out)).await
    }

    async fn undo(&self, cx: &Cx, back: Vec<Change>) -> Result<Outcome> {
        tips::undo(cx, back).await
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        access::check(cx, edits)?;
        pulls::check(cx, edits).await?;
        tips::check(cx, edits).await
    }

    async fn settle(&self, cx: &Cx) -> Result<Outcome> {
        self.left.wait(&cx.node.id).await;
        // The program may have ended after it made the node, and before there
        // was anything in it.
        let folder = cx.folder().await?;
        wait(move || {
            let empty = std::fs::read_dir(&folder).is_ok_and(|mut all| all.next().is_none());
            let made = empty.then(|| Git::default().make(&folder, "main"));
            made.transpose()
        })
        .await?;
        let repo = open(cx).await?;
        let (repo, _) = wait(move || {
            // A lock older than this belongs to nobody. It is what is left when
            // the computer lost power, and would block a branch for good.
            let gone = repo.clear_leftovers(Duration::from_secs(10))?;
            Ok((repo, gone))
        })
        .await?;
        let out = tips::settle(cx, repo).await?;
        runs::after(cx, out).await
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        look::list(open(cx).await?, at.into(), after.map(Into::into), limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        let (repo, at) = (open(cx).await?, at.to_owned());
        look::read(repo, at).await
    }

    async fn past(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Past>> {
        look::past(open(cx).await?, at.into(), after.map(Into::into), limit).await
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        door::answers(ask)
    }

    async fn answer(&self, cx: &Cx, ask: Ask) -> Result<Answer> {
        if ask.path.starts_with(runs::github::PATH) {
            let (method, path, query) = (ask.method, ask.path, ask.query);
            return runs::github::answer(cx, &method, &path, &query).await;
        }
        door::answer(cx, ask, &self.left).await
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            kind::TIDY => actions::tidy(cx, memo).await,
            kind::MIRROR => mirroring::run(cx).await,
            runner if runs::is_runner(runner) => runs::run(cx, runner, memo).await,
            _ => Err(Error::unsupported(format!("runner {runner}"))),
        }
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        look::scrape(cx, item).await
    }

    async fn names(&self, cx: &Cx) -> Result<Vec<String>> {
        look::names(cx).await
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let mut stats = Vec::new();
        for (id, name, prefix) in [
            ("branches", "Branches", tips::HEADS),
            ("tags", "Tags", tips::TAGS),
        ] {
            // The first name that comes after all of these.
            let (from, to) = (prefix, format!("{}0", prefix.trim_end_matches('/')));
            let query = Query::of(kind::TIP, 0)
                .only("name", Is::AtLeast, from)
                .only("name", Is::Below, to);
            stats.push(Stat {
                id: id.into(),
                name: name.into(),
                count: cx.count(&query).await?,
            });
        }
        let open = Query::of(kind::PULL, 0).only("state", Is::Equal, "open");
        stats.push(Stat {
            id: "pulls".into(),
            name: "Open pull requests".into(),
            count: cx.count(&open).await?,
        });
        Ok(stats)
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        let repo = open(cx).await?;
        let git = wait(move || Ok(repo.git().version())).await?;
        Ok(match git {
            Ok(_) => match mirroring::trouble(cx).await? {
                None => Health::Fine,
                Some(why) => Health::Stuck { why, fix: None },
            },
            Err(e) => Health::Stuck {
                why: e.to_string(),
                fix: None,
            },
        })
    }
}
