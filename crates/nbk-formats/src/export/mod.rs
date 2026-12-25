//! What other services give people when they take their things out: Slack,
//! Trello, Notion and Google.
//!
//! This only says what is in such a file, in plain data and in our own words.
//! What becomes of it is up to `nbk-import`. Nothing here ever asks the service
//! anything.
//!
//! A large export is read in pieces, each in a process of its own: first what
//! there is, then one stretch after another.

pub mod google;
pub mod notion;
pub mod slack;
pub mod trello;
mod words;

use crate::archive::zip::Zip;
use crate::source::ReadSeek;
use crate::text::hidden;
use crate::{Error, Result};
use serde::de::{DeserializeOwned, DeserializeSeed, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::io::{BufReader, Read, SeekFrom};
use std::marker::PhantomData;

/// Who made an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// A zip with a folder for each channel.
    Slack,
    /// A board as JSON.
    Trello,
    /// Pages as Markdown and databases as CSV, in a zip.
    Notion,
    /// A folder for each of its services, in a zip.
    Google,
}

/// The most files we list in one export. A busy workspace has a file for each
/// channel and day.
const FILES: usize = 500_000;

/// Which service a file is from. An error if it is from none that we know.
pub fn service(mut file: impl ReadSeek) -> Result<Service> {
    let mut start = [0; 4];
    file.seek(SeekFrom::Start(0))?;
    let packed = file.read_exact(&mut start).is_ok() && start.starts_with(b"PK");
    file.seek(SeekFrom::Start(0))?;
    if packed {
        let zip = Zip::open_large(file, FILES)?;
        return match () {
            () if slack::is_one(&zip) => Ok(Service::Slack),
            // Before Notion, because somebody may keep such an export there.
            () if google::is_one(&zip) => Ok(Service::Google),
            () if notion::is_one(&zip) => Ok(Service::Notion),
            () => Err(unknown()),
        };
    }
    match trello::is_one(file) {
        true => Ok(Service::Trello),
        false => Err(unknown()),
    }
}

/// Everything in a zip, however much that is.
pub fn files(file: impl ReadSeek) -> Result<crate::archive::Listing> {
    Ok(Zip::open_large(file, FILES)?.listing())
}

/// A stretch of one file in a zip, at most `most` bytes from `from` on. Fewer than
/// that are the end of it. So a file can come out that is larger than memory.
pub fn part(file: impl ReadSeek, entry: usize, from: u64, most: u64) -> Result<Vec<u8>> {
    let mut zip = Zip::open_large(file, FILES)?;
    let mut reader = zip.open_one(entry, u64::MAX)?;
    let skipped = std::io::copy(&mut reader.by_ref().take(from), &mut std::io::sink())?;
    let mut out = Vec::new();
    if skipped == from {
        reader.take(most).read_to_end(&mut out)?;
    }
    Ok(out)
}

/// One file in it from front to back, piece by piece. Gives how long it is.
#[cfg(feature = "apart")]
pub(crate) fn pour(
    file: impl ReadSeek,
    entry: usize,
    most: u64,
    mut to: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<u64> {
    let mut zip = Zip::open_large(file, FILES)?;
    let mut reader = zip.open_one(entry, u64::MAX)?;
    let mut piece = vec![0; 256 << 10];
    let mut long = 0;
    loop {
        let read = reader.read(&mut piece)?;
        if read == 0 {
            return Ok(long);
        }
        long += read as u64;
        if long > most {
            return Err(Error::too_much(crate::Limit::Output));
        }
        to(&piece[..read]).map_err(Error::not_working)?;
    }
}

fn unknown() -> Error {
    Error::not_that("an export we know")
}

/// Part of a list in a file that can be far larger than memory. `each` gets one
/// after another and says whether to go on. The rest is not even looked at.
///
/// Something in the list that is not what it should be is given as `None`, so
/// one odd entry does not cost the others.
fn each<T: DeserializeOwned>(
    from: impl Read,
    mut each: impl FnMut(usize, Option<T>) -> bool,
) -> Result<()> {
    let mut stopped = false;
    let mut from = serde_json::Deserializer::from_reader(BufReader::with_capacity(64 << 10, from));
    let list = List {
        each: &mut each,
        stopped: &mut stopped,
        of: PhantomData,
    };
    match list.deserialize(&mut from) {
        Ok(()) => Ok(()),
        Err(_) if stopped => Ok(()),
        Err(e) => Err(Error::damaged(format!("a list in it is not JSON: {e}"))),
    }
}

struct List<'a, T, F> {
    each: &'a mut F,
    stopped: &'a mut bool,
    of: PhantomData<T>,
}

/// What it should be, or anything else.
#[derive(Deserialize)]
#[serde(untagged)]
enum Either<T> {
    Good(T),
    Odd(serde::de::IgnoredAny),
}

impl<'de, T: DeserializeOwned, F: FnMut(usize, Option<T>) -> bool> DeserializeSeed<'de>
    for List<'_, T, F>
{
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> std::result::Result<(), D::Error> {
        from.deserialize_seq(self)
    }
}

impl<'de, T: DeserializeOwned, F: FnMut(usize, Option<T>) -> bool> Visitor<'de> for List<'_, T, F> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> std::result::Result<(), A::Error> {
        let mut at = 0;
        while let Some(one) = all.next_element::<Either<T>>()? {
            let one = match one {
                Either::Good(one) => Some(one),
                Either::Odd(_) => None,
            };
            if !(self.each)(at, one) {
                *self.stopped = true;
                return Err(serde::de::Error::custom("enough"));
            }
            at += 1;
        }
        Ok(())
    }
}

/// A name from outside on one line, with nothing invisible in it and not longer
/// than anybody would read.
fn one_line(name: &str) -> String {
    const MOST: usize = 80;
    let shown: String = name
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !hidden(*c) && !turns(*c))
        .collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = unpointed(&line);
    match line.chars().count() > MOST {
        true => line.chars().take(MOST - 1).chain(['…']).collect(),
        false => line,
    }
}

/// Breaks everything that would point at somebody or something in our own tree,
/// as `node:dana` does. The core finds those anywhere in a text, also in code,
/// and would tell Dana that they were mentioned.
fn unpointed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("node:") {
        let (before, after) = rest.split_at(at + "node:".len());
        out += before;
        if after.starts_with(|c: char| !c.is_whitespace()) {
            out.push(' ');
        }
        rest = after;
    }
    out + rest
}

/// Characters that turn the direction of a text around. In a name they make it
/// look like another one.
fn turns(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A name or any other text from outside as Markdown that shows just that.
pub fn as_text(text: &str) -> String {
    words::words_only(&one_line(text))
}

/// A day as people write it, such as `3 March 2025`, from milliseconds since 1970.
pub fn day(at: i64) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(at).ok()?;
    Some(at.strftime("%-d %B %Y").to_string())
}

/// A text without what nobody can see and what breaks other programs.
fn plain(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    text.chars()
        .filter(|c| (!c.is_control() || matches!(c, '\n' | '\t')) && !turns(*c))
        .collect()
}
