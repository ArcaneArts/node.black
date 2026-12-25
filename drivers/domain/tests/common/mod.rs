//! Another name server on this computer, for a driver to talk to.

use hmac::{Hmac, KeyInit, Mac};
use nbk_domain::{Limits, Name, Signs, Zone, Zones, serve};
use nbk_driver::{Answer, Body, Record, Result, Value, async_trait};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, UdpSocket};
use tokio::task::JoinHandle;

#[allow(dead_code)]
/// The key both sides know: `a secret for two`.
pub const KEY: &str = "YSBzZWNyZXQgZm9yIHR3bw==";
const PLAIN: &[u8] = b"a secret for two";

#[derive(Default)]
struct World {
    zones: Mutex<BTreeMap<String, Arc<Zone>>>,
    told: AtomicUsize,
    /// The time of the kit, in seconds.
    now: AtomicU64,
}

pub struct Town {
    pub at: SocketAddr,
    world: Arc<World>,
    serving: JoinHandle<()>,
}

struct Key(Name);

#[async_trait]
impl Signs for Key {
    fn name(&self) -> &Name {
        &self.0
    }
    async fn mac(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(PLAIN).unwrap();
        mac.update(bytes);
        Ok(mac.finalize().into_bytes().to_vec())
    }
}

#[async_trait]
impl Zones for World {
    fn find(&self, name: &Name) -> Option<Arc<Zone>> {
        let zones = self.zones.lock().unwrap();
        let fits = zones.values().filter(|zone| zone.name.zone_of(name));
        fits.max_by_key(|zone| zone.name.num_labels()).cloned()
    }
    async fn key(&self, zone: &Zone) -> Option<Box<dyn Signs>> {
        Some(Box::new(Key(zone.key.clone()?)))
    }
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
    fn changed(&self, _: &Zone) {
        self.told.fetch_add(1, Ordering::SeqCst);
    }
}

fn record(n: usize, name: &str, kind: &str, value: &str) -> Record {
    let it = Record::new("record", n.to_string()).with("name", name);
    it.with("type", kind).with("value", value)
}

impl Town {
    /// Begins with the ending `co.test`, which hands nothing on, and with
    /// `example.test` for the kit.
    pub async fn start() -> Self {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = tcp.local_addr().unwrap();
        let udp = UdpSocket::bind(at).await.unwrap();
        let world = Arc::new(World::default());
        world.now.store(1_798_128_000, Ordering::SeqCst);
        let serving = tokio::spawn(serve(udp, tcp, world.clone(), Limits::default()));
        let town = Self { at, world, serving };
        town.has("example.test", &[("@", "A", "192.0.2.1")], 1);
        town.hands_on("example.co.test", &[]);
        town
    }

    fn put(&self, domain: Record, records: &[Record], serial: i64) {
        let server = Record::new("server", "s")
            .with("host", "ns1")
            .with("ipv4", "192.0.2.53");
        let zone = Zone::of(&domain, &[server], records, serial * 1000).unwrap();
        let name = domain.text("name").to_owned();
        self.world
            .zones
            .lock()
            .unwrap()
            .insert(name, Arc::new(zone));
    }

    /// It has a domain with these records, for everybody who knows the key.
    pub fn has(&self, name: &str, records: &[(&str, &str, &str)], serial: i64) {
        let all = records.iter().enumerate();
        let all: Vec<_> = all
            .map(|(n, (name, kind, value))| record(n, name, kind, value))
            .collect();
        let domain = Record::new("domain", "domain").with("name", name);
        self.put(domain.with("key_name", "second"), &all, serial);
    }

    /// It only passes a domain on, and wants to hear of changes.
    #[allow(dead_code)]
    pub fn copies(&self, name: &str) {
        let domain = Record::new("domain", "domain").with("name", name);
        self.put(domain.with("from", "192.0.2.9"), &[], 1);
    }

    /// It looks after the ending `co.test`, and hands a domain in it on to these
    /// servers, with an address if there is one.
    #[allow(dead_code)]
    pub fn hands_on(&self, name: &str, servers: &[(&str, &str)]) {
        let mut all = Vec::new();
        for (host, ip) in servers {
            all.push((name, "NS", *host));
            if !ip.is_empty() {
                all.push((*host, "A", *ip));
            }
        }
        self.has("co.test", &all, 1);
    }

    /// It knows nothing about a domain any more.
    #[allow(dead_code)]
    pub fn forgets(&self, name: &str) {
        self.world.zones.lock().unwrap().remove(name);
    }

    #[allow(dead_code)]
    pub fn told(&self) -> usize {
        self.world.told.load(Ordering::SeqCst)
    }

    /// From now on nobody answers.
    #[allow(dead_code)]
    pub fn stop(&self) {
        self.serving.abort();
    }
}

#[allow(dead_code)]
pub fn answer(status: u16, body: Value) -> Answer {
    Answer {
        status,
        headers: vec![],
        body: Body::of(body.to_string()),
    }
}
