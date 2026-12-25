//! A domain on the real program: a server at home where people change it, and one
//! with a public address that fetches it from there. Both are on this computer,
//! and so is the only name server they may ask. It writes down every question, so
//! that nothing gets out unnoticed.

use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::{Name, RecordType};
use nbk_domain::{Limits, Signs, Zone, Zones};
use nbk_driver::async_trait;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Knows nothing, and remembers what it was asked.
#[derive(Default)]
struct World(Mutex<Vec<String>>);

#[async_trait]
impl Zones for World {
    fn find(&self, name: &Name) -> Option<Arc<Zone>> {
        self.0.lock().unwrap().push(name.to_string());
        None
    }
    async fn key(&self, _: &Zone) -> Option<Box<dyn Signs>> {
        None
    }
    fn changed(&self, _: &Zone) {}
}

struct Nbk {
    child: Child,
    address: String,
    dns: SocketAddr,
    code: Option<String>,
}

impl Nbk {
    fn start(folder: &Path, dns: SocketAddr, world: SocketAddr) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
        command.args(["--person", "Sam Reed", "--folder"]);
        command.arg(folder).stdin(Stdio::null());
        command.arg("--dns").arg(dns.to_string());
        command.arg("--resolver").arg(world.to_string());
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join("log"));
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(log.unwrap())
            .spawn()
            .expect("nbk starts");
        let out = BufReader::new(child.stdout.take().expect("piped"));
        let (to, said) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let mut it = Self {
            child,
            address: String::new(),
            dns,
            code: None,
        };
        let names = "It answers for the domains kept here, at ";
        loop {
            let line = said.recv_timeout(Duration::from_secs(60)).expect("a line");
            if let Some(at) = line.strip_prefix("node.black is at ") {
                it.address = at.to_owned();
            } else if let Some((_, code)) = line.split_once("/invite/") {
                it.code = Some(code.to_owned());
            } else if let Some(at) = line.strip_prefix(names) {
                it.dns = at.trim_end_matches('.').parse().unwrap();
                return it;
            }
        }
    }
}

impl Drop for Nbk {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Somebody at one of the two servers.
struct Sam {
    nbk: Nbk,
    key: String,
}

impl Sam {
    fn start(folder: &Path, world: SocketAddr) -> Self {
        let mut nbk = Nbk::start(folder, "127.0.0.1:0".parse().unwrap(), world);
        let code = nbk.code.take().expect("a code");
        let mut sam = Self {
            nbk,
            key: String::new(),
        };
        let accept = json!({ "code": code, "password": "a long sentence", "app": "A test" });
        let accepted = sam.post("/auth/accept", &accept).unwrap();
        sam.key = accepted["key"].as_str().unwrap().to_owned();
        sam
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, Value> {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        let mut ask = agent.post(format!("{}{path}", self.nbk.address));
        if !self.key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {}", self.key));
        }
        let mut got = ask.send_json(body).expect("an answer");
        let status = got.status().as_u16();
        let body = got.body_mut().read_json().expect("JSON");
        if status == 200 { Ok(body) } else { Err(body) }
    }

    #[track_caller]
    fn ok(&self, op: &str, body: Value) -> Value {
        let got = self.post(&format!("/v1/{op}"), &body);
        got.unwrap_or_else(|e| panic!("{op} {body}: {e}"))
    }

    #[track_caller]
    fn call(&self, action: &str, on: Option<&str>, input: Value) -> Value {
        let ask = json!({ "ref": "/example.test", "action": action, "on": on, "input": input });
        self.ok("call", ask)
    }

    #[track_caller]
    fn add(&self, name: &str, kind: &str, value: &str) -> Value {
        self.call(
            "add",
            None,
            json!({ "name": name, "type": kind, "value": value }),
        )
    }

    /// What its name server says: the code, and the answers.
    fn asks(&self, name: &str, kind: RecordType) -> (ResponseCode, Vec<String>) {
        let answer = ask(self.nbk.dns, name, kind);
        let all = answer.answers.iter().map(|one| one.data.to_string());
        (answer.metadata.response_code, all.collect())
    }
}

fn question(name: &str, kind: RecordType) -> Vec<u8> {
    let mut message = Message::query();
    message.add_query(Query::query(Name::from_ascii(name).unwrap(), kind));
    message.to_vec().unwrap()
}

fn ask(at: SocketAddr, name: &str, kind: RecordType) -> Message {
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    udp.send_to(&question(name, kind), at).unwrap();
    let mut room = [0; 4096];
    let long = udp.recv(&mut room).expect("an answer");
    Message::from_vec(&room[..long]).unwrap()
}

#[track_caller]
fn until(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        let time = start.elapsed();
        assert!(time < Duration::from_secs(30), "{what}: not in {time:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const A: RecordType = RecordType::A;
const KEY: &str = "YSBzZWNyZXQgZm9yIHR3bw==";

#[test]
fn a_domain_is_answered_for_from_two_servers() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let world = Arc::new(World::default());
    let outside = runtime.block_on(async {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = tcp.local_addr().unwrap();
        let udp = tokio::net::UdpSocket::bind(at).await.unwrap();
        tokio::spawn(nbk_domain::serve(
            udp,
            tcp,
            world.clone(),
            Limits::default(),
        ));
        at
    });
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (home, public) = (
        Sam::start(here.path(), outside),
        Sam::start(there.path(), outside),
    );

    // At home: a domain, its records, and an undo.
    let new = json!({ "in": "/", "name": "example.test", "kind": "domain" });
    home.ok("create", new.clone());
    let www = ("www.example.test.", A);
    home.add("www", "A", "192.0.2.1");
    until("the first record", || {
        home.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    let added = home.add("shop", "CNAME", "www");
    until("a second one", || {
        home.asks("shop.example.test.", A).1.len() == 2
    });
    home.ok("undo", json!({ "changes": [added["change"]] }));
    until("the undo", || {
        home.asks("shop.example.test.", A).0 == ResponseCode::NXDomain
    });
    // There is only one of each, wherever it is.
    let mut twice = new;
    twice["name"] = "EXAMPLE.test.".into();
    let no = home.post("/v1/create", &twice).unwrap_err();
    assert!(no["why"].as_str().unwrap().contains("already"), "{no}");
    // It answers for nobody else, and never asks around for them.
    assert_eq!(home.asks("other.test.", A).0, ResponseCode::Refused);
    // All of it is for nobody without the key.
    let mut line = TcpStream::connect(home.nbk.dns).unwrap();
    line.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let all = question("example.test.", RecordType::AXFR);
    line.write_all(&(all.len() as u16).to_be_bytes()).unwrap();
    line.write_all(&all).unwrap();
    let mut long = [0; 2];
    line.read_exact(&mut long).unwrap();
    let mut bytes = vec![0; u16::from_be_bytes(long).into()];
    line.read_exact(&mut bytes).unwrap();
    let answer = Message::from_vec(&bytes).unwrap();
    assert_eq!(answer.metadata.response_code, ResponseCode::Refused);

    // The public one fetches it, once both know the key and may talk to each other.
    let from = home.nbk.dns.to_string();
    let copy = json!({
        "in": "/", "name": "example.test", "kind": "domain",
        "input": { "from": from, "key_name": "second", "key": KEY },
    });
    let no = public.post("/v1/create", &copy).unwrap_err();
    assert!(
        no["why"].as_str().unwrap().contains("private network"),
        "{no}"
    );
    for sam in [&home, &public] {
        sam.ok("allow_servers", json!({ "servers": ["127.0.0.1"] }));
    }
    let no = public.post("/v1/create", &copy).unwrap_err();
    assert!(
        no["why"].as_str().unwrap().contains("does not let us"),
        "{no}"
    );
    let share = json!({
        "address": public.nbk.dns.to_string(), "key_name": "second", "key": KEY,
    });
    home.call("share_zone", None, share);
    until("the public one has it", || {
        public.post("/v1/create", &copy).is_ok()
    });
    until("it answers there", || {
        public.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    let soa = |sam: &Sam| sam.asks("example.test.", RecordType::SOA).1;
    until("both have the same number", || soa(&public) == soa(&home));

    // A change at home is on the other one within seconds, because it is told.
    let start = Instant::now();
    home.add("new", "A", "192.0.2.8");
    until("the news", || {
        public.asks("new.example.test.", A).1 == ["192.0.2.8"]
    });
    println!("a change took {:?} to the other server", start.elapsed());
    let no = public.post(
        "/v1/call",
        &json!({ "ref": "/example.test", "action": "add",
            "input": { "name": "x", "type": "A", "value": "192.0.2.9" } }),
    );
    assert!(
        no.unwrap_err()["why"]
            .as_str()
            .unwrap()
            .contains("Change it there")
    );

    // Home is gone. The other one goes on. After a restart home answers from the
    // first question on, and the numbers go on as well.
    let (at, key, before) = (home.nbk.dns, home.key.clone(), soa(&home));
    drop(home);
    assert_eq!(public.asks(www.0, www.1).1, ["192.0.2.1"]);
    let nbk = Nbk::start(here.path(), at, outside);
    let home = Sam { nbk, key };
    until("home is back", || {
        home.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    // It noted whom it told of the change, perhaps after we looked. So the number may
    // be higher, and never lower, or the other one would think it has all of it.
    let number = |soa: &[String]| -> u64 {
        let number = soa[0].split(' ').nth(2).unwrap();
        number.parse().unwrap()
    };
    let now = soa(&home);
    assert!(number(&now) >= number(&before), "{now:?} after {before:?}");

    // The secret is nowhere to be read.
    let said = home
        .ok("get", json!({ "ref": "/example.test" }))
        .to_string()
        + &home
            .ok("activity", json!({ "under": "/example.test" }))
            .to_string()
        + &home
            .ok(
                "query",
                json!({ "ref": "/example.test", "query": { "kind": "domain" } }),
            )
            .to_string();
    assert!(!said.contains(KEY) && said.contains("second"), "{said}");

    // Without the internet a look at it says so, and nothing else happens.
    let look = json!({ "ref": "/example.test", "action": "look", "input": {} });
    let no = home.post("/v1/call", &look).unwrap_err();
    assert!(
        no.to_string().contains("name servers of the internet"),
        "{no}"
    );

    // In the trash it answers for nothing.
    home.ok("trash", json!({ "ref": "/example.test" }));
    until("it is gone", || {
        home.asks(www.0, www.1).0 == ResponseCode::Refused
    });
    home.ok(
        "restore",
        json!({ "ref": home.ok("list_trash", json!({}))["items"][0]["ref"] }),
    );
    until("it is back", || home.asks(www.0, www.1).1 == ["192.0.2.1"]);

    // The only questions that went out are the ones of that look, about the name
    // itself and the endings above it.
    let asked = world.0.lock().unwrap().clone();
    let known = ["test.", "."];
    let strange = asked.iter().filter(|name| !known.contains(&name.as_str()));
    assert_eq!(strange.collect::<Vec<_>>(), [""; 0]);
}
