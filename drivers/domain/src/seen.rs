//! What the world sees: whom the registrar says to ask about a domain, and
//! whether that is us.
//!
//! The answer comes straight from the servers of the ending, such as `.org`. They
//! have what the registrar entered. Anybody else may still have what was there
//! yesterday.

use crate::data;
use crate::fetch::Other;
use crate::zone::Server;
use hickory_proto::op::ResponseCode;
use hickory_proto::rr::{Name, RData, RecordType};
use nbk_driver::{Cx, Error, Record, Result, Tls, Value, json};
use std::collections::BTreeMap;

/// How many servers of the ending are tried.
const TRIES: usize = 4;

/// What the ending says about a domain.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Handed {
    /// The name servers, with the addresses that are known up there.
    servers: BTreeMap<String, Vec<String>>,
}

/// Asks the servers of the ending.
async fn handed(cx: &Cx, domain: &Name, port: u16) -> Result<Handed> {
    // The ending can have several parts, as in `example.co.uk`.
    let mut above = domain.base_name();
    let hosts = loop {
        let hosts = cx.lookup(&above.to_ascii(), "NS").await?;
        if !hosts.is_empty() {
            break hosts;
        }
        if above.is_root() {
            let what = "the name servers of the internet".into();
            return Err(Error::Unavailable { what });
        }
        above = above.base_name();
    };
    let mut trouble = None;
    for host in hosts.iter().take(TRIES) {
        let to = nbk_driver::Server {
            host: host.trim_end_matches('.').to_owned(),
            port,
            tls: Tls::Open,
        };
        let asked = async {
            let mut other = Other::open(cx, &to).await?;
            other.ask(domain, RecordType::NS).await
        };
        let answer = match asked.await {
            Ok(answer) => answer,
            Err(e) => {
                trouble = Some(e);
                continue;
            }
        };
        let mut out = Handed::default();
        if answer.metadata.response_code == ResponseCode::NXDomain {
            return Ok(out);
        }
        for one in answer.answers.iter().chain(&answer.authorities) {
            if let (RData::NS(ns), true) = (&one.data, one.name == *domain) {
                out.servers.entry(data::plain(&ns.0)).or_default();
            }
        }
        for one in &answer.additionals {
            if let (Some(ip), Some(ips)) = (
                one.data.ip_addr(),
                out.servers.get_mut(&data::plain(&one.name)),
            ) {
                ips.push(ip.to_string());
            }
        }
        return Ok(out);
    }
    Err(trouble.unwrap_or_else(|| Error::Unavailable {
        what: "the name servers of the ending".into(),
    }))
}

/// Compares what is known up there with what should be. `state` is one of
/// `nothing`, `others`, `partly` and `ours`.
fn compare(domain: &Name, servers: &[Record], handed: &Handed) -> (&'static str, Vec<Value>) {
    let ours: Vec<_> = servers
        .iter()
        .filter_map(|server| Server::of(domain, server).ok())
        .collect();
    let mut all = Vec::new();
    let (mut fine, mut strange) = (0, 0);
    for server in &ours {
        let host = data::plain(&server.host);
        let there = handed.servers.get(&host);
        // Its address is only needed up there if the name is in this domain.
        let mut wants: Vec<_> = match domain.zone_of(&server.host) {
            true => server.ips.iter().map(ToString::to_string).collect(),
            false => Vec::new(),
        };
        let mut has = there.cloned().unwrap_or_default();
        wants.sort();
        has.sort();
        let state = match there {
            None => "missing",
            Some(_) if !domain.zone_of(&server.host) || wants == has => "fine",
            Some(_) => "other_address",
        };
        fine += usize::from(state == "fine");
        all.push(json!({ "host": host, "state": state, "addresses": has }));
    }
    for (host, ips) in &handed.servers {
        if ours.iter().all(|server| data::plain(&server.host) != *host) {
            strange += 1;
            all.push(json!({ "host": host, "state": "not_ours", "addresses": ips }));
        }
    }
    let state = match (handed.servers.len(), fine, strange) {
        (0, ..) => "nothing",
        (all, _, strange) if strange == all => "others",
        (_, fine, 0) if fine == ours.len() => "ours",
        _ => "partly",
    };
    (state, all)
}

/// Looks, and gives what to keep about it.
pub(crate) async fn look(cx: &Cx, domain: &Name, servers: &[Record], port: u16) -> Result<Value> {
    let handed = handed(cx, domain, port).await?;
    let (state, all) = compare(domain, servers, &handed);
    // Whether anybody gets an answer in the end. That can still be the old one.
    let mut serial = Value::Null;
    if state != "nothing"
        && let Ok(found) = cx.lookup(&domain.to_ascii(), "SOA").await
        && let Some(soa) = found.first()
        && let Some(number) = soa.split_whitespace().nth(2)
    {
        serial = number.parse::<u32>().map_or(Value::Null, Value::from);
    }
    Ok(json!({ "at": cx.now, "state": state, "servers": all, "serial": serial }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_the_registrar_is() {
        let domain = data::domain("example.test").unwrap();
        let server = |host: &str, ip: &str| {
            Record::new("server", host)
                .with("host", host)
                .with("ipv4", ip)
        };
        let ours = [server("ns1", "192.0.2.1"), server("ns.other.test", "")];
        let state = |there: &[(&str, &[&str])]| {
            let servers = there.iter().map(|(host, ips)| {
                let ips = ips.iter().map(|ip| (*ip).to_owned()).collect();
                ((*host).to_owned(), ips)
            });
            let handed = Handed {
                servers: servers.collect(),
            };
            compare(&domain, &ours, &handed).0
        };
        let (one, two) = ("ns1.example.test", "ns.other.test");
        assert_eq!(state(&[]), "nothing");
        assert_eq!(state(&[("ns.old.test", &[])]), "others");
        assert_eq!(state(&[(one, &["192.0.2.1"]), (two, &[])]), "ours");
        // Without its address nobody finds the first one.
        assert_eq!(state(&[(one, &[]), (two, &[])]), "partly");
        assert_eq!(state(&[(one, &["192.0.2.9"]), (two, &[])]), "partly");
        assert_eq!(state(&[(one, &["192.0.2.1"])]), "partly");
        let all: &[(&str, &[&str])] = &[(one, &["192.0.2.1"]), (two, &[]), ("ns.old.test", &[])];
        assert_eq!(state(all), "partly");
    }
}
