//! Reading any part of a file that is packed with gzip, such as the end of a
//! `.log.gz`.
//!
//! The first time somebody comes, the file is gone through step by step, and
//! [`Place`]s where reading can begin again are kept in memory. After that a part
//! costs as much as the way from the place before it, however long the file is.
//!
//! They are kept under the hash of the contents, which only comes from a node
//! that the caller can open. So nobody gets at anything through what somebody
//! else has looked at.

use crate::Files;
use nbk_driver::*;
use nbk_formats::Error as Unread;
use nbk_formats::archive::looks_like_tar;
use nbk_formats::lines::{Found, Search};
use nbk_formats::packed::Place;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use tokio::io::AsyncReadExt;
use tokio::sync::Semaphore;
use tokio_util::io::StreamReader;

/// How much of the packed file is gone through at once.
const STEP: u64 = 16 << 20;
/// How much may come out of that before it is an answer. Zeros pack very well.
const COMES_OUT: u64 = 256 << 20;
/// How far the places are apart at first, in what comes out.
const APART: u64 = 4 << 20;
/// How many places one file has at most. Then every second one goes.
const PLACES: usize = 512;
/// How much memory the places of all files take together.
const MOST: usize = 96 << 20;
/// The most packed bytes that are given to the reader at once.
const GIVEN: u64 = 120 << 20;
/// How many read a part, or look through one, at the same time.
const TURNS: usize = 6;

/// The files that somebody looked into. Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct Packs {
    all: Arc<Mutex<Known>>,
    pub(crate) turns: Arc<Semaphore>,
}

impl Default for Packs {
    fn default() -> Self {
        Self {
            all: Arc::default(),
            turns: Arc::new(Semaphore::new(TURNS)),
        }
    }
}

#[derive(Debug, Default)]
struct Known {
    /// By the hash of the contents, each with when it was last asked for.
    all: HashMap<String, (u64, Arc<Pack>)>,
    now: u64,
}

/// One of them.
#[derive(Debug, Default)]
struct Pack {
    /// Whoever goes on with it holds this, and the others wait for what they find.
    way: tokio::sync::Mutex<()>,
    seen: Mutex<Seen>,
}

/// What is known about it so far.
#[derive(Debug, Clone, Default)]
struct Seen {
    /// In order. The last one is where to go on.
    places: Vec<Place>,
    apart: u64,
    /// How much of what is in it can be read.
    reached: u64,
    /// Whether that is all.
    done: bool,
    /// Why it ends too early, if it does.
    wrong: Option<String>,
    /// Whether it is a tar, which is an archive and not one file.
    tar: Option<bool>,
}

/// How far a packed file is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reached {
    /// How much of what is in it can be read.
    pub bytes: u64,
    /// Whether that is all.
    pub done: bool,
    /// How many packed bytes that took, and how many there are.
    pub read: u64,
    pub of: u64,
    /// Why it ends too early, if it does.
    pub wrong: Option<String>,
}

/// A file with one other file packed in it.
#[derive(Debug, Clone)]
pub(crate) struct Gz {
    blob: Blob,
    pack: Arc<Pack>,
}

impl Packs {
    fn of(&self, blob: &Blob) -> Arc<Pack> {
        let mut known = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        known.now += 1;
        let now = known.now;
        let one = known.all.entry(blob.id.clone()).or_default();
        one.0 = now;
        let pack = one.1.clone();
        // Lets go of those that nobody asked for the longest.
        let size = |pack: &Pack| pack.seen().places.iter().map(Place::size).sum::<usize>();
        let mut all: usize = known.all.values().map(|(_, pack)| size(pack)).sum();
        while all > MOST && known.all.len() > 1 {
            let oldest = known.all.iter().min_by_key(|(_, (last, _))| *last);
            let Some(oldest) = oldest.map(|(id, _)| id.clone()) else {
                break;
            };
            if let Some((_, gone)) = known.all.remove(&oldest) {
                all -= size(&gone);
            }
        }
        pack
    }
}

impl Pack {
    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Seen {
    /// The place to start from for what stands at `at`.
    fn before(&self, at: u64) -> Place {
        let after = self.places.partition_point(|place| place.at <= at);
        let place = after.checked_sub(1).and_then(|n| self.places.get(n));
        place.cloned().unwrap_or_else(Place::gzip)
    }

    /// Where the packed bytes end that are needed up to `to`, or `None` if it
    /// takes the rest.
    fn end(&self, to: u64) -> Option<u64> {
        let after = self.places.partition_point(|place| place.at < to);
        self.places.get(after).map(|place| place.packed)
    }

    fn thin(&mut self) {
        while self.places.len() > PLACES {
            let last = self.places.len() - 1;
            let mut n = 0;
            self.places.retain(|_| {
                n += 1;
                n % 2 == 0 || n - 1 == last
            });
            self.apart *= 2;
        }
    }
}

/// The name of what is in a `.gz`.
pub(crate) fn name_in(name: &str) -> &str {
    let bare = name
        .len()
        .checked_sub(3)
        .map(|at| name.split_at_checked(at));
    match bare.flatten() {
        Some((bare, ending)) if ending.eq_ignore_ascii_case(".gz") && !bare.is_empty() => bare,
        _ => "contents",
    }
}

impl Files {
    /// The node's contents, if they are one file packed with gzip.
    pub(crate) async fn gz(&self, cx: &Cx) -> Result<Option<Gz>> {
        let Some((blob, body)) = cx.contents_from(0).await? else {
            return Ok(None);
        };
        let mut start = Vec::new();
        let read = body.from.take(3).read_to_end(&mut start).await;
        read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
        if start != b"\x1f\x8b\x08" {
            return Ok(None);
        }
        let gz = Gz {
            pack: self.packs.of(&blob),
            blob,
        };
        let known = gz.pack.seen().tar;
        let tar = match known {
            Some(tar) => tar,
            None => {
                let start = self.unpacked(cx, &gz, 0, 512).await?;
                let tar = looks_like_tar(&start);
                gz.pack.seen().tar = Some(tar);
                tar
            }
        };
        Ok((!tar).then_some(gz))
    }

    /// Goes on for one step, unless all of it is known, and says how far it is.
    pub(crate) async fn go_on(&self, cx: &Cx, gz: &Gz) -> Result<Reached> {
        let before = gz.pack.seen().reached;
        let _way = gz.pack.way.lock().await;
        // Somebody else may have gone on while this waited.
        if !gz.pack.seen().done && gz.pack.seen().reached == before {
            self.step(cx, gz).await?;
        }
        Ok(gz.reached())
    }

    async fn step(&self, cx: &Cx, gz: &Gz) -> Result<()> {
        let (from, apart) = {
            let seen = gz.pack.seen();
            let from = seen.places.last().cloned();
            (from.unwrap_or_else(Place::gzip), seen.apart.max(APART))
        };
        let mut long = STEP;
        let walked = loop {
            let _turn = self.packs.turns.acquire().await;
            let packed = part(cx, &gz.blob, from.packed, long).await?;
            let last = from.packed + packed.len() as u64 >= gz.blob.bytes;
            let walked = self.reader.walk(packed, &from, last, apart, COMES_OUT);
            match walked.await {
                // Not one place in all of this, so take more.
                Err(Unread::Unsupported { .. }) if !last && long < GIVEN => {
                    long = (long * 2).min(GIVEN);
                }
                walked => break walked?,
            }
        };
        let mut seen = gz.pack.seen();
        seen.apart = apart;
        // Where the last step ended is only worth keeping if it is far enough
        // from the one before.
        let ends = seen.places.len();
        if ends > 1 && seen.places[ends - 1].at - seen.places[ends - 2].at < apart {
            seen.places.pop();
        }
        seen.places.extend(walked.places);
        seen.reached = walked.reached;
        seen.done = walked.done;
        seen.wrong = walked.wrong;
        seen.thin();
        Ok(())
    }

    /// What is in it from `at` on, at most `most` bytes. Nothing means that it
    /// ended before that.
    async fn unpacked(&self, cx: &Cx, gz: &Gz, at: u64, most: usize) -> Result<Vec<u8>> {
        let (place, end, most) = loop {
            {
                let seen = gz.pack.seen();
                if at < seen.reached {
                    let left = usize::try_from(seen.reached - at).unwrap_or(usize::MAX);
                    let most = most.min(left);
                    break (seen.before(at), seen.end(at + most as u64), most);
                }
                if seen.done {
                    return Ok(Vec::new());
                }
            }
            self.go_on(cx, gz).await?;
        };
        let _turn = self.packs.turns.acquire().await;
        let long = end.unwrap_or(gz.blob.bytes) - place.packed;
        let packed = part(cx, &gz.blob, place.packed, long).await?;
        Ok(self.reader.unpack(packed, &place, at, most).await?)
    }

    /// Everything in it from `from` on, unpacked only as fast as it is read.
    pub(crate) fn unpack_from(&self, cx: &Cx, gz: &Gz, from: u64) -> Body {
        let known = gz.reached();
        // Little at first, for whoever wants only that.
        let start = (self.clone(), cx.clone(), gz.clone(), from, 512 << 10);
        let pieces =
            futures_util::stream::try_unfold(start, |(files, cx, gz, at, most)| async move {
                let piece = files.unpacked(&cx, &gz, at, most).await;
                let piece = piece.map_err(|e| io::Error::other(e.to_string()))?;
                if piece.is_empty() {
                    // Damage is never taken for the real end.
                    return match gz.reached().wrong {
                        Some(why) => Err(io::Error::other(why)),
                        None => Ok(None),
                    };
                }
                let next = at + piece.len() as u64;
                let more = (most * 4).min(32 << 20);
                Ok(Some((io::Cursor::new(piece), (files, cx, gz, next, more))))
            });
        Body {
            bytes: known.done.then_some(known.bytes),
            from: Box::new(StreamReader::new(Box::pin(pieces))),
        }
    }

    /// Looks for words in what is in it, as far as it is known.
    pub(crate) async fn find_unpacked(&self, cx: &Cx, gz: &Gz, ask: Search) -> Result<Found> {
        /// Lines are rarely longer, and then it takes more.
        const LINE: u64 = 1 << 20;
        let seen = gz.pack.seen().clone();
        let ask = Search {
            to: match seen.done {
                true => ask.to,
                false => ask.to.min(seen.reached),
            },
            ..ask
        };
        // With the byte before, which says whether a line starts here.
        let place = seen.before(ask.from.saturating_sub(1));
        let mut more = LINE;
        loop {
            let end = seen.end(ask.to.min(seen.reached).saturating_add(more));
            // Not much further than one can be given at once.
            let long = end.unwrap_or(gz.blob.bytes) - place.packed;
            let last = end.is_none() && seen.done && long <= GIVEN;
            let _turn = self.packs.turns.acquire().await;
            let packed = part(cx, &gz.blob, place.packed, long.min(GIVEN)).await?;
            let found = self.reader.find_packed(packed, &place, last, ask.clone());
            let found = found.await?;
            if found.looked > ask.from || last || ask.from >= ask.to {
                return Ok(found);
            }
            if end.is_none() || long > GIVEN {
                // The line that starts here has no end yet.
                return Ok(found);
            }
            more *= 8;
        }
    }
}

impl Gz {
    pub fn reached(&self) -> Reached {
        let seen = self.pack.seen();
        let read = seen.places.last().map_or(0, |place| place.packed);
        Reached {
            bytes: seen.reached,
            done: seen.done,
            read: if seen.done { self.blob.bytes } else { read },
            of: self.blob.bytes,
            wrong: seen.wrong.clone(),
        }
    }
}

/// A part of the contents, if they are still these.
async fn part(cx: &Cx, blob: &Blob, from: u64, long: u64) -> Result<Vec<u8>> {
    let changed = || Error::Conflict {
        what: "this file".into(),
    };
    let (now, body) = cx.contents_from(from).await?.ok_or_else(changed)?;
    if now != *blob {
        return Err(changed());
    }
    let mut bytes = Vec::new();
    let read = body.from.take(long).read_to_end(&mut bytes).await;
    read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
    Ok(bytes)
}
