//! What Google Photos says about a picture, in a JSON file beside it.

use super::super::bits::{Bit, json};
use super::super::words::{Leads, as_plain_markdown, linked};
use super::super::{one_line, plain};
use crate::Error;
use serde::{Deserialize, Serialize};

/// The largest of these. They are a few hundred bytes.
const LARGEST: u64 = 4 << 20;

/// What one of the JSON files is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beside {
    /// A picture or a film.
    Photo(Facts),
    /// The folder it is in, which is an album.
    Album {
        /// Its name, which the folder can have cut off.
        name: String,
    },
}

/// What is known about a picture.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    /// What the file was called when it was sent to Google.
    pub name: String,
    /// When it was taken, in milliseconds since 1970.
    pub taken: Option<i64>,
    /// What somebody wrote under it, as Markdown.
    pub said: String,
    /// It was put away.
    pub archived: bool,
    /// It was thrown away, and is only still there.
    pub trashed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Raw {
    title: Option<String>,
    description: Option<String>,
    photo_taken_time: Option<RawTime>,
    creation_time: Option<RawTime>,
    archived: Option<bool>,
    trashed: Option<bool>,
    // Only an album has one of these.
    date: Option<serde_json::Value>,
    access: Option<serde_json::Value>,
    album_data: Option<Box<Raw>>,
}

#[derive(Deserialize)]
struct RawTime {
    timestamp: serde_json::Value,
}

/// Seconds, as text or as a number.
fn time(raw: Option<&RawTime>) -> Option<i64> {
    let raw = &raw?.timestamp;
    let seconds = raw.as_i64().or_else(|| raw.as_str()?.parse().ok())?;
    // Google writes 0 where nobody knows.
    seconds.checked_mul(1000).filter(|at| *at != 0)
}

/// Reads some of them, in the order they were asked for.
pub fn beside(given: &[u8], bits: &[Bit]) -> Vec<std::result::Result<Beside, Error>> {
    const WHAT: &str = "what Google Photos writes about a picture";
    let one = |bit: &Bit| {
        let raw: Raw = json(given, bit, LARGEST, WHAT)?;
        let raw = raw.album_data.map_or(
            Raw {
                album_data: None,
                ..raw
            },
            |raw| *raw,
        );
        let title = one_line(raw.title.as_deref().unwrap_or_default());
        if raw.photo_taken_time.is_none() && raw.creation_time.is_none() {
            let album = raw.date.is_some() || raw.access.is_some();
            return match album && !title.is_empty() {
                true => Ok(Beside::Album { name: title }),
                false => Err(Error::not_that(WHAT)),
            };
        }
        Ok(Beside::Photo(Facts {
            name: title,
            taken: time(raw.photo_taken_time.as_ref()).or_else(|| time(raw.creation_time.as_ref())),
            said: linked(
                &as_plain_markdown(plain(raw.description.as_deref().unwrap_or_default()).trim()),
                |_| Leads::Nowhere,
            ),
            archived: raw.archived.unwrap_or_default(),
            trashed: raw.trashed.unwrap_or_default(),
        }))
    };
    bits.iter().map(one).collect()
}

/// A name as `stem`, number and ending: `IMG(2).jpg` is the second `IMG.jpg`.
fn apart(name: &str) -> (&str, u32, &str) {
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, ending),
        _ => (name, ""),
    };
    let (stem, number) = numbered(stem);
    (stem, number, ending)
}

/// `IMG(2)` is `IMG` and 2.
fn numbered(name: &str) -> (&str, u32) {
    let found = name
        .strip_suffix(')')
        .and_then(|name| name.rsplit_once('('));
    let found = found.and_then(|(name, number)| Some((name, number.parse().ok()?)));
    found.unwrap_or((name, 0))
}

/// Which picture each JSON file is about, by names of files in one folder. Google
/// cuts long names off, puts numbers in odd places, and has changed the ending:
///
/// | Picture | What is beside it |
/// | --- | --- |
/// | `boat.jpg` | `boat.jpg.json`, `boat.jpg.supplemental-metadata.json` |
/// | `boat(1).jpg` | `boat.jpg(1).json`, `boat.jpg.supplemental-metadata(1).json` |
/// | `a very long name….jpg` | `a very long name….jpg.supplemen.json` |
/// | `boat-edited.jpg` | Nothing. What is beside `boat.jpg` counts. |
/// | `boat.mp4` of `boat.heic` | The same |
///
/// Gives the number of the JSON file for each picture.
pub fn pairs(pictures: &[&str], beside: &[&str]) -> Vec<Option<usize>> {
    use std::collections::BTreeMap;
    const ENDS: &str = "supplemental-metadata";
    /// Shorter names are never cut off.
    const CUT: usize = 30;
    // By the name of the picture without its number, and that number.
    let mut known: BTreeMap<(&str, u32), usize> = BTreeMap::new();
    for (n, name) in beside.iter().enumerate() {
        let Some(name) = name.strip_suffix(".json") else {
            continue;
        };
        let (name, number) = numbered(name);
        let bare = match name.rsplit_once('.') {
            Some((bare, end)) if ENDS.starts_with(end) => bare,
            _ => name,
        };
        known.entry((bare, number)).or_insert(n);
    }
    let whole = |name: &str| {
        let (stem, number, ending) = apart(name);
        let bare = match ending {
            "" => stem.to_owned(),
            ending => format!("{stem}.{ending}"),
        };
        if let Some(found) = known.get(&(bare.as_str(), number)) {
            return Some(*found);
        }
        // Cut off: the longest one that the name begins with.
        let before = known.range(..=(bare.as_str(), u32::MAX)).rev();
        let close = before.take_while(|((cut, _), _)| cut.get(..CUT) == bare.get(..CUT));
        let mut close = close
            .filter(|((cut, of), _)| cut.len() >= CUT && *of == number && bare.starts_with(cut));
        close.next().map(|(_, found)| *found)
    };
    let direct: Vec<Option<usize>> = pictures.iter().map(|name| whole(name)).collect();
    let mut stems: BTreeMap<(&str, u32), usize> = BTreeMap::new();
    for (name, found) in pictures.iter().zip(&direct) {
        if let Some(found) = found {
            let (stem, number, _) = apart(name);
            stems.entry((stem, number)).or_insert(*found);
        }
    }
    let of_another = |name: &str| {
        let (stem, number, _) = apart(name);
        let same = stems.get(&(stem, number));
        // `-edited`, in whatever language.
        let changed = || {
            let (first, end) = stem.rsplit_once('-')?;
            let word = !end.is_empty() && end.chars().all(char::is_alphabetic);
            stems.get(&(first, number)).filter(|_| word)
        };
        same.or_else(changed).copied()
    };
    let all = pictures.iter().zip(direct);
    all.map(|(name, found)| found.or_else(|| of_another(name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_picture_it_is_about() {
        let long = "a picture with a name that is far too long for Goo";
        let cut = format!("{long}.jp.json");
        let pictures = [
            "boat.jpg",
            "boat(1).jpg",
            "boat-edited.jpg",
            "boat-bearbeitet(1).jpg",
            "new.heic",
            "new.mp4",
            &format!("{long}.jpg"),
            "short.jpg",
            "nobody.jpg",
        ];
        let beside = [
            "boat.jpg.json",
            "boat.jpg.supplemental-metadata(1).json",
            "new.heic.supplemental-meta.json",
            &cut,
            "short.jpg(1).json",
            "metadata.json",
        ];
        let expected = [
            Some(0),
            Some(1),
            Some(0),
            Some(1),
            Some(2),
            Some(2),
            Some(3),
            None,
            None,
        ];
        assert_eq!(pairs(&pictures, &beside), expected);
    }
}
