//! Mail for the domain: which addresses it has and where they lead, and the
//! records that others need to find this server and to believe it.
//!
//! The mail itself is no business of this driver. It says who has an address
//! through the shape `addresses`, and how mail goes out through `mail` in the shape
//! `domains`. Whoever takes mail in or sends it looks there.

use crate::data::{self, Data};
use crate::{All, DOMAIN, Domains, field, put};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hickory_proto::rr::{Name, RData};
use nbk_driver::*;
use std::net::{IpAddr, SocketAddr};

/// The key that signs, among the secrets of the node. Others read this name in
/// the contract.
const KEY: &str = "dkim";
/// The type of record of an address.
const ADDRESS: &str = "address";
/// The front of an address that stands for everything nobody else has.
const ANY: &str = "*";
/// What somebody can set about how mail goes out.
const SENDING: [&str; 6] = [
    "relay_host",
    "relay_port",
    "relay_tls",
    "relay_user",
    "relay_spf",
    "daily",
];

/// Where this server takes mail, if it does.
#[derive(Debug, Clone)]
pub struct Door {
    /// The address it listens at.
    pub at: SocketAddr,
    /// What it calls itself, if whoever runs it said so.
    pub name: Option<String>,
}

fn of(domain: &Record) -> Option<&Fields> {
    domain.fields.get("mail").and_then(Value::as_object)
}

fn text<'a>(mail: &'a Fields, id: &str) -> &'a str {
    mail.get(id).and_then(Value::as_str).unwrap_or_default()
}

/// The part of an address before the `@`, in small letters. Without anything that
/// would mean something else to another server.
fn front(typed: &str, domain: &str) -> Result<String> {
    let wrong = |why: &str| Err(Error::bad_input("name", why));
    let typed = typed.trim().to_lowercase();
    let front = match typed.rsplit_once('@') {
        Some((front, of)) if of == domain => front,
        Some(_) => return wrong("belongs to another domain"),
        None => typed.as_str(),
    };
    if front == ANY {
        return Ok(front.into());
    }
    let fits = |c: char| c.is_ascii_alphanumeric() || "._-'".contains(c);
    if front.contains('+') {
        return wrong("cannot have a + in it. What comes after one is left to whoever writes");
    }
    if front.is_empty() || !front.chars().all(fits) {
        return wrong("has only letters, digits, dots and dashes, as in sam.reed");
    }
    if front.starts_with('.') || front.ends_with('.') || front.contains("..") {
        return wrong("has a dot too many");
    }
    if front.len() > 64 {
        return wrong("is too long");
    }
    Ok(front.into())
}

/// A node somebody chose, and nothing inside it.
fn whole(to: &str) -> Result<&str> {
    let fits = to.starts_with("node:") && !to.contains(['#', '/']);
    let why = "is not something that can take mail";
    fits.then_some(to)
        .ok_or_else(|| Error::bad_input("to", why))
}

/// A record that others look at before they send mail here or take it from here.
#[derive(Debug, Clone, PartialEq)]
struct Need {
    id: &'static str,
    /// In front of the domain.
    name: String,
    kind: &'static str,
    /// Empty if nobody can know it but the person.
    value: String,
    priority: Option<u16>,
    state: State,
    /// What is there in its place.
    now: Vec<String>,
    /// It works without.
    optional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    There,
    Missing,
    /// Something else is there, which has to change.
    Other,
}

impl Need {
    fn json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "type": self.kind,
            "value": self.value,
            "priority": self.priority,
            "state": match self.state {
                State::There => "there",
                State::Missing => "missing",
                State::Other => "other",
            },
            "now": self.now,
            "optional": self.optional,
        })
    }
}

/// Every record that is switched on, with what it means.
fn read(all: &All) -> Vec<(&Record, Data)> {
    let on = all.records.iter().filter(|r| !r.yes("off"));
    on.filter_map(|record| Some((record, Data::of(&all.name, record).ok()?)))
        .collect()
}

fn begins(data: &Data, what: &str) -> bool {
    let start = data.value.trim_start().get(..what.len());
    data.kind == "TXT" && start.is_some_and(|start| start.eq_ignore_ascii_case(what))
}

/// What SPF has to say so that mail from here is believed.
fn sender(mail: &Fields) -> String {
    match (text(mail, "relay_host"), text(mail, "relay_spf")) {
        ("", _) => "mx".into(),
        (_, spf) => spf.into(),
    }
}

/// Puts something in an SPF record before its end. Mail servers stop at `all`.
fn with_sender(spf: &str, new: &str) -> String {
    let mut words: Vec<_> = spf.split_whitespace().collect();
    let is_end = |word: &&str| {
        let word = word.trim_start_matches(['+', '-', '~', '?']).to_lowercase();
        word == "all" || word.starts_with("redirect=")
    };
    let end = words.iter().position(is_end).unwrap_or(words.len());
    words.insert(end, new);
    words.join(" ")
}

/// Everything mail needs in the domain, and what is there of it.
fn needs(all: &All, mail: &Fields) -> Vec<Need> {
    let own = all.shown();
    let known = read(all);
    let at = |name: &str, kinds: &[&str]| -> Vec<&Data> {
        let fits = known.iter().map(|(_, data)| data);
        let fits = fits.filter(|data| data.name == name && kinds.contains(&data.kind));
        fits.collect()
    };
    let mut out = Vec::new();
    let mut say = |id, name: &str, kind, value: String, state, now| {
        out.push(Need {
            id,
            name: name.into(),
            kind,
            value,
            priority: (kind == "MX").then_some(10),
            state,
            now,
            optional: id == "reports",
        });
    };

    let host = text(mail, "host");
    let to = data::target(&all.name, host).unwrap_or_else(|_| all.name.clone());
    // Mail goes to the lowest number first, so ours has to have it.
    let mut lead: Vec<(u16, &Name)> = Vec::new();
    for data in at("@", &["MX"]) {
        if let RData::MX(mx) = &data.wire {
            lead.push((mx.preference, &mx.exchange));
        }
    }
    let first = lead.iter().map(|(number, _)| *number).min();
    let state = match first {
        None => State::Missing,
        Some(first) if lead.contains(&(first, &to)) => State::There,
        Some(_) => State::Other,
    };
    let shown = lead
        .iter()
        .map(|(n, to)| format!("{n} {}", data::plain(to)));
    say("mx", "@", "MX", host.into(), state, shown.collect());

    if let Some(name) = host.strip_suffix(&format!(".{own}")) {
        let there = at(name, &["A", "AAAA", "CNAME"]);
        let is_server = |s: &&Record| {
            s.text("host") == host && !(s.text("ipv4").is_empty() && s.text("ipv6").is_empty())
        };
        let is_there = !there.is_empty() || all.servers.iter().any(|s| is_server(&s));
        // Most have one address, and the name servers know it already.
        let mut ips = all.servers.iter().map(|s| s.text("ipv4"));
        let ip = ips.find(|ip| !ip.is_empty()).unwrap_or_default();
        let state = if is_there {
            State::There
        } else {
            State::Missing
        };
        let shown = there.iter().map(|data| data.value.clone()).collect();
        say("address", name, "A", ip.into(), state, shown);
    }

    let sender = sender(mail);
    let spf = at("@", &["TXT"]);
    let spf: Vec<_> = spf.iter().filter(|data| begins(data, "v=spf1")).collect();
    let (value, state) = match spf.first() {
        None => (format!("v=spf1 {sender} ~all"), State::Missing),
        Some(there) => {
            let value = there.value.to_lowercase();
            let has = |new: &str| value.split_whitespace().any(|w| w == new);
            let by_name = format!("a:{host}");
            let fine = sender
                .split_whitespace()
                .all(|new| has(new) || has(&format!("+{new}")))
                || (sender == "mx" && has(&by_name));
            match fine {
                true => (there.value.clone(), State::There),
                false => (with_sender(&there.value, &sender), State::Other),
            }
        }
    };
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = spf.iter().map(|data| data.value.clone()).collect();
    say("spf", "@", "TXT", value, state, shown);

    let name = format!("{}._domainkey", text(mail, "selector"));
    let value = format!("v=DKIM1; k=rsa; p={}", text(mail, "key"));
    let there = at(&name, &["TXT", "CNAME"]);
    let state = match there[..] {
        [] => State::Missing,
        [one] if tight(&one.value) == tight(&value) => State::There,
        _ => State::Other,
    };
    let shown = there.iter().map(|data| data.value.clone()).collect();
    say("dkim", &name, "TXT", value, state, shown);

    for (id, name, begin, value) in [
        (
            "dmarc",
            "_dmarc",
            "v=dmarc1",
            "v=DMARC1; p=quarantine".to_owned(),
        ),
        (
            "reports",
            "_smtp._tls",
            "v=tlsrptv1",
            format!("v=TLSRPTv1; rua=mailto:postmaster@{own}"),
        ),
    ] {
        let there = at(name, &["TXT", "CNAME"]);
        // How strict it is, or who gets the reports, is up to them.
        let fine = there
            .iter()
            .any(|data| begins(data, begin) || data.kind == "CNAME");
        let state = if fine { State::There } else { State::Missing };
        let shown = there.iter().map(|data| data.value.clone()).collect();
        say(id, name, "TXT", value, state, shown);
    }
    out
}

/// A text as it is compared: without the marks and spaces that it got on the way.
fn tight(text: &str) -> String {
    let plain = text.chars().filter(|c| !c.is_whitespace() && *c != '"');
    plain.collect()
}

impl Domains {
    /// Has mail from now on, unless it does already.
    async fn turn_on(&self, cx: &Cx, all: &mut All, host: &str) -> Result<bool> {
        if of(&all.domain).is_some() {
            return Ok(false);
        }
        all.is_ours()?;
        let own = all.shown();
        let host = match (host, self.mail.as_ref().and_then(|door| door.name.as_ref())) {
            ("", Some(name)) => name.clone(),
            ("", None) => format!("mail.{own}"),
            (typed, _) => typed.to_owned(),
        };
        let host = named(&all.name, &host)?;
        let key = STANDARD.encode(cx.key(KEY).await?);
        // A name of its own, so that it never gets in the way of another sender.
        let selector = "nodeblack";
        let mail = json!({ "host": host, "selector": selector, "key": key });
        put(&mut all.domain, "mail", Some(mail));
        Ok(true)
    }

    pub(crate) async fn mail_on(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let mut all = All::of(cx).await?;
        if !self.turn_on(cx, &mut all, field(input, "host")).await? {
            return Ok(Outcome::default());
        }
        Ok(Outcome::default()
            .say("mail_on", &all.domain)
            .put(all.domain))
    }

    pub(crate) async fn mail_off(&self, cx: &Cx) -> Result<Outcome> {
        let mut domain = cx.record(DOMAIN, DOMAIN).await?;
        put(&mut domain, "mail", None);
        Ok(Outcome::default().say("mail_off", &domain).put(domain))
    }

    /// Everything the page shows about mail.
    pub(crate) async fn mail(&self, cx: &Cx) -> Result<Outcome> {
        let all = All::of(cx).await?;
        let nothing = Fields::new();
        let mail = of(&all.domain);
        let needs = mail.map(|mail| needs(&all, mail)).unwrap_or_default();
        let shown = |id: &&str| {
            let mail = mail.unwrap_or(&nothing);
            Some(((*id).to_owned(), mail.get(*id)?.clone()))
        };
        let known = cx.secret("relay_password").await?.is_some();
        Ok(Outcome::default().reply(json!({
            "name": all.shown(),
            "on": mail.is_some(),
            // One that comes from another server has its addresses there.
            "elsewhere": !all.domain.text("from").is_empty(),
            "host": mail.map(|mail| text(mail, "host")),
            "sending": SENDING.iter().filter_map(shown).collect::<Fields>(),
            "relay_password": known,
            "needs": needs.iter().map(Need::json).collect::<Vec<_>>(),
            "listens_at": self.mail.as_ref().map(|door| door.at.to_string()),
            "calls_itself": self.mail.as_ref().and_then(|door| door.name.clone()),
        })))
    }

    /// How mail goes out, and under which name.
    pub(crate) async fn mail_settings(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let mut all = All::of(cx).await?;
        self.turn_on(cx, &mut all, "").await?;
        let mut mail = of(&all.domain).cloned().unwrap_or_default();
        if !field(input, "host").is_empty() {
            let host = named(&all.name, field(input, "host"))?;
            mail.insert("host".into(), host.into());
        }
        for id in SENDING {
            match input.get(id) {
                None => {}
                Some(Value::Null) => drop(mail.remove(id)),
                Some(Value::String(text)) if text.trim().is_empty() => drop(mail.remove(id)),
                Some(Value::String(text)) => {
                    mail.insert(id.into(), text.trim().into());
                }
                Some(value) => {
                    mail.insert(id.into(), value.clone());
                }
            }
        }
        let relay = text(&mail, "relay_host").to_owned();
        if relay.is_empty() {
            mail.retain(|id, _| !id.starts_with("relay_"));
        } else if relay.parse::<IpAddr>().is_err() {
            named(&all.name, &relay).map_err(|e| match e {
                Error::BadInput { why, .. } => Error::bad_input("relay_host", why),
                other => other,
            })?;
        }
        put(&mut all.domain, "mail", Some(mail.into()));
        Ok(Outcome::default()
            .say("mail_settings", &all.domain)
            .put(all.domain))
    }

    /// Adds what is missing. What is there and says something else is only touched
    /// if somebody wants that, and then an undo brings it back.
    pub(crate) async fn mail_records(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let off = || Error::bad_input("on", "has no mail here yet");
        let mail = of(&all.domain).ok_or_else(off)?;
        let only = input.get("only").and_then(Value::as_array);
        let wanted = |need: &Need| match only {
            Some(only) => only.iter().any(|id| id.as_str() == Some(need.id)),
            None => !need.optional,
        };
        let replace = input.get("replace").and_then(Value::as_bool) == Some(true);
        let mut out = Outcome::default();
        let (mut added, mut left) = (0, Vec::new());
        for need in needs(&all, mail).into_iter().filter(wanted) {
            match need.state {
                State::There => continue,
                State::Other if !replace => {
                    left.push(need.id);
                    continue;
                }
                State::Other => {
                    for (record, data) in read(&all) {
                        let same = match need.id {
                            "mx" => data.kind == "MX" && data.name == "@",
                            "spf" => data.name == "@" && begins(&data, "v=spf1"),
                            _ => data.name == need.name,
                        };
                        if !same {
                            continue;
                        }
                        let mut record = record.clone();
                        put(&mut record, "off", Some(true.into()));
                        out = out.put(record);
                    }
                }
                State::Missing => {}
            }
            let typed = |id: &str| Some(field(input, id)).filter(|ip| !ip.is_empty());
            let values = match need.id {
                "address" => {
                    let four = typed("ipv4").map(|ip| ("A", ip.to_owned()));
                    let six = typed("ipv6").map(|ip| ("AAAA", ip.to_owned()));
                    let mut ips: Vec<_> = four.into_iter().chain(six).collect();
                    if ips.is_empty() {
                        ips.push((need.kind, need.value.clone()));
                    }
                    ips
                }
                _ => vec![(need.kind, need.value.clone())],
            };
            for (kind, value) in values {
                if value.is_empty() {
                    left.push(need.id);
                    continue;
                }
                let priority = need.priority.map(i64::from);
                let data = data::read(&all.name, &need.name, kind, &value, priority, None);
                let data = data.map_err(|e| match (need.id, kind, e) {
                    ("address", "A", Error::BadInput { why, .. }) => Error::bad_input("ipv4", why),
                    ("address", _, Error::BadInput { why, .. }) => Error::bad_input("ipv6", why),
                    (_, _, other) => other,
                })?;
                let mut record = Record::new("record", cx.new_id());
                data.into(&mut record);
                out = out.put(record);
                added += 1;
            }
        }
        if added > 0 {
            let line = Record::new("record", "").with("count", added);
            out = out.say("mail_records", &line);
        }
        Ok(out.reply(json!({ "added": added, "left": left })))
    }

    pub(crate) async fn add_address(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let mut all = All::of(cx).await?;
        let own = all.shown();
        let front = front(field(input, "name"), &own)?;
        let to = whole(field(input, "to"))?;
        let address = format!("{front}@{own}");
        let same = Query::of(ADDRESS, 1).only("address", Is::Equal, address.as_str());
        if !cx.records(&same).await?.is_empty() {
            return Err(Error::bad_input("name", format!("is taken: {address}")));
        }
        let mut out = Outcome::default();
        if self.turn_on(cx, &mut all, "").await? {
            out = out.put(all.domain.clone());
        }
        let missing = of(&all.domain).map(|mail| needs(&all, mail));
        let missing = missing.unwrap_or_default().into_iter();
        let missing = missing.filter(|need| need.state != State::There && !need.optional);
        let new = Record::new(ADDRESS, cx.new_id())
            .with("address", address.as_str())
            .with("to", to);
        Ok(out
            .reply(json!({
                "id": new.id, "address": address, "records_missing": missing.count(),
            }))
            .say("address", &about(&new))
            .put(new))
    }

    pub(crate) async fn change_address(&self, old: &Record, input: &Fields) -> Result<Outcome> {
        let new = old.clone().with("to", whole(field(input, "to"))?);
        Ok(Outcome::default().say("address", &about(&new)).put(new))
    }

    /// What the world sees of it. It asks for the names and nothing else, and does
    /// not try the port: only somebody outside can tell whether that is open.
    pub(crate) async fn look_at_mail(&self, cx: &Cx) -> Result<Outcome> {
        let all = All::of(cx).await?;
        let off = || Error::bad_input("on", "has no mail here yet");
        let mail = of(&all.domain).ok_or_else(off)?;
        let (own, host) = (all.shown(), text(mail, "host"));
        let mut out = Vec::new();
        let mut say = |id: &str, state: &str, sees: Vec<String>| {
            out.push(json!({ "id": id, "state": state, "sees": sees }));
        };
        let state = |fine: bool, sees: &[String]| match (fine, sees) {
            (true, _) => "fine",
            (false, []) => "missing",
            (false, _) => "other",
        };
        let mut lead: Vec<(u16, String)> = Vec::new();
        for line in cx.lookup(&own, "MX").await? {
            if let Some((number, to)) = line.split_once(' ') {
                let to = to.trim().trim_end_matches('.').to_lowercase();
                lead.push((number.parse().unwrap_or(u16::MAX), to));
            }
        }
        lead.sort();
        let sees: Vec<_> = lead.iter().map(|(n, to)| format!("{n} {to}")).collect();
        let fine = lead.first().is_some_and(|(_, to)| to == host);
        say("mx", state(fine, &sees), sees);

        let mut ips = cx.lookup(host, "A").await?;
        ips.extend(cx.lookup(host, "AAAA").await?);
        say("address", state(!ips.is_empty(), &ips), ips.clone());
        // Many servers take no mail from an address that is not named like the server.
        if text(mail, "relay_host").is_empty() {
            let mut names = Vec::new();
            for ip in ips.iter().filter_map(|ip| ip.parse::<IpAddr>().ok()) {
                let back = cx.lookup(&Name::from(ip).to_ascii(), "PTR").await?;
                let back = back.iter().map(|n| n.trim_end_matches('.').to_lowercase());
                names.extend(back);
            }
            let fine = names.iter().any(|name| name == host);
            say("back", state(fine, &names), names);
        }
        for need in needs(&all, mail) {
            let begin = match need.id {
                "spf" => "v=spf1",
                "dkim" => "v=dkim1",
                "dmarc" => "v=dmarc1",
                _ => continue,
            };
            let name = match need.name.as_str() {
                "@" => own.clone(),
                front => format!("{front}.{own}"),
            };
            let sees = cx.lookup(&name, "TXT").await?;
            let sees: Vec<_> = sees.iter().map(|text| text.replace('"', "")).collect();
            let of_it = |text: &&String| text.trim_start().to_lowercase().starts_with(begin);
            let sees: Vec<_> = sees.iter().filter(of_it).cloned().collect();
            let fine = match need.id {
                "dmarc" => !sees.is_empty(),
                // What is kept here now, whatever it says.
                "spf" if need.state == State::There => need
                    .now
                    .iter()
                    .any(|now| sees.iter().any(|s| tight(s) == tight(now))),
                _ => sees.iter().any(|text| tight(text) == tight(&need.value)),
            };
            say(need.id, state(fine, &sees), sees);
        }
        Ok(Outcome::default().reply(json!({ "sees": out })))
    }
}

/// The name of a server, whole.
fn named(domain: &Name, text: &str) -> Result<String> {
    let host = data::target(domain, text).map_err(|why| Error::bad_input("host", why))?;
    match host.num_labels() < 2 || host.is_wildcard() {
        true => Err(Error::bad_input("host", "is not the name of a server")),
        false => Ok(data::plain(&host)),
    }
}

/// An address, for a sentence.
pub(crate) fn about(address: &Record) -> Record {
    let shown = match address.text("address").strip_prefix("*@") {
        Some(domain) => format!("everything else at {domain}"),
        None => address.text("address").to_owned(),
    };
    Record::new(ADDRESS, &address.id).with("address", shown)
}

/// Looks at a change to an address, whoever makes it.
pub(crate) fn check(domain: &Name, after: &Record) -> Result<()> {
    let own = data::plain(domain);
    let address = after.text("address");
    let kept = address.rsplit_once('@').filter(|(_, of)| *of == own);
    let (kept, _) = kept.ok_or_else(|| Error::bad_input("address", "is of another domain"))?;
    if front(kept, &own)? != kept {
        return Err(Error::bad_input("address", "is not in small letters"));
    }
    whole(after.text("to")).map(drop)
}

/// Whether two states of a domain send mail through the same server. That is for
/// whoever decides about access, because everything that goes out passes there.
pub(crate) fn same_way(before: &Record, after: &Record) -> bool {
    let nothing = Fields::new();
    let (before, after) = (of(before), of(after));
    let (before, after) = (before.unwrap_or(&nothing), after.unwrap_or(&nothing));
    SENDING.iter().all(|id| before.get(*id) == after.get(*id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_has_a_plain_front() {
        for (typed, is) in [
            ("Sam", "sam"),
            (" sam.reed@Example.TEST ", "sam.reed"),
            ("*", "*"),
            ("o'neil-2_x", "o'neil-2_x"),
        ] {
            assert_eq!(front(typed, "example.test").unwrap(), is);
        }
        let long = "x".repeat(65);
        for typed in [
            "",
            "@",
            "sam@other.test",
            "a b",
            "a+b",
            ".a",
            "a.",
            "a..b",
            "a*",
            "ü",
            "a@b",
            "\"a\"",
            "a%b",
            "a!b",
            "a\r\n",
            &long,
        ] {
            let read = front(typed, "example.test");
            if typed == "a\r\n" {
                // Only at the ends, where people paste it along.
                assert_eq!(read.unwrap(), "a");
                continue;
            }
            assert!(read.is_err(), "{typed:?}: {read:?}");
        }
    }

    #[test]
    fn a_sender_goes_before_the_end() {
        for (spf, is) in [
            ("v=spf1 -all", "v=spf1 mx -all"),
            (
                "v=spf1 include:x.test ~all",
                "v=spf1 include:x.test mx ~all",
            ),
            ("v=spf1 a", "v=spf1 a mx"),
            (
                "v=spf1 redirect=_spf.x.test",
                "v=spf1 mx redirect=_spf.x.test",
            ),
        ] {
            assert_eq!(with_sender(spf, "mx"), is);
        }
    }
}
