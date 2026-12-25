//! Letting a program in through the browser. For an AI this is OAuth, the way MCP
//! asks for it.
//!
//! A program without a key is told where to get one. It sends the person to
//! `/auth/authorize`, and they see a page of ours that says what wants in. If they
//! say yes, the program gets a code that works once and for a minute, and trades
//! it for a key. What it has then is a connection like any other: it is on the
//! page of the account, with its name, and can be cut off there.
//!
//! Our own apps and `nbk` sign somebody in the same way, with `/auth/app`, so that
//! nothing is ever typed into them that opens an account. They get everything the person can do.
//!
//! Anybody can write any name into a request. So the page shows where the answer
//! goes, and the answer only goes where the program said before that it lives.

use crate::arriving::Arriving;
use crate::door::{Door, hex, random_id};
use crate::reply::{Reply, json, ok};
use crate::serve;
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use nbk_core::op::{Connect, SetConnection};
use nbk_core::{
    Admit, Answer, Caller, Connected, Connection, ConnectionKind, Error, Level, Limits, Op, Target,
    Time,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use url::{Host, Url};

/// How long somebody may think about it.
const THINKING: Duration = Duration::from_secs(10 * 60);
/// How long the program has to fetch its key after that.
const FETCHING: Duration = Duration::from_secs(60);
/// How many can wait at once. Then the ones that waited longest go.
const MOST: usize = 1_000;
/// The longest text a program may send for one value.
const LONGEST: usize = 2_000;
/// The most a page about a program may be.
const LARGEST_PAGE: usize = 64 << 10;
/// The start of the ID of a program that registered here. The rest of it is what
/// the program said, so there is nothing to keep.
const REGISTERED: &str = "nbk.";
const PROTECTED: &str = "/.well-known/oauth-protected-resource";

/// What is under way. Only in memory, so after a restart a program asks again.
#[derive(Default)]
pub(crate) struct Connecting(Mutex<Open>);

#[derive(Default)]
struct Open {
    waiting: HashMap<String, Wanted>,
    /// By the hash of the code.
    given: HashMap<String, Given>,
}

/// A program that wants in.
#[derive(Clone)]
struct Wanted {
    what: What,
    back: Url,
    /// What it can prove later that it is still the same program.
    challenge: String,
    state: Option<String>,
    at: Instant,
}

#[derive(Clone)]
enum What {
    Ai {
        client: String,
        /// The address it wants a key for.
        resource: String,
        avatar: Option<String>,
    },
    /// An app of ours, by the name that it gave itself.
    App(String),
}

impl Wanted {
    /// Whether whoever knows this secret is the program that asked.
    fn is_from(&self, verifier: &str) -> bool {
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)) == self.challenge
    }
}

/// A program that was let in, and has not fetched its key yet.
struct Given {
    wanted: Wanted,
    key: String,
    /// The connection, and whoever made it, to take it back if nobody comes.
    connection: Connection,
    caller: Caller,
    at: Instant,
}

impl Given {
    /// Nobody got the key, or the wrong one asked for it. So it lets nobody in.
    async fn take_back(self, door: &Door) {
        let off = SetConnection {
            id: self.connection.id,
            name: None,
            level: None,
            only: None,
            on: Some(false),
        };
        // If this does not work, there is a connection on the list that nobody
        // has a key for.
        let _ = door
            .run(&self.caller, nbk_core::Request::from(Op::from(off)))
            .await;
    }
}

impl Connecting {
    fn hold(&self) -> MutexGuard<'_, Open> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.waiting.retain(|_, one| one.at.elapsed() < THINKING);
        open
    }

    fn wait(&self, wanted: Wanted) -> Result<String, Error> {
        let id = random_id()?;
        let mut open = self.hold();
        if open.waiting.len() >= MOST {
            let first = open.waiting.iter().min_by_key(|(_, one)| one.at);
            if let Some(first) = first.map(|(id, _)| id.clone()) {
                open.waiting.remove(&first);
            }
        }
        open.waiting.insert(id.clone(), wanted);
        Ok(id)
    }

    /// What a code is for. It is gone after that, whatever comes of it.
    fn take(&self, code: &str) -> Option<Given> {
        let given = self.hold().given.remove(&hash(code));
        given.filter(|given| given.at.elapsed() < FETCHING)
    }

    fn find(&self, id: &str) -> Result<Wanted, Error> {
        let found = self.hold().waiting.get(id).cloned();
        // Nobody should wonder what "not found" means here.
        let why = "this request is too old. Start again in the program that wants to connect";
        found.ok_or_else(|| Error::refused(why))
    }
}

/// How this server is reached, without a slash at the end.
pub(crate) fn here(door: &Door, parts: &Parts) -> Result<String, Error> {
    if let Some(address) = door.address() {
        return Ok(address.origin().ascii_serialization());
    }
    let text = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let host = text("host").or_else(|| parts.uri.authority().map(|all| all.as_str()));
    let host = host.ok_or_else(|| Error::bad_input("host", "is missing"))?;
    let safe =
        serve::through_proxy(&parts.extensions) && text("x-forwarded-proto") == Some("https");
    let scheme = if safe { "https" } else { "http" };
    let url = Url::parse(&format!("{scheme}://{host}"));
    let url = url.map_err(|_| Error::bad_input("host", "is no address"))?;
    Ok(url.origin().ascii_serialization())
}

/// The address of an AI's way in.
fn path_of(avatar: Option<&str>) -> String {
    let letters = percent_encoding::NON_ALPHANUMERIC;
    match avatar {
        Some(avatar) => format!(
            "/mcp/{}",
            percent_encoding::utf8_percent_encode(avatar, letters)
        ),
        None => "/mcp".into(),
    }
}

/// What to tell a program that has no key: where it can find out how to get one.
pub(crate) fn how_to_get_in(door: &Door, parts: &Parts, avatar: Option<&str>) -> HeaderValue {
    let here = here(door, parts).unwrap_or_default();
    let how = format!(
        r#"Bearer resource_metadata="{here}{PROTECTED}{}""#,
        path_of(avatar)
    );
    HeaderValue::try_from(how).unwrap_or(HeaderValue::from_static("Bearer"))
}

/// `/.well-known/oauth-protected-resource/mcp/claude`: who gives out keys for an
/// address. It says nothing about whether there is such an avatar.
pub(crate) async fn protected(State(door): State<Arc<Door>>, request: Request) -> Reply {
    let (parts, _) = request.into_parts();
    let here = here(&door, &parts)?;
    let path = parts.uri.path().strip_prefix(PROTECTED).unwrap_or_default();
    let path = if path.is_empty() { "/mcp" } else { path };
    let resource = format!("{here}{path}");
    avatar_of(&here, &resource)?;
    Ok(ok(&json!({
        "resource": resource,
        "resource_name": "node.black",
        "authorization_servers": [here],
        "bearer_methods_supported": ["header"],
    })))
}

/// `/.well-known/oauth-authorization-server`: how to get a key.
pub(crate) async fn about(State(door): State<Arc<Door>>, request: Request) -> Reply {
    let (parts, _) = request.into_parts();
    let here = here(&door, &parts)?;
    Ok(ok(&json!({
        "issuer": here,
        "authorization_endpoint": format!("{here}/auth/authorize"),
        "token_endpoint": format!("{here}/auth/token"),
        "registration_endpoint": format!("{here}/auth/register"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
    })))
}

/// Which avatar an address is for. None for the one of people.
fn avatar_of(here: &str, resource: &str) -> Result<Option<String>, Error> {
    let wrong = || Error::bad_input("resource", format!("must be {here}/mcp, or one like it"));
    let url = Url::parse(resource).map_err(|_| wrong())?;
    let plain = url.query().is_none() && url.fragment().is_none();
    if url.origin().ascii_serialization() != here || !plain {
        return Err(wrong());
    }
    let path = url.path().trim_end_matches('/');
    let rest = path.strip_prefix("/mcp").ok_or_else(wrong)?;
    if rest.is_empty() {
        return Ok(None);
    }
    let name = rest.strip_prefix('/').filter(|name| !name.contains('/'));
    let name = name.ok_or_else(wrong)?;
    let name = percent_encoding::percent_decode_str(name).decode_utf8();
    Ok(Some(name.map_err(|_| wrong())?.into_owned()))
}

/// Named values, each once.
fn values(text: &str) -> Result<BTreeMap<String, String>, Error> {
    let mut out = BTreeMap::new();
    for (name, value) in url::form_urlencoded::parse(text.as_bytes()) {
        if value.len() > LONGEST {
            return Err(Error::bad_input(name, "is too long"));
        }
        if out.insert(name.to_string(), value.into_owned()).is_some() {
            return Err(Error::bad_input(name, "is there twice"));
        }
    }
    Ok(out)
}

/// Whether an answer may go there at all. On the way it is only protected by
/// HTTPS, or by never leaving this computer.
fn may_go_to(back: &Url) -> bool {
    let plain = back.fragment().is_none() && back.username().is_empty();
    let place = match back.scheme() {
        "https" => back.host().is_some(),
        "http" => is_this_computer(back),
        // What a browser would run, open or show, and not hand to a program.
        "about" | "blob" | "data" | "file" | "filesystem" | "ftp" | "javascript" | "mailto"
        | "vbscript" | "view-source" | "ws" | "wss" => false,
        // A program of its own, such as an editor.
        _ => back.host_str().is_some_and(|host| !host.is_empty()),
    };
    plain && place
}

fn is_this_computer(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Whether this is one of the places a program said it lives. On this computer it
/// may take any port, because it cannot know beforehand which one is free.
fn is_one_of(back: &Url, known: &[String]) -> bool {
    known
        .iter()
        .filter_map(|one| Url::parse(one).ok())
        .any(|mut one| {
            if one.scheme() == "http" && is_this_computer(&one) && is_this_computer(back) {
                let _ = one.set_port(back.port());
            }
            one == *back
        })
}

/// `/auth/authorize`: a program sends somebody here who should let it in.
///
/// Nothing is looked up and nothing is sent back from here, because this can be
/// anybody's link. That happens once a person has signed in.
pub(crate) async fn authorize(State(door): State<Arc<Door>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    sent(want(&door, &parts))
}

/// To the page that asks, or to an explanation.
fn sent(asked: Result<String, Error>) -> Response {
    match asked {
        Ok(id) => {
            let to = [(header::LOCATION, format!("/connect?request={id}"))];
            (StatusCode::SEE_OTHER, to).into_response()
        }
        Err(e) => {
            let text = format!("The program that sent you here made a mistake: {e}.");
            let plain = [(header::CONTENT_TYPE, "text/plain; charset=utf-8")];
            (StatusCode::BAD_REQUEST, plain, text).into_response()
        }
    }
}

fn want(door: &Door, parts: &Parts) -> Result<String, Error> {
    let here = here(door, parts)?;
    let mut said = values(parts.uri.query().unwrap_or_default())?;
    let mut need = |name: &str| {
        let value = said.remove(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| Error::bad_input(name, "is missing"))
    };
    let client = need("client_id")?;
    let back = need("redirect_uri")?;
    if need("response_type")? != "code" {
        return Err(Error::bad_input("response_type", "must be code"));
    }
    let challenge = need("code_challenge")?;
    if need("code_challenge_method")? != "S256" || challenge.len() != 43 {
        let why = "must be made with S256";
        return Err(Error::bad_input("code_challenge", why));
    }
    let back = Url::parse(&back).ok().filter(may_go_to);
    let why = "must be an address with https, or one on this computer";
    let back = back.ok_or_else(|| Error::bad_input("redirect_uri", why))?;
    // Programs from before do not say what they want a key for.
    let resource = said.remove("resource");
    let resource = resource.unwrap_or_else(|| format!("{here}/mcp"));
    let what = What::Ai {
        client,
        avatar: avatar_of(&here, &resource)?,
        resource: resource.trim_end_matches('/').to_owned(),
    };
    door.connecting.wait(Wanted {
        what,
        back,
        challenge,
        state: said.remove("state"),
        at: Instant::now(),
    })
}

/// Where our own apps can be called back: by a name that is theirs on a phone or
/// a computer, or on this computer, where `nbk` waits for it.
fn is_an_app_of_ours(back: &Url) -> bool {
    let names = [
        "nbk",
        "nbk-main",
        "nbk-calendar",
        "nbk-notes",
        "nbk-code",
        "nbk-chat",
        "nbk-mail",
        "nbk-tables",
    ];
    let named = names.contains(&back.scheme())
        && back.host_str() == Some("signed-in")
        && matches!(back.path(), "" | "/");
    let here = back.scheme() == "http" && is_this_computer(back) && back.port().is_some();
    (named || here) && back.query().is_none() && may_go_to(back)
}

/// `/auth/app?app=…&back=…&challenge=…&state=…`: an app of ours sends somebody
/// here to sign in.
pub(crate) async fn app(State(door): State<Arc<Door>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    sent(want_app(&door, &parts))
}

fn want_app(door: &Door, parts: &Parts) -> Result<String, Error> {
    let mut said = values(parts.uri.query().unwrap_or_default())?;
    let mut need = |name: &str| {
        let value = said.remove(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| Error::bad_input(name, "is missing"))
    };
    let app = App {
        name: need("app")?,
        redirect_uris: Vec::new(),
    };
    let back = Url::parse(&need("back")?).ok().filter(is_an_app_of_ours);
    let back = back.ok_or_else(|| Error::bad_input("back", "is not an app of node.black"))?;
    let challenge = need("challenge")?;
    if challenge.len() != 43 {
        return Err(Error::bad_input("challenge", "must be made with SHA-256"));
    }
    door.connecting.wait(Wanted {
        what: What::App(app.checked()?.name),
        back,
        challenge,
        state: said.remove("state"),
        at: Instant::now(),
    })
}

/// What a program says about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct App {
    #[serde(rename = "client_name")]
    name: String,
    redirect_uris: Vec<String>,
}

/// The name that a program gives itself, without anything hidden in it.
pub(crate) fn said_name(name: String) -> Result<String, Error> {
    let redirect_uris = Vec::new();
    Ok(App {
        name,
        redirect_uris,
    }
    .checked()?
    .name)
}

impl App {
    /// A name can hold anything. This one stands on a page where somebody decides.
    fn checked(mut self) -> Result<Self, Error> {
        // Letters that nobody sees, or that turn the rest around.
        let hidden = |c: &char| {
            c.is_control()
                || matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
        };
        let name = self.name.chars().filter(|c| !hidden(c));
        self.name = name.take(80).collect::<String>().trim().to_owned();
        if self.name.is_empty() {
            return Err(Error::bad_input("client_name", "is missing"));
        }
        Ok(self)
    }
}

/// `/auth/register`: for programs that have no page about themselves. What they
/// say becomes their ID, so nobody can fill anything up here.
pub(crate) async fn register(request: Request) -> Response {
    let wrong = |why: String| {
        let body = json!({"error": "invalid_client_metadata", "error_description": why});
        json(StatusCode::BAD_REQUEST, &body)
    };
    let body = match Arriving(request.into_body())
        .small(crate::sign_in::LARGEST)
        .await
    {
        Ok(body) => body,
        Err(fail) => return fail.into_response(),
    };
    #[derive(Deserialize)]
    struct Said {
        client_name: Option<String>,
        #[serde(default)]
        redirect_uris: Vec<String>,
    }
    let said: Said = match serde_json::from_slice(&body) {
        Ok(said) => said,
        Err(e) => return wrong(e.to_string()),
    };
    let goes = |uri: &String| Url::parse(uri).is_ok_and(|uri| may_go_to(&uri));
    if said.redirect_uris.is_empty() || !said.redirect_uris.iter().all(goes) {
        let why = "redirect_uris: must be addresses with https, or on this computer";
        return wrong(why.into());
    }
    let app = App {
        name: said.client_name.unwrap_or_else(|| "A program".into()),
        redirect_uris: said.redirect_uris,
    };
    let app = match app.checked() {
        Ok(app) => app,
        Err(e) => return wrong(e.to_string()),
    };
    let text = serde_json::to_vec(&app).unwrap_or_default();
    let id = format!("{REGISTERED}{}", URL_SAFE_NO_PAD.encode(text));
    if id.len() > LONGEST {
        return wrong("this is too much to remember".into());
    }
    let body = json!({
        "client_id": id,
        "client_name": app.name,
        "redirect_uris": app.redirect_uris,
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    json(StatusCode::CREATED, &body)
}

/// Finds out what wants in, and makes sure that the answer goes to it.
async fn name_of(wanted: &Wanted) -> Result<String, Error> {
    let client = match &wanted.what {
        What::Ai { client, .. } => client,
        // Where its answer goes was looked at right away.
        What::App(name) => return Ok(name.clone()),
    };
    let app = match client.strip_prefix(REGISTERED) {
        Some(said) => {
            let said = URL_SAFE_NO_PAD.decode(said).ok();
            let app = said.and_then(|said| serde_json::from_slice::<App>(&said).ok());
            app.ok_or_else(|| Error::bad_input("client_id", "was not given out here"))?
        }
        None => {
            let page = Url::parse(client).ok();
            let why = "must be the address of a page about the program, or registered here";
            let page = page.ok_or_else(|| Error::bad_input("client_id", why))?;
            read_page(client, &fetch(&page).await?)?
        }
    };
    if !is_one_of(&wanted.back, &app.redirect_uris) {
        let why = "this program did not say that it lives where the answer would go";
        return Err(Error::refused(why));
    }
    Ok(app.checked()?.name)
}

/// A program's page about itself, which has to be about itself.
fn read_page(address: &str, page: &[u8]) -> Result<App, Error> {
    let wrong = |why: &str| Error::refused(format!("the page about this program {why}"));
    let said: Value = serde_json::from_slice(page).map_err(|_| wrong("cannot be read"))?;
    if said.get("client_id").and_then(Value::as_str) != Some(address) {
        return Err(wrong("is about another one"));
    }
    serde_json::from_value(said).map_err(|_| wrong("does not say its name and where it lives"))
}

/// Fetches a page about a program. The address comes from a stranger, so it must
/// not lead into the network that this server is in.
async fn fetch(page: &Url) -> Result<Vec<u8>, Error> {
    let unavailable = || Error::Unavailable {
        what: "the page about this program".into(),
    };
    let named = match page.host() {
        Some(Host::Domain(name)) => Some(name.to_owned()),
        _ => None,
    };
    let plain = page.username().is_empty() && page.password().is_none();
    let (Some(name), true, true) = (named, page.scheme() == "https" && plain, page.path() != "/")
    else {
        let why = "must be an address with https, a name and a path";
        return Err(Error::bad_input("client_id", why));
    };
    let port = page.port_or_known_default().unwrap_or(443);
    let all = async {
        let found = tokio::net::lookup_host((name.as_str(), port)).await.ok()?;
        let found: Vec<SocketAddr> = found.filter(|one| is_public(one.ip())).collect();
        if found.is_empty() {
            return None;
        }
        // The addresses that were looked at, and no others.
        let client = client().resolve_to_addrs(&name, &found).build().ok()?;
        let mut got = client.get(page.clone()).send().await.ok()?;
        if got.status() != StatusCode::OK {
            return None;
        }
        let mut out = Vec::new();
        while let Some(piece) = got.chunk().await.ok()? {
            if out.len() + piece.len() > LARGEST_PAGE {
                return None;
            }
            out.extend_from_slice(&piece);
        }
        Some(out)
    };
    let done = tokio::time::timeout(Duration::from_secs(10), all).await;
    done.ok().flatten().ok_or_else(unavailable)
}

/// Goes straight there, and nowhere else from there.
fn client() -> reqwest::ClientBuilder {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("this speaks every version of TLS we allow")
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
}

/// Whether an address is on the internet, and not on this computer or in the
/// network around it.
fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            let special = ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_documentation()
                || a == 0
                || a >= 240
                || (a, b & 0xc0) == (100, 64)
                || (a, b, c) == (192, 0, 0)
                || (a, b & 0xfe) == (198, 18);
            !special
        }
        // What is out there starts with 2 or 3. Some of it is another way to
        // write an address of the old kind, or not for use.
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            let odd = a == 0x2002 || (a == 0x2001 && (b < 0x200 || b == 0xdb8)) || a == 0x3fff;
            a & 0xe000 == 0x2000 && !odd
        }
    }
}

/// What somebody is asked, for the page that asks them.
pub(crate) async fn question(door: &Door, id: &str) -> Reply {
    let wanted = door.connecting.find(id)?;
    let app = name_of(&wanted).await?;
    let own = wanted.back.scheme() != "https" || is_this_computer(&wanted.back);
    let (kind, avatar) = match &wanted.what {
        What::Ai { avatar, .. } => (ConnectionKind::Ai, avatar.as_deref()),
        What::App(_) => (ConnectionKind::Device, None),
    };
    Ok(ok(&json!({
        "kind": kind,
        "app": app,
        "avatar": avatar,
        // The one thing here that nobody can make up. Null for a program on the
        // computer they are at.
        "goes_to": if own { None } else { wanted.back.host_str() },
    })))
}

/// What somebody picked for it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Picked {
    pub(crate) id: String,
    pub(crate) yes: bool,
    name: Option<String>,
    level: Option<Level>,
    only: Option<Vec<Target>>,
    until: Option<Time>,
}

/// Answers a program, and says where the browser goes with that. `caller` showed a
/// moment ago who they are, if they say yes.
pub(crate) async fn decide(door: &Arc<Door>, parts: &Parts, caller: &Caller, it: Picked) -> Reply {
    let wanted = door.connecting.find(&it.id)?;
    let app = name_of(&wanted).await?;
    let mut go = wanted.back.clone();
    let answer = if it.yes {
        // Taken off the list first, so that two clicks do not make two of them.
        if door.connecting.hold().waiting.remove(&it.id).is_none() {
            return Err(Error::refused("this was answered already").into());
        }
        let id = it.id.clone();
        let made = match connect(door, caller, &wanted, app, it).await {
            Ok(made) => made,
            Err(e) => {
                // They can pick something else.
                door.connecting.hold().waiting.insert(id, wanted);
                return Err(e.into());
            }
        };
        let code = random_id()?;
        let given = Given {
            wanted: wanted.clone(),
            key: made.key,
            connection: made.connection,
            caller: caller.clone(),
            at: Instant::now(),
        };
        let kept = hash(&code);
        door.connecting.hold().given.insert(kept.clone(), given);
        let door = door.clone();
        tokio::spawn(async move {
            tokio::time::sleep(FETCHING).await;
            let left = door.connecting.hold().given.remove(&kept);
            if let Some(left) = left {
                left.take_back(&door).await;
            }
        });
        ("code", code)
    } else {
        door.connecting.hold().waiting.remove(&it.id);
        ("error", "access_denied".to_owned())
    };
    {
        let mut query = go.query_pairs_mut();
        query.append_pair(answer.0, &answer.1);
        if let Some(state) = &wanted.state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", &here(door, parts)?);
    }
    Ok(ok(&json!({ "go": go.as_str() })))
}

/// Makes the connection that somebody said yes to.
async fn connect(
    door: &Door,
    caller: &Caller,
    wanted: &Wanted,
    app: String,
    it: Picked,
) -> Result<Connected, Error> {
    let avatar = match &wanted.what {
        What::Ai { avatar, .. } => avatar.clone(),
        What::App(_) => {
            let new = Admit {
                name: app,
                kind: ConnectionKind::Device,
                limits: Limits::NONE,
                until: None,
            };
            let (connection, key) = door.accounts.admit(&caller.user, new).await?;
            return Ok(Connected { connection, key });
        }
    };
    let connect = Connect {
        user: avatar,
        name: it.name.unwrap_or(app),
        kind: ConnectionKind::Ai,
        level: it.level.unwrap_or(Level::Read),
        only: it.only,
        until: it.until,
    };
    let done = door.run(caller, nbk_core::Request::from(Op::from(connect)));
    match done.await? {
        Answer::Connect(made) => Ok(made),
        _ => Err(Error::broken("connecting got another answer")),
    }
}

fn hash(text: &str) -> String {
    hex(&Sha256::digest(text))
}

/// `/auth/token`: a program trades its code for a key. It has to show that it is
/// the one that asked, and a code is gone after the first try.
pub(crate) async fn token(State(door): State<Arc<Door>>, request: Request) -> Response {
    let no = |error: &str, why: &str| {
        let body = json!({"error": error, "error_description": why});
        json(StatusCode::BAD_REQUEST, &body)
    };
    let body = match Arriving(request.into_body())
        .small(crate::sign_in::LARGEST)
        .await
    {
        Ok(body) => body,
        Err(fail) => return fail.into_response(),
    };
    let said = match std::str::from_utf8(&body).map(values) {
        Ok(Ok(said)) => said,
        Ok(Err(e)) => return no("invalid_request", &e.to_string()),
        Err(_) => return no("invalid_request", "this is no form"),
    };
    let value = |name: &str| said.get(name).map(String::as_str);
    if value("grant_type") != Some("authorization_code") {
        return no("unsupported_grant_type", "use authorization_code");
    }
    let (Some(code), Some(verifier)) = (value("code"), value("code_verifier")) else {
        return no("invalid_request", "code and code_verifier have to be there");
    };
    let Some(given) = door.connecting.take(code) else {
        return no("invalid_grant", "this code was used, or is too old");
    };
    let right = match &given.wanted.what {
        What::Ai {
            client, resource, ..
        } => {
            // What does not have to be there has to be right if it is.
            let back = value("redirect_uri").map(|said| Url::parse(said).ok());
            let for_that = value("resource").map(|said| said.trim_end_matches('/'));
            given.wanted.is_from(verifier)
                && value("client_id") == Some(client)
                && back.is_none_or(|back| back.as_ref() == Some(&given.wanted.back))
                && for_that.is_none_or(|said| same_address(said, resource))
        }
        // An app has a way of its own.
        What::App(_) => false,
    };
    if !right {
        // Somebody else has the code, or the program is broken. Nobody gets a key.
        given.take_back(&door).await;
        return no("invalid_grant", "this is not the program that asked");
    }
    ok(&json!({ "access_token": given.key, "token_type": "Bearer" }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppKey {
    code: String,
    verifier: String,
}

/// `/auth/app_key`: the same for an app of ours, which gets what it would after
/// signing in by itself.
pub(crate) async fn app_key(State(door): State<Arc<Door>>, request: Request) -> Reply {
    let body = Arriving(request.into_body())
        .small(crate::sign_in::LARGEST)
        .await?;
    let it: AppKey =
        serde_json::from_slice(&body).map_err(|e| Error::bad_input("body", e.to_string()))?;
    let given = door.connecting.take(&it.code);
    let given = given.ok_or_else(|| Error::refused("this code was used, or is too old"))?;
    let app = matches!(given.wanted.what, What::App(_));
    if !app || !given.wanted.is_from(&it.verifier) {
        given.take_back(&door).await;
        return Err(Error::refused("this is not the program that asked").into());
    }
    let user = door.accounts.account(given.caller.user.as_str()).await?;
    let out = json!({ "user": user, "connection": given.connection, "key": given.key });
    Ok(ok(&out))
}

fn same_address(one: &str, other: &str) -> bool {
    let parsed = [one, other].map(|text| Url::parse(text).ok());
    parsed[0].is_some() && parsed[0] == parsed[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    #[test]
    fn only_the_internet_is_outside() {
        for inside in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "192.0.0.8",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "ff02::1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2002:a00:1::",
            "2001:db8::1",
            "2001::1",
        ] {
            assert!(!is_public(inside.parse().unwrap()), "{inside}");
        }
        for outside in [
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
        ] {
            assert!(is_public(outside.parse().unwrap()), "{outside}");
        }
    }

    #[test]
    fn a_page_about_a_program_is_about_that_program() {
        let at = "https://ai.example/app.json";
        let page = |id: &str| {
            let page = json!({"client_id": id, "client_name": "AI", "redirect_uris": ["https://ai.example/back"], "logo_uri": "x"});
            serde_json::to_vec(&page).unwrap()
        };
        let app = read_page(at, &page(at)).unwrap();
        assert_eq!(app.name, "AI");
        assert!(read_page(at, &page("https://bank.example/app.json")).is_err());
        assert!(read_page(at, b"<html>").is_err());
        assert!(read_page(at, br#"{"client_id": "https://ai.example/app.json"}"#).is_err());
    }

    #[tokio::test]
    async fn no_page_is_fetched_from_our_own_network() {
        for page in [
            "http://ai.example/app.json",
            "https://127.0.0.1/app.json",
            "https://[::1]/app.json",
            "https://localhost/app.json",
            "https://me:secret@ai.example/app.json",
            "https://ai.example/",
        ] {
            assert!(fetch(&url(page)).await.is_err(), "{page}");
        }
    }

    #[test]
    fn a_name_that_hides_something_is_cleaned() {
        let app = |name: &str| App {
            name: name.into(),
            redirect_uris: Vec::new(),
        };
        assert_eq!(
            app(" Claude\n\u{7}\u{202e} ").checked().unwrap().name,
            "Claude"
        );
        assert!(app("\n").checked().is_err());
        assert_eq!(app(&"x".repeat(500)).checked().unwrap().name.len(), 80);
    }
}
