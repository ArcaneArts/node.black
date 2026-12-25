//! A way through this server for a call, when two people cannot reach each other
//! directly because they are in different networks. Browsers call it a TURN
//! server. It is off unless whoever runs the server turns it on.
//!
//! - Only whoever is in a call right now can use it, with a name and a password
//!   made for that call. Once they are out, the password stops working.
//! - It passes packets from one person in a call to another, inside this program,
//!   and has no socket for anything else. The addresses it gives out are made up.
//!   So nobody can use it to reach something in the network it stands in.
//! - What it passes on is encrypted from browser to browser. It could not listen
//!   if it wanted to.

use async_trait::async_trait;
use nbk_core::{CallNow, Relay as Told, Time};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{Notify, mpsc};
use turn::auth::{AuthHandler, generate_auth_key};
use turn::relay::RelayAddressGenerator;
use turn::server::Server;
use turn::server::config::{ConnConfig, ServerConfig};
use webrtc_util::Conn;

type Passed<T> = Result<T, webrtc_util::Error>;

const REALM: &str = "node.black";
/// How long a password works after somebody last said that they are in the call.
/// They say so every few seconds.
const WORKS: Duration = Duration::from_secs(90);
/// The address everybody has in here. It is one for examples, and leads nowhere.
const HERE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
const FIRST: u16 = 20_000;
/// How many people can be reached here at once. Everybody needs a few for each of
/// the others.
const MOST: usize = 4000;
/// How many packets wait for one of them. More are lost, as on any network.
const WAITING: usize = 256;

/// What people are told, and who may come in.
pub struct Relay {
    urls: Vec<String>,
    port: u16,
    guests: Arc<Guests>,
}

struct Guests {
    /// Makes the passwords. Gone when the program ends, and with it everybody who
    /// used one.
    secret: String,
    /// Who said when that they are in a call.
    seen: Mutex<HashMap<String, Instant>>,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Relay {
    /// `address` is where others reach this computer, such as
    /// `calls.example.org:3478`. It listens on that port, for UDP, once
    /// [`open`](Relay::open) is called.
    pub fn new(address: &str) -> Result<Self, String> {
        let wrong = || format!("{address} is no address with a port, such as 203.0.113.5:3478");
        let (host, port) = address.rsplit_once(':').ok_or_else(wrong)?;
        let port: u16 = port.parse().map_err(|_| wrong())?;
        let fine = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
        if host.is_empty() || port == 0 || !host.chars().all(fine) {
            return Err(wrong());
        }
        let secret = crate::door::random_id().map_err(|e| e.to_string())?;
        let seen = Mutex::default();
        Ok(Self {
            urls: vec![format!("turn:{host}:{port}?transport=udp")],
            port,
            guests: Arc::new(Guests { secret, seen }),
        })
    }

    /// Starts to pass on. It ends with the runtime.
    pub(crate) async fn open(&self) -> io::Result<Server> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, self.port)).await?;
        let config = ServerConfig {
            conn_configs: vec![ConnConfig {
                conn: Arc::new(socket),
                relay_addr_generator: Box::new(Switch::default()),
            }],
            realm: REALM.into(),
            auth_handler: self.guests.clone(),
            channel_bind_timeout: Duration::ZERO,
            alloc_close_notify: None,
        };
        Server::new(config).await.map_err(io::Error::other)
    }

    /// The way in for one screen in a call that was just seen in it.
    pub(crate) fn told(&self, call: &CallNow, screen: &str, now: Time) -> Told {
        let mut hash = Sha256::new();
        hash.update(call.id.as_bytes());
        hash.update([0]);
        hash.update(screen.as_bytes());
        let username = crate::door::hex(&hash.finalize()[..16]);
        let credential = self.guests.password(&username);
        let mut seen = hold(&self.guests.seen);
        seen.retain(|_, at| at.elapsed() < WORKS);
        seen.insert(username.clone(), Instant::now());
        Told {
            urls: self.urls.clone(),
            username,
            credential,
            until: now + WORKS.as_millis() as Time,
        }
    }
}

impl Guests {
    fn password(&self, username: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(self.secret.as_bytes());
        hash.update(username.as_bytes());
        hash.update(self.secret.as_bytes());
        crate::door::hex(&hash.finalize())
    }
}

impl AuthHandler for Guests {
    fn auth_handle(
        &self,
        username: &str,
        realm: &str,
        _: SocketAddr,
    ) -> Result<Vec<u8>, turn::Error> {
        let seen = hold(&self.seen).get(username).copied();
        match seen {
            Some(at) if at.elapsed() < WORKS => {
                Ok(generate_auth_key(username, realm, &self.password(username)))
            }
            _ => Err(turn::Error::ErrFakeErr),
        }
    }
}

type Packet = (Vec<u8>, SocketAddr);

/// Where packets go from one to another.
#[derive(Default, Clone)]
struct Switch(Arc<Mutex<Ports>>);

#[derive(Default)]
struct Ports {
    open: HashMap<u16, mpsc::Sender<Packet>>,
    last: u16,
}

#[async_trait]
impl RelayAddressGenerator for Switch {
    fn validate(&self) -> Result<(), turn::Error> {
        Ok(())
    }

    fn supports_family(&self, use_ipv4: bool) -> bool {
        use_ipv4
    }

    async fn allocate_conn(
        &self,
        use_ipv4: bool,
        _: u16,
    ) -> Result<(Arc<dyn Conn + Send + Sync>, SocketAddr), turn::Error> {
        if !use_ipv4 {
            return Err(turn::Error::ErrInvalidRequestedFamilyValue);
        }
        let mut ports = hold(&self.0);
        if ports.open.len() >= MOST {
            return Err(turn::Error::Other("everything is in use".into()));
        }
        let mut port = ports.last.max(FIRST - 1);
        loop {
            port = port.checked_add(1).unwrap_or(FIRST);
            if !ports.open.contains_key(&port) {
                break;
            }
        }
        ports.last = port;
        let (to, comes) = mpsc::channel(WAITING);
        ports.open.insert(port, to);
        let port = Port {
            at: SocketAddr::new(HERE, port),
            switch: self.clone(),
            comes: tokio::sync::Mutex::new(comes),
            closed: Notify::new(),
        };
        let at = port.at;
        Ok((Arc::new(port), at))
    }
}

/// Where one person can be reached in here.
struct Port {
    at: SocketAddr,
    switch: Switch,
    comes: tokio::sync::Mutex<mpsc::Receiver<Packet>>,
    closed: Notify,
}

impl Port {
    fn shut(&self) {
        hold(&self.switch.0).open.remove(&self.at.port());
        self.closed.notify_waiters();
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        self.shut();
    }
}

#[async_trait]
impl Conn for Port {
    async fn connect(&self, _: SocketAddr) -> Passed<()> {
        Err(webrtc_util::Error::ErrClosedListener)
    }

    async fn recv(&self, buf: &mut [u8]) -> Passed<usize> {
        Ok(self.recv_from(buf).await?.0)
    }

    async fn recv_from(&self, buf: &mut [u8]) -> Passed<(usize, SocketAddr)> {
        let mut comes = self.comes.lock().await;
        // Its own sender goes away when it is closed.
        let (bytes, from) = comes
            .recv()
            .await
            .ok_or(webrtc_util::Error::ErrBufferClosed)?;
        let len = bytes.len().min(buf.len());
        buf[..len].copy_from_slice(&bytes[..len]);
        Ok((len, from))
    }

    async fn send(&self, _: &[u8]) -> Passed<usize> {
        Err(webrtc_util::Error::ErrClosedListener)
    }

    async fn send_to(&self, buf: &[u8], target: SocketAddr) -> Passed<usize> {
        // Anywhere else is nowhere. The sender hears nothing of it, as on any
        // network.
        if target.ip() == HERE {
            let to = hold(&self.switch.0).open.get(&target.port()).cloned();
            if let Some(to) = to {
                let _ = to.try_send((buf.to_vec(), self.at));
            }
        }
        Ok(buf.len())
    }

    fn local_addr(&self) -> Passed<SocketAddr> {
        Ok(self.at)
    }

    fn remote_addr(&self) -> Option<SocketAddr> {
        None
    }

    async fn close(&self) -> Passed<()> {
        self.shut();
        Ok(())
    }

    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }
}
