//! Large uploads that go on after a break.
//!
//! This is the IETF's [Resumable Uploads for HTTP][draft], version 16, which
//! Apple's own networking speaks as well. Any request that brings contents can
//! be one. Send it with `Upload-Complete: ?0` and nothing else in it, and get
//! an address back. Send the bytes there with `PATCH`, in as many parts as you
//! like. After a break, `HEAD` says how far it got. The part that is marked
//! with `Upload-Complete: ?1` gets the answer the first request would have had.
//!
//! What has arrived is flushed to disk before we say so, because the sender
//! will never send it again.
//!
//! [draft]: https://datatracker.ietf.org/doc/draft-ietf-httpbis-resumable-upload/

use crate::arriving::{Arriving, Held, disk};
use crate::door::{self, Door};
use crate::operations::{Asked, finish};
use crate::passing::{Frames, Passing, Seal, go_after};
use crate::reply::{Fail, Reply, ok};
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nbk_core::{Caller, Error, UserId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, Seek, Write};
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;
use tokio::time::Instant;

const OFFSET: HeaderName = HeaderName::from_static("upload-offset");
const COMPLETE: HeaderName = HeaderName::from_static("upload-complete");
const LENGTH: HeaderName = HeaderName::from_static("upload-length");
const LIMIT: HeaderName = HeaderName::from_static("upload-limit");
const PART: &str = "application/partial-upload";

/// How long an upload that nobody goes on with is kept.
const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);
/// How many one person can have that are not finished. Without a limit, somebody
/// could fill the disk with the beginnings of uploads.
const MOST: usize = 50;
/// One that nobody went on with for this long makes room for a new one.
const FORGOTTEN: Duration = Duration::from_secs(3600);
/// A new request waits this long for more of the part before it, once nothing is
/// arriving any more. Somebody who comes back after a break may be faster than the
/// last bytes they had sent before it.
const SETTLE: Duration = Duration::from_millis(500);
/// And this long in all, if the one before is still sending.
const MAKE_ROOM: Duration = Duration::from_secs(2);
/// How much can be lost if the power goes in the middle of one long part.
const FLUSH_EVERY: u64 = 32 << 20;

/// What is known about an upload, kept beside its bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    /// Who started it, and not whom they act as. Nobody else can go on with it.
    user: UserId,
    /// What to do once everything is here.
    asked: Asked,
    /// How much of it is safely on disk.
    offset: u64,
    /// Which key it is sealed with there.
    #[serde(default)]
    sealed: String,
    /// How much there will be, if they said so.
    length: Option<u64>,
    /// What came of it, once it is done. Kept in case the answer got lost.
    #[serde(default)]
    answer: Option<Value>,
}

/// Uploads that are not finished.
pub(crate) struct Uploads {
    folder: PathBuf,
    seal: Seal,
    live: Mutex<HashMap<String, Arc<Live>>>,
    /// Whose each one is that is not finished.
    whose: Mutex<HashMap<String, UserId>>,
}

/// One upload that a request is working on.
struct Live {
    /// Goes up when a new request comes. The one before has lost its
    /// connection without us noticing, so it makes room.
    turn: watch::Sender<u64>,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Uploads {
    /// Opens the folder that they are in, and removes the ones nobody wants.
    pub(crate) fn open(folder: PathBuf, key: Option<[u8; 32]>) -> io::Result<Self> {
        std::fs::create_dir_all(&folder)?;
        let uploads = Self {
            folder,
            seal: Seal::new(key)?,
            live: Mutex::default(),
            whose: Mutex::default(),
        };
        uploads.tidy()?;
        for file in std::fs::read_dir(&uploads.folder)? {
            let name = file?.file_name();
            let name = name.to_string_lossy();
            let Some(id) = name.strip_suffix(".note").filter(|id| is_id(id)) else {
                continue;
            };
            let note = std::fs::read(uploads.note(id)).ok();
            let note = note.and_then(|note| serde_json::from_slice::<Note>(&note).ok());
            let Some(note) = note.filter(|note| note.answer.is_none()) else {
                continue;
            };
            if note.sealed != uploads.seal.mark() {
                // With another key, or from before they were sealed. The sender still
                // has all of it, and begins again.
                for path in [uploads.part(id), uploads.note(id)] {
                    let _ = std::fs::remove_file(path);
                }
                continue;
            }
            uploads.whose().insert(id.to_owned(), note.user);
        }
        Ok(uploads)
    }

    fn whose(&self) -> std::sync::MutexGuard<'_, HashMap<String, UserId>> {
        self.whose.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a new one, unless somebody has too many under way. Those they left
    /// lying a while ago make room first.
    fn count(&self, id: &str, user: &UserId) -> Result<(), Error> {
        let mut whose = self.whose();
        let own = whose.iter().filter(|(_, one)| *one == user);
        let mut own: Vec<(Duration, String)> = own
            .map(|(id, _)| {
                let at = std::fs::metadata(self.part(id)).and_then(|part| part.modified());
                let age = at.map(|at| at.elapsed().unwrap_or_default());
                (age.unwrap_or(KEPT), id.clone())
            })
            .collect();
        own.sort_unstable();
        while own.len() >= MOST {
            let last = own
                .pop()
                .filter(|(age, id)| *age > FORGOTTEN && !self.is_live(id));
            let Some((_, old)) = last else {
                let why =
                    format!("you have {MOST} uploads that are not finished. Finish some first");
                return Err(Error::refused(why));
            };
            for path in [self.note(&old), self.part(&old)] {
                let _ = std::fs::remove_file(path);
            }
            whose.remove(&old);
        }
        whose.insert(id.to_owned(), user.clone());
        Ok(())
    }

    /// Whether a request is working on it right now.
    fn is_live(&self, id: &str) -> bool {
        let all = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(id).is_some_and(|live| Arc::strong_count(live) > 1)
    }

    pub(crate) fn folder(&self) -> &FilePath {
        &self.folder
    }

    pub(crate) fn seal(&self) -> &Seal {
        &self.seal
    }

    /// Removes uploads nobody went on with. Only files that are named like ours.
    pub(crate) fn tidy(&self) -> io::Result<()> {
        for file in std::fs::read_dir(&self.folder)? {
            let file = file?;
            let name = file.file_name();
            let name = name.to_string_lossy();
            let ours = [".part", ".note", ".note.new"]
                .iter()
                .any(|end| name.strip_suffix(end).is_some_and(is_id));
            let old = |at: SystemTime| at.elapsed().is_ok_and(|age| age > KEPT);
            if ours && file.metadata()?.modified().is_ok_and(old) {
                std::fs::remove_file(file.path())?;
                if let Some((id, _)) = name.split_once('.') {
                    self.whose().remove(id);
                }
            }
        }
        Ok(())
    }

    fn part(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.part"))
    }

    fn note(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.note"))
    }

    /// Waits for whoever works on this upload, after telling them to stop.
    fn live(&self, id: &str) -> Arc<Live> {
        let mut all = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, live| Arc::strong_count(live) > 1);
        let live = all.entry(id.to_owned()).or_insert_with(|| {
            Arc::new(Live {
                turn: watch::Sender::new(0),
                lock: Arc::default(),
            })
        });
        live.clone()
    }

    async fn read(&self, id: &str) -> Reply<Note> {
        let bytes = match tokio::fs::read(self.note(id)).await {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Error::not_found("this upload").into());
            }
            Err(e) => return Err(disk(e)),
        };
        serde_json::from_slice(&bytes)
            .map_err(|e| Error::broken(format!("the note of an upload is damaged: {e}")).into())
    }

    /// Replaces the note in one step. The bytes it speaks of are flushed before.
    async fn write(&self, id: &str, note: &Note) -> Reply<()> {
        let bytes = serde_json::to_vec(note)
            .map_err(|e| Error::broken(format!("the note of an upload: {e}")))?;
        let (to, new) = (self.note(id), self.folder.join(format!("{id}.note.new")));
        let write = move || {
            let mut file = std::fs::File::create(&new)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            std::fs::rename(new, to)
        };
        crate::wait(write).await?.map_err(disk)
    }

    async fn remove(&self, id: &str) -> Reply<()> {
        self.whose().remove(id);
        for path in [self.note(id), self.part(id)] {
            match tokio::fs::remove_file(path).await {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(disk(e)),
                _ => {}
            }
        }
        Ok(())
    }
}

/// IDs become names of files, so nothing else gets through.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a request wants to be one of these.
pub(crate) fn wanted(headers: &HeaderMap) -> bool {
    headers.contains_key(COMPLETE)
}

fn number(headers: &HeaderMap, name: HeaderName) -> Reply<Option<u64>> {
    let Some(value) = headers.get(&name) else {
        return Ok(None);
    };
    let value = value
        .to_str()
        .ok()
        .and_then(|text| text.trim().parse().ok());
    match value {
        Some(value) => Ok(Some(value)),
        None => Err(Error::bad_input(name.as_str(), "must be a number").into()),
    }
}

fn complete(headers: &HeaderMap) -> Reply<bool> {
    match headers.get(COMPLETE).map(HeaderValue::as_bytes) {
        Some(b"?1") => Ok(true),
        Some(b"?0") => Ok(false),
        _ => Err(Error::bad_input(COMPLETE.as_str(), "must be ?1 or ?0").into()),
    }
}

/// How far an upload is, in headers.
fn state(status: StatusCode, note: &Note) -> Response {
    let mut out = (status, Body::empty()).into_response();
    let headers = out.headers_mut();
    headers.insert(OFFSET, note.offset.into());
    let done = if note.answer.is_some() { "?1" } else { "?0" };
    headers.insert(COMPLETE, HeaderValue::from_static(done));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let limit = format!("max-age={}", KEPT.as_secs());
    if let Ok(limit) = HeaderValue::from_str(&limit) {
        headers.insert(LIMIT, limit);
    }
    if let Some(length) = note.length {
        headers.insert(LENGTH, length.into());
    }
    out
}

/// The first request: an operation that brings contents, now or later.
pub(crate) async fn begin(
    door: &Arc<Door>,
    caller: &Caller,
    mut asked: Asked,
    body: Arriving,
    headers: &HeaderMap,
) -> Reply {
    let last = complete(headers)?;
    let length = number(headers, LENGTH)?;
    // Says now what is wrong with the input, and not after an hour of sending.
    asked.clone().request()?;
    let id = door::random_id()?;
    // If the last answer gets lost, asking again must not do it twice.
    asked.request.get_or_insert_with(|| format!("upload-{id}"));
    let note = Note {
        user: caller.really.as_ref().unwrap_or(&caller.user).clone(),
        asked,
        offset: 0,
        sealed: door.uploads.seal.mark().to_owned(),
        length,
        answer: None,
    };
    let (counted, user, new) = (door.clone(), note.user.clone(), id.clone());
    crate::wait(move || counted.uploads.count(&new, &user)).await??;
    let part = door.uploads.part(&id);
    let made = crate::wait(move || std::fs::File::create_new(part)).await?;
    let noted = match made {
        Ok(_) => door.uploads.write(&id, &note).await,
        Err(e) => Err(disk(e)),
    };
    if noted.is_err() {
        door.uploads.remove(&id).await?;
    }
    noted?;
    let part = Part {
        body,
        last,
        turn: 0,
    };
    let work = (door.clone(), caller.clone(), id.clone());
    let done = crate::see_through(async move {
        let (door, caller, id) = work;
        let live = door.uploads.live(&id);
        let done = go_on(door.clone(), caller, id.clone(), note, part, live).await;
        if done.is_err() {
            // Nobody has heard of this upload yet, so nobody will go on with it.
            door.uploads.remove(&id).await?;
        }
        done
    });
    let mut out = done.await??;
    if !last {
        *out.status_mut() = StatusCode::CREATED;
        let place = HeaderValue::from_str(&format!("/uploads/{id}"));
        let place = place.map_err(|_| Error::broken("an upload has an odd ID"))?;
        out.headers_mut().insert(header::LOCATION, place);
    }
    Ok(out)
}

/// `/uploads/{id}`: go on, ask how far it is, or give up.
pub(crate) async fn upload(
    State(door): State<Arc<Door>>,
    Path(id): Path<String>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    let caller = door.enter(&parts, None).await?;
    if !is_id(&id) {
        return Err(Error::not_found("this upload").into());
    }
    // Looked at before anything else, so nobody can stop somebody else's upload.
    if door.uploads.read(&id).await?.user != caller.user {
        return Err(Error::not_found("this upload").into());
    }
    let live = door.uploads.live(&id);
    let mut turn = 0;
    live.turn.send_modify(|now| {
        *now += 1;
        turn = *now;
    });
    let alone = live.lock.clone().lock_owned().await;

    let note = door.uploads.read(&id).await?;
    match parts.method {
        Method::HEAD | Method::GET => Ok(state(StatusCode::NO_CONTENT, &note)),
        Method::DELETE => {
            door.uploads.remove(&id).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        Method::PATCH => {
            let kind = parts.headers.get(header::CONTENT_TYPE);
            if kind.is_none_or(|kind| kind.as_bytes() != PART.as_bytes()) {
                let error = Error::bad_input("content-type", format!("must be {PART}"));
                return Err(Fail::with(error, StatusCode::UNSUPPORTED_MEDIA_TYPE));
            }
            let last = complete(&parts.headers)?;
            let from = number(&parts.headers, OFFSET)?;
            let from = from.ok_or_else(|| Error::bad_input(OFFSET.as_str(), "is required"))?;
            if from != note.offset {
                return Ok(state(StatusCode::CONFLICT, &note));
            }
            let caller = match note.asked.act_as.as_deref() {
                None => caller,
                act_as => door.enter(&parts, act_as).await?,
            };
            if let Some(answer) = &note.answer {
                return Ok(done(answer));
            }
            let body = Arriving(body);
            let part = Part { body, last, turn };
            // Whoever sent it may be gone before it is on disk. It gets there
            // anyway, and nobody else touches the file until then.
            crate::see_through(async move {
                let _alone = alone;
                go_on(door, caller, id, note, part, live).await
            })
            .await?
        }
        _ => {
            let error = Error::unsupported(format!("{} for an upload", parts.method));
            Err(Fail::with(error, StatusCode::METHOD_NOT_ALLOWED))
        }
    }
}

/// The next bytes of an upload.
struct Part {
    body: Arriving,
    /// Whether nothing comes after them.
    last: bool,
    /// The turn of the request that brings them. A higher one is waiting.
    turn: u64,
}

/// What the first request would have been answered.
fn done(answer: &Value) -> Response {
    let mut out = ok(answer);
    let headers = out.headers_mut();
    headers.insert(COMPLETE, HeaderValue::from_static("?1"));
    out
}

fn made_room() -> Fail {
    Error::refused("another request went on with this upload").into()
}

/// Takes in one part, and does the operation if it was the last one.
async fn go_on(
    door: Arc<Door>,
    caller: Caller,
    id: String,
    mut note: Note,
    mut part: Part,
    live: Arc<Live>,
) -> Reply {
    let mut turn = live.turn.subscribe();
    let path = door.uploads.part(&id);
    let (here, offset) = (path.clone(), note.offset);
    let file = move || {
        let mut both = std::fs::OpenOptions::new();
        let mut file = both.read(true).write(true).open(here)?;
        // Whatever is after that was never confirmed.
        let end = go_after(&mut file, offset)?;
        file.set_len(end)?;
        file.seek(io::SeekFrom::Start(end))?;
        Ok(file)
    };
    let file = crate::wait(file).await?.map_err(disk)?;
    let mut file = tokio::fs::File::from_std(file);
    let mut frames = Frames::after(&door.uploads.seal, &id, note.offset);
    let (mut at, mut broke) = (note.offset, None);
    // Until when this can go on, once somebody is waiting for it to end.
    let mut until = None;
    loop {
        // What is here already always comes first. Only waiting is cut short.
        let piece = tokio::select! {
            biased;
            piece = part.body.next() => piece,
            _ = turn.wait_for(|now| *now > part.turn), if until.is_none() => {
                until = Some(Instant::now() + MAKE_ROOM);
                continue;
            }
            () = tokio::time::sleep(SETTLE), if until.is_some() => Err(made_room()),
        };
        match piece {
            Ok(Some(piece)) => {
                at += piece.len() as u64;
                if note.length.is_some_and(|length| at > length) {
                    return Err(Error::bad_input("body", "is longer than was announced").into());
                }
                let sealed = frames.add(&piece).map_err(disk)?;
                file.write_all(&sealed).await.map_err(disk)?;
                if at - note.offset >= FLUSH_EVERY {
                    keep(&door, &id, &mut file, &mut frames, &mut note, at).await?;
                }
                // Whoever sends without a pause would never get to wait above.
                if *turn.borrow() > part.turn {
                    let until = *until.get_or_insert_with(|| Instant::now() + MAKE_ROOM);
                    if Instant::now() > until {
                        broke = Some(made_room());
                        break;
                    }
                }
            }
            Ok(None) => break,
            Err(e) => {
                broke = Some(e);
                break;
            }
        }
    }
    keep(&door, &id, &mut file, &mut frames, &mut note, at).await?;
    drop(file);
    if let Some(broke) = broke {
        return Err(broke);
    }
    if !part.last {
        return Ok(state(StatusCode::NO_CONTENT, &note));
    }
    if note.length.is_some_and(|length| at != length) {
        return Err(Error::bad_input("body", "is shorter than was announced").into());
    }
    let (from, seal, whose) = (path.clone(), door.uploads.seal.clone(), id.clone());
    let file = move || Passing::open(&seal, &whose, std::fs::File::open(from)?, at);
    let file = crate::wait(file).await?;
    let held = Held::File(file.map_err(disk)?);
    let answer = finish(&door, &caller, note.asked.clone(), held).await?;
    let answer = serde_json::to_value(&answer)
        .map_err(|e| Error::broken(format!("the answer is not JSON: {e}")))?;
    // The core has the bytes now. The answer stays, in case it gets lost.
    let out = done(&answer);
    note.answer = Some(answer);
    // Its note stays, in case the answer gets lost, and counts no more.
    door.uploads.whose().remove(&id);
    door.uploads.write(&id, &note).await?;
    tokio::fs::remove_file(path).await.map_err(disk)?;
    Ok(out)
}

async fn keep(
    door: &Door,
    id: &str,
    file: &mut tokio::fs::File,
    frames: &mut Frames,
    note: &mut Note,
    at: u64,
) -> Reply<()> {
    if at == note.offset {
        return Ok(());
    }
    let sealed = frames.rest().map_err(disk)?;
    file.write_all(&sealed).await.map_err(disk)?;
    file.flush().await.map_err(disk)?;
    file.sync_data().await.map_err(disk)?;
    note.offset = at;
    door.uploads.write(id, note).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One from before they were sealed, or with another key, cannot be read. The
    /// sender begins again. An answer that may have got lost stays.
    #[test]
    fn what_cannot_be_opened_any_more_begins_again() {
        let folder = tempfile::tempdir().unwrap();
        let (one, other) = (Some([1; 32]), Some([2; 32]));
        let mark = Seal::new(one).unwrap().mark().to_owned();
        let write = |id: char, sealed: Value, answer: Value| {
            let id = id.to_string().repeat(32);
            let asked =
                serde_json::json!({ "op": "create", "input": {}, "request": null, "act_as": null });
            let mut note = serde_json::json!({ "user": "u-sam", "asked": asked, "offset": 2, "length": null, "answer": answer });
            if !sealed.is_null() {
                note["sealed"] = sealed;
            }
            std::fs::write(folder.path().join(format!("{id}.note")), note.to_string()).unwrap();
            std::fs::write(folder.path().join(format!("{id}.part")), "hi").unwrap();
        };
        write('a', Value::Null, Value::Null);
        write('b', mark.into(), Value::Null);
        write('c', Value::Null, serde_json::json!({}));
        let left = || {
            let all = std::fs::read_dir(folder.path()).unwrap();
            let mut all: Vec<String> = all
                .map(|one| one.unwrap().file_name().into_string().unwrap())
                .map(|name| format!("{}{}", &name[..1], &name[32..]))
                .collect();
            all.sort();
            all
        };
        let opened = Uploads::open(folder.path().to_owned(), one).unwrap();
        assert_eq!(left(), ["b.note", "b.part", "c.note", "c.part"]);
        assert_eq!(opened.whose().len(), 1);
        Uploads::open(folder.path().to_owned(), other).unwrap();
        assert_eq!(left(), ["c.note", "c.part"]);
    }
}
