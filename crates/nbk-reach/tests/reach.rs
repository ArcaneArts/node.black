//! Against servers on this computer that play the internet, a private network,
//! and somebody who means harm.

use async_trait::async_trait;
use nbk_driver::{Ask, Body, Error, Server, Tls, Wire, secret};
use nbk_reach::{Allowed, How, Limits, Names, Nothing, Place, Reach, Roots, Secrets};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

/// What names lead to. The last answer of a list stays.
#[derive(Default)]
struct Town {
    names: Mutex<HashMap<String, Vec<String>>>,
    asked: Mutex<Vec<String>>,
    /// Where a public address and its port really are.
    doors: Mutex<HashMap<SocketAddr, SocketAddr>>,
}

#[async_trait]
impl Names for Town {
    async fn find(&self, host: &str, _port: u16) -> io::Result<Vec<IpAddr>> {
        self.asked.lock().unwrap().push(host.to_owned());
        let mut names = self.names.lock().unwrap();
        let known = names.get_mut(host).ok_or(io::ErrorKind::NotFound)?;
        let now = if known.len() > 1 {
            known.remove(0)
        } else {
            known[0].clone()
        };
        Ok(now.split(' ').map(|ip| ip.parse().unwrap()).collect())
    }
    fn door(&self, at: SocketAddr) -> SocketAddr {
        // Whatever was not set up here must not reach the real internet.
        let doors = self.doors.lock().unwrap();
        let nowhere = SocketAddr::from(([127, 0, 0, 1], 1));
        match doors.get(&at) {
            Some(door) => *door,
            None if at.ip().is_loopback() => at,
            None => nowhere,
        }
    }
}

impl Town {
    fn leads(&self, name: &str, to: &[&str]) {
        let mut names = self.names.lock().unwrap();
        let to = to.iter().map(|ip| (*ip).to_owned());
        names.insert(name.into(), to.collect());
    }
    /// A public address for each name.
    fn address(name: &str) -> String {
        let sum = |sum: u8, b: u8| sum.wrapping_mul(31).wrapping_add(b);
        format!("93.184.216.{}", name.bytes().fold(0, sum))
    }
    /// Puts a server at a public address.
    fn public(&self, name: &str, port: u16, real: u16) {
        let ip = Self::address(name);
        self.leads(name, &[&ip]);
        let at = SocketAddr::new(ip.parse().unwrap(), port);
        let real = SocketAddr::from(([127, 0, 0, 1], real));
        self.doors.lock().unwrap().insert(at, real);
    }
}

/// Somebody who gives out certificates.
struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: CertificateDer<'static>,
}

impl Authority {
    fn new(name: &str) -> Self {
        let mut params = CertificateParams::new(vec![]).unwrap();
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().unwrap();
        let root = params.self_signed(&key).unwrap().der().clone();
        let issuer = Issuer::new(params, key);
        Self { issuer, root }
    }
    fn server(&self, name: &str, ended: bool) -> TlsAcceptor {
        let mut params = CertificateParams::new(vec![name.to_owned()]).unwrap();
        if ended {
            params.not_before = rcgen::date_time_ymd(2020, 1, 1);
            params.not_after = rcgen::date_time_ymd(2021, 1, 1);
        }
        let key = KeyPair::generate().unwrap();
        let cert = params.signed_by(&key, &self.issuer).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                PrivateKeyDer::try_from(key.serialize_der()).unwrap(),
            );
        TlsAcceptor::from(Arc::new(config.unwrap()))
    }
}

struct Stage {
    town: Arc<Town>,
    authority: Authority,
    reach: Reach,
}

impl Stage {
    fn new() -> Self {
        let town = Arc::new(Town::default());
        let authority = Authority::new("Everybody's authority");
        let limits = Limits {
            connect: Duration::from_secs(5),
            answer: Duration::from_secs(5),
            silence: Duration::from_millis(1500),
            whole: Duration::from_millis(3000),
        };
        let reach = Reach::new()
            .names(town.clone())
            .roots(Roots::These(vec![authority.root.clone()]))
            .limits(limits);
        Self {
            town,
            authority,
            reach,
        }
    }

    /// A web server that answers each request with what this says. Returns its
    /// real port and everything it was asked.
    async fn web(&self, tls: Option<TlsAcceptor>, answer: Answers) -> (u16, Heard) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Heard::default();
        let all = heard.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (tls, all) = (tls.clone(), all.clone());
                tokio::spawn(async move {
                    match tls {
                        None => serve(stream, answer, all).await,
                        Some(tls) => {
                            if let Ok(stream) = tls.accept(stream).await {
                                serve(stream, answer, all).await;
                            }
                        }
                    }
                });
            }
        });
        (port, heard)
    }

    /// The same at a public address, with TLS on 443.
    async fn site(&self, name: &str, answer: Answers) -> Heard {
        let tls = self.authority.server(name, false);
        let (real, heard) = self.web(Some(tls), answer).await;
        self.town.public(name, 443, real);
        heard
    }

    async fn public(&self, address: &str, most: u64) -> nbk_driver::Result<(u16, String)> {
        let answer = self.reach.fetch_public(get(address), most).await?;
        let mut text = String::new();
        let mut from = answer.body.from;
        let read = from.read_to_string(&mut text).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        Ok((answer.status, text))
    }
}

type Answers = fn(&str) -> String;
type Heard = Arc<Mutex<Vec<String>>>;

async fn serve(mut stream: impl AsyncRead + AsyncWrite + Unpin, answer: Answers, all: Heard) {
    let mut asked = Vec::new();
    let mut some = [0; 4096];
    loop {
        let n = stream.read(&mut some).await.unwrap_or(0);
        asked.extend(&some[..n]);
        let text = String::from_utf8_lossy(&asked).into_owned();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            if n == 0 {
                return;
            }
            continue;
        };
        let length = head.to_lowercase();
        let length = length.split("content-length: ").nth(1);
        let length = length.and_then(|l| l.lines().next()?.parse::<usize>().ok());
        if n == 0 || body.len() >= length.unwrap_or(0) {
            all.lock().unwrap().push(text.clone());
            let answer = answer(&text);
            if let Some(answer) = answer.strip_prefix("SLOW ") {
                for piece in answer.as_bytes().chunks(8) {
                    let _ = stream.write_all(piece).await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                return;
            }
            let _ = stream.write_all(answer.as_bytes()).await;
            let _ = stream.shutdown().await;
            return;
        }
    }
}

fn get(address: &str) -> Ask {
    Ask {
        method: "GET".into(),
        path: address.into(),
        query: String::new(),
        headers: vec![],
        body: Body::empty(),
    }
}

fn ok(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-One: 1\r\n\r\n{body}",
        body.len()
    )
}

fn to(place: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {place}\r\nContent-Length: 0\r\n\r\n")
}

/// One secret, for one server.
struct One {
    real: &'static str,
    host: &'static str,
}

const REAL: &str = "pa/ss w#rd?1";

impl One {
    fn fake() -> String {
        secret::stand_in("password", "s4lt")
    }
    fn of(host: &'static str) -> Arc<dyn Secrets> {
        Arc::new(Self { real: REAL, host })
    }
}

impl Secrets for One {
    fn fill(&self, bytes: &[u8], to: Place<'_>, how: How) -> io::Result<Option<Vec<u8>>> {
        let real = match how {
            How::Plain => self.real.to_owned(),
            How::Address => self
                .real
                .bytes()
                .map(|b| match b {
                    b if b.is_ascii_alphanumeric() => (b as char).to_string(),
                    b => format!("%{b:02X}"),
                })
                .collect(),
        };
        let filled = secret::reveal(bytes, &Self::fake(), &real);
        match filled {
            Some(_) if to.host != self.host || !to.safe => {
                Err(io::Error::other(format!("not for {}", to.host)))
            }
            filled => Ok(filled),
        }
    }
    fn address(&self, text: &str) -> Option<String> {
        let rest = text.strip_prefix(&Self::fake())?;
        self.real
            .starts_with("http")
            .then(|| self.real.to_owned() + rest)
    }
    fn hide(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        secret::reveal(bytes, self.real, "(hidden)")
    }
}

fn nobody() -> Arc<dyn Secrets> {
    Arc::new(Nothing)
}

fn why(e: Error) -> String {
    e.to_string()
}

#[tokio::test]
async fn a_stranger_cannot_lead_us_into_a_private_network() {
    let stage = Stage::new();
    let (port, heard) = stage.web(None, |_| ok("secret things")).await;
    for name in ["home.test", "sly.test"] {
        stage.town.leads(name, &["127.0.0.1"]);
    }
    stage.town.leads("cloud.test", &["169.254.169.254"]);
    stage.town.leads("six.test", &["::1 ::ffff:127.0.0.1"]);
    let hosts = [
        "127.0.0.1",
        "127.1",
        "2130706433",
        "0x7f.0.0.1",
        "0177.0.0.1",
        "0.0.0.0",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "[::ffff:7f00:1]",
        "home.test",
        "HOME.test.",
        "cloud.test",
        "six.test",
        "10.0.0.1",
        "user:pass@127.0.0.1",
        "1.1.1.1@127.0.0.1",
    ];
    for host in hosts {
        let got = stage.public(&format!("http://{host}:{port}/"), 100).await;
        let why = why(got.unwrap_err());
        assert!(why.contains("private network"), "{host}: {why}");
        assert!(!why.contains("pass"), "{why}");
    }
    for address in [
        "file:///etc/passwd",
        "ftp://home.test/",
        "gopher://home.test/",
        "/etc/passwd",
        "",
        "http://",
        "data:text/plain,x",
    ] {
        assert!(stage.public(address, 100).await.is_err(), "{address}");
    }
    assert_eq!(heard.lock().unwrap().len(), 0, "nobody was asked");
}

#[tokio::test]
async fn a_redirect_is_checked_like_the_first_address() {
    let stage = Stage::new();
    let (port, heard) = stage.web(None, |_| ok("secret things")).await;
    // It is found once at a public address, and then on this computer.
    static PORT: Mutex<u16> = Mutex::new(0);
    *PORT.lock().unwrap() = port;
    let sly = |asked: &str| -> String {
        let port = *PORT.lock().unwrap();
        let path = asked.split(' ').nth(1).unwrap();
        match path {
            "/a" => to(&format!("http://127.0.0.1:{port}/")),
            "/b" => to(&format!("http://sly.test:{port}/")),
            "/c" => to("/c"),
            "/d" => to("/e?x=1#y"),
            "/f" => to("file:///etc/passwd"),
            _ => ok(path),
        }
    };
    stage.site("shop.test", sly).await;
    stage.town.leads("sly.test", &["127.0.0.1"]);
    for path in ["a", "b"] {
        let got = stage
            .public(&format!("https://shop.test/{path}"), 100)
            .await;
        let why = why(got.unwrap_err());
        assert!(why.contains("private network"), "{why}");
    }
    let got = stage.public("https://shop.test/c", 100).await;
    assert!(why(got.unwrap_err()).contains("circles"));
    let got = stage.public("https://shop.test/d", 100).await.unwrap();
    assert_eq!(got, (200, "/e?x=1".into()));
    assert!(stage.public("https://shop.test/f", 100).await.is_err());

    // The same name is somewhere else the second time.
    let shop = Town::address("shop.test");
    stage.town.leads("shop.test", &[&shop, "127.0.0.1"]);
    let got = stage.public("https://shop.test/d", 100).await;
    assert!(why(got.unwrap_err()).contains("private network"));
    assert_eq!(heard.lock().unwrap().len(), 0, "nobody was asked");
}

#[tokio::test]
async fn a_name_is_looked_up_once_and_only_good_addresses_count() {
    let stage = Stage::new();
    stage.site("shop.test", |_| ok("a picture")).await;
    // Whoever checks one answer and connects by name again gets the second.
    let all = format!("10.0.0.7 {} 127.0.0.1", Town::address("shop.test"));
    stage.town.leads("shop.test", &[&all, "127.0.0.1"]);
    let got = stage.public("https://shop.test/", 100).await.unwrap();
    assert_eq!(got, (200, "a picture".into()));
    assert_eq!(*stage.town.asked.lock().unwrap(), ["shop.test"]);
}

#[tokio::test]
async fn what_a_stranger_sends_has_an_end() {
    let stage = Stage::new();
    let answers = |asked: &str| match asked.split(' ').nth(1).unwrap() {
        "/large" => ok(&"x".repeat(5000)),
        "/endless" => format!("HTTP/1.1 200 OK\r\n\r\n{}", "x".repeat(200_000)),
        "/slow" => format!("SLOW {}", ok(&"x".repeat(100))),
        "/headers" => format!("HTTP/1.1 200 OK\r\nX-A: {}\r\n\r\n", "x".repeat(1 << 20)),
        "/half" => "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nonly this".into(),
        "/nonsense" => "hello there".into(),
        _ => ok("fits"),
    };
    stage.site("shop.test", answers).await;
    let fetch = async |path: &str| {
        stage
            .public(&format!("https://shop.test{path}"), 4096)
            .await
    };
    assert_eq!(fetch("/").await.unwrap().1, "fits");
    let start = std::time::Instant::now();
    for path in [
        "/large",
        "/endless",
        "/slow",
        "/headers",
        "/half",
        "/nonsense",
    ] {
        assert!(fetch(path).await.is_err(), "{path}");
    }
    assert!(start.elapsed() < Duration::from_secs(20), "{start:?}");
    // One that says nothing at all.
    let quiet = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = quiet.local_addr().unwrap().port();
    stage.town.public("quiet.test", 80, port);
    let start = std::time::Instant::now();
    let got = stage.public("http://quiet.test/", 100).await;
    assert_eq!(why(got.unwrap_err()), "quiet.test is not answering");
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_private_server_has_to_be_allowed() {
    let stage = Stage::new();
    let (port, heard) = stage.web(None, |_| ok("at home")).await;
    stage.town.leads("nas.home.arpa", &["127.0.0.1"]);
    let address = format!("http://nas.home.arpa:{port}/x");
    let none = Allowed::default();
    let refused = stage.reach.fetch(get(&address), &none, nobody()).await;
    assert_eq!(
        why(refused.unwrap_err()),
        "host: nas.home.arpa is in a private network. An Admin of the organization has to allow it first, under Settings"
    );
    let near = Allowed::new([format!("127.0.0.1:{}", port ^ 1)]).unwrap();
    assert!(
        stage
            .reach
            .fetch(get(&address), &near, nobody())
            .await
            .is_err()
    );
    assert_eq!(heard.lock().unwrap().len(), 0);
    for list in ["nas.home.arpa".to_owned(), format!("127.0.0.1:{port}")] {
        let allowed = Allowed::new([list]).unwrap();
        let answer = stage.reach.fetch(get(&address), &allowed, nobody()).await;
        assert_eq!(answer.unwrap().status, 200);
    }

    // Being allowed is for whoever chose the address, and not for a server on
    // the internet that sends us there.
    static PORT: Mutex<u16> = Mutex::new(0);
    *PORT.lock().unwrap() = port;
    let sly = |_: &str| to(&format!("http://nas.home.arpa:{}/", *PORT.lock().unwrap()));
    stage.site("shop.test", sly).await;
    let allowed = Allowed::new(["nas.home.arpa"]).unwrap();
    let before = heard.lock().unwrap().len();
    let sent = stage
        .reach
        .fetch(get("https://shop.test/"), &allowed, nobody());
    let why = why(sent.await.unwrap_err());
    assert!(why.contains("into a private network"), "{why}");
    assert_eq!(heard.lock().unwrap().len(), before);
}

#[tokio::test]
async fn secrets_go_to_their_server_and_nowhere_else() {
    let stage = Stage::new();
    let api = |asked: &str| match asked.split(' ').nth(1).unwrap() {
        "/away" => to("https://other.test/there"),
        "/near" => to("/here"),
        path if path.starts_with("/no") => {
            format!("HTTP/1.1 403 No\r\nX-Asked: {REAL}\r\n\r\nYou said {REAL} to us")
        }
        _ => ok("yes"),
    };
    let heard = stage.site("api.test", api).await;
    let other = stage.site("other.test", |_| ok("thanks")).await;
    let none = Allowed::default();
    let fake = One::fake();
    let ask = |path: &str, headers: &[(&str, String)]| {
        let mut ask = get(&format!("https://api.test{path}"));
        let own = |(name, value): &(&str, String)| ((*name).to_owned(), value.clone());
        ask.headers = headers.iter().map(own).collect();
        ask
    };
    let fetch = async |ask: Ask| stage.reach.fetch(ask, &none, One::of("api.test")).await;

    // In the address, in a header and in the body.
    let mut all = ask(&format!("/x/{fake}?k={fake}"), &[("x-key", fake.clone())]);
    all.method = "post".into();
    all.body = Body::of(format!("key={fake}"));
    assert_eq!(fetch(all).await.unwrap().status, 200);
    let got = heard.lock().unwrap().pop().unwrap();
    let encoded = "pa%2Fss%20w%23rd%3F1";
    assert!(got.starts_with(&format!("POST /x/{encoded}?k={encoded} HTTP/1.1\r\n")));
    assert!(got.contains(&format!("x-key: {REAL}\r\n")), "{got}");
    assert!(got.ends_with(&format!("key={REAL}")), "{got}");
    assert!(!got.contains("nbk-secret"));

    // It stays at home when we are sent on.
    let keys = [
        ("authorization", "Bearer x".to_owned()),
        ("x-key", fake.clone()),
        ("accept", "text/plain".to_owned()),
    ];
    assert_eq!(fetch(ask("/away", &keys)).await.unwrap().status, 200);
    let got = other.lock().unwrap().pop().unwrap().to_lowercase();
    assert!(got.contains("accept: text/plain"));
    assert!(
        !got.contains("x-key") && !got.contains("authorization"),
        "{got}"
    );
    fetch(ask("/near", &keys)).await.unwrap();
    let got = heard.lock().unwrap().pop().unwrap();
    assert!(got.starts_with("GET /here") && got.contains(REAL), "{got}");

    // What a server repeats is hidden.
    let mut answer = fetch(ask("/no", &keys)).await.unwrap();
    assert!(!answer.header("x-asked").unwrap().contains(REAL));
    let mut text = String::new();
    answer.body.from.read_to_string(&mut text).await.unwrap();
    assert_eq!(text, "You said (hidden) to us");

    // To another server, or where everybody can read along, it does not go.
    let mut wrong = ask("/", &keys);
    wrong.path = "https://other.test/".into();
    let e = why(fetch(wrong).await.unwrap_err());
    assert!(!e.contains(REAL), "{e}");
    let (real, open) = stage.web(None, |_| ok("open")).await;
    stage.town.public("api.test", 80, real);
    let mut wrong = ask("/", &keys);
    wrong.path = "http://api.test/".into();
    assert!(fetch(wrong).await.is_err());
    assert_eq!(open.lock().unwrap().len() + other.lock().unwrap().len(), 0);
    // For a stranger's address there are none.
    let mut stranger = ask("/x", &[("x-key", fake.clone())]);
    stranger.path = "https://other.test/".into();
    stage.reach.fetch_public(stranger, 100).await.unwrap();
    assert!(other.lock().unwrap().pop().unwrap().contains(&fake));
}

#[tokio::test]
async fn an_address_that_is_secret_leads_where_it_says() {
    let stage = Stage::new();
    let heard = stage.site("cal.test", |asked| match asked.contains("/private-") {
        true if asked.contains("gone") => to("https://nowhere.test/"),
        true => ok("BEGIN:VCALENDAR"),
        false => ok("?"),
    });
    let heard = heard.await;
    let secret = |real| -> Arc<dyn Secrets> { Arc::new(One { real, host: "" }) };
    let none = Allowed::default();
    let ask = || get(&One::fake());
    let real = "https://sam:s%40m@cal.test/private-1/basic.ics?x=1";
    let got = stage.reach.fetch(ask(), &none, secret(real)).await.unwrap();
    assert_eq!(got.status, 200);
    let got = heard.lock().unwrap().pop().unwrap();
    assert!(
        got.starts_with("GET /private-1/basic.ics?x=1 HTTP/1.1\r\n"),
        "{got}"
    );
    // sam:s@m
    assert!(got.contains("authorization: Basic c2FtOnNAbQ=="), "{got}");
    // Not in the open, and no error says what the address is.
    let (open, heard_open) = stage.web(None, |_| ok("BEGIN:VCALENDAR")).await;
    stage.town.public("cal.test", 80, open);
    for real in [
        "http://cal.test/private-1",
        "https://nowhere.test/private-1",
        "https://cal.test/private-gone",
        "https://10.0.0.1/private-1",
        "http//private-1",
    ] {
        let e = stage.reach.fetch(ask(), &none, secret(real)).await;
        let e = why(e.unwrap_err());
        let tells = ["cal.test", "nowhere", "private-", "10.0"];
        assert!(!tells.iter().any(|t| e.contains(t)), "{real}: {e}");
    }
    assert_eq!(heard_open.lock().unwrap().len(), 0);
}

/// Talks a little like a mail server, and repeats whatever it hears.
async fn mail_server(stage: &Stage, tls: Option<TlsAcceptor>, later: Option<TlsAcceptor>) -> u16 {
    let _ = stage;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (tls, later) = (tls.clone(), later.clone());
            tokio::spawn(async move {
                if let Some(tls) = tls {
                    if let Ok(stream) = tls.accept(stream).await {
                        repeat(stream).await;
                    }
                    return;
                }
                let stream = repeat(stream).await;
                if let (Some(stream), Some(later)) = (stream, later)
                    && let Ok(stream) = later.accept(stream).await
                {
                    repeat(stream).await;
                }
            });
        }
    });
    port
}

/// Says every line again, in pieces, until it hears STARTTLS.
async fn repeat<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S) -> Option<S> {
    stream.write_all(b"* hello\r\n").await.ok()?;
    let mut line = Vec::new();
    loop {
        let byte = stream.read_u8().await.ok()?;
        line.push(byte);
        if byte != b'\n' {
            continue;
        }
        if line == b"STARTTLS\r\n" {
            stream.write_all(b"* go\r\n").await.ok()?;
            return Some(stream);
        }
        let said = [b"heard ", &line[..]].concat();
        for piece in said.chunks(7) {
            stream.write_all(piece).await.ok()?;
            stream.flush().await.ok()?;
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
        line.clear();
    }
}

async fn line(wire: &mut Box<dyn Wire>) -> String {
    let mut out = Vec::new();
    while out.last() != Some(&b'\n') {
        let mut one = [0; 5];
        let n = wire.read(&mut one).await.unwrap();
        assert!(n > 0, "{out:?}");
        out.extend(&one[..n]);
    }
    String::from_utf8(out).unwrap()
}

fn server(host: &str, port: u16, tls: Tls) -> Server {
    Server {
        host: host.into(),
        port,
        tls,
    }
}

#[tokio::test]
async fn a_wire_is_protected_from_the_start_or_later() {
    let stage = Stage::new();
    let tls = stage.authority.server("mail.test", false);
    let always = mail_server(&stage, Some(tls.clone()), None).await;
    let later = mail_server(&stage, None, Some(tls)).await;
    stage.town.public("mail.test", 993, always);
    stage.town.public("mail.test", 143, later);
    let none = Allowed::default();
    let open = async |port, tls| {
        let to = server("mail.test", port, tls);
        stage.reach.connect(&to, &none, One::of("mail.test")).await
    };
    let fake = One::fake();
    let mut wire = open(993, Tls::Always).await.unwrap();
    assert_eq!(line(&mut wire).await, "* hello\r\n");
    let said = format!("LOGIN sam {fake}\r\n");
    wire.write_all(said.as_bytes()).await.unwrap();
    wire.flush().await.unwrap();
    // It heard the real one, and we do not read it, nor its stand-in.
    assert_eq!(line(&mut wire).await, "heard LOGIN sam (hidden)\r\n");
    // Later lines come as they are, however short the piece is that has arrived.
    wire.write_all(b"NOOP pa/ss w#rd?1\r\n").await.unwrap();
    wire.flush().await.unwrap();
    assert_eq!(line(&mut wire).await, "heard NOOP pa/ss w#rd?1\r\n");
    assert!(wire.protect().await.is_err(), "it is protected already");

    let mut wire = open(143, Tls::Later).await.unwrap();
    assert_eq!(line(&mut wire).await, "* hello\r\n");
    let e = wire.write_all(said.as_bytes()).await.unwrap_err();
    assert!(!e.to_string().contains(REAL), "{e}");
    wire.write_all(b"STARTTLS\r\n").await.unwrap();
    assert_eq!(line(&mut wire).await, "* go\r\n");
    wire.protect().await.unwrap();
    assert_eq!(line(&mut wire).await, "* hello\r\n");
    wire.write_all(said.as_bytes()).await.unwrap();
    wire.flush().await.unwrap();
    assert_eq!(line(&mut wire).await, "heard LOGIN sam (hidden)\r\n");
    // In the open, there is no such thing on the internet.
    let e = why(open(143, Tls::Never).await.err().unwrap());
    assert!(e.contains("has to be encrypted"), "{e}");
}

#[tokio::test]
async fn at_home_it_works_in_the_open_if_it_is_allowed() {
    let stage = Stage::new();
    let port = mail_server(&stage, None, None).await;
    let to = server("127.0.0.1", port, Tls::Never);
    let secrets = || One::of("127.0.0.1");
    let none = Allowed::default();
    let refused = stage.reach.connect(&to, &none, secrets()).await;
    assert!(why(refused.err().unwrap()).contains("private network"));
    let allowed = Allowed::new([format!("127.0.0.1:{port}")]).unwrap();
    let mut wire = stage.reach.connect(&to, &allowed, secrets()).await.unwrap();
    line(&mut wire).await;
    let said = format!("LOGIN {}\r\n", One::fake());
    wire.write_all(said.as_bytes()).await.unwrap();
    assert_eq!(line(&mut wire).await, "heard LOGIN (hidden)\r\n");
}

#[tokio::test]
async fn a_server_has_to_be_who_it_says() {
    let stage = Stage::new();
    let stranger = Authority::new("Eve");
    let cases = [
        (
            "old.test",
            stage.authority.server("old.test", true),
            "run out",
        ),
        (
            "not.test",
            stage.authority.server("mail.test", false),
            "of another server",
        ),
        (
            "self.test",
            stranger.server("self.test", false),
            "does not trust",
        ),
    ];
    for (n, (name, tls, says)) in cases.into_iter().enumerate() {
        let real = mail_server(&stage, Some(tls), None).await;
        let port = 990 + n as u16;
        stage.town.public(name, port, real);
        let to = server(name, port, Tls::Always);
        let e = stage
            .reach
            .connect(&to, &Allowed::default(), nobody())
            .await;
        let e = why(e.err().unwrap());
        assert!(e.contains(name) && e.contains(says), "{e}");
    }
    let open = mail_server(&stage, None, None).await;
    stage.town.public("open.test", 25, open);
    let to = server("open.test", 25, Tls::Always);
    let e = stage
        .reach
        .connect(&to, &Allowed::default(), nobody())
        .await;
    assert!(why(e.err().unwrap()).contains("Is the port right?"));
    // Nobody there, and no such name.
    for name in ["open.test", "nowhere.test"] {
        let to = server(name, 26, Tls::Always);
        let e = stage
            .reach
            .connect(&to, &Allowed::default(), nobody())
            .await;
        assert_eq!(why(e.err().unwrap()), format!("{name} is not answering"));
    }
}
