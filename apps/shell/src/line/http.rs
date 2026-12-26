//! Talks to a node.black server the way `docs/DESIGN.md` describes under "Over HTTP".

use reqwest::{
    Client, ClientBuilder, Method, RequestBuilder, Response, StatusCode,
    header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, LOCATION, RANGE},
};
use serde_json::{Map, Value, json};
use std::{
    io::SeekFrom,
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tauri::Url;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Larger files go in parts, so that a break costs one part and not everything.
const PART: u64 = 8 << 20;
/// How often a part is tried before we say that nobody answers.
const TRIES: u32 = 5;
/// The most that goes to the page at once. A film asks again for the next.
const PIECE: u64 = 4 << 20;

/// What went wrong.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Fail {
    /// The server said no. This is what it said, with the fields from the one list of errors.
    Said(Value),
    /// Nobody answered, or not one of ours.
    Unreachable(String),
}

pub(crate) type Reply<T = Value> = Result<T, Fail>;

impl Fail {
    pub(crate) fn signed_out(&self) -> bool {
        // A key that somebody turned off is as over as one that ended.
        matches!(self, Self::Said(said) if said["error"] == "signed_out" || said["error"] == "cut_off")
    }
    /// Something on this device, which is nobody's mistake but ours.
    pub(crate) fn here(why: impl ToString) -> Self {
        Self::Said(json!({"error": "broken", "why": why.to_string()}))
    }
}

impl From<reqwest::Error> for Fail {
    fn from(e: reqwest::Error) -> Self {
        // The address may have a name in it that does not belong in a message.
        Self::Unreachable(e.without_url().to_string())
    }
}

/// The client. One for the whole app, because it keeps connections open.
pub(crate) fn client() -> Client {
    // Between two pieces of an answer, and not for all of it.
    with(Client::builder().read_timeout(Duration::from_secs(60)))
}

/// One for the lasting connection, where a minute of silence is nothing special.
pub(super) fn client_for_live() -> Client {
    static ONE: OnceLock<Client> = OnceLock::new();
    ONE.get_or_init(|| with(Client::builder().http1_only()))
        .clone()
}

fn with(client: ClientBuilder) -> Client {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("this speaks every version of TLS we allow")
    .with_root_certificates(roots)
    .with_no_client_auth();
    client
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(10))
        // A server that sends us somewhere else would get our key there.
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("node.black/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("nothing in here depends on the computer")
}

/// Who answers at an address.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum There {
    /// A server of ours.
    Ours {
        /// What the organization is called, if it tells.
        name: Option<String>,
        /// Whether the two understand each other, as [`nbk_core::fits`] says it.
        fits: std::cmp::Ordering,
    },
    /// Something else.
    Other,
    Nobody,
}

/// A server, and who we are there.
#[derive(Clone)]
pub(crate) struct Server {
    pub(crate) http: Client,
    pub(crate) address: Url,
    pub(crate) key: Option<String>,
}

impl Server {
    fn ask(&self, method: Method, path: &str) -> Reply<RequestBuilder> {
        Ok(self
            .request(method, path)?
            .header(ACCEPT, "application/json"))
    }

    // Raw reads negotiate a file format. Adding a wildcard after JSON would
    // still ask for a conversion, since reqwest appends repeated headers.
    fn request(&self, method: Method, path: &str) -> Reply<RequestBuilder> {
        let url = self.address.join(path).map_err(Fail::here)?;
        let mut ask = self.http.request(method, url);
        if let Some(key) = &self.key {
            ask = ask.bearer_auth(key);
        }
        Ok(ask)
    }

    /// Who answers here.
    pub(crate) async fn about(&self) -> There {
        let ask = self.ask(Method::GET, "/auth/about");
        let ask = ask.map(|ask| ask.timeout(Duration::from_secs(8)));
        let Ok(Ok(answer)) = async { Ok::<_, Fail>(ask?.send().await) }.await else {
            return There::Nobody;
        };
        if [502, 503, 504].contains(&answer.status().as_u16()) {
            // Something in between is there, and our server is not.
            return There::Nobody;
        }
        if let Ok(about) = read(answer).await
            && about["node_black"].is_object()
        {
            let version = |name: &str| {
                let said = about["node_black"][name].as_u64();
                said.and_then(|it| it.try_into().ok()).unwrap_or(1)
            };
            return There::Ours {
                name: about["name"].as_str().map(str::to_owned),
                fits: nbk_core::fits(version("speaks"), version("since")),
            };
        }
        // One from before there was this question says in our words that it does not know it.
        match self.auth("about", &json!({})).await {
            Err(Fail::Said(said)) if said["error"] == "not_found" => There::Ours {
                name: None,
                fits: nbk_core::fits(1, 1),
            },
            _ => There::Other,
        }
    }

    /// Everything it says about itself to anybody who asks.
    pub(crate) async fn about_all(&self) -> Reply {
        read(self.ask(Method::GET, "/auth/about")?.send().await?).await
    }

    /// One step of signing in or out.
    pub(crate) async fn auth(&self, step: &str, body: &Value) -> Reply {
        read(
            self.ask(Method::POST, &format!("/auth/{step}"))?
                .json(body)
                .send()
                .await?,
        )
        .await
    }

    /// Does one operation.
    pub(crate) async fn run(&self, op: &str, body: &Map<String, Value>) -> Reply {
        read(
            self.ask(Method::POST, &format!("/v1/{op}"))?
                .json(body)
                .send()
                .await?,
        )
        .await
    }

    /// Does an operation that takes contents, from a file.
    pub(crate) async fn send(
        &self,
        op: &str,
        input: &Map<String, Value>,
        file: &Path,
        mut progress: impl FnMut(u64, u64),
    ) -> Reply {
        let all = tokio::fs::metadata(file).await.map_err(Fail::here)?.len();
        let path = format!("/v1/{op}?{}", query(input));
        if all <= PART {
            let bytes = tokio::fs::read(file).await.map_err(Fail::here)?;
            let answer = self.ask(Method::POST, &path)?.body(bytes).send().await?;
            progress(all, all);
            return read(answer).await;
        }

        // Resumable uploads, as the IETF has them. First only a place to send it to.
        let begun = self
            .ask(Method::POST, &path)?
            .header("upload-complete", "?0")
            .header("upload-length", all)
            .header(CONTENT_LENGTH, 0)
            .send()
            .await?;
        if !begun.status().is_success() {
            return read(begun).await;
        }
        let to = begun
            .headers()
            .get(LOCATION)
            .and_then(|to| to.to_str().ok());
        let to = to
            .ok_or_else(|| Fail::here("the server gave no place for this upload"))?
            .to_owned();

        let mut from = 0;
        let mut tries = 0;
        loop {
            match self.part(&to, file, from, all).await {
                Ok(Part::Done(answer)) => {
                    progress(all, all);
                    return Ok(answer);
                }
                Ok(Part::Arrived(until)) => {
                    from = until;
                    tries = 0;
                    progress(from, all);
                }
                Err(Fail::Unreachable(why)) => {
                    tries += 1;
                    if tries >= TRIES {
                        return Err(Fail::Unreachable(why));
                    }
                    tokio::time::sleep(Duration::from_millis(400 << tries)).await;
                    // Part of it may have arrived all the same.
                    if let Ok(until) = self.arrived(&to).await {
                        from = until;
                    }
                }
                Err(said) => return Err(said),
            }
        }
    }

    async fn part(&self, to: &str, file: &Path, from: u64, all: u64) -> Reply<Part> {
        let mut file = tokio::fs::File::open(file).await.map_err(Fail::here)?;
        file.seek(SeekFrom::Start(from)).await.map_err(Fail::here)?;
        let mut bytes = Vec::new();
        file.take(PART)
            .read_to_end(&mut bytes)
            .await
            .map_err(Fail::here)?;
        let until = from + bytes.len() as u64;
        let last = until >= all;
        let answer = self
            .ask(Method::PATCH, to)?
            .header(CONTENT_TYPE, "application/partial-upload")
            .header("upload-offset", from)
            .header("upload-complete", if last { "?1" } else { "?0" })
            .body(bytes)
            .send()
            .await?;
        if last {
            return read(answer).await.map(Part::Done);
        }
        if !answer.status().is_success() {
            return read(answer).await.map(|_| Part::Arrived(until));
        }
        Ok(Part::Arrived(offset(&answer).unwrap_or(until)))
    }

    /// How much of an upload the server has.
    async fn arrived(&self, to: &str) -> Reply<u64> {
        let answer = self.ask(Method::HEAD, to)?.send().await?;
        offset(&answer).ok_or_else(|| Fail::Unreachable("the upload is gone".into()))
    }

    /// Contents as an answer, with the text in it. For what is shown as text.
    pub(crate) async fn text(&self, input: &Map<String, Value>) -> Reply {
        let url = format!("/v1/read?{}", query(input));
        let answer = self
            .request(Method::GET, &url)?
            .header(ACCEPT, "*/*")
            .send()
            .await?;
        if !answer.status().is_success() {
            return read(answer).await;
        }
        let said = |name: &str| {
            let value = answer.headers().get(name).and_then(|v| v.to_str().ok());
            value.unwrap_or_default().to_owned()
        };
        let (rev, hash) = (said("nbk-rev"), said("etag"));
        let name = file_name(&said("content-disposition"));
        let hash = hash.trim_start_matches("W/").trim_matches('"').to_owned();
        let bytes = answer.bytes().await?;
        let blob = (!hash.is_empty()).then(|| json!({"id": hash, "bytes": bytes.len()}));
        Ok(json!({
            "name": name,
            "rev": rev.parse::<u64>().ok(),
            "blob": blob,
            "bytes": bytes.len(),
            "text": std::str::from_utf8(&bytes).ok(),
        }))
    }

    /// Contents for the page: all of it, or a part of a film.
    pub(crate) async fn contents(&self, query: &str, range: Option<&str>) -> Reply<Response> {
        let url = format!("/v1/read?{query}");
        let mut ask = self.request(Method::GET, &url)?.header(ACCEPT, "*/*");
        if let Some(range) = range.and_then(piece) {
            ask = ask.header(RANGE, range);
        }
        Ok(ask.send().await?)
    }
}

enum Part {
    Arrived(u64),
    Done(Value),
}

fn offset(answer: &Response) -> Option<u64> {
    answer
        .headers()
        .get("upload-offset")?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

/// The answer, or what the server said was wrong.
async fn read(answer: Response) -> Reply {
    let status = answer.status();
    let bytes = answer.bytes().await?;
    let value: Option<Value> = serde_json::from_slice(&bytes).ok();
    match value {
        Some(value) if status.is_success() => Ok(value),
        Some(said) if said["error"].is_string() => Err(Fail::Said(said)),
        // A proxy in between, or something else at this address.
        _ if status == StatusCode::BAD_GATEWAY || status == StatusCode::GATEWAY_TIMEOUT => {
            Err(Fail::Unreachable("The server is not running".into()))
        }
        _ => Err(Fail::Unreachable(format!(
            "this is no node.black server ({status})"
        ))),
    }
}

/// The name in `inline; filename*=UTF-8''crew%20list.md`.
fn file_name(disposition: &str) -> String {
    let encoded = disposition.split("filename*=UTF-8''").nth(1);
    let plain = disposition.split("filename=").nth(1);
    let text = encoded.or(plain).unwrap_or_default();
    let text = text
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches('"');
    if encoded.is_none() {
        return text.to_owned();
    }
    // An address decodes the same way, except for the plus.
    let pair = format!("n={}", text.replace('+', "%2B"));
    let mut pairs = tauri::Url::parse(&format!("nbk:/?{pair}"))
        .map(|url| {
            url.query_pairs()
                .map(|(_, v)| v.into_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    pairs.pop().unwrap_or_default()
}

/// Input in an address: text as it is, and everything else as JSON.
pub(crate) fn query(input: &Map<String, Value>) -> String {
    let mut out = tauri::Url::parse("nbk:/").expect("this is an address");
    for (name, value) in input {
        match value {
            Value::Null => {}
            Value::String(text) => {
                out.query_pairs_mut().append_pair(name, text);
            }
            Value::Array(all) => {
                for one in all {
                    let text = one.as_str().map_or_else(|| one.to_string(), str::to_owned);
                    out.query_pairs_mut().append_pair(name, &text);
                }
            }
            other => {
                out.query_pairs_mut().append_pair(name, &other.to_string());
            }
        }
    }
    out.query().unwrap_or_default().to_owned()
}

/// A film player asks for "everything from here on". It gets a piece, and asks again.
fn piece(range: &str) -> Option<String> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let from: u64 = from.parse().ok()?;
    let most = from + PIECE - 1;
    let to = to.parse().map_or(most, |to: u64| to.min(most));
    (to >= from).then(|| format!("bytes={from}-{to}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::Mutex,
        thread,
    };

    #[test]
    fn a_film_comes_in_pieces() {
        assert_eq!(piece("bytes=0-").as_deref(), Some("bytes=0-4194303"));
        assert_eq!(piece("bytes=100-199").as_deref(), Some("bytes=100-199"));
        assert_eq!(
            piece("bytes=5000000-99999999").as_deref(),
            Some("bytes=5000000-9194303")
        );
        for odd in ["bytes=-500", "bytes=9-3", "lines=1-2", "bytes=a-b"] {
            assert_eq!(piece(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_file_keeps_its_name() {
        assert_eq!(
            file_name("inline; filename*=UTF-8''crew%20list%2B1.md"),
            "crew list+1.md"
        );
        assert_eq!(file_name("attachment; filename=\"a.txt\"; size=3"), "a.txt");
        assert_eq!(file_name(""), "");
    }

    #[test]
    fn input_fits_in_an_address() {
        let input = json!({"ref": "/a b&c.md", "base": 4, "none": null, "tags": ["x", 2], "deep": {"a": 1}});
        let Value::Object(input) = input else {
            unreachable!()
        };
        assert_eq!(
            query(&input),
            "base=4&deep=%7B%22a%22%3A1%7D&ref=%2Fa+b%26c.md&tags=x&tags=2"
        );
    }

    /// A server that answers from the request line and headers.
    fn answers(says: fn(&str) -> (&'static str, &'static str)) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut read = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                while read.read_line(&mut head).unwrap_or(0) > 2 {}
                let long = head.to_lowercase();
                let long = long
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|l| l.lines().next());
                let long = long.and_then(|l| l.trim().parse().ok()).unwrap_or(0);
                let _ = read.read_exact(&mut vec![0; long]);
                let (status, body) = says(&head);
                let long = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: {long}\r\nconnection: close\r\n\r\n{body}"
                );
            }
        });
        Server {
            http: client(),
            address,
            key: None,
        }
    }

    #[tokio::test]
    async fn raw_reads_do_not_ask_for_json_conversion() {
        let server = answers(|head| {
            let head = head.to_ascii_lowercase();
            let accepts: Vec<_> = head
                .lines()
                .filter_map(|l| l.strip_prefix("accept: "))
                .collect();
            if head.starts_with("post /v1/me ") && accepts == ["application/json"] {
                return ("200 OK", "{}");
            }
            if accepts != ["*/*"] {
                return ("406 Not Acceptable", r#"{"error":"unsupported"}"#);
            }
            if head.contains("range: bytes=0-3") {
                return ("206 Partial Content", "note");
            }
            ("200 OK", "note text")
        });
        let input = json!({"ref": "/old.md"});
        let file = server.text(input.as_object().unwrap()).await.unwrap();
        assert_eq!(file["text"], "note text");
        let part = server
            .contents("ref=movie.mp4", Some("bytes=0-3"))
            .await
            .unwrap();
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(part.text().await.unwrap(), "note");
        assert_eq!(server.run("me", &Map::new()).await.unwrap(), json!({}));
    }

    #[tokio::test]
    async fn ours_are_told_from_others() {
        // One that speaks as this app does, whatever that is by now.
        let ours_now = json!({
            "node_black": { "speaks": nbk_core::SPEAKS, "since": nbk_core::SINCE },
            "name": "Tidewater",
        });
        static NOW: OnceLock<String> = OnceLock::new();
        NOW.get_or_init(|| ours_now.to_string());
        let new = answers(|_| ("200 OK", NOW.get().map_or("", String::as_str)));
        let ours = |name: Option<&str>, fits| There::Ours {
            name: name.map(str::to_owned),
            fits,
        };
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(new.about().await, ours(Some("Tidewater"), Equal));
        let newer = answers(|_| ("200 OK", r#"{"node_black":{"speaks":9000,"since":8000}}"#));
        assert_eq!(newer.about().await, ours(None, Greater));
        let older = answers(|_| ("200 OK", r#"{"node_black":{"speaks":0,"since":0}}"#));
        assert_eq!(older.about().await, ours(None, Less));
        // It knows no `GET` there, and says so without a word.
        let old = answers(|line| match line.starts_with("GET") {
            true => ("405 Method Not Allowed", ""),
            false => (
                "404 Not Found",
                r#"{"error":"not_found","what":"/auth/about"}"#,
            ),
        });
        assert_eq!(old.about().await, ours(None, nbk_core::fits(1, 1)));
        for body in ["<h1>It works!</h1>", "{}"] {
            let page: fn(&str) -> _ = match body {
                "{}" => |_| ("200 OK", "{}"),
                _ => |_| ("200 OK", "<h1>It works!</h1>"),
            };
            assert_eq!(answers(page).about().await, There::Other, "{body}");
        }
        let resting = answers(|_| ("502 Bad Gateway", "<h1>502</h1>"));
        assert_eq!(resting.about().await, There::Nobody);
        let nobody = Server {
            address: Url::parse("http://127.0.0.1:9").unwrap(),
            ..resting
        };
        assert_eq!(nobody.about().await, There::Nobody);
    }

    /// A server that takes uploads the way ours does, and hangs up in the middle of the parts it is
    /// told to. It keeps what had arrived until then.
    fn uploads(hang_up_on: &'static [usize]) -> (Url, Arc<Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let kept = Arc::new(Mutex::new(Vec::new()));
        let mine = kept.clone();
        thread::spawn(move || {
            let mut part = 0;
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut read = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                while read.read_line(&mut head).unwrap_or(0) > 2 {}
                let head = head.to_lowercase();
                let of = |name: &str| {
                    let line = head
                        .lines()
                        .find_map(|l| l.strip_prefix(&format!("{name}: ")));
                    line.unwrap_or_default().trim().to_owned()
                };
                let length: usize = of("content-length").parse().unwrap_or(0);
                let mut kept = mine.lock().unwrap();
                let answer = if head.starts_with("post") {
                    assert_eq!((of("upload-complete"), length), ("?0".into(), 0));
                    "HTTP/1.1 201 Created\r\nlocation: /uploads/u1\r\n".to_owned()
                } else if head.starts_with("head") {
                    format!(
                        "HTTP/1.1 204 No Content\r\nupload-offset: {}\r\n",
                        kept.len()
                    )
                } else {
                    part += 1;
                    assert_eq!(of("upload-offset"), kept.len().to_string());
                    let breaks = hang_up_on.contains(&part);
                    let mut bytes = vec![0; if breaks { length / 3 } else { length }];
                    read.read_exact(&mut bytes).unwrap();
                    kept.extend(bytes);
                    if breaks {
                        continue;
                    }
                    format!("HTTP/1.1 200 OK\r\nupload-offset: {}\r\n", kept.len())
                };
                let body = if of("upload-complete") == "?1" {
                    r#"{"rev":7}"#
                } else {
                    ""
                };
                let rest = format!(
                    "connection: close\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all((answer + &rest).as_bytes()).unwrap();
            }
        });
        (address, kept)
    }

    #[tokio::test]
    async fn an_upload_arrives_whole_after_breaks() {
        let (address, kept) = uploads(&[2, 3, 5]);
        let bytes: Vec<u8> = (0..PART * 3 + 12_345)
            .map(|i| (i * 31 % 251) as u8)
            .collect();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), &bytes).unwrap();
        let server = Server {
            http: client(),
            address,
            key: Some("key".into()),
        };
        let mut last = 0;
        let answer = server
            .send("write", &Map::new(), file.path(), |sent, all| {
                assert!(sent >= last && all == bytes.len() as u64);
                last = sent;
            })
            .await;
        assert_eq!(answer.unwrap(), json!({"rev": 7}));
        assert!(
            *kept.lock().unwrap() == bytes,
            "every byte, in order and once"
        );
        assert_eq!(last, bytes.len() as u64);
    }

    #[tokio::test]
    async fn nobody_there_is_not_a_no() {
        let address = Url::parse("http://127.0.0.1:9").unwrap();
        let server = Server {
            http: client(),
            address,
            key: None,
        };
        let fail = server.run("me", &Map::new()).await.unwrap_err();
        assert!(
            matches!(&fail, Fail::Unreachable(why) if !why.contains("127.0.0.1")),
            "{fail:?}"
        );
    }
}
