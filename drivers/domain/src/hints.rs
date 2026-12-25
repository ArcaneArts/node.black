//! The usual mistakes, said before they cost somebody an evening. They are only
//! hints: whoever knows better saves it anyway.

use crate::data::{self, Data};
use crate::zone::Server;
use hickory_proto::rr::{Name, RData};
use nbk_driver::{Record, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::IpAddr;

/// Something that is probably not meant.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hint {
    /// The record it is about, if it is about one.
    pub on: Option<String>,
    /// What is wrong, for a program.
    pub id: &'static str,
    /// The same for a person, with what to do.
    pub why: String,
}

impl Hint {
    pub fn json(&self) -> Value {
        json!({ "on": self.on, "id": self.id, "why": self.why })
    }
}

/// Whether an address only means something in one network. Those for examples in a
/// text count as well.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || shared
        }
        IpAddr::V6(ip) => {
            let local = ip.segments()[0];
            ip.is_loopback() || local & 0xfe00 == 0xfc00 || local & 0xffc0 == 0xfe80
        }
    }
}

struct Look<'a> {
    domain: &'a Name,
    /// Which types each name has. A domain can have thousands of records, and
    /// nearly each of them asks for a name.
    kinds: HashMap<Name, HashSet<&'static str>>,
    servers: HashSet<Name>,
    said: HashSet<(Option<String>, &'static str)>,
    out: Vec<Hint>,
}

impl Look<'_> {
    fn say(&mut self, on: Option<&str>, id: &'static str, why: impl Into<String>) {
        let on = on.map(str::to_owned);
        if self.said.insert((on.clone(), id)) {
            let why = why.into();
            self.out.push(Hint { on, id, why });
        }
    }

    fn has(&self, name: &Name, kinds: &[&str]) -> bool {
        let server = kinds.contains(&"A") && self.servers.contains(name);
        let there = self.kinds.get(name);
        server || there.is_some_and(|there| kinds.iter().any(|kind| there.contains(kind)))
    }

    /// Whether a `*` answers for a name that has no records.
    fn is_covered(&self, name: &Name) -> bool {
        let mut up = name.base_name();
        while self.domain.zone_of(&up) {
            let any = up.prepend_label("*").ok();
            if any.is_some_and(|any| self.has(&any, &["A", "AAAA", "CNAME"])) {
                return true;
            }
            up = up.base_name();
        }
        false
    }
}

/// Every hint about a domain, with its name `servers` and its `records`.
pub(crate) fn all(domain: &Name, servers: &[Record], records: &[Record]) -> Vec<Hint> {
    let on = records.iter().filter(|r| !r.yes("off"));
    let records: Vec<(&str, Data)> = on
        .filter_map(|record| Some((record.id.as_str(), Data::of(domain, record).ok()?)))
        .collect();
    let servers = servers.iter().filter_map(|s| Server::of(domain, s).ok());
    let mut look = Look {
        domain,
        kinds: HashMap::new(),
        servers: servers.map(|server| server.host).collect(),
        said: HashSet::new(),
        out: Vec::new(),
    };
    for (_, data) in &records {
        let kinds = look.kinds.entry(data.whole.clone()).or_default();
        kinds.insert(data.kind);
    }
    let mut by_name: BTreeMap<&str, Vec<&(&str, Data)>> = BTreeMap::new();
    for one in &records {
        by_name.entry(&one.1.name).or_default().push(one);
    }
    for (id, data) in &records {
        one(&mut look, id, data);
    }
    for (name, all) in by_name {
        together(&mut look, name, &all);
    }
    look.out
}

/// Of one record by itself.
fn one(look: &mut Look<'_>, id: &str, data: &Data) {
    let (domain, on) = (look.domain.clone(), Some(id));
    let own = data::plain(&domain);
    match &data.wire {
        RData::A(ip) if is_private(ip.0.into()) => {
            let why = format!("{ip} only works inside one network, and not from the internet.");
            look.say(on, "private", why);
        }
        RData::AAAA(ip) if is_private(ip.0.into()) => {
            let why = format!("{ip} only works inside one network, and not from the internet.");
            look.say(on, "private", why);
        }
        RData::CNAME(_) if data.name == "@" => {
            let why = "A CNAME cannot stand for the domain itself, because that also has name \
                       servers. Use an A and an AAAA record with the addresses it leads to.";
            look.say(on, "alias_at_top", why);
        }
        _ => {}
    }
    let to = match &data.wire {
        RData::CNAME(to) => Some(&to.0),
        RData::NS(to) => Some(&to.0),
        RData::MX(mx) => Some(&mx.exchange),
        RData::SRV(srv) => Some(&srv.target),
        _ => None,
    };
    if let Some(to) = to.filter(|to| !to.is_root()) {
        let shown = data::plain(to);
        if *to == data.whole {
            look.say(on, "itself", "This leads to itself.");
        } else if domain.zone_of(to)
            && !look.has(to, &["A", "AAAA", "CNAME"])
            && !look.is_covered(to)
        {
            let why = format!("There is no address for {shown} here yet. Add an A record for it.");
            look.say(on, "leads_nowhere", why);
        } else if data.kind != "CNAME" && look.has(to, &["CNAME"]) {
            let why = format!(
                "{shown} is only another name for something, and {} may not lead to one. Use \
                 the name it stands for.",
                data.kind
            );
            look.say(on, "to_an_alias", why);
        } else if !domain.zone_of(to)
            && let Ok(here) = data::owner(&domain, &shown).map(|(_, here)| here)
            && look.has(&here, &["A", "AAAA", "CNAME"])
        {
            let why = format!(
                "This leads out of the domain, to {shown}. Did you mean {}?",
                data::plain(&here)
            );
            look.say(on, "meant_here", why);
        } else if to.num_labels() == 1 {
            let why = format!("{shown} is a whole ending and not a server. Is something missing?");
            look.say(on, "odd_name", why);
        }
    }
    // Written into the wrong field, or for a program that adds the domain itself.
    if data.name.ends_with(".com") || data.name.ends_with(".org") || data.name.ends_with(".net") {
        let why = format!(
            "This is {}.{own}. Did you mean {} by itself? That belongs to somebody else, or is \
             a domain of its own.",
            data.name, data.name
        );
        look.say(on, "odd_name", why);
    }
    let service = ["_dmarc", "_domainkey", "_mta-sts", "_tls"];
    let service = service.iter().any(|name| data.name.contains(name));
    if service && !["TXT", "CNAME", "NS"].contains(&data.kind) {
        look.say(on, "wrong_type", "Mail servers look for a TXT record here.");
    }
    match data.ttl {
        Some(0..60) => {
            let why = "Everybody asks again after less than a minute. 300 is as good for a change, \
                       and answers faster.";
            look.say(on, "short_time", why);
        }
        Some(172_801..) => {
            let why = "Others keep this for more than two days, so a mistake stays for as long.";
            look.say(on, "long_time", why);
        }
        _ => {}
    }
    if data.kind == "TXT" {
        text(look, id, data);
    }
}

/// Texts that mean something to mail servers.
fn text(look: &mut Look<'_>, id: &str, data: &Data) {
    let (on, value) = (Some(id), data.value.trim());
    let small = value.to_lowercase();
    if small.starts_with("v=spf1") {
        let words: Vec<_> = small.split_whitespace().skip(1).collect();
        if words.iter().any(|w| ["+all", "all"].contains(w)) {
            let why = "This lets everybody in the world send as you. End it with -all or ~all.";
            look.say(on, "open_to_all", why);
        } else if !words
            .iter()
            .any(|w| w.ends_with("all") || w.starts_with("redirect="))
        {
            let why = "This does not say what happens with everybody else. End it with ~all or \
                       -all.";
            look.say(on, "no_end", why);
        }
        let asks = words.iter().filter(|w| {
            let w = w.trim_start_matches(['+', '-', '~', '?']);
            let first = w.split([':', '/', '=']).next().unwrap_or_default();
            ["include", "a", "mx", "ptr", "exists", "redirect"].contains(&first)
        });
        if asks.count() > 10 {
            let why = "This needs more than 10 questions to work out, and mail servers stop there. \
                       Leave some out.";
            look.say(on, "too_many", why);
        }
        if words.contains(&"ptr") {
            look.say(on, "slow", "ptr is slow and many ignore it. Use ip4 or mx.");
        }
    }
    if small.starts_with("v=dmarc1") {
        if data.name != "_dmarc" && !data.name.starts_with("_dmarc.") {
            let why = "Mail servers only look for this under the name _dmarc.";
            look.say(on, "wrong_name", why);
        }
        if !small.split(';').any(|part| part.trim().starts_with("p=")) {
            look.say(
                on,
                "no_policy",
                "This needs a p=, such as p=none to begin with.",
            );
        }
    }
    if small.starts_with("v=dkim1") && !data.name.contains("._domainkey") {
        let why = "Mail servers only look for this under a name such as mail._domainkey.";
        look.say(on, "wrong_name", why);
    }
}

/// Of everything with the same name.
fn together(look: &mut Look<'_>, name: &str, all: &[&(&str, Data)]) {
    let aliases: Vec<_> = all.iter().filter(|(_, d)| d.kind == "CNAME").collect();
    if let Some((id, _)) = aliases.first() {
        let shown = if name == "@" { "The domain" } else { name };
        if aliases.len() > 1 {
            let why = format!("{shown} can only be another name for one thing.");
            look.say(Some(id), "two_aliases", why);
        }
        let others: BTreeSet<_> = all.iter().map(|(_, d)| d.kind).collect();
        let others: Vec<_> = others.into_iter().filter(|kind| *kind != "CNAME").collect();
        if !others.is_empty() && name != "@" {
            let why = format!(
                "{shown} also has {}, and most of the world does not see that beside a CNAME. \
                 Remove one or the other.",
                others.join(" and ")
            );
            look.say(Some(id), "alias_and_more", why);
        }
    }
    let mut there = HashSet::new();
    for (id, data) in all {
        if !there.insert((data.kind, &data.value, data.priority)) {
            look.say(Some(id), "here_already", "The same record is here already.");
        }
    }
    let begins = |what: &str| {
        let what = what.to_owned();
        let of = all.iter().filter(move |(_, d)| {
            d.kind == "TXT" && d.value.trim().to_lowercase().starts_with(&what)
        });
        of.map(|(id, _)| *id).collect::<Vec<_>>()
    };
    for (what, called) in [("v=spf1", "SPF"), ("v=dmarc1", "DMARC")] {
        if let [_, second, ..] = begins(what)[..] {
            let why = format!(
                "There are two {called} records, and mail servers then ignore both. Make one out \
                 of them."
            );
            look.say(Some(second), "twice", why);
        }
    }
    let times: BTreeSet<_> = all.iter().map(|(_, d)| (d.kind, d.ttl)).collect();
    let kinds: BTreeSet<_> = all.iter().map(|(_, d)| d.kind).collect();
    if times.len() > kinds.len() {
        let mut seen = BTreeMap::new();
        for (id, data) in all {
            let first = *seen.entry(data.kind).or_insert(data.ttl);
            if first != data.ttl {
                let why = "Records with the same name and type are kept by others for the same \
                           time. The one of the first counts.";
                look.say(Some(id), "two_times", why);
            }
        }
    }
}

/// What is wrong with the name servers themselves.
pub(crate) fn servers(domain: &Name, servers: &[Record]) -> Vec<Hint> {
    let mut out = Vec::new();
    let mut say = |on: Option<&str>, id: &'static str, why: String| {
        out.push(Hint {
            on: on.map(str::to_owned),
            id,
            why,
        });
    };
    if servers.len() < 2 {
        let why = "Most registrars want at least two name servers. Both may lead to the same \
                   computer.";
        say(None, "one_server", why.into());
    }
    for record in servers {
        let Ok(server) = Server::of(domain, record) else {
            continue;
        };
        let (on, host) = (Some(record.id.as_str()), data::plain(&server.host));
        if domain.zone_of(&server.host) && server.ips.is_empty() {
            let why = format!(
                "{host} is a name in this domain, so nobody can find it without its address."
            );
            say(on, "no_address", why);
        }
        for ip in &server.ips {
            if is_private(*ip) {
                let why = format!(
                    "{ip} only works inside one network. The world needs a public address."
                );
                say(on, "private", why);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints(records: &[(&str, &str, &str)]) -> Vec<String> {
        let domain = data::domain("example.test").unwrap();
        let records = records.iter().enumerate().map(|(n, (name, kind, value))| {
            let it = Record::new("record", n.to_string()).with("name", *name);
            it.with("type", *kind).with("value", *value)
        });
        let records: Vec<_> = records.collect();
        let server = Record::new("server", "s")
            .with("host", "ns1")
            .with("ipv4", "192.0.2.53");
        let said = all(&domain, &[server], &records).into_iter();
        said.map(|h| format!("{} {}", h.on.unwrap_or_default(), h.id))
            .collect()
    }

    #[test]
    fn says_what_people_get_wrong() {
        for (records, says) in [
            (
                &[("@", "CNAME", "web.other.test")][..],
                &["0 alias_at_top"][..],
            ),
            (&[("www", "CNAME", "www")], &["0 itself"]),
            (&[("@", "MX", "10 mail")], &["0 leads_nowhere"]),
            (
                &[("@", "MX", "10 mail"), ("mail", "CNAME", "x.other.test")],
                &["0 to_an_alias"],
            ),
            (
                &[("a", "CNAME", "x.other.test"), ("a", "TXT", "here")],
                &["0 alias_and_more"],
            ),
            (
                &[
                    ("a", "CNAME", "x.other.test"),
                    ("a", "CNAME", "y.other.test"),
                ],
                &["0 two_aliases"],
            ),
            (
                &[("lab", "NS", "ns.lab"), ("ns.lab", "A", "192.0.2.7")],
                &["0 meant_here"],
            ),
            (
                &[("a", "A", "192.0.2.1"), ("a", "A", "192.0.2.1")],
                &["1 here_already"],
            ),
            (&[("home", "A", "192.168.1.4")], &["0 private"]),
            (&[("home", "AAAA", "fd12::1")], &["0 private"]),
            (&[("other.com", "A", "192.0.2.1")], &["0 odd_name"]),
            (&[("@", "TXT", "v=spf1 mx +all")], &["0 open_to_all"]),
            (&[("@", "TXT", "v=spf1 mx")], &["0 no_end"]),
            (
                &[("@", "TXT", "v=spf1 -all"), ("@", "TXT", "v=spf1 mx ~all")],
                &["1 twice"],
            ),
            (&[("@", "TXT", "v=DMARC1; p=none")], &["0 wrong_name"]),
            (&[("_dmarc", "TXT", "v=DMARC1")], &["0 no_policy"]),
            (&[("_dmarc", "A", "192.0.2.1")], &["0 wrong_type"]),
            (&[("key", "TXT", "v=DKIM1; p=abc")], &["0 wrong_name"]),
        ] {
            assert_eq!(hints(records), says, "{records:?}");
        }
        let long: String = (0..11).map(|n| format!("include:s{n}.test ")).collect();
        let long = format!("v=spf1 {long} ~all");
        assert_eq!(hints(&[("@", "TXT", &long)]), ["0 too_many"]);
    }

    #[test]
    fn thousands_of_records_take_a_moment() {
        let names: Vec<_> = (0..10_000).map(|n| format!("host{n}")).collect();
        let records: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), "CNAME", "gone"))
            .collect();
        let start = std::time::Instant::now();
        assert_eq!(hints(&records).len(), 10_000);
        // It was minutes when each looked at all others.
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn says_nothing_about_what_is_fine() {
        let fine = [
            ("@", "A", "192.0.2.1"),
            ("@", "AAAA", "2001:db8::1"),
            ("@", "MX", "10 mail"),
            ("@", "MX", "20 backup.other.test"),
            ("mail", "A", "192.0.2.2"),
            ("www", "CNAME", "@"),
            ("lab", "NS", "ns1"),
            ("*.dev", "A", "192.0.2.3"),
            ("shop", "CNAME", "any.dev"),
            ("@", "TXT", "v=spf1 mx include:relay.other.test ~all"),
            (
                "_dmarc",
                "TXT",
                "v=DMARC1; p=none; rua=mailto:post@example.test",
            ),
            ("one._domainkey", "TXT", "v=DKIM1; k=rsa; p=abc"),
            ("_sip._tcp", "SRV", "1 5 5060 mail"),
            ("none", "MX", "0 ."),
        ];
        assert_eq!(hints(&fine), [""; 0]);
    }

    #[test]
    fn name_servers_have_mistakes_of_their_own() {
        let domain = data::domain("example.test").unwrap();
        let server = |host: &str, ip: &str| {
            Record::new("server", host)
                .with("host", host)
                .with("ipv4", ip)
        };
        let ids = |all: &[Record]| -> Vec<_> {
            servers(&domain, all).into_iter().map(|h| h.id).collect()
        };
        assert_eq!(ids(&[]), ["one_server"]);
        assert_eq!(
            ids(&[server("ns1", ""), server("ns2", "10.0.0.1")]),
            ["no_address", "private"]
        );
        assert_eq!(
            ids(&[server("ns1", "192.0.2.1"), server("ns.other.test", "")]),
            [""; 0]
        );
    }
}
