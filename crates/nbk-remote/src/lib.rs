//! The server over HTTP, for the devices of `nbk-sync`.
//!
//! [`Remote`] is the [`Server`] that a [`Device`](nbk_sync::Device) needs. It
//! speaks what `docs/DESIGN.md` describes under "Over HTTP", and nothing more: it
//! does not keep keys or look for addresses. Whoever has an app does that, and
//! brings the client and the runtime along, so there is only one of each.
//! [`sign_in`] gets a key for a program that has no pages to sign in with.

mod contents;
mod sign_in;
mod uploads;

use contents::Arriving;
use nbk_core::op::{Answer, Op, Read, Watch};
use nbk_core::{Bytes, Contents, Error, Event, Request, Result};
use nbk_driver::Value;
use nbk_sync::Server;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, header};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use uploads::Uploads;

pub use sign_in::sign_in;
pub use url::Url;

/// How much of something large is sent in one request. If the connection ends,
/// at most this much has to be sent again.
const PART: usize = 8 << 20;

/// The most of a text that an answer has in it.
const LONGEST_TEXT: u64 = 1 << 20;

/// What a [`Remote`] uses to get to the server.
#[derive(Debug, Clone)]
pub struct How {
    /// The client, with its certificates and open connections. [`client`] makes
    /// one for programs that have none.
    pub http: Client,
    /// Where requests run. Threads that wait for an answer never run them.
    pub runtime: Handle,
    /// A folder that remembers which uploads were begun, so that they go on after
    /// this program was started again. Without one, they start over.
    pub notes: Option<PathBuf>,
}

/// The server at an address, for whoever a key belongs to.
///
/// Every function waits for the answer, so none may be called from inside the
/// runtime. A [`Device`](nbk_sync::Device) has threads for that.
pub struct Remote {
    http: Client,
    runtime: Handle,
    address: Url,
    key: String,
    uploads: Uploads,
}

/// The time zone this computer is in, so that the server knows what "today" is
/// here. Asked for every call, because people travel with it. It is looked up
/// again after some minutes, not every time.
fn zone_here() -> Option<String> {
    let zone = jiff::tz::TimeZone::try_system().ok()?;
    zone.iana_name().map(str::to_owned)
}

/// A client with the settings that suit us, for programs without one: only
/// certificates that browsers trust, and keys that a quantum computer could not
/// guess either.
pub fn client() -> Client {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("this speaks every version of TLS we allow")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(10))
        // Between two pieces of an answer, and not for all of it.
        .read_timeout(Duration::from_secs(60))
        // A server that sends us somewhere else would get our key there.
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("node.black/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("nothing in here depends on the computer")
}

/// Nobody answered, or the connection ended before the answer was here. The
/// request may have been done all the same.
fn gone() -> Error {
    Error::Unavailable {
        what: "the server".into(),
    }
}

fn broken(why: impl std::fmt::Display) -> Error {
    Error::broken(why.to_string())
}

impl Remote {
    /// A server at an address such as `https://files.example.org`, and the key of a
    /// connection there.
    pub fn new(address: Url, key: impl Into<String>, how: How) -> Self {
        Self {
            http: how.http,
            runtime: how.runtime,
            address,
            key: key.into(),
            uploads: Uploads::open(how.notes),
        }
    }

    /// Runs something and waits for it. Not with `block_on`, which would end the
    /// program if somebody called this from a thread of a runtime.
    fn wait<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T>> + Send + 'static,
    ) -> Result<T> {
        let (done, wait) = std::sync::mpsc::sync_channel(1);
        self.runtime.spawn(async move {
            let _ = done.send(work.await);
        });
        // The runtime ended, and the program with it.
        wait.recv().unwrap_or_else(|_| Err(gone()))
    }

    fn ask(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let url = self.address.join(path).map_err(broken)?;
        // Takes whatever comes. If it named a format, the server would turn contents
        // into that one.
        let ask = self.http.request(method, url).bearer_auth(&self.key);
        Ok(match zone_here() {
            Some(zone) => ask.header("nbk-zone", zone),
            None => ask,
        })
    }

    /// Sends a request and reads its answer as JSON.
    fn json(&self, ask: RequestBuilder) -> Result<Value> {
        self.wait(async move { read(ask.send().await.map_err(|_| gone())?).await })
    }

    /// Contents, as text if they are short text.
    fn text(&self, ask: Read) -> Result<Contents> {
        let (mut contents, bytes) = self.open(ask)?;
        if contents.bytes.is_some_and(|size| size <= LONGEST_TEXT) {
            let mut text = Vec::new();
            let mut bytes = std::io::Read::take(bytes, LONGEST_TEXT + 1);
            std::io::Read::read_to_end(&mut bytes, &mut text).map_err(|_| gone())?;
            contents.text = String::from_utf8(text).ok();
        }
        Ok(contents)
    }
}

/// The answer to an operation, or the error that the server gave.
async fn read(answer: Response) -> Result<Value> {
    let status = answer.status();
    let body = answer.bytes().await.map_err(|_| gone())?;
    let said = serde_json::from_slice::<Value>(&body);
    if status.is_success() {
        // Something between us and the server can answer with a page of its own.
        return said.map_err(|_| gone());
    }
    Err(refusal(status, said.unwrap_or_default()))
}

/// What a refusal means. Only what the server said in our words is a no. Whatever
/// else comes, from a proxy or while the server starts, only means to try again.
fn refusal(status: StatusCode, said: Value) -> Error {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return gone();
    }
    match serde_json::from_value(said) {
        Ok(error) => error,
        Err(_) if status == StatusCode::UNAUTHORIZED => Error::SignedOut,
        Err(_) => gone(),
    }
}

/// An input as it goes in an address: text as it is, a list as the same name
/// several times, and everything else as JSON.
fn query(input: &Value, request: Option<&str>) -> String {
    let mut out = url::form_urlencoded::Serializer::new(String::new());
    let mut add = |name: &str, value: &Value| match value {
        Value::Null => {}
        Value::String(text) => {
            out.append_pair(name, text);
        }
        other => {
            out.append_pair(name, &other.to_string());
        }
    };
    for (name, value) in input.as_object().into_iter().flatten() {
        match value {
            Value::Array(all) => all.iter().for_each(|one| add(name, one)),
            one => add(name, one),
        }
    }
    if let Some(request) = request {
        add("request", &request.into());
    }
    out.finish()
}

impl Server for Remote {
    fn run(&self, request: Request) -> Result<Answer> {
        let op = match request.op {
            Op::UploadPart(ask) => return self.part(&ask, None).map(Answer::UploadPart),
            Op::Read(ask) => return self.text(ask).map(Answer::Read),
            op => op,
        };
        let id = op.about().id;
        let mut input = op.input().map_err(broken)?;
        if let (Some(request), Value::Object(input)) = (request.id, &mut input) {
            input.insert("request".into(), request.into());
        }
        let ask = self.ask(Method::POST, &format!("/v1/{id}"))?;
        let ask = ask
            .header(header::CONTENT_TYPE, "application/json")
            .body(input.to_string());
        Answer::from_json(id, self.json(ask)?)
    }

    fn send(&self, request: Request, bytes: Bytes) -> Result<Answer> {
        let op = match request.op {
            Op::UploadPart(ask) => return self.part(&ask, Some(bytes)).map(Answer::UploadPart),
            op => op,
        };
        let id = op.about().id;
        let input = op.input().map_err(broken)?;
        let path = format!("/v1/{id}?{}", query(&input, request.id.as_deref()));
        Answer::from_json(id, self.whole(&path, bytes)?)
    }

    fn open(&self, ask: Read) -> Result<(Contents, Bytes)> {
        let (contents, answer) = self.contents(ask)?;
        let bytes: Bytes = match answer {
            Some(answer) => Box::new(Arriving::new(&self.runtime, answer)),
            None => Box::new(std::io::empty()),
        };
        Ok((contents, bytes))
    }

    /// The server has no way to listen over HTTP yet. A device asks now and then.
    fn watch(&self, _: Watch) -> Result<Box<dyn Iterator<Item = Event> + Send>> {
        Err(Error::unsupported("listening over HTTP"))
    }
}
