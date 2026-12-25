//! The name server, asked over real sockets on this computer.

use super::*;
use crate::signed::tests::Key;
use hickory_proto::op::Query;
use hickory_proto::rr::rdata::tsig::TsigError;
use hickory_proto::rr::{RData, rdata::SOA};
use nbk_driver::Record;
use std::sync::atomic::{AtomicUsize, Ordering};

fn seconds() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap().as_secs()
}

/// Two domains. One may be fetched with a key, and one is a copy.
struct Town {
    zones: Vec<Arc<Zone>>,
    told: AtomicUsize,
}

fn name(text: &str) -> Name {
    Name::from_ascii(text).unwrap()
}

fn zone(domain: &str, more: &[(&str, &str)], records: &[(&str, &str, &str)]) -> Arc<Zone> {
    let mut it = Record::new("domain", "domain").with("name", domain);
    for (field, value) in more {
        it = it.with(field, *value);
    }
    let records = records.iter().enumerate().map(|(n, (name, kind, value))| {
        let it = Record::new("record", n.to_string()).with("name", *name);
        it.with("type", *kind).with("value", *value)
    });
    let server = Record::new("server", "s")
        .with("host", "ns1")
        .with("ipv4", "192.0.2.53");
    let records: Vec<_> = records.collect();
    Arc::new(Zone::of(&it, &[server], &records, 1_798_128_000_000).unwrap())
}

#[async_trait]
impl Zones for Town {
    fn find(&self, asked: &Name) -> Option<Arc<Zone>> {
        let fits = self.zones.iter().filter(|zone| zone.name.zone_of(asked));
        fits.max_by_key(|zone| zone.name.num_labels()).cloned()
    }
    async fn key(&self, zone: &Zone) -> Option<Box<dyn Signs>> {
        zone.key.as_ref()?;
        Some(Box::new(Key::new("second.", b"a secret")))
    }
    fn changed(&self, _: &Zone) {
        self.told.fetch_add(1, Ordering::SeqCst);
    }
}

struct Stage {
    at: SocketAddr,
    town: Arc<Town>,
}

async fn stage(limits: Limits) -> Stage {
    let many: Vec<_> = (0..3000).map(|n| format!("host{n}")).collect();
    let mut records = vec![
        ("@", "A", "192.0.2.1"),
        ("www", "CNAME", "@"),
        ("lab", "NS", "ns.other.test"),
    ];
    records.extend(many.iter().map(|host| (host.as_str(), "A", "192.0.2.2")));
    let long = "x".repeat(900);
    let (one, two) = (format!("1{long}"), format!("2{long}"));
    records.extend([("long", "TXT", one.as_str()), ("long", "TXT", &two)]);
    let town = Arc::new(Town {
        zones: vec![
            zone("example.test", &[("key_name", "second")], &records),
            zone(
                "copy.test",
                &[("from", "192.0.2.9")],
                &[("a", "A", "192.0.2.3")],
            ),
            zone("plain.test", &[], &[("a", "A", "192.0.2.4")]),
        ],
        told: AtomicUsize::new(0),
    });
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = tcp.local_addr().unwrap();
    let udp = UdpSocket::bind(at).await.unwrap();
    tokio::spawn(serve(udp, tcp, town.clone(), limits));
    Stage { at, town }
}

fn question(asked: &str, kind: RecordType) -> Message {
    let mut message = Message::query();
    message.add_query(Query::query(name(asked), kind));
    message
}

impl Stage {
    /// Sends bytes in one packet, and gives what comes back within a moment.
    async fn packet(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        udp.send_to(bytes, self.at).await.unwrap();
        let mut room = [0; 65_535];
        let heard = timeout(Duration::from_millis(400), udp.recv(&mut room)).await;
        heard.ok().map(|long| room[..long.unwrap()].to_vec())
    }
    async fn ask(&self, message: &Message) -> Message {
        let bytes = self.packet(&message.to_vec().unwrap()).await;
        Message::from_vec(&bytes.expect("an answer")).unwrap()
    }
    async fn line(&self) -> TcpStream {
        TcpStream::connect(self.at).await.unwrap()
    }
}

async fn say(line: &mut TcpStream, bytes: &[u8]) {
    line.write_u16(bytes.len() as u16).await.unwrap();
    line.write_all(bytes).await.unwrap();
}

async fn hear(line: &mut TcpStream) -> io::Result<Vec<u8>> {
    let heard = timeout(Duration::from_secs(5), async {
        let mut bytes = vec![0; line.read_u16().await?.into()];
        line.read_exact(&mut bytes).await?;
        Ok(bytes)
    });
    heard.await.expect("it says nothing and does not hang up")
}

const A: RecordType = RecordType::A;
const AXFR: RecordType = RecordType::AXFR;

#[tokio::test]
async fn answers_for_its_own_domains_and_no_others() {
    let stage = stage(Limits::default()).await;
    let answer = stage.ask(&question("www.example.test.", A)).await;
    assert_eq!(answer.answers.len(), 2);
    assert!(answer.metadata.authoritative && !answer.metadata.recursion_available);
    // Never asks anybody else for somebody, whatever they say they want.
    for other in ["example.org.", "test.", ".", "notexample.test."] {
        let mut asked = question(other, A);
        asked.metadata.recursion_desired = true;
        let long = asked.to_vec().unwrap().len();
        let bytes = stage.packet(&asked.to_vec().unwrap()).await.unwrap();
        assert_eq!(bytes.len(), long, "{other}");
        let answer = Message::from_vec(&bytes).unwrap();
        assert_eq!(answer.metadata.response_code, ResponseCode::Refused);
        assert!(!answer.metadata.recursion_available);
    }
    // Which program this is, is nobody's business.
    let mut version = question("version.bind.", RecordType::TXT);
    version.queries[0].set_query_class(DNSClass::CH);
    let answer = stage.ask(&version).await;
    assert_eq!(answer.metadata.response_code, ResponseCode::Refused);
}

#[tokio::test]
async fn an_answer_that_is_too_long_is_only_given_over_tcp() {
    let stage = stage(Limits::default()).await;
    let mut asked = question("long.example.test.", RecordType::TXT);
    // However much somebody says they can take.
    let mut edns = Edns::new();
    edns.set_max_payload(65_000);
    asked.set_edns(edns);
    let bytes = asked.to_vec().unwrap();
    let small = stage.packet(&bytes).await.unwrap();
    assert!(small.len() <= bytes.len() + 11, "{} bytes", small.len());
    let small = Message::from_vec(&small).unwrap();
    assert!(small.metadata.truncation && small.answers.is_empty());
    let mut line = stage.line().await;
    say(&mut line, &bytes).await;
    let whole = Message::from_vec(&hear(&mut line).await.unwrap()).unwrap();
    assert_eq!(whole.answers.len(), 2);
    // Another one on the same connection.
    say(&mut line, &question("example.test.", A).to_vec().unwrap()).await;
    assert!(hear(&mut line).await.is_ok());
}

#[tokio::test]
async fn nonsense_gets_a_short_answer_or_none() {
    let stage = stage(Limits::default()).await;
    let good = question("example.test.", A).to_vec().unwrap();
    // An answer is never answered, or two servers could go on forever.
    let mut answer = good.clone();
    answer[2] |= 0x80;
    assert_eq!(stage.packet(&answer).await, None);
    assert_eq!(stage.packet(b"short").await, None);
    let code = |bytes: Option<Vec<u8>>| {
        let bytes = bytes.expect("an answer");
        assert!(bytes.len() <= 12, "{} bytes", bytes.len());
        Message::from_vec(&bytes).unwrap().metadata.response_code
    };
    let mut two = question("example.test.", A);
    two.add_query(Query::query(name("www.example.test."), A));
    let two = two.to_vec().unwrap();
    assert_eq!(code(stage.packet(&two).await), ResponseCode::FormErr);
    assert_eq!(code(stage.packet(&good[..20]).await), ResponseCode::FormErr);
    let mut update = good.clone();
    update[2] = 5 << 3;
    assert_eq!(code(stage.packet(&update).await), ResponseCode::NotImp);
    // Whatever comes, it goes on answering.
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    for n in 0..good.len() * 8 {
        let mut odd = good.clone();
        odd[n / 8] ^= 1 << (n % 8);
        udp.send_to(&odd, stage.at).await.unwrap();
    }
    let answer = stage.ask(&question("example.test.", A)).await;
    assert_eq!(answer.answers.len(), 1);
}

#[test]
fn one_network_only_gets_so_much() {
    let limits = Limits {
        answers: 10.0,
        burst: 20.0,
        ..Limits::default()
    };
    let (fair, start) = (Fair::new(limits), Instant::now());
    let from = |ip: &str| ip.parse::<IpAddr>().unwrap();
    let count = |ip: &str, at: Instant| {
        let mut out = (0, 0);
        for _ in 0..100 {
            match fair.ask(from(ip), at) {
                Fairly::Answer => out.0 += 1,
                Fairly::Ask => out.1 += 1,
                Fairly::Nothing => {}
            }
        }
        out
    };
    // The rest gets half as many empty answers as it has questions, so there is
    // always less going out than coming in.
    assert_eq!(count("192.0.2.1", start), (20, 40));
    // Somebody next to it is the same customer.
    assert_eq!(count("192.0.2.200", start).0, 0);
    assert_eq!(count("192.0.3.1", start).0, 20);
    assert_eq!(count("2001:db8:0:100::1", start).0, 20);
    assert_eq!(count("2001:db8:0:1ff::2", start).0, 0);
    assert_eq!(count("::ffff:192.0.2.7", start).0, 0);
    let later = start + Duration::from_secs(1);
    assert_eq!(count("192.0.2.1", later).0, 10);
    // Made-up addresses do not fill the memory.
    for n in 0..200_000_u32 {
        fair.ask(IpAddr::V4((n << 8).into()), start);
    }
    assert!(fair.left.lock().unwrap().len() <= NETWORKS);
}

#[test]
fn whoever_asks_too_much_is_sent_to_tcp() {
    let town = Arc::new(Town {
        zones: vec![zone("example.test", &[], &[("@", "TXT", &"x".repeat(400))])],
        told: AtomicUsize::new(0),
    });
    let limits = Limits::default();
    let server = Server {
        zones: town,
        limits,
        fair: Fair::new(limits),
        seats: Arc::new(Semaphore::new(1)),
        each: Mutex::default(),
    };
    let asked = question("example.test.", RecordType::TXT).to_vec().unwrap();
    let answer = server.packet(&asked, Fairly::Ask).unwrap();
    assert_eq!(answer.len(), asked.len());
    assert!(Message::from_vec(&answer).unwrap().metadata.truncation);
    assert!(server.packet(&asked, Fairly::Answer).unwrap().len() > 400);
}

#[tokio::test]
async fn a_connection_that_says_nothing_is_closed_and_there_are_only_so_many() {
    let limits = Limits {
        each: 3,
        silence: Duration::from_millis(300),
        ..Limits::default()
    };
    let stage = stage(limits).await;
    let began = Instant::now();
    let mut slow = stage.line().await;
    // One byte now and then does not keep it open.
    slow.write_all(&[0]).await.unwrap();
    let mut lines = vec![slow, stage.line().await, stage.line().await];
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut more = stage.line().await;
    let _ = more.write_all(&[0, 1, 0]).await;
    assert!(hear(&mut more).await.is_err(), "one too many got in");
    assert!(began.elapsed() < Duration::from_millis(290), "it waited");
    for line in &mut lines {
        assert!(hear(line).await.is_err());
    }
    assert!(began.elapsed() < Duration::from_secs(2));
    // They are gone, so there is room again.
    let mut line = stage.line().await;
    say(&mut line, &question("example.test.", A).to_vec().unwrap()).await;
    assert!(hear(&mut line).await.is_ok());
}

/// Fetches all of a domain the way another server does.
async fn all(stage: &Stage, domain: &str, key: &Key, kind: RecordType) -> Vec<Message> {
    let mut asked = question(domain, kind);
    if kind == RecordType::IXFR {
        let (one, serial) = (name("x."), 1_798_128_000);
        let soa = SOA::new(one.clone(), one, serial, 1, 1, 1, 1);
        asked.add_authority(Wire::from_rdata(name(domain), 0, RData::SOA(soa)));
    }
    let mut talk = Talk::new(key);
    let bytes = talk.sign(&asked, seconds()).await.unwrap();
    let mut line = stage.line().await;
    say(&mut line, &bytes).await;
    let (mut out, mut ends) = (Vec::new(), 0);
    while ends < 2 {
        let bytes = hear(&mut line).await.unwrap();
        assert!(bytes.len() < 20_000);
        let message = Message::from_vec(&bytes).unwrap();
        let fine = message.metadata.response_code == ResponseCode::NoError;
        if fine {
            let sig = signature(&bytes).unwrap().unwrap();
            talk.check(&bytes, &sig, seconds()).await.unwrap();
        }
        let is_soa = |one: &&Wire| one.record_type() == RecordType::SOA;
        ends += message.answers.iter().filter(is_soa).count();
        out.push(message);
        if !fine || kind == RecordType::IXFR {
            break;
        }
    }
    out
}

#[tokio::test]
async fn all_of_a_domain_is_only_for_who_knows_the_key() {
    let stage = stage(Limits::default()).await;
    let refused = |bytes: Vec<u8>| {
        let answer = Message::from_vec(&bytes).unwrap();
        assert!(answer.answers.is_empty());
        answer.metadata.response_code
    };
    // Not without one, and not in a packet either.
    let plain = question("example.test.", AXFR).to_vec().unwrap();
    let packet = Message::from_vec(&stage.packet(&plain).await.unwrap()).unwrap();
    assert!(packet.answers.is_empty() && packet.metadata.truncation);
    let mut line = stage.line().await;
    say(&mut line, &plain).await;
    let said = refused(hear(&mut line).await.unwrap());
    assert_eq!(said, ResponseCode::Refused);

    let right = Key::new("second.", b"a secret");
    for wrong in [
        Key::new("second.", b"guessed"),
        Key::new("other.", b"a secret"),
    ] {
        let said = all(&stage, "example.test.", &wrong, AXFR).await;
        assert_eq!(said[0].metadata.response_code, ResponseCode::NotAuth);
        assert!(said[0].answers.is_empty());
    }
    // A domain that nobody may fetch says the same as one that is not here.
    for other in ["plain.test.", "nowhere.test.", "www.example.test."] {
        let said = all(&stage, other, &right, AXFR).await;
        assert_eq!(
            said[0].metadata.response_code,
            ResponseCode::Refused,
            "{other}"
        );
    }

    let said = all(&stage, "example.test.", &right, AXFR).await;
    assert!(said.len() > 3, "{} messages", said.len());
    let count: usize = said.iter().map(|message| message.answers.len()).sum();
    assert_eq!(count, stage.town.zones[0].rest().count() + 2);
    // Whoever has it already gets one line.
    let said = all(&stage, "example.test.", &right, RecordType::IXFR).await;
    assert_eq!(said[0].answers.len(), 1);
}

#[tokio::test]
async fn an_old_question_cannot_be_sent_again_later() {
    let stage = stage(Limits::default()).await;
    let key = Key::new("second.", b"a secret");
    let asked = question("example.test.", AXFR);
    let then = seconds() - 3600;
    let bytes = Talk::new(&key).sign(&asked, then).await.unwrap();
    let mut line = stage.line().await;
    say(&mut line, &bytes).await;
    let heard = hear(&mut line).await.unwrap();
    let sig = signature(&heard).unwrap().unwrap();
    assert_eq!(sig.tsig.error, Some(TsigError::BadTime));
    assert!(Message::from_vec(&heard).unwrap().answers.is_empty());
}

#[tokio::test]
async fn word_of_a_change_only_counts_for_what_is_fetched() {
    let stage = stage(Limits::default()).await;
    let told = |domain: &str| {
        let mut message = question(domain, RecordType::SOA);
        message.metadata.op_code = OpCode::Notify;
        message
    };
    let answer = stage.ask(&told("example.test.")).await;
    assert_eq!(answer.metadata.response_code, ResponseCode::NoError);
    assert_eq!(stage.town.told.load(Ordering::SeqCst), 0);
    stage.ask(&told("copy.test.")).await;
    assert_eq!(stage.town.told.load(Ordering::SeqCst), 1);
    let answer = stage.ask(&told("other.test.")).await;
    assert_eq!(answer.metadata.response_code, ResponseCode::Refused);
}
