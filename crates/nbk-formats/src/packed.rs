//! Parts of something that was packed with deflate, such as the end of a
//! `.log.gz`, without unpacking all of it each time.
//!
//! Deflate is only read front to back, because every piece may repeat something
//! from the 32 KB before it. So [`walk`] goes through it once, step by step, and
//! gives [`Place`]s where reading can begin again. With those, [`read`] and
//! [`find`] unpack only what lies between two of them, however long the rest is.
//!
//! None of these sees a whole file. They get the packed bytes from a place on,
//! as many as whoever asks has at hand.

use crate::lines::{Finder, Found, Search};
use crate::{Error, Result};
use crc32fast::Hasher;
use miniz_oxide::inflate::TINFLStatus as Status;
use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_HAS_MORE_INPUT, TINFL_FLAG_IGNORE_ADLER32, TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY,
    TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{BlockBoundaryState, DecompressorOxide, decompress};
use serde::{Deserialize, Serialize};
use std::ops::Range;

const CHANGED: &str = "it is not what it was when it was packed";
/// How far back deflate can reach.
const BEFORE: usize = 32 << 10;
/// How much is unpacked before somebody gets to see it.
const PIECE: usize = 1 << 20;

/// Somewhere in packed bytes where reading can begin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// Where this is among the packed bytes.
    pub packed: u64,
    /// Where it is in what comes out.
    pub at: u64,
    /// Whether it is gzip, which has a head, sums, and may start over.
    gzip: bool,
    /// Whether the head was read.
    inside: bool,
    /// Bits of the byte before that belong to what follows, and how many.
    byte: u8,
    bits: u8,
    /// The sum it has to have in the end, where nothing in it says so.
    expects: Option<u32>,
    /// The sum of what came out since the head, and how much that was.
    sum: u32,
    long: u64,
    /// What came out right before.
    #[serde(with = "as_base64")]
    before: Vec<u8>,
}

/// The place travels in an environment variable, where a list of numbers would
/// be too long.
mod as_base64 {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&STANDARD_NO_PAD.encode(bytes))
    }
    pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(from)?;
        STANDARD_NO_PAD.decode(text).map_err(D::Error::custom)
    }
}

impl Place {
    /// The start of a `.gz`.
    pub fn gzip() -> Self {
        Self {
            packed: 0,
            at: 0,
            gzip: true,
            inside: false,
            byte: 0,
            bits: 0,
            expects: None,
            sum: 0,
            long: 0,
            before: Vec::new(),
        }
    }

    /// The start of deflate with nothing around it, as in a zip, which has the sum
    /// somewhere else.
    pub fn deflate(sum: u32) -> Self {
        Self {
            gzip: false,
            inside: true,
            expects: Some(sum),
            ..Self::gzip()
        }
    }

    /// How much memory it takes, about.
    pub fn size(&self) -> usize {
        size_of::<Self>() + self.before.len()
    }
}

/// How far [`walk`] got.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Walked {
    /// Places on the way. The last one is where to go on, unless it is done.
    pub places: Vec<Place>,
    /// How much of what comes out can be read by now.
    pub reached: u64,
    /// Whether that is all of it.
    pub done: bool,
    /// Why it ends too early, if it does. What came before can be read.
    pub wrong: Option<String>,
}

/// Goes on from a place, through all that is given or until `most` bytes came
/// out, and gives a place about `every` so many. `last` says that no packed bytes
/// follow the given ones.
pub fn walk(packed: &[u8], from: &Place, last: bool, every: u64, most: u64) -> Result<Walked> {
    let mut it = Unpacker::new(packed, from);
    let mut out = Walked::default();
    let mut marked = from.at;
    let mut border = None;
    let wrong = loop {
        match it.step() {
            Ok(Step::Piece(_)) => {}
            Ok(Step::Border) => {
                let here = it.place();
                if here.at >= marked.saturating_add(every) {
                    marked = here.at;
                    out.places.push(here.clone());
                }
                let enough = here.at - from.at >= most;
                border = Some(here);
                if enough {
                    break None;
                }
            }
            Ok(Step::End) => {
                out.done = true;
                break None;
            }
            Ok(Step::Short) if last => {
                out.done = true;
                break Some("it stops halfway".into());
            }
            Ok(Step::Short) => break None,
            Err(e) if it.at == 0 => return Err(e),
            Err(e) => {
                out.done = true;
                break Some(e.to_string());
            }
        }
    };
    if out.done {
        return Ok(Walked {
            reached: it.at,
            wrong,
            ..out
        });
    }
    // Whoever packs this way puts out everything in one piece, and there is no
    // place in it to begin.
    let border = border.ok_or_else(|| Error::unsupported("the way this file is packed"))?;
    out.reached = border.at;
    if out.places.last() != Some(&border) {
        out.places.push(border);
    }
    Ok(out)
}

/// What comes out from `at` on, at most `most` bytes, and less where it ends.
pub fn read(packed: &[u8], from: &Place, at: u64, most: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    unpack(packed, from, |here, piece| {
        let skip = usize::try_from(at.saturating_sub(here)).unwrap_or(usize::MAX);
        let piece = piece.get(skip..).unwrap_or_default();
        out.extend(&piece[..piece.len().min(most - out.len())]);
        out.len() < most
    })?;
    Ok(out)
}

/// Looks for words, see [`Finder`]. `last` says that no packed bytes follow the
/// given ones.
pub fn find(packed: &[u8], from: &Place, last: bool, search: &Search) -> Result<Found> {
    let mut finder = Finder::new(search)?;
    let ended = unpack(packed, from, |here, piece| finder.feed(here, piece))?;
    Ok(finder.finish(ended && last))
}

/// Gives every piece with where it stands, until somebody has enough. True if it
/// got to the end of what was given. What is damaged gives what comes before.
fn unpack(packed: &[u8], from: &Place, mut each: impl FnMut(u64, &[u8]) -> bool) -> Result<bool> {
    let mut it = Unpacker::new(packed, from);
    loop {
        match it.step() {
            Ok(Step::Piece(piece)) => {
                let at = it.at - piece.len() as u64;
                if !each(at, &it.out[piece]) {
                    return Ok(false);
                }
            }
            Ok(Step::Border) => {}
            Ok(Step::Short | Step::End) => return Ok(true),
            Err(e) if it.at == from.at => return Err(e),
            Err(_) => return Ok(true),
        }
    }
}

enum Step {
    /// This part of `out` is new.
    Piece(Range<usize>),
    /// Reading can begin here.
    Border,
    /// There is more, and it was not given.
    Short,
    End,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Now {
    /// Before the head of gzip.
    Head,
    Blocks,
    /// Before the sums at the end of gzip.
    Sums,
    End,
}

struct Unpacker<'a> {
    packed: &'a [u8],
    /// Where `packed` starts.
    start: u64,
    /// How much of it was read.
    read: usize,
    /// How much came out, from the very start.
    at: u64,
    gzip: bool,
    now: Now,
    tool: Box<DecompressorOxide>,
    /// What the tool said when it also gave a piece.
    said: Option<Status>,
    /// What came out before, and room for more.
    out: Vec<u8>,
    filled: usize,
    expects: Option<u32>,
    sum: Hasher,
    long: u64,
}

impl<'a> Unpacker<'a> {
    fn new(packed: &'a [u8], from: &Place) -> Self {
        let mut out = vec![0; BEFORE + PIECE];
        let before = &from.before[from.before.len().saturating_sub(BEFORE)..];
        out[..before.len()].copy_from_slice(before);
        let state = BlockBoundaryState {
            num_bits: from.bits & 7,
            bit_buf: from.byte,
            ..BlockBoundaryState::default()
        };
        Self {
            packed,
            start: from.packed,
            read: 0,
            at: from.at,
            gzip: from.gzip,
            now: match from.inside {
                true => Now::Blocks,
                false => Now::Head,
            },
            tool: Box::new(DecompressorOxide::from_block_boundary_state(&state)),
            said: None,
            out,
            filled: before.len(),
            expects: from.expects,
            sum: Hasher::new_with_initial(from.sum),
            long: from.long,
        }
    }

    /// Where it is now, right after a [`Step::Border`].
    fn place(&self) -> Place {
        let inside = self.now == Now::Blocks;
        let state = inside.then(|| self.tool.block_boundary_state()).flatten();
        let state = state.unwrap_or_default();
        let before = match inside {
            true => &self.out[self.filled.saturating_sub(BEFORE)..self.filled],
            false => &[],
        };
        Place {
            packed: self.start + self.read as u64,
            at: self.at,
            gzip: self.gzip,
            inside,
            byte: state.bit_buf,
            bits: state.num_bits,
            expects: self.expects,
            sum: self.sum.clone().finalize(),
            long: self.long,
            before: before.to_vec(),
        }
    }

    fn step(&mut self) -> Result<Step> {
        loop {
            let rest = &self.packed[self.read..];
            match self.now {
                Now::End => return Ok(Step::End),
                Now::Head if rest.is_empty() && self.at > 0 => return Ok(Step::End),
                Now::Head => {
                    // Some programs fill up the end with zeros.
                    if !b"\x1f\x8b".starts_with(&rest[..rest.len().min(2)]) {
                        self.now = Now::End;
                        match self.at {
                            0 => return Err(Error::not_that("packed with gzip")),
                            _ => continue,
                        }
                    }
                    let Some(long) = head(rest) else {
                        return Ok(Step::Short);
                    };
                    self.read += long;
                    self.now = Now::Blocks;
                    *self.tool = DecompressorOxide::new();
                    self.filled = 0;
                    (self.sum, self.long) = (Hasher::new(), 0);
                }
                Now::Sums => {
                    let Some(sums) = rest.first_chunk::<8>() else {
                        return Ok(Step::Short);
                    };
                    let four = |at: usize| u32::from_le_bytes([0, 1, 2, 3].map(|n| sums[at + n]));
                    self.is_what_it_was(four(0))?;
                    if four(4) != self.long as u32 {
                        return Err(Error::damaged(CHANGED));
                    }
                    self.read += 8;
                    self.now = Now::Head;
                    return Ok(Step::Border);
                }
                Now::Blocks => {
                    if let Some(step) = self.block()? {
                        return Ok(step);
                    }
                }
            }
        }
    }

    fn is_what_it_was(&self, sum: u32) -> Result<()> {
        match self.sum.clone().finalize() == sum {
            true => Ok(()),
            false => Err(Error::damaged(CHANGED)),
        }
    }

    fn block(&mut self) -> Result<Option<Step>> {
        let said = match self.said.take() {
            Some(said) => said,
            None => {
                if self.filled == self.out.len() {
                    self.out.copy_within(PIECE.., 0);
                    self.filled = BEFORE;
                }
                let how = TINFL_FLAG_HAS_MORE_INPUT
                    | TINFL_FLAG_IGNORE_ADLER32
                    | TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY
                    | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
                let rest = &self.packed[self.read..];
                let (said, read, wrote) =
                    decompress(&mut self.tool, rest, &mut self.out, self.filled, how);
                self.read += read;
                if wrote > 0 {
                    let piece = self.filled..self.filled + wrote;
                    self.sum.update(&self.out[piece.clone()]);
                    self.filled += wrote;
                    self.at += wrote as u64;
                    self.long += wrote as u64;
                    self.said = Some(said);
                    return Ok(Some(Step::Piece(piece)));
                }
                said
            }
        };
        match said {
            Status::HasMoreOutput => Ok(None),
            Status::BlockBoundary => Ok(Some(Step::Border)),
            Status::NeedsMoreInput if self.read == self.packed.len() => Ok(Some(Step::Short)),
            Status::NeedsMoreInput => Ok(None),
            Status::Done => {
                self.now = match self.gzip {
                    true => Now::Sums,
                    false => Now::End,
                };
                if let Some(sum) = self.expects {
                    self.is_what_it_was(sum)?;
                }
                Ok(None)
            }
            _ => Err(Error::damaged("it stops making sense in the middle")),
        }
    }
}

/// How long the head of gzip is, or `None` if it was not given to its end.
fn head(from: &[u8]) -> Option<usize> {
    let has = |bit: u8| from.get(3).is_some_and(|flags| flags & bit != 0);
    let mut long = 10;
    if has(4) {
        let extra = from.get(long..long + 2)?;
        long += 2 + usize::from(u16::from_le_bytes([extra[0], extra[1]]));
    }
    // Its name, and a note.
    for bit in [8, 16] {
        if has(bit) {
            long += from.get(long..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if has(2) {
        long += 2;
    }
    (from.len() >= long).then_some(long)
}
