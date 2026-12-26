//! Reading what is over there.
//!
//! Whoever opens a file gets it as it comes, also from the middle. Something that
//! a driver looks into, such as a picture that is made smaller, is brought here
//! once and stays for a while, because it is asked for again and again.

use super::{Lane, Way, silent};
use crate::contents::{Slowly, Waiting};
use crate::drivers::Work;
use crate::host::for_driver;
use crate::{Inner, hold, stored};
use nbk_core::{Bytes, Error, NodeId, Result, Time};
use nbk_driver::{Blob, Body, Stream};
use nbk_store::{Held, Keep, Lies};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio::runtime::Handle;

/// Versions that the other server keeps, by the mark or the hash of what is in
/// them. They go with their node.
const WAS: &str = "away-was";

/// The largest file that is brought here for a driver to look into. It is what one
/// takes apart at most. Of anything larger it reads the part it needs.
const LARGEST: u64 = 64 << 20;
/// How much of that stays, and for how long after it was used.
const ROOM: u64 = 1 << 30;
const STAYS: Time = 60 * 60 * 1000;

/// An older version, on a server that keeps them.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Was {
    root: NodeId,
    at: String,
    version: String,
}

/// Files that were brought here to be looked into.
#[derive(Default)]
pub(crate) struct Cached {
    all: Mutex<HashMap<String, (Held, Time)>>,
    /// One turn for each that is on its way.
    coming: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl Cached {
    fn find(&self, id: &str, now: Time) -> Option<Held> {
        let mut all = hold(&self.all);
        let (held, used) = all.get_mut(id)?;
        *used = now;
        Some(held.clone())
    }

    fn keep(&self, id: &str, held: &Held, now: Time) {
        let mut all = hold(&self.all);
        all.insert(id.to_owned(), (held.clone(), now));
        all.retain(|_, (_, used)| now - *used < STAYS);
        let mut total: u64 = all.values().map(|(held, _)| held.blob().bytes).sum();
        while total > ROOM && all.len() > 1 {
            let oldest = all.iter().min_by_key(|(_, (_, used))| *used);
            let Some(id) = oldest.map(|(id, _)| id.clone()) else {
                return;
            };
            if let Some((held, _)) = all.remove(&id) {
                total -= held.blob().bytes;
            }
        }
    }

    /// Lets go of what nobody used for a while.
    pub fn tidy(&self, now: Time) {
        hold(&self.all).retain(|_, (_, used)| now - *used < STAYS);
    }
}

/// Bytes from over there, with the place in the line that they take up.
struct Coming {
    from: Stream,
    _way: Way,
}

impl AsyncRead for Coming {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.from).poll_read(cx, into)
    }
}

impl Inner {
    /// Where some contents of a node are over there: the connected folder, the way
    /// from it, and the version.
    pub(super) fn lies_there(
        &self,
        node: &NodeId,
        blob: &str,
    ) -> Result<Option<(NodeId, String, String)>> {
        let known = self.known_there(node)?.and_then(|known| known.file);
        if let Some(file) = known.filter(|file| file.is(blob) && !file.version.is_empty()) {
            let way = self.way_there(node)?;
            return Ok(way.map(|(root, at)| (root, at, file.version)));
        }
        let was = self.storage.kept(WAS, blob).map_err(|e| self.wrong(e))?;
        let was = was.filter(|was| was.owner.as_deref() == Some(node.as_str()));
        let was: Option<Was> = was.map(|was| super::read(was.value)).transpose()?;
        Ok(was.map(|was| (was.root, was.at, was.version)))
    }

    /// Remembers where a version of a file is, on a server that keeps them all.
    pub(super) fn write_was(
        &self,
        node: &NodeId,
        blob: &str,
        (root, at): (&NodeId, &str),
        version: &str,
    ) -> Result<()> {
        let was = Was {
            root: root.clone(),
            at: at.to_owned(),
            version: version.to_owned(),
        };
        self.keep_away(vec![Keep {
            kind: WAS.into(),
            key: blob.to_owned(),
            owner: Some(node.to_string()),
            value: Some(super::write(&was)?),
        }])
    }

    /// Opens contents that are over there. `None` if nobody knows where.
    async fn open_there(
        &self,
        node: &NodeId,
        blob: &Blob,
        from: u64,
        lane: Lane,
    ) -> Result<Option<Body>> {
        let Some((root, at, version)) = self.lies_there(node, &blob.id)? else {
            return Ok(None);
        };
        let way = self.way_to(&root, lane).await?;
        let there = way.there()?;
        let read = there.read(&way.cx, &at, &version, from.min(blob.bytes));
        let answer = match tokio::time::timeout(self.patience, read).await {
            Ok(answer) => answer.map_err(Error::from),
            Err(_) => Err(silent()),
        };
        // One more than there should be is enough to see that it is something else, and
        // a server that never stops does not fill the disk here.
        let most = blob.bytes.saturating_sub(from) + 1;
        match self.hear_back(&way, answer) {
            Ok(body) => Ok(Some(Body {
                bytes: body.bytes,
                from: Box::new(Coming {
                    from: Box::new(body.from.take(most)),
                    _way: way,
                }),
            })),
            Err(Error::Conflict { .. } | Error::NotFound { .. }) => {
                // Somebody changed it there. The tree hears of it in a moment.
                if let Some(folder) = self.known_there(node)?.map(|known| known.folder) {
                    self.look_soon(&folder);
                }
                let what = self.place(node)?.1.name;
                Err(Error::Conflict {
                    what,
                    current: None,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// The contents of a node after so many bytes, wherever they are.
    pub fn bytes_of(&self, node: &NodeId, blob: &Blob, from: u64, work: &Work) -> Result<Bytes> {
        let here = match from {
            // From the start, damage is noticed.
            0 => self.storage.read_blob(&blob.id),
            from => self.storage.read_blob_from(&blob.id, from),
        };
        let missing = match here {
            Ok(bytes) => return Ok(bytes),
            Err(e) => e,
        };
        if let Some(bytes) = self.brought_lately(&blob.id, from)? {
            return Ok(bytes);
        }
        let open = async { Ok(self.open_there(node, blob, from, Lane::Front).await) };
        // Standing in line comes on top of waiting for the server.
        match work.ask(self.patience + super::IN_LINE, "the server", open)?? {
            Some(body) => Ok(Box::new(Slowly {
                from: body.from,
                patience: self.patience,
                runtime: Handle::current(),
            })),
            None if self.is_kept_nowhere(node, &blob.id)? => {
                Err(Error::not_found("a copy of that version"))
            }
            None => Err(self.wrong(missing)),
        }
    }

    /// Contents that are on another server and were brought here a moment ago.
    pub fn brought_lately(&self, blob: &str, from: u64) -> Result<Option<Bytes>> {
        let Some(held) = self.away.cached.find(blob, (self.clock)()) else {
            return Ok(None);
        };
        let bytes = self.storage.read_blob_from(&held.blob().id, from);
        bytes.map(Some).map_err(|e| self.wrong(e))
    }

    /// Looks into the folder of a file that was not what it should be. `None` if
    /// that finds nothing new.
    pub fn look_at_it_again(&self, node: &NodeId, was: &Blob, work: &Work) -> Result<Option<Blob>> {
        let Some(known) = self.known_there(node)? else {
            return Ok(None);
        };
        self.look_into(&known.folder, Lane::Front, work)?;
        self.not_gone(node)?;
        let now = self.storage.contents(node.as_str());
        let now = now.map_err(|e| self.wrong(e))?.it;
        Ok(now.filter(|now| now.id != was.id))
    }

    /// An error if something turned out to be gone over there.
    fn not_gone(&self, node: &NodeId) -> Result<()> {
        let (place, entry) = self.place(node)?;
        match place.in_trash() {
            Some(_) => Err(Error::not_found(entry.name)),
            None => Ok(()),
        }
    }

    /// Whether some contents were over there, and nobody kept them.
    pub(super) fn is_kept_nowhere(&self, node: &NodeId, blob: &str) -> Result<bool> {
        let all = self.storage.versions(node.as_str());
        let all = all.map_err(|e| self.wrong(e))?;
        let mut its = all.iter().filter(|version| version.blob.id == blob);
        Ok(its.any(|version| version.lies != Lies::Here))
    }

    /// Whether contents are only over there, so that reading them costs something.
    /// Not if they were brought here a moment ago.
    pub fn is_only_there(&self, node: &NodeId, blob: &str) -> bool {
        self.storage.blob_size(blob).is_err()
            && self.away.cached.find(blob, (self.clock)()).is_none()
            && self.is_kept_nowhere(node, blob).unwrap_or(false)
    }

    /// Whether words are looked for in a file that is over there.
    pub fn is_searched_there(&self, node: &NodeId, bytes: u64) -> bool {
        /// The largest file that is read for that.
        const LARGEST: u64 = 8 << 20;
        let Ok((place, _)) = self.place(node) else {
            return false;
        };
        bytes <= LARGEST
            && place
                .root_away()
                .is_some_and(|root| self.reads_inside(root))
    }

    /// The same as [`bytes_of`](Inner::bytes_of) for a driver, which must not
    /// wait on its thread.
    pub async fn body_of(&self, node: &NodeId, blob: &Blob, from: u64) -> nbk_driver::Result<Body> {
        let left = Some(blob.bytes.saturating_sub(from));
        let here = |id: &str| match from {
            0 => self.storage.read_blob(id),
            from => self.storage.read_blob_from(id, from),
        };
        let body = |bytes: Bytes| Body {
            bytes: left,
            from: Box::new(Waiting(bytes)),
        };
        let missing = match here(&blob.id) {
            Ok(bytes) => return Ok(body(bytes)),
            Err(e) => e,
        };
        if self
            .lies_there(node, &blob.id)
            .map_err(for_driver)?
            .is_none()
        {
            return Err(for_driver(self.wrong(missing)));
        }
        if blob.bytes > LARGEST {
            let open = self.open_there(node, blob, from, Lane::Front).await;
            let gone = || nbk_driver::Error::not_found("a copy of that version");
            return open.map_err(for_driver)?.ok_or_else(gone);
        }
        // On its own, so that it arrives even if nobody has the patience for all of
        // it. Whoever asks the next time finds it here.
        let (tree, node, blob) = (self.arc(), node.clone(), blob.clone());
        let coming = move || tree.bring(&node, &blob, Lane::Front, &Work::new());
        let coming = tokio::task::spawn_blocking(coming).await;
        let held = coming.map_err(|e| nbk_driver::Error::broken(e.to_string()))?;
        let id = held.map_err(for_driver)?.blob().id.clone();
        here(&id).map(body).map_err(|e| for_driver(self.wrong(e)))
    }

    /// Brings contents here, all of them, and keeps them for a while.
    pub(super) fn bring(
        &self,
        node: &NodeId,
        blob: &Blob,
        lane: Lane,
        work: &Work,
    ) -> Result<Held> {
        let cached = &self.away.cached;
        let turn = hold(&cached.coming)
            .entry(blob.id.clone())
            .or_default()
            .clone();
        let _one = hold(&turn);
        if let Some(held) = cached.find(&blob.id, (self.clock)()) {
            return Ok(held);
        }
        let brought = self.bring_now(node, blob, lane, work);
        hold(&cached.coming).remove(&blob.id);
        let held = brought?;
        if blob.bytes <= LARGEST {
            cached.keep(&blob.id, &held, (self.clock)());
        }
        Ok(held)
    }

    fn bring_now(&self, node: &NodeId, blob: &Blob, lane: Lane, work: &Work) -> Result<Held> {
        let mut from: Bytes = match self.storage.read_blob(&blob.id) {
            Ok(here) => here,
            Err(_) => {
                let open = async { Ok(self.open_there(node, blob, 0, lane).await) };
                let patience = self.patience + super::IN_LINE;
                let body = work.ask(patience, "the server", open)??;
                let body = body.ok_or_else(|| Error::not_found("a copy of that version"))?;
                Box::new(Slowly {
                    from: body.from,
                    patience: self.patience,
                    runtime: Handle::current(),
                })
            }
        };
        let held = match self.storage.put_blob("contents", &mut from) {
            // It stopped halfway.
            Err(nbk_store::Error::Source { .. }) => return Err(silent()),
            held => held.map_err(|e| self.wrong(e))?,
        };
        if held.blob().bytes != blob.bytes {
            // It is something else by now, or there was more to come.
            let what = stored::id(node.as_str()).and_then(|id| Ok(self.place(&id)?.1.name))?;
            return Err(Error::Conflict {
                what,
                current: None,
            });
        }
        Ok(held)
    }

    /// Reads all of something to the end, for a comparison.
    pub(super) fn hash_there(&self, mut from: impl Read) -> Result<Held> {
        let held = self.storage.put_blob("contents", &mut from);
        held.map_err(|e| self.wrong(e))
    }
}
