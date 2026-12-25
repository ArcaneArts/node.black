//! Two servers on this computer that only know each other, and the only name server
//! they may ask.
#![allow(dead_code)]

use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::{Name, RecordType};
use nbk_domain::{Limits, Signs, Zone, Zones};
use nbk_driver::{Record, async_trait};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The only name server there is. It knows what a test tells it, and remembers what
/// it was asked.
#[derive(Default)]
pub struct World {
    asked: Mutex<Vec<String>>,
    zones: Mutex<Vec<Arc<Zone>>>,
}

impl World {
    /// Begins to answer. The answers stop with the runtime.
    pub fn begin(runtime: &tokio::runtime::Runtime) -> (Arc<Self>, SocketAddr) {
        let world = Arc::new(Self::default());
        let at = runtime.block_on(async {
            let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = tcp.local_addr().unwrap();
            let udp = tokio::net::UdpSocket::bind(at).await.unwrap();
            let limits = Limits {
                // Everybody comes from the same address here.
                burst: 1_000_000.0,
                ..Limits::default()
            };
            tokio::spawn(nbk_domain::serve(udp, tcp, world.clone(), limits));
            at
        });
        (world, at)
    }

    /// Everything it was asked about, as it came over the wire.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// Answers for a domain from here on, with the records that somebody has of it.
    pub fn learns(&self, from: &Sam, at: &str) {
        let of = |kind: &str| -> Vec<Record> {
            let query = json!({ "ref": at, "query": { "kind": kind, "limit": 500 } });
            let found = from.ok("query", query);
            serde_json::from_value(found["items"].clone()).unwrap()
        };
        let zone = Zone::of(
            &of("domain")[0],
            &of("server"),
            &of("record"),
            1_798_128_000_000,
        );
        let zone = Arc::new(zone.unwrap());
        let mut zones = self.zones.lock().unwrap();
        zones.retain(|known| known.name != zone.name);
        zones.push(zone);
    }
}

#[async_trait]
impl Zones for World {
    fn find(&self, name: &Name) -> Option<Arc<Zone>> {
        self.asked.lock().unwrap().push(name.to_string());
        let zones = self.zones.lock().unwrap();
        let its = zones.iter().find(|zone| zone.name.zone_of(name));
        // Whatever is not there does not exist, as the ending of a name would say.
        its.or(zones.first()).cloned()
    }
    async fn key(&self, _: &Zone) -> Option<Box<dyn Signs>> {
        None
    }
    fn changed(&self, _: &Zone) {}
}

/// The whole program, for as long as this is there.
pub struct Nbk {
    child: Child,
    pub address: String,
    /// Where it answers about names.
    pub dns: SocketAddr,
    code: Option<String>,
}

impl Nbk {
    pub fn start(folder: &Path, dns: SocketAddr, world: SocketAddr, more: &[&str]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
        command.args(["--person", "Sam Reed", "--folder"]);
        command.arg(folder).stdin(Stdio::null());
        command.arg("--dns").arg(dns.to_string());
        command.arg("--resolver").arg(world.to_string()).args(more);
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
pub struct Sam {
    pub nbk: Nbk,
    pub key: String,
}

impl Sam {
    pub fn start(folder: &Path, world: SocketAddr, more: &[&str]) -> Self {
        let mut nbk = Nbk::start(folder, "127.0.0.1:0".parse().unwrap(), world, more);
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

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, Value> {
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
    pub fn ok(&self, op: &str, body: Value) -> Value {
        let got = self.post(&format!("/v1/{op}"), &body);
        got.unwrap_or_else(|e| panic!("{op} {body}: {e}"))
    }

    #[track_caller]
    pub fn call(&self, at: &str, action: &str, on: Option<&str>, input: Value) -> Value {
        let ask = json!({ "ref": at, "action": action, "on": on, "input": input });
        self.ok("call", ask)
    }

    /// What its name server says: the code, and the answers.
    pub fn asks(&self, name: &str, kind: RecordType) -> (ResponseCode, Vec<String>) {
        let answer = ask(self.nbk.dns, name, kind);
        let all = answer.answers.iter().map(|one| one.data.to_string());
        (answer.metadata.response_code, all.collect())
    }
}

pub fn question(name: &str, kind: RecordType) -> Vec<u8> {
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
pub fn until(what: &str, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        let time = start.elapsed();
        assert!(time < Duration::from_secs(30), "{what}: not in {time:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}
