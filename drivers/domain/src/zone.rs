//! Everything there is to say about one domain, ready to answer questions.
//!
//! It is made from the records of a node and never changes. When the node does, a
//! new one takes its place.

use crate::data::{self, Data};
use hickory_proto::op::ResponseCode;
use hickory_proto::rr::rdata::{A, AAAA, HINFO, NS, SOA};
use hickory_proto::rr::{Name, RData, Record as Wire, RecordType};
use nbk_driver::{Record, Result, Time};
use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;

/// How long an answer is kept elsewhere if nobody said. An hour, so that a
/// mistake is gone after one.
pub const TTL: u32 = 3600;
/// How long others remember that there is nothing.
const NOTHING: u32 = 300;
/// How often one name may lead to the next before we stop.
const HOPS: usize = 8;

/// A domain, as the world sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// The domain.
    pub name: Name,
    /// The name of the key with which others may fetch all of it, if somebody
    /// allowed that.
    pub key: Option<Name>,
    /// It is fetched from another server, and only passed on here.
    pub is_copy: bool,
    /// When a copy is too old to pass on, because the server it comes from has not
    /// answered for as long as it said.
    pub until: Option<Time>,
    soa: SOA,
    ttl: u32,
    sets: BTreeMap<Name, BTreeMap<RecordType, Vec<Wire>>>,
    /// Every name that is there, also one that only has others below it.
    there: HashSet<Name>,
}

/// What to say to a question.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Whether there is such a name.
    pub code: ResponseCode,
    /// Whether we are the ones to ask. Not for a part that somebody else looks
    /// after.
    pub ours: bool,
    /// What was asked for.
    pub answers: Vec<Wire>,
    /// Whom else to ask, or how long to remember that there is nothing.
    pub about: Vec<Wire>,
    /// What will be asked next anyway.
    pub more: Vec<Wire>,
}

/// A name server of the domain, with its own addresses.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Server {
    pub host: Name,
    pub ips: Vec<IpAddr>,
}

impl Server {
    /// Reads one that is kept.
    pub fn of(domain: &Name, record: &Record) -> Result<Self> {
        let host = data::target(domain, record.text("host"));
        let host = host.map_err(|why| nbk_driver::Error::bad_input("host", why))?;
        let mut ips = Vec::new();
        for field in ["ipv4", "ipv6"] {
            let text = record.text(field).trim();
            if text.is_empty() {
                continue;
            }
            let ip = text.parse::<IpAddr>().ok();
            match ip.filter(|ip| ip.is_ipv4() == (field == "ipv4")) {
                Some(ip) => ips.push(ip),
                None => {
                    let why = match field {
                        "ipv4" => "is not an address such as 192.0.2.1",
                        _ => "is not an address such as 2001:db8::1",
                    };
                    return Err(nbk_driver::Error::bad_input(field, why));
                }
            }
        }
        Ok(Self { host, ips })
    }
}

fn address(ip: IpAddr) -> RData {
    match ip {
        IpAddr::V4(ip) => RData::A(A(ip)),
        IpAddr::V6(ip) => RData::AAAA(AAAA(ip)),
    }
}

/// Seconds since 1970, which only ever go up. So every change has a higher number
/// than the one before, also after an undo or a restart.
pub(crate) fn serial(changed: Time) -> u32 {
    (changed / 1000).rem_euclid(1 << 32) as u32
}

impl Zone {
    /// Makes it from what a node has: the `domain` itself, its name `servers` and
    /// its `records`, and when any of that last changed. A record that makes no
    /// sense is left out, and so is one that is switched off.
    pub fn of(
        domain: &Record,
        servers: &[Record],
        records: &[Record],
        changed: Time,
    ) -> Result<Self> {
        let name = data::domain(domain.text("name"))?;
        let is_copy = !domain.text("from").is_empty();
        let ttl = domain.number("ttl").and_then(|ttl| u32::try_from(ttl).ok());
        let ttl = ttl.filter(|ttl| *ttl > 0).unwrap_or(TTL);
        let key = Some(domain.text("key_name")).filter(|key| !key.is_empty());
        let mut zone = Self {
            key: key.and_then(|key| Name::from_ascii(key).ok()),
            soa: soa(&name, domain, servers, changed),
            is_copy,
            until: None,
            ttl,
            sets: BTreeMap::new(),
            there: HashSet::new(),
            name,
        };
        for record in records.iter().filter(|r| !r.yes("off")) {
            let Ok(data) = Data::of(&zone.name, record) else {
                continue;
            };
            let kind = data.wire.record_type();
            // Those of the domain itself are in their own list, unless they came
            // from elsewhere like everything else.
            if kind == RecordType::NS && data.name == "@" && !is_copy {
                continue;
            }
            zone.add(data.whole, data.ttl.unwrap_or(ttl), data.wire);
        }
        if !is_copy {
            for server in servers {
                let Ok(server) = Server::of(&zone.name, server) else {
                    continue;
                };
                let top = zone.name.clone();
                zone.add(top, ttl, RData::NS(NS(server.host.clone())));
                if zone.name.zone_of(&server.host) {
                    for ip in server.ips {
                        zone.add(server.host.clone(), ttl, address(ip));
                    }
                }
            }
        }
        if let (true, Some(fetched)) = (is_copy, domain.number("fetched")) {
            let good_for = i64::from(zone.soa.expire.max(0)) * 1000;
            zone.until = Some(fetched.saturating_add(good_for));
        }
        let top = zone.name.clone();
        let soa = RData::SOA(zone.soa.clone());
        zone.add(top, ttl, soa);
        Ok(zone)
    }

    fn add(&mut self, name: Name, ttl: u32, data: RData) {
        let mut up = name.clone();
        while self.name.zone_of(&up) && self.there.insert(up.clone()) {
            up = up.base_name();
        }
        let set = self.sets.entry(name.clone()).or_default();
        let set = set.entry(data.record_type()).or_default();
        if set.iter().all(|known| known.data != data) {
            // One set has one time, or some who asked would only keep a part.
            let ttl = set.first().map_or(ttl, |first| first.ttl);
            set.push(Wire::from_rdata(name, ttl, data));
        }
    }

    /// The number that goes up with every change.
    pub fn serial(&self) -> u32 {
        self.soa.serial
    }

    /// What begins and ends everything when all of it is fetched.
    pub fn start(&self) -> Wire {
        Wire::from_rdata(self.name.clone(), self.ttl, RData::SOA(self.soa.clone()))
    }

    /// Everything apart from [`start`](Zone::start).
    pub fn rest(&self) -> impl Iterator<Item = &Wire> {
        let all = self.sets.values().flat_map(BTreeMap::values).flatten();
        all.filter(|one| one.record_type() != RecordType::SOA)
    }

    fn set(&self, name: &Name, kind: RecordType) -> Option<&[Wire]> {
        let found = self.sets.get(name)?.get(&kind)?;
        Some(found.as_slice())
    }

    /// Whether somebody else looks after this name: the highest name on the way to
    /// it with name servers of its own.
    fn handed_on(&self, name: &Name) -> Option<&[Wire]> {
        let mut found = None;
        let mut up = name.clone();
        while up != self.name && self.name.zone_of(&up) {
            found = self.set(&up, RecordType::NS).or(found);
            up = up.base_name();
        }
        found
    }

    /// The name whose records answer for one that has none, and whether the name
    /// is there at all.
    fn stands_for(&self, name: &Name) -> Option<Name> {
        if self.there.contains(name) {
            return Some(name.clone());
        }
        let mut up = name.base_name();
        while self.name.zone_of(&up) {
            if self.there.contains(&up) {
                let any = up.prepend_label("*").ok()?;
                return self.there.contains(&any).then_some(any);
            }
            up = up.base_name();
        }
        None
    }

    fn nothing(&self) -> Wire {
        let mut soa = self.start();
        soa.ttl = soa.ttl.min(self.soa.minimum);
        soa
    }

    /// The addresses of names that somebody will ask for next.
    fn next(&self, answers: &[Wire]) -> Vec<Wire> {
        let mut out: Vec<Wire> = Vec::new();
        for one in answers {
            let to = match &one.data {
                RData::MX(mx) => &mx.exchange,
                RData::NS(ns) => &ns.0,
                RData::SRV(srv) => &srv.target,
                _ => continue,
            };
            for kind in [RecordType::A, RecordType::AAAA] {
                for found in self.set(to, kind).into_iter().flatten() {
                    if !out.contains(found) {
                        out.push(found.clone());
                    }
                }
            }
        }
        out
    }

    /// Answers a question about a name in this domain.
    pub fn answer(&self, asked: &Name, kind: RecordType) -> Reply {
        let mut out = Reply {
            code: ResponseCode::NoError,
            ours: true,
            answers: Vec::new(),
            about: Vec::new(),
            more: Vec::new(),
        };
        let mut name = asked.clone();
        for _ in 0..HOPS {
            // Whether a part is signed is for whoever handed it on to say.
            let is_edge = kind == DS && self.set(&name, RecordType::NS).is_some();
            if let Some(others) = self.handed_on(&name).filter(|_| !is_edge) {
                out.ours = !out.answers.is_empty();
                out.about = others.to_vec();
                out.more = self.next(others);
                return out;
            }
            let Some(source) = self.stands_for(&name) else {
                out.code = ResponseCode::NXDomain;
                out.about = vec![self.nothing()];
                return out;
            };
            // Under the name that was asked for, also if a * answers for it.
            let named = |one: &Wire| {
                let mut one = one.clone();
                one.name = name.clone();
                one
            };
            if kind == RecordType::ANY {
                // Everything at once is only ever wanted to flood somebody.
                let why = HINFO::new("RFC8482".into(), String::new());
                let why = Wire::from_rdata(name.clone(), self.ttl, RData::HINFO(why));
                out.answers.push(why);
                return out;
            }
            if let Some(found) = self.set(&source, kind) {
                out.more = self.next(found);
                out.answers.extend(found.iter().map(named));
                return out;
            }
            let leads = self.set(&source, RecordType::CNAME);
            let Some(leads) = leads.and_then(<[Wire]>::first) else {
                out.about = vec![self.nothing()];
                return out;
            };
            out.answers.push(named(leads));
            match &leads.data {
                RData::CNAME(to) if self.name.zone_of(&to.0) => name = to.0.clone(),
                // Somebody else knows the rest.
                _ => return out,
            }
        }
        // It goes round in circles.
        out
    }
}

const DS: RecordType = RecordType::Unknown(43);

/// The record every domain begins with.
fn soa(domain: &Name, record: &Record, servers: &[Record], changed: Time) -> SOA {
    // One that was fetched is passed on as it came.
    let kept = RData::try_from_str(RecordType::SOA, record.text("soa"));
    if let (false, Ok(RData::SOA(soa))) = (record.text("from").is_empty(), kept) {
        return soa;
    }
    let first = servers.iter().find_map(|s| Server::of(domain, s).ok());
    let first = first.map_or_else(|| domain.clone(), |server| server.host);
    SOA::new(
        first,
        mailbox(domain, record.text("contact")),
        serial(changed),
        // Others look again every hour, and every 15 minutes if we are gone. For
        // two weeks they answer without us.
        3600,
        900,
        14 * 24 * 3600,
        NOTHING,
    )
}

/// A mail address the way it is written here: with a dot in place of the `@`.
fn mailbox(domain: &Name, address: &str) -> Name {
    let usual = || domain.prepend_label("hostmaster");
    let read = || {
        let (box_, host) = address.trim().rsplit_once('@')?;
        let host = data::target(domain, host).ok()?;
        host.prepend_label(box_.as_bytes()).ok()
    };
    read()
        .or_else(|| usual().ok())
        .unwrap_or_else(|| domain.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::Value;

    fn record(n: usize, name: &str, kind: &str, value: &str) -> Record {
        let it = Record::new("record", format!("r{n}"));
        it.with("name", name)
            .with("type", kind)
            .with("value", value)
    }

    fn zone(records: &[(&str, &str, &str)]) -> Zone {
        let domain = Record::new("domain", "domain").with("name", "example.test");
        let server = Record::new("server", "s1").with("host", "ns1");
        let server = server.with("ipv4", "192.0.2.53");
        let records = records.iter().enumerate();
        let records: Vec<_> = records
            .map(|(n, (name, kind, value))| record(n, name, kind, value))
            .collect();
        Zone::of(&domain, &[server], &records, 1_798_128_000_000).unwrap()
    }

    fn ask(zone: &Zone, name: &str, kind: RecordType) -> (ResponseCode, Vec<String>) {
        let reply = zone.answer(&Name::from_ascii(name).unwrap(), kind);
        let said = |one: &Wire| format!("{} {} {}", one.name, one.record_type(), one.data);
        (reply.code, reply.answers.iter().map(said).collect())
    }

    const OK: ResponseCode = ResponseCode::NoError;
    const NONE: ResponseCode = ResponseCode::NXDomain;

    #[test]
    fn answers_what_is_there_and_says_what_is_not() {
        let zone = zone(&[
            ("@", "A", "192.0.2.1"),
            ("@", "MX", "10 mail"),
            ("mail", "A", "192.0.2.2"),
            ("www", "CNAME", "@"),
            ("a.b.c", "TXT", "deep"),
        ]);
        let a = RecordType::A;
        assert_eq!(
            ask(&zone, "example.test.", a),
            (OK, vec!["example.test. A 192.0.2.1".into()])
        );
        // Whatever letters somebody uses.
        assert_eq!(ask(&zone, "EXAMPLE.test.", a).1.len(), 1);
        assert_eq!(
            ask(&zone, "www.example.test.", a).1,
            [
                "www.example.test. CNAME example.test.",
                "www.example.test. A 192.0.2.1"
            ]
            .map(|s| s.replace("www.example.test. A", "example.test. A"))
        );
        // There, but not with this type.
        assert_eq!(
            ask(&zone, "mail.example.test.", RecordType::AAAA),
            (OK, vec![])
        );
        // Only there because something is below it.
        assert_eq!(ask(&zone, "b.c.example.test.", a), (OK, vec![]));
        assert_eq!(ask(&zone, "nobody.example.test.", a), (NONE, vec![]));
        let gone = zone.answer(&Name::from_ascii("nobody.example.test.").unwrap(), a);
        assert_eq!((gone.about.len(), gone.about[0].ttl), (1, NOTHING));
        // Who takes the mail comes with where that is.
        let mx = zone.answer(&zone.name, RecordType::MX);
        assert_eq!(mx.more[0].data.to_string(), "192.0.2.2");
    }

    #[test]
    fn a_star_answers_for_what_has_no_name() {
        let zone = zone(&[
            ("*", "A", "192.0.2.9"),
            ("known", "TXT", "here"),
            ("x.deep", "TXT", "here"),
        ]);
        let a = RecordType::A;
        let any = ask(&zone, "any.example.test.", a);
        assert_eq!(any, (OK, vec!["any.example.test. A 192.0.2.9".into()]));
        assert_eq!(ask(&zone, "one.two.example.test.", a).1.len(), 1);
        // A name that is there has only what it has.
        assert_eq!(ask(&zone, "known.example.test.", a), (OK, vec![]));
        assert_eq!(ask(&zone, "other.deep.example.test.", a), (NONE, vec![]));
    }

    #[test]
    fn a_part_that_is_handed_on_is_not_ours() {
        let zone = zone(&[
            ("lab", "NS", "ns.lab.example.test"),
            ("ns.lab", "A", "192.0.2.77"),
            ("secret.lab", "TXT", "not for us to say"),
            ("lab", "DS", &format!("1 13 2 {}", "ab".repeat(32))),
        ]);
        let name = Name::from_ascii("secret.lab.example.test.").unwrap();
        let reply = zone.answer(&name, RecordType::TXT);
        assert!(!reply.ours && reply.answers.is_empty());
        assert_eq!(reply.about[0].data.to_string(), "ns.lab.example.test.");
        assert_eq!(reply.more[0].data.to_string(), "192.0.2.77");
        let edge = zone.answer(&Name::from_ascii("lab.example.test.").unwrap(), DS);
        assert!(edge.ours && edge.answers.len() == 1);
    }

    #[test]
    fn names_that_lead_to_each_other_come_to_an_end() {
        let zone = zone(&[("a", "CNAME", "b"), ("b", "CNAME", "a")]);
        assert_eq!(ask(&zone, "a.example.test.", RecordType::A).1.len(), HOPS);
    }

    #[test]
    fn everything_at_once_is_refused_politely() {
        let zone = zone(&[("@", "TXT", &"x".repeat(4000))]);
        let any = ask(&zone, "example.test.", RecordType::ANY).1;
        assert!(any.len() == 1 && any[0].contains("RFC8482"), "{any:?}");
    }

    #[test]
    fn the_name_servers_are_part_of_it() {
        let zone = zone(&[("@", "NS", "old.other.test")]);
        let ns = ask(&zone, "example.test.", RecordType::NS).1;
        assert_eq!(ns, ["example.test. NS ns1.example.test."]);
        let glue = ask(&zone, "ns1.example.test.", RecordType::A).1;
        assert_eq!(glue, ["ns1.example.test. A 192.0.2.53"]);
        let soa = ask(&zone, "example.test.", RecordType::SOA).1;
        assert_eq!(
            soa,
            [
                "example.test. SOA ns1.example.test. hostmaster.example.test. \
              1798128000 3600 900 1209600 300"
            ]
        );
    }

    #[test]
    fn what_is_off_or_makes_no_sense_is_left_out() {
        let domain = Record::new("domain", "domain").with("name", "example.test");
        let domain = domain.with("contact", "sam.vimes@example.test");
        let records = [
            record(1, "a", "A", "192.0.2.1").with("off", true),
            record(2, "b", "A", "nonsense"),
            record(3, "c", "A", "192.0.2.3").with("ttl", Value::from(60)),
        ];
        let zone = Zone::of(&domain, &[], &records, 0).unwrap();
        let names: Vec<_> = zone.rest().map(|one| one.name.to_string()).collect();
        assert_eq!(names, ["c.example.test."]);
        assert_eq!(zone.rest().next().unwrap().ttl, 60);
        assert_eq!(zone.soa.rname.to_string(), "sam\\.vimes.example.test.");
    }
}
