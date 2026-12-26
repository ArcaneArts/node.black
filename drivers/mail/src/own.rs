//! Mail from addresses of our own: straight to the servers it is for, or through
//! one that somebody chose for a domain.
//!
//! Which addresses an inbox has is written down with the domain, and nowhere else.
//! So taking an address away there ends it here at once.
//!
//! A letter can be for many servers, and each of them says yes or no by itself.
//! What is left is kept with the letter. Before we talk to a server, it is saved
//! whom that is about, so if the program ends in the middle, only those are in
//! doubt.

use crate::Mail;
use crate::address;
use crate::compose::without_bcc;
use crate::message;
use crate::net::Trouble;
use crate::net::smtp::{Sent, Smtp, lines};
use crate::send;
use crate::thread;
use crate::work::{Set, Work};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::time::timeout;

/// The type of a sender address, and the field that says that a domain of ours has
/// it.
const IDENTITY: &str = "identity";
pub(crate) const OWN: &str = "own";
/// How long we go on trying.
const DAYS: i64 = 4 * 24 * 60 * 60 * 1000;
/// After this long, whoever wrote it hears that it is still on its way.
const LATE: i64 = 4 * 60 * 60 * 1000;
/// Servers of one domain that are tried.
const SERVERS: usize = 5;
/// How long one server may take until it wants the letter, and until it says that it
/// has it. One that is slow on purpose would keep everything else waiting.
const GREETING: Duration = Duration::from_secs(90);
const TAKING: Duration = Duration::from_secs(4 * 60);
/// People outside that one inbox can write to in a day, unless its domain says
/// something else.
const DAILY: i64 = 500;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// A domain of ours, as far as mail is concerned.
#[derive(Debug, Clone, Default)]
pub(crate) struct Domain {
    /// The node that has it, and its keys.
    pub node: String,
    pub name: String,
    /// What it says about mail.
    mail: Fields,
}

impl Domain {
    fn text(&self, field: &str) -> &str {
        let text = self.mail.get(field).and_then(Value::as_str);
        text.unwrap_or_default()
    }

    /// The name of the server that takes and sends its mail.
    pub fn host(&self) -> String {
        match self.text("host") {
            "" => format!("mail.{}", self.name),
            host => host.to_owned(),
        }
    }

    /// A server that takes everything we send, if somebody chose one.
    fn relay(&self) -> Option<(Server, String)> {
        let host = self.text("relay_host");
        let port = self.mail.get("relay_port").and_then(Value::as_u64);
        let tls = match self.text("relay_tls") {
            "always" => Tls::Always,
            "never" => Tls::Never,
            _ => Tls::Later,
        };
        let server = Server {
            host: host.to_owned(),
            port: port.and_then(|p| u16::try_from(p).ok()).unwrap_or(587),
            tls,
        };
        (!host.is_empty()).then(|| (server, self.text("relay_user").to_owned()))
    }
}

/// The addresses that lead to this inbox, in small letters. One with a `*` in
/// front of the `@` stands for all that nobody else has.
///
/// Only those in the node that really has the domain. Otherwise somebody could
/// make a second one of the same name, and write as people they are not.
pub(crate) async fn addresses(cx: &Cx) -> Result<BTreeSet<String>> {
    let me = format!("node:{}", cx.node.id);
    let mut real: BTreeMap<String, Option<Domain>> = BTreeMap::new();
    let mut out = BTreeSet::new();
    for known in cx.known("addresses", "to", me).await? {
        let address = known.fields.get("address").and_then(Value::as_str);
        let address = address.unwrap_or_default().to_lowercase();
        let name = address.rsplit('@').next().unwrap_or_default().to_owned();
        if !real.contains_key(&name) {
            let found = domain(cx, &address).await?;
            real.insert(name.clone(), found);
        }
        if real[&name].as_ref().is_some_and(|it| it.node == known.node) {
            out.insert(address);
        }
    }
    Ok(out)
}

/// An address without what somebody put behind a plus, which is only for whoever
/// reads it.
pub(crate) fn without_tag(address: &str) -> String {
    match address.rsplit_once('@') {
        Some((front, domain)) => {
            let front = front.split('+').next().unwrap_or_default();
            format!("{front}@{domain}")
        }
        None => address.to_owned(),
    }
}

/// Whether this inbox may write from an address, with the ones it has.
pub(crate) async fn may_send(cx: &Cx, own: &BTreeSet<String>, address: &str) -> Result<bool> {
    let address = address.to_lowercase();
    if own.contains(&address) {
        return Ok(true);
    }
    let any = address
        .rsplit_once('@')
        .is_some_and(|(_, domain)| own.contains(&format!("*@{domain}")));
    // Everything that nobody else has, so not what somebody else has.
    Ok(any
        && cx
            .known("addresses", "address", address.as_str())
            .await?
            .is_empty())
}

/// The domain of an address, if it is kept here and has mail.
pub(crate) async fn domain(cx: &Cx, address: &str) -> Result<Option<Domain>> {
    let name = address.rsplit('@').next().unwrap_or_default();
    let name = name.to_lowercase();
    let found = cx.known("domains", "name", name.as_str()).await?;
    // Of two, the one that was made first has it.
    let first = found.into_iter().next();
    let mail = |known: &Known| known.fields.get("post")?.as_object().cloned();
    Ok(first.and_then(|known| {
        Some(Domain {
            mail: mail(&known)?,
            node: known.node,
            name,
        })
    }))
}

/// Keeps the sender addresses of the inbox in line with what the domains say. The
/// first one is used unless somebody chooses.
pub(crate) async fn settle(cx: &Cx) -> Result<Outcome> {
    let own = addresses(cx).await?;
    let mut work = Work::new(cx);
    let known = work.all(Query::of(IDENTITY, 0)).await?;
    for old in known.iter().filter(|one| one.yes(OWN)) {
        if !own.contains(&old.text("address").to_lowercase()) {
            work.remove(IDENTITY, &old.id);
        }
    }
    let has = |address: &str| {
        let mut all = known.iter();
        all.any(|one| one.text("address").eq_ignore_ascii_case(address))
    };
    let mut is_first =
        !known.iter().any(|one| one.yes("first")) && crate::sync::account(cx).await?.is_none();
    for address in own.iter().filter(|one| !one.starts_with('*')) {
        if has(address) {
            continue;
        }
        let mut new = Record::new(IDENTITY, message::id("i", &[address]));
        new.set("address", Some(address.as_str()));
        new.flag(OWN, true);
        new.flag("first", std::mem::take(&mut is_first));
        work.find(IDENTITY, &new.id).await?;
        work.put(new);
    }
    Ok(work.take())
}

/// Whom a letter is for, each address once.
fn everybody(it: &Record) -> Vec<String> {
    let all = ["to", "cc", "bcc"].iter().flat_map(|f| it.texts(f));
    let mut seen = BTreeSet::new();
    all.map(|text| address::read(text).address)
        .filter(|one| seen.insert(one.to_lowercase()))
        .collect()
}

/// Those who do not have it yet.
fn left(it: &Record) -> Vec<String> {
    match it.fields.contains_key("left") {
        true => it.texts("left").into_iter().map(str::to_owned).collect(),
        false => everybody(it),
    }
}

/// What an address was refused with.
type Refused = BTreeMap<String, String>;

fn refused(it: &Record) -> Refused {
    let all = it.fields.get("refused").and_then(Value::as_object);
    let one = |(who, why): (&String, &Value)| Some((who.clone(), why.as_str()?.to_owned()));
    all.into_iter().flatten().filter_map(one).collect()
}

/// How often this inbox wrote to somebody in the last day.
#[derive(Default)]
pub(crate) struct Daily(Vec<(Time, i64)>);

impl Daily {
    pub fn read(memo: &Value, now: Time) -> Self {
        let all = memo.get("daily").cloned().unwrap_or_default();
        let mut all: Vec<(Time, i64)> = serde_json::from_value(all).unwrap_or_default();
        all.retain(|(at, _)| *at > now - DAY);
        Self(all)
    }
    pub fn write(&self) -> Value {
        json!({ "daily": self.0 })
    }
    fn sum(&self) -> i64 {
        self.0.iter().map(|(_, count)| count).sum()
    }
    fn add(&mut self, at: Time, count: usize) {
        self.0.push((at, i64::try_from(count).unwrap_or(i64::MAX)));
    }
}

/// Sends one letter that is due, as far as it can be. It is `waiting`.
pub(crate) async fn deliver(mail: &Mail, cx: &Cx, it: Record, daily: &mut Daily) -> Result<()> {
    let from = address::read(it.text("from")).address;
    if !may_send(cx, &addresses(cx).await?, &from).await? {
        let why = format!("{from} is not an address of this inbox any more.");
        return give_up(mail, cx, it, &why).await;
    }
    let Some(domain) = domain(cx, &from).await? else {
        let why = format!("The domain of {from} is not kept here any more.");
        return give_up(mail, cx, it, &why).await;
    };
    let people = left(&it);
    let most = domain.mail.get("daily").and_then(Value::as_i64);
    let most = most.unwrap_or(DAILY);
    if people.len() as i64 > most {
        let why = format!("One inbox may write to {most} people in a day.");
        return give_up(mail, cx, it, &why).await;
    }
    if daily.sum() + people.len() as i64 > most {
        let why = "This inbox has written to as many people as it may in a day.";
        return later(mail, cx, it, why, Some(60 * 60 * 1000)).await;
    }
    let raw = lines(&without_bcc(&cx.blob(it.text("raw")).await?));
    let raw = signed(cx, &domain, raw).await?;

    let mut it = it;
    it.set("since", Some(it.number("since").unwrap_or(cx.now)));
    it.set("state", Some("sending"));
    it.set("problem", None::<&str>);
    let way = Way {
        mail,
        cx,
        keys: cx.lent(&domain.node).await?,
        domain: &domain,
        from: &from,
        raw: &raw,
    };
    let mut is_first = true;
    for (to, group) in by_domain(people, &domain) {
        it.set("trying", Some(json!(group)));
        match save(cx, &it).await {
            // Somebody stopped it at this very moment.
            Err(Error::NotFound { .. } | Error::Conflict { .. }) if is_first => return Ok(()),
            saved => saved?,
        }
        is_first = false;
        let said = way.go(&to, &group).await?;
        let gone = said.iter().filter(|(_, sent)| *sent == Sent::Yes);
        daily.add(cx.now, gone.count());
        if said.iter().any(|(_, sent)| *sent == Sent::Unknown) {
            // `trying` says whom that is about.
            return in_doubt(cx, it).await;
        }
        note(&mut it, said);
        it.set("trying", None::<Value>);
        save(cx, &it).await?;
    }
    finish(mail, cx, it).await
}

type Said = Vec<(String, Sent)>;

/// What a server said, without the number in front that is meant for programs:
/// `5.1.1 No such person`.
fn in_words(said: &str) -> String {
    let (first, rest) = said.split_once(' ').unwrap_or((said, ""));
    let mut parts = first.split('.');
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let is_code = parts.clone().count() == 3 && parts.all(number);
    match is_code && !rest.trim().is_empty() {
        true => rest.trim().to_owned(),
        false => said.to_owned(),
    }
}

/// Writes down what became of some of them.
fn note(it: &mut Record, said: Said) {
    let (mut left, mut no) = (left(it), refused(it));
    let mut why = None;
    for (who, sent) in said {
        match sent {
            Sent::Yes => {
                left.retain(|one| *one != who);
                it.flag("some", true);
            }
            Sent::Never(because) => {
                left.retain(|one| *one != who);
                no.insert(who, in_words(&because));
            }
            Sent::Later(because) => why = Some(in_words(&because)),
            Sent::Unknown => {}
        }
    }
    it.set("left", Some(json!(left)));
    it.set("refused", (!no.is_empty()).then(|| json!(no)));
    if why.is_some() {
        it.set("problem", why);
    }
}

async fn save(cx: &Cx, it: &Record) -> Result<()> {
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    work.put(it.clone());
    cx.save(work.take()).await
}

/// Nobody is left to try, or somebody is and it is tried again. Also for one that
/// was cut off between two of them.
pub(crate) async fn finish(mail: &Mail, cx: &Cx, it: Record) -> Result<()> {
    if !left(&it).is_empty() {
        let why = it.text("problem").to_owned();
        return later(mail, cx, it, &why, None).await;
    }
    close(mail, cx, it).await
}

/// Tries again after a while, for four days.
async fn later(mail: &Mail, cx: &Cx, it: Record, why: &str, wait: Option<i64>) -> Result<()> {
    let mut it = it;
    let since = it.number("since").unwrap_or(cx.now);
    it.set("since", Some(since));
    if cx.now - since >= DAYS {
        let why = format!("It was tried for four days. {why}");
        return give_up(mail, cx, it, &why).await;
    }
    let tries = it.number("tries").unwrap_or_default() + 1;
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    it.set("tries", Some(tries));
    it.set("state", Some("waiting"));
    it.set("problem", Some(why).filter(|why| !why.is_empty()));
    it.set(
        "at",
        Some(cx.now + wait.unwrap_or_else(|| send::pause(tries))),
    );
    if cx.now - since >= LATE && !it.yes("late") {
        it.flag("late", true);
        work.tell(send::who(&it), "late", &send::shown(&it));
    }
    work.put(it);
    cx.save(work.take()).await
}

/// Whoever did not get it by now will not.
async fn give_up(mail: &Mail, cx: &Cx, it: Record, why: &str) -> Result<()> {
    let mut it = it;
    let mut no = refused(&it);
    for one in left(&it) {
        no.insert(one, why.to_owned());
    }
    it.set("left", Some(json!([])));
    it.set("refused", Some(json!(no)));
    close(mail, cx, it).await
}

/// Files a letter that is done. Whoever wrote it gets an answer about everybody it
/// did not reach, in the same conversation.
async fn close(mail: &Mail, cx: &Cx, it: Record) -> Result<()> {
    let mut it = it;
    let no = refused(&it);
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    if !no.is_empty() {
        let why: Vec<_> = no
            .iter()
            .map(|(who, why)| format!("{who}: {why}"))
            .collect();
        it.set("problem", Some(message::cut(&why.join(" "), 500)));
    }
    if !it.yes("some") {
        // Nobody has it. It stays where it can be changed and sent again.
        it.set("state", Some("failed"));
        it.set("trying", None::<Value>);
        work.tell(send::who(&it), "failed", &send::shown(&it));
        work.put(it);
        return cx.save(work.take()).await;
    }
    // First that it went out, by itself. Nothing after it may put that in doubt.
    it.set("state", Some("sent"));
    work.put(it.clone());
    cx.save(work.take()).await?;
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    if !no.is_empty() {
        work.tell(send::who(&it), "partly", &send::shown(&it));
        answer(mail, &mut work, &it, &no).await?;
    }
    send::went_out(mail, &mut work, it).await?;
    thread::recount(&mut work).await?;
    cx.save(work.take()).await
}

/// Puts a letter in the inbox that says whom something did not reach, and why.
/// This one never leaves the inbox, so nobody can be made to get it.
async fn answer(mail: &Mail, work: &mut Work<'_>, it: &Record, no: &Refused) -> Result<()> {
    // With the same subject, so that it is in the same conversation.
    let subject = send::shown(it).text("subject").to_owned();
    let people: Vec<_> = no
        .iter()
        .map(|(who, why)| format!("- {who}: {why}"))
        .collect();
    let text = format!(
        "\"{subject}\" did not reach everybody.\n\n{}\n\nEverybody else has it.",
        people.join("\n")
    );
    let from = address::read(it.text("from"));
    let host = from.address.rsplit('@').next().unwrap_or_default();
    let letter = crate::compose::Letter {
        from: nbk_formats::mail::Person {
            name: Some("node.black".into()),
            address: format!("mailer-daemon@{host}"),
        },
        to: vec![from.clone()],
        subject: match it.text("subject").get(..3) {
            Some(start) if start.eq_ignore_ascii_case("re:") => it.text("subject").to_owned(),
            _ => format!("Re: {}", it.text("subject")),
        },
        at: work.cx.now / 1000 * 1000,
        mid: format!("{}@{host}", message::id("", &["answer", it.text("mid")])),
        refs: vec![it.text("mid").to_owned()],
        text,
        plain: true,
        automatic: true,
        ..Default::default()
    };
    let raw = letter.write();
    let blob = work.cx.put_blob("messages", raw.clone()).await?;
    let read = mail.reader.mail(&raw).await?;
    let read = read.ok_or_else(|| Error::broken("wrote a message that cannot be read"))?;
    // The letter it is about is filed in the same moment, and this one comes after it.
    let after = work.cx.now + 1;
    let added = send::add(work, &read, &raw, &blob.id, "inbox", after).await?;
    if let Some(mut message) = added {
        message.flag("unread", true);
        work.put(message);
    }
    Ok(())
}

/// The program ended, or the other server hung up, while some were being told.
pub(crate) async fn in_doubt(cx: &Cx, it: Record) -> Result<()> {
    let mut it = it;
    it.set("state", Some("unknown"));
    let people = it.texts("trying").join(", ");
    let why = format!("The connection broke off before {people} said whether it arrived.");
    it.set("problem", Some(message::cut(&why, 500)));
    let mut work = Work::new(cx);
    work.find("outgoing", &it.id).await?;
    work.tell(send::who(&it), "unknown", &send::shown(&it));
    work.put(it);
    cx.save(work.take()).await
}

/// Lets the ones who are left go without it, because somebody stopped it when
/// others had it already. It is filed with the next run.
pub(crate) fn stop(work: &mut Work<'_>, it: &mut Record) {
    let mut no = refused(it);
    for one in left(it) {
        no.insert(one, "It was stopped before it went out.".into());
    }
    it.set("left", Some(json!([])));
    it.set("refused", Some(json!(no)));
    it.set("state", Some("waiting"));
    it.set("at", Some(work.cx.now));
    work.wake("send", work.cx.now);
}

/// Begins again with something that did not go out. Whoever has it does not get it
/// twice.
pub(crate) fn again(it: &mut Record) {
    if !it.yes("some") {
        it.set("left", None::<Value>);
    }
    for field in ["refused", "since", "late", "trying"] {
        it.set(field, None::<Value>);
    }
}

/// Somebody knows that those in doubt have it. Says whether anybody is left.
pub(crate) fn arrived(it: &mut Record) -> bool {
    let trying: BTreeSet<String> = it.texts("trying").into_iter().map(str::to_owned).collect();
    let mut left = left(it);
    left.retain(|one| !trying.contains(one));
    it.set("left", Some(json!(left)));
    it.set("trying", None::<Value>);
    it.flag("some", true);
    !left.is_empty()
}

/// Everybody at one domain is told in one go. A server that passes everything on
/// gets all others at once.
fn by_domain(people: Vec<String>, own: &Domain) -> Vec<(String, Vec<String>)> {
    let is_relayed = own.relay().is_some();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for one in people {
        let domain = one.rsplit('@').next().unwrap_or_default().to_lowercase();
        let domain = match is_relayed && domain != own.name {
            true => String::new(),
            false => domain,
        };
        out.entry(domain).or_default().push(one);
    }
    // More than this many at once are refused by some.
    let split = |(domain, all): (String, Vec<String>)| {
        let all = all.chunks(100).map(<[String]>::to_vec).collect::<Vec<_>>();
        all.into_iter().map(move |some| (domain.clone(), some))
    };
    out.into_iter().flat_map(split).collect()
}

/// Puts the signature of the domain on top, so that others can tell that it is
/// from there and was not changed on the way (DKIM).
async fn signed(cx: &Cx, domain: &Domain, raw: Vec<u8>) -> Result<Vec<u8>> {
    let selector = domain.text("selector");
    if selector.is_empty() {
        return Ok(raw);
    }
    let keys = cx.lent(&domain.node).await?;
    crate::sign::sign(&keys, &domain.name, selector, raw).await
}

fn all(people: &[String], sent: &Sent) -> Said {
    let one = |who: &String| (who.clone(), sent.clone());
    people.iter().map(one).collect()
}

/// Everything it takes to get one letter to somebody.
struct Way<'a> {
    mail: &'a Mail,
    cx: &'a Cx,
    /// The domain it is from, which has the keys.
    keys: Cx,
    domain: &'a Domain,
    from: &'a str,
    raw: &'a [u8],
}

impl Way<'_> {
    /// Takes it to people who are all at one domain, whichever way it goes there.
    async fn go(&self, to: &str, people: &[String]) -> Result<Said> {
        if to == self.domain.name {
            return self.inside(people).await;
        }
        match self.domain.relay() {
            Some((server, user)) => self.through(server, &user, people).await,
            None => self.straight(to, people).await,
        }
    }

    fn limits(&self) -> crate::net::Limits {
        let mut limits = self.mail.limits;
        limits.message = self.raw.len();
        limits.silence = limits.silence.min(GREETING / 3);
        limits.taken = limits.taken.min(TAKING);
        limits
    }

    /// From one address of the domain to another one. They are both here.
    async fn inside(&self, people: &[String]) -> Result<Said> {
        let mut out = Vec::new();
        for one in people {
            let arrival = Arrival {
                from: self.from.to_owned(),
                to: one.clone(),
                ..Arrival::default()
            };
            let sent = match self.keys.leave(arrival, self.raw.to_vec()).await {
                Ok(()) => Sent::Yes,
                Err(Error::NotFound { .. }) => {
                    Sent::Never("There is nobody with this address.".into())
                }
                Err(Error::BadInput { why, .. }) => Sent::Never(why),
                Err(Error::Unavailable { what }) => Sent::Later(format!("{what} is busy.")),
                Err(e) => return Err(e),
            };
            out.push((one.clone(), sent));
        }
        Ok(out)
    }

    /// Hands it to the server that somebody chose for this domain.
    async fn through(&self, server: Server, user: &str, people: &[String]) -> Result<Said> {
        let password = self.keys.secret("relay_password").await?;
        let opened = match password.filter(|_| !user.is_empty()) {
            Some(password) => Smtp::open(&self.keys, &server, user, &password, self.limits()).await,
            None => {
                let name = self.domain.host();
                Smtp::greet(&self.keys, &server, &name, self.limits()).await
            }
        };
        let trouble = match opened {
            Ok(mut smtp) => return Ok(smtp.each(self.from, people, self.raw).await),
            Err(Trouble::Ours(e @ Error::Broken { .. })) => return Err(e),
            Err(trouble) => trouble,
        };
        let why = format!("{} does not take it: {}", server.host, trouble.words());
        Ok(all(people, &Sent::Later(why)))
    }

    /// Takes it to the servers that a domain names for its mail.
    async fn straight(&self, to: &str, people: &[String]) -> Result<Said> {
        let cx = self.cx;
        let hosts = match servers(cx, to).await {
            Ok(hosts) => hosts,
            Err(Error::Unavailable { .. }) => {
                let why = format!("Nobody could be asked where the mail of {to} goes.");
                return Ok(all(people, &Sent::Later(why)));
            }
            Err(Error::BadInput { .. }) => {
                let why = format!("{to} is not a domain.");
                return Ok(all(people, &Sent::Never(why)));
            }
            Err(e) => return Err(e),
        };
        if hosts.is_empty() {
            let why = format!("{to} does not take any mail, or does not exist.");
            return Ok(all(people, &Sent::Never(why)));
        }
        let policy = crate::policy::of(cx, to).await;
        let mut last = String::new();
        for host in hosts.iter().take(SERVERS) {
            if !policy.allows(host) {
                last = format!("{to} says that {host} is not one of its servers.");
                continue;
            }
            // Whoever they are, as long as nobody can read along. Only a domain that
            // says so has to prove who it is.
            let tls = match policy.is_strict() {
                true => Tls::Later,
                false => Tls::Open,
            };
            let server = Server {
                host: host.clone(),
                port: self.mail.port,
                tls,
            };
            let (name, limits) = (self.domain.host(), self.limits());
            let meeting = async {
                match tls {
                    Tls::Later => Smtp::greet(cx, &server, &name, limits).await,
                    _ => Smtp::meet(cx, &server, &name, limits).await,
                }
            };
            let met = timeout(GREETING, meeting).await;
            let slow = || Trouble::Gone("It takes too long to say hello.".into());
            match met.unwrap_or_else(|_| Err(slow())) {
                Ok(mut smtp) => return Ok(smtp.each(self.from, people, self.raw).await),
                Err(Trouble::Ours(e @ (Error::Broken { .. } | Error::Conflict { .. }))) => {
                    return Err(e);
                }
                Err(trouble) => last = format!("{host}: {}", trouble.words()),
            }
        }
        Ok(all(people, &Sent::Later(last)))
    }
}

/// The servers that take the mail of a domain, the first one first. Without any,
/// the domain itself does.
async fn servers(cx: &Cx, domain: &str) -> Result<Vec<String>> {
    let found = cx.lookup(domain, "MX").await?;
    let mut all: Vec<(u16, String)> = found
        .iter()
        .filter_map(|line| {
            let (number, host) = line.split_once(' ')?;
            let host = host.trim().trim_end_matches('.').to_lowercase();
            Some((number.parse().ok()?, host))
        })
        .collect();
    if all.is_empty() {
        for kind in ["A", "AAAA"] {
            if !cx.lookup(domain, kind).await?.is_empty() {
                return Ok(vec![domain.to_owned()]);
            }
        }
        return Ok(vec![]);
    }
    all.sort();
    // A dot alone says that nobody takes any.
    let hosts = all.into_iter().map(|(_, host)| host);
    Ok(hosts.filter(|host| !host.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_for_programs_are_left_out() {
        for (said, is) in [
            ("5.1.1 No such person", "No such person"),
            ("4.7.1 Come again", "Come again"),
            ("5.1.1", "5.1.1"),
            ("No such person", "No such person"),
            ("192.0.2.1 is blocked", "192.0.2.1 is blocked"),
        ] {
            assert_eq!(in_words(said), is);
        }
        assert_eq!(without_tag("sam+a+b@x.test"), "sam@x.test");
        assert_eq!(without_tag("sam@x.test"), "sam@x.test");
    }
}
