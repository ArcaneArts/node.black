//! Reading any part of a file, wherever it is: the contents of a node, a file in
//! a zip in them, and one in a tar in that.
//!
//! A [`Spot`] only says where something is. Nothing is unpacked until somebody
//! reads, and then only what they read. So a film in an archive of 40 GB can be
//! watched from its middle, and an archive is not read again for each file that is
//! opened in it.
//!
//! What is packed cannot be read from the middle, because every piece may repeat
//! something from the 32 KB before it. The first time somebody wants a part of it,
//! it is gone through step by step up to there, and [`Place`]s where reading can
//! begin again are kept in memory. After that a part costs as much as the way from
//! the place before it.
//!
//! Places and lists are kept under the hash of the contents, which only comes from
//! a node that the caller can open. So nobody gets at anything through what
//! somebody else has looked at.

use crate::Files;
use crate::below::{LARGEST, whole};
use crate::room::Held;
use nbk_driver::*;
use nbk_formats::Error as Unread;
use nbk_formats::archive::{self, Entry, Listing, Packing, looks_like_tar};
use nbk_formats::kind::{self, Kind};
use nbk_formats::lines::{Finder, Found, Search};
use nbk_formats::packed::Place;
use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::io::AsyncReadExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::io::StreamReader;

/// How much of the packed bytes is gone through at once.
const STEP: u64 = 16 << 20;
/// How much may come out of that before it is an answer. Zeros pack very well.
const COMES_OUT: u64 = 256 << 20;
/// How far the places are apart at first, in what comes out.
const APART: u64 = 4 << 20;
/// How many places one file has. Then every second one goes, until they are this
/// far apart. Any further, and the way between two would be too much for the reader.
const PLACES: usize = 512;
const FARTHEST: u64 = 64 << 20;
/// How much memory the places of all files take together, and how many files all
/// lists that are kept may have in them.
const MOST: usize = 96 << 20;
const LISTED: usize = 300_000;
/// The most packed bytes that are given to the reader at once.
const GIVEN: u64 = 120 << 20;
/// How many read a part, or look through one, at the same time.
const TURNS: usize = 8;
/// How long the list of a zip may be, which is some 200,000 files.
const LIST: u64 = 32 << 20;

/// Where something is.
#[derive(Debug, Clone)]
pub(crate) struct Spot(Arc<At>);

#[derive(Debug)]
struct At {
    /// Unlike that of anything with other bytes in it.
    id: String,
    is: Is,
}

#[derive(Debug)]
enum Is {
    /// The contents of the node.
    Contents(Blob),
    /// Some bytes of something else.
    Part {
        of: Spot,
        from: u64,
        long: u64,
        sum: Option<u32>,
    },
    /// Something packed, and what is known about the way through it.
    Packed { of: Spot, how: How, pack: Arc<Pack> },
    /// Something that had to be taken out whole, such as a file from a letter.
    Held(Held),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Gzip,
    /// With how long it says it is, and the sum it says it has.
    Deflate {
        long: u64,
        sum: u32,
    },
}

/// How far something packed is known.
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

type Later<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was found out about the files somebody looked into. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Spots {
    packs: Arc<Mutex<Kept<Arc<Pack>>>>,
    lists: Arc<Mutex<Kept<Arc<Listing>>>>,
    turns: Arc<Semaphore>,
}

impl Default for Spots {
    fn default() -> Self {
        Self {
            packs: Arc::default(),
            lists: Arc::default(),
            turns: Arc::new(Semaphore::new(TURNS)),
        }
    }
}

/// The ones that were asked for last.
#[derive(Debug)]
struct Kept<T> {
    /// By the ID of the spot, each with when it was last asked for.
    all: HashMap<String, (u64, T)>,
    now: u64,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            all: HashMap::new(),
            now: 0,
        }
    }
}

impl<T: Clone> Kept<T> {
    fn get(&mut self, id: &str) -> Option<T> {
        self.now += 1;
        let (last, one) = self.all.get_mut(id)?;
        *last = self.now;
        Some(one.clone())
    }

    /// Keeps one, and lets go of those that nobody asked for the longest. The new
    /// one stays, however large it is.
    fn put(&mut self, id: String, one: T, most: usize, size: impl Fn(&T) -> usize) {
        self.now += 1;
        self.all.insert(id, (self.now, one));
        let mut all: usize = self.all.values().map(|(_, one)| size(one)).sum();
        while all > most && self.all.len() > 1 {
            let oldest = self.all.iter().min_by_key(|(_, (last, _))| *last);
            let Some(oldest) = oldest.map(|(id, _)| id.clone()) else {
                break;
            };
            if let Some((_, gone)) = self.all.remove(&oldest) {
                all -= size(&gone);
            }
        }
    }
}

/// Something packed that somebody looked into.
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
}

impl Seen {
    /// The place to start from for what stands at `at`.
    fn before(&self, at: u64) -> Option<&Place> {
        let after = self.places.partition_point(|place| place.at <= at);
        after.checked_sub(1).and_then(|n| self.places.get(n))
    }

    /// Where the packed bytes end that are needed up to `to`, or `None` if it
    /// takes the rest.
    fn end(&self, to: u64) -> Option<u64> {
        let after = self.places.partition_point(|place| place.at < to);
        self.places.get(after).map(|place| place.packed)
    }

    fn thin(&mut self) {
        while self.places.len() > PLACES && self.apart < FARTHEST {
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

impl How {
    fn start(self) -> Place {
        match self {
            Self::Gzip => Place::gzip(),
            Self::Deflate { sum, .. } => Place::deflate(sum),
        }
    }
}

impl Spot {
    fn new(id: String, is: Is) -> Self {
        Self(Arc::new(At { id, is }))
    }

    /// Something that was taken out of this one whole, such as a file from a
    /// letter. `as_what` tells it from everything else in it.
    pub fn holding(&self, as_what: &str, bytes: Vec<u8>) -> Self {
        let id = format!("{}/{as_what}", self.0.id);
        Self::new(id, Is::Held(Held::unpacked(bytes)))
    }

    /// Nothing at all.
    pub fn empty() -> Self {
        Self::new(String::new(), Is::Held(Held::unpacked(Vec::new())))
    }

    /// How long it is. `None` if that takes going through it. What an archive says
    /// about a file in it is only a claim, and reading it ends in an error if it
    /// is not true.
    pub fn long(&self) -> Option<u64> {
        match &self.0.is {
            Is::Contents(blob) => Some(blob.bytes),
            Is::Part { long, .. }
            | Is::Packed {
                how: How::Deflate { long, .. },
                ..
            } => Some(*long),
            Is::Packed { pack, .. } => {
                let seen = hold(&pack.seen);
                seen.done.then_some(seen.reached)
            }
            Is::Held(held) => Some(held.bytes.len() as u64),
        }
    }

    /// Unlike that of anything with other bytes in it.
    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn is_packed(&self) -> bool {
        matches!(self.0.is, Is::Packed { .. })
    }

    /// Some bytes of it, as they are.
    fn part(&self, from: u64, long: u64, sum: Option<u32>) -> Self {
        // A part of a part is a part.
        let (of, from) = match &self.0.is {
            Is::Part { of, from: at, .. } => (of.clone(), at.saturating_add(from)),
            _ => (self.clone(), from),
        };
        let id = format!("{}@{from}+{long}", of.0.id);
        let is = Is::Part {
            of,
            from,
            long,
            sum,
        };
        Self::new(id, is)
    }

    /// Why it ends too early, as far as somebody has looked.
    fn wrong(&self) -> Option<String> {
        match &self.0.is {
            Is::Packed { pack, .. } => hold(&pack.seen).wrong.clone(),
            Is::Part { of, .. } => of.wrong(),
            _ => None,
        }
    }

    fn sum(&self) -> Option<u32> {
        match &self.0.is {
            Is::Part { sum, .. } => *sum,
            _ => None,
        }
    }

    /// How far it is known. Everything that is not packed is.
    pub fn reached(&self) -> (Reached, bool) {
        if let Is::Packed { of, pack, .. } = &self.0.is {
            let seen = hold(&pack.seen);
            let read = seen.places.last().map_or(0, |place| place.packed);
            let all = of.long().unwrap_or(0);
            let known = Reached {
                bytes: seen.reached,
                done: seen.done,
                read: if seen.done { all } else { read },
                of: all,
                wrong: seen.wrong.clone(),
            };
            return (known, true);
        }
        let known = Reached {
            bytes: self.long().unwrap_or(0),
            done: true,
            read: 0,
            of: 0,
            wrong: None,
        };
        (known, false)
    }
}

impl Spots {
    fn packed(&self, of: &Spot, how: How) -> Spot {
        let id = match how {
            How::Gzip => format!("{}>gz", of.0.id),
            How::Deflate { long, sum } => format!("{}>{long}={sum:x}", of.0.id),
        };
        let mut packs = hold(&self.packs);
        let pack = packs.get(&id).unwrap_or_default();
        let size = |pack: &Arc<Pack>| hold(&pack.seen).places.iter().map(Place::size).sum();
        packs.put(id.clone(), pack.clone(), MOST, size);
        let of = of.clone();
        Spot::new(id, Is::Packed { of, how, pack })
    }

    /// Waits for a turn. Whoever has one never asks for another, or everybody
    /// could wait for everybody. So only what is called from outside does.
    async fn turn(&self) -> Result<OwnedSemaphorePermit> {
        let turn = self.turns.clone().acquire_owned().await;
        turn.map_err(|e| Error::broken(e.to_string()))
    }
}

impl Files {
    /// The contents of the node. One without any is empty.
    pub(crate) async fn contents(&self, cx: &Cx) -> Result<Spot> {
        let found = cx.contents_from(0).await?;
        Ok(found.map_or_else(Spot::empty, |(blob, _)| {
            Spot::new(blob.id.clone(), Is::Contents(blob))
        }))
    }

    /// Some bytes of something, fewer where it ends.
    pub(crate) async fn part(&self, cx: &Cx, spot: &Spot, from: u64, most: u64) -> Result<Vec<u8>> {
        let _turn = self.spots.turn().await?;
        self.bytes(cx, spot, from, most).await
    }

    fn bytes<'a>(&'a self, cx: &'a Cx, spot: &'a Spot, from: u64, most: u64) -> Later<'a, Vec<u8>> {
        Box::pin(async move {
            match &spot.0.is {
                Is::Contents(blob) => stored(cx, blob, from, most).await,
                Is::Part {
                    of,
                    from: start,
                    long,
                    ..
                } => {
                    let most = most.min(long.saturating_sub(from));
                    match most {
                        0 => Ok(Vec::new()),
                        most => self.bytes(cx, of, start.saturating_add(from), most).await,
                    }
                }
                Is::Packed { of, how, pack } => self.unpacked(cx, of, *how, pack, from, most).await,
                Is::Held(held) => {
                    let from = usize::try_from(from).unwrap_or(usize::MAX);
                    let rest = held.bytes.get(from..).unwrap_or_default();
                    let most = usize::try_from(most).unwrap_or(usize::MAX);
                    Ok(rest[..rest.len().min(most)].to_vec())
                }
            }
        })
    }

    async fn unpacked(
        &self,
        cx: &Cx,
        of: &Spot,
        how: How,
        pack: &Pack,
        at: u64,
        most: u64,
    ) -> Result<Vec<u8>> {
        let all = of.long().unwrap_or(u64::MAX);
        if let How::Deflate { long, sum } = how
            && long.max(all) <= SMALL
        {
            // Quicker than finding places in it.
            let packed = self.bytes(cx, of, 0, all).await?;
            let start = how.start();
            let most_of_all = SMALL as usize + 1;
            let whole = self.reader.unpack(packed, &start, 0, most_of_all).await?;
            if whole.len() as u64 != long || crc32fast::hash(&whole) != sum {
                return Err(Error::bad_input("file", CHANGED));
            }
            let from = usize::try_from(at).unwrap_or(usize::MAX);
            let rest = whole.get(from..).unwrap_or_default();
            let most = usize::try_from(most).unwrap_or(usize::MAX);
            return Ok(rest[..rest.len().min(most)].to_vec());
        }
        let (place, end, most) = loop {
            {
                let seen = hold(&pack.seen);
                if at < seen.reached {
                    let most = most.min(seen.reached - at);
                    let place = seen.before(at).cloned();
                    let place = place.unwrap_or_else(|| how.start());
                    break (place, seen.end(at + most), most);
                }
                if seen.done {
                    return Ok(Vec::new());
                }
            }
            self.go_on(cx, of, how, pack).await?;
        };
        let long = end.unwrap_or(all).saturating_sub(place.packed);
        let packed = self.bytes(cx, of, place.packed, long).await?;
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        Ok(self.reader.unpack(packed, &place, at, most).await?)
    }

    /// Goes on for one step, unless somebody else did while this waited.
    async fn go_on(&self, cx: &Cx, of: &Spot, how: How, pack: &Pack) -> Result<()> {
        let before = hold(&pack.seen).reached;
        let _way = pack.way.lock().await;
        let (from, apart) = {
            let seen = hold(&pack.seen);
            if seen.done || seen.reached != before {
                return Ok(());
            }
            let from = seen.places.last().cloned();
            (from.unwrap_or_else(|| how.start()), seen.apart.max(APART))
        };
        let mut long = STEP;
        let walked = loop {
            let packed = self.bytes(cx, of, from.packed, long).await?;
            let last = (packed.len() as u64) < long
                || of.long() == Some(from.packed + packed.len() as u64);
            let walked = self.reader.walk(packed, &from, last, apart, COMES_OUT);
            match walked.await {
                // Not one place in all of this, so take more.
                Err(Unread::Unsupported { .. }) if !last && long < GIVEN => {
                    long = (long * 2).min(GIVEN);
                }
                walked => break walked?,
            }
        };
        let mut seen = hold(&pack.seen);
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

    /// How far something is known, after one more step if that is not all of it.
    pub(crate) async fn known(&self, cx: &Cx, spot: &Spot) -> Result<(Reached, bool)> {
        if let Is::Packed { of, how, pack } = &spot.0.is
            && !hold(&pack.seen).done
        {
            let _turn = self.spots.turn().await?;
            self.go_on(cx, of, *how, pack).await?;
        }
        Ok(spot.reached())
    }

    /// Everything from `from` on, read and unpacked only as fast as somebody takes
    /// it. It ends in an error if it is not what its archive says it is.
    pub(crate) async fn stream(&self, cx: &Cx, spot: &Spot, from: u64) -> Result<Body> {
        if let Is::Contents(blob) = &spot.0.is {
            let (now, mut body) = cx.contents_from(from).await?.ok_or_else(changed)?;
            if now != *blob {
                return Err(changed());
            }
            body.bytes = Some(blob.bytes);
            return Ok(body);
        }
        let start = Going {
            files: self.clone(),
            cx: cx.clone(),
            spot: spot.clone(),
            at: from,
            // Little at first, for whoever wants only that.
            next: 512 << 10,
            sum: (from == 0).then(crc32fast::Hasher::new),
        };
        let pieces = futures_util::stream::try_unfold(start, async |mut going| {
            let piece = going.piece().await.map_err(io::Error::other)?;
            Ok::<_, io::Error>(piece.map(|piece| (io::Cursor::new(piece), going)))
        });
        Ok(Body {
            bytes: spot.long(),
            from: Box::new(StreamReader::new(Box::pin(pieces))),
        })
    }

    /// All of it in memory, or its first `most` bytes.
    pub(crate) async fn held(&self, cx: &Cx, spot: &Spot, most: u64) -> Result<Held> {
        let open = async || self.stream(cx, spot, 0).await;
        self.room.fill(spot.long(), most, open).await
    }

    /// Looks for words in it, as far as it is known.
    pub(crate) async fn find(&self, cx: &Cx, spot: &Spot, ask: Search) -> Result<Found> {
        /// Lines are rarely longer, and then it takes more.
        const LINE: u64 = 1 << 20;
        let Is::Packed { of, how, pack } = &spot.0.is else {
            return self.find_in_stream(cx, spot, &ask).await;
        };
        let _turn = self.spots.turn().await?;
        // Of a file in an archive everything can be asked at once. A log that is
        // packed by itself says how far it is.
        while matches!(how, How::Deflate { .. }) && {
            let seen = hold(&pack.seen);
            !seen.done && seen.reached < ask.to.saturating_add(LINE)
        } {
            self.go_on(cx, of, *how, pack).await?;
        }
        let all = of.long().unwrap_or(u64::MAX);
        let mut more = LINE;
        loop {
            let (place, end, last, to) = {
                let seen = hold(&pack.seen);
                let to = match seen.done {
                    true => ask.to,
                    false => ask.to.min(seen.reached),
                };
                // With the byte before, which says whether a line starts here.
                let place = seen.before(ask.from.saturating_sub(1)).cloned();
                let end = seen.end(to.min(seen.reached).saturating_add(more));
                let place = place.unwrap_or_else(|| how.start());
                (place, end, end.is_none() && seen.done, to)
            };
            let ask = Search { to, ..ask.clone() };
            let long = end.unwrap_or(all).saturating_sub(place.packed);
            let packed = self.bytes(cx, of, place.packed, long.min(GIVEN)).await?;
            let last = last && long <= GIVEN;
            let found = self
                .reader
                .find_packed(packed, &place, last, ask.clone())
                .await?;
            // Without an end in sight, the line that starts here has none yet.
            let stuck = found.looked <= ask.from && ask.from < ask.to;
            if !stuck || last || end.is_none() || long > GIVEN {
                return Ok(found);
            }
            more *= 8;
        }
    }

    async fn find_in_stream(&self, cx: &Cx, spot: &Spot, ask: &Search) -> Result<Found> {
        let mut finder = Finder::new(ask)?;
        // With the byte before, which says whether a line starts here.
        let mut at = ask.from.saturating_sub(1);
        let mut body = self.stream(cx, spot, at).await?;
        let mut piece = vec![0; 256 << 10];
        loop {
            let read = body.from.read(&mut piece).await;
            let read = read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
            if read == 0 {
                return Ok(finder.finish(true));
            }
            if !finder.feed(at, &piece[..read]) {
                return Ok(finder.finish(false));
            }
            at += read as u64;
        }
    }

    /// What is in it, if it is an archive.
    pub(crate) async fn list_in(&self, cx: &Cx, spot: &Spot) -> Result<Option<Arc<Listing>>> {
        if let Some(known) = hold(&self.spots.lists).get(&spot.0.id) {
            return Ok(Some(known));
        }
        let start = self.part(cx, spot, 0, 512).await?;
        let listing = if start.starts_with(b"PK\x03\x04") || start.starts_with(b"PK\x05\x06") {
            self.list_zip(cx, spot).await?
        } else if start.starts_with(b"\x1f\x8b") {
            let inner = self.spots.packed(spot, How::Gzip);
            let start = self.part(cx, &inner, 0, 512).await?;
            if !looks_like_tar(&start) {
                return Ok(Some(Arc::new(Listing::of_one())));
            }
            self.list_whole(cx, spot).await?
        } else if looks_like_tar(&start) {
            self.list_whole(cx, spot).await?
        } else {
            return Ok(None);
        };
        let listing = Arc::new(listing);
        let size = |one: &Arc<Listing>| one.entries.len();
        let id = spot.0.id.clone();
        hold(&self.spots.lists).put(id, listing.clone(), LISTED, size);
        Ok(Some(listing))
    }

    /// A zip has its list at its end, so nothing else of it is read.
    async fn list_zip(&self, cx: &Cx, spot: &Spot) -> Result<Listing> {
        let unknown = || Error::unsupported("an archive of unknown length");
        let long = spot.long().ok_or_else(unknown)?;
        let from = long.saturating_sub(archive::TAIL);
        let tail = self.part(cx, spot, from, archive::TAIL).await?;
        let end = self.reader.zip_end(tail, long).await?;
        let list = self.part(cx, spot, end.at, end.long.min(LIST)).await?;
        Ok(self.reader.zip_list(list, end).await?)
    }

    /// A tar has no list, so it is gone through.
    async fn list_whole(&self, cx: &Cx, spot: &Spot) -> Result<Listing> {
        let held = self.held(cx, spot, LARGEST).await?;
        whole(held.all)?;
        Ok(self.reader.archive(held.bytes.clone()).await?)
    }

    /// The file in an archive that an entry of its list is about.
    pub(crate) async fn enter(
        &self,
        cx: &Cx,
        spot: &Spot,
        listing: &Listing,
        entry: &Entry,
    ) -> Result<Spot> {
        if entry.locked {
            return Err(Error::unsupported("a file with a password"));
        }
        let gone = || Error::not_found(&entry.path);
        let of = match listing.packed {
            true => self.spots.packed(spot, How::Gzip),
            false => spot.clone(),
        };
        if listing.one {
            return Ok(of);
        }
        let kept = entry.kept.as_ref().ok_or_else(gone)?;
        if kept.packing == Packing::Tar {
            return Ok(of.part(kept.at, kept.long, None));
        }
        // In a zip every file has a head of its own, and how long that is stands
        // only there.
        let head = self.part(cx, &of, kept.at, 30).await?;
        let two = |at: usize| {
            head.get(at..at + 2)
                .map(|b| u64::from(u16::from_le_bytes([b[0], b[1]])))
        };
        let (Some(name), Some(more), true) = (two(26), two(28), head.starts_with(b"PK\x03\x04"))
        else {
            return Err(Error::bad_input(
                "file",
                "is damaged: a file in it is not where it should be",
            ));
        };
        let at = kept.at.saturating_add(30 + name + more);
        match kept.packing {
            Packing::Stored => Ok(of.part(at, kept.long, Some(kept.sum))),
            Packing::Deflate => {
                let packed = of.part(at, kept.long, None);
                let (long, sum) = (entry.bytes, kept.sum);
                Ok(self.spots.packed(&packed, How::Deflate { long, sum }))
            }
            _ => Err(Error::unsupported("the way this file is packed")),
        }
    }

    /// What it is, by its contents. A zip says it in its list.
    pub(crate) async fn kind(&self, cx: &Cx, spot: &Spot, name: &str) -> Result<Kind> {
        let start = self.part(cx, spot, 0, 8192).await?;
        if !start.starts_with(b"PK\x03\x04") && !start.starts_with(b"PK\x05\x06") {
            return Ok(self.reader.kind(&start, name).await?);
        }
        let listing = match self.list_in(cx, spot).await {
            Ok(listing) => listing.unwrap_or_default(),
            Err(e @ (Error::Unavailable { .. } | Error::Conflict { .. })) => return Err(e),
            // It begins like one, and its end is missing.
            Err(_) => Arc::default(),
        };
        // OpenDocument and books say it in their first file, as it is.
        let says = listing
            .entries
            .iter()
            .find(|one| one.path == "mimetype" && one.bytes <= 200);
        let says = match says {
            Some(entry) => {
                let spot = self.enter(cx, spot, &listing, entry).await;
                match spot {
                    Ok(spot) => self.part(cx, &spot, 0, 200).await.unwrap_or_default(),
                    Err(_) => Vec::new(),
                }
            }
            None => Vec::new(),
        };
        let names = listing.entries.iter().map(|one| one.path.as_str());
        Ok(kind::of_zip(names, &String::from_utf8_lossy(&says), name))
    }

    /// What is packed by itself, if that is all there is: a `.log.gz` and not a
    /// `.tar.gz`.
    pub(crate) async fn one_in(&self, cx: &Cx, spot: &Spot) -> Result<Option<Spot>> {
        if self.part(cx, spot, 0, 3).await? != b"\x1f\x8b\x08" {
            return Ok(None);
        }
        let inner = self.spots.packed(spot, How::Gzip);
        let start = self.part(cx, &inner, 0, 512).await?;
        Ok((!looks_like_tar(&start)).then_some(inner))
    }
}

/// Files up to this size are unpacked in one go.
const SMALL: u64 = 8 << 20;
const CHANGED: &str = "is damaged: a file in it is not what it was when it was packed";

/// On the way through something, for [`Files::stream`].
struct Going {
    files: Files,
    cx: Cx,
    spot: Spot,
    at: u64,
    next: u64,
    /// The sum so far, if it was read from its start.
    sum: Option<crc32fast::Hasher>,
}

impl Going {
    async fn piece(&mut self) -> std::result::Result<Option<Vec<u8>>, String> {
        let long = self.spot.long();
        let left = long.map_or(u64::MAX, |long| long.saturating_sub(self.at));
        let small = long.is_some_and(|long| long <= SMALL);
        let most = if small { SMALL } else { self.next }.min(left);
        let piece = match most {
            0 => Vec::new(),
            most => {
                let piece = self.files.part(&self.cx, &self.spot, self.at, most);
                piece.await.map_err(|e| e.to_string())?
            }
        };
        if !piece.is_empty() {
            self.at += piece.len() as u64;
            self.next = (self.next * 4).min(16 << 20);
            if let Some(sum) = &mut self.sum {
                sum.update(&piece);
            }
            return Ok(Some(piece));
        }
        // Damage is never taken for the real end.
        if let Some(why) = self.spot.wrong() {
            return Err(why);
        }
        if left > 0 && long.is_some() {
            return Err("it stops halfway".into());
        }
        let expected = self.spot.sum();
        match self.sum.take().map(crc32fast::Hasher::finalize) {
            Some(sum) if expected.is_some_and(|expected| expected != sum) => Err(CHANGED.into()),
            _ => Ok(None),
        }
    }
}

fn changed() -> Error {
    Error::Conflict {
        what: "this file".into(),
    }
}

/// A part of the contents, if they are still these.
async fn stored(cx: &Cx, blob: &Blob, from: u64, most: u64) -> Result<Vec<u8>> {
    let (now, body) = cx.contents_from(from).await?.ok_or_else(changed)?;
    if now != *blob {
        return Err(changed());
    }
    let mut bytes = Vec::new();
    let read = body.from.take(most).read_to_end(&mut bytes).await;
    read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
    Ok(bytes)
}
