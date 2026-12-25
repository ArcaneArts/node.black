//! Sending contents, in parts if there are many bytes.
//!
//! This is the IETF's Resumable Uploads for HTTP. The first request gives an
//! address, and the parts go there. A device asks by hash, so the address of each
//! hash is remembered, also when the program ends in between.

use crate::{PART, Remote, gone, read};
use nbk_core::op;
use nbk_core::{Bytes, Error, Result, Uploaded};
use nbk_driver::{Blob, Value};
use reqwest::{Method, Response, header};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Where the uploads are that were begun, by the hash of what is uploaded.
pub(crate) struct Uploads {
    file: Option<PathBuf>,
    places: Mutex<BTreeMap<String, String>>,
}

impl Uploads {
    pub fn open(folder: Option<PathBuf>) -> Self {
        let file = folder.map(|folder| folder.join("uploads.json"));
        let read = file.as_ref().and_then(|file| std::fs::read(file).ok());
        // If it cannot be read, uploads start over and nothing else happens.
        let places = read.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            file,
            places: Mutex::new(places.unwrap_or_default()),
        }
    }

    fn places(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn place(&self, hash: &str) -> Option<String> {
        self.places().get(hash).cloned()
    }

    fn remember(&self, hash: &str, place: Option<&str>) {
        let mut places = self.places();
        match place {
            Some(place) => places.insert(hash.to_owned(), place.to_owned()),
            None => places.remove(hash),
        };
        let Some(file) = &self.file else { return };
        let new = file.with_extension("new");
        let written = serde_json::to_vec(&*places)
            .map(|bytes| std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, file)));
        // Without the note, an upload starts over after the next start.
        drop(written);
    }
}

/// How far an upload is, as the server says.
fn offset(answer: &Response) -> Option<u64> {
    let value = answer.headers().get("upload-offset")?;
    value.to_str().ok()?.trim().parse().ok()
}

/// What came of sending a part.
enum Sent {
    /// So much is there.
    Has(u64),
    /// That was all, and this is the answer to the first request.
    Done(Value),
    /// The server does not know this upload.
    Unknown,
}

impl Remote {
    /// One part of something large, or only the question how much is there.
    pub(crate) fn part(&self, ask: &op::UploadPart, bytes: Option<Bytes>) -> Result<Uploaded> {
        let place = match self.uploads.place(&ask.hash) {
            Some(place) => place,
            None => {
                let label = serde_json::json!({ "label": ask.label });
                let path = format!("/v1/upload?{}", crate::query(&label, None));
                let place = self.begin(&path, Some(ask.bytes))?;
                self.uploads.remember(&ask.hash, Some(&place));
                place
            }
        };
        let sent = match bytes {
            Some(mut bytes) => {
                let mut part = Vec::new();
                bytes.read_to_end(&mut part).map_err(crate::broken)?;
                let last = ask.start + part.len() as u64 >= ask.bytes;
                self.push(&place, ask.start, part, last)?
            }
            None => self.has(&place)?,
        };
        // Everything arrived, and the answer to the last part did not.
        let sent = match sent {
            Sent::Has(have) if have >= ask.bytes => self.push(&place, have, Vec::new(), true)?,
            sent => sent,
        };
        match sent {
            Sent::Has(have) => Ok(Uploaded { have, blob: None }),
            Sent::Done(answer) => {
                // If the server forgets the contents, they have to be sent again, and
                // not only be asked for.
                self.uploads.remember(&ask.hash, None);
                let blob: Blob = serde_json::from_value(answer).map_err(crate::broken)?;
                let have = ask.bytes;
                // Something else arrived than was sent. The next time it starts over.
                let blob = Some(blob).filter(|blob| blob.id == ask.hash);
                Ok(Uploaded { have, blob })
            }
            Sent::Unknown => {
                self.uploads.remember(&ask.hash, None);
                Ok(Uploaded {
                    have: 0,
                    blob: None,
                })
            }
        }
    }

    /// Contents that belong to an operation. In one request, or in parts if there
    /// are many bytes. Goes on after a cut, as long as somebody answers.
    pub(crate) fn whole(&self, path: &str, mut bytes: Bytes) -> Result<Value> {
        let mut read_part = || -> Result<Vec<u8>> {
            let mut part = Vec::new();
            let read = (&mut bytes).take(PART as u64).read_to_end(&mut part);
            read.map_err(crate::broken)?;
            Ok(part)
        };
        let mut part = read_part()?;
        if part.len() < PART {
            let ask = self.ask(Method::POST, path)?;
            let kind = "application/octet-stream";
            return self.json(ask.header(header::CONTENT_TYPE, kind).body(part));
        }
        let place = self.begin(path, None)?;
        let mut at = 0_u64;
        loop {
            let next = read_part()?;
            let last = next.is_empty();
            let end = at + part.len() as u64;
            let mut tries = 0;
            while at < end || last {
                let from = part.len() - (end - at) as usize;
                match self.push(&place, at, part[from..].to_vec(), last) {
                    Ok(Sent::Has(have)) if have > at && have <= end => at = have,
                    Ok(Sent::Done(answer)) if last => return Ok(answer),
                    Err(e) if e != gone() => return Err(e),
                    // Part of it may have arrived all the same.
                    _ => {
                        tries += 1;
                        if tries > 4 {
                            return Err(gone());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(300 << tries));
                        if let Ok(Sent::Has(have)) = self.has(&place)
                            && (at..=end).contains(&have)
                        {
                            at = have;
                        }
                    }
                }
            }
            part = next;
        }
    }

    /// Asks for a place to send something large to.
    fn begin(&self, path: &str, size: Option<u64>) -> Result<String> {
        let mut ask = self
            .ask(Method::POST, path)?
            .header("upload-complete", "?0")
            .header(header::CONTENT_LENGTH, 0);
        if let Some(size) = size {
            ask = ask.header("upload-length", size);
        }
        self.wait(async move {
            let answer = ask.send().await.map_err(|_| gone())?;
            if !answer.status().is_success() {
                return Err(read(answer).await.map_or_else(|e| e, |_| gone()));
            }
            let place = answer.headers().get(header::LOCATION);
            let place = place.and_then(|place| place.to_str().ok());
            // The key goes along, so it has to be on the same server.
            let place = place.filter(|place| place.starts_with("/uploads/"));
            let missing = || Error::broken("the server gave no place for an upload");
            place.map(str::to_owned).ok_or_else(missing)
        })
    }

    /// How much of an upload the server has.
    fn has(&self, place: &str) -> Result<Sent> {
        let ask = self.ask(Method::HEAD, place)?;
        self.wait(async move {
            let answer = ask.send().await.map_err(|_| gone())?;
            match offset(&answer) {
                Some(have) => Ok(Sent::Has(have)),
                None if answer.status().as_u16() == 404 => Ok(Sent::Unknown),
                // There is no body that could say more.
                None => Err(crate::refusal(answer.status(), Value::Null)),
            }
        })
    }

    fn push(&self, place: &str, from: u64, part: Vec<u8>, last: bool) -> Result<Sent> {
        let end = from + part.len() as u64;
        let ask = self
            .ask(Method::PATCH, place)?
            .header(header::CONTENT_TYPE, "application/partial-upload")
            .header("upload-offset", from)
            .header("upload-complete", if last { "?1" } else { "?0" })
            .body(part);
        self.wait(async move {
            let answer = ask.send().await.map_err(|_| gone())?;
            let (status, has) = (answer.status(), offset(&answer));
            match has {
                // It has another part than we thought, and says which.
                Some(has) if status.as_u16() == 409 => return Ok(Sent::Has(has)),
                Some(has) if status.is_success() && !last => return Ok(Sent::Has(has)),
                None if status.is_success() && !last => return Ok(Sent::Has(end)),
                _ => {}
            }
            match read(answer).await {
                Ok(answer) => Ok(Sent::Done(answer)),
                Err(Error::NotFound { .. }) => Ok(Sent::Unknown),
                Err(e) => Err(e),
            }
        })
    }
}
