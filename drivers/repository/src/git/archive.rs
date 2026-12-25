//! A commit as one file to download.

use super::run::{LONG, Stream, joined};
use super::{Id, Repo, RepoPath, Result};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

/// What kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// `.zip`
    Zip,
    /// `.tar.gz`
    TarGz,
    /// `.tar`
    Tar,
}

impl Format {
    /// The ending of the file's name.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
            Self::Tar => "tar",
        }
    }
}

/// An archive that is being made. Read it to the end.
pub struct Archive {
    stream: Option<Stream>,
}

impl Read for Archive {
    /// If Git fails halfway, the last read fails. An archive that was cut short
    /// is never taken for a whole one.
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let Some(stream) = &mut self.stream else {
            return Ok(0);
        };
        let read = stream.read(into)?;
        if read == 0 && !into.is_empty() {
            let over = self.stream.take().map(Stream::finish);
            over.transpose().map_err(io::Error::other)?;
        }
        Ok(read)
    }
}

impl Repo {
    /// Everything at a commit, or everything in one folder, inside a folder
    /// called `name`.
    pub fn archive(&self, at: Id, path: &RepoPath, name: &str, format: Format) -> Result<Archive> {
        // Git goes through everything there is, also to find a single folder.
        let objects = self.objects();
        if let Ok(top) = objects.top(at) {
            objects.few_enough(Id::empty_folder(), top)?;
        }
        let mut run = self.run("archive").within(LONG);
        // Before 2.38, Git needed a program called gzip.
        run = run.needs(2, 38).arg(joined("--format=", format.ending()));
        run = run.arg(joined("--prefix=", format!("{}/", name.replace('/', "-"))));
        run = run.arg(at.to_string());
        if !path.is_top() {
            self.entry(at, path)?;
            run = run.arg("--").arg(path.as_arg());
        }
        let stream = Some(run.stream()?);
        Ok(Archive { stream })
    }
}
