//! The Git that is installed, as one of the people uses it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Somebody's copy of a repository.
pub struct Copy {
    folder: PathBuf,
    who: String,
}

impl Copy {
    /// Clones it, or says what Git said.
    pub fn clone(from: &str, to: &Path, who: &str) -> Result<Self, String> {
        let copy = Self {
            folder: to.to_owned(),
            who: who.to_owned(),
        };
        std::fs::create_dir(to).unwrap();
        let out = copy.run(&["clone", "--quiet", from, "."]);
        if out.status.success() {
            Ok(copy)
        } else {
            Err(said(&out))
        }
    }

    /// Without the settings of whoever runs the tests. Above all without whatever
    /// keeps their passwords.
    fn run(&self, args: &[&str]) -> Output {
        let mut git = Command::new("git");
        git.current_dir(&self.folder)
            .args(args)
            .stdin(Stdio::null())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "true")
            .env("LC_ALL", "C");
        for role in ["AUTHOR", "COMMITTER"] {
            git.env(format!("GIT_{role}_NAME"), &self.who);
            let email = format!("{}@tidewater.example", self.who);
            git.env(format!("GIT_{role}_EMAIL"), email);
        }
        git.output().expect("Git is installed")
    }

    /// Runs Git, which has to work.
    #[track_caller]
    pub fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "git {args:?}: {}", said(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Runs Git, which must not work, and gives what it said.
    #[track_caller]
    pub fn no(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(!out.status.success(), "git {args:?}: {}", said(&out));
        said(&out)
    }

    /// Changes one file and commits it. Returns the commit.
    #[track_caller]
    pub fn commit(&self, file: &str, text: &str, message: &str) -> String {
        let file = self.folder.join(file);
        std::fs::create_dir_all(file.parent().expect("a folder")).unwrap();
        std::fs::write(file, text).unwrap();
        self.ok(&["add", "."]);
        self.ok(&["commit", "--quiet", "-m", message]);
        self.ok(&["rev-parse", "HEAD"])
    }

    pub fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.folder.join(file)).unwrap()
    }
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&[&out.stdout[..], &out.stderr].concat()).into_owned()
}
