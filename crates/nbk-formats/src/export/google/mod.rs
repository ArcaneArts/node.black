//! What Google gives through Takeout: a zip with a folder for each of its
//! services, all of them in one called `Takeout`. Most of what is in there are
//! files that we read anyway: documents, calendars as `.ics`, contacts as `.vcf`,
//! mail as `.mbox`. Only the notes of Keep are something of their own, a JSON file
//! for each.

pub mod chat;
pub mod photos;
pub mod tasks;

use super::bits::{Bit, json};
use super::words::{Leads, as_plain_markdown, bracketed, linked};
use super::{one_line, plain};
use crate::Error;
use crate::archive::Listing;
use serde::{Deserialize, Serialize};

/// The folder everything is in.
pub const ROOT: &str = "Takeout/";
/// The largest note.
const LARGEST: u64 = 16 << 20;

/// Whether a zip looks like one of these.
pub fn is_one(listing: &Listing) -> bool {
    listing.entries.iter().any(|e| e.path.starts_with(ROOT))
}

/// The name of an archive as what they all begin with, and its number:
/// `takeout-20250401T080000Z-1-002.zip` is the second of its kind.
pub fn number(name: &str) -> Option<(&str, u32)> {
    let bare = name.strip_suffix(".zip")?;
    let (first, number) = bare.rsplit_once('-')?;
    let digits =
        |text: &str, long: usize| text.len() == long && text.bytes().all(|b| b.is_ascii_digit());
    let rest = first.strip_prefix("takeout-")?;
    let at = rest.split('-').next()?;
    let (day, time) = at.strip_suffix('Z')?.split_once('T')?;
    let fits = digits(day, 8) && digits(time, 6) && digits(number, 3);
    Some((first, number.parse().ok()?)).filter(|_| fits)
}

/// A note of Keep.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Note {
    /// Its title. Many have none.
    pub title: String,
    /// What it says, as Markdown: the text, what was to be ticked, and links.
    pub text: String,
    /// Its labels.
    pub labels: Vec<String>,
    /// When it was changed last, in milliseconds since 1970.
    pub at: Option<i64>,
    /// Pictures and sounds that belong to it, by the names of their files beside
    /// it.
    pub files: Vec<String>,
    /// It was put away.
    pub archived: bool,
    /// It was thrown away, and is only still there.
    pub trashed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text_content: Option<String>,
    #[serde(default)]
    list_content: Option<Vec<RawItem>>,
    #[serde(default)]
    labels: Option<Vec<RawLabel>>,
    #[serde(default)]
    annotations: Option<Vec<RawLink>>,
    #[serde(default)]
    attachments: Option<Vec<RawFile>>,
    #[serde(default)]
    user_edited_timestamp_usec: Option<serde_json::Value>,
    #[serde(default)]
    created_timestamp_usec: Option<serde_json::Value>,
    #[serde(default)]
    is_archived: Option<bool>,
    // Every note has these two, and hardly any other file has.
    is_trashed: bool,
    #[serde(rename = "isPinned")]
    _pinned: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    #[serde(default)]
    text: String,
    #[serde(default)]
    is_checked: bool,
}

#[derive(Deserialize)]
struct RawLabel {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct RawLink {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    #[serde(default)]
    file_path: String,
}

/// Microseconds, as a number or as text. Google has written both.
fn time(raw: Option<serde_json::Value>) -> Option<i64> {
    let raw = raw?;
    let micros = raw.as_i64().or_else(|| raw.as_str()?.parse().ok())?;
    (micros > 0).then_some(micros / 1000)
}

/// Reads some notes, in the order they were asked for. One that is none has an
/// error in its place.
pub fn notes(given: &[u8], bits: &[Bit]) -> Vec<std::result::Result<Note, Error>> {
    let one = |bit: &Bit| json::<Raw>(given, bit, LARGEST, "a note of Keep").map(note);
    bits.iter().map(one).collect()
}

fn note(raw: Raw) -> Note {
    let mut parts = Vec::new();
    let said = plain(raw.text_content.as_deref().unwrap_or_default());
    if !said.trim().is_empty() {
        parts.push(as_plain_markdown(said.trim()));
    }
    let items = raw.list_content.unwrap_or_default();
    let items: Vec<_> = items
        .iter()
        .map(|item| (as_plain_markdown(&one_line(&item.text)), item.is_checked))
        .filter(|(text, _)| !text.is_empty())
        .map(|(text, done)| format!("- [{}] {text}", if done { "x" } else { " " }))
        .collect();
    if !items.is_empty() {
        parts.push(items.join("\n"));
    }
    let links = raw.annotations.unwrap_or_default();
    let links: Vec<_> = links
        .iter()
        .filter_map(|link| {
            let to = super::words::address(&link.url)?;
            let title = one_line(&link.title);
            // The text says it already.
            (!said.contains(&link.url)).then(|| match title.is_empty() {
                true => format!("- <{to}>"),
                false => format!("- [{}](<{to}>)", bracketed(&title)),
            })
        })
        .collect();
    if !links.is_empty() {
        parts.push(links.join("\n"));
    }
    let text = linked(&parts.join("\n\n"), |_| Leads::Nowhere);
    let files = raw.attachments.unwrap_or_default().into_iter();
    let labels = raw.labels.unwrap_or_default();
    let labels = labels.iter().map(|label| one_line(&label.name));
    Note {
        title: one_line(raw.title.as_deref().unwrap_or_default()),
        text,
        labels: labels.filter(|label| !label.is_empty()).collect(),
        at: time(raw.user_edited_timestamp_usec).or_else(|| time(raw.created_timestamp_usec)),
        files: files
            .filter_map(|file| crate::safe_name(&file.file_path))
            .collect(),
        archived: raw.is_archived.unwrap_or_default(),
        trashed: raw.is_trashed,
    }
}
