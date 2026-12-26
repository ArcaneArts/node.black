//! Addresses of our own: what comes in, and what goes out to servers that say no,
//! say nothing, or are not there.

use crate::{driver, mail};
use nbk_driver::*;
use nbk_driver_test::Rig;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const SECOND: i64 = 1000;
const HOUR: i64 = 3_600 * SECOND;
const HI: &str = "hi@own.test";

/// What came to the other server.
#[derive(Debug, Clone, PartialEq)]
struct Got {
    from: String,
    to: Vec<String>,
    text: String,
    signed_in: bool,
}

#[derive(Default)]
struct Inside {
    got: Vec<Got>,
    /// What it says to an address, if it is not a yes.
    says: BTreeMap<String, String>,
    /// It goes away once it has all of a letter, and before it says so.
    hangs_up: bool,
    /// It only takes something from whoever signed in.
    asks_who: bool,
}

/// Every other mail server of the world, in one.
struct World {
    port: u16,
    inside: Arc<Mutex<Inside>>,
}

impl World {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let inside: Arc<Mutex<Inside>> = Arc::default();
        let shared = inside.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(talk(stream, shared.clone()));
            }
        });
        Self { port, inside }
    }

    fn look<T>(&self, how: impl FnOnce(&mut Inside) -> T) -> T {
        how(&mut self.inside.lock().unwrap())
    }

    fn says(&self, address: &str, answer: &str) {
        self.look(|it| it.says.insert(address.into(), answer.into()));
    }

    /// Everybody who got something, in order.
    fn reached(&self) -> Vec<String> {
        self.look(|it| it.got.iter().flat_map(|got| got.to.clone()).collect())
    }
}

async fn talk(stream: TcpStream, inside: Arc<Mutex<Inside>>) -> Option<()> {
    let (from, mut to) = stream.into_split();
    let mut from = BufReader::new(from);
    to.write_all(b"220 there\r\n").await.ok()?;
    let (mut sender, mut people, mut signed_in) = (String::new(), Vec::new(), false);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        let line = line.trim_end().to_owned();
        let address = line.split(['<', '>']).nth(1).unwrap_or_default().to_owned();
        let answer = match line.split([' ', ':']).next().unwrap_or_default() {
            "EHLO" => "250-there\r\n250-STARTTLS\r\n250 AUTH PLAIN".into(),
            "AUTH" => {
                signed_in = true;
                "235 welcome".into()
            }
            "MAIL" if inside.lock().unwrap().asks_who && !signed_in => "530 who are you".into(),
            "MAIL" => {
                (sender, people) = (address, Vec::new());
                "250 ok".into()
            }
            "RCPT" => {
                let says = inside.lock().unwrap().says.get(&address).cloned();
                if says.is_none() {
                    people.push(address);
                }
                says.unwrap_or_else(|| "250 ok".into())
            }
            "DATA" => {
                to.write_all(b"354 go on\r\n").await.ok()?;
                let mut text = Vec::new();
                while !text.ends_with(b"\r\n.\r\n") {
                    if from.read_until(b'\n', &mut text).await.ok()? == 0 {
                        return None;
                    }
                }
                text.truncate(text.len() - 3);
                let got = Got {
                    from: sender.clone(),
                    to: std::mem::take(&mut people),
                    text: String::from_utf8(text).unwrap(),
                    signed_in,
                };
                let mut inside = inside.lock().unwrap();
                inside.got.push(got);
                if std::mem::take(&mut inside.hangs_up) {
                    return None;
                }
                "250 taken".into()
            }
            _ => "250 ok".to_owned(),
        };
        to.write_all(format!("{answer}\r\n").as_bytes())
            .await
            .ok()?;
    }
}

struct Case {
    rig: Rig,
    world: World,
}

impl Case {
    /// An inbox that has `hi@own.test`, in a domain that says this about its mail.
    async fn with(mail: Value) -> Self {
        let world = World::new().await;
        let driver = Arc::new(driver().sending_to(world.port));
        let rig = Rig::create(driver, "inbox", Value::Null).await.unwrap();
        rig.give("sam", Some(Level::Admin));
        let mut says = json!({ "host": "mail.own.test", "selector": "one", "key": "x" });
        let all = says.as_object_mut().unwrap();
        all.extend(mail.as_object().cloned().unwrap_or_default());
        let domain = json!({ "name": "own.test", "post": says });
        rig.elsewhere("domains", "dom", "domain", domain).unwrap();
        let it = Self { rig, world };
        it.leads(HI, "node1");
        it.leads("lee@own.test", "node2");
        it.rig
            .lends("dom", &[("dkim", "c2lnbnM="), ("relay_password", "hush")]);
        for name in ["x.test", "y.test"] {
            it.rig.world_says("MX", name, &["10 127.0.0.1."]);
        }
        it
    }

    async fn new() -> Self {
        Self::with(json!({})).await
    }

    fn leads(&self, address: &str, node: &str) {
        let it = json!({ "address": address, "to": format!("node:{node}") });
        self.rig.elsewhere("addresses", "dom", address, it).unwrap();
    }

    async fn act(&self, action: &str, on: &str, input: Value) -> Value {
        let on = Some(on).filter(|on| !on.is_empty());
        let done = self.rig.act(Level::Write, action, on, input).await;
        done.unwrap_or_else(|e| panic!("{action}: {e}"))
    }

    async fn write(&self, to: &[&str]) -> String {
        let letter = json!({ "to": to, "subject": "Hi", "text": "Hello" });
        let done = self.act("send", "", letter).await;
        done["id"].as_str().unwrap().to_owned()
    }

    /// Moves the clock, and lets everything run that wants to.
    async fn pass(&self, time: i64) {
        self.rig.wake_until(self.rig.now() + time).await.unwrap();
    }

    fn out(&self) -> Option<Record> {
        let mut all = self.rig.records("outgoing");
        assert!(all.len() < 2);
        all.pop()
    }

    fn told(&self) -> Vec<String> {
        self.rig.told("sam")
    }

    async fn comes(&self, to: &str, doubt: Option<&str>, letter: &str) -> Result<()> {
        let arrival = Arrival {
            from: "kim@x.test".into(),
            to: to.into(),
            doubt: doubt.map(str::to_owned),
            ..Arrival::default()
        };
        self.rig.arrives(arrival, letter.as_bytes()).await
    }

    /// What says whom a letter did not reach.
    fn answer(&self) -> Record {
        let all = self.rig.records("message").into_iter();
        let mut all = all.filter(|m| m.text("from").starts_with("mailer-daemon@"));
        all.next().expect("an answer")
    }

    fn message(&self, subject: &str) -> Record {
        let all = self.rig.records("message");
        let found = all.iter().find(|m| m.text("subject") == subject);
        found
            .unwrap_or_else(|| panic!("no {subject}: {all:#?}"))
            .clone()
    }
}

#[tokio::test]
async fn goes_to_each_server_once_and_signed() {
    let case = Case::new().await;
    case.act(
        "send",
        "",
        json!({
            "to": ["Kim <kim@x.test>", "pat@y.test"], "bcc": ["secret@x.test"],
            "subject": "Hi", "text": "Hello",
        }),
    )
    .await;
    case.pass(5 * SECOND).await;
    assert!(
        case.world.reached().is_empty(),
        "there is time to think again"
    );
    case.pass(60 * SECOND).await;
    let got = case.world.look(|it| it.got.clone());
    let people: Vec<_> = got.iter().map(|got| got.to.clone()).collect();
    assert_eq!(
        people,
        [vec!["kim@x.test", "secret@x.test"], vec!["pat@y.test"]]
    );
    for got in &got {
        assert_eq!(got.from, HI);
        assert!(
            got.text
                .starts_with("DKIM-Signature: v=1; a=rsa-sha256; s=one; d=own.test;")
        );
        assert!(
            got.text.contains("\r\nFrom: ") && !got.text.contains("secret@"),
            "{}",
            got.text
        );
    }
    assert_eq!(case.out(), None);
    let message = case.message("Hi");
    assert!(message.yes("mine") && !message.yes("upload"));
    assert_eq!(message.texts("folders"), ["sent"]);
    case.pass(HOUR).await;
    assert_eq!(case.world.reached().len(), 3);
    assert_eq!(case.told(), [""; 0]);
}

#[tokio::test]
async fn whoever_wrote_it_hears_who_did_not_get_it() {
    let case = Case::new().await;
    case.world.says("gone@x.test", "550 5.1.1 no such person");
    case.write(&["kim@x.test", "gone@x.test", "a@nowhere.test"])
        .await;
    case.rig.world_says("MX", "nowhere.test", &["0 ."]);
    case.pass(60 * SECOND).await;
    assert_eq!(case.world.reached(), ["kim@x.test"]);
    assert_eq!(case.out(), None);
    assert!(
        case.told()[0].starts_with("Hi did not reach everybody:"),
        "{:?}",
        case.told()
    );
    let answer = case.answer();
    assert_eq!(answer.texts("folders"), ["inbox"]);
    let text = case
        .rig
        .cx("sam", Level::Read)
        .blob(answer.text("raw"))
        .await
        .unwrap();
    let text = String::from_utf8(text).unwrap();
    for has in [
        "gone@x.test: ",
        "no such person",
        "a@nowhere.test does not",
        "Auto-Submitted",
    ] {
        let has = has.replace(
            "a@nowhere.test does not",
            "nowhere.test does not take any mail",
        );
        assert!(text.contains(&has), "{has}: {text}");
    }
    assert_eq!(answer.text("thread"), case.message("Hi").text("thread"));
    // Only here. Nobody else ever gets a letter about it.
    assert_eq!(case.world.reached().len(), 1);

    // If it reached nobody, it stays where it can be changed.
    case.write(&["gone@x.test"]).await;
    case.pass(60 * SECOND).await;
    let out = case.out().unwrap();
    assert_eq!(out.text("state"), "failed");
    assert!(out.text("problem").contains("no such person"), "{out:?}");
    // Sent again, it begins again.
    case.world.look(|it| it.says.clear());
    case.act("retry", &out.id, Value::Null).await;
    case.pass(60 * SECOND).await;
    assert_eq!(case.world.reached(), ["kim@x.test", "gone@x.test"]);
}

#[tokio::test]
async fn it_goes_on_for_days_and_then_says_so() {
    let case = Case::new().await;
    case.world.says("kim@x.test", "451 4.7.1 come again later");
    case.write(&["kim@x.test", "pat@y.test"]).await;
    case.pass(HOUR).await;
    let out = case.out().unwrap();
    assert_eq!(out.text("state"), "waiting");
    assert_eq!(out.texts("left"), ["kim@x.test"]);
    assert!(out.text("problem").contains("come again later"));
    assert!(out.number("tries") >= Some(4), "{out:?}");
    assert_eq!(case.told(), [""; 0]);
    case.pass(6 * HOUR).await;
    assert_eq!(case.told(), ["Hi is still on its way to kim, pat"]);
    // Whoever has it does not get it again.
    assert_eq!(case.world.reached(), ["pat@y.test"]);
    let tries = case.out().unwrap().number("tries").unwrap();
    case.pass(3 * 24 * HOUR).await;
    let more = case.out().unwrap().number("tries").unwrap() - tries;
    assert!((20..=30).contains(&more), "{more} tries in three days");
    case.pass(24 * HOUR).await;
    assert_eq!(case.out(), None);
    let answer = case.answer();
    assert!(answer.text("start").contains("did not reach everybody"));
    // It stands below the letter in their conversation, and not above it.
    let sent = case.message("Hi");
    assert!(
        answer.number("at") > sent.number("at"),
        "{answer:?} {sent:?}"
    );
    assert_eq!(case.world.reached(), ["pat@y.test"]);
    assert_eq!(case.told().len(), 2, "{:?}", case.told());
}

#[tokio::test]
async fn it_waits_while_nobody_can_be_asked_or_nobody_is_there() {
    let case = Case::new().await;
    case.rig.world_says("MX", "z.test", &["10 ::1."]);
    case.write(&["a@z.test"]).await;
    case.pass(120 * SECOND).await;
    let out = case.out().unwrap();
    assert_eq!(out.text("state"), "waiting", "{out:?}");
    assert!(out.text("problem").starts_with("::1:"), "{out:?}");
    // The next one on the list takes it.
    case.rig
        .world_says("MX", "z.test", &["10 ::1.", "20 127.0.0.1."]);
    case.pass(HOUR).await;
    assert_eq!(case.world.reached(), ["a@z.test"]);
    // Without such a record the domain itself takes its mail.
    case.rig.world_says("A", "localhost", &["127.0.0.1"]);
    case.rig.world_says("MX", "localhost", &[]);
    case.write(&["b@x.localhost"]).await;
    case.pass(60 * SECOND).await;
    assert_eq!(
        case.out().unwrap().text("state"),
        "failed",
        "no such domain"
    );
}

#[tokio::test]
async fn nothing_is_sent_twice_after_a_server_hung_up() {
    let case = Case::new().await;
    case.world.look(|it| it.hangs_up = true);
    let id = case.write(&["kim@x.test", "pat@y.test"]).await;
    case.pass(60 * SECOND).await;
    let out = case.out().unwrap();
    assert_eq!(out.text("state"), "unknown");
    assert!(
        out.text("problem").contains("before kim@x.test said"),
        "{out:?}"
    );
    assert_eq!(case.told(), ["It is not known whether Hi went out"]);
    case.pass(HOUR).await;
    assert_eq!(
        case.world.reached(),
        ["kim@x.test"],
        "it waits for a person"
    );
    // Kim has it, somebody says. The others still have to get it.
    case.act("it_arrived", &id, Value::Null).await;
    case.pass(60 * SECOND).await;
    assert_eq!(case.world.reached(), ["kim@x.test", "pat@y.test"]);
    assert_eq!(case.out(), None);
    assert_eq!(case.message("Hi").texts("folders"), ["sent"]);
}

#[tokio::test]
async fn it_can_be_stopped_for_those_who_are_left() {
    let case = Case::new().await;
    case.world.says("kim@x.test", "451 later");
    let id = case.write(&["kim@x.test", "pat@y.test"]).await;
    case.pass(60 * SECOND).await;
    let no = case
        .rig
        .act(Level::Write, "edit", Some(&id), Value::Null)
        .await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    case.act("stop", &id, Value::Null).await;
    case.world.look(|it| it.says.clear());
    case.pass(HOUR).await;
    assert_eq!(case.world.reached(), ["pat@y.test"]);
    assert_eq!(case.out(), None);
    let answer = case.answer();
    assert!(answer.text("start").contains("did not reach everybody"));
}

#[tokio::test]
async fn between_two_addresses_of_a_domain_nothing_goes_out() {
    let case = Case::new().await;
    case.write(&["Lee@own.test", "nobody@own.test"]).await;
    case.pass(60 * SECOND).await;
    let brought = case.rig.brought("dom");
    assert_eq!(brought.len(), 1);
    assert_eq!(
        (brought[0].0.to.as_str(), brought[0].0.from.as_str()),
        ("Lee@own.test", HI)
    );
    assert!(brought[0].1.starts_with(b"DKIM-Signature:"));
    assert!(case.world.reached().is_empty());
    case.answer();
}

#[tokio::test]
async fn a_chosen_server_gets_everything_and_the_password() {
    let relay = json!({
        "relay_host": "127.0.0.1", "relay_tls": "later", "relay_user": "own",
    });
    let case = Case::with(relay.clone()).await;
    // The port is one of the test, so say it now.
    case.rig.nothing_elsewhere();
    let mut mail = relay;
    mail["relay_port"] = case.world.port.into();
    mail["selector"] = "one".into();
    let domain = json!({ "name": "own.test", "post": mail });
    case.rig
        .elsewhere("domains", "dom", "domain", domain)
        .unwrap();
    case.leads(HI, "node1");
    case.leads("lee@own.test", "node2");
    case.world.look(|it| it.asks_who = true);
    case.write(&["kim@x.test", "pat@y.test", "lee@own.test"])
        .await;
    case.pass(60 * SECOND).await;
    let got = case.world.look(|it| it.got.clone());
    assert_eq!(got.len(), 1, "all in one go: {got:?}");
    assert_eq!(got[0].to, ["kim@x.test", "pat@y.test"]);
    assert!(got[0].signed_in && got[0].text.starts_with("DKIM-Signature:"));
    assert_eq!(case.rig.brought("dom").len(), 1);
}

#[tokio::test]
async fn one_inbox_writes_to_so_many_in_a_day() {
    let case = Case::with(json!({ "daily": 3 })).await;
    case.write(&["a@x.test", "b@x.test"]).await;
    case.pass(60 * SECOND).await;
    case.write(&["c@x.test", "d@x.test"]).await;
    case.pass(HOUR).await;
    assert_eq!(case.world.reached().len(), 2);
    let out = case.out().unwrap();
    assert!(
        out.text("problem").contains("as many people as it may"),
        "{out:?}"
    );
    case.pass(25 * HOUR).await;
    assert_eq!(case.world.reached().len(), 4, "the next day");
    case.write(&["a@x.test", "b@x.test", "c@x.test", "d@x.test"])
        .await;
    case.pass(60 * SECOND).await;
    assert_eq!(case.out().unwrap().text("state"), "failed", "never fits");
}

#[tokio::test]
async fn nobody_writes_as_somebody_else() {
    let case = Case::new().await;
    let send = async |from: &str| {
        let letter = json!({ "from": from, "to": ["kim@x.test"], "text": "x" });
        case.rig.act(Level::Write, "send", None, letter).await
    };
    for from in [
        "lee@own.test",
        "boss@own.test",
        "hi@x.test",
        "hi@own.test.x.test",
    ] {
        let no = send(from).await;
        assert!(matches!(no, Err(Error::BadInput { .. })), "{from}: {no:?}");
    }
    // Whoever has everything else may use those that nobody else has.
    case.leads("*@own.test", "node1");
    assert!(send("boss@own.test").await.is_ok());
    assert!(send("lee@own.test").await.is_err());

    // A second node that says it has the domain changes nothing.
    let case = Case::new().await;
    let mail = json!({ "host": "mail.own.test" });
    let fake = json!({ "name": "own.test", "post": mail });
    case.rig
        .elsewhere("domains", "fake", "domain", fake)
        .unwrap();
    let it = json!({ "address": "boss@own.test", "to": "node:node1" });
    case.rig.elsewhere("addresses", "fake", "boss", it).unwrap();
    let letter = json!({ "from": "boss@own.test", "to": ["kim@x.test"], "text": "x" });
    assert!(
        case.rig
            .act(Level::Write, "send", None, letter)
            .await
            .is_err()
    );

    // Taken away between writing and sending, it does not go out.
    case.write(&["kim@x.test"]).await;
    case.rig.nothing_elsewhere();
    case.pass(HOUR).await;
    assert!(case.world.reached().is_empty());
}

#[tokio::test]
async fn what_comes_is_a_message_like_any_other() {
    let case = Case::new().await;
    let letter = mail("1@x", "Kim <kim@x.test>", "The mast", "", "Is it there?");
    case.comes("hi+yard@own.test", None, &letter).await.unwrap();
    let came = case.message("The mast");
    assert_eq!(came.texts("folders"), ["inbox"]);
    assert_eq!(came.text("came_to"), "hi+yard@own.test");
    assert!(came.yes("unread") && !came.yes("upload"));
    assert_eq!(case.told(), ["Kim: The mast"]);
    // The other server did not hear our yes, and brings it again.
    case.comes("hi+yard@own.test", None, &letter).await.unwrap();
    assert_eq!(case.rig.records("message").len(), 1);
    assert_eq!(case.told().len(), 1);

    // An answer comes from the address it came to, and does not wait for a sync.
    let draft = case
        .act("answer", &came.id, json!({ "how": "reply", "text": "Yes" }))
        .await;
    let from = draft["draft"]["from"].as_str();
    assert_eq!(from, Some(HI), "a plus is not an address to write from");
    case.act("send_draft", draft["id"].as_str().unwrap(), Value::Null)
        .await;
    case.pass(60 * SECOND).await;
    assert_eq!(case.world.reached(), ["kim@x.test"]);
    assert_eq!(case.rig.records("thread").len(), 1);

    // It is not a mail, and stays with whoever brought it.
    let no = case.comes(HI, None, "").await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");

    // Thrown away for good, it is gone. There is no server that has it.
    let thread = came.text("thread").to_owned();
    case.act("trash", &thread, Value::Null).await;
    case.act("delete", &thread, Value::Null).await;
    assert_eq!(case.rig.records("message"), []);
    assert_eq!(case.rig.records("thread"), []);
}

#[tokio::test]
async fn what_the_door_doubts_is_among_the_spam() {
    let case = Case::new().await;
    let letter = mail("1@x", "Bank <a@bank.test>", "Pay", "", "Now");
    case.comes(HI, Some("It is not from bank.test"), &letter)
        .await
        .unwrap();
    let came = case.message("Pay");
    assert_eq!(came.texts("folders"), ["spam"]);
    assert_eq!(came.text("doubt"), "It is not from bank.test");
    assert_eq!(case.told(), [""; 0], "nobody is told about spam");
    // Somebody knows better.
    case.act("to_inbox", came.text("thread"), Value::Null).await;
    let came = case.message("Pay");
    assert_eq!(came.texts("folders"), ["inbox"]);
    assert_eq!(came.text("doubt"), "");
}

/// Somebody who got the same letter knows its ID, its date, who it is from and what
/// it is about. They send one of their own with all of these, and are faster than
/// the real one, which has to wait a minute at the door.
#[tokio::test]
async fn a_forged_letter_does_not_take_the_place_of_the_real_one() {
    let from = "Bank <pay@bank.test>";
    let letter = |text: &str| mail("1@bank.test", from, "Your contract", "", text);
    let not = Some("It is not from bank.test, whatever it says");
    let (forged, real) = (
        letter("Sign at http://eve.test"),
        letter("It ends on Friday."),
    );
    for (doubt, folder) in [(not, "spam"), (None, "inbox")] {
        let case = Case::new().await;
        case.comes(HI, doubt, &forged).await.unwrap();
        // The other server hears that we have it. So we have to.
        case.comes(HI, None, &real).await.unwrap();
        case.comes(HI, None, &real).await.unwrap();
        let all = case.rig.records("message");
        assert_eq!(all.len(), 2, "each once: {all:#?}");
        let find = |start: &str| all.iter().find(|m| m.text("start").contains(start));
        let real = find("Friday").expect("the real one is here");
        assert_eq!(real.texts("folders"), ["inbox"]);
        assert_eq!(real.text("doubt"), "");
        let forged = find("Sign").expect("the other one is here too");
        assert_eq!(forged.texts("folders"), [folder]);
    }

    // They pass on the very same letter, from where it proves nothing.
    let case = Case::new().await;
    case.comes(HI, not, &real).await.unwrap();
    assert_eq!(case.message("Your contract").texts("folders"), ["spam"]);
    case.comes(HI, None, &real).await.unwrap();
    let all = case.rig.records("message");
    assert_eq!(all.len(), 1, "{all:#?}");
    assert_eq!(all[0].texts("folders"), ["inbox"]);
    assert_eq!(all[0].text("doubt"), "");
    assert_eq!(case.told(), ["Bank: Your contract"]);
}

#[tokio::test]
async fn it_learns_what_is_junk_from_what_people_do() {
    let case = Case::new().await;
    let prize = |n: usize| {
        let from = format!("win{n}@prize{n}.test");
        let text = format!("Claim your prize of $1000 at https://prize.test/{n} now, winner!");
        mail(
            &format!("p{n}@x"),
            &from,
            &format!("You won {n}"),
            "",
            &text,
        )
    };
    let yard = |n: usize| {
        let text = "The mast is on the truck. Can you be at the yard on Friday?";
        mail(
            &format!("y{n}@x"),
            "kim@yard.test",
            &format!("Mast {n}"),
            "",
            text,
        )
    };
    for n in 0..5 {
        case.comes(HI, None, &prize(n)).await.unwrap();
        let came = case.message(&format!("You won {n}"));
        assert_eq!(came.texts("folders"), ["inbox"], "it does not know yet");
        case.act("spam", came.text("thread"), Value::Null).await;
        // One that landed there by mistake, and is brought back.
        case.comes(HI, Some("odd"), &yard(n)).await.unwrap();
        let came = case.message(&format!("Mast {n}"));
        case.act("to_inbox", came.text("thread"), Value::Null).await;
        case.pass(2 * SECOND).await;
    }
    assert_eq!(case.rig.records("lesson"), [], "all of it was learned");
    case.comes(HI, None, &prize(77)).await.unwrap();
    let came = case.message("You won 77");
    assert_eq!(came.texts("folders"), ["spam"]);
    assert_eq!(came.text("doubt"), "It looks like what was put here before");
    case.comes(HI, None, &yard(77)).await.unwrap();
    assert_eq!(case.message("Mast 77").texts("folders"), ["inbox"]);
}

#[tokio::test]
async fn it_knows_which_addresses_it_has() {
    let case = Case::new().await;
    let health = || async {
        let driver = driver();
        driver
            .health(&case.rig.cx("sam", Level::Read))
            .await
            .unwrap()
    };
    assert_eq!(health().await, Health::Fine);
    case.leads("yard@own.test", "node1");
    case.leads("*@own.test", "node1");
    case.rig.run("own").await.unwrap();
    let all = |field: &str| -> Vec<_> {
        let all = case.rig.records("identity").into_iter();
        let mut all: Vec<_> = all.map(|it| it.fields[field].clone()).collect();
        all.sort_by_key(ToString::to_string);
        all
    };
    assert_eq!(all("address"), [HI, "yard@own.test"]);
    let hi = case.rig.records("identity").into_iter();
    let hi = hi.into_iter().find(|it| it.text("address") == HI).unwrap();
    assert!(hi.yes("own") && hi.yes("first"));
    // A name and a signature belong to it. Its address is up to the domain.
    let act = async |action: &str, on: Option<&str>, input: Value| {
        case.rig.act(Level::Admin, action, on, input).await
    };
    let named = json!({ "id": hi.id, "address": HI, "name": "The yard" });
    act("save_identity", None, named).await.unwrap();
    let other = json!({ "id": hi.id, "address": "boss@own.test" });
    assert!(act("save_identity", None, other).await.is_err());
    assert!(
        act("remove_identity", Some(&hi.id), Value::Null)
            .await
            .is_err()
    );
    // Without any it says so.
    case.rig.nothing_elsewhere();
    case.rig.run("own").await.unwrap();
    assert_eq!(case.rig.records("identity"), []);
    assert!(matches!(health().await, Health::Stuck { .. }));
    let letter = json!({ "to": ["kim@x.test"], "text": "x" });
    let no = case.rig.act(Level::Write, "send", None, letter).await;
    assert!(no.unwrap_err().to_string().contains("no address yet"));
}
