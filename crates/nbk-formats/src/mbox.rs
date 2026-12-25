//! Mailboxes, `.mbox`: many messages in one file, as Thunderbird, Apple Mail
//! and Google's export write them. They can be many gigabytes, so they are read
//! from front to back and never held in memory.

use crate::{Error, Result, mail};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

/// One message from a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Where it starts in the file, for [`one`].
    pub at: u64,
    /// How long it is.
    pub length: u64,
    /// The message itself, for [`mail::read`]. If it is longer than allowed,
    /// only the first part of it.
    pub bytes: Vec<u8>,
    /// Whether `bytes` is only the first part.
    pub cut: bool,
}

/// Every message in a mailbox, in order. `most` is the most bytes to keep of
/// one message.
pub fn messages<R: BufRead>(from: R, most: usize) -> Messages<R> {
    Messages {
        from,
        at: 0,
        most,
        next: None,
        done: false,
    }
}

/// See [`messages`].
pub struct Messages<R> {
    from: R,
    at: u64,
    most: usize,
    next: Option<u64>,
    done: bool,
}

/// Longer lines are taken in pieces, so that a file without any line breaks
/// does not end up in memory whole.
const PIECE: u64 = 64 * 1024;

impl<R: BufRead> Messages<R> {
    fn piece(&mut self, into: &mut Vec<u8>) -> Result<bool> {
        into.clear();
        let read = (&mut self.from).take(PIECE).read_until(b'\n', into)?;
        self.at += read as u64;
        Ok(read > 0)
    }

    /// Moves to the first message.
    fn first(&mut self, line: &mut Vec<u8>) -> Result<Option<u64>> {
        loop {
            let at = self.at;
            if !self.piece(line)? {
                return Ok(None);
            }
            if starts_message(line) {
                return Ok(Some(at));
            }
            if !line.trim_ascii().is_empty() {
                return Err(Error::not_that("a mailbox"));
            }
        }
    }

    fn message(&mut self) -> Result<Option<Message>> {
        let mut line = Vec::new();
        let at = match self.next.take() {
            Some(at) => at,
            None => match self.first(&mut line)? {
                Some(at) => at,
                None => return Ok(None),
            },
        };
        let mut out = Message {
            at,
            length: 0,
            bytes: Vec::new(),
            cut: false,
        };
        let (mut fresh, mut blank) = (true, false);
        // A mailbox has a blank line after each message, also after the last. It
        // belongs to none of them, so it waits for what comes.
        let mut waiting: Vec<u8> = Vec::new();
        loop {
            let start = self.at;
            if !self.piece(&mut line)? {
                self.done = true;
                break;
            }
            if fresh && (blank || out.length == 0) && starts_message(&line) {
                self.next = Some(start);
                break;
            }
            out.add(&std::mem::take(&mut waiting), self.most);
            blank = fresh && matches!(line.as_slice(), b"\n" | b"\r\n");
            let quoted = fresh && line.starts_with(b">") && {
                let bare = line.iter().position(|b| *b != b'>').unwrap_or_default();
                line[bare..].starts_with(b"From ")
            };
            fresh = line.ends_with(b"\n");
            match blank {
                true => waiting.clone_from(&line),
                false => out.add(&line[usize::from(quoted)..], self.most),
            }
        }
        Ok(Some(out))
    }
}

impl Message {
    fn add(&mut self, bytes: &[u8], most: usize) {
        self.length += bytes.len() as u64;
        let room = most.saturating_sub(self.bytes.len()).min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..room]);
        self.cut |= room < bytes.len();
    }
}

impl<R: BufRead> Iterator for Messages<R> {
    type Item = Result<Message>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let next = self.message().transpose();
        self.done |= !matches!(next, Some(Ok(_)));
        next
    }
}

/// `From dana@example.org Thu Dec 24 12:00:00 2026`. Plenty of letters have a
/// line that starts with "From", so there has to be a time in it. Newer
/// versions of Thunderbird write nothing at all after the word.
fn starts_message(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b"From ") else {
        return false;
    };
    let digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
    let clock = |w: &[u8]| {
        digit(w.first()) && digit(w.get(1)) && w[2] == b':' && digit(w.get(3)) && digit(w.get(4))
    };
    rest.trim_ascii().is_empty() || rest.windows(5).any(clock)
}

/// A few messages of a mailbox, for a list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Page {
    /// The messages, in the order of the file.
    pub messages: Vec<Entry>,
    /// Where the next page starts, or `None` if this was the last.
    pub next: Option<u64>,
}

/// One message in a list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Entry {
    /// Where it starts in the file, for [`one`].
    pub at: u64,
    /// How long it is.
    pub length: u64,
    /// Its headers. The text and the parts are empty.
    pub head: mail::Mail,
}

/// Headers longer than this are cut.
const HEAD: usize = 256 * 1024;

/// Lists some messages, starting at a place: 0, or [`Page::next`].
pub fn list(mut file: impl Read + Seek, from: u64, most: usize) -> Result<Page> {
    file.seek(SeekFrom::Start(from))?;
    let mut all = messages(BufReader::new(file), HEAD);
    all.at = from;
    let mut page = Page::default();
    for message in all.by_ref().take(most) {
        let message = message?;
        page.messages.push(Entry {
            at: message.at,
            length: message.length,
            head: mail::head(&message.bytes).unwrap_or_default(),
        });
    }
    page.next = all.next;
    Ok(page)
}

/// One message, from the place a list gave.
pub fn one(mut file: impl Read + Seek, at: u64, most: usize) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let found = messages(BufReader::new(file), most).next();
    match found.ok_or_else(|| Error::missing("message at that place"))?? {
        whole if !whole.cut => Ok(whole.bytes),
        _ => Err(Error::too_much(crate::Limit::Output)),
    }
}

/// A piece of a mailbox, with whole messages in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Cut {
    /// How many messages are in it.
    pub messages: usize,
    /// Where it ends, and the next one starts.
    pub end: u64,
    /// Whether anything comes after it.
    pub more: bool,
}

/// Finds the end of the next piece, so that a large mailbox can be taken in piece
/// by piece. It has at most so many messages and bytes, but always one message,
/// however large that is. `from` is 0, or [`Cut::end`].
pub fn cut(mut file: impl Read + Seek, from: u64, most: usize, bytes: u64) -> Result<Cut> {
    file.seek(SeekFrom::Start(from))?;
    // Only where they start is of interest, so nothing of them is kept.
    let mut all = messages(BufReader::new(file), 0);
    all.at = from;
    let mut out = Cut {
        end: from,
        ..Cut::default()
    };
    while out.messages < most.max(1) {
        let Some(message) = all.next() else {
            out.more = false;
            out.end = all.at;
            break;
        };
        message?;
        let end = all.next.unwrap_or(all.at);
        if out.messages > 0 && end - from > bytes {
            break;
        }
        out.messages += 1;
        out.end = end;
        out.more = all.next.is_some();
    }
    Ok(out)
}

/// One message of a piece.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Letter {
    /// How many of [`Letters::bytes`] are its own.
    pub length: u64,
    /// What is in it, without its HTML, and with no more of the text than its
    /// beginning. `None` if it cannot be read.
    pub mail: Option<mail::Mail>,
}

/// The messages of a piece.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Letters {
    /// Each of them, in order.
    pub list: Vec<Letter>,
    /// The messages themselves, one after the other.
    pub bytes: Vec<u8>,
}

impl Letters {
    /// Each one with its own bytes.
    pub fn each(self) -> impl Iterator<Item = (Letter, Vec<u8>)> {
        let mut rest = self.bytes;
        self.list.into_iter().map(move |letter| {
            let length = usize::try_from(letter.length).unwrap_or(usize::MAX);
            let after = rest.split_off(length.min(rest.len()));
            (letter, std::mem::replace(&mut rest, after))
        })
    }
}

/// The most of a text that is kept for a list and its first words.
const BEGINNING: usize = 8 * 1024;

/// Takes a piece apart. Without `read` it only says where each message is, for
/// when one of them keeps the reader busy. A message above `most` bytes has none.
pub fn letters(file: &[u8], read: bool, most: usize) -> Result<Letters> {
    let mut out = Letters::default();
    for message in messages(file, most) {
        let message = message?;
        let bytes = match message.cut {
            true => Vec::new(),
            false => message.bytes,
        };
        let mail = (read && !bytes.is_empty()).then(|| mail::read(&bytes).ok());
        let mail = mail.flatten().map(|mut mail| {
            mail.html = None;
            let end = mail.text.floor_char_boundary(BEGINNING);
            mail.text.truncate(end);
            mail
        });
        out.list.push(Letter {
            length: bytes.len() as u64,
            mail,
        });
        out.bytes.extend(bytes);
    }
    Ok(out)
}

/// The labels that Google's export gives a message, in the language of whoever
/// exported it. `None` if it is not from there. Whether it was read is one of
/// them.
pub fn gmail_labels(mail: &mail::Mail) -> Option<Vec<String>> {
    let line = mail.header("X-Gmail-Labels")?;
    let mut out: Vec<String> = Vec::new();
    let mut label = String::new();
    // A label with a comma in it stands in quotes.
    let (mut quoted, mut escaped) = (false, false);
    for c in line.chars().chain([',']) {
        match c {
            _ if escaped => {
                label.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                let one = label.trim();
                if !one.is_empty() && !out.iter().any(|l| l == one) {
                    out.push(one.to_owned());
                }
                label.clear();
            }
            _ => label.push(c),
        }
    }
    // A quote that never ends is a part of the name.
    let one = label.trim_end_matches(',').trim();
    if !one.is_empty() {
        out.push(one.to_owned());
    }
    Some(out)
}

/// The conversation a message is in, as Google's export has it.
pub fn gmail_thread(mail: &mail::Mail) -> Option<&str> {
    let id = mail.header("X-GM-THRID")?.trim();
    let fits = (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
    fits.then_some(id)
}
