//! Making repositories, empty or from another one.

use super::run::LONG;
use super::{Error, Git, Repo, Result, Tidy};
use gix_object::bstr::ByteSlice;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// What comes along. Not the names a clone keeps for branches elsewhere, nor
/// what other programs hide in there.
const KEPT: [&str; 3] = ["refs/heads/", "refs/tags/", "refs/notes/"];

pub(super) fn make(git: &Git, folder: &Path, main: &str) -> Result<Repo> {
    let folder = std::path::absolute(folder).map_err(|e| Error::disk(folder, &e))?;
    super::refs::full_name(&format!("refs/heads/{main}"))?;
    let made = match std::fs::create_dir(&folder) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let first = std::fs::read_dir(&folder).map(|mut all| all.next().is_none());
            if !first.map_err(|e| Error::disk(&folder, &e))? {
                let name = folder.display().to_string();
                return Err(Error::Taken {
                    by: "something in it".into(),
                    name,
                });
            }
            false
        }
        Err(e) => return Err(Error::disk(&folder, &e)),
    };
    // The next Git may choose other defaults for these two.
    let run = git
        .run("init")
        .env("GIT_DEFAULT_HASH", "sha1")
        .env("GIT_DEFAULT_REF_FORMAT", "files");
    let run = run.args(["--quiet", "--bare", "--template=", "--initial-branch", main]);
    let ready = run.arg(&folder).output().and_then(|_| {
        super::disk::flush_names(
            &folder,
            [folder.join("HEAD"), folder.join("objects/x")].into_iter(),
        )?;
        super::disk::flush(folder.parent().unwrap_or(&folder))?;
        git.open(&folder)
    });
    if ready.is_err() {
        clear(&folder, made);
    }
    ready
}

pub(super) fn beside(git: &Git, other: &Path, folder: &Path) -> Result<Repo> {
    if let Ok(repo) = git.open(folder) {
        return Ok(repo);
    }
    let above = folder.parent().unwrap_or(folder);
    std::fs::create_dir_all(above).map_err(|e| Error::disk(above, &e))?;
    // Made under another name first. Somebody else may be making the same one,
    // and nobody may find it before it can read what the other one has.
    let new = tempfile::Builder::new().prefix("new-").tempdir_in(above);
    let new = new.map_err(|e| Error::disk(above, &e))?;
    let there = new.path().join("repository");
    let made = make(git, &there, "main")?;
    // Whoever is done takes their last branch away. Git keeps the one it thinks
    // people start on, and here nobody starts on any.
    let run = made
        .run("config")
        .args(["receive.denyDeleteCurrent", "ignore"]);
    run.output()?;
    let objects = std::path::absolute(other.join("objects")).map_err(|e| Error::disk(other, &e))?;
    let from = std::path::absolute(folder.join("objects")).map_err(|e| Error::disk(folder, &e))?;
    let file = there.join("objects/info/alternates");
    std::fs::create_dir_all(there.join("objects/info")).map_err(|e| Error::disk(&file, &e))?;
    let written = std::fs::write(&file, format!("{}\n", way(&from, &objects).display()));
    written.map_err(|e| Error::disk(&file, &e))?;
    super::disk::flush(&file)?;
    super::disk::flush_names(&there, std::iter::once(file))?;
    match std::fs::rename(&there, folder) {
        Err(_) if folder.exists() => {}
        moved => moved.map_err(|e| Error::disk(folder, &e))?,
    }
    super::disk::flush(above)?;
    git.open(folder)
}

/// The way from one folder to another without naming what is above both, so that
/// they can be moved together.
fn way(from: &Path, to: &Path) -> std::path::PathBuf {
    let same = from
        .iter()
        .zip(to.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let up = from.iter().skip(same).map(|_| "..".as_ref());
    up.chain(to.iter().skip(same)).collect()
}

pub(super) fn import(git: &Git, from: &Path, folder: &Path) -> Result<Repo> {
    let from = std::path::absolute(from).map_err(|e| Error::disk(from, &e))?;
    let new = !folder.exists();
    let repo = make(git, folder, "main")?;
    let done = fill(&repo, &from);
    if done.is_err() {
        clear(repo.folder(), new);
    }
    done.map(|()| repo)
}

/// Removes what we made in a folder that was missing or empty when we started.
fn clear(folder: &Path, new: bool) {
    if new {
        let _ = std::fs::remove_dir_all(folder);
        return;
    }
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let _ = match entry.file_type() {
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(path),
            _ => std::fs::remove_file(path),
        };
    }
}

fn fill(repo: &Repo, from: &Path) -> Result<()> {
    // The other side is a program of its own, and our settings do not reach it.
    // Reading a folder that belongs to someone else is meant to be safe.
    let program = repo
        .git
        .program
        .display()
        .to_string()
        .replace('\'', "'\\''");
    let other = format!("'{program}' -c safe.directory='*' upload-pack");
    let ask = |name| {
        repo.run(name)
            .within(LONG)
            .arg(format!("--upload-pack={other}"))
    };
    let out = ask("ls-remote")
        .args(["--symref", "--"])
        .arg(from)
        .output()?;
    let (mut head, mut points, mut there) = (None, None, BTreeMap::new());
    for line in out.lines() {
        let Some((what, name)) = line.split_once_str(b"\t") else {
            continue;
        };
        let (what, name) = (what.to_str_lossy(), name.to_str_lossy());
        if name == "HEAD" {
            match what.strip_prefix("ref: refs/heads/") {
                Some(branch) => head = Some(branch.to_owned()),
                None => points = Some(what.into_owned()),
            }
        } else if KEPT.iter().any(|k| name.starts_with(k)) && !name.ends_with("^{}") {
            there.insert(name.into_owned(), what.into_owned());
        }
    }
    let kept = KEPT.map(|k| format!("+{k}*:{k}*"));
    let fetch = ask("fetch").args(["--quiet", "--no-tags", "--no-write-fetch-head", "--"]);
    let fetched = fetch.arg(from).args(kept).output();

    // Two things can keep a name from coming along: a source without its whole
    // history, and two names that are one file on this disk. Depending on its
    // version, Git says nothing, or something about a lock.
    for (name, id) in &there {
        if repo.pointer(name)?.map(|id| id.to_string()).as_ref() == Some(id) {
            continue;
        }
        let mut others = super::refs::Known::default();
        let rest = there.keys().filter(|other| *other != name);
        rest.for_each(|other| others.add(other));
        let why = match others.alike(name) {
            Some(other) => format!("this disk cannot keep {name} and {other} apart"),
            None => {
                fetched?;
                format!("{name} did not come along. Is the history there complete?")
            }
        };
        return Err(Error::Git {
            what: "the import".into(),
            why,
        });
    }
    fetched?;
    let branch = |name: &str| there.get(&format!("refs/heads/{name}"));
    let main = head.or_else(|| {
        // Nothing says which branch is the main one. Look for one that is at
        // the same commit, and prefer the usual names.
        let usual = ["main", "master"].map(str::to_owned).into_iter();
        let others = there
            .keys()
            .filter_map(|n| n.strip_prefix("refs/heads/"))
            .map(str::to_owned);
        let all: Vec<_> = usual
            .chain(others)
            .filter(|n| branch(n).is_some())
            .collect();
        let same = all
            .iter()
            .find(|n| points.is_some() && branch(n) == points.as_ref());
        same.or(all.first()).cloned()
    });
    if let Some(main) = main {
        repo.set_default_branch(&main)?;
    }
    repo.run("pack-refs").arg("--all").output()?;
    repo.tidy(Tidy::Quick)?;
    let all = ["objects/pack/x", "objects/info/x", "packed-refs"].map(|f| repo.folder.join(f));
    super::disk::flush_names(&repo.folder, all.into_iter())
}
