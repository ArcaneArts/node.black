//! Who may do what, the same through every door. One table, filled in by reading
//! the rules, and then asked over HTTP, over a connection that stays open, and
//! over MCP. A door that lets in more than the others, or less, is found here.

mod common;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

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

/// Sends JSON, and gives the status and what came back.
fn post(url: &str, key: &str, headers: &[(&str, &str)], body: &Value) -> (u16, Value) {
    let agent = ureq::Agent::config_builder().http_status_as_error(false);
    let mut ask = agent.build().new_agent().post(url);
    if !key.is_empty() {
        ask = ask.header("authorization", format!("Bearer {key}"));
    }
    for (name, value) in headers {
        ask = ask.header(*name, *value);
    }
    let mut got = ask.send_json(body).expect("an answer");
    let status = got.status().as_u16();
    (status, got.body_mut().read_json().unwrap_or_default())
}

impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam"]);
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
        let got = common::let_in(address, code);
        Self {
            child,
            address: address.to_owned(),
            sam: got["key"].as_str().expect("a key").to_owned(),
            _folder: folder,
        }
    }

    #[track_caller]
    fn ok(&self, op: &str, input: Value) -> Value {
        let (status, got) = post(&format!("{}/v1/{op}", self.address), &self.sam, &[], &input);
        assert_eq!(status, 200, "{op} {input}: {got}");
        got
    }

    /// Connects something to an account, and gives its key.
    fn connect(&self, user: &str, kind: &str, level: &str, only: Value) -> String {
        let new = connection(user, kind, level, only);
        let made = self.ok("connect", new);
        made["key"].as_str().expect("a key").to_owned()
    }
}

/// What to connect. Only a key can have less than its avatar.
fn connection(user: &str, kind: &str, level: &str, only: Value) -> Value {
    match kind {
        "key" => json!({"user": user, "name": "x", "kind": kind, "level": level, "only": only}),
        _ => json!({"user": user, "name": "x", "kind": kind}),
    }
}

/// Somebody, with every door open.
struct Caller<'a> {
    server: &'a Server,
    name: &'static str,
    key: String,
    /// Whether this is an AI. Then its key opens `/mcp` as well, and no other does.
    mcp: bool,
    line: WebSocket<TcpStream>,
}

/// What a door said: it was done, or what is missing.
type Said = Result<(), String>;

impl<'a> Caller<'a> {
    fn new(server: &'a Server, name: &'static str, key: String, mcp: bool) -> Self {
        let host = server.address.trim_start_matches("http://");
        let ask = format!("ws://{host}/v1/live");
        let mut ask = ask.into_client_request().expect("an address");
        let bearer = format!("Bearer {key}").parse().expect("a value");
        ask.headers_mut().insert("authorization", bearer);
        let stream = TcpStream::connect(host).expect("it listens");
        let (line, _) = client(ask, stream).expect("let in");
        Self {
            server,
            name,
            key,
            mcp,
            line,
        }
    }

    fn over_http(&self, op: &str, input: &Value) -> Said {
        let url = format!("{}/v1/{op}", self.server.address);
        match post(&url, &self.key, &[], input) {
            (200, _) => Ok(()),
            (_, no) => Err(no["error"].as_str().unwrap_or("nothing").to_owned()),
        }
    }

    fn over_a_line(&mut self, op: &str, input: &Value) -> Said {
        let mut ask = input.clone();
        ask["id"] = 1.into();
        ask["op"] = op.into();
        self.line
            .send(Message::text(ask.to_string()))
            .expect("sent");
        loop {
            if let Message::Text(text) = self.line.read().expect("an answer") {
                let said: Value = serde_json::from_str(&text).expect("JSON");
                return match said["error"]["error"].as_str() {
                    None => Ok(()),
                    Some(no) => Err(no.to_owned()),
                };
            }
        }
    }

    fn over_mcp(&self, op: &str, input: &Value) -> Said {
        // The ones with a tool of their own, and the way to all the others.
        let (tool, input) = match op {
            "list" | "read" | "write" => (format!("node_{op}"), input.clone()),
            op => ("node_do".into(), json!({"operation": op, "input": input})),
        };
        let version = "2026-07-28";
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": tool,
            "arguments": input,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": version,
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        }});
        let headers = [
            ("mcp-protocol-version", version),
            ("mcp-method", "tools/call"),
            ("mcp-name", tool.as_str()),
        ];
        let url = format!("{}/mcp", self.server.address);
        let (status, got) = post(&url, &self.key, &headers, &body);
        if !self.mcp {
            assert_eq!(status, 401, "{}: {got}", self.name);
            return Err("not here".into());
        }
        assert_eq!(status, 200, "{}: {got}", self.name);
        let result = &got["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        match result["isError"] == true {
            false => Ok(()),
            true if text.starts_with("No access") => Err("no_access".into()),
            true => Err(text.to_owned()),
        }
    }
}

const PLACES: [&str; 5] = ["/", "/work", "/work/a.txt", "/work/pay", "/other/b.txt"];

#[test]
fn every_door_says_the_same() {
    let server = Server::start();
    for (at, name, text) in [
        ("/", "work", None),
        ("/", "other", None),
        ("/work", "a.txt", Some("a")),
        ("/work", "pay", None),
        ("/other", "b.txt", Some("b")),
    ] {
        let mut new = json!({"in": at, "name": name, "kind": "folder"});
        if let Some(text) = text {
            new = json!({"in": at, "name": name, "text": text});
        }
        server.ok("create", new);
    }
    server.ok("limit", json!({"ref": "/work/pay", "on": true}));
    // Ghost is only there to be given something.
    for name in ["Dana", "Lee", "Eve", "Ghost"] {
        server.ok("add_avatar", json!({"name": name}));
    }
    server.ok("add_avatar", json!({"name": "Bot"}));
    for (at, user, level) in [
        ("/work", "dana", "write"),
        ("/work/pay", "lee", "admin"),
        ("/work", "bot", "read"),
    ] {
        server.ok("share", json!({"ref": at, "user": user, "level": level}));
    }
    // Nobody can connect something to somebody else's account, so everybody signs
    // in first and does it themselves.
    let own = |user: &str, kind: &str, level: &str, only: Value| {
        let code = server.ok("invite", json!({"user": user}))["code"].clone();
        let came = common::let_in(&server.address, code.as_str().expect("a code"));
        let key = came["key"].as_str().expect("a key").to_owned();
        let new = connection(user, kind, level, only);
        let made = post(&format!("{}/v1/connect", server.address), &key, &[], &new).1;
        made["key"].as_str().expect("a key").to_owned()
    };

    // Nothing, Read, Write or Admin, for each of the places.
    let sam_key = server.connect("sam", "key", "admin", Value::Null);
    let sam_ai = server.connect("sam", "mcp", "admin", Value::Null);
    let bot = server.connect("bot", "mcp", "admin", Value::Null);
    let dana = own("dana", "key", "admin", Value::Null);
    let table = [
        ("Sam, by a script", sam_key, false, "aaaaa"),
        // What comes over MCP can do what its avatar can.
        ("Sam's AI", sam_ai, true, "aaaaa"),
        ("Dana", dana, false, "-ww--"),
        (
            "Lee's AI",
            own("lee", "mcp", "admin", Value::Null),
            true,
            "---a-",
        ),
        (
            "Eve",
            own("eve", "key", "admin", Value::Null),
            false,
            "-----",
        ),
        ("Bot", bot, true, "-rr--"),
    ];
    let mut wrong = Vec::new();
    for (name, key, mcp, levels) in table {
        let mut caller = Caller::new(&server, name, key, mcp);
        for (at, level) in PLACES.iter().zip(levels.chars()) {
            let rank = "-rwa".find(level).expect("a level");
            let file = at.ends_with(".txt");
            for (op, needs, input) in [
                ("get", 1, json!({"ref": at})),
                (if file { "read" } else { "list" }, 1, json!({"ref": at})),
                ("history", 1, json!({"ref": at})),
                ("comment", 2, json!({"ref": at, "text": "hello"})),
                (
                    "share",
                    3,
                    json!({"ref": at, "user": "ghost", "level": "read"}),
                ),
            ] {
                let want: Said = match rank >= needs {
                    true => Ok(()),
                    false => Err("no_access".into()),
                };
                // Over MCP the top shows what somebody was given, if they cannot
                // open it.
                let begins = op == "list" && *at == "/" && level == '-';
                let said = [
                    ("HTTP", caller.over_http(op, &input)),
                    ("a line", caller.over_a_line(op, &input)),
                    ("MCP", caller.over_mcp(op, &input)),
                ];
                for (door, got) in said {
                    let mcp = door == "MCP";
                    if mcp && !caller.mcp {
                        assert_eq!(got, Err("not here".into()));
                    } else if got != want && !(mcp && begins) {
                        wrong.push(format!("{name}, {op} {at} over {door}: {got:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
