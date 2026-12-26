//! S3, as Amazon has it and as MinIO, Garage, R2, Backblaze and others speak it.
//!
//! A bucket has no folders, only keys with a `/` in them. A folder is there as long
//! as some key begins with its name. One with nothing in it has an empty key that
//! ends in `/`, which is how every other program for S3 does it.

pub(crate) mod sign;

use crate::Speaks;
use crate::http::{self, Question, no, silent};
use crate::settings::Place;
use crate::words::{from_an_address, in_an_address, iso, split, stamp, web};
use nbk_driver::{
    Answer, Body, Cx, Error, FileThere, Listed, Over, Put, Result, Seen, There, Value, async_trait,
    json,
};
use roxmltree::Document;
use sign::{UNSIGNED, Unsigned};
use tokio::io::AsyncReadExt;

/// From here on a file is sent in parts, so that a break costs one part.
const LARGE: u64 = 16 << 20;
/// A part that is held in memory while its hash is worked out.
const IN_MEMORY: u64 = 64 << 20;
/// How many parts there can be. S3 has 10,000, and this leaves room.
const PARTS: u64 = 9_000;
/// The largest file that is copied in one step.
const ONE_COPY: u64 = 5 << 30;
/// How many keys are listed at once.
const PAGE: &str = "1000";
/// In the empty key of a folder that is being filled by a rename: from where.
const FROM: &str = "x-amz-meta-nbk-from";

pub struct S3<'a> {
    pub cx: &'a Cx,
    pub place: &'a Place,
}

/// One question to S3.
pub(crate) struct Call<'a> {
    method: &'a str,
    /// The key, or nothing for the bucket itself.
    key: &'a str,
    query: Vec<(&'a str, String)>,
    headers: Vec<(&'a str, String)>,
    body: Body,
    /// The hash of the body, or [`UNSIGNED`].
    hash: String,
}

impl<'a> Call<'a> {
    pub(crate) fn new(method: &'a str, key: &'a str) -> Self {
        Self {
            method,
            key,
            query: vec![],
            headers: vec![],
            body: Body::empty(),
            hash: sign::hash(b""),
        }
    }
    fn query(mut self, name: &'a str, value: impl Into<String>) -> Self {
        self.query.push((name, value.into()));
        self
    }
    pub(crate) fn header(mut self, name: &'a str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
    pub(crate) fn body(mut self, bytes: Vec<u8>) -> Self {
        self.hash = sign::hash(&bytes);
        self.body = Body::of(bytes);
        self
    }
}

/// An answer that says no, as S3 writes it.
pub(crate) struct No {
    pub(crate) status: u16,
    pub(crate) code: String,
    region: Option<String>,
}

fn field(doc: &Document<'_>, name: &str) -> Option<String> {
    let found = doc.descendants().find(|n| n.tag_name().name() == name)?;
    Some(found.text().unwrap_or_default().to_owned())
}

/// The name of a version. Quotes and a `W/` in front only say how it is written.
fn tag(text: &str) -> String {
    text.trim_start_matches("W/").trim_matches('"').to_owned()
}

fn quoted(version: &str) -> String {
    format!("\"{version}\"")
}

impl No {
    pub(crate) async fn read(answer: Answer) -> Result<Self> {
        let status = answer.status;
        let region = answer.header("x-amz-bucket-region").map(str::to_owned);
        let text = http::text(answer).await?;
        let doc = Document::parse(&text).ok();
        let said = |name: &str| field(doc.as_ref()?, name);
        Ok(Self {
            status,
            code: said("Code").unwrap_or_default(),
            region: region.or_else(|| said("Region")),
        })
    }

    pub(crate) fn error(&self) -> Error {
        match &*self.code {
            "NoSuchKey" | "NoSuchUpload" | "NoSuchVersion" => Error::not_found("it"),
            "NoSuchBucket" => no("folder", "there is no bucket with this name"),
            "PreconditionFailed" | "ConditionalRequestConflict" => Error::conflict("it"),
            "InvalidAccessKeyId" => no("user", "the server does not know this key"),
            "SignatureDoesNotMatch" => no("password", "the secret does not belong to this key"),
            "AccessDenied" | "AllAccessDisabled" => no("file", "the server does not allow that"),
            "RequestTimeTooSkewed" => no("server", "it has another time than this computer"),
            "EntityTooLarge" => no("file", "it is larger than the server takes"),
            "KeyTooLongError" => no("file", "its name and those of its folders are too long"),
            "SlowDown" | "InternalError" | "ServiceUnavailable" | "RequestTimeout" => silent(),
            _ => http::refused(self.status),
        }
    }

    /// The server does not know this kind of question.
    pub(crate) fn is_unknown(&self) -> bool {
        self.status == 501 || self.code == "NotImplemented"
    }
}

impl S3<'_> {
    /// The key of something in the connected folder.
    pub(crate) fn key(&self, at: &str) -> String {
        format!("{}{at}", self.place.bucket().1)
    }

    /// What the key of everything in a folder begins with.
    fn inside(&self, at: &str) -> String {
        match at {
            "" => self.place.bucket().1,
            at => format!("{}/", self.key(at)),
        }
    }

    /// The server to ask, and what stands before the key. Amazon wants the bucket in
    /// the name of the server, where that is possible. Everybody else has one name.
    fn door(&self) -> (String, String) {
        let bucket = self.place.bucket().0;
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if self.place.host.ends_with(".amazonaws.com") && bucket.chars().all(plain) {
            return (format!("{bucket}.{}", self.place.host), String::new());
        }
        (
            self.place.host.clone(),
            format!("/{}", in_an_address(bucket, false)),
        )
    }

    /// Asks, and gives back whatever the answer is.
    pub(crate) async fn send(&self, call: Call<'_>) -> Result<Answer> {
        let (host, before) = self.door();
        let path = format!("{before}/{}", in_an_address(call.key, true));
        let usual = if self.place.secure { 443 } else { 80 };
        let with_port = match self.place.port == usual {
            true => host.clone(),
            false => format!("{host}:{}", self.place.port),
        };
        let stamp = stamp(self.cx.now);
        let mut headers: Vec<(String, String)> = call
            .headers
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        headers.push(("x-amz-date".into(), stamp.clone()));
        headers.push(("x-amz-content-sha256".into(), call.hash.clone()));
        if !self.place.user.is_empty() {
            let secret = self.cx.secret("password").await?;
            let secret = secret.ok_or_else(|| no("password", "is missing"))?;
            let day_key = self
                .cx
                .mac_for(&secret, &host, "AWS4", &stamp.as_bytes()[..8]);
            let unsigned = Unsigned {
                method: call.method,
                host: &with_port,
                path: &path,
                query: &call.query,
                headers: &headers,
                body: &call.hash,
            };
            let region = match &*self.place.region {
                "" => "us-east-1",
                region => region,
            };
            let user = &self.place.user;
            let signed = sign::authorization(&unsigned, &stamp, region, user, &day_key.await?)?;
            headers.push(("authorization".into(), signed));
        }
        let scheme = if self.place.secure { "https" } else { "http" };
        let mut url = format!("{scheme}://{with_port}{path}");
        if !call.query.is_empty() {
            url = format!("{url}?{}", sign::query(&call.query));
        }
        let question = Question {
            method: call.method,
            url,
            headers,
            body: call.body,
        };
        http::ask(self.cx, question).await
    }

    /// Asks, and takes a no for an error.
    async fn call(&self, call: Call<'_>) -> Result<Answer> {
        match self.send(call).await? {
            answer if answer.status < 300 => Ok(answer),
            answer => Err(No::read(answer).await?.error()),
        }
    }

    /// What is known about one key.
    pub(crate) async fn head(&self, key: &str) -> Result<Option<Answer>> {
        let answer = self.send(Call::new("HEAD", key)).await?;
        match answer.status {
            200 => Ok(Some(answer)),
            404 => Ok(None),
            // Without a body there is no code either.
            status => Err(http::refused(status)),
        }
    }

    async fn file(&self, at: &str) -> Result<Option<FileThere>> {
        let answer = self.head(&self.key(at)).await?;
        Ok(answer.map(|answer| FileThere {
            bytes: answer
                .header("content-length")
                .and_then(|n| n.parse().ok())
                .or(answer.body.bytes)
                .unwrap_or_default(),
            changed: answer.header("last-modified").and_then(web),
            version: tag(answer.header("etag").unwrap_or_default()),
        }))
    }

    /// Whether anything is in a folder, apart from what stands for the folder.
    async fn first_in(&self, at: &str) -> Result<Option<String>> {
        let inside = self.inside(at);
        let page = self.page(&inside, false, None, "2").await?;
        Ok(page
            .keys
            .into_iter()
            .map(|key| key.0)
            .find(|key| *key != inside))
    }

    async fn is_folder(&self, at: &str) -> Result<bool> {
        let page = self.page(&self.inside(at), false, None, "1").await?;
        Ok(!page.keys.is_empty())
    }

    pub(crate) async fn page(
        &self,
        prefix: &str,
        deep: bool,
        next: Option<&str>,
        most: &str,
    ) -> Result<Page> {
        let mut call = Call::new("GET", "")
            .query("list-type", "2")
            .query("encoding-type", "url")
            .query("max-keys", most)
            .query("prefix", prefix);
        if deep {
            call = call.query("delimiter", "/");
        }
        if let Some(next) = next {
            call = call.query("continuation-token", next);
        }
        let text = http::text(self.call(call).await?).await?;
        Page::read(&text)
    }

    /// Makes the empty key that stands for a folder.
    async fn mark(&self, at: &str, from: Option<&str>) -> Result<()> {
        let key = self.inside(at);
        let mut call = Call::new("PUT", &key);
        if let Some(from) = from {
            call = call.header(FROM, sign::hash(self.key(from).as_bytes()));
        }
        self.call(call).await?;
        Ok(())
    }

    /// A folder is only there because something is in it. If the last of that goes,
    /// it stays all the same, as it would anywhere else.
    async fn keep_folder_of(&self, at: &str) -> Result<()> {
        let folder = split(at).0;
        if !folder.is_empty() && !self.is_folder(folder).await? {
            self.mark(folder, None).await?;
        }
        Ok(())
    }

    /// Which settings are right for this bucket: the region it is in, and whether it
    /// keeps every version.
    pub async fn meet(cx: &Cx, place: &Place) -> Result<(String, bool)> {
        let mut place = place.clone();
        for _ in 0..3 {
            let s3 = S3 { cx, place: &place };
            let (_, prefix) = place.bucket();
            let list = Call::new("GET", "")
                .query("list-type", "2")
                .query("max-keys", "1")
                .query("prefix", prefix);
            let answer = s3.send(list).await?;
            if answer.status < 300 {
                let versions = s3.call(Call::new("GET", "").query("versioning", "")).await;
                let versions = match versions {
                    Ok(answer) => http::text(answer).await?,
                    // Whoever may not ask does not know.
                    Err(_) => String::new(),
                };
                let on = Document::parse(&versions).ok();
                let on = on.and_then(|doc| field(&doc, "Status"));
                return Ok((place.region.clone(), on.as_deref() == Some("Enabled")));
            }
            let why = No::read(answer).await?;
            match &why.region {
                // It becomes a part of the address, so it cannot be just anything.
                Some(region) if *region != place.region && is_region(region) => {
                    if place.host.ends_with(".amazonaws.com") {
                        place.host = format!("s3.{region}.amazonaws.com");
                    }
                    place.region.clone_from(region);
                }
                _ => return Err(why.error()),
            }
        }
        Err(no("region", "the server sends us from one to another"))
    }

    /// Removes a key, as long as it still is this version. An older server does not
    /// look at that, and removes whatever is there.
    async fn remove_version(&self, key: &str, version: &str) -> Result<()> {
        let call = Call::new("DELETE", key).header("if-match", quoted(version));
        let answer = self.send(call).await?;
        if answer.status < 300 || answer.status == 404 {
            return Ok(());
        }
        let why = No::read(answer).await?;
        if !why.is_unknown() {
            return Err(why.error());
        }
        self.call(Call::new("DELETE", key)).await.map(|_| ())
    }

    /// Copies one key to another, as long as it still is this version.
    async fn copy(&self, from: &str, to: &str, file: &FileThere, new: bool) -> Result<()> {
        let bucket = self.place.bucket().0;
        let source = format!("/{}", in_an_address(&format!("{bucket}/{from}"), true));
        if file.bytes > ONE_COPY {
            return self.copy_in_parts(&source, to, file).await;
        }
        let mut call = Call::new("PUT", to)
            .header("x-amz-copy-source", source)
            .header("x-amz-copy-source-if-match", quoted(&file.version));
        if new {
            call = call.header("if-none-match", "*");
        }
        let answer = match self.send(call).await? {
            answer if answer.status < 300 => answer,
            answer => {
                let why = No::read(answer).await?;
                if !why.is_unknown() || !new {
                    return Err(why.error());
                }
                return Box::pin(self.copy(from, to, file, false)).await;
            }
        };
        // It begins to answer before it is done, and may say no after all.
        let text = http::text(answer).await?;
        match Document::parse(&text) {
            Ok(doc) if doc.root_element().has_tag_name("Error") => Err(silent()),
            _ if text.contains("<Error>") => Err(silent()),
            _ => Ok(()),
        }
    }

    async fn copy_in_parts(&self, source: &str, to: &str, file: &FileThere) -> Result<()> {
        let upload = self.begin(to).await?;
        let size = ONE_COPY.min(1 << 30);
        let mut parts = Vec::new();
        let mut at = 0;
        while at < file.bytes {
            let end = (at + size).min(file.bytes);
            let number = parts.len() + 1;
            let call = Call::new("PUT", to)
                .query("partNumber", number.to_string())
                .query("uploadId", upload.clone())
                .header("x-amz-copy-source", source)
                .header("x-amz-copy-source-if-match", quoted(&file.version))
                .header("x-amz-copy-source-range", format!("bytes={at}-{}", end - 1));
            let copied = match self.call(call).await {
                Ok(answer) => http::text(answer).await?,
                Err(e) => {
                    self.give_up(to, &upload).await;
                    return Err(e);
                }
            };
            let doc = Document::parse(&copied).map_err(|_| silent())?;
            parts.push(field(&doc, "ETag").ok_or_else(silent)?);
            at = end;
        }
        self.finish(to, &upload, &parts, &Over::Nothing).await?;
        Ok(())
    }

    /// Begins to send a file in parts.
    async fn begin(&self, key: &str) -> Result<String> {
        let answer = self
            .call(Call::new("POST", key).query("uploads", ""))
            .await?;
        let text = http::text(answer).await?;
        let doc = Document::parse(&text).map_err(|_| silent())?;
        field(&doc, "UploadId").ok_or_else(silent)
    }

    async fn give_up(&self, key: &str, upload: &str) {
        // If this does not work, the parts stay until the bucket throws them away.
        let _ = self
            .call(Call::new("DELETE", key).query("uploadId", upload))
            .await;
    }

    async fn finish(
        &self,
        key: &str,
        upload: &str,
        parts: &[String],
        over: &Over,
    ) -> Result<String> {
        let all = parts.iter().enumerate().map(|(n, tag)| {
            let tag = tag.replace('&', "&amp;").replace('<', "&lt;");
            format!(
                "<Part><PartNumber>{}</PartNumber><ETag>{tag}</ETag></Part>",
                n + 1
            )
        });
        let body = format!(
            "<CompleteMultipartUpload>{}</CompleteMultipartUpload>",
            all.collect::<String>()
        );
        for guarded in [true, false] {
            let mut call = Call::new("POST", key)
                .query("uploadId", upload)
                .body(body.clone().into_bytes());
            if guarded {
                call = guard(call, over);
            }
            let answer = match self.send(call).await? {
                answer if answer.status < 300 => answer,
                answer => {
                    let why = No::read(answer).await?;
                    if guarded && why.is_unknown() {
                        continue;
                    }
                    return Err(why.error());
                }
            };
            let text = http::text(answer).await?;
            let doc = Document::parse(&text).map_err(|_| silent())?;
            if let Some(code) = field(&doc, "Code") {
                let (status, region) = (500, None);
                return Err(No {
                    status,
                    code,
                    region,
                }
                .error());
            }
            return Ok(tag(&field(&doc, "ETag").ok_or_else(silent)?));
        }
        Err(silent())
    }

    async fn write_whole(&self, key: &str, put: &Put) -> Result<String> {
        let mut bytes = Vec::with_capacity(put.bytes as usize);
        let read = put.from.open(0).await?.from.read_to_end(&mut bytes).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        for guarded in [true, false] {
            let mut call = Call::new("PUT", key).body(bytes.clone());
            if guarded {
                call = guard(call, &put.over);
            }
            let answer = self.send(call).await?;
            if answer.status < 300 {
                return Ok(tag(answer.header("etag").unwrap_or_default()));
            }
            let why = No::read(answer).await?;
            // An older server has never heard of conditions. What was there was looked
            // at a moment ago.
            if !guarded || !why.is_unknown() {
                return Err(why.error());
            }
        }
        Err(silent())
    }

    async fn write_in_parts(&self, key: &str, put: &Put) -> Result<String> {
        const MB: u64 = 1 << 20;
        let size = (put.bytes / PARTS + 1).div_ceil(MB) * MB;
        let size = size.max(LARGE);
        let mut parts: Vec<String> = Vec::new();
        // What an earlier try got there, if it sent the same thing.
        let before = &put.before;
        let same = before["sha256"] == put.sha256.as_str() && before["size"] == size;
        let upload = match before["upload"].as_str().filter(|_| same) {
            Some(upload) => {
                let tags = before["parts"].as_array().into_iter().flatten();
                parts.extend(tags.filter_map(|tag| tag.as_str().map(str::to_owned)));
                upload.to_owned()
            }
            None => self.begin(key).await?,
        };
        let note = |parts: &[String]| json!({ "upload": upload, "sha256": put.sha256, "size": size, "parts": parts });
        while parts.len() as u64 * size < put.bytes {
            let from = parts.len() as u64 * size;
            let long = size.min(put.bytes - from);
            let mut body = put.from.open(from).await?;
            let call = Call::new("PUT", key)
                .query("partNumber", (parts.len() + 1).to_string())
                .query("uploadId", upload.clone());
            let call = if long <= IN_MEMORY || !self.place.secure {
                let mut bytes = Vec::with_capacity(long as usize);
                let read = body.from.take(long).read_to_end(&mut bytes).await;
                read.map_err(|e| Error::broken(e.to_string()))?;
                call.body(bytes)
            } else {
                body.from = Box::new(body.from.take(long));
                body.bytes = Some(long);
                Call {
                    body,
                    hash: UNSIGNED.into(),
                    ..call
                }
            };
            match self.call(call).await {
                Ok(answer) => {
                    let tag = answer.header("etag").ok_or_else(silent)?;
                    parts.push(tag.to_owned());
                }
                // Somebody cleaned up what an earlier try had left.
                Err(Error::NotFound { .. }) if same => {
                    put.progress.got(Value::Null).await?;
                    return Err(silent());
                }
                Err(e) => return Err(e),
            }
            put.progress.got(note(&parts)).await?;
        }
        let done = self.finish(key, &upload, &parts, &put.over).await;
        if matches!(done, Err(Error::Conflict { .. } | Error::BadInput { .. })) {
            self.give_up(key, &upload).await;
        }
        if matches!(done, Err(Error::NotFound { .. })) {
            put.progress.got(Value::Null).await?;
            return Err(silent());
        }
        done
    }

    /// An older version of a key, in a bucket that keeps them all.
    async fn older(&self, key: &str, version: &str) -> Result<Option<String>> {
        let mut marker: Option<(String, String)> = None;
        loop {
            let mut call = Call::new("GET", "")
                .query("versions", "")
                .query("prefix", key);
            if let Some((key, id)) = marker {
                call = call.query("key-marker", key).query("version-id-marker", id);
            }
            let text = http::text(self.call(call).await?).await?;
            let doc = Document::parse(&text).map_err(|_| silent())?;
            for one in doc
                .descendants()
                .filter(|n| n.tag_name().name() == "Version")
            {
                let said = |name: &str| {
                    let found = one.children().find(|n| n.tag_name().name() == name);
                    found.and_then(|n| n.text()).unwrap_or_default()
                };
                if said("Key") == key && tag(said("ETag")) == version {
                    return Ok(Some(said("VersionId").to_owned()));
                }
            }
            let more = field(&doc, "IsTruncated").as_deref() == Some("true");
            let next = (
                field(&doc, "NextKeyMarker"),
                field(&doc, "NextVersionIdMarker"),
            );
            marker = match next {
                (Some(key), Some(id)) if more => Some((key, id)),
                _ => return Ok(None),
            };
        }
    }
}

fn is_region(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    !text.is_empty() && text.chars().all(plain)
}

/// Lets the server itself look once more, in the same moment as it writes.
fn guard<'a>(call: Call<'a>, over: &Over) -> Call<'a> {
    match over {
        Over::Nothing => call.header("if-none-match", "*"),
        Over::Version(version) => call.header("if-match", quoted(version)),
    }
}

/// What a list of keys says.
pub(crate) struct Page {
    /// Each key, with what is known about it.
    pub(crate) keys: Vec<(String, FileThere)>,
    /// What the keys in folders begin with.
    folders: Vec<String>,
    pub(crate) next: Option<String>,
}

impl Page {
    fn read(text: &str) -> Result<Self> {
        let doc = Document::parse(text).map_err(|_| silent())?;
        // Anything else, such as a page to sign in to a network, would look like a
        // bucket with nothing in it.
        if doc.root_element().tag_name().name() != "ListBucketResult" {
            return Err(silent());
        }
        let encoded = field(&doc, "EncodingType").as_deref() == Some("url");
        let key = |text: &str| match encoded {
            // A space can come as a plus as well.
            true => from_an_address(&text.replace('+', "%20")),
            false => text.to_owned(),
        };
        let (mut keys, mut folders) = (Vec::new(), Vec::new());
        for one in doc.root_element().children() {
            let said = |name: &str| {
                let found = one.children().find(|n| n.tag_name().name() == name);
                found.and_then(|n| n.text()).unwrap_or_default()
            };
            match one.tag_name().name() {
                "Contents" => keys.push((
                    key(said("Key")),
                    FileThere {
                        bytes: said("Size").parse().unwrap_or_default(),
                        changed: iso(said("LastModified")),
                        version: tag(said("ETag")),
                    },
                )),
                "CommonPrefixes" => folders.push(key(said("Prefix"))),
                _ => {}
            }
        }
        let more = field(&doc, "IsTruncated").as_deref() == Some("true");
        Ok(Self {
            keys,
            folders,
            next: field(&doc, "NextContinuationToken").filter(|_| more),
        })
    }
}

#[async_trait]
impl Speaks for S3<'_> {
    async fn list(&self, at: &str, next: Option<&str>) -> Result<Listed> {
        let inside = self.inside(at);
        let page = self.page(&inside, true, next, PAGE).await?;
        if page.keys.is_empty() && page.folders.is_empty() && next.is_none() && !at.is_empty() {
            return Err(Error::not_found("the folder"));
        }
        let name = |key: &str| Some(key.strip_prefix(&inside)?.trim_end_matches('/').to_owned());
        let folders: Vec<_> = page.folders.iter().filter_map(|key| name(key)).collect();
        // A bucket can have `a` and `a/b`. A folder has only one of the two, and what
        // is in it would be out of reach.
        let files = page.keys.into_iter().filter_map(|(key, file)| {
            let name = name(&key)?;
            let fine = !name.is_empty() && !key.ends_with('/') && !folders.contains(&name);
            fine.then_some(There {
                name,
                file: Some(file),
            })
        });
        let mut things: Vec<_> = files.collect();
        things.extend(folders.iter().map(There::folder));
        Ok(Listed {
            things,
            next: page.next,
            unsure: vec![],
        })
    }

    async fn look(&self, at: &str) -> Result<Option<There>> {
        let name = split(at).1.to_owned();
        if !at.is_empty()
            && let Some(file) = self.file(at).await?
        {
            let file = Some(file);
            return Ok(Some(There { name, file }));
        }
        let there = at.is_empty() || self.is_folder(at).await?;
        Ok(there.then(|| There::folder(name)))
    }

    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Body> {
        let key = self.key(at);
        let mut call = Call::new("GET", &key).header("if-match", quoted(version));
        if from > 0 {
            call = call.header("range", format!("bytes={from}-"));
        }
        let answer = self.send(call).await?;
        if matches!(answer.status, 404 | 412) && self.place.versions {
            let Some(id) = self.older(&key, version).await? else {
                return Err(Error::not_found("that version"));
            };
            let mut call = Call::new("GET", &key).query("versionId", id);
            if from > 0 {
                call = call.header("range", format!("bytes={from}-"));
            }
            return http::from_there(self.send(call).await?, from).await;
        }
        match answer.status {
            200 | 206 | 416 => {
                // Not every server looks at the condition.
                let is = answer.header("etag").map(tag);
                if is.is_some_and(|is| is != version) {
                    return Err(Error::conflict("the file"));
                }
                http::from_there(answer, from).await
            }
            _ => Err(No::read(answer).await?.error()),
        }
    }

    async fn write(&self, put: Put) -> Result<There> {
        let key = self.key(&put.at);
        // Not every server knows conditions, and some do not say so.
        let now = self.look(&put.at).await?;
        let fits = match (&put.over, now) {
            (Over::Nothing, None) => true,
            (
                Over::Version(version),
                Some(There {
                    file: Some(file), ..
                }),
            ) => file.version == *version,
            _ => false,
        };
        if !fits {
            return Err(Error::conflict("the file"));
        }
        let version = match put.bytes <= LARGE {
            true => self.write_whole(&key, &put).await?,
            false => self.write_in_parts(&key, &put).await?,
        };
        Ok(There {
            name: split(&put.at).1.to_owned(),
            file: Some(FileThere {
                bytes: put.bytes,
                changed: None,
                version,
            }),
        })
    }

    async fn make_folder(&self, at: &str) -> Result<()> {
        if self.file(at).await?.is_some() {
            return Err(Error::conflict("the folder"));
        }
        self.mark(at, None).await
    }

    async fn rename(&self, from: &str, to: &str, what: Seen<'_>) -> Result<()> {
        match what {
            Seen::File(version) => {
                let file = self
                    .file(from)
                    .await?
                    .filter(|file| file.version == version);
                let file = file.ok_or_else(|| Error::not_found("the file"))?;
                if self.look(to).await?.is_some() {
                    return Err(Error::conflict("it"));
                }
                self.copy(&self.key(from), &self.key(to), &file, true)
                    .await?;
                self.remove_version(&self.key(from), &file.version).await?;
                self.keep_folder_of(from).await
            }
            Seen::Folder => self.rename_folder(from, to).await,
        }
    }

    async fn remove(&self, at: &str, what: Seen<'_>) -> Result<()> {
        match what {
            Seen::File(version) => {
                let Some(file) = self.file(at).await? else {
                    return Ok(());
                };
                if file.version != version {
                    return Err(Error::conflict("the file"));
                }
                self.remove_version(&self.key(at), version).await?;
                self.keep_folder_of(at).await
            }
            Seen::Folder => {
                if self.first_in(at).await?.is_some() || self.file(at).await?.is_some() {
                    return Err(Error::conflict("the folder"));
                }
                self.call(Call::new("DELETE", &self.inside(at))).await?;
                self.keep_folder_of(at).await
            }
        }
    }
}

impl S3<'_> {
    /// There is no such thing as renaming a folder. Every key in it is copied and
    /// removed, one after the other. The new folder says where it comes from until
    /// that is done, so that whoever goes on knows that it is the same rename.
    async fn rename_folder(&self, from: &str, to: &str) -> Result<()> {
        let (old, new) = (self.inside(from), self.inside(to));
        if !self.is_folder(from).await? {
            return Err(Error::not_found("the folder"));
        }
        let mine = sign::hash(self.key(from).as_bytes());
        let begun = self.head(&new).await?;
        let begun = begun.is_some_and(|marker| marker.header(FROM) == Some(&mine));
        if !begun {
            if self.look(to).await?.is_some() {
                return Err(Error::conflict("the folder"));
            }
            self.mark(to, Some(from)).await?;
        }
        loop {
            // Always the first page, because what was on it is gone after that.
            let page = self.page(&old, false, None, PAGE).await?;
            let rest: Vec<_> = page
                .keys
                .into_iter()
                .filter(|(key, _)| *key != old)
                .collect();
            if rest.is_empty() {
                break;
            }
            for (key, file) in rest {
                let name = key.strip_prefix(&old).unwrap_or_default();
                self.copy(&key, &format!("{new}{name}"), &file, false)
                    .await?;
                self.remove_version(&key, &file.version).await?;
            }
        }
        self.call(Call::new("DELETE", &old)).await?;
        self.mark(to, None).await?;
        self.keep_folder_of(from).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_leads_nowhere_else() {
        assert!(is_region("eu-central-1"));
        for text in ["", "x.example.org/", "a b", "a@b", "a:1"] {
            assert!(!is_region(text), "{text}");
        }
    }

    #[test]
    fn reads_a_page_of_keys() {
        let page = Page::read(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <IsTruncated>true</IsTruncated><EncodingType>url</EncodingType>
  <NextContinuationToken>1/2=</NextContinuationToken>
  <Contents><Key>a%20b%2B.txt</Key><LastModified>2026-12-24T12:30:00.000Z</LastModified>
    <ETag>&quot;abc&quot;</ETag><Size>12</Size></Contents>
  <CommonPrefixes><Prefix>photos/</Prefix></CommonPrefixes>
</ListBucketResult>"#,
        );
        let page = page.unwrap();
        assert_eq!(page.keys[0].0, "a b+.txt");
        assert_eq!(page.keys[0].1.version, "abc");
        assert_eq!(
            (page.folders, page.next),
            (vec!["photos/".into()], Some("1/2=".into()))
        );
        for other in [
            "<html>",
            "<html/>",
            "<Error><Code>InternalError</Code></Error>",
        ] {
            assert!(Page::read(other).is_err(), "{other}");
        }
    }
}
