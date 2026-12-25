//! The name server: answers the whole world about our domains, over UDP and TCP.
//!
//! Anybody can ask, and over UDP anybody can write somebody else's address on a
//! question. So this is careful about three things:
//!
//! - **It only knows its own domains.** It never asks anybody else for somebody.
//!   Everything it does not look after gets a short no.
//! - **It is of no use to flood somebody.** An answer over UDP is small, and each
//!   network only gets so many of them. After that every other question gets an
//!   empty answer that says "ask over TCP", which a real one does, and nobody can
//!   do with a made-up address.
//! - **Nobody can fill it.** Connections are counted, by network too, and one that
//!   says nothing is closed.
//!
//! All of a domain at once is only for who can prove that they know the key.

use crate::signed::{self, Signs, Talk, refuse, signature, wants_all};
use crate::zone::Zone;
use hickory_proto::op::{Edns, Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::{DNSClass, Name, Record as Wire, RecordType};
use nbk_driver::async_trait;
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

/// The largest answer over UDP. More would be cut into pieces on the way, and
/// those get lost, or are of use to somebody.
const SMALL: u16 = 1232;
/// What everybody can take who does not say.
const LEAST: u16 = 512;
/// How large a message in a long answer gets, before the next one begins.
const PIECE: usize = 16 * 1024;

/// Who knows the domains.
#[async_trait]
pub trait Zones: Send + Sync + 'static {
    /// The domain that a name is in, the closest one if there are several.
    fn find(&self, name: &Name) -> Option<Arc<Zone>>;
    /// What signs for a domain, if all of it may be fetched with a key.
    async fn key(&self, zone: &Zone) -> Option<Box<dyn Signs>>;
    /// The time in seconds since 1970, for signatures that only hold for a moment.
    fn now(&self) -> u64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        since.map_or(0, |since| since.as_secs())
    }
    /// Somebody says that a domain changed where we fetch it from. Anybody could,
    /// so this only looks there sooner.
    fn changed(&self, zone: &Zone);
}

/// How much anybody gets.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Answers over UDP for one network, in a second.
    pub answers: f64,
    /// How many more it may have at once.
    pub burst: f64,
    /// Connections in all, and from one network.
    pub connections: usize,
    /// See above.
    pub each: usize,
    /// How long a connection may say nothing.
    pub silence: Duration,
    /// Questions on one connection.
    pub questions: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            answers: 50.0,
            burst: 200.0,
            connections: 256,
            each: 16,
            silence: Duration::from_secs(10),
            questions: 200,
        }
    }
}

/// The part of an address that belongs to one customer. Whoever has one address
/// usually has all of these.
fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(ip) => IpAddr::V4((ip.to_bits() & 0xffff_ff00).into()),
        IpAddr::V6(ip) => IpAddr::V6(Ipv6Addr::from_bits(ip.to_bits() & (!0 << 72))),
    }
}

/// What one network still gets.
struct Left {
    answers: f64,
    at: Instant,
    /// How many were turned away in a row.
    over: u32,
}

/// Counts answers for each network.
struct Fair {
    limits: Limits,
    left: Mutex<HashMap<IpAddr, Left>>,
}

/// What to do with a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fairly {
    Answer,
    /// Say that it takes a connection.
    Ask,
    Nothing,
}

/// How many networks are remembered. Whoever makes up more addresses than this
/// only makes us forget.
const NETWORKS: usize = 50_000;

impl Fair {
    fn new(limits: Limits) -> Self {
        Self {
            limits,
            left: Mutex::default(),
        }
    }

    fn ask(&self, ip: IpAddr, now: Instant) -> Fairly {
        // Nobody can write the address of this computer on something that comes
        // from outside, and what is on it asks for everybody behind it.
        if ip.to_canonical().is_loopback() {
            return Fairly::Answer;
        }
        let limits = self.limits;
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        if left.len() >= NETWORKS {
            let full = Duration::from_secs_f64(limits.burst / limits.answers);
            left.retain(|_, one| now.duration_since(one.at) < full);
            if left.len() >= NETWORKS {
                left.clear();
            }
        }
        let one = left.entry(network(ip)).or_insert(Left {
            answers: limits.burst,
            at: now,
            over: 0,
        });
        let more = now.duration_since(one.at).as_secs_f64() * limits.answers;
        one.answers = (one.answers + more).min(limits.burst);
        one.at = now;
        if one.answers >= 1.0 {
            one.answers -= 1.0;
            one.over = 0;
            return Fairly::Answer;
        }
        one.over = one.over.wrapping_add(1);
        match one.over % 2 {
            1 => Fairly::Ask,
            _ => Fairly::Nothing,
        }
    }
}

struct Server {
    zones: Arc<dyn Zones>,
    limits: Limits,
    fair: Fair,
    seats: Arc<Semaphore>,
    each: Mutex<HashMap<IpAddr, usize>>,
}

/// Answers for as long as this is awaited. Both are ports that somebody opened, on
/// the same number.
pub async fn serve(udp: UdpSocket, tcp: TcpListener, zones: Arc<dyn Zones>, limits: Limits) {
    let server = Arc::new(Server {
        zones,
        limits,
        fair: Fair::new(limits),
        seats: Arc::new(Semaphore::new(limits.connections)),
        each: Mutex::default(),
    });
    tokio::join!(server.packets(&udp), server.connections(&tcp));
}

impl Server {
    async fn packets(&self, udp: &UdpSocket) {
        let mut room = [0; 4096];
        loop {
            let Ok((long, from)) = udp.recv_from(&mut room).await else {
                // Such as word that somebody who asked is gone.
                tokio::time::sleep(Duration::from_millis(1)).await;
                continue;
            };
            let fairly = self.fair.ask(from.ip(), Instant::now());
            if fairly == Fairly::Nothing {
                continue;
            }
            if let Some(answer) = self.packet(&room[..long], fairly) {
                let _ = udp.send_to(&answer, from).await;
            }
        }
    }

    /// The answer to one question over UDP, if it gets one.
    fn packet(&self, bytes: &[u8], fairly: Fairly) -> Option<Vec<u8>> {
        let asked = match read(bytes) {
            Asked::Question(asked) => asked,
            Asked::Wrong(answer) => return answer,
        };
        let room = asked.edns.as_ref().map_or(LEAST, Edns::max_payload);
        let room = room.clamp(LEAST, SMALL);
        let mut answer = self.answer(&asked);
        let kind = asked.queries[0].query_type();
        if fairly == Fairly::Ask || wants_all(kind) {
            // Nothing in it, so it is no larger than the question.
            answer = begin(&asked);
            answer.metadata.truncation = true;
        }
        fit(answer, room)
    }

    async fn connections(self: &Arc<Self>, tcp: &TcpListener) {
        loop {
            let Ok((stream, from)) = tcp.accept().await else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let Some(seat) = self.enter(from) else {
                continue;
            };
            let server = self.clone();
            tokio::spawn(async move {
                let _ = server.talk(stream).await;
                drop(seat);
            });
        }
    }

    /// A place for one connection, if there is one left.
    fn enter(self: &Arc<Self>, from: SocketAddr) -> Option<Seat> {
        let all = self.seats.clone().try_acquire_owned().ok()?;
        let network = network(from.ip());
        let mut each = self.each.lock().unwrap_or_else(PoisonError::into_inner);
        let here = each.entry(network).or_default();
        if *here >= self.limits.each {
            return None;
        }
        *here += 1;
        Some(Seat {
            server: self.clone(),
            network,
            _all: all,
        })
    }

    async fn talk(&self, mut stream: TcpStream) -> io::Result<()> {
        let _ = stream.set_nodelay(true);
        for _ in 0..self.limits.questions {
            let bytes = timeout(self.limits.silence, async {
                let long = stream.read_u16().await?;
                let mut bytes = vec![0; long.into()];
                stream.read_exact(&mut bytes).await?;
                Ok::<_, io::Error>(bytes)
            });
            let bytes = bytes.await??;
            let asked = match read(&bytes) {
                Asked::Question(asked) => asked,
                Asked::Wrong(Some(answer)) => {
                    self.send(&mut stream, &answer).await?;
                    continue;
                }
                Asked::Wrong(None) => return Ok(()),
            };
            if wants_all(asked.queries[0].query_type()) {
                self.all(&mut stream, &asked, &bytes).await?;
                continue;
            }
            let answer = match signature(&bytes) {
                Ok(Some(sig)) => self.signed(&asked, &bytes, &sig).await,
                _ => fit(self.answer(&asked), u16::MAX),
            };
            match answer {
                Some(answer) => self.send(&mut stream, &answer).await?,
                None => return Ok(()),
            }
        }
        Ok(())
    }

    /// An ordinary question from another name server, which wants to be sure who
    /// answers.
    async fn signed(
        &self,
        asked: &Message,
        bytes: &[u8],
        sig: &signed::Signature,
    ) -> Option<Vec<u8>> {
        let answer = self.answer(asked);
        let zone = self.zones.find(asked.queries[0].name())?;
        let Some(key) = self.zones.key(&zone).await else {
            return no(
                asked,
                sig,
                hickory_proto::rr::rdata::tsig::TsigError::BadKey,
            );
        };
        let mut talk = Talk::new(&*key);
        match talk.check(bytes, sig, self.zones.now()).await {
            Ok(()) => talk.sign(&answer, self.zones.now()).await.ok(),
            Err(why) => no(asked, sig, why),
        }
    }

    async fn send(&self, stream: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
        let long = u16::try_from(bytes.len()).map_err(io::Error::other)?;
        let all = [&long.to_be_bytes()[..], bytes].concat();
        timeout(self.limits.silence, stream.write_all(&all)).await?
    }

    /// All of a domain, for who knows the key. Everybody else hears no, and not
    /// whether there would be a way.
    async fn all(&self, stream: &mut TcpStream, asked: &Message, bytes: &[u8]) -> io::Result<()> {
        let question = &asked.queries[0];
        let refused = || {
            let mut answer = begin(asked);
            answer.metadata.response_code = ResponseCode::Refused;
            answer.to_vec().map_err(io::Error::other)
        };
        let zone = self.zones.find(question.name());
        let zone = zone.filter(|zone| zone.name == *question.name());
        let sig = signature(bytes).ok().flatten();
        let (Some(zone), Some(sig)) = (zone, sig) else {
            return self.send(stream, &refused()?).await;
        };
        let key = self.zones.key(&zone).await;
        let Some(key) = key else {
            return self.send(stream, &refused()?).await;
        };
        let mut talk = Talk::new(&*key);
        if let Err(why) = talk.check(bytes, &sig, self.zones.now()).await {
            let answer = no(asked, &sig, why).ok_or(io::ErrorKind::InvalidData)?;
            return self.send(stream, &answer).await;
        }
        let known = asked.authorities.first();
        let known = known.and_then(|one| match &one.data {
            hickory_proto::rr::RData::SOA(soa) => Some(soa.serial),
            _ => None,
        });
        let start = zone.start();
        let mut all = vec![start.clone()];
        // Whoever has this one already gets only its number.
        if question.query_type() == RecordType::AXFR || known != Some(zone.serial()) {
            all.extend(zone.rest().cloned());
            all.push(start);
        }
        let mut answer = begin(asked);
        answer.metadata.authoritative = true;
        let mut long = 0;
        let last = all.len() - 1;
        for (n, one) in all.into_iter().enumerate() {
            long += 32 + size(&one);
            answer.answers.push(one);
            if long < PIECE && n != last {
                continue;
            }
            let bytes = talk.sign(&answer, self.zones.now()).await;
            let bytes = bytes.map_err(io::Error::other)?;
            self.send(stream, &bytes).await?;
            answer.answers.clear();
            answer.queries.clear();
            long = 0;
        }
        Ok(())
    }

    /// The answer to a question, whatever it takes to send it.
    fn answer(&self, asked: &Message) -> Message {
        let mut answer = begin(asked);
        let question = &asked.queries[0];
        let zone = self.zones.find(question.name());
        if asked.metadata.op_code == OpCode::Notify {
            // The answer is the same whether we fetch it or not.
            if let Some(zone) = zone.filter(|zone| zone.name == *question.name()) {
                if zone.is_copy {
                    self.zones.changed(&zone);
                }
                answer.metadata.authoritative = true;
                return answer;
            }
            answer.metadata.response_code = ResponseCode::Refused;
            return answer;
        }
        let fits = [DNSClass::IN, DNSClass::ANY].contains(&question.query_class());
        let Some(zone) = zone.filter(|_| fits) else {
            // Not ours. Anything longer would be of use to somebody.
            answer.metadata.response_code = ResponseCode::Refused;
            return answer;
        };
        let reply = zone.answer(question.name(), question.query_type());
        answer.metadata.response_code = reply.code;
        answer.metadata.authoritative = reply.ours;
        answer.answers = reply.answers;
        answer.authorities = reply.about;
        answer.additionals = reply.more;
        answer
    }
}

fn no(
    asked: &Message,
    sig: &signed::Signature,
    why: hickory_proto::rr::rdata::tsig::TsigError,
) -> Option<Vec<u8>> {
    let mut answer = begin(asked);
    answer.metadata.response_code = ResponseCode::NotAuth;
    refuse(&answer, sig, why).ok()
}

/// Roughly how long a record is on the wire.
fn size(one: &Wire) -> usize {
    use hickory_proto::serialize::binary::{BinEncodable, BinEncoder};
    let mut bytes = Vec::new();
    let _ = one.emit(&mut BinEncoder::new(&mut bytes));
    bytes.len()
}

/// A connection that counts.
struct Seat {
    server: Arc<Server>,
    network: IpAddr,
    _all: OwnedSemaphorePermit,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let each = self.server.each.lock();
        let mut each = each.unwrap_or_else(PoisonError::into_inner);
        if let Some(here) = each.get_mut(&self.network) {
            *here -= 1;
            if *here == 0 {
                each.remove(&self.network);
            }
        }
    }
}

enum Asked {
    /// One question that makes sense.
    Question(Box<Message>),
    /// What to say to anything else, or nothing at all.
    Wrong(Option<Vec<u8>>),
}

/// Reads what somebody sent.
fn read(bytes: &[u8]) -> Asked {
    // Too short to answer, or an answer itself. Two servers that answer each
    // other's answers would never stop.
    if bytes.len() < 12 || bytes[2] & 0x80 != 0 {
        return Asked::Wrong(None);
    }
    let say = |code| {
        let op = OpCode::from_u8(bytes[2] >> 3 & 0xf);
        let id = u16::from_be_bytes([bytes[0], bytes[1]]);
        let answer = Message::error_msg(id, op, code);
        Asked::Wrong(answer.to_vec().ok())
    };
    let Ok(message) = Message::from_vec(bytes) else {
        return say(ResponseCode::FormErr);
    };
    if message.metadata.message_type != MessageType::Query {
        return Asked::Wrong(None);
    }
    if ![OpCode::Query, OpCode::Notify].contains(&message.metadata.op_code) {
        return say(ResponseCode::NotImp);
    }
    if message.queries.len() != 1 {
        return say(ResponseCode::FormErr);
    }
    if message.edns.as_ref().is_some_and(|edns| edns.version() > 0) {
        let mut answer = begin(&message);
        answer.metadata.response_code = ResponseCode::BADVERS;
        return Asked::Wrong(answer.to_vec().ok());
    }
    Asked::Question(Box::new(message))
}

/// An answer with nothing in it yet.
fn begin(asked: &Message) -> Message {
    let mut answer = Message::response(asked.metadata.id, asked.metadata.op_code);
    answer.metadata.recursion_desired = asked.metadata.recursion_desired;
    answer.queries.clone_from(&asked.queries);
    if asked.edns.is_some() {
        let mut edns = Edns::new();
        edns.set_max_payload(SMALL);
        answer.set_edns(edns);
    }
    answer
}

/// Writes an answer in at most this many bytes. What does not fit is left out:
/// first what nobody asked for, and then all of it, with word to ask over TCP.
fn fit(mut answer: Message, room: u16) -> Option<Vec<u8>> {
    let bytes = answer.to_vec().ok()?;
    if bytes.len() <= room.into() {
        return Some(bytes);
    }
    answer.additionals.clear();
    // For a part that somebody else looks after, that was the way there.
    let needed = answer.answers.is_empty() && !answer.metadata.authoritative;
    let bytes = answer.to_vec().ok()?;
    if bytes.len() <= room.into() && !needed {
        return Some(bytes);
    }
    answer.answers.clear();
    answer.authorities.clear();
    answer.metadata.truncation = true;
    answer.to_vec().ok()
}

#[cfg(test)]
mod tests;
