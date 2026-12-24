//! Real repositories, made with the `git` on this computer.

#![allow(dead_code, reason = "every test file uses a part of this")]

pub mod web;

use nbk_repository::git::*;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use tempfile::TempDir;

/// A folder to work in, thrown away at the end.
pub struct Lab {
    folder: TempDir,
}

/// What a command said, if it went well.
pub fn text(output: Output) -> String {
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{}: {said}", output.status);
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

/// Someone's own Git, with none of this computer's settings.
pub fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("GIT_")) {
        git.env_remove(name);
    }
    git.current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "Sam")
        .env("GIT_AUTHOR_EMAIL", "sam@example.com")
        .env("GIT_COMMITTER_NAME", "Sam")
        .env("GIT_COMMITTER_EMAIL", "sam@example.com")
        .stdin(Stdio::null());
    git
}

pub fn person(name: &str) -> Person {
    Person {
        name: name.into(),
        email: format!("{}@example.com", name.to_lowercase()),
        time: 1_800_000_000,
        offset: -300,
    }
}

pub fn path(text: &str) -> RepoPath {
    text.parse().unwrap()
}

impl Lab {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        Self { folder }
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// An ordinary checkout, as people have on their computers.
    pub fn work(&self, name: &str) -> Work {
        let folder = self.at(name);
        std::fs::create_dir(&folder).unwrap();
        let work = Work { folder };
        work.git(["init", "-q", "-b", "main"]);
        work
    }

    /// An empty repository of ours.
    pub fn empty(&self, name: &str) -> Arc<Repo> {
        Arc::new(Git::default().make(&self.at(name), "main").unwrap())
    }

    /// A repository of ours with everything a checkout has.
    pub fn import(&self, name: &str, from: &Work) -> Arc<Repo> {
        Arc::new(Git::default().import(&from.folder, &self.at(name)).unwrap())
    }
}

/// A checkout.
pub struct Work {
    pub folder: PathBuf,
}

impl Work {
    pub fn git<A: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = A>) -> String {
        text(git(&self.folder).args(args).output().unwrap())
    }

    pub fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        let file = self.folder.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contents).unwrap();
    }

    /// Commits everything. Commits count up in time, so their order is clear.
    pub fn commit(&self, message: &str) -> Id {
        let count = self
            .git(["rev-list", "--all", "--count"])
            .parse::<i64>()
            .unwrap_or(0);
        self.commit_at(message, 1_700_000_000 + count * 60)
    }

    pub fn commit_at(&self, message: &str, time: i64) -> Id {
        self.git(["add", "-A"]);
        let time = format!("{time} +0100");
        let mut commit = git(&self.folder);
        commit
            .env("GIT_AUTHOR_DATE", &time)
            .env("GIT_COMMITTER_DATE", &time);
        text(
            commit
                .args([
                    "commit",
                    "-q",
                    "--allow-empty",
                    "--allow-empty-message",
                    "-m",
                    message,
                ])
                .output()
                .unwrap(),
        );
        self.id("HEAD")
    }

    /// Writes one file and commits it.
    pub fn save(&self, name: &str, contents: impl AsRef<[u8]>, message: &str) -> Id {
        self.write(name, contents);
        self.commit(message)
    }

    pub fn id(&self, name: &str) -> Id {
        self.git(["rev-parse", "--verify", name]).parse().unwrap()
    }
}

/// Git's own answer about one of our repositories.
pub fn ask<A: AsRef<OsStr>>(repo: &Repo, args: impl IntoIterator<Item = A>) -> String {
    text(git(repo.folder()).args(args).output().unwrap())
}

/// Nothing missing, nothing damaged.
pub fn whole(repo: &Repo) {
    assert_eq!(repo.check().unwrap(), Vec::<String>::new());
}

/// Numbers that look random and are the same every time.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, sides: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % sides
    }
}
