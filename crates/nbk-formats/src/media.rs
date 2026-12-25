//! Sound and video: how long, how large, and what the file says it is. The
//! pictures and the sound themselves are for the browser.

mod mkv;
mod mp4;

use crate::source::ReadSeek;
use crate::{Error, Result};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::prelude::Accessor;
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};
use std::io::{BufReader, SeekFrom};

/// What a song or a film says about itself.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    /// How long it is.
    pub seconds: Option<f64>,
    /// How wide the picture is the way people see it, in pixels.
    pub width: Option<u32>,
    /// How high.
    pub height: Option<u32>,
    /// How the picture is stored, such as `avc1`. A browser cannot play all.
    pub picture: Option<String>,
    /// How the sound is stored, such as `mp4a`.
    pub sound: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// Who made it.
    pub artist: Option<String>,
    /// The album it is on.
    pub album: Option<String>,
    /// Which one on the album.
    pub track: Option<u32>,
    /// The year it came out.
    pub year: Option<u32>,
    /// What kind of music it is.
    pub genre: Option<String>,
    /// When it was recorded, in UTC, such as `2026-12-24T11:30:00Z`.
    pub taken: Option<String>,
    /// Whether it has a cover, for [`thumbnail`](crate::photo::thumbnail).
    pub cover: bool,
}

/// Reads what a file says about itself. Only its beginning and its end are
/// looked at, however long it is.
pub fn read(mut file: impl ReadSeek) -> Result<Media> {
    file.rewind()?;
    let mut start = [0; 12];
    let read = file.read(&mut start)?;
    file.rewind()?;
    match &start[..read] {
        [0x1a, 0x45, 0xdf, 0xa3, ..] => mkv::read(BufReader::new(file)),
        [_, _, _, _, b'f', b't', b'y', b'p', kind @ ..] => {
            let mut out = mp4::read(BufReader::new(&mut file))?;
            // Music in the same kind of file has more to say.
            if out.picture.is_none() || kind.starts_with(b"M4A") {
                file.rewind()?;
                if let Ok(more) = sound(BufReader::new(file)) {
                    out = Media {
                        seconds: more.seconds.or(out.seconds),
                        sound: out.sound,
                        taken: out.taken,
                        ..more
                    };
                }
            }
            Ok(out)
        }
        [b'R', b'I', b'F', b'F', _, _, _, _, b'A', b'V', b'I', ..] => avi(file),
        _ => sound(BufReader::new(file)),
    }
}

/// The cover of a song.
pub fn cover(mut file: impl ReadSeek) -> Result<Option<Vec<u8>>> {
    file.rewind()?;
    let mut file = BufReader::new(file);
    let Ok(probe) = Probe::new(&mut file).guess_file_type() else {
        return Ok(None);
    };
    let Ok(found) = probe.read() else {
        return Ok(None);
    };
    let all = found.tags().iter().flat_map(|t| t.pictures());
    Ok(all.map(|p| p.data().to_vec()).next())
}

fn sound(file: impl ReadSeek) -> Result<Media> {
    let not = |_| Error::not_that("sound or video that we know");
    let probe = Probe::new(BufReader::new(file)).guess_file_type()?;
    let kind = probe.file_type();
    let found = probe.read().map_err(not)?;
    let seconds = found.properties().duration().as_secs_f64();
    let tag = found.primary_tag().or_else(|| found.first_tag());
    let text = |value: Option<std::borrow::Cow<'_, str>>| {
        value.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    };
    Ok(Media {
        seconds: (seconds > 0.0).then_some(seconds),
        sound: kind.map(|k| format!("{k:?}").to_lowercase()),
        title: text(tag.and_then(Accessor::title)),
        artist: text(tag.and_then(Accessor::artist)),
        album: text(tag.and_then(Accessor::album)),
        genre: text(tag.and_then(Accessor::genre)),
        track: tag.and_then(Accessor::track),
        year: tag.and_then(Accessor::date).map(|d| d.year.into()),
        cover: found.tags().iter().any(|t| t.picture_count() > 0),
        ..Media::default()
    })
}

/// Old video files from Windows have all of it at a fixed place.
fn avi(mut file: impl ReadSeek) -> Result<Media> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = vec![0; 256];
    file.read_exact(&mut head)
        .map_err(|_| Error::damaged("it stops halfway"))?;
    let number = |at: usize| {
        let bytes: [u8; 4] = head[at..at + 4].try_into().unwrap_or_default();
        u32::from_le_bytes(bytes)
    };
    if &head[24..28] != b"avih" {
        return Err(Error::damaged("its start makes no sense"));
    }
    let (each, frames) = (f64::from(number(32)), f64::from(number(48)));
    Ok(Media {
        seconds: Some(each * frames / 1e6).filter(|s| *s > 0.0),
        width: Some(number(64)),
        height: Some(number(68)),
        picture: Some(
            String::from_utf8_lossy(&head[112..116])
                .trim()
                .to_lowercase(),
        ),
        ..Media::default()
    })
}
