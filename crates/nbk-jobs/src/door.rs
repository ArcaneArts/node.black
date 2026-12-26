//! The way of a job back to the node it is for.
//!
//! It is ordinary HTTP, because that is what Git and the actions of GitHub speak. But
//! it does not go over the network by itself: the program on the computer listens
//! there, and carries each connection through the line that it has with us anyway. So
//! nothing of this can be reached from anywhere else, it is encrypted without a
//! certificate, and it works where the computer cannot reach our address, such as
//! behind a proxy.
//!
//! Only the server begins streams on that line. So a few of them always wait at the
//! computer, and whenever one is used, another takes its place.
//!
//! What is behind it, for a job that has the key:
//!
//! - `/owner/name/…`: the node, by the protocol its driver answers.
//! - `/api/v3/repos/owner/name/…`: the same, below `github/`. The driver answers the few
//!   questions of GitHub's API that it knows.
//! - `/_apis/artifactcache/…` and `/twirp/…`: caches and files, the way `actions/cache`
//!   and `actions/upload-artifact` ask for them.
//! - `/nbk/bytes/…`: the bytes of those, at an address that is signed.

use crate::engine::caller;
use crate::kept::{CACHES, Kept, New, Sort};
use crate::store::Job;
use crate::{Inner, Result, wrong};
use bytes::Bytes;
use futures_util::TryStreamExt as _;
use hmac::{Hmac, KeyInit as _, Mac as _};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, Limited, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::{Method, Request, Response, StatusCode, header};
use nbk_core::{Error, Target, Time};
use nbk_dial::Here;
use nbk_driver::{Ask, Body, JobDoor};
use nbk_link::words::jobs::{Ask as Wants, Said};
use nbk_link::words::{Open, what};
use nbk_link::{Out, Piece, Stream};
use serde_json::{Value, json};
use sha2::Sha256;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _, DuplexStream};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::sleep;
use tokio_util::io::{ReaderStream, StreamReader};

/// How many streams wait at a computer, and how many there can be for one job.
const IDLE: usize = 4;
const MOST: usize = 64;
/// How long to wait after something went wrong with one.
const AGAIN: Duration = Duration::from_secs(2);
/// How much is on its way inside of here.
const PART: usize = 64 << 10;
/// The longest question that is not a file.
const LONGEST: usize = 1 << 20;
/// How large a file can be that a job hands over.
const LARGEST: u64 = 8 << 30;

type Reply = Response<UnsyncBoxBody<Bytes, std::io::Error>>;

/// Behind the door of one try of a job.
struct Room {
    inner: Arc<Inner>,
    job: Job,
    door: JobDoor,
    key: String,
    /// What the computer called us, for addresses that we give out.
    host: String,
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for n in 0..=three.len() {
            out.push(char::from(SIGNS[(all >> (18 - 6 * n) & 63) as usize]));
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut have, mut bits) = (Vec::new(), 0_u32, 0);
    for sign in text.trim_end_matches('=').bytes() {
        let value = match sign {
            b'A'..=b'Z' => sign - b'A',
            b'a'..=b'z' => sign - b'a' + 26,
            b'0'..=b'9' => sign - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        have = have << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((have >> bits) as u8);
            have &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Compares without telling by the time it takes how much was right.
fn same(a: &str, b: &str) -> bool {
    let different = a
        .bytes()
        .zip(b.bytes())
        .fold(0, |sum, (a, b)| sum | (a ^ b));
    a.len() == b.len() && different == 0
}

impl Inner {
    /// Something only we can write, about one thing.
    async fn signed(&self, about: &str) -> Result<String> {
        let make = || async {
            let mut new = [0_u8; 32];
            getrandom::fill(&mut new).map_err(wrong)?;
            let new: String = new.iter().map(|b| format!("{b:02x}")).collect();
            self.tree().own_key("doors", move || new).await
        };
        let key = self.doors.get_or_try_init(make).await?;
        let mac = Hmac::<Sha256>::new_from_slice(key.reveal().as_bytes());
        let mut mac = mac.map_err(wrong)?;
        mac.update(about.as_bytes());
        Ok(base64(&mac.finalize().into_bytes()))
    }

    /// The key for the door of one try. The same after a start of the server, because
    /// the job goes on through that. It looks like a token of GitHub, because their
    /// programs look into it for the IDs of the run and the job.
    pub async fn door_key(&self, job: &Job, turn: u32) -> Result<String> {
        let run = job.wanted.door.as_ref().map_or("", |door| &*door.run);
        let says = json!({ "scp": format!("Actions.Results:{run}:{}", job.id), "try": turn });
        let head = base64(br#"{"typ":"JWT","alg":"HS256"}"#);
        let body = format!("{head}.{}", base64(says.to_string().as_bytes()));
        let sign = self
            .signed(&format!("door\n{}\n{turn}\n{body}", job.node))
            .await?;
        Ok(format!("{body}.{sign}"))
    }

    /// Keeps streams for a job waiting at its computer, for as long as this is polled.
    pub async fn doors(&self, job: &Job, turn: u32, here: &Here) {
        let Some(inner) = self.me() else {
            return std::future::pending().await;
        };
        let key = loop {
            match self.door_key(job, turn).await {
                Ok(key) => break key,
                Err(e) => (self.trouble)(&format!("the door of job {}: {e}", job.id)),
            }
            sleep(AGAIN).await;
        };
        let room = Arc::new(Room {
            inner,
            job: job.clone(),
            door: job.wanted.door.clone().unwrap_or_default(),
            key,
            host: String::new(),
        });
        let (used, mut was_used) = mpsc::channel::<()>(MOST);
        let (mut all, mut idle) = (JoinSet::new(), 0);
        loop {
            while idle < IDLE && all.len() < MOST {
                let (room, link, used) = (room.clone(), here.link.clone(), used.clone());
                let ask = Wants::Door {
                    job: job.id.clone(),
                    turn,
                };
                let open = Open {
                    what: what::JOBS.into(),
                    who: crate::attend::who(job),
                    ask: serde_json::to_value(ask).unwrap_or_default(),
                };
                all.spawn(async move {
                    let Ok(mut stream) = link.open(&open).await else {
                        return false;
                    };
                    let yes = stream.into.note::<Said>().await;
                    if !matches!(yes, Ok(Some(Said::Yes))) {
                        return false;
                    }
                    room.serve(stream, used).await
                });
                idle += 1;
            }
            tokio::select! {
                Some(()) = was_used.recv() => idle -= 1,
                Some(done) = all.join_next() => if !done.unwrap_or(false) {
                    // It was never used. The line may be gone, or the job is over.
                    idle -= 1;
                    sleep(AGAIN).await;
                },
            }
        }
    }
}

impl Room {
    /// Serves one connection. Whether anybody used it.
    async fn serve(self: Arc<Self>, stream: Stream, used: mpsc::Sender<()>) -> bool {
        let Stream { out, mut into } = stream;
        // Nothing is read as HTTP before there is something.
        let first = match into.next().await {
            Ok(Piece::Bytes(bytes)) => bytes,
            _ => return false,
        };
        let _ = used.send(()).await;
        let (ours, theirs) = tokio::io::duplex(PART);
        let (from, mut to) = tokio::io::split(theirs);
        let arriving = async {
            let mut next = Some(first);
            while let Some(bytes) = next {
                if to.write_all(&bytes).await.is_err() {
                    return;
                }
                next = match into.next().await {
                    Ok(Piece::Bytes(bytes)) => Some(bytes),
                    _ => None,
                };
            }
            let _ = to.shutdown().await;
        };
        let answering = {
            let service = hyper::service::service_fn(move |ask| {
                let room = self.clone();
                async move { Ok::<_, std::convert::Infallible>(room.answer(ask).await) }
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.half_close(true);
            http.serve_connection(hyper_util::rt::TokioIo::new(ours), service)
        };
        let leaving = leave(from, &out);
        let both = async { tokio::join!(answering, leaving) };
        tokio::select! {
            _ = both => {}
            // Whoever asked has closed their side. The answer may still be on its way.
            () = async { arriving.await; sleep(Duration::from_secs(3600)).await } => {}
        }
        let _ = out.end().await;
        true
    }

    async fn answer(&self, ask: Request<Incoming>) -> Reply {
        match self.route(ask).await {
            Ok(reply) => reply,
            Err(e) => {
                let status = match &e {
                    Error::NotFound { .. } => StatusCode::NOT_FOUND,
                    Error::NoAccess { .. } => StatusCode::FORBIDDEN,
                    Error::BadInput { .. } => StatusCode::BAD_REQUEST,
                    Error::Conflict { .. } => StatusCode::CONFLICT,
                    Error::SignedOut | Error::CutOff => StatusCode::UNAUTHORIZED,
                    Error::Unsupported { .. } => StatusCode::NOT_IMPLEMENTED,
                    Error::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
                    _ => StatusCode::INTERNAL_SERVER_ERROR,
                };
                say(
                    status,
                    &json!({ "message": e.to_string(), "msg": e.to_string() }),
                )
            }
        }
    }

    /// Whether somebody has the key: as a password, or as what `actions` send.
    fn has_key(&self, ask: &Request<Incoming>) -> bool {
        let sent = ask.headers().get(header::AUTHORIZATION);
        let sent = sent.and_then(|sent| sent.to_str().ok());
        let Some((how, what)) = sent.and_then(|sent| sent.split_once(' ')) else {
            return false;
        };
        if !how.eq_ignore_ascii_case("basic") {
            return same(what.trim(), &self.key);
        }
        let both = from_base64(what.trim()).and_then(|both| String::from_utf8(both).ok());
        let password = both.as_deref().and_then(|both| both.split_once(':'));
        password.is_some_and(|(_, password)| same(password, &self.key))
    }

    async fn route(&self, ask: Request<Incoming>) -> Result<Reply> {
        let path = ask.uri().path().to_owned();
        let host = ask
            .headers()
            .get(header::HOST)
            .and_then(|host| host.to_str().ok());
        let host = host.unwrap_or(&self.host).to_owned();
        if let Some(rest) = path.strip_prefix("/nbk/bytes/") {
            return self.bytes(rest, ask).await;
        }
        if !self.has_key(&ask) {
            let mut reply = say(
                StatusCode::UNAUTHORIZED,
                &json!({ "message": "this needs the key of the job" }),
            );
            let how = header::HeaderValue::from_static("Basic realm=\"job\"");
            reply.headers_mut().insert(header::WWW_AUTHENTICATE, how);
            return Ok(reply);
        }
        // A key does not outlive what whoever started the job may do.
        let who = &self.job.wanted.who;
        if !self.inner.tree().may_go_on(who, &self.job.node).await? {
            return Err(Error::SignedOut);
        }
        if let Some(rest) = path.strip_prefix("/_apis/artifactcache/") {
            return self.old_caches(rest, ask, &host).await;
        }
        if let Some(rest) = path.strip_prefix("/twirp/github.actions.results.api.v1.") {
            return self.results(rest, ask, &host).await;
        }
        let missing = || Error::not_found(path.clone());
        if let Some(rest) = path.strip_prefix("/api/v3/") {
            let rest = rest
                .strip_prefix("repos/")
                .and_then(|rest| self.below(rest));
            let rest = rest.ok_or_else(missing)?;
            return self.pass_on(format!("github/{rest}"), ask).await;
        }
        let rest = self
            .below(path.trim_start_matches('/'))
            .ok_or_else(missing)?;
        self.pass_on(rest, ask).await
    }

    /// What comes after the name of the node.
    fn below(&self, path: &str) -> Option<String> {
        let name = self.door.name.len();
        let (first, rest) = path.split_at_checked(name)?;
        let rest = rest.strip_prefix(".git").unwrap_or(rest);
        let fits = first.eq_ignore_ascii_case(&self.door.name);
        let rest = rest.strip_prefix('/').or(rest.is_empty().then_some(""));
        rest.filter(|_| fits).map(str::to_owned)
    }

    /// Gives a request to the driver of the node.
    async fn pass_on(&self, path: String, ask: Request<Incoming>) -> Result<Reply> {
        let query = ask.uri().query().unwrap_or("").to_owned();
        let method = ask.method().to_string();
        let ours = |name: &header::HeaderName| name != header::AUTHORIZATION && name != MARK;
        let headers = ask.headers().iter().filter(|(name, _)| ours(name));
        let text = |value: &header::HeaderValue| value.to_str().ok().map(str::to_owned);
        let headers = headers.filter_map(|(name, it)| Some((name.to_string(), text(it)?)));
        let mut headers: Vec<_> = headers.collect();
        headers.push((MARK.into(), self.job.id.clone()));
        let tree = self.inner.tree();
        let node = &self.job.node;
        let needs = tree.needs_write(node, method.clone(), path.clone(), query.clone());
        if !self.door.write && needs.await? {
            let why = "the key of this job only reads. `permissions: contents: write` changes that";
            return Ok(say(StatusCode::FORBIDDEN, &json!({ "message": why })));
        }
        let long = ask.headers().get(header::CONTENT_LENGTH);
        let bytes = long.and_then(|long| long.to_str().ok()?.parse().ok());
        let from = ask.into_body().into_data_stream();
        let from = StreamReader::new(from.map_err(std::io::Error::other));
        let ask = Ask {
            method,
            path,
            query,
            headers,
            body: Body {
                bytes,
                from: Box::new(from),
            },
        };
        let caller = caller(&self.job.wanted.who);
        let target = Target::Ref(node.clone().into());
        let answer = self.inner.core.answer(&caller, &target, ask).await?;
        let mut reply = Response::builder().status(answer.status);
        for (name, value) in &answer.headers {
            reply = reply.header(name, value);
        }
        let body = StreamBody::new(ReaderStream::new(answer.body.from).map_ok(Frame::data));
        reply.body(BodyExt::boxed_unsync(body)).map_err(wrong)
    }

    async fn asked(&self, ask: Request<Incoming>) -> Result<Value> {
        let all = Limited::new(ask.into_body(), LONGEST).collect().await;
        let all = all.map_err(|e| Error::bad_input("body", e.to_string()))?;
        let read = serde_json::from_slice(&all.to_bytes());
        read.map_err(|e| Error::bad_input("body", e.to_string()))
    }

    /// The address of some bytes. Whoever has it needs no key, because the programs of
    /// GitHub do not send one there.
    async fn address(&self, number: i64, host: &str, does: &str) -> Result<String> {
        let sign = self.signature(number, does).await?;
        Ok(format!(
            "http://{host}/nbk/bytes/{number}?does={does}&sig={sign}"
        ))
    }

    async fn signature(&self, number: i64, does: &str) -> Result<String> {
        let about = format!("bytes\n{}\n{number}\n{does}\n{}", self.job.id, self.key);
        self.inner.signed(&about).await
    }

    /// What a job brings, or gets, by such an address.
    async fn bytes(&self, rest: &str, ask: Request<Incoming>) -> Result<Reply> {
        let missing = || Error::not_found("these bytes");
        let number: i64 = rest.parse().map_err(|_| missing())?;
        let query = ask.uri().query().unwrap_or("").to_owned();
        let of = |name: &str| {
            let mut all = query.split('&').filter_map(|one| one.split_once('='));
            all.find(|(known, _)| *known == name)
                .map(|(_, value)| unescaped(value))
        };
        let does = of("does").unwrap_or_default();
        let sign = self.signature(number, &does).await?;
        if !same(&of("sig").unwrap_or_default(), &sign) {
            return Err(missing());
        }
        let store = &self.inner.store;
        if does == "get" {
            let kind = of("rsct");
            return give(&store.kept_at(number), &ask, kind.as_deref(), of("rscd")).await;
        }
        let kept = store.arriving(&self.job.id, number)?.ok_or_else(missing)?;
        let parts = store.kept_parts(number);
        tokio::fs::create_dir_all(&parts).await.map_err(wrong)?;
        let most = if does == "cache" { CACHES } else { LARGEST };
        match (ask.method(), of("comp").as_deref()) {
            (&Method::PUT, Some("block")) => {
                let id = of("blockid").unwrap_or_default();
                let name: String = id.bytes().take(200).map(|b| format!("{b:02x}")).collect();
                let place = parts.join(format!("b{name}"));
                take(ask, &place, 0, self.room(most).await?).await?;
            }
            (&Method::PUT, Some("blocklist")) => {
                let list = Limited::new(ask.into_body(), 16 << 20).collect().await;
                let list = list.map_err(|e| Error::bad_input("body", e.to_string()))?;
                let list = String::from_utf8_lossy(&list.to_bytes()).into_owned();
                let whole = parts.join("whole");
                let mut to = tokio::fs::File::create(&whole).await.map_err(wrong)?;
                for id in blocks(&list) {
                    let name: String = id.bytes().map(|b| format!("{b:02x}")).collect();
                    let part = parts.join(format!("b{name}"));
                    let part = tokio::fs::File::open(&part).await;
                    let mut part =
                        part.map_err(|_| Error::bad_input("body", "names a part that never came"))?;
                    tokio::io::copy(&mut part, &mut to).await.map_err(wrong)?;
                }
                to.flush().await.map_err(wrong)?;
            }
            (&Method::PUT, None) => {
                take(ask, &parts.join("whole"), 0, self.room(most).await?).await?;
            }
            _ => return Err(Error::unsupported("this way of bringing bytes")),
        }
        let _ = kept;
        let mut reply = say(StatusCode::CREATED, &Value::Null);
        let tag = header::HeaderValue::from_static("\"1\"");
        reply.headers_mut().insert(header::ETAG, tag);
        Ok(reply)
    }

    /// How much more this job may bring, with everything it has begun and not finished.
    async fn room(&self, most: u64) -> Result<u64> {
        let store = &self.inner.store;
        let mut sum = 0;
        for number in store.all_arriving(&self.job.id)? {
            sum += size_of(&store.kept_parts(number)).await?;
        }
        Ok(most.saturating_sub(sum))
    }

    /// Everything of one came. Gives how large it is.
    async fn is_here(&self, kept: &Kept) -> Result<u64> {
        let store = &self.inner.store;
        let parts = store.kept_parts(kept.number);
        let whole = parts.join("whole");
        let missing = |_| Error::bad_input("size", "is more than what came");
        let file = tokio::fs::File::open(&whole).await.map_err(missing)?;
        file.sync_all().await.map_err(wrong)?;
        let bytes = file.metadata().await.map_err(wrong)?.len();
        let place = store.kept_at(kept.number);
        tokio::fs::rename(&whole, &place).await.map_err(wrong)?;
        let _ = tokio::fs::remove_dir_all(&parts).await;
        store.is_whole(kept.number, bytes)?;
        Ok(bytes)
    }

    fn find_cache(&self, names: &[String], version: &str) -> Result<Option<Kept>> {
        if !self.door.reads {
            return Ok(None);
        }
        let store = &self.inner.store;
        store.cache(
            &self.job.node,
            &self.door.scopes,
            names,
            version,
            self.inner.now(),
        )
    }

    fn new_cache(&self, name: &str, version: &str) -> Result<Option<i64>> {
        if !self.door.writes || name.is_empty() || name.len() > 512 {
            return Ok(None);
        }
        let new = New {
            sort: Sort::Cache,
            place: &self.door.scope,
            name,
            version,
            days: None,
        };
        self.inner.store.keep_new(&self.job, &new, self.inner.now())
    }

    /// The first version of the protocol for caches.
    async fn old_caches(&self, rest: &str, ask: Request<Incoming>, host: &str) -> Result<Reply> {
        let store = &self.inner.store;
        let query = ask.uri().query().unwrap_or("").to_owned();
        let missing = || Error::not_found("this cache");
        match (
            ask.method().clone(),
            rest.split('/').collect::<Vec<_>>()[..].to_vec(),
        ) {
            (Method::GET, path) if path == ["cache"] => {
                let of = |name: &str| {
                    let mut all = query.split('&').filter_map(|one| one.split_once('='));
                    let found = all.find(|(known, _)| *known == name);
                    found.map(|(_, value)| unescaped(value)).unwrap_or_default()
                };
                let names: Vec<String> = of("keys")
                    .split(',')
                    .map(|one| one.trim().to_owned())
                    .collect();
                let Some(found) = self.find_cache(&names, &of("version"))? else {
                    return Ok(say(StatusCode::NO_CONTENT, &Value::Null));
                };
                Ok(say(
                    StatusCode::OK,
                    &json!({
                        "archiveLocation": self.address(found.number, host, "get").await?,
                        "cacheKey": found.name,
                        "scope": self.door.scope,
                    }),
                ))
            }
            (Method::POST, path) if path == ["caches"] => {
                let new = self.asked(ask).await?;
                let text = |name: &str| new[name].as_str().unwrap_or_default();
                match self.new_cache(text("key"), text("version"))? {
                    Some(number) => Ok(say(StatusCode::CREATED, &json!({ "cacheId": number }))),
                    None => Ok(say(
                        StatusCode::CONFLICT,
                        &json!({ "message": "there is one with this key already, or this job may leave none" }),
                    )),
                }
            }
            (method, path) => {
                let [_, number] = &path[..] else {
                    return Err(missing());
                };
                let number: i64 = number.parse().map_err(|_| missing())?;
                let kept = store.arriving(&self.job.id, number)?.ok_or_else(missing)?;
                let parts = store.kept_parts(number);
                if method == Method::PATCH {
                    let range = ask.headers().get(header::CONTENT_RANGE);
                    let range = range.and_then(|range| range.to_str().ok()?.strip_prefix("bytes "));
                    let from = range.and_then(|range| range.split_once('-')?.0.parse().ok());
                    let from: u64 =
                        from.ok_or_else(|| Error::bad_input("content-range", "is needed"))?;
                    let most = CACHES.checked_sub(from);
                    let most =
                        most.ok_or_else(|| Error::bad_input("content-range", "is too far"))?;
                    tokio::fs::create_dir_all(&parts).await.map_err(wrong)?;
                    let most = most.min(self.room(CACHES).await?);
                    take(ask, &parts.join("whole"), from, most).await?;
                } else {
                    self.is_here(&kept).await?;
                    self.inner.fit_caches(&self.job.node)?;
                }
                Ok(say(StatusCode::NO_CONTENT, &Value::Null))
            }
        }
    }

    /// The second version, and the one for files.
    async fn results(&self, rest: &str, ask: Request<Incoming>, host: &str) -> Result<Reply> {
        let asked = self.asked(ask).await?;
        // They may be written either way.
        let of = |long: &str, short: &str| asked.get(long).or(asked.get(short)).cloned();
        let text = |long: &str, short: &str| {
            let found = of(long, short);
            found
                .and_then(|it| Some(it.as_str()?.to_owned()))
                .unwrap_or_default()
        };
        let store = &self.inner.store;
        let no = || Ok(say(StatusCode::OK, &json!({ "ok": false })));
        let reply = match rest {
            "CacheService/GetCacheEntryDownloadURL" => {
                let more = of("restore_keys", "restoreKeys").unwrap_or_default();
                let more = more.as_array().cloned().unwrap_or_default();
                let more = more.iter().filter_map(|one| Some(one.as_str()?.to_owned()));
                let names: Vec<String> = [text("key", "key")].into_iter().chain(more).collect();
                match self.find_cache(&names, &text("version", "version"))? {
                    None => return no(),
                    Some(found) => json!({
                        "ok": true,
                        "signed_download_url": self.address(found.number, host, "get").await?,
                        "matched_key": found.name,
                    }),
                }
            }
            "CacheService/CreateCacheEntry" => {
                match self.new_cache(&text("key", "key"), &text("version", "version"))? {
                    None => return no(),
                    Some(number) => json!({
                        "ok": true,
                        "signed_upload_url": self.address(number, host, "cache").await?,
                    }),
                }
            }
            "CacheService/FinalizeCacheEntryUpload" => {
                let key = text("key", "key");
                match store.arriving_called(&self.job.id, Sort::Cache, &key)? {
                    None => return no(),
                    Some(kept) => {
                        self.is_here(&kept).await?;
                        self.inner.fit_caches(&self.job.node)?;
                        json!({ "ok": true, "entry_id": kept.number.to_string() })
                    }
                }
            }
            "ArtifactService/CreateArtifact" => {
                let name = text("name", "name");
                let fine = |c: char| !c.is_control() && !"\":<>|*?/\\".contains(c);
                if name.is_empty() || name.len() > 256 || !name.chars().all(fine) {
                    return Err(Error::bad_input("name", "is no name for a file"));
                }
                let run = &self.door.run;
                let there = store.handed_over(&self.job.node, run)?;
                if let Some(old) = there.iter().find(|kept| kept.name == name) {
                    // An earlier try of this same job, or a run that is done again.
                    if old.job == self.job.id {
                        store.forget_kept(old.number)?;
                    } else if self.goes_on(&old.job)? {
                        let why = format!("there is a file called {name} in this run already");
                        return Ok(say(StatusCode::CONFLICT, &json!({ "msg": why })));
                    }
                }
                let kind = of("mime_type", "mimeType").unwrap_or_default();
                let kind = kind
                    .get("value")
                    .unwrap_or(&kind)
                    .as_str()
                    .unwrap_or("application/zip");
                let days = text("expires_at", "expiresAt");
                let new = New {
                    sort: Sort::File,
                    place: run,
                    name: &name,
                    version: &format!("{} {kind}", self.job.id),
                    days: days_until(&days, self.inner.now()),
                };
                let number = store.keep_new(&self.job, &new, self.inner.now())?;
                let number = number.ok_or_else(|| wrong("a file that is there twice"))?;
                json!({ "ok": true, "signed_upload_url": self.address(number, host, "file").await? })
            }
            "ArtifactService/FinalizeArtifact" => {
                match store.arriving_called(&self.job.id, Sort::File, &text("name", "name"))? {
                    None => return no(),
                    Some(kept) => {
                        self.is_here(&kept).await?;
                        json!({ "ok": true, "artifact_id": kept.number.to_string() })
                    }
                }
            }
            "ArtifactService/ListArtifacts" => {
                let filter = |long: &str, short: &str| {
                    let found = of(long, short).unwrap_or_default();
                    let found = found.get("value").cloned().unwrap_or(found);
                    (!found.is_null()).then(|| nbk_shown(&found))
                };
                let (name, id) = (
                    filter("name_filter", "nameFilter"),
                    filter("id_filter", "idFilter"),
                );
                let all = self.files()?.into_iter().filter(|kept| {
                    name.as_ref().is_none_or(|name| *name == kept.name)
                        && id.as_ref().is_none_or(|id| *id == kept.number.to_string())
                });
                let one = |kept: Kept| {
                    json!({
                        "workflow_run_backend_id": self.door.run,
                        "workflow_job_run_backend_id": kept.job,
                        "database_id": kept.number.to_string(),
                        "name": kept.name,
                        "size": kept.bytes.to_string(),
                        "created_at": moment(kept.made),
                    })
                };
                json!({ "artifacts": all.map(one).collect::<Vec<_>>() })
            }
            "ArtifactService/GetSignedArtifactURL" => {
                let name = text("name", "name");
                let found = self.files()?.into_iter().find(|kept| kept.name == name);
                let found = found.ok_or_else(|| Error::not_found(name.clone()))?;
                let kind = store.kind_of_file(found.number)?;
                let file = format!("attachment; filename=\"{name}\"");
                let address = self.address(found.number, host, "get").await?;
                let (kind, file) = (escaped(&kind), escaped(&file));
                json!({ "signed_url": format!("{address}&rsct={kind}&rscd={file}") })
            }
            "ArtifactService/DeleteArtifact" => {
                let name = text("name", "name");
                let found = self.files()?.into_iter().find(|kept| kept.name == name);
                let found = found.ok_or_else(|| Error::not_found(name))?;
                store.forget_kept(found.number)?;
                json!({ "ok": true, "artifact_id": found.number.to_string() })
            }
            other => return Err(Error::not_found(other)),
        };
        Ok(say(StatusCode::OK, &reply))
    }

    /// The files of this run, the newest of each name.
    fn files(&self) -> Result<Vec<Kept>> {
        let all = self
            .inner
            .store
            .handed_over(&self.job.node, &self.door.run)?;
        let mut out: Vec<Kept> = Vec::new();
        for one in all {
            out.retain(|known| known.name != one.name);
            out.push(one);
        }
        Ok(out)
    }

    fn goes_on(&self, job: &str) -> Result<bool> {
        let job = self.inner.store.job(job)?;
        Ok(job.is_some_and(|job| !job.state.is_over()))
    }
}

/// The mark on whatever a job sends to its node, so that a driver knows it. What
/// somebody else sends with this name is never believed: it is taken off here.
const MARK: &str = "x-nbk-job";

fn nbk_shown(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn say(status: StatusCode, what: &Value) -> Reply {
    let text = if what.is_null() {
        String::new()
    } else {
        what.to_string()
    };
    let body = Full::new(Bytes::from(text)).map_err(|never| match never {});
    let mut reply = Response::new(BodyExt::boxed_unsync(body));
    *reply.status_mut() = status;
    let json = header::HeaderValue::from_static("application/json");
    reply.headers_mut().insert(header::CONTENT_TYPE, json);
    reply
}

/// How large the parts of something are together.
async fn size_of(parts: &Path) -> Result<u64> {
    let (Ok(mut all), mut sum) = (tokio::fs::read_dir(parts).await, 0) else {
        return Ok(0);
    };
    while let Some(one) = all.next_entry().await.map_err(wrong)? {
        sum += one.metadata().await.map_or(0, |about| about.len());
    }
    Ok(sum)
}

/// Writes what was sent into a file, from a byte on.
async fn take(ask: Request<Incoming>, to: &Path, from: u64, most: u64) -> Result<()> {
    let mut open = tokio::fs::OpenOptions::new();
    let mut file = open
        .create(true)
        .write(true)
        .truncate(false)
        .open(to)
        .await
        .map_err(wrong)?;
    file.seek(std::io::SeekFrom::Start(from))
        .await
        .map_err(wrong)?;
    let (mut body, mut left) = (ask.into_body(), most);
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| Error::bad_input("body", e.to_string()))?;
        let Ok(bytes) = frame.into_data() else {
            continue;
        };
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| Error::bad_input("body", "is larger than anything may be here"))?;
        file.write_all(&bytes).await.map_err(wrong)?;
    }
    file.flush().await.map_err(wrong)
}

/// Gives a file, or the part of it that was asked for.
async fn give(
    place: &Path,
    ask: &Request<Incoming>,
    kind: Option<&str>,
    file_name: Option<String>,
) -> Result<Reply> {
    let missing = |_| Error::not_found("these bytes");
    let mut file = tokio::fs::File::open(place).await.map_err(missing)?;
    let whole = file.metadata().await.map_err(wrong)?.len();
    let headers = ask.headers();
    let range = headers.get("x-ms-range").or(headers.get(header::RANGE));
    let range = range.and_then(|range| {
        let (from, to) = range
            .to_str()
            .ok()?
            .strip_prefix("bytes=")?
            .split_once('-')?;
        let from: u64 = from.parse().ok()?;
        let to = to.parse().unwrap_or(u64::MAX).min(whole.saturating_sub(1));
        (from <= to && from < whole).then_some((from, to))
    });
    let (from, to) = range.unwrap_or((0, whole.saturating_sub(1)));
    let long = if whole == 0 { 0 } else { to - from + 1 };
    file.seek(std::io::SeekFrom::Start(from))
        .await
        .map_err(wrong)?;
    let status = if range.is_some() {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let mut reply = Response::builder()
        .status(status)
        .header(header::CONTENT_LENGTH, long)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, "\"1\"")
        .header(
            header::CONTENT_TYPE,
            kind.unwrap_or("application/octet-stream"),
        );
    if range.is_some() {
        reply = reply.header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{whole}"));
    }
    if let Some(name) = file_name {
        reply = reply.header(header::CONTENT_DISPOSITION, name);
    }
    if ask.method() == Method::HEAD {
        let nothing = Full::new(Bytes::new()).map_err(|never| match never {});
        return reply.body(BodyExt::boxed_unsync(nothing)).map_err(wrong);
    }
    let body = StreamBody::new(ReaderStream::new(file.take(long)).map_ok(Frame::data));
    reply.body(BodyExt::boxed_unsync(body)).map_err(wrong)
}

async fn leave(mut from: tokio::io::ReadHalf<DuplexStream>, out: &Out) {
    let mut part = vec![0; PART];
    while let Ok(read @ 1..) = from.read(&mut part).await {
        if out.send(&part[..read]).await.is_err() {
            return;
        }
    }
}

/// The names of the parts in a list such as `<BlockList><Latest>QQ==</Latest>…`.
fn blocks(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in list.split('<').skip(1) {
        let Some((tag, text)) = piece.split_once('>') else {
            continue;
        };
        if matches!(tag, "Latest" | "Uncommitted" | "Committed") {
            out.push(text.trim().to_owned());
        }
    }
    out
}

fn unescaped(text: &str) -> String {
    let (mut out, bytes, mut at) = (Vec::new(), text.as_bytes(), 0);
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok());
        let hex = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                at += 1;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn escaped(text: &str) -> String {
    let one = |b: u8| match b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
        true => char::from(b).to_string(),
        false => format!("%{b:02X}"),
    };
    text.bytes().map(one).collect()
}

/// A time the way GitHub writes it.
fn moment(at: Time) -> String {
    nbk_workflow::cron::written(at.div_euclid(1000))
}

/// For how many days something is wanted, if it says until when.
fn days_until(text: &str, now: Time) -> Option<u32> {
    let until = nbk_workflow::cron::read_moment(text)?;
    let left = until - now.div_euclid(1000);
    u32::try_from((left + 3600) / (24 * 3600))
        .ok()
        .filter(|days| *days > 0)
}

impl crate::store::Store {
    /// What sort of file one is.
    fn kind_of_file(&self, number: i64) -> Result<String> {
        let sql = "SELECT version FROM kept WHERE number = ?1";
        let conn = crate::hold(&self.conn);
        let found: String = conn.query_row(sql, [number], |r| r.get(0)).map_err(wrong)?;
        Ok(found
            .split_once(' ')
            .map_or("application/zip", |(_, kind)| kind)
            .to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_both_ways() {
        for text in ["", "a", "ab", "abc", "x-access-token:abc.def-_"] {
            assert_eq!(
                from_base64(&base64(text.as_bytes())).unwrap(),
                text.as_bytes()
            );
        }
        assert_eq!(from_base64("eDphYg==").unwrap(), b"x:ab");
        assert_eq!(from_base64("a b"), None);
    }

    #[test]
    fn lists_of_parts_are_read() {
        let list = "<?xml version=\"1.0\"?><BlockList><Latest>QQ==</Latest><Latest>Qg==</Latest></BlockList>";
        assert_eq!(blocks(list), ["QQ==", "Qg=="]);
        assert_eq!(unescaped("a%2Fb+c%"), "a/b c%");
        assert_eq!(unescaped(&escaped("a/b c%ä")), "a/b c%ä");
    }

    #[test]
    fn days_are_counted() {
        let now = 1_798_223_225_000;
        assert_eq!(days_until("2026-12-28T18:27:05.123Z", now), Some(3));
        assert_eq!(days_until("", now), None);
        assert_eq!(moment(now), "2026-12-25T18:27:05Z");
    }
}
