//! Bytes on their way in, from someone who may be slow, may send far too much,
//! or may be gone halfway.

use crate::passing::{Frames, Passing, Seal};
use crate::reply::{Fail, Reply};
use axum::body::Body;
use axum::http::StatusCode;
use bytes::Bytes;
use http_body_util::BodyExt;
use nbk_core::Error;
use std::io::{self, Cursor};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// How long someone may send nothing before we give up on them.
const QUIET: Duration = Duration::from_secs(60);
/// How long the input of an operation may take in all. It is small.
const INPUT: Duration = Duration::from_secs(60);
/// The most the input of an operation may be. Contents are not input.
pub(crate) const LARGEST_INPUT: usize = 16 << 20;
/// Contents up to this size stay in memory. Larger ones go to a file.
const IN_MEMORY: usize = 1 << 20;

/// The body of a request, piece by piece.
pub(crate) struct Arriving(pub(crate) Body);

impl Arriving {
    /// The next piece, or `None` once everything is here.
    pub(crate) async fn next(&mut self) -> Reply<Option<Bytes>> {
        loop {
            let frame = tokio::time::timeout(QUIET, self.0.frame()).await;
            let frame = frame.map_err(|_| {
                let why = "nothing arrived for a while";
                Fail::with(Error::bad_input("body", why), StatusCode::REQUEST_TIMEOUT)
            })?;
            match frame {
                None => return Ok(None),
                Some(Err(_)) => {
                    let why = "broke off before all of it was here";
                    return Err(Error::bad_input("body", why).into());
                }
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
                        return Ok(Some(data));
                    }
                }
            }
        }
    }

    /// All of it, for something that is small. It is held in memory, so whoever
    /// sends it decides how much that may be.
    pub(crate) async fn small(mut self, most: usize) -> Reply<Vec<u8>> {
        let all = async {
            let mut out = Vec::new();
            while let Some(piece) = self.next().await? {
                if out.len() + piece.len() > most {
                    let why = format!("is larger than {most} bytes");
                    let error = Error::bad_input("body", why);
                    return Err(Fail::with(error, StatusCode::PAYLOAD_TOO_LARGE));
                }
                out.extend_from_slice(&piece);
            }
            Ok(out)
        };
        let done = tokio::time::timeout(INPUT, all).await;
        done.unwrap_or_else(|_| {
            let error = Error::bad_input("body", "took too long");
            Err(Fail::with(error, StatusCode::REQUEST_TIMEOUT))
        })
    }

    /// All of it, however large. The core only hears about it once it is here,
    /// so nobody can make it wait by sending slowly.
    pub(crate) async fn hold(mut self, folder: &Path, seal: &Seal) -> Reply<Held> {
        let mut memory = Vec::new();
        while let Some(piece) = self.next().await? {
            memory.extend_from_slice(&piece);
            if memory.len() > IN_MEMORY {
                return self.hold_in_file(memory, folder, seal).await;
            }
        }
        Ok(Held::Memory(memory))
    }

    async fn hold_in_file(mut self, first: Vec<u8>, folder: &Path, seal: &Seal) -> Reply<Held> {
        let folder = folder.to_owned();
        // It has no name, so it is gone with us, whatever happens.
        let file = crate::wait(move || tempfile::tempfile_in(folder)).await?;
        let mut file = tokio::fs::File::from_std(file.map_err(disk)?);
        // Nobody else can name it, so whose it is does not matter.
        let mut frames = Frames::after(seal, "", 0);
        let mut long = first.len() as u64;
        let sealed = frames.add(&first).map_err(disk)?;
        file.write_all(&sealed).await.map_err(disk)?;
        while let Some(piece) = self.next().await? {
            long += piece.len() as u64;
            let sealed = frames.add(&piece).map_err(disk)?;
            file.write_all(&sealed).await.map_err(disk)?;
        }
        let sealed = frames.rest().map_err(disk)?;
        file.write_all(&sealed).await.map_err(disk)?;
        file.flush().await.map_err(disk)?;
        let (file, seal) = (file.into_std().await, seal.clone());
        let file = crate::wait(move || Passing::open(&seal, "", file, long)).await?;
        Ok(Held::File(file.map_err(disk)?))
    }
}

/// Contents that arrived in full.
pub(crate) enum Held {
    /// Short ones.
    Memory(Vec<u8>),
    /// Long ones, from the start.
    File(Passing),
}

impl Held {
    /// Whether there is nothing in it.
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Memory(all) if all.is_empty())
    }

    /// For the core to read.
    pub(crate) fn read(self) -> nbk_core::Bytes {
        match self {
            Self::Memory(all) => Box::new(Cursor::new(all)),
            Self::File(file) => Box::new(file),
        }
    }
}

/// What a failed write means to whoever sent the bytes.
pub(crate) fn disk(e: io::Error) -> Fail {
    let full = [io::ErrorKind::StorageFull, io::ErrorKind::QuotaExceeded];
    if full.contains(&e.kind()) {
        let what = "the server".into();
        return Error::Full { what }.into();
    }
    Error::broken(format!("an upload could not be kept: {e}")).into()
}
