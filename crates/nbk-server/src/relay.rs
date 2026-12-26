//! A way through this server for a call, when two people cannot reach each other
//! directly because they are in different networks. Browsers call it a TURN
//! server. It is off unless whoever runs the server turns it on.
//!
//! - Only whoever is in a call right now can use it, with a name and a password
//!   made for that call. The core is asked before every packet, so whoever is out
//!   there is out here at the same moment, in both directions.
//! - It passes packets from one person in a call to another, inside this program,
//!   and has no socket for anything else. The addresses it gives out are made up.
//!   So nobody can use it to reach something in the network it stands in.
//! - What it passes on is encrypted from browser to browser. It could not listen
//!   if it wanted to.
//! - Whoever has not said who they are only hears that they have to, and only while
//!   there is a call. There is a limit to how often that is said and to how many,
//!   because each of them takes memory, and the address may not even be theirs.

use nbk_core::{CallNow, Relay as Told, Seat};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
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
/// How often to forget people who have left. They are out before that.
const LOOKS: Duration = Duration::from_secs(1);
/// The address everybody has in here. It is one for examples, and leads nowhere.
const HERE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
const FIRST: u16 = 20_000;
/// How many places there are. Everybody needs a few for each of the others.
const MOST: usize = 4000;
/// How many of them one screen gets, so that nobody takes them all.
const EACH: usize = 100;
/// How many strangers hear in one [`LOOKS`] that they have to say who they are. A
/// browser asks once for each connection.
const ANSWERS: usize = 200;
/// How many strangers there can be at a time. The server of the protocol keeps
/// something about each, and never forgets one.
const STRANGERS: usize = 100_000;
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
    /// Everybody who was told how to get in, by name, and which place in a call
    /// that is for.
    told: Mutex<HashMap<String, Seat>>,
    /// Whether there are some that the exchange has not met.
    new: AtomicBool,
}

/// Whether somebody is in a call at this moment. See
/// [`is_in_call`](nbk_core::Accounts::is_in_call).
pub(crate) type Present = Arc<dyn Fn(&Seat) -> bool + Send + Sync>;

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
        let (told, new) = (Mutex::default(), AtomicBool::new(false));
        Ok(Self {
            urls: vec![format!("turn:{host}:{port}?transport=udp")],
            port,
            guests: Arc::new(Guests { secret, told, new }),
        })
    }

    /// Starts to pass on, until the answer is dropped.
    pub(crate) async fn open(&self, present: Present) -> io::Result<Passing> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, self.port)).await?;
        let mut exchange = Exchange::new(self.port, self.guests.clone(), present);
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

    /// The way in for one screen in a call.
    pub(crate) fn told(&self, call: &CallNow, screen: &str) -> Told {
        let mut hash = Sha256::new();
        hash.update(call.id.as_bytes());
        hash.update([0]);
        hash.update(screen.as_bytes());
        let username = crate::door::hex(&hash.finalize()[..16]);
        let credential = self.guests.password(&username);
        let seat = Seat {
            node: call.r#ref.node.clone(),
            call: call.id.clone(),
            screen: screen.to_owned(),
        };
        if hold(&self.guests.told)
            .insert(username.clone(), seat)
            .is_none()
        {
            self.guests.new.store(true, Ordering::Release);
        }
        Told {
            urls: self.urls.clone(),
            username,
            credential,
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
    present: Present,
    /// Who sends from where, by the name they gave.
    people: HashMap<SocketAddr, String>,
    /// The names the server knows, by their hash. It never forgets one by itself.
    known: HashMap<[u8; 32], String>,
    /// How many strangers may still be answered, before the next look and at all.
    answers: usize,
    strangers: usize,
    /// Whether the server knows anybody, also from before.
    met: bool,
    /// Where whoever has a place in here really is.
    places: HashMap<u16, SocketAddr>,
    last: u16,
    began: Instant,
}

impl Exchange {
    fn new(port: u16, guests: Arc<Guests>, present: Present) -> Self {
        let listens = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
        Self {
            server: TurnServer::new(TransportType::Udp, listens, REALM.into()),
            listens,
            guests,
            present,
            people: HashMap::new(),
            known: HashMap::new(),
            answers: ANSWERS,
            strangers: STRANGERS,
            met: false,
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
        // Their first packet can be here before the next look.
        if self.guests.new.swap(false, Ordering::Acquire) {
            self.meet();
        }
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

    /// Whether somebody with this name is in a call right now.
    fn is_in(&self, name: &str) -> bool {
        let told = hold(&self.guests.told);
        told.get(name).is_some_and(|seat| (self.present)(seat))
    }

    /// Whether to listen to it at all. Everything is for people who are in a call at
    /// this moment, whatever they were allowed before.
    fn may(&mut self, bytes: &[u8], from: SocketAddr) -> bool {
        if let Ok(message) = Message::from_bytes(bytes)
            && message.class() == MessageClass::Request
        {
            // Browsers say their name. Newer programs may send a hash of it.
            let hash = message.attribute::<Userhash>().ok();
            let name = match (message.attribute::<Username>(), &hash) {
                (Ok(name), _) => Some(name.username().to_owned()),
                (Err(_), Some(hash)) => self.known.get(hash.hash()).cloned(),
                (Err(_), None) => return self.may_ask(from),
            };
            let Some(name) = name.filter(|name| self.is_in(name)) else {
                return false;
            };
            // If the password is wrong, the server gives them no place, and
            // without one there is nothing to send from.
            if !self.is_here(from) {
                self.people.insert(from, name);
            }
            return true;
        }
        self.is_here(from)
    }

    /// Whether to tell somebody who has not said their name that they have to.
    fn may_ask(&mut self, from: SocketAddr) -> bool {
        if self.people.contains_key(&from) {
            return self.is_here(from);
        }
        if self.answers == 0 || self.strangers == 0 || self.known.is_empty() {
            return false;
        }
        self.answers -= 1;
        self.strangers -= 1;
        true
    }

    fn is_here(&self, at: SocketAddr) -> bool {
        self.people.get(&at).is_some_and(|name| self.is_in(name))
    }

    /// Makes everybody known to the server who was told how to get in, and forgets
    /// whoever is in no call any more.
    fn meet(&mut self) {
        let mut told = hold(&self.guests.told);
        told.retain(|_, seat| (self.present)(seat));
        self.known.retain(|_, name| told.contains_key(name));
        if self.known.len() == told.len() {
            return;
        }
        for name in told.keys() {
            let hash = Userhash::compute(name, REALM);
            if self.known.insert(hash, name.clone()).is_none() {
                let password = self.guests.password(name);
                self.server.add_user(name.clone(), password);
                self.met = true;
            }
        }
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
        let who = self.people.get(&client);
        let mine = |at: &&SocketAddr| self.people.get(at) == who;
        if self.places.len() >= MOST || self.places.values().filter(mine).count() >= EACH {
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
        self.meet();
        self.answers = ANSWERS;
        let mut people = std::mem::take(&mut self.people);
        people.retain(|_, name| self.is_in(name));
        self.people = people;
        // Nobody sends anything, and nobody will or too many asked. So this is the
        // moment to forget all of them.
        let over = self.known.is_empty() && self.met;
        if self.people.is_empty() && (over || self.strangers == 0) {
            let (guests, present) = (self.guests.clone(), self.present.clone());
            let last = self.last;
            *self = Self::new(self.listens.port(), guests, present);
            self.last = last;
            self.meet();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use turn_client_proto::api::{TurnClientApi, TurnConfig, TurnEvent, TurnRecvRet};
    use turn_client_proto::stun::auth::Feature;
    use turn_client_proto::types::TurnCredentials;
    use turn_client_proto::udp::TurnClientUdp;

    const NOW: nbk_core::Time = 1_798_128_000_000;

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

    fn seat(screen: &str) -> Seat {
        let call = call("c1");
        Seat {
            node: call.r#ref.node,
            call: call.id,
            screen: screen.into(),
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
        /// Who is in a call, as the core knows it.
        seats: Arc<Mutex<HashSet<Seat>>>,
        exchange: Exchange,
        browsers: Vec<Browser>,
        /// What was sent to somebody who is no browser here.
        lost: Vec<SocketAddr>,
    }

    impl Stage {
        fn new() -> Self {
            let relay = Relay::new("calls.example.org:3478").expect("an address");
            let seats = Arc::new(Mutex::new(HashSet::new()));
            let in_it = seats.clone();
            let present: Present = Arc::new(move |seat| hold(&in_it).contains(seat));
            Self {
                exchange: Exchange::new(relay.port, relay.guests.clone(), present),
                relay,
                seats,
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
            hold(&self.seats).insert(seat(screen));
            self.relay.told(&call("c1"), screen)
        }

        /// The core takes them out. Nobody tells the relay.
        fn leaves(&self, screen: &str) {
            assert!(hold(&self.seats).remove(&seat(screen)));
        }

        /// What somebody hears who does not say who they are.
        fn asks(&mut self, port: u16) -> usize {
            let from = SocketAddr::from(([203, 0, 113, 9], port));
            // Asking for a place, without a name.
            let mut ask = [0; 20];
            ask[1] = 3;
            ask[4..8].copy_from_slice(b"\x21\x12\xa4\x42");
            let mut out = Vec::new();
            self.exchange.take(&ask, from, &mut out);
            out.len()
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
        stage.leaves("s3");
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

        // No time goes by here, and nothing is tidied up.
        stage.leaves("s1");
        stage.say(one, at_two, "still here");
        stage.say(two, at_one, "are you?");
        assert_eq!(stage.browsers[two].heard.len(), 1);
        assert!(stage.browsers[one].heard.is_empty());
        // Once nobody is left, nothing is.
        stage.leaves("s2");
        stage.exchange.tidy(&mut Vec::new());
        let exchange = &stage.exchange;
        assert!(exchange.known.is_empty() && exchange.places.is_empty() && !exchange.met);
        assert!(hold(&stage.relay.guests.told).is_empty());
    }

    #[test]
    fn whoever_was_sent_away_does_not_come_back_with_the_same_password() {
        let mut stage = Stage::new();
        let told = [stage.told("s1"), stage.told("s2")];
        let (one, two) = (stage.come(&told[0]), stage.come(&told[1]));
        let at_two = stage.browsers[two].place.expect("a place");
        stage.allow(one, HERE);
        stage.allow(two, HERE);
        stage.leaves("s1");
        let again = stage.come(&told[0]);
        assert_eq!(stage.browsers[again].place, None);
        // The same person in the next call is somebody else to the relay.
        stage.say(again, at_two, "me again");
        assert!(stage.browsers[two].heard.is_empty());
    }

    #[test]
    fn strangers_hear_nothing_without_a_call_and_not_much_with_one() {
        let mut stage = Stage::new();
        assert_eq!(stage.asks(1), 0, "there is no call");
        assert_eq!(stage.exchange.strangers, STRANGERS);
        stage.told("s1");
        let heard: usize = (0..1000).map(|port| stage.asks(1000 + port)).sum();
        assert_eq!(heard, ANSWERS);
        // The next second, somebody who belongs here still gets in.
        stage.exchange.tidy(&mut Vec::new());
        let told = stage.told("s2");
        let two = stage.come(&told);
        assert!(stage.browsers[two].place.is_some());

        // Too many at all. While somebody needs the place nobody is forgotten.
        stage.exchange.strangers = 0;
        stage.exchange.tidy(&mut Vec::new());
        assert_eq!((stage.asks(1), stage.exchange.strangers), (0, 0));
        assert!(!stage.exchange.places.is_empty());
        stage.leaves("s2");
        stage.exchange.tidy(&mut Vec::new());
        assert_eq!(stage.exchange.strangers, STRANGERS);
        assert_eq!(stage.asks(1), 1);
    }

    #[test]
    fn nobody_takes_every_place() {
        let mut stage = Stage::new();
        let (greedy, late) = (stage.told("s1"), stage.told("s2"));
        for _ in 0..EACH + 5 {
            stage.come(&greedy);
        }
        assert_eq!(stage.exchange.places.len(), EACH);
        let late = stage.come(&late);
        assert!(stage.browsers[late].place.is_some());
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
