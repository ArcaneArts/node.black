//! A real server on a free port, and a client that shows everything.

use crate::stand_in::StandIn;
use axum::body::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use nbk_server::{Door, Settings, Web, serve};
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};

pub struct Server {
    pub at: SocketAddr,
    pub core: Arc<StandIn>,
    pub uploads: tempfile::TempDir,
    _texts: tempfile::TempDir,
}

impl Server {
    pub async fn start() -> Self {
        Self::with(Web::default(), None).await
    }

    pub async fn with(web: Web, address: Option<&str>) -> Self {
        Self::which(web, address, false).await
    }

    /// One where everybody is made up.
    pub async fn demo() -> Self {
        Self::which(Web::default(), None, true).await
    }

    async fn which(web: Web, address: Option<&str>, demo: bool) -> Self {
        let core = Arc::new(StandIn::organization());
        let uploads = tempfile::tempdir().expect("a folder");
        let texts = tempfile::tempdir().expect("a folder");
        let settings = Settings {
            address: address.map(|a| a.parse().expect("an address")),
            uploads: uploads.path().to_owned(),
            uploads_key: None,
            texts: texts.path().to_owned(),
            web,
            relay: None,
            demo,
            ..Settings::default()
        };
        let door = Door::new(core.clone(), core.clone(), settings).expect("doors");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let at = listener.local_addr().expect("an address");
        tokio::spawn(serve(listener, door, std::future::pending()));
        Self {
            at,
            core,
            uploads,
            _texts: texts,
        }
    }

    /// The origin of its pages.
    pub fn origin(&self) -> String {
        format!("http://localhost:{}", self.at.port())
    }

    /// A program with a key.
    pub fn program(&self, handle: &str) -> Client<'_> {
        let kind = nbk_core::ConnectionKind::Key;
        let key = self.core.key(handle, kind);
        let mut client = self.stranger();
        client.set("authorization", &format!("Bearer {key}"));
        client
    }

    /// A browser on our own page.
    pub fn browser(&self) -> Client<'_> {
        let mut client = self.stranger();
        client.set("origin", &self.origin());
        client
    }

    /// Somebody with nothing.
    pub fn stranger(&self) -> Client<'_> {
        let mut client = Client {
            server: self,
            headers: BTreeMap::new(),
            cookies: BTreeMap::new(),
        };
        client.set("host", &format!("localhost:{}", self.at.port()));
        client
    }
}

/// What somebody has to come in with: an authenticator app, and codes on paper.
pub struct Keeps {
    pub secret: String,
    pub codes: Vec<String>,
    /// When the code was shown that was used last.
    used: i64,
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.expect("after 1970").as_millis() as i64
}

impl Keeps {
    /// What the app shows, `steps` half minutes from now.
    pub fn shows(&self, steps: i64) -> String {
        nbk_server::code_at(&self.secret, now() + steps * 30_000).expect("a secret")
    }

    /// Waits until the app shows another code than the one that was used last, with
    /// enough time left to use it.
    pub async fn next_one(&self) {
        let step = |time: i64| time.div_euclid(30_000);
        while step(now()) <= step(self.used) || now() % 30_000 > 25_000 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    }

    /// A code that was not used yet. The app's clock may be half a minute ahead,
    /// so this works once more without waiting.
    pub async fn digits(&mut self) -> String {
        let next = (self.used + 30_000).max(now() - 1_000);
        while next > now() + 29_000 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        self.used = next;
        nbk_server::code_at(&self.secret, next).expect("a secret")
    }

    /// One of the codes on paper.
    pub fn code(&mut self) -> String {
        self.codes.pop().expect("one is left")
    }
}

/// Uses an invitation with a new authenticator app, the way a page or an app
/// does.
pub async fn come_in(client: &Client<'_>, code: &str, app: Option<&str>) -> (Got, Keeps) {
    let (got, keeps) = try_to_come_in(client, code, app).await;
    (got.ok(), keeps)
}

pub async fn try_to_come_in(client: &Client<'_>, code: &str, app: Option<&str>) -> (Got, Keeps) {
    let new = begin_to_come_in(client, code).await;
    go_on_to_come_in(client, code, app, &new).await
}

/// Opens an invitation and gets a new authenticator app ready.
pub async fn begin_to_come_in(client: &Client<'_>, code: &str) -> Value {
    let ask = serde_json::json!({ "code": code });
    let new = client.post("/auth/new_authenticator", ask).await;
    new.ok().json()
}

/// Types what that app shows.
pub async fn go_on_to_come_in(
    client: &Client<'_>,
    code: &str,
    app: Option<&str>,
    new: &Value,
) -> (Got, Keeps) {
    let used = now();
    let mut keeps = Keeps {
        secret: new["secret"].as_str().expect("a secret").into(),
        codes: Vec::new(),
        used,
    };
    let digits = nbk_server::code_at(&keeps.secret, used);
    let answer = serde_json::json!({ "id": new["id"], "digits": digits, "code": code, "app": app });
    let got = client.post("/auth/new_authenticator_answer", answer).await;
    if got.status.is_success() {
        let codes = got.json()["codes"].clone();
        keeps.codes = serde_json::from_value(codes).expect("codes to keep");
    }
    (got, keeps)
}

impl<'a> Client<'a> {
    /// Sam in a browser, who came with an invitation a moment ago.
    pub async fn sam(server: &'a Server) -> (Self, Keeps) {
        let mut sam = server.browser();
        let (got, keeps) = come_in(&sam, "invite-sam", None).await;
        sam.take_cookies(&got);
        (sam, keeps)
    }
}

#[derive(Clone)]
pub struct Client<'a> {
    server: &'a Server,
    headers: BTreeMap<String, String>,
    pub cookies: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct Got {
    pub status: StatusCode,
    pub headers: hyper::HeaderMap,
    pub body: Bytes,
}

impl Got {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }
    pub fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name).map(|v| v.to_str().expect("text"));
        value.unwrap_or_default()
    }
    #[track_caller]
    pub fn ok(self) -> Self {
        assert!(self.status.is_success(), "{self:?}");
        self
    }
    /// The kind of error, after checking that it is a proper one.
    #[track_caller]
    pub fn error(&self) -> String {
        assert!(!self.status.is_success(), "{self:?}");
        let body = self.json();
        assert!(body["message"].is_string(), "{body}");
        body["error"].as_str().expect("an error").to_owned()
    }
}

impl Client<'_> {
    pub fn set(&mut self, name: &str, value: &str) {
        self.headers.insert(name.into(), value.into());
    }

    pub fn with(&self, name: &str, value: &str) -> Self {
        let mut other = self.clone();
        other.set(name, value);
        other
    }

    /// Everything it sends along, the cookies too.
    pub fn all_headers(&self) -> Vec<(String, String)> {
        let mut all: Vec<_> = self.headers.clone().into_iter().collect();
        if !self.cookies.is_empty() {
            let cookies = self.cookies.iter();
            let cookies = cookies.map(|(name, value)| format!("{name}={value}"));
            let cookies: Vec<_> = cookies.collect();
            all.push(("cookie".into(), cookies.join("; ")));
        }
        all
    }

    pub async fn send(&self, method: &str, path: &str, body: impl Into<Bytes>) -> Got {
        let stream = TcpStream::connect(self.server.at).await.expect("connects");
        let stream = TokioIo::new(stream);
        let (mut to, connection) = hyper::client::conn::http1::handshake(stream)
            .await
            .expect("speaks HTTP");
        tokio::spawn(connection);
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in self.all_headers() {
            request = request.header(name, value);
        }
        let request = request.body(Full::new(body.into())).expect("a request");
        let got = to.send_request(request).await.expect("an answer");
        let (parts, body) = got.into_parts();
        let body = body.collect().await.expect("all of it").to_bytes();
        Got {
            status: parts.status,
            headers: parts.headers,
            body,
        }
    }

    pub async fn get(&self, path: &str) -> Got {
        self.send("GET", path, "").await
    }

    pub async fn post(&self, path: &str, body: Value) -> Got {
        self.send("POST", path, body.to_string()).await
    }

    /// Does what a browser does with the cookies it gets.
    pub fn take_cookies(&mut self, got: &Got) {
        for cookie in got.headers.get_all(header::SET_COOKIE) {
            let cookie = cookie.to_str().expect("text");
            let (pair, rest) = cookie.split_once(';').expect("attributes");
            let (name, value) = pair.split_once('=').expect("a value");
            if rest.contains("Max-Age=0;") {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.into(), value.into());
            }
        }
    }
}
