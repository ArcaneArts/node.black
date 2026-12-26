//! The name server in `nbk serve`: the domains of the tree, in memory, so that a
//! question costs nothing.

use nbk_core::Time;
use nbk_domain::{Limits, Name, Signs, Zone, Zones};
use nbk_driver::{Error, Result as Answered, async_trait};
use nbk_tree::Tree;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::{TcpListener, UdpSocket};

/// How long to wait for more, once something changed.
const SOON: Duration = Duration::from_millis(200);
/// How long at most until everything is looked at again, in case word was lost.
const AGAIN: Duration = Duration::from_secs(60);
/// How often at most we look somewhere else because somebody said so. Anybody can
/// say that.
const PAUSE: Duration = Duration::from_secs(5);

/// The two ports it answers at, on the same number.
pub(crate) struct Sockets {
    udp: UdpSocket,
    tcp: TcpListener,
    /// Where that is.
    pub at: SocketAddr,
}

impl Sockets {
    pub async fn open(at: SocketAddr) -> Result<Self, String> {
        let wrong = |e: std::io::Error| {
            let mut why = format!("it cannot answer as a name server at {at}: {e}");
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                why += ". On Linux, a port below 1024 has to be allowed for the program:\n  \
                        sudo setcap cap_net_bind_service=+ep \"$(command -v nbk)\"";
            }
            why
        };
        let mut tries = 0;
        loop {
            let tcp = TcpListener::bind(at).await.map_err(wrong)?;
            let real = tcp.local_addr().map_err(wrong)?;
            match UdpSocket::bind(real).await {
                Ok(udp) => return Ok(Self { udp, tcp, at: real }),
                // The system picked a number that is only free for one of them.
                Err(_) if at.port() == 0 && tries < 20 => tries += 1,
                Err(e) => return Err(wrong(e)),
            }
        }
    }
}

/// A domain as it was when we last looked.
#[derive(Clone)]
struct Kept {
    node: String,
    changed: Time,
    zone: Arc<Zone>,
}

/// Every domain that is kept here.
pub(crate) struct Names {
    tree: Tree,
    zones: RwLock<HashMap<Name, Kept>>,
    /// When we last looked for changes because somebody said so, by node, and
    /// whether we will again.
    looked: Mutex<HashMap<String, (Instant, bool)>>,
}

fn now() -> Time {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as Time)
}

impl Names {
    pub fn over(tree: Tree) -> Arc<Self> {
        Arc::new(Self {
            tree,
            zones: RwLock::default(),
            looked: Mutex::default(),
        })
    }

    /// Answers for as long as this is awaited.
    pub async fn serve(self: Arc<Self>, sockets: Sockets) {
        let Sockets { udp, tcp, .. } = sockets;
        // Before the first question, or a domain would be denied after a restart.
        // Whoever asks in the meantime waits a moment.
        let mut news = self.tree.news();
        let mut more = self.look().await;
        let following = async {
            loop {
                // What changed in this very second may change again in it, and would
                // then have the same number.
                let wait = if more { SOON * 5 } else { AGAIN };
                tokio::select! {
                    () = news.next() => tokio::time::sleep(SOON).await,
                    () = tokio::time::sleep(wait) => {}
                }
                more = self.look().await;
            }
        };
        let zones = self.clone();
        let answering = nbk_domain::serve(udp, tcp, zones, Limits::default());
        tokio::join!(following, answering);
    }

    /// Reads every domain that changed. Says whether to look again soon.
    async fn look(&self) -> bool {
        match self.read().await {
            Ok((zones, more)) => {
                *self.zones.write().unwrap_or_else(PoisonError::into_inner) = zones;
                more
            }
            Err(e) => {
                // What was there before is still better than nothing.
                if self.tree.is_the_disk_gone() {
                    return false; // Said already, and it takes as long as it takes.
                }
                eprintln!("nbk: the domains could not be read: {e}");
                true
            }
        }
    }

    async fn read(&self) -> nbk_core::Result<(HashMap<Name, Kept>, bool)> {
        let old: HashMap<String, Kept> = {
            let zones = self.zones.read().unwrap_or_else(PoisonError::into_inner);
            let by_node = zones.values().map(|kept| (kept.node.clone(), kept.clone()));
            by_node.collect()
        };
        let (mut zones, mut more) = (HashMap::new(), false);
        for served in self.tree.served("domains").await? {
            let known = old.get(&served.node);
            let kept = match known {
                Some(known) if known.changed == served.changed => known.clone(),
                _ if served.changed / 1000 >= now() / 1000 => {
                    more = true;
                    let Some(known) = known else { continue };
                    known.clone()
                }
                _ => {
                    let of = |kind| self.tree.records_for_strangers(&served.node, kind);
                    let domain = of("domain").await?;
                    let (servers, records) = (of("server").await?, of("record").await?);
                    let zone = domain
                        .first()
                        .map(|it| Zone::of(it, &servers, &records, served.changed));
                    let Some(Ok(zone)) = zone else { continue };
                    Kept {
                        node: served.node,
                        changed: served.changed,
                        zone: Arc::new(zone),
                    }
                }
            };
            // If there are two, the one that was made first answers.
            zones.entry(kept.zone.name.clone()).or_insert(kept);
        }
        Ok((zones, more))
    }

    fn of(&self, zone: &Zone) -> Option<Kept> {
        let zones = self.zones.read().unwrap_or_else(PoisonError::into_inner);
        zones.get(&zone.name).cloned()
    }
}

/// The key of one domain. It stays in the store, and only signs from there.
struct Key {
    tree: Tree,
    node: String,
    name: Name,
}

#[async_trait]
impl Signs for Key {
    fn name(&self) -> &Name {
        &self.name
    }
    async fn mac(&self, bytes: &[u8]) -> Answered<Vec<u8>> {
        let signed = self.tree.mac_for_door(&self.node, "key", bytes).await;
        let signed = signed.map_err(|e| Error::broken(e.to_string()))?;
        signed.ok_or_else(|| Error::not_found("the key"))
    }
}

#[async_trait]
impl Zones for Names {
    fn find(&self, name: &Name) -> Option<Arc<Zone>> {
        let zones = self.zones.read().unwrap_or_else(PoisonError::into_inner);
        let mut up = name.to_lowercase();
        while !up.is_root() {
            if let Some(kept) = zones.get(&up) {
                let good = kept.zone.until.is_none_or(|until| now() < until);
                return good.then(|| kept.zone.clone());
            }
            up = up.base_name();
        }
        None
    }

    async fn key(&self, zone: &Zone) -> Option<Box<dyn Signs>> {
        // A copy is not passed on any further.
        let name = zone.key.clone().filter(|_| !zone.is_copy)?;
        let (tree, node) = (self.tree.clone(), self.of(zone)?.node);
        Some(Box::new(Key { tree, node, name }))
    }

    fn changed(&self, zone: &Zone) {
        let Some(Kept { node, .. }) = self.of(zone) else {
            return;
        };
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let next = match looked.get(&node) {
            // One is on its way already.
            Some((_, true)) => return,
            Some((last, false)) => (*last + PAUSE).max(now),
            None => now,
        };
        looked.insert(node.clone(), (next, next > now));
        if next == now {
            return self.tree.run_soon(&node, "fetch");
        }
        let tree = self.tree.clone();
        tokio::spawn(async move {
            tokio::time::sleep_until(next.into()).await;
            tree.run_soon(&node, "fetch");
        });
    }
}
