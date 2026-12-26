//! A repository that is always synced is an ordinary checkout, in which every Git tool and editor
//! works. This is what looks after it, for a [`Device`](nbk_sync::Device), which decides where it is.
//!
//! What belongs to whoever works in it is never touched: no change that was not committed, no
//! branch that has something of its own, no setting, no hook. News from the server only move the
//! branch somebody is on, and only if it has nothing that the server does not have. What they have
//! not pushed is put on the server for themselves, where nobody else sees it. And a checkout only
//! ever leaves this computer if the server has everything in it.

mod git;
mod helper;

use git::{Git, Said, offline};
pub use helper::{answer, command};
use nbk_core::{Error, NodeId, Result};
use nbk_sync::{OwnState, OwnWay};
use serde_json::json;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use url::Url;

/// The kind of node this is for.
pub const KIND: &str = "repository";
/// Where our own things are, beside a checkout. The device never looks into one.
const OURS: &str = ".node.black";
/// Work of more than this is not put on the server by itself.
const MUCH: u64 = 200 << 20;

/// What it needs to know.
#[derive(Debug, Clone)]
pub struct How {
    /// The address of the server.
    pub address: Url,
    /// The ID of whoever is signed in. Git calls it the name.
    pub user: String,
    /// The key of this device. Git calls it the password. It is never written anywhere.
    pub key: String,
    /// What this device is called.
    pub device: String,
    /// The command that gives the key to their own Git, so that they can push. See [`command`].
    pub helper: Option<String>,
}

/// Looks after checkouts.
#[derive(Debug, Clone)]
pub struct Checkouts {
    how: How,
}

/// What is at the place of a checkout.
enum There {
    Nothing,
    Checkout,
    /// Something of somebody's, which is left alone.
    Else,
}

/// What only this computer has.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Mine {
    /// Commits that were not pushed.
    commits: usize,
    /// Files that were changed, added or removed and not committed.
    files: Vec<String>,
    /// What somebody put aside with `git stash`.
    stashes: usize,
}

impl Mine {
    fn count(&self) -> usize {
        self.commits + self.files.len() + self.stashes
    }
}

fn disk(at: &Path) -> impl Fn(io::Error) -> Error {
    let at = at.display().to_string();
    move |e| match e.kind() {
        io::ErrorKind::StorageFull => Error::Full {
            what: "this disk".into(),
        },
        _ => Error::refused(format!("{at}: {e}")),
    }
}

impl Checkouts {
    /// For whoever is signed in.
    pub fn new(how: How) -> Self {
        Self { how }
    }

    fn git(&self) -> Result<Git> {
        Git::new(&self.how.address, &self.how.user, &self.how.key)
    }

    /// Where Git finds a repository. By its ID, which stays when it is renamed or moved.
    fn address(&self, node: &NodeId) -> String {
        let address = self.how.address.as_str().trim_end_matches('/');
        format!("{address}/git/node:{node}.git")
    }

    /// A place for something that is not finished or on its way out, on the same disk.
    fn aside(folder: &Path, what: &str) -> Result<PathBuf> {
        let above = folder.parent().ok_or_else(|| Error::refused("no place"))?;
        let ours = above.join(OURS);
        fs::create_dir_all(&ours).map_err(disk(&ours))?;
        Ok(ours.join(what))
    }

    /// Takes our folder away again, if nothing is in it.
    fn tidy(folder: &Path) {
        if let Some(above) = folder.parent() {
            let _ = fs::remove_dir(above.join(OURS));
        }
    }

    fn look(folder: &Path) -> Result<There> {
        if folder.join(".git").symlink_metadata().is_ok() {
            return Ok(There::Checkout);
        }
        let listed = match fs::read_dir(folder) {
            Ok(listed) => listed,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(There::Nothing),
            Err(e) => return Err(disk(folder)(e)),
        };
        // Finder leaves this in every folder that somebody has looked at.
        let mut real = listed
            .flatten()
            .filter(|one| one.file_name() != ".DS_Store");
        Ok(match real.next() {
            Some(_) => There::Else,
            None => There::Nothing,
        })
    }

    /// Whether a checkout is one of this node. Ours says so, and in one that somebody cloned
    /// themselves the address does.
    fn is_ours(&self, git: &Git, node: &NodeId, folder: &Path, stop: Stop<'_>) -> Result<bool> {
        let get = |name: &str| git.maybe(folder, ["config", "--local", "--get", name], stop);
        if let Some(said) = get("nodeblack.node")? {
            return Ok(said == node.as_str());
        }
        let theirs = get("remote.origin.url")?.unwrap_or_default();
        Ok(theirs.trim_end_matches('/') == self.address(node))
    }

    /// Brings a repository here, beside its place, and puts it there once it is whole.
    fn clone(
        &self,
        git: &Git,
        node: &NodeId,
        folder: &Path,
        stop: Stop<'_>,
        say: &dyn Fn(OwnState),
    ) -> Result<()> {
        let new = Self::aside(folder, &format!("checkout-{node}"))?;
        if new.symlink_metadata().is_ok() {
            // The last try ended in the middle. Nobody has ever seen it.
            fs::remove_dir_all(&new).map_err(disk(&new))?;
        }
        let beside = new.parent().unwrap_or(folder);
        let told = std::cell::Cell::new(None);
        let heard = |line: &str| {
            let percent = percent(line);
            if percent.is_some() && told.replace(percent) != percent {
                say(OwnState {
                    about: json!({ "coming": percent }),
                    ..OwnState::default()
                });
            }
        };
        say(OwnState {
            about: json!({ "coming": 0 }),
            ..OwnState::default()
        });
        let address = self.address(node);
        let name = new.file_name().unwrap_or_default();
        let args = ["clone", "--progress", "--origin", "origin", "--", &address];
        let args = args.iter().map(OsStr::new).chain([name]);
        let done = git.run(beside, args, &[], stop, &heard);
        let done = done.and_then(|said| if said.fine { Ok(()) } else { Err(said.wrong()) });
        let done = done
            .and_then(|()| self.settle_in(git, node, &new, stop))
            .and_then(|()| {
                // Only works if there is nothing in it, and that is how it was.
                let _ = fs::remove_file(folder.join(".DS_Store"));
                let _ = fs::remove_dir(folder);
                if folder.symlink_metadata().is_ok() {
                    return Err(Error::refused(
                        "somebody put something in its place just now",
                    ));
                }
                fs::rename(&new, folder).map_err(disk(folder))
            });
        if done.is_err() {
            let _ = fs::remove_dir_all(&new);
        }
        Self::tidy(folder);
        done
    }

    /// Settings of a checkout: which node it is, and who has the key.
    fn settle_in(&self, git: &Git, node: &NodeId, folder: &Path, stop: Stop<'_>) -> Result<()> {
        let set = |name: &str, value: &str| {
            let now = git.maybe(folder, ["config", "--local", "--get", name], stop)?;
            if now.as_deref() != Some(value) {
                git.ok(folder, ["config", "--local", name, value], stop)?;
            }
            Ok::<_, Error>(())
        };
        set("nodeblack.node", node.as_str())?;
        if cfg!(windows) {
            set("core.longpaths", "true")?;
        }
        let Some(helper) = &self.how.helper else {
            return Ok(());
        };
        let name = format!(
            "credential.{}.helper",
            self.how.address.origin().ascii_serialization()
        );
        let right = format!("\n{helper}");
        let all = git.maybe(folder, ["config", "--local", "--get-all", &name], stop)?;
        // What comes out has lost the first line, which is empty.
        if all.as_deref().map(str::trim) != Some(right.trim()) {
            // The empty one says that no other keeps the key as well.
            git.ok(
                folder,
                ["config", "--local", "--replace-all", &name, ""],
                stop,
            )?;
            git.ok(folder, ["config", "--local", "--add", &name, helper], stop)?;
        }
        Ok(())
    }

    /// Moves the branch somebody is on to where the server has it. Only if they have nothing of
    /// their own on it, have changed nothing, and are not in the middle of something.
    fn forward(git: &Git, folder: &Path, stop: Stop<'_>) -> Result<()> {
        let inside = git.ok(folder, ["rev-parse", "--absolute-git-dir"], stop)?;
        let inside = Path::new(&inside);
        let busy = [
            "index.lock",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "BISECT_LOG",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
        ];
        if busy.iter().any(|one| inside.join(one).exists()) {
            return Ok(());
        }
        let commit = |what: &str| git.maybe(folder, ["rev-parse", "-q", "--verify", what], stop);
        // Without a branch, somebody looks at one commit, and that is what they want to see.
        if git
            .maybe(folder, ["symbolic-ref", "-q", "HEAD"], stop)?
            .is_none()
        {
            return Ok(());
        }
        let Some(there) = commit("@{upstream}^{commit}")? else {
            return Ok(());
        };
        let here = commit("HEAD^{commit}")?;
        if here.as_ref() == Some(&there) {
            return Ok(());
        }
        if here.is_some() {
            let behind = ["merge-base", "--is-ancestor", "HEAD", &there];
            if git.maybe(folder, behind, stop)?.is_none() {
                return Ok(());
            }
        }
        let changed = ["status", "--porcelain", "--untracked-files=no"];
        if !git.ok(folder, changed, stop)?.is_empty() {
            return Ok(());
        }
        // Git looks once more by itself, and does nothing if it would write over something. That
        // is no reason to complain: the news are here, and they decide when to take them.
        git.maybe(folder, ["merge", "--ff-only", "--quiet", &there], stop)?;
        Ok(())
    }

    fn mine(git: &Git, folder: &Path, stop: Stop<'_>) -> Result<Mine> {
        let has_head = git
            .maybe(folder, ["rev-parse", "-q", "--verify", "HEAD"], stop)?
            .is_some();
        let mut args = vec!["rev-list", "--count", "--branches"];
        args.extend(has_head.then_some("HEAD"));
        args.extend(["--not", "--remotes=origin"]);
        let commits = git.ok(folder, args, stop)?;
        let stashes = git.ok(folder, ["stash", "list", "--format=%H"], stop)?;
        Ok(Mine {
            commits: commits.parse().unwrap_or_default(),
            files: changed(git, folder, "--untracked-files=all", stop)?,
            stashes: stashes.lines().count(),
        })
    }

    /// Everything that is nowhere else, as strictly as it gets. For when it is about to go: also
    /// what was committed once and thrown away, what Git was told to ignore, and other checkouts
    /// that use this one.
    fn only_here(git: &Git, folder: &Path, stop: Stop<'_>) -> Result<usize> {
        let args = [
            "rev-list",
            "--count",
            "--all",
            "--reflog",
            "--not",
            "--remotes=origin",
        ];
        let commits = git.ok(folder, args, stop)?;
        let commits: usize = commits.parse().unwrap_or(1);
        let list = [
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
        ];
        let files = names(&git.run(folder, list, &[], stop, &|_| {})?)?.len();
        let inside = git.ok(folder, ["rev-parse", "--absolute-git-dir"], stop)?;
        let inside = Path::new(&inside);
        let others = ["modules", "worktrees"]
            .iter()
            .filter(|one| inside.join(one).exists());
        // One that is a file only points to where everything really is.
        let elsewhere = usize::from(!folder.join(".git").is_dir());
        Ok(commits + files + others.count() + elsewhere)
    }

    /// Puts what was not pushed on the server, for their other computers. Their index, their
    /// branches and their files stay as they are.
    fn save(
        &self,
        git: &Git,
        node: &NodeId,
        folder: &Path,
        mine: &Mine,
        stop: Stop<'_>,
    ) -> Result<Saved> {
        let inside = git.ok(folder, ["rev-parse", "--absolute-git-dir"], stop)?;
        let inside = Path::new(&inside);
        let note = inside.join("nodeblack.json");
        let mut sent: BTreeMap<String, String> = fs::read(&note)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let head = git.maybe(
            folder,
            ["rev-parse", "-q", "--verify", "HEAD^{commit}"],
            stop,
        )?;
        let on = git.maybe(folder, ["symbolic-ref", "-q", "--short", "HEAD"], stop)?;
        let (Some(head), Some(on)) = (head, on) else {
            return Ok(Saved::Nothing);
        };
        let ahead = ["rev-list", "--count", "HEAD", "--not", "--remotes=origin"];
        let ahead = git.ok(folder, ahead, stop)? != "0";
        let address = format!("{}/unfinished", self.address(node));
        let place = format!("refs/heads/{}/{on}", plain(&self.how.device));
        let push = |what: &str| {
            let to = format!("+{what}:{place}");
            git.ok(
                folder,
                ["push", "--quiet", "--no-verify", &address, &to],
                stop,
            )
        };
        let write = |sent: &BTreeMap<String, String>| {
            let text = serde_json::to_vec(sent).unwrap_or_default();
            fs::write(&note, text).map_err(disk(&note))
        };
        if mine.files.is_empty() && !ahead {
            if sent.remove(&place).is_some() {
                push("")?;
                write(&sent)?;
            }
            return Ok(Saved::Nothing);
        }
        let bytes: u64 = mine
            .files
            .iter()
            .filter_map(|file| folder.join(file).symlink_metadata().ok())
            .map(|meta| meta.len())
            .sum();
        if bytes > MUCH {
            return Ok(Saved::TooMuch);
        }
        let mut commit = head.clone();
        if !mine.files.is_empty() {
            // On a copy of their index, so that theirs stays as it is.
            let index = inside.join("nodeblack.index");
            fs::copy(inside.join("index"), &index).map_err(disk(&index))?;
            let env: [(&str, &OsStr); 1] = [("GIT_INDEX_FILE", index.as_os_str())];
            let run = |args: &[&str]| {
                let said = git.run(folder, args, &env, stop, &|_| {})?;
                if said.fine {
                    Ok(said.text())
                } else {
                    Err(said.wrong())
                }
            };
            let tree = run(&["add", "--all"]).and_then(|_| run(&["write-tree"]));
            let _ = fs::remove_file(&index);
            let tree = tree?;
            // The same work as the last time has the same tree on the same commit.
            let last = sent.get(&place).cloned().unwrap_or_default();
            let was = format!("{last}^{{tree}}");
            let was = match last.is_empty() {
                true => None,
                false => git.maybe(folder, ["rev-parse", "-q", "--verify", &was], stop)?,
            };
            let on = format!("{last}^");
            if was.as_ref() == Some(&tree)
                && git
                    .maybe(folder, ["rev-parse", "-q", "--verify", &on], stop)?
                    .as_ref()
                    == Some(&head)
            {
                return Ok(Saved::Yes);
            }
            let who: Vec<(&str, &OsStr)> = [
                ("GIT_AUTHOR_NAME", &*self.how.device),
                ("GIT_COMMITTER_NAME", &*self.how.device),
                ("GIT_AUTHOR_EMAIL", "node.black@localhost"),
                ("GIT_COMMITTER_EMAIL", "node.black@localhost"),
            ]
            .map(|(name, value)| (name, OsStr::new(value)))
            .to_vec();
            let words = format!("Not finished, on {}", self.how.device);
            let args = ["commit-tree", &tree, "-p", &head, "-m", &words];
            let said = git.run(folder, args, &who, stop, &|_| {})?;
            if !said.fine {
                return Err(said.wrong());
            }
            commit = said.text();
        }
        if sent.get(&place) != Some(&commit) {
            push(&commit)?;
            sent.insert(place, commit);
            write(&sent)?;
        }
        Ok(Saved::Yes)
    }
}

/// Whether what was not pushed is on the server, for its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Saved {
    Nothing,
    Yes,
    TooMuch,
}

type Stop<'a> = &'a dyn Fn() -> bool;

/// The names in what `git status -z` says.
fn names(said: &Said) -> Result<Vec<String>> {
    if !said.fine {
        return Err(said.wrong());
    }
    let mut out = Vec::new();
    let mut parts = said.out.split(|byte| *byte == 0);
    while let Some(part) = parts.next() {
        let Some((what, name)) = part.split_at_checked(3) else {
            continue;
        };
        if what.contains(&b'R') || what.contains(&b'C') {
            // The next one is what it was called before.
            parts.next();
        }
        out.push(String::from_utf8_lossy(name).into_owned());
    }
    Ok(out)
}

fn changed(git: &Git, folder: &Path, how: &str, stop: Stop<'_>) -> Result<Vec<String>> {
    names(&git.run(
        folder,
        ["status", "--porcelain", "-z", how],
        &[],
        stop,
        &|_| {},
    )?)
}

/// How far a clone is, out of what Git says about it: `Receiving objects:  42% (420/1000)`.
fn percent(line: &str) -> Option<u8> {
    let (what, rest) = line.split_once(':')?;
    let part: u32 = rest.trim().split_once('%')?.0.trim().parse().ok()?;
    // Bringing it here takes longest, and then the files are written.
    let all = match what.trim() {
        "Receiving objects" => part * 8 / 10,
        "Resolving deltas" => 80 + part / 10,
        "Updating files" => 90 + part / 10,
        _ => return None,
    };
    u8::try_from(all).ok()
}

/// The name of a device, as part of the name of a branch.
fn plain(name: &str) -> String {
    let fine = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    let name: String = name.chars().map(fine).collect();
    let parts: Vec<&str> = name.split('-').filter(|part| !part.is_empty()).collect();
    match parts.is_empty() {
        true => "computer".into(),
        false => parts.join("-"),
    }
}

impl OwnWay for Checkouts {
    fn kind(&self) -> &str {
        KIND
    }

    fn step(
        &self,
        node: &NodeId,
        folder: &Path,
        stop: &dyn Fn() -> bool,
        say: &dyn Fn(OwnState),
    ) -> Result<OwnState> {
        let git = &self.git()?;
        match Self::look(folder)? {
            There::Nothing => self.clone(git, node, folder, stop, say)?,
            There::Checkout => {}
            There::Else => {
                return Err(Error::refused(
                    "a folder with something else in it is in its place",
                ));
            }
        }
        if !self.is_ours(git, node, folder, stop)? {
            return Err(Error::refused("another repository is in its place"));
        }
        self.settle_in(git, node, folder, stop)?;
        let news = git.ok(folder, ["fetch", "--quiet", "origin"], stop);
        if stop() {
            return Err(offline());
        }
        if news.is_ok() {
            Self::forward(git, folder, stop)?;
        }
        let mine = Self::mine(git, folder, stop)?;
        // Without a connection, what is here is still worth saying.
        let saved = match &news {
            Ok(_) => self.save(git, node, folder, &mine, stop),
            Err(_) => Ok(Saved::Nothing),
        };
        let wrong = news.as_ref().err().or(saved.as_ref().err());
        let trouble = wrong
            .filter(|e| !matches!(e, Error::Unavailable { .. }))
            .map(ToString::to_string);
        let on = git.maybe(folder, ["symbolic-ref", "-q", "--short", "HEAD"], stop)?;
        Ok(OwnState {
            unsent: mine.count(),
            moving: None,
            trouble,
            about: json!({
                "branch": on,
                "commits": mine.commits,
                "files": mine.files.len(),
                "stashes": mine.stashes,
                "saved": match saved {
                    Ok(Saved::Yes) => json!(true),
                    Ok(Saved::TooMuch) => json!("too much"),
                    _ => json!(false),
                },
            }),
        })
    }

    fn leave(&self, node: &NodeId, folder: &Path) -> Result<usize> {
        let go_on: Stop<'_> = &|| false;
        // Whatever cannot be looked at stays, and that is one thing.
        let Ok(git) = &self.git() else { return Ok(1) };
        match Self::look(folder)? {
            There::Nothing => return Ok(0),
            There::Checkout => {}
            There::Else => return Ok(1),
        }
        if !self.is_ours(git, node, folder, go_on).unwrap_or(false) {
            return Ok(1);
        }
        let here = |at: &Path| Self::only_here(git, at, go_on).unwrap_or(1);
        let mine = here(folder);
        if mine > 0 {
            return Ok(mine);
        }
        // Out of the way first and then once more, because somebody can save something in this
        // very moment.
        let aside = Self::aside(folder, &format!("leaving-{node}"))?;
        fs::rename(folder, &aside).map_err(disk(folder))?;
        let mine = here(&aside);
        if mine > 0 {
            fs::rename(&aside, folder).map_err(disk(folder))?;
            Self::tidy(folder);
            return Ok(mine);
        }
        let done = fs::remove_dir_all(&aside).map_err(disk(&aside));
        Self::tidy(folder);
        done.map(|()| 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_a_clone_is() {
        let of = |line| percent(line);
        assert_eq!(
            of("Receiving objects:  50% (5/10), 1.2 MiB | 3 MiB/s"),
            Some(40)
        );
        assert_eq!(of("Resolving deltas: 100% (3/3), done."), Some(90));
        assert_eq!(of("Updating files: 100% (9/9)"), Some(100));
        assert_eq!(of("remote: Counting objects: 100% (9/9)"), None);
        assert_eq!(of("Cloning into 'boats'..."), None);
    }

    #[test]
    fn a_device_is_part_of_the_name_of_a_branch() {
        assert_eq!(plain("Sam's MacBook Pro"), "Sam-s-MacBook-Pro");
        assert_eq!(plain("../..~^:"), "computer");
        assert_eq!(plain("büro"), "b-ro");
    }
}
