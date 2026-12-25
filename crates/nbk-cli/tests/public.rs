//! Links that anybody can open, on the real program: what somebody without an
//! account gets, and what they do not get.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

struct Server {
    child: Child,
    address: String,
    /// The key of Sam, who runs everything.
    sam: String,
    _folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Got {
    status: u16,
    headers: Vec<(String, String)>,
    text: String,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|e| panic!("{e}: {}", self.text))
    }
    fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(known, _)| known == name);
        found.map_or("", |(_, value)| value)
    }
}

impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam"]);
        command.args(["--name", "Tidewater"]);
        command.arg("--folder").arg(folder.path().join("server"));
        command.env("NBK_ALLOW_ROOT", "1");
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut child = command.spawn().expect("nbk starts");
        let out = child.stdout.take().expect("piped");
        let mut lines = BufReader::new(out).lines().map_while(Result::ok);
        let link = lines.find(|line| line.contains("/invite/"));
        let link = link.expect("a link for Sam").trim().to_owned();
        let (address, code) = link.split_once("/invite/").expect("just looked");
        std::thread::spawn(move || lines.for_each(drop));
        let mut server = Self {
            child,
            address: address.to_owned(),
            sam: String::new(),
            _folder: folder,
        };
        let accept = json!({"code": code, "password": "a long sentence", "app": "A test"});
        server.sam = server.ok("/auth/accept", accept)["key"]
            .as_str()
            .expect("a key")
            .into();
        for (at, name, text) in [("/", "press", None), ("/press", "kit.md", Some("# Kit\n"))] {
            let mut new = json!({"in": at, "name": name});
            match text {
                Some(text) => new["text"] = text.into(),
                None => new["kind"] = "folder".into(),
            }
            server.ok("/v1/create", new);
        }
        server
    }

    /// Asks with these headers. A `Value::Null` asks for a page.
    fn ask(&self, path: &str, headers: &[(&str, &str)], body: Value) -> Got {
        let agent = ureq::Agent::config_builder().http_status_as_error(false);
        let agent = agent.build().new_agent();
        let url = format!("{}{path}", self.address);
        let got = if body.is_null() {
            let ask = headers.iter().fold(agent.get(url), |ask, (name, value)| {
                ask.header(*name, *value)
            });
            ask.call()
        } else {
            let ask = headers.iter().fold(agent.post(url), |ask, (name, value)| {
                ask.header(*name, *value)
            });
            ask.send_json(body)
        };
        let mut got = got.expect("an answer");
        let headers = got.headers().iter();
        let headers = headers.map(|(name, value)| {
            (
                name.to_string(),
                value.to_str().unwrap_or_default().to_owned(),
            )
        });
        Got {
            status: got.status().as_u16(),
            headers: headers.collect(),
            text: got.body_mut().read_to_string().expect("all of it"),
        }
    }

    #[track_caller]
    fn ok(&self, path: &str, body: Value) -> Value {
        let key = format!("Bearer {}", self.sam);
        let headers: &[(&str, &str)] = &[("authorization", &key)];
        let headers = if self.sam.is_empty() { &[] } else { headers };
        let got = self.ask(path, headers, body.clone());
        assert_eq!(got.status, 200, "{path} {body}: {}", got.text);
        got.json()
    }

    /// Makes a link, and gives where it is and its ID.
    fn link(&self, at: &str) -> (String, String) {
        let made = self.ok("/v1/make_link", json!({"ref": at}));
        let key = made["key"].as_str().expect("a key");
        let id = made["connection"]["id"].as_str().expect("an ID");
        (format!("/open/{key}"), id.to_owned())
    }
}

#[test]
fn anybody_with_the_link_looks_and_downloads() {
    let server = Server::start();
    let (open, id) = server.link("/press");
    let page = server.ask(&open, &[], Value::Null);
    assert_eq!(page.status, 200);
    assert!(page.header("content-type").starts_with("text/html"));
    assert_eq!(page.header("x-robots-tag"), "noindex");
    // The key is in the address, and no other site gets to see it.
    assert_eq!(page.header("referrer-policy"), "same-origin");

    let list = server.ask(&format!("{open}/v1/list"), &[], json!({"ref": "/"}));
    assert_eq!(list.status, 200, "{}", list.text);
    let list = list.json();
    assert_eq!(list["items"][0]["name"], "kit.md");
    // Nobody learns who works here, or for whom.
    let said = list.to_string();
    assert!(
        !said.contains("Sam") && !said.contains("Tidewater"),
        "{said}"
    );
    let at = list["items"][0]["ref"].as_str().expect("a ref");
    let kit = server.ask(&format!("{open}/v1/read?ref={at}"), &[], Value::Null);
    assert_eq!((kit.status, kit.text.as_str()), (200, "# Kit\n"));
    let kit = format!("{open}/v1/read?ref={at}&download=true");
    let kit = server.ask(&kit, &[], Value::Null);
    assert!(kit.header("content-disposition").starts_with("attachment"));

    let home = server.ok("/v1/get", json!({"ref": "/"}))["ref"].clone();
    for (op, input) in [
        ("me", json!({})),
        ("users", json!({})),
        ("write", json!({"ref": "/kit.md", "text": "mine"})),
        ("create", json!({"in": "/", "name": "mine"})),
        ("history", json!({"ref": "/"})),
        ("list", json!({"ref": home})),
        ("list", json!({"ref": "/", "act_as": "sam"})),
    ] {
        let got = server.ask(&format!("{open}/v1/{op}"), &[], input);
        assert!([400, 403].contains(&got.status), "{op}: {}", got.text);
    }

    // Taken back, it looks like one that never was.
    server.ok("/v1/end_link", json!({"ref": "/press", "id": id}));
    let gone = server.ask(&format!("{open}/v1/list"), &[], json!({"ref": "/"}));
    let never = server.ask("/open/link_x/v1/list", &[], json!({"ref": "/"}));
    assert_eq!((gone.status, &gone.text), (404, &never.text));
    // And no other key works here.
    let own = format!("/open/{}/v1/list", server.sam);
    let own = server.ask(&own, &[], json!({"ref": "/"}));
    assert_eq!((own.status, own.text), (404, never.text));
}

#[test]
fn a_password_is_asked_for_everywhere() {
    let server = Server::start();
    let (open, id) = server.link("/press");
    let lock = json!({"id": id, "password": "sesame, please"});
    server.ok("/auth/link_password", lock);
    let access = server.ok("/v1/get_access", json!({"ref": "/press"}));
    assert_eq!(access["links"][0]["locked"], true, "{access}");

    let list = format!("{open}/v1/list");
    let look = |headers: &[(&str, &str)]| server.ask(&list, headers, json!({"ref": "/"}));
    let no = look(&[]);
    assert_eq!((no.status, &no.json()["prove"]), (403, &json!(true)));
    let read = server.ask(&format!("{open}/v1/read?ref=/kit.md"), &[], Value::Null);
    assert_eq!(read.status, 403);
    // The key alone opens no other door either.
    let key = format!("Bearer {}", open.trim_start_matches("/open/"));
    let bearer: &[(&str, &str)] = &[("authorization", &key)];
    for path in ["/v1/me", "/mcp", "/auth/ways"] {
        let got = server.ask(path, bearer, json!({}));
        assert_eq!(got.status, 401, "{path}: {}", got.text);
    }
    for path in [
        "/v1/live",
        "/v1/text?ref=/press/kit.md",
        "/v1/read?ref=/press/kit.md",
    ] {
        assert_eq!(server.ask(path, bearer, Value::Null).status, 401, "{path}");
    }

    // Nor the ones for Git and calendars, which take a name and a key.
    let both = [("Sam", bearer[0].1.trim_start_matches("Bearer "))];
    let both = both.map(|(name, key)| base64(&format!("{name}:{key}")));
    let basic: &[(&str, &str)] = &[("authorization", &format!("Basic {}", both[0]))];
    assert_eq!(server.ask("/dav/", basic, Value::Null).status, 401);

    let from_us: &[(&str, &str)] = &[("origin", &server.address)];
    let password = format!("{open}/password");
    let said = |headers, text: &str| server.ask(&password, headers, json!({"password": text}));
    assert_eq!(
        said(&[("origin", "https://evil.example")], "sesame, please").status,
        403
    );
    assert_eq!(said(from_us, "open up").status, 401);
    let right = said(from_us, "sesame, please");
    assert_eq!(right.status, 200, "{}", right.text);
    let cookie = right
        .header("set-cookie")
        .split(';')
        .next()
        .expect("a cookie")
        .to_owned();
    assert_eq!(look(&[("cookie", &cookie)]).status, 200);

    // It counts for this link, and until there is another password.
    let (other, other_id) = server.link("/press/kit.md");
    server.ok(
        "/auth/link_password",
        json!({"id": other_id, "password": "sesame, please"}),
    );
    let got = server.ask(
        &format!("{other}/v1/get"),
        &[("cookie", &cookie)],
        json!({"ref": "/press/kit.md"}),
    );
    assert_eq!(got.status, 403);
    server.ok(
        "/auth/link_password",
        json!({"id": id, "password": "another sentence"}),
    );
    assert_eq!(look(&[("cookie", &cookie)]).status, 403);
    server.ok("/auth/link_password", json!({"id": id}));
    assert_eq!(look(&[]).status, 200);

    // Somebody who guesses has to wait.
    let slowed = (0..12).any(|_| said_wrong(&server, &other) == 429);
    assert!(slowed, "somebody may guess as fast as they like");
}

fn said_wrong(server: &Server, open: &str) -> u16 {
    let from_us: &[(&str, &str)] = &[("origin", &server.address)];
    let guess = json!({"password": "is it this one"});
    server
        .ask(&format!("{open}/password"), from_us, guess)
        .status
}

/// Enough of it for a header.
fn base64(text: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in text.as_bytes().chunks(3) {
        let bits = three
            .iter()
            .fold(0_u32, |all, byte| all << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        for at in 0..4 {
            match at <= three.len() {
                true => out.push(char::from(LETTERS[(bits >> (18 - 6 * at) & 63) as usize])),
                false => out.push('='),
            }
        }
    }
    out
}
