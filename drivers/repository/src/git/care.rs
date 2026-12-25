//! Keeping a repository fast and whole.

use super::run::{LONG, joined};
use super::{Error, Repo, Result, disk};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How thoroughly to tidy up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tidy {
    /// After pushes. Takes about as long as the pushes did.
    Quick,
    /// Now and then. Goes through everything.
    Full,
}

impl Repo {
    /// Puts packs together and notes down how history hangs together, which is
    /// what keeps long histories fast. Nothing is thrown away: commits that no
    /// branch leads to stay, because undoing something may need them.
    ///
    /// Every push adds a pack, so call this after some dozens of them. People
    /// can use the repository in the meantime.
    pub fn tidy(&self, how: Tidy) -> Result<()> {
        let repack = self.run("repack").within(LONG).args(["-d", "--quiet"]);
        match how {
            Tidy::Quick => repack.args(["--geometric=2", "--write-midx"]),
            // Git would throw away what no branch leads to after two weeks.
            Tidy::Full => repack
                .needs(2, 41)
                .args(["--cruft", "--cruft-expiration=never", "-a"]),
        }
        .output()?;
        if how == Tidy::Full {
            self.run("pack-refs").within(LONG).arg("--all").output()?;
        }
        let graph = self
            .run("commit-graph")
            .within(LONG)
            .args(["write", "--reachable"]);
        let graph = graph.args(["--changed-paths", "--no-progress"]);
        graph
            .arg(if how == Tidy::Full {
                "--split=replace"
            } else {
                "--split"
            })
            .output()?;
        let packs = [
            "objects/pack/x",
            "objects/info/commit-graphs/x",
            "packed-refs",
        ];
        let packs = packs.map(|file| self.folder.join(file));
        disk::flush_names(&self.folder, packs.into_iter())
    }

    /// Reads everything and checks that nothing is missing or damaged. Gives
    /// what is wrong, in Git's words.
    pub fn check(&self) -> Result<Vec<String>> {
        let run = self
            .run("fsck")
            .within(LONG)
            .args(["--full", "--no-dangling", "--no-progress"]);
        let mut stream = run.stream()?;
        let mut out = String::new();
        let read = stream.read_to_string(&mut out);
        read.map_err(|e| Error::disk(&self.folder, &e))?;
        // It uses both of its outputs for what it finds.
        let mut wrong: Vec<_> = out.lines().map(str::to_owned).collect();
        match stream.finish() {
            Err(Error::Git { why, .. }) => wrong.extend(why.split("; ").map(str::to_owned)),
            over => drop(over?),
        }
        Ok(wrong)
    }

    /// Removes what a crash left behind: lock files, which would keep a branch
    /// from ever changing again, and half-finished objects. Anything younger
    /// than `age` is left alone, since it may be in use.
    pub fn clear_leftovers(&self, age: Duration) -> Result<Vec<PathBuf>> {
        let now = SystemTime::now();
        let mut gone = Vec::new();
        self.walk(&self.folder, &mut |path, about| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let inside = path.strip_prefix(&self.folder).unwrap_or(path);
            let half = inside.starts_with("objects") && name.starts_with("tmp_");
            if !(half || name.ends_with(".lock") && about.is_file()) {
                return Ok(true);
            }
            let old = about
                .modified()
                .ok()
                .and_then(|then| now.duration_since(then).ok());
            if old.is_some_and(|old| old >= age) {
                let removed = if about.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
                match removed {
                    Ok(()) => gone.push(inside.to_owned()),
                    // Whoever it belonged to was still there, and is done.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(Error::disk(path, &e)),
                }
            }
            Ok(false)
        })?;
        Ok(gone)
    }

    /// How many packs there are. Every push adds one, and
    /// [`tidy`](Repo::tidy) puts them together.
    pub fn packs(&self) -> Result<usize> {
        let mut packs = 0;
        self.walk(&self.folder.join("objects/pack"), &mut |path, _| {
            packs += usize::from(path.extension().is_some_and(|e| e == "pack"));
            Ok(false)
        })?;
        Ok(packs)
    }

    /// How much room it takes on disk.
    pub fn bytes(&self) -> Result<u64> {
        let mut total = 0;
        self.walk(&self.folder, &mut |_, about| {
            total += if about.is_file() { about.len() } else { 0 };
            Ok(true)
        })?;
        Ok(total)
    }

    /// Everything to take along in a backup that Git can read by itself: one
    /// file with all branches and tags. An empty repository has none.
    pub fn bundle(&self, to: &Path) -> Result<()> {
        let to = std::path::absolute(to).map_err(|e| Error::disk(to, &e))?;
        let run = self.run("bundle").within(LONG).args(["create", "--quiet"]);
        run.arg(joined("", &to)).arg("--all").output()?;
        disk::flush(&to)
    }

    /// Visits files and folders. `look` says whether to go into a folder. What
    /// disappears along the way is skipped.
    pub(super) fn walk(
        &self,
        folder: &Path,
        look: &mut dyn FnMut(&Path, &std::fs::Metadata) -> Result<bool>,
    ) -> Result<()> {
        let entries = match std::fs::read_dir(folder) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            entries => entries.map_err(|e| Error::disk(folder, &e))?,
        };
        for entry in entries.flatten() {
            let Ok(about) = entry.metadata() else {
                continue;
            };
            if look(&entry.path(), &about)? && about.is_dir() {
                self.walk(&entry.path(), look)?;
            }
        }
        Ok(())
    }
}
