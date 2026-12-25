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

use nbk_core::{CallNow, Relay as Told, Time};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fmt, io};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use turn_server_proto::api::{
    SocketAllocateError, TcpConnectError, TurnServerApi, TurnServerPollRet,
};
use turn_server_proto::server::TurnServer;
use turn_server_proto::stun::agent::Transmit;
use turn_server_proto::types::stun::attribute::{Userhash, Username};
use turn_server_proto::types::stun::message::{Message, MessageClass};
use turn_server_proto::types::{AddressFamily, Instant as Moment, TransportType};

const REALM: &str = "node.black";
/// How long a password works after somebody last said that they are in the call.
/// They say so every few seconds.
const WORKS: Duration = Duration::from_secs(90);
/// How often to look for people who have left.
const LOOKS: Duration = Duration::from_secs(1);
/// The address everybody has in here. It is one for examples, and leads nowhere.
const HERE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
const FIRST: u16 = 20_000;
/// How many places there are. Everybody needs a few for each of the others.
const MOST: usize = 4000;
/// The largest packet there can be.
const LARGEST: usize = 65_535;

/// What people are told, and who may come in.
#[derive(Clone)]
pub struct Relay {
    urls: Vec<String>,
    port: u16,
    guests: Arc<Guests>,
}

/// Without the secret.
impl fmt::Debug for Relay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Relay")
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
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
    /// `calls.example.org:3478`. It listens on that port, for UDP, once the doors
    /// are open.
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

    /// Starts to pass on, until the answer is dropped.
    pub(crate) async fn open(&self) -> io::Result<Passing> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, self.port)).await?;
        let mut exchange = Exchange::new(self.port, self.guests.clone());
        Ok(Passing(tokio::spawn(async move {
            let mut look = tokio::time::interval(LOOKS);
            let mut bytes = vec![0; LARGEST];
            let mut out = Vec::new();
            loop {
                tokio::select! {
                    came = socket.recv_from(&mut bytes) => match came {
                        Ok((len, from)) => exchange.take(&bytes[..len], from, &mut out),
                        // Somebody could not be reached. That is about one packet
                        // from before, and not about the socket.
                        Err(_) => continue,
                    },
                    _ = look.tick() => exchange.tidy(&mut out),
                }
                for (bytes, to) in out.drain(..) {
                    // What cannot be sent is lost, as on any network.
                    let _ = socket.send_to(&bytes, to).await;
                }
            }
        })))
    }

    /// The way in for one screen in a call that was just seen in it.
    pub(crate) fn told(&self, call: &CallNow, screen: &str) -> Told {
        let mut hash = Sha256::new();
        hash.update(call.id.as_bytes());
        hash.update([0]);
        hash.update(screen.as_bytes());
        let username = crate::door::hex(&hash.finalize()[..16]);
        let credential = self.guests.password(&username);
        hold(&self.guests.seen).insert(username.clone(), Instant::now());
        let until = SystemTime::now() + WORKS;
        let until = until.duration_since(UNIX_EPOCH).unwrap_or_default();
        Told {
            urls: self.urls.clone(),
            username,
            credential,
            until: Time::try_from(until.as_millis()).unwrap_or(Time::MAX),
        }
    }
}

/// While this is there, calls are passed on.
pub(crate) struct Passing(JoinHandle<()>);

impl Drop for Passing {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Guests {
    fn is_in(&self, name: &str) -> bool {
        let seen = hold(&self.seen);
        seen.get(name).is_some_and(|at| at.elapsed() < WORKS)
    }

    /// The name that somebody sent a hash of.
    fn behind(&self, hash: &[u8; 32]) -> Option<String> {
        let seen = hold(&self.seen);
        let mut names = seen.keys();
        names
            .find(|name| Userhash::compute(name, REALM) == *hash)
            .cloned()
    }

    fn password(&self, username: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(self.secret.as_bytes());
        hash.update(username.as_bytes());
        hash.update(self.secret.as_bytes());
        crate::door::hex(&hash.finalize())
    }
}

type Out = Vec<(Vec<u8>, SocketAddr)>;

/// Takes packets from one person to another. It has no socket. What has to go out
/// is given back.
struct Exchange {
    /// Knows the protocol.
    server: TurnServer,
    listens: SocketAddr,
    guests: Arc<Guests>,
    /// Who sends from where, by the name they showed the password for.
    people: HashMap<SocketAddr, String>,
    /// The names the server knows. It never forgets one by itself.
    known: HashSet<String>,
    /// Where whoever has a place in here really is.
    places: HashMap<u16, SocketAddr>,
    last: u16,
    began: Instant,
}

impl Exchange {
    fn new(port: u16, guests: Arc<Guests>) -> Self {
        let listens = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
        Self {
            server: TurnServer::new(TransportType::Udp, listens, REALM.into()),
            listens,
            guests,
            people: HashMap::new(),
            known: HashSet::new(),
            places: HashMap::new(),
            last: FIRST - 1,
            began: Instant::now(),
        }
    }

    fn now(&self) -> Moment {
        let since = self.began.elapsed().as_nanos();
        Moment::from_nanos(i64::try_from(since).unwrap_or(i64::MAX))
    }

    /// Something that arrived from outside.
    fn take(&mut self, bytes: &[u8], from: SocketAddr, out: &mut Out) {
        if !self.may(bytes, from) {
            return;
        }
        let came = Transmit::new(bytes, TransportType::Udp, from, self.listens);
        let next = self.server.recv(came, self.now()).map(|next| next.build());
        if let Some(next) = next {
            self.pass(next, out);
        }
        self.work(out);
    }

    /// Whether to listen to it at all. Whoever does not say who they are only
    /// gets to hear that they have to. The rest is for people who are in a call at
    /// this moment, whatever they were allowed before.
    fn may(&mut self, bytes: &[u8], from: SocketAddr) -> bool {
        if let Ok(message) = Message::from_bytes(bytes)
            && message.class() == MessageClass::Request
        {
            // Browsers say their name. Newer programs may send a hash of it.
            let hash = message.attribute::<Userhash>().ok();
            let name = match message.attribute::<Username>() {
                Ok(name) => Some(name.username().to_owned()),
                Err(_) => match &hash {
                    None => return !self.people.contains_key(&from) || self.is_here(from),
                    Some(hash) => self.guests.behind(hash.hash()),
                },
            };
            let Some(name) = name.filter(|name| self.guests.is_in(name)) else {
                return false;
            };
            if self.known.insert(name.clone()) {
                let password = self.guests.password(&name);
                self.server.add_user(name.clone(), password);
            }
            // If the password is wrong, the server gives them no place, and
            // without one there is nothing to send from.
            self.people.insert(from, name);
            return true;
        }
        self.is_here(from)
    }

    fn is_here(&self, at: SocketAddr) -> bool {
        let name = self.people.get(&at);
        name.is_some_and(|name| self.guests.is_in(name))
    }

    /// Something the server wants to send. Either it goes out to somebody, or it
    /// goes from one place in here to another.
    fn pass(&mut self, it: Transmit<Vec<u8>>, out: &mut Out) {
        if it.from == self.listens {
            return out.push((it.data, it.to));
        }
        // Anywhere else is nowhere. Whoever sent it hears nothing, as on any
        // network.
        let to = self.places.get(&it.to.port()).copied();
        if it.to.ip() != HERE || !to.is_some_and(|to| self.is_here(to)) {
            return;
        }
        let there = Transmit::new(it.data, TransportType::Udp, it.from, it.to);
        let next = self.server.recv(there, self.now()).map(|next| next.build());
        if let Some(next) = next.filter(|next| next.from == self.listens) {
            out.push((next.data, next.to));
        }
    }

    /// Does what the server asks for: places for people, and taking them back.
    fn work(&mut self, out: &mut Out) {
        let now = self.now();
        loop {
            match self.server.poll(now) {
                TurnServerPollRet::WaitUntil(_) => break,
                TurnServerPollRet::AllocateSocket {
                    transport,
                    listen_addr,
                    client_addr,
                    allocation_transport,
                    family,
                } => {
                    let place = match (allocation_transport, family) {
                        (TransportType::Udp, AddressFamily::IPV4) => self.place(client_addr),
                        _ => Err(SocketAllocateError::AddressFamilyNotSupported),
                    };
                    self.server.allocated_socket(
                        transport,
                        listen_addr,
                        client_addr,
                        allocation_transport,
                        family,
                        place,
                        now,
                    );
                }
                TurnServerPollRet::SocketClose { listen_addr, .. } => {
                    self.places.remove(&listen_addr.port());
                }
                TurnServerPollRet::TcpConnect {
                    relayed_addr,
                    peer_addr,
                    listen_addr,
                    client_addr,
                } => self.server.tcp_connected(
                    relayed_addr,
                    peer_addr,
                    listen_addr,
                    client_addr,
                    Err(TcpConnectError::Forbidden),
                    now,
                ),
                TurnServerPollRet::TcpClose { .. } => {}
            }
        }
        while let Some(next) = self.server.poll_transmit(now) {
            self.pass(next, out);
        }
    }

    /// A place in here for somebody.
    fn place(&mut self, client: SocketAddr) -> Result<SocketAddr, SocketAllocateError> {
        if self.places.len() >= MOST {
            return Err(SocketAllocateError::InsufficientCapacity);
        }
        loop {
            self.last = self.last.checked_add(1).unwrap_or(FIRST);
            if !self.places.contains_key(&self.last) {
                break;
            }
        }
        self.places.insert(self.last, client);
        Ok(SocketAddr::new(HERE, self.last))
    }

    /// Forgets whoever has left, now and then.
    fn tidy(&mut self, out: &mut Out) {
        self.work(out);
        hold(&self.guests.seen).retain(|_, at| at.elapsed() < WORKS);
        let guests = &self.guests;
        self.people.retain(|_, name| guests.is_in(name));
        if self.people.is_empty() && !self.known.is_empty() {
            // Nobody is left, so this is the moment to forget all of them.
            let last = self.last;
            *self = Self::new(self.listens.port(), self.guests.clone());
            self.last = last;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use turn_client_proto::api::{TurnClientApi, TurnConfig, TurnEvent, TurnRecvRet};
    use turn_client_proto::stun::auth::Feature;
    use turn_client_proto::types::TurnCredentials;
    use turn_client_proto::udp::TurnClientUdp;

    const NOW: Time = 1_798_128_000_000;

    fn call(id: &str) -> CallNow {
        CallNow {
            r#ref: "node:k29x".parse().expect("a ref"),
            id: id.into(),
            turn: 1,
            by: "sam".parse().expect("an ID"),
            started: NOW,
            rings: None,
            who: vec![],
            away: vec![],
        }
    }

    /// Somebody's browser, as far as the relay sees it.
    struct Browser {
        at: SocketAddr,
        client: TurnClientUdp,
        /// Its place in the relay.
        place: Option<SocketAddr>,
        heard: Vec<(Vec<u8>, SocketAddr)>,
    }

    struct Stage {
        relay: Relay,
        exchange: Exchange,
        browsers: Vec<Browser>,
        /// What was sent to somebody who is no browser here.
        lost: Vec<SocketAddr>,
    }

    impl Stage {
        fn new() -> Self {
            let relay = Relay::new("calls.example.org:3478").expect("an address");
            Self {
                exchange: Exchange::new(relay.port, relay.guests.clone()),
                relay,
                browsers: vec![],
                lost: vec![],
            }
        }

        /// Asks for a place, as somebody who was told how.
        fn come(&mut self, told: &Told) -> usize {
            let n = self.browsers.len();
            let at = SocketAddr::from(([198, 51, 100, 7], 4000 + n as u16));
            let credentials = TurnCredentials::new(&told.username, &told.credential);
            let mut config = TurnConfig::new(credentials);
            // Every other one says its name the way browsers do.
            if n.is_multiple_of(2) {
                config.set_anonymous_username(Feature::Disabled);
            }
            self.browsers.push(Browser {
                at,
                client: TurnClientUdp::allocate(at, self.exchange.listens, config),
                place: None,
                heard: vec![],
            });
            self.settle();
            n
        }

        /// Takes packets back and forth until nobody has anything to say.
        fn settle(&mut self) {
            for _ in 0..20 {
                // Whoever asks leaves a moment between two questions. So time goes
                // by here, and nobody has to wait for it.
                let earlier = self.exchange.began.checked_sub(Duration::from_millis(100));
                self.exchange.began = earlier.expect("a clock");
                let mut out = Vec::new();
                let now = self.exchange.now();
                for browser in &mut self.browsers {
                    let _ = browser.client.poll(now);
                    while let Some(next) = browser.client.poll_transmit(now) {
                        self.exchange.take(next.data.as_ref(), browser.at, &mut out);
                    }
                }
                self.exchange.tidy(&mut out);
                self.deliver(out);
            }
        }

        fn deliver(&mut self, out: Out) {
            let now = self.exchange.now();
            for (bytes, to) in out {
                let from = self.exchange.listens;
                let Some(browser) = self.browsers.iter_mut().find(|one| one.at == to) else {
                    self.lost.push(to);
                    continue;
                };
                let came = Transmit::new(bytes, TransportType::Udp, from, to);
                if let TurnRecvRet::PeerData(it) = browser.client.recv(came, now) {
                    browser.heard.push((it.data().to_vec(), it.peer));
                }
                while let Some(event) = browser.client.poll_event() {
                    if let TurnEvent::AllocationCreated(_, place) = event {
                        browser.place = Some(place);
                    }
                }
            }
        }

        fn allow(&mut self, who: usize, peer: IpAddr) {
            let now = self.exchange.now();
            let client = &mut self.browsers[who].client;
            let asked = client.create_permission(TransportType::Udp, peer, now);
            asked.expect("it is asked for");
            self.settle();
        }

        fn say(&mut self, who: usize, to: SocketAddr, what: &'static str) {
            let now = self.exchange.now();
            let browser = &mut self.browsers[who];
            let sent = browser
                .client
                .send_to(TransportType::Udp, to, what.as_bytes(), now);
            let mut out = Vec::new();
            if let Ok(Some(sent)) = sent {
                self.exchange.take(&sent.build().data, browser.at, &mut out);
            }
            self.deliver(out);
        }

        fn told(&self, screen: &str) -> Told {
            self.relay.told(&call("c1"), screen)
        }

        fn leaves(&self, told: &Told) {
            let long_ago = Instant::now().checked_sub(WORKS).expect("a clock");
            hold(&self.relay.guests.seen).insert(told.username.clone(), long_ago);
        }
    }

    #[test]
    fn an_address_has_a_port() {
        for wrong in [
            "",
            "example.org",
            ":3478",
            "example.org:0",
            "a b:1",
            "x:99999",
        ] {
            assert!(Relay::new(wrong).is_err(), "{wrong}");
        }
        let relay = Relay::new("calls.example.org:3478").expect("an address");
        assert_eq!(relay.urls, ["turn:calls.example.org:3478?transport=udp"]);
    }

    #[test]
    fn two_people_in_a_call_reach_each_other_and_nothing_else() {
        let mut stage = Stage::new();
        let (one, two) = (stage.told("s1"), stage.told("s2"));
        assert_ne!(one.username, two.username);
        assert_ne!(one.credential, two.credential);
        let (one, two) = (stage.come(&one), stage.come(&two));
        let place = |stage: &Stage, who: usize| stage.browsers[who].place.expect("a place");
        let (at_one, at_two) = (place(&stage, one), place(&stage, two));
        assert_eq!((at_one.ip(), at_two.ip()), (HERE, HERE));
        assert_ne!(at_one, at_two);

        // Both have to want it, as browsers do.
        stage.allow(one, HERE);
        stage.say(one, at_two, "too early");
        assert!(stage.browsers[two].heard.is_empty());
        stage.allow(two, HERE);
        stage.say(one, at_two, "hello");
        stage.say(two, at_one, "hello yourself");
        let heard = |stage: &Stage, who: usize| stage.browsers[who].heard.clone();
        assert_eq!(heard(&stage, two), [(b"hello".to_vec(), at_one)]);
        assert_eq!(heard(&stage, one), [(b"hello yourself".to_vec(), at_two)]);

        // Everything else in the world, and on this computer.
        for other in ["127.0.0.1:22", "10.0.0.1:80", "198.51.100.99:443"] {
            let other: SocketAddr = other.parse().expect("an address");
            stage.allow(one, other.ip());
            stage.say(one, other, "let me in");
        }
        stage.say(one, SocketAddr::new(HERE, 1), "nobody is there");
        assert_eq!(stage.lost, []);
    }

    #[test]
    fn whoever_is_in_no_call_gets_no_place() {
        let mut stage = Stage::new();
        let mut guessed = stage.told("s1");
        guessed.credential = "guessed".into();
        let mut made_up = stage.told("s2");
        made_up.username = "somebody".into();
        // The password was right once, and they have left since.
        let late = stage.told("s3");
        stage.leaves(&late);
        for told in [&guessed, &made_up, &late] {
            let who = stage.come(told);
            assert_eq!(stage.browsers[who].place, None, "{told:?}");
        }
        assert!(stage.exchange.places.is_empty());
    }

    #[test]
    fn whoever_leaves_is_cut_off_in_the_middle_of_it() {
        let mut stage = Stage::new();
        let told = [stage.told("s1"), stage.told("s2")];
        let (one, two) = (stage.come(&told[0]), stage.come(&told[1]));
        let at_one = stage.browsers[one].place.expect("a place");
        let at_two = stage.browsers[two].place.expect("a place");
        stage.allow(one, HERE);
        stage.allow(two, HERE);
        stage.say(one, at_two, "hello");
        assert_eq!(stage.browsers[two].heard.len(), 1);

        stage.leaves(&told[0]);
        stage.say(one, at_two, "still here");
        stage.say(two, at_one, "are you?");
        assert_eq!(stage.browsers[two].heard.len(), 1);
        assert!(stage.browsers[one].heard.is_empty());
        // Once nobody is left, nothing is.
        stage.leaves(&told[1]);
        stage.exchange.tidy(&mut Vec::new());
        assert!(stage.exchange.known.is_empty() && stage.exchange.places.is_empty());
    }

    #[test]
    fn nonsense_is_not_answered() {
        let mut stage = Stage::new();
        let from = SocketAddr::from(([198, 51, 100, 9], 5000));
        for bytes in [&b""[..], b"x", &[0x40, 0, 0, 4, 1, 2, 3, 4], &[0; 64]] {
            let mut out = Vec::new();
            stage.exchange.take(bytes, from, &mut out);
            assert_eq!(out, []);
        }
    }
}
