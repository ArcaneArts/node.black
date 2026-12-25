//! A domain on two servers: one where people change it, and one that fetches it
//! from there and answers as well. That is how a server at home gets one with a
//! public address in front.
//!
//! The one that has it tells the other when something changed, and the other comes
//! and fetches all of it with a key both know. If the word gets lost, it finds out
//! by itself within minutes.

use crate::data::{self, Data};
use crate::fetch::{Kept, Other, place};
use crate::{All, DOMAIN, Domains, Name, field, file, key_name, put, take};
use nbk_driver::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How long after a change others are told, in milliseconds. By then the name
/// server here has it too.
pub(crate) const SETTLED: Time = 3000;
/// How often in a row somebody is told who does not answer.
const TRIES: u32 = 8;
/// How often a copy may fail before people hear of it, and how often a day it is
/// noted that all is well.
const PATIENT: u32 = 3;
const NOTED: Time = 6 * 60 * 60 * 1000;

/// What the next run has to know.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    fails: u32,
}

fn memo(fails: u32) -> Value {
    json!({ "fails": fails })
}

fn fails(memo: Value) -> u32 {
    let memo: Memo = serde_json::from_value(memo).unwrap_or_default();
    memo.fails
}

impl Domains {
    /// Fetches all of a domain, and makes the records here the same.
    async fn fetched(&self, cx: &Cx, all: &All, from: &str, key: &str) -> Result<Outcome> {
        let to = place(from, self.port).map_err(|e| match e {
            Error::BadInput { why, .. } => Error::bad_input("from", why),
            e => e,
        })?;
        let name =
            Name::from_ascii(key).map_err(|e| Error::bad_input("key_name", e.to_string()))?;
        let key = Kept { cx, name };
        let mut other = Other::open(cx, &to).await?;
        let now = u64::try_from(cx.now / 1000).unwrap_or_default();
        let (soa, found) = other.all(&all.name, &key, now).await?;
        let mut new = Vec::new();
        for one in found {
            let kind = one.record_type().to_string();
            // One of a type we do not know has a number for a name.
            let kind = if kind == "TYPE43" { "DS".into() } else { kind };
            let value = one.data.to_string();
            let value = match &one.data {
                hickory_proto::rr::RData::TXT(txt) => {
                    let bytes = txt.txt_data.concat();
                    String::from_utf8_lossy(&bytes).into_owned()
                }
                hickory_proto::rr::RData::Unknown { rdata, .. } if kind == "DS" => {
                    ds(&rdata.anything)
                }
                _ => value,
            };
            let owner = data::plain(&one.name);
            let ttl = Some(i64::from(one.ttl)).filter(|ttl| *ttl > 0);
            // What cannot be read here is not passed on. The other server still
            // has it.
            if let Ok(data) = data::read(&all.name, &owner, &kind, &value, None, ttl) {
                new.push((data, None));
            }
        }
        let mut out = take(cx, all, new, true)?.out;
        let mut domain = all.domain.clone();
        put(&mut domain, "from", Some(from.into()));
        put(&mut domain, "key_name", Some(name_of(&key.name).into()));
        put(&mut domain, "soa", Some(soa.to_string().into()));
        put(&mut domain, "fetched", Some(cx.now.into()));
        put(&mut domain, "problem", None);
        out = out.put(domain);
        // A copy has the name servers that came with it.
        for server in &all.servers {
            out = out.remove(server);
        }
        Ok(out)
    }

    /// Has a domain fetched from another server from now on. It is fetched right
    /// away, so whoever typed something wrong hears it.
    pub(crate) async fn follow(&self, cx: &Cx, all: All, input: &Fields) -> Result<Outcome> {
        let from = field(input, "from");
        let key = key_name(field(input, "key_name"))?;
        if field(input, "key").is_empty() {
            return Err(Error::bad_input("key", "is missing"));
        }
        let mut out = self.fetched(cx, &all, from, &key).await?;
        // Nobody can fetch from a copy, or two of them could follow each other.
        for reader in cx.all(Query::of("reader", 0)).await? {
            out = out.remove(&reader);
        }
        let line = all.domain.clone().with("from", from);
        Ok(out
            .reply(json!({ "name": all.shown() }))
            .say("follows", &line))
    }

    /// Looks whether something changed where a domain is fetched from.
    pub(crate) async fn fetch(&self, cx: &Cx, last: Value) -> Result<Outcome> {
        let Some(domain) = cx.find(DOMAIN, DOMAIN).await? else {
            return Ok(Outcome::default());
        };
        let from = domain.text("from").to_owned();
        if from.is_empty() {
            return Ok(Outcome::default());
        }
        let all = All::of(cx).await?;
        let looked = async {
            let mut other = Other::open(cx, &place(&from, self.port)?).await?;
            let there = other.serial(&all.name).await?;
            let here = domain.text("soa").split_whitespace().nth(2);
            match here.and_then(|here| here.parse().ok()) == Some(there) {
                true => Ok(None),
                false => self
                    .fetched(cx, &all, &from, domain.text("key_name"))
                    .await
                    .map(Some),
            }
        };
        let mut out = match looked.await {
            Ok(Some(out)) => out.say("fetched", &domain),
            Ok(None) => {
                let noted = domain.number("fetched").unwrap_or_default();
                let mut out = Outcome::default();
                if cx.now - noted >= NOTED || !domain.text("problem").is_empty() {
                    let mut domain = domain;
                    put(&mut domain, "fetched", Some(cx.now.into()));
                    put(&mut domain, "problem", None);
                    out = out.put(domain);
                }
                out
            }
            Err(e @ (Error::Broken { .. } | Error::Conflict { .. })) => return Err(e),
            Err(e) => {
                let fails = fails(last) + 1;
                let mut out = Outcome::default();
                if fails >= PATIENT {
                    let mut domain = domain;
                    let is_new = domain.text("problem").is_empty();
                    put(&mut domain, "problem", Some(sentence(&e).into()));
                    if is_new {
                        out = out.tell(To::Admins, "stuck", &domain);
                    }
                    out = out.put(domain);
                }
                out.memo = memo(fails);
                return Ok(out);
            }
        };
        out.memo = memo(0);
        Ok(out)
    }

    /// Tells every server that fetches this domain that there is something new.
    pub(crate) async fn tell(&self, cx: &Cx, last: Value) -> Result<Outcome> {
        let mut out = Outcome::default();
        let all = All::of(cx).await?;
        let mut left = false;
        for reader in cx.all(Query::of("reader", 0)).await? {
            let told = async {
                let to = place(reader.text("address"), self.port)?;
                Other::open(cx, &to).await?.tell(&all.name).await
            };
            let told = told.await;
            let mut now = reader.clone();
            match told {
                Ok(()) => {
                    put(&mut now, "told", Some(cx.now.into()));
                    put(&mut now, "problem", None);
                }
                Err(e) => {
                    left = true;
                    put(&mut now, "problem", Some(sentence(&e).into()));
                }
            }
            if now != reader {
                out = out.put(now);
            }
        }
        // It looks by itself as well, so nobody has to be told forever.
        let fails = if left { fails(last) + 1 } else { 0 };
        if left && fails < TRIES {
            out = out.wake("tell", cx.now + (60_000 << fails));
        }
        out.memo = memo(if fails < TRIES { fails } else { 0 });
        Ok(out)
    }
}

/// An error as a sentence of its own.
fn sentence(e: &Error) -> String {
    let text = match e {
        Error::BadInput { why, .. } => why.clone(),
        e => e.to_string(),
    };
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    let end = if text.ends_with('.') { "" } else { "." };
    format!("{}{}{end}", first.unwrap_or_default(), chars.as_str())
}

fn name_of(name: &Name) -> String {
    data::plain(name)
}

/// A signed delegation, as it is written.
fn ds(bytes: &[u8]) -> String {
    let [a, b, way, digest, rest @ ..] = bytes else {
        return String::new();
    };
    let hex: String = rest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{} {way} {digest} {hex}", u16::from_be_bytes([*a, *b]))
}

/// Has a domain looked after here again. Its records stay. Those that name the
/// servers of before go, because they are not ours.
pub(crate) async fn unfollow(cx: &Cx) -> Result<Outcome> {
    let all = All::of(cx).await?;
    let mut domain = all.domain.clone();
    if domain.text("from").is_empty() {
        return Ok(Outcome::default());
    }
    for id in ["from", "soa", "fetched", "problem", "key_name"] {
        put(&mut domain, id, None);
    }
    let mut out = Outcome::default().say("no_follow", &domain).put(domain);
    let top = all.records.iter().filter(|record| {
        let data = Data::of(&all.name, record);
        data.is_ok_and(|data| data.kind == "NS" && data.name == "@")
    });
    for record in top {
        let host = record.text("value");
        let ip = |kind: &str| {
            let of = all.records.iter().filter(|r| r.text("type") == kind);
            let is = |r: &&Record| {
                let data = Data::of(&all.name, r).ok();
                data.is_some_and(|data| data::plain(&data.whole) == host)
            };
            of.filter(is).map(|r| Value::from(r.text("value"))).next()
        };
        let mut server = Record::new("server", cx.new_id()).with("host", host);
        put(&mut server, "ipv4", ip("A"));
        put(&mut server, "ipv6", ip("AAAA"));
        out = out.remove(record).put(server);
    }
    Ok(out)
}

/// Finds out whether something changed that the world can see, also through an undo
/// or a device, and has everybody told who fetches it.
pub(crate) async fn notice(cx: &Cx, memo: Value) -> Result<Outcome> {
    if cx.find(DOMAIN, DOMAIN).await?.is_none() {
        return Ok(Outcome::default());
    }
    let all = All::of(cx).await?;
    let text = file::write(&all.domain, &all.servers, &all.records, 0)?;
    let now: String = Sha256::digest(text.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut out = Outcome::default();
    if memo.as_str() != Some(&now) && cx.count(&Query::of("reader", 0)).await? > 0 {
        out = out.wake("tell", cx.now + SETTLED);
    }
    out.memo = now.into();
    Ok(out)
}
