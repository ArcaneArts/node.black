//! A bucket. The signature of every request is worked out again.

use super::web::{Asked, Says, part, web};
use super::{PASSWORD, Running, USER};
use crate::s3::sign::{self, Unsigned};
use crate::words::{from_an_address, in_an_address};
use bytes::Bytes;
use hmac::{Hmac, KeyInit, Mac};
use nbk_driver::Time;
use sha2::Sha256;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Its name.
pub const NAME: &str = "harbor";
/// Where it says that it is.
pub const REGION: &str = "eu-harbor-1";

/// What is in it, and how the server behaves.
#[derive(Clone, Default)]
pub struct Bucket(Arc<Mutex<Inside>>);

#[derive(Clone)]
struct Object {
    bytes: Bytes,
    /// Its hash, which every list has in it.
    tag: String,
    id: u64,
    from: Option<String>,
    written: Option<Time>,
}

#[derive(Default)]
pub struct Inside {
    objects: BTreeMap<String, Object>,
    /// Every version there ever was, if it keeps them.
    versions: Vec<(String, Object)>,
    uploads: BTreeMap<String, (String, BTreeMap<usize, Vec<u8>>)>,
    count: u64,
    /// Whether it keeps every version.
    pub keeps: bool,
    /// Whether what was in it before that is among them.
    knows_all: bool,
    /// Whether it has never heard of conditions, and says so.
    pub is_old: bool,
    /// Says no to so many requests, as a busy server does.
    pub busy: usize,
    /// Takes so many parts of files, and then says that it is busy. Once.
    pub full_after: Option<usize>,
    /// Hangs up in the middle of the next file somebody reads.
    pub breaks: bool,
    /// How many bytes of files came in.
    pub came: usize,
    /// How many keys are on a page at most.
    pub page: usize,
    /// Takes this long to answer.
    pub delay: Duration,
    /// And this many bytes of a file in a second, if it is not zero.
    pub speed: u64,
    /// How much fits in it.
    pub room: Option<u64>,
    /// Every so many requests something goes wrong: it is busy, it does what was asked
    /// and hangs up before it says so, or it hangs up in the middle of a file.
    pub trips: u64,
    /// Lists are this many changes old.
    pub lags: usize,
    /// Whoever has the key may not remove anything.
    pub keeps_all: bool,
    /// What time it is there. Without one it is always the same afternoon.
    pub time: Option<Time>,
    /// What was there before each change, the last one at the end.
    before: Vec<(String, Option<Object>)>,
    /// Every request, by its method and what it was for.
    pub asked: Vec<String>,
}

impl Bucket {
    /// One with files in it.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let bucket = Self::default();
        bucket.now().page = 1000;
        for (key, text) in files {
            bucket.put(key, text);
        }
        bucket
    }

    /// What is in it at this moment, to look at and to change.
    pub fn now(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Writes a file, as another program would.
    pub fn put(&self, key: &str, text: &str) {
        self.now().put(key, text.into(), None);
    }

    /// Removes one, as another program would.
    pub fn remove(&self, key: &str) {
        self.now().take(key);
    }

    /// Everything in it: keys with their text.
    pub fn all(&self) -> Vec<String> {
        let one = |(key, it): (&String, &Object)| match it.bytes.len() {
            0 if key.ends_with('/') => key.clone(),
            long if long > 200 => format!("{key}: {long} bytes"),
            _ => format!("{key}: {}", String::from_utf8_lossy(&it.bytes)),
        };
        self.now().objects.iter().map(one).collect()
    }

    /// How many uploads were begun and never ended.
    pub fn unfinished(&self) -> usize {
        self.now().uploads.len()
    }
}

fn no(status: u16, code: &str) -> Says {
    let body = format!(
        "<?xml version=\"1.0\"?><Error><Code>{code}</Code><Message>No</Message><Region>{REGION}</Region></Error>"
    );
    Says::with(status, body)
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

impl Object {
    fn tag(&self) -> String {
        self.tag.clone()
    }

    fn written(&self) -> String {
        let at = self.written.map(jiff::Timestamp::from_millisecond);
        let at = at.and_then(Result::ok);
        at.map_or(WRITTEN.into(), |at| {
            at.strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string()
        })
    }
}

const WRITTEN: &str = "2026-12-24T12:30:00.000Z";

impl Inside {
    fn put(&mut self, key: &str, bytes: Vec<u8>, from: Option<String>) -> Object {
        self.count += 1;
        let object = Object {
            tag: format!("\"{}\"", &sign::hash(&bytes)[..32]),
            bytes: bytes.into(),
            id: self.count,
            from,
            written: self.time,
        };
        let had = self.objects.insert(key.into(), object.clone());
        self.before.push((key.into(), had));
        if self.keeps {
            self.versions.push((key.into(), object.clone()));
        }
        object
    }

    fn take(&mut self, key: &str) {
        let had = self.objects.remove(key);
        self.before.push((key.into(), had));
    }

    /// What a list shows, which can be how it was a while ago.
    fn seen(&self) -> BTreeMap<String, Object> {
        let mut seen = self.objects.clone();
        for (key, had) in self.before.iter().rev().take(self.lags) {
            match had {
                Some(object) => seen.insert(key.clone(), object.clone()),
                None => seen.remove(key),
            };
        }
        seen
    }

    /// How many bytes are in it.
    pub fn size(&self) -> u64 {
        self.objects.values().map(|it| it.bytes.len() as u64).sum()
    }

    /// Changes a byte in the middle of a file, as a bad disk does.
    pub fn damage(&mut self, key: &str) {
        if let Some(object) = self.objects.get_mut(key) {
            let mut bytes = object.bytes.to_vec();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            object.bytes = bytes.into();
        }
    }

    /// The names of everything in it that begins like this.
    pub fn names(&self, start: &str) -> Vec<String> {
        let names = self.objects.keys().filter(|key| key.starts_with(start));
        names.cloned().collect()
    }

    /// Whether the conditions hold. An old server says that it cannot do that.
    fn may(&self, asked: &Asked, key: &str) -> Result<(), Says> {
        let now = self.objects.get(key);
        let conditions = (asked.header("if-match"), asked.header("if-none-match"));
        if conditions != (None, None) && self.is_old && asked.method != "GET" {
            return Err(no(501, "NotImplemented"));
        }
        let fits = match conditions {
            (Some(tag), _) => now.is_some_and(|now| now.tag() == tag),
            (_, Some("*")) => now.is_none(),
            _ => true,
        };
        fits.then_some(())
            .ok_or_else(|| no(412, "PreconditionFailed"))
    }

    fn list(&self, query: &BTreeMap<String, String>) -> Says {
        let get = |name: &str| query.get(name).map(String::as_str).unwrap_or_default();
        let (prefix, cut) = (get("prefix"), get("delimiter"));
        let most = get("max-keys").parse().unwrap_or(1000).min(self.page);
        let after = get("continuation-token");
        let (mut keys, mut folders) = (Vec::new(), BTreeSet::new());
        let mut last = String::new();
        let mut more = false;
        let seen = self.seen();
        for (key, object) in &seen {
            let Some(rest) = key.strip_prefix(prefix) else {
                continue;
            };
            let folder = rest.find('/').filter(|_| !cut.is_empty());
            let name = match folder {
                Some(end) => format!("{prefix}{}/", &rest[..end]),
                None => key.clone(),
            };
            if !after.is_empty() && *name <= *after || folders.contains(&name) {
                continue;
            }
            if keys.len() + folders.len() >= most {
                more = true;
                break;
            }
            last.clone_from(&name);
            match folder {
                Some(_) => {
                    folders.insert(name);
                }
                None => keys.push((name, object)),
            }
        }
        let mut out = String::from(
            "<?xml version=\"1.0\"?><ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><EncodingType>url</EncodingType>",
        );
        for (key, object) in keys {
            out += &format!(
                "<Contents><Key>{}</Key><LastModified>{}</LastModified><ETag>{}</ETag><Size>{}</Size></Contents>",
                in_an_address(&key, true),
                object.written(),
                escaped(&object.tag()),
                object.bytes.len()
            );
        }
        for folder in folders {
            let folder = in_an_address(&folder, true);
            out += &format!("<CommonPrefixes><Prefix>{folder}</Prefix></CommonPrefixes>");
        }
        if more {
            let next = escaped(&last);
            out += &format!("<NextContinuationToken>{next}</NextContinuationToken>");
        }
        out += &format!("<IsTruncated>{more}</IsTruncated></ListBucketResult>");
        Says::with(200, out)
    }

    fn all_versions(&self, prefix: &str) -> Says {
        let its = self
            .versions
            .iter()
            .rev()
            .filter(|(key, _)| key.starts_with(prefix));
        let all: String = its
            .map(|(key, object)| {
                format!(
                    "<Version><Key>{}</Key><VersionId>v{}</VersionId><ETag>{}</ETag></Version>",
                    escaped(key),
                    object.id,
                    escaped(&object.tag())
                )
            })
            .collect();
        Says::with(
            200,
            format!("<ListVersionsResult>{all}</ListVersionsResult>"),
        )
    }

    /// Answers like a real server: late, and not always.
    fn answer(&mut self, asked: &Asked) -> Says {
        let number = self.asked.len() as u64;
        let trips = self.trips > 0 && number % self.trips == self.trips - 1;
        let how = if trips { number / self.trips % 3 } else { 3 };
        let mut says = match how {
            0 => {
                self.asked.push(format!("{} (busy)", asked.method));
                no(503, "SlowDown")
            }
            _ => self.really(asked),
        };
        says.silent = how == 1;
        says.breaks |= how == 2 && asked.method == "GET" && says.body.len() > 1000;
        let moved = (asked.body.len() + says.body.len()) as u64 * 1000;
        says.after = self.delay + Duration::from_millis(moved.checked_div(self.speed).unwrap_or(0));
        says
    }

    fn really(&mut self, asked: &Asked) -> Says {
        let query: BTreeMap<String, String> = asked
            .query
            .split('&')
            .filter(|one| !one.is_empty())
            .map(|one| {
                let (name, value) = one.split_once('=').unwrap_or((one, ""));
                (from_an_address(name), from_an_address(value))
            })
            .collect();
        let path = from_an_address(&asked.path);
        let Some((bucket, key)) = path[1..].split_once('/') else {
            return no(400, "InvalidRequest");
        };
        self.asked.push(format!("{} {key}", asked.method));
        if self.busy > 0 {
            self.busy -= 1;
            return no(503, "SlowDown");
        }
        if let Err(says) = is_signed(asked) {
            return says;
        }
        if bucket != NAME {
            return no(404, "NoSuchBucket");
        }
        if self.keeps && !self.knows_all {
            // As in a real one: what was there before is a version as well.
            self.knows_all = true;
            let known: BTreeSet<_> = self.versions.iter().map(|(_, one)| one.id).collect();
            let old = self
                .objects
                .iter()
                .filter(|(_, one)| !known.contains(&one.id));
            let old: Vec<_> = old.map(|(key, one)| (key.clone(), one.clone())).collect();
            self.versions.extend(old);
        }
        let has = |name: &str| query.contains_key(name);
        match (&*asked.method, key) {
            ("GET", "") if has("versioning") => {
                let status = if self.keeps {
                    "<Status>Enabled</Status>"
                } else {
                    ""
                };
                let all = format!("<VersioningConfiguration>{status}</VersioningConfiguration>");
                Says::with(200, all)
            }
            ("GET", "") if has("versions") => self.all_versions(&query["prefix"]),
            ("GET", "") => self.list(&query),
            ("GET" | "HEAD", key) => {
                let object = match query.get("versionId") {
                    Some(id) => {
                        let mut all = self.versions.iter();
                        all.find(|(k, o)| k == key && format!("v{}", o.id) == *id)
                            .map(|(_, o)| o)
                    }
                    None => self.objects.get(key),
                };
                let Some(object) = object.cloned() else {
                    return no(404, "NoSuchKey");
                };
                if let Err(says) = self.may(asked, key)
                    && !has("versionId")
                {
                    return says;
                }
                let mut says = part(asked, &object.bytes)
                    .header("etag", object.tag())
                    .header("last-modified", "Thu, 24 Dec 2026 12:30:00 GMT");
                if let Some(from) = object.from {
                    says = says.header("x-amz-meta-nbk-from", from);
                }
                says.breaks = asked.method == "GET" && std::mem::take(&mut self.breaks);
                says
            }
            ("PUT", key) if has("partNumber") => {
                match &mut self.full_after {
                    Some(0) => {
                        self.full_after = None;
                        return no(503, "SlowDown");
                    }
                    Some(left) => *left -= 1,
                    None => {}
                }
                self.came += asked.body.len();
                let bytes = match asked.header("x-amz-copy-source") {
                    None => asked.body.clone(),
                    Some(source) => {
                        let source = from_an_address(source);
                        let source = source
                            .trim_start_matches('/')
                            .split_once('/')
                            .unwrap_or_default()
                            .1;
                        let range = asked.header("x-amz-copy-source-range").unwrap_or_default();
                        let ends = range.trim_start_matches("bytes=").split_once('-');
                        let ends = ends
                            .and_then(|(a, b)| Some((a.parse().ok()?, b.parse::<usize>().ok()?)));
                        match (self.objects.get(source), ends) {
                            (Some(object), Some((from, to))) => object.bytes[from..=to].to_vec(),
                            _ => return no(404, "NoSuchKey"),
                        }
                    }
                };
                let tag = format!("\"{}\"", &sign::hash(&bytes)[..32]);
                let number = query["partNumber"].parse().unwrap_or_default();
                match self.uploads.get_mut(&query["uploadId"]) {
                    Some((its, parts)) if its == key => parts.insert(number, bytes),
                    _ => return no(404, "NoSuchUpload"),
                };
                Says::with(
                    200,
                    format!(
                        "<CopyPartResult><ETag>{}</ETag></CopyPartResult>",
                        escaped(&tag)
                    ),
                )
                .header("etag", tag)
            }
            ("PUT", key) => {
                if let Err(says) = self.may(asked, key) {
                    return says;
                }
                let more = asked.body.len() as u64;
                if self.room.is_some_and(|room| self.size() + more > room) {
                    return no(507, "XMinioStorageFull");
                }
                self.came += asked.body.len();
                let bytes = match asked.header("x-amz-copy-source") {
                    None => asked.body.clone(),
                    Some(source) => {
                        let source = from_an_address(source);
                        let source = source
                            .trim_start_matches('/')
                            .split_once('/')
                            .unwrap_or_default()
                            .1;
                        let Some(object) = self.objects.get(source) else {
                            return no(404, "NoSuchKey");
                        };
                        let seen = asked.header("x-amz-copy-source-if-match");
                        if seen.is_some_and(|seen| seen != object.tag()) {
                            return no(412, "PreconditionFailed");
                        }
                        object.bytes.to_vec()
                    }
                };
                let from = asked.header("x-amz-meta-nbk-from").map(str::to_owned);
                let tag = self.put(key, bytes, from).tag();
                Says::with(
                    200,
                    format!(
                        "<CopyObjectResult><ETag>{}</ETag></CopyObjectResult>",
                        escaped(&tag)
                    ),
                )
                .header("etag", tag)
            }
            ("DELETE", _) if has("uploadId") => {
                self.uploads.remove(&query["uploadId"]);
                Says::only(204)
            }
            ("DELETE", _) if self.keeps_all => no(403, "AccessDenied"),
            ("DELETE", key) => {
                if let Err(says) = self.may(asked, key) {
                    return says;
                }
                self.take(key);
                Says::only(204)
            }
            ("POST", key) if has("uploads") => {
                self.count += 1;
                let id = format!("upload{}", self.count);
                self.uploads
                    .insert(id.clone(), (key.into(), BTreeMap::new()));
                let id = format!("<UploadId>{id}</UploadId>");
                Says::with(
                    200,
                    format!("<InitiateMultipartUploadResult>{id}</InitiateMultipartUploadResult>"),
                )
            }
            ("POST", key) if has("uploadId") => {
                if let Err(says) = self.may(asked, key) {
                    return says;
                }
                let Some((_, parts)) = self.uploads.remove(&query["uploadId"]) else {
                    return no(404, "NoSuchUpload");
                };
                // Every part but the last has at least 5 MB.
                let last = parts.keys().last().copied();
                let small =
                    |(n, bytes): (&usize, &Vec<u8>)| Some(*n) != last && bytes.len() < 5 << 20;
                if parts.iter().any(small) {
                    return no(400, "EntityTooSmall");
                }
                let bytes = parts.into_values().flatten().collect();
                let tag = self.put(key, bytes, None).tag();
                Says::with(
                    200,
                    format!(
                        "<CompleteMultipartUploadResult><ETag>{}</ETag></CompleteMultipartUploadResult>",
                        escaped(&tag)
                    ),
                )
            }
            _ => no(405, "MethodNotAllowed"),
        }
    }
}

/// Works the signature out again.
fn is_signed(asked: &Asked) -> Result<(), Says> {
    let given = asked
        .header("authorization")
        .ok_or_else(|| no(403, "AccessDenied"))?;
    let scope = given
        .split_once("Credential=")
        .and_then(|(_, rest)| rest.split_once(','));
    let scope: Vec<_> = scope
        .map(|(scope, _)| scope.split('/').collect())
        .unwrap_or_default();
    let [user, day, region, "s3", "aws4_request"] = scope[..] else {
        return Err(no(400, "AuthorizationHeaderMalformed"));
    };
    if user != USER {
        return Err(no(403, "InvalidAccessKeyId"));
    }
    if region != REGION {
        return Err(no(400, "AuthorizationHeaderMalformed"));
    }
    let names = given
        .split_once("SignedHeaders=")
        .and_then(|(_, rest)| rest.split_once(','));
    let names: Vec<_> = names
        .map(|(names, _)| names.split(';').collect())
        .unwrap_or_default();
    let is_signed = |name: &str| names.contains(&name);
    // Whatever begins like this has to be signed, or somebody on the way could add it.
    if asked
        .headers
        .iter()
        .any(|(n, _)| n.starts_with("x-amz-") && !is_signed(n))
    {
        return Err(no(403, "AccessDenied"));
    }
    let headers = asked.headers.iter();
    let headers = headers
        .filter(|(n, _)| n != "host" && is_signed(n))
        .cloned();
    let headers: Vec<_> = headers.collect();
    let body = asked.header("x-amz-content-sha256").unwrap_or_default();
    if body != sign::UNSIGNED && body != sign::hash(&asked.body) {
        return Err(no(400, "XAmzContentSHA256Mismatch"));
    }
    let query: Vec<(String, String)> = asked
        .query
        .split('&')
        .filter(|one| !one.is_empty())
        .map(|one| {
            let (name, value) = one.split_once('=').unwrap_or((one, ""));
            (from_an_address(name), from_an_address(value))
        })
        .collect();
    let query: Vec<(&str, String)> = query.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
    let unsigned = Unsigned {
        method: &asked.method,
        host: asked.header("host").unwrap_or_default(),
        path: &asked.path,
        query: &query,
        headers: &headers,
        body,
    };
    let key = Hmac::<Sha256>::new_from_slice(format!("AWS4{PASSWORD}").as_bytes());
    let mut key = key.map_err(|_| no(500, "InternalError"))?;
    key.update(day.as_bytes());
    let day_key = key.finalize().into_bytes();
    let stamp = asked.header("x-amz-date").unwrap_or_default();
    let right = sign::authorization(&unsigned, stamp, region, user, &day_key);
    match right {
        Ok(right) if right == given => Ok(()),
        _ => Err(no(403, "SignatureDoesNotMatch")),
    }
}

/// Starts a server with this bucket.
pub async fn s3(bucket: Bucket) -> std::io::Result<Running> {
    s3_at(bucket, 0).await
}

/// The same on a port of one's own.
pub async fn s3_at(bucket: Bucket, port: u16) -> std::io::Result<Running> {
    web(port, move |asked| bucket.now().answer(&asked)).await
}
