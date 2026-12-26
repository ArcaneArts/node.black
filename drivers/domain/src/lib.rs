//! A domain: its DNS records, its name servers, when it runs out, and the name
//! server that answers the world for it.
//!
//! The driver keeps the records, and [`serve`] answers questions about them. The
//! two only meet in a [`Zone`], which is made from the records whenever they
//! change. `docs/DOMAINS.md` has the whole picture.

mod copy;
mod data;
mod dates;
mod fetch;
mod file;
mod hints;
mod mail;
mod manifest;
mod registry;
mod seen;
mod server;
mod signed;
mod zone;

pub use hickory_proto::rr::Name;
pub use mail::Door;
pub use server::{Limits, Zones, serve};
pub use signed::Signs;
pub use zone::Zone;

use data::Data;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

/// Every node has one record of this type, with this ID.
pub(crate) const DOMAIN: &str = "domain";
/// The port of every name server.
const PORT: u16 = 53;

/// Adds the `domain` kind.
#[derive(Debug, Clone)]
pub struct Domains {
    /// Where this server answers questions, if it does.
    at: Option<SocketAddr>,
    /// The port other name servers are asked at.
    port: u16,
    /// Where this server takes mail, if it does.
    mail: Option<Door>,
}

impl Default for Domains {
    fn default() -> Self {
        Self {
            at: None,
            port: PORT,
            mail: None,
        }
    }
}

impl Domains {
    /// For a server that answers questions about names here.
    #[must_use]
    pub fn answering(mut self, at: Option<SocketAddr>) -> Self {
        self.at = at;
        self
    }

    /// For a server that takes mail here.
    #[must_use]
    pub fn taking_mail(mut self, door: Option<Door>) -> Self {
        self.mail = door;
        self
    }

    /// Asks other name servers at another port. For tests, where none of them is
    /// on the real one.
    #[must_use]
    pub fn asking_at(mut self, port: u16) -> Self {
        self.port = port;
        self
    }
}

/// Reads the type of record a question is about, for the text of it.
pub(crate) fn about(it: &Record, domain: &str) -> Record {
    let name = match it.text("name") {
        "@" | "" => domain.to_owned(),
        name => format!("{name}.{domain}"),
    };
    let what = format!("{name} ({})", it.text("type"));
    Record::new(&it.kind, &it.id).with("what", what)
}

/// What a node has.
pub(crate) struct All {
    pub domain: Record,
    pub name: Name,
    pub servers: Vec<Record>,
    pub records: Vec<Record>,
}

impl All {
    pub async fn of(cx: &Cx) -> Result<Self> {
        let domain = cx.record(DOMAIN, DOMAIN).await?;
        Ok(Self {
            name: data::domain(domain.text("name"))?,
            servers: cx.all(Query::of("server", 0)).await?,
            records: cx.all(Query::of("record", 0)).await?,
            domain,
        })
    }

    pub fn shown(&self) -> String {
        data::plain(&self.name)
    }

    /// Nobody changes by hand what comes from elsewhere. It would be gone with the
    /// next change there.
    pub fn is_ours(&self) -> Result<()> {
        match self.domain.text("from") {
            "" => Ok(()),
            from => {
                let why = format!("is fetched from {from}. Change it there, and it changes here");
                Err(Error::bad_input("on", why))
            }
        }
    }
}

fn field<'a>(input: &'a Fields, id: &str) -> &'a str {
    let text = input.get(id).and_then(Value::as_str);
    text.unwrap_or_default().trim()
}

/// Sets a field, or clears it if there is nothing to put in.
fn put(record: &mut Record, id: &str, value: Option<Value>) {
    match value.filter(|v| !v.is_null() && v.as_str() != Some("")) {
        Some(value) => record.fields.insert(id.into(), value),
        None => record.fields.remove(id),
    };
}

/// What comes over from a zone file or from another server.
pub(crate) struct Taken {
    pub out: Outcome,
    pub added: usize,
    pub removed: usize,
}

/// Makes the records of a node what a list says. Those that are there already stay
/// the same records.
pub(crate) fn take(
    cx: &Cx,
    all: &All,
    new: Vec<(Data, Option<String>)>,
    replace: bool,
) -> Result<Taken> {
    let mut out = Outcome::default();
    let mut left: BTreeMap<file::Key, Vec<(Data, &Record)>> = BTreeMap::new();
    let mut broken = Vec::new();
    for record in &all.records {
        match Data::of(&all.name, record) {
            Ok(data) => left
                .entry(file::key(&data))
                .or_default()
                .push((data, record)),
            Err(_) => broken.push(record),
        }
    }
    let mut added = 0;
    for (data, note) in new {
        let there = left.get_mut(&file::key(&data));
        if let Some((known, record)) = there.and_then(Vec::pop) {
            if known.ttl != data.ttl && replace {
                let mut record = record.clone();
                data.into(&mut record);
                out = out.put(record);
            }
            continue;
        }
        let mut record = Record::new("record", cx.new_id());
        data.into(&mut record);
        put(&mut record, "note", note.map(Value::from));
        out = out.put(record);
        added += 1;
    }
    let mut removed = 0;
    if replace {
        // What somebody switched off is in no file.
        let left = left.into_values().flatten().map(|(_, record)| record);
        for record in left.chain(broken).filter(|record| !record.yes("off")) {
            out = out.remove(record);
            removed += 1;
        }
    }
    if all.records.len() + added - removed > file::MOST {
        let why = format!("has more than {} records, which do not fit", file::MOST);
        return Err(Error::bad_input("file", why));
    }
    Ok(Taken {
        out,
        added,
        removed,
    })
}

/// The text of a file that somebody brings, from an upload or typed.
async fn brought(cx: &Cx, input: &Fields) -> Result<Option<String>> {
    let bytes = match (field(input, "file"), field(input, "text")) {
        ("", "") => return Ok(None),
        ("", text) => return Ok(Some(text.to_owned())),
        (blob, _) => cx.blob(blob).await?,
    };
    if bytes.len() > file::LARGEST {
        return Err(Error::bad_input("file", "is larger than 4 MB"));
    }
    // Old ones are in other encodings, and only their comments have such letters.
    let text = String::from_utf8(bytes);
    Ok(Some(text.unwrap_or_else(|e| {
        e.as_bytes().iter().map(|b| char::from(*b)).collect()
    })))
}

fn left_out(read: &file::Read) -> Value {
    let all = read.left_out.iter();
    all.map(|(line, why)| json!({ "line": line, "why": why }))
        .collect()
}

impl Domains {
    async fn add(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        if all.records.len() >= file::MOST {
            let why = format!("has {} records already, and more do not fit", file::MOST);
            return Err(Error::bad_input("on", why));
        }
        let mut record = Record::new("record", cx.new_id());
        fill(&all, &mut record, input)?;
        let hints = with(&all, &record);
        Ok(Outcome::default()
            .reply(json!({ "id": record.id, "hints": hints }))
            .say("added", &about(&record, &all.shown()))
            .put(record))
    }

    async fn change(&self, cx: &Cx, old: &Record, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let mut record = old.clone();
        fill(&all, &mut record, input)?;
        if let Some(off) = input.get("off").and_then(Value::as_bool) {
            put(&mut record, "off", off.then_some(true.into()));
        }
        let only_off = {
            let mut same = record.clone();
            put(&mut same, "off", old.fields.get("off").cloned());
            same == *old && record != *old
        };
        let line = match (only_off, record.yes("off")) {
            (false, _) => "changed",
            (true, true) => "off",
            (true, false) => "on",
        };
        let hints = with(&all, &record);
        let mut out = Outcome::default().reply(json!({ "id": record.id, "hints": hints }));
        if record != *old {
            out = out.say(line, &about(&record, &all.shown())).put(record);
        }
        Ok(out)
    }

    async fn remove(&self, cx: &Cx, first: &Record, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let also = input.get("also").and_then(Value::as_array);
        let mut ids: BTreeSet<_> = also
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        ids.insert(&first.id);
        let mut out = Outcome::default();
        let gone = all.records.iter().filter(|r| ids.contains(r.id.as_str()));
        let gone: Vec<_> = gone.collect();
        out = match gone[..] {
            [one] => out.say("removed", &about(one, &all.shown())),
            _ => {
                let count = Record::new("record", "").with("count", gone.len());
                out.say("removed_many", &count)
            }
        };
        Ok(gone.into_iter().fold(out, |out, one| out.remove(one)))
    }

    async fn save_server(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let typed = data::target(&all.name, field(input, "host"));
        let typed = typed.map(|host| data::plain(&host)).unwrap_or_default();
        let mut known = all.servers.iter();
        let mut server = match field(input, "id") {
            // The one with this name, so that nobody has to look up its ID.
            "" => known
                .find(|server| server.text("host") == typed)
                .cloned()
                .unwrap_or_else(|| Record::new("server", cx.new_id())),
            id => cx.record("server", id).await?,
        };
        for id in ["host", "ipv4", "ipv6"] {
            if let Some(value) = input.get(id) {
                let text = value.as_str().map(|text| text.trim().into());
                put(&mut server, id, text);
            }
        }
        let read = zone::Server::of(&all.name, &server)?;
        let host = data::plain(&read.host);
        let same = |other: &&Record| other.id != server.id && other.text("host") == host;
        if all.servers.iter().any(|other| same(&other)) {
            return Err(Error::bad_input("host", "is in the list already"));
        }
        put(&mut server, "host", Some(host.into()));
        let mut servers = all.servers.clone();
        servers.retain(|other| other.id != server.id);
        servers.push(server.clone());
        let hints = hints::servers(&all.name, &servers);
        let hints: Vec<_> = hints.iter().map(hints::Hint::json).collect();
        Ok(Outcome::default()
            .reply(json!({ "id": server.id, "hints": hints }))
            .say("server", &server)
            .put(server))
    }

    async fn details(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let mut domain = cx.record(DOMAIN, DOMAIN).await?;
        for (id, value) in input {
            put(&mut domain, id, Some(value.clone()));
        }
        Ok(Outcome::default().say("details", &domain).put(domain))
    }

    async fn bring_in(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let text = brought(cx, input).await?;
        let text = text.ok_or_else(|| Error::bad_input("file", "is missing"))?;
        let mut read = file::read(&text, Some(&all.name));
        let left = left_out(&read);
        let new = std::mem::take(&mut read.all);
        if new.is_empty() && read.servers.is_empty() {
            let why = match read.left_out.first() {
                Some((line, why)) => format!("has nothing that fits. Line {line}: {why}"),
                None => "has no records in it".into(),
            };
            return Err(Error::bad_input("file", why));
        }
        // The address of a name server is with the server.
        let ours = |data: &Data| {
            let mut servers = all.servers.iter();
            let same = |s: &Record| data::plain(&data.whole) == s.text("host");
            ["A", "AAAA"].contains(&data.kind) && servers.any(same)
        };
        let new = new.into_iter().filter(|(data, _)| !ours(data)).collect();
        let replace = input.get("replace").and_then(Value::as_bool);
        let taken = take(cx, &all, new, replace == Some(true))?;
        let count = json!({
            "added": taken.added,
            "removed": taken.removed,
            "left_out": left,
            "left": read.left,
            "servers": read.servers,
        });
        let mut out = taken.out.reply(count);
        if !out.changes.is_empty() {
            let line = Record::new("record", "")
                .with("added", taken.added)
                .with("removed", taken.removed);
            out = out.say("brought_in", &line);
        }
        Ok(out)
    }

    /// Everything a screen shows that is not a record: what is probably wrong, and
    /// what would be wrong with a record that somebody is writing.
    async fn hints(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        let mut would = Value::Null;
        let mut found = Vec::new();
        if input.contains_key("type") {
            let id = field(input, "id");
            let old = all.records.iter().find(|r| r.id == id).cloned();
            let mut record = old.unwrap_or_else(|| Record::new("record", "new"));
            fill(&all, &mut record, input)?;
            would = json!(record.fields);
            found = with(&all, &record);
        } else {
            let all = hints::all(&all.name, &all.servers, &all.records);
            found.extend(all.iter().map(hints::Hint::json));
        }
        let servers = match all.domain.text("from") {
            "" => hints::servers(&all.name, &all.servers),
            _ => vec![],
        };
        let servers: Vec<_> = servers.iter().map(hints::Hint::json).collect();
        Ok(Outcome::default().reply(json!({
            "hints": found,
            "servers": servers,
            "would": would,
            "answers_at": self.at.map(|at| at.to_string()),
        })))
    }

    async fn look(&self, cx: &Cx) -> Result<Outcome> {
        let all = All::of(cx).await?;
        let seen = seen::look(cx, &all.name, &all.servers, self.port).await?;
        let mut domain = all.domain;
        put(&mut domain, "seen", Some(seen.clone()));
        Ok(Outcome::default()
            .reply(seen)
            .say("looked", &domain)
            .put(domain))
    }

    async fn share_zone(&self, cx: &Cx, input: &Fields) -> Result<Outcome> {
        let all = All::of(cx).await?;
        all.is_ours()?;
        let mut domain = all.domain.clone();
        match (field(input, "key_name"), field(input, "key")) {
            ("", "") if !domain.text("key_name").is_empty() => {}
            ("", _) => return Err(Error::bad_input("key_name", "is missing")),
            (_, "") => return Err(Error::bad_input("key", "is missing")),
            (name, _) => {
                put(&mut domain, "key_name", Some(key_name(name)?.into()));
            }
        }
        let address = field(input, "address");
        fetch::place(address, self.port)?;
        let same = |other: &Record| other.text("address") == address;
        let readers = cx.all(Query::of("reader", 0)).await?;
        let mut out = Outcome::default();
        if !readers.iter().any(same) {
            out = out.put(Record::new("reader", cx.new_id()).with("address", address));
        }
        let line = domain.clone().with("address", address);
        Ok(out
            .say("shared", &line)
            .put(domain)
            .wake("tell", cx.now + copy::SETTLED))
    }

    async fn drop_reader(&self, cx: &Cx, reader: &Record) -> Result<Outcome> {
        let mut out = Outcome::default().say("not_shared", reader).remove(reader);
        let readers = cx.all(Query::of("reader", 0)).await?;
        if readers.iter().all(|other| other.id == reader.id) {
            // With nobody left to use it, the key opens nothing any more.
            let mut domain = cx.record(DOMAIN, DOMAIN).await?;
            put(&mut domain, "key_name", None);
            out = out.put(domain);
        }
        Ok(out)
    }
}

/// The name of a key, as other name servers write it.
fn key_name(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('.').to_lowercase();
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    match !text.is_empty() && text.chars().all(fits) && Name::from_ascii(&text).is_ok() {
        true => Ok(text),
        false => Err(Error::bad_input(
            "key_name",
            "has only letters, digits, dots and dashes, as in second-server",
        )),
    }
}

/// Puts what somebody typed in a record, and tidies it up.
fn fill(all: &All, record: &mut Record, input: &Fields) -> Result<()> {
    for id in ["name", "type", "value", "priority", "ttl", "note"] {
        if let Some(value) = input.get(id) {
            put(record, id, Some(value.clone()));
        }
    }
    // The priority of a type that has none is only left over.
    if input.contains_key("type") && !["MX", "SRV"].contains(&record.text("type")) {
        put(record, "priority", None);
    }
    let data = Data::of(&all.name, record)?;
    if data.kind == "NS" && data.name == "@" {
        let why = "the name servers of the domain itself have a list of their own";
        return Err(Error::bad_input("type", why));
    }
    data.into(record);
    Ok(())
}

/// The hints about one record among all others, as it will be.
fn with(all: &All, record: &Record) -> Vec<Value> {
    let mut records = all.records.clone();
    records.retain(|other| other.id != record.id);
    records.push(record.clone());
    let hints = hints::all(&all.name, &all.servers, &records);
    let own = hints
        .iter()
        .filter(|hint| hint.on.as_ref() == Some(&record.id));
    own.map(hints::Hint::json).collect()
}

#[async_trait]
impl Driver for Domains {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        let from = field(&input, "from");
        let text = match from {
            "" => brought(cx, &input).await?,
            _ => None,
        };
        let typed = match field(&input, "name") {
            "" => None,
            typed => Some(data::domain(typed)?),
        };
        let read = text.map(|text| file::read(&text, typed.as_ref()));
        let name = match (typed, &read) {
            (Some(name), _) => name,
            (None, Some(read)) => read.domain.clone().ok_or_else(|| {
                Error::bad_input("name", "is missing, and the file does not say it either")
            })?,
            // People call the node what the domain is called.
            (None, None) => data::domain(&cx.node.name)?,
        };
        let shown = data::plain(&name);
        if !cx
            .known("domains", "name", shown.as_str())
            .await?
            .is_empty()
        {
            let why = format!("{shown} is looked after on this server already");
            return Err(Error::bad_input("name", why));
        }
        let domain = Record::new(DOMAIN, DOMAIN).with("name", shown.as_str());
        let mut all = All {
            name,
            servers: vec![],
            records: vec![],
            domain,
        };
        if !from.is_empty() {
            return self.follow(cx, all, &input).await;
        }
        for host in ["ns1", "ns2"] {
            let host = format!("{host}.{shown}");
            all.servers
                .push(Record::new("server", cx.new_id()).with("host", host));
        }
        let mut out = Outcome::default().put(all.domain.clone());
        let mut reply = json!({ "name": shown });
        if let Some(mut read) = read {
            let left = left_out(&read);
            let taken = take(cx, &all, std::mem::take(&mut read.all), false)?;
            reply = json!({
                "name": shown,
                "added": taken.added,
                "left_out": left,
                "left": read.left,
                "servers": read.servers,
            });
            out.changes.extend(taken.out.changes);
        }
        out = all.servers.into_iter().fold(out, Outcome::put);
        Ok(out.reply(reply))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let input = &call.input;
        match (call.action.as_str(), &call.on) {
            ("add", _) => self.add(cx, input).await,
            ("change", Some(record)) => self.change(cx, record, input).await,
            ("remove", Some(record)) => self.remove(cx, record, input).await,
            ("save_server", _) => self.save_server(cx, input).await,
            ("remove_server", Some(server)) => {
                All::of(cx).await?.is_ours()?;
                Ok(Outcome::default().say("no_server", server).remove(server))
            }
            ("details", _) => self.details(cx, input).await,
            ("bring_in", _) => self.bring_in(cx, input).await,
            ("hints", _) => self.hints(cx, input).await,
            ("look", _) => self.look(cx).await,
            ("ask_registry", _) => dates::ask(cx).await,
            ("share_zone", _) => self.share_zone(cx, input).await,
            ("drop_reader", Some(reader)) => self.drop_reader(cx, reader).await,
            ("follow", _) => {
                let all = All::of(cx).await?;
                self.follow(cx, all, input).await
            }
            ("unfollow", _) => copy::unfollow(cx).await,
            ("fetch_now", _) => Ok(Outcome::default().wake("fetch", cx.now)),
            ("mail", _) => self.mail(cx).await,
            ("mail_on", _) => self.mail_on(cx, input).await,
            ("mail_off", _) => self.mail_off(cx).await,
            ("mail_settings", _) => self.mail_settings(cx, input).await,
            ("mail_records", _) => self.mail_records(cx, input).await,
            ("look_at_mail", _) => self.look_at_mail(cx).await,
            ("add_address", _) => self.add_address(cx, input).await,
            ("change_address", Some(address)) => self.change_address(address, input).await,
            ("remove_address", Some(address)) => Ok(Outcome::default()
                .say("no_address", &mail::about(address))
                .remove(address)),
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            "dates" => dates::run(cx, memo).await,
            "fetch" => self.fetch(cx, memo).await,
            "notice" => copy::notice(cx, memo).await,
            "tell" => self.tell(cx, memo).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        let by_hand = cx.caller.user.is_some();
        // What it will be fetched from after this step, as far as it changes.
        let mut domain = cx.find(DOMAIN, DOMAIN).await?;
        for edit in edits {
            let is_it = |r: &&Record| r.kind == DOMAIN;
            if edit.record().filter(is_it).is_some() {
                domain = Some(checked(cx, edit)?);
            }
        }
        let Some(domain) = domain else {
            return Ok(());
        };
        let name = data::domain(domain.text("name"))?;
        for edit in edits {
            let kind = edit.record().map(|r| r.kind.as_str()).unwrap_or_default();
            if kind == "reader" && by_hand && cx.caller.level < Level::Admin {
                let needs = Level::Admin;
                return Err(Error::NoAccess { needs });
            }
            let Some(after) = &edit.after else {
                continue;
            };
            match kind {
                "record" => drop(Data::of(&name, after)?),
                "server" => drop(zone::Server::of(&name, after)?),
                "reader" => drop(fetch::place(after.text("address"), self.port)?),
                "address" => mail::check(&name, after)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// A device may change records by itself, but not those of a copy, and no
    /// address. Two of the same name would only be noticed here.
    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        let of = |edit: &Edit| edit.record().map(|r| r.kind.clone()).unwrap_or_default();
        if edits.iter().any(|edit| of(edit) == "address") {
            return Err(Error::bad_input(
                "address",
                "can only be changed with an action",
            ));
        }
        if edits
            .iter()
            .any(|edit| ["record", "server"].contains(&of(edit).as_str()))
        {
            All::of(cx).await?.is_ours()?;
        }
        Ok(Outcome::default())
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<Thing>> {
        let name = file_name(cx).await?;
        if !at.is_empty() {
            return Err(Error::not_found(at));
        }
        let file = Thing {
            path: name,
            what: What::File,
            bytes: None,
            changed: None,
            facts: Fields::new(),
        };
        Ok(Vec::from_iter(after.is_none().then_some(file)))
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        if at != file_name(cx).await? {
            return Err(Error::not_found(at));
        }
        let All {
            domain,
            servers,
            records,
            ..
        } = All::of(cx).await?;
        let text = file::write(&domain, &servers, &records, cx.now)?;
        Ok(Body::of(text))
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(it) = item else {
            return Ok(vec![]);
        };
        let piece = |title: String, words: &[&str]| Piece {
            title,
            text: words.join("\n"),
            ..Piece::default()
        };
        Ok(match it.kind.as_str() {
            DOMAIN => {
                let words = [it.text("registrar"), it.text("note")];
                vec![piece(it.text("name").into(), &words)]
            }
            "record" => {
                let domain = cx.find(DOMAIN, DOMAIN).await?;
                let domain = domain.as_ref().map(|d| d.text("name")).unwrap_or_default();
                let about = about(it, domain);
                let words = [it.text("value"), it.text("note")];
                vec![piece(about.text("what").into(), &words)]
            }
            _ => vec![],
        })
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let records = cx.count(&Query::of("record", 0)).await?;
        let mut out = vec![Stat {
            id: "records".into(),
            name: "Records".into(),
            count: records,
        }];
        let domain = cx.find(DOMAIN, DOMAIN).await?;
        if let Some(days) = domain.and_then(|domain| dates::days(&domain, cx.now)) {
            out.push(Stat {
                id: "days".into(),
                name: "Days until it runs out".into(),
                count: u64::try_from(days).unwrap_or_default(),
            });
        }
        Ok(out)
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        let Some(domain) = cx.find(DOMAIN, DOMAIN).await? else {
            return Ok(Health::Fine);
        };
        let stuck = |why: String, fix: Option<&str>| {
            let fix = fix.map(str::to_owned);
            Ok(Health::Stuck { why, fix })
        };
        if !domain.text("problem").is_empty() {
            let why = domain.text("problem").to_owned();
            return stuck(why, None);
        }
        let on = domain.text("runs_out");
        match dates::days(&domain, cx.now) {
            Some(..0) => stuck(format!("It ran out on {on}."), Some("details")),
            Some(0..=14) if !domain.yes("renews") => {
                stuck(format!("It runs out on {on}."), Some("details"))
            }
            _ => Ok(Health::Fine),
        }
    }
}

/// The zone file below a node.
async fn file_name(cx: &Cx) -> Result<String> {
    let domain = cx.record(DOMAIN, DOMAIN).await?;
    Ok(format!("{}.zone", domain.text("name")))
}

/// Looks at a change to the domain itself.
fn checked(cx: &Cx, edit: &Edit) -> Result<Record> {
    let Some(after) = &edit.after else {
        return Err(Error::bad_input(DOMAIN, "cannot be removed by itself"));
    };
    if after.id != DOMAIN {
        return Err(Error::bad_input(DOMAIN, "is there only once"));
    }
    let was = |field: &str| edit.before.as_ref().and_then(|b| b.fields.get(field));
    if edit.before.is_some() && was("name") != after.fields.get("name") {
        let why = "cannot be changed. Make another domain, and bring the zone file over";
        return Err(Error::bad_input("name", why));
    }
    // Who may fetch all of it, from where, and who gets to see all mail that goes
    // out, is for whoever decides about access.
    let kept = ["from", "key_name"];
    let kept = kept.iter().all(|f| was(f) == after.fields.get(*f));
    let before = edit.before.as_ref();
    let kept = kept && before.is_none_or(|before| mail::same_way(before, after));
    if edit.before.is_some() && !kept && cx.caller.user.is_some() && cx.caller.level < Level::Admin
    {
        let needs = Level::Admin;
        return Err(Error::NoAccess { needs });
    }
    let whole = |field: &str, most: i64| match after.number(field) {
        None if after.fields.contains_key(field) => {
            Err(Error::bad_input(field, "has to be a whole number"))
        }
        Some(n) if !(1..=most).contains(&n) => Err(Error::bad_input(
            field,
            format!("has to be between 1 and {most}"),
        )),
        _ => Ok(()),
    };
    whole("ttl", 7 * 24 * 3600)?;
    whole("years", 100)?;
    let cost = after.fields.get("cost").and_then(Value::as_f64);
    if cost.is_some_and(|cost| cost < 0.0) {
        return Err(Error::bad_input("cost", "cannot be less than nothing"));
    }
    let manage = after.text("manage");
    if !manage.is_empty() && !manage.starts_with("https://") && !manage.starts_with("http://") {
        let why = "has to be the address of a page, such as https://example.org";
        return Err(Error::bad_input("manage", why));
    }
    Ok(after.clone())
}
