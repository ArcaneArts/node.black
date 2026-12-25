//! The driver against the stand-in for the core, and against name servers on this
//! computer. No name is ever looked up outside: the stand-in only knows what a
//! test told it.

use nbk_domain::Domains;
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

mod common;
use common::{KEY, Town, answer};

const FILE: &str = "$ORIGIN example.test.\n@ SOA a. b. 1 2 3 4 5\n@ NS ns1.old.test.\n\
    @ A 192.0.2.1 ; the shop\nwww CNAME @\nodd A nonsense\n";

async fn rig(driver: Domains, input: Value) -> Result<Rig> {
    Rig::create(Arc::new(driver), "domain", input).await
}

async fn example() -> Rig {
    let input = json!({ "name": "example.test" });
    rig(Domains::default(), input).await.unwrap()
}

async fn add(rig: &Rig, name: &str, kind: &str, value: &str) -> Value {
    let input = json!({ "name": name, "type": kind, "value": value });
    let done = rig.act(Level::Write, "add", None, input).await;
    done.unwrap_or_else(|e| panic!("{name} {kind} {value}: {e}"))
}

fn lines(rig: &Rig) -> Vec<String> {
    let all = rig.records("record").into_iter().map(|r| {
        let number = r.number("priority").map(|p| format!("{p} "));
        let number = number.unwrap_or_default();
        format!(
            "{} {} {number}{}",
            r.text("name"),
            r.text("type"),
            r.text("value")
        )
    });
    let mut all: Vec<_> = all.collect();
    all.sort();
    all
}

fn domain(rig: &Rig) -> Record {
    rig.records("domain").pop().unwrap()
}

/// What the kit does with every driver, here and on the real core.
pub fn samples(town: &Town) -> Vec<Sample> {
    let at = town.at.to_string();
    vec![Sample {
        kind: "domain",
        create: json!({ "name": "example.test" }),
        steps: vec![
            (
                "add",
                json!({ "name": "www", "type": "A", "value": "192.0.2.1" }),
            ),
            (
                "add",
                json!({ "type": "MX", "value": "10 mail", "note": "ours" }),
            ),
            ("change", json!({ "ttl": 300 })),
            ("change", json!({ "off": true })),
            ("change", json!({ "off": null })),
            ("change", json!({ "off": false })),
            (
                "save_server",
                json!({ "host": "ns1.other.test", "ipv4": "192.0.2.53" }),
            ),
            ("remove_server", json!({})),
            (
                "details",
                json!({ "runs_out": "2028-06-30", "cost": 12.5, "currency": "EUR",
                        "registrar": "Names and Sons" }),
            ),
            ("bring_in", json!({ "text": FILE })),
            ("hints", json!({})),
            (
                "hints",
                json!({ "name": "a", "type": "A", "value": "192.0.2.1" }),
            ),
            (
                "share_zone",
                json!({ "address": at, "key_name": "second", "key": KEY }),
            ),
            ("drop_reader", json!({})),
            ("remove", json!({})),
            ("fetch_now", json!({})),
            (
                "follow",
                json!({ "from": at, "key_name": "second", "key": KEY }),
            ),
            ("unfollow", json!({})),
            ("mail", json!({})),
            ("add_address", json!({ "name": "hi", "to": "node:node2" })),
            ("change_address", json!({ "to": "node:node3" })),
            ("mail_on", json!({})),
            ("mail_records", json!({ "ipv4": "192.0.2.25" })),
            (
                "mail_settings",
                json!({ "relay_host": "smtp.other.test", "relay_password": "hush" }),
            ),
            ("remove_address", json!({})),
            ("mail_off", json!({})),
        ],
    }]
}

#[tokio::test(flavor = "multi_thread")]
async fn passes_the_kit() {
    let town = Town::start().await;
    // These two ask others, who only answer in the tests below.
    let asks = |p: &String| !p.contains("action look") && !p.contains("action ask_registry");
    let mut found = problems(Arc::new(Domains::default()), samples(&town)).await;
    found.retain(asks);
    assert_eq!(found, [""; 0]);
}

#[tokio::test]
async fn a_new_domain_begins_with_two_name_servers() {
    let rig = example().await;
    let hosts: Vec<_> = rig
        .records("server")
        .iter()
        .map(|s| s.text("host").to_owned())
        .collect();
    assert_eq!(hosts, ["ns1.example.test", "ns2.example.test"]);
    let hints = rig
        .act(Level::Read, "hints", None, json!({}))
        .await
        .unwrap();
    assert_eq!(hints["servers"][0]["id"], "no_address");
    assert_eq!(hints["answers_at"], Value::Null);
    for (input, says) in [
        (json!({ "name": "test" }), "ending"),
        (json!({ "name": "a b.test" }), "space"),
        // The node of the kit is called "My domain".
        (json!({}), "space"),
    ] {
        let e = rig_error(input).await;
        assert!(e.contains(says), "{e}");
    }
}

async fn rig_error(input: Value) -> String {
    rig(Domains::default(), input)
        .await
        .err()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn there_is_only_one_of_each() {
    let rig = example().await;
    let cx = rig.cx("sam", Level::Write);
    let found = cx.known("domains", "name", "example.test").await.unwrap();
    assert_eq!(found.len(), 1);
    // The driver asks that before it makes another one.
    let driver = Domains::default();
    let made = driver.create(
        &cx,
        Fields::from_iter([("name".to_owned(), json!("Example.TEST."))]),
    );
    let e = made.await.unwrap_err().to_string();
    assert!(e.contains("already"), "{e}");
}

#[tokio::test]
async fn a_zone_file_comes_in_and_goes_out() {
    let made = rig(Domains::default(), json!({ "file": "x" })).await;
    assert!(made.is_err(), "a file that nobody uploaded");
    let rig = example().await;
    let got = rig
        .act(Level::Write, "bring_in", None, json!({ "text": FILE }))
        .await
        .unwrap();
    assert_eq!((&got["added"], &got["left"]), (&json!(2), &json!(1)));
    assert_eq!(got["servers"], json!(["ns1.old.test"]));
    assert_eq!(got["left_out"][0]["line"], 6);
    assert_eq!(lines(&rig), ["@ A 192.0.2.1", "www CNAME example.test"]);
    // Again, nothing is twice.
    let again = rig
        .act(Level::Write, "bring_in", None, json!({ "text": FILE }))
        .await
        .unwrap();
    assert_eq!(again["added"], 0);
    // In place of what is there: the rest goes, and one Undo brings it back.
    let less = json!({ "text": "www CNAME @\nnew A 192.0.2.7", "replace": true });
    rig.act(Level::Write, "bring_in", None, less).await.unwrap();
    assert_eq!(lines(&rig), ["new A 192.0.2.7", "www CNAME example.test"]);
    rig.undo();
    assert_eq!(lines(&rig), ["@ A 192.0.2.1", "www CNAME example.test"]);

    let cx = rig.cx("lee", Level::Read);
    let files = Domains::default().list(&cx, "", None, 10).await.unwrap();
    assert_eq!(files[0].path, "example.test.zone");
    let mut text = String::new();
    let mut body = Domains::default()
        .read(&cx, "example.test.zone")
        .await
        .unwrap();
    use tokio::io::AsyncReadExt;
    body.from.read_to_string(&mut text).await.unwrap();
    assert!(text.contains("@\tIN\tA\t192.0.2.1 ; the shop"), "{text}");
    assert!(text.contains("@\tIN\tNS\tns1.example.test."), "{text}");
}

#[tokio::test]
async fn a_hint_comes_before_saving_and_forbids_nothing() {
    let rig = example().await;
    let input = json!({ "name": "home", "type": "A", "value": "192.168.1.4" });
    let before = rig
        .act(Level::Read, "hints", None, input.clone())
        .await
        .unwrap();
    assert_eq!(before["hints"][0]["id"], "private");
    assert!(rig.records("record").is_empty());
    let done = rig.act(Level::Write, "add", None, input).await.unwrap();
    assert_eq!(done["hints"][0]["id"], "private");
    assert_eq!(lines(&rig), ["home A 192.168.1.4"]);
    // How it will be kept, for whoever typed something else.
    let input = json!({ "name": "Shop.Example.test", "type": "cname", "value": "home" });
    let e = rig
        .act(Level::Read, "hints", None, input)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("type"), "{e}");
    let input = json!({ "name": "Shop.Example.test", "type": "CNAME", "value": "home" });
    let would = rig.act(Level::Read, "hints", None, input).await.unwrap()["would"].clone();
    assert_eq!(
        (&would["name"], &would["value"]),
        (&json!("shop"), &json!("home.example.test"))
    );
}

#[tokio::test]
async fn what_cannot_be_served_is_refused_also_from_a_device() {
    let rig = example().await;
    add(&rig, "www", "A", "192.0.2.1").await;
    let id = rig.records("record")[0].id.clone();
    let record = |value: &str| {
        let it = Record::new("record", &id).with("name", "www");
        it.with("type", "A").with("value", value)
    };
    let device = rig.from_device(Change::Put(record("nonsense"))).await;
    assert!(device.is_err());
    rig.from_device(Change::Put(record("192.0.2.2")))
        .await
        .unwrap();
    assert_eq!(lines(&rig), ["www A 192.0.2.2"]);
    let mut other = domain(&rig);
    other.fields.insert("name".into(), "other.test".into());
    assert!(rig.from_device(Change::Put(other)).await.is_err());
    let gone = Change::Remove {
        kind: "domain".into(),
        id: "domain".into(),
    };
    assert!(rig.from_device(gone).await.is_err());
    // Who may fetch it, and from where, is for an Admin to say.
    let mut follows = domain(&rig);
    follows.fields.insert("from".into(), "192.0.2.9".into());
    let e = rig.from_device(Change::Put(follows)).await.unwrap_err();
    assert_eq!(
        e,
        Error::NoAccess {
            needs: Level::Admin
        }
    );
    let reader = Record::new("reader", "r").with("address", "192.0.2.9");
    let e = rig.from_device(Change::Put(reader)).await.unwrap_err();
    assert_eq!(
        e,
        Error::NoAccess {
            needs: Level::Admin
        }
    );
}

#[tokio::test]
async fn the_name_servers_have_a_list_of_their_own() {
    let rig = example().await;
    let own = json!({ "name": "@", "type": "NS", "value": "ns.other.test" });
    let e = rig.act(Level::Write, "add", None, own).await.unwrap_err();
    assert!(e.to_string().contains("list of their own"), "{e}");
    add(&rig, "lab", "NS", "ns.other.test").await;
    let id = rig.records("server")[0].id.clone();
    let save = json!({ "id": id, "host": "ns1", "ipv4": "192.0.2.53", "ipv6": "2001:db8::53" });
    let said = rig
        .act(Level::Write, "save_server", None, save)
        .await
        .unwrap();
    assert_eq!(
        said["hints"][0]["id"], "no_address",
        "the second one has none yet"
    );
    // By its name alone, for whoever has no list in front of them.
    let same = json!({ "host": "NS1.example.test.", "ipv4": "192.0.2.54" });
    rig.act(Level::Write, "save_server", None, same)
        .await
        .unwrap();
    let servers = rig.records("server");
    let first = servers.iter().find(|s| s.id == id).unwrap();
    assert_eq!((servers.len(), first.text("ipv4")), (2, "192.0.2.54"));
    let other = servers.iter().find(|s| s.id != id).unwrap().id.clone();
    let twice = json!({ "id": other, "host": "ns1" });
    assert!(
        rig.act(Level::Write, "save_server", None, twice)
            .await
            .is_err()
    );
    let odd = json!({ "host": "ns3", "ipv4": "2001:db8::1" });
    assert!(
        rig.act(Level::Write, "save_server", None, odd)
            .await
            .is_err()
    );
}

const DAY: i64 = 24 * 60 * 60 * 1000;

#[tokio::test]
async fn people_hear_in_time_that_it_runs_out() {
    let rig = example().await;
    rig.give("dana", Some(Level::Admin));
    // It is the 24th of December 2026 in the kit.
    let details = json!({ "runs_out": "2027-01-30", "cost": 12, "currency": "EUR" });
    rig.act(Level::Write, "details", None, details)
        .await
        .unwrap();
    let mut heard = Vec::new();
    for _ in 0..45 {
        // Several times a day, and said once.
        for _ in 0..3 {
            rig.run("dates").await.unwrap();
        }
        let told = rig.told("dana");
        heard.extend(
            told[heard.len()..]
                .iter()
                .map(|text| (rig.now() / DAY, text.clone())),
        );
        rig.wait(DAY);
    }
    let end = 1_798_128_000_000 / DAY + 37;
    let days: Vec<_> = heard.iter().map(|(day, _)| end - day).collect();
    assert_eq!(days, [37, 30, 14, 7, 3, 1, 0], "{heard:?}");
    assert!(
        heard[0].1.contains("example.test runs out on 2027-01-30"),
        "{heard:?}"
    );
    let health = Domains::default()
        .health(&rig.cx("dana", Level::Read))
        .await
        .unwrap();
    assert!(matches!(health, Health::Stuck { why, .. } if why.contains("ran out")));
    // It was paid for, and everything begins again.
    let more = json!({ "runs_out": "2028-01-30", "renews": true });
    rig.act(Level::Write, "details", None, more).await.unwrap();
    rig.run("dates").await.unwrap();
    assert_eq!(rig.told("dana").len(), heard.len());
    rig.wait(330 * DAY);
    rig.run("dates").await.unwrap();
    let last = rig.told("dana").pop().unwrap();
    assert!(
        last.contains("renews on 2028-01-30 for 12.00 EUR"),
        "{last}"
    );
}

#[tokio::test]
async fn nobody_outside_is_asked_unless_somebody_wants_it() {
    let rig = example().await;
    let list = || {
        answer(
            200,
            json!({ "services": [[["test"], ["https://registry.test/"]]] }),
        )
    };
    let said = json!({ "events": [
        { "eventAction": "expiration", "eventDate": "2027-06-30T04:00:00Z" },
    ] });
    for _ in 0..10 {
        for runner in ["dates", "fetch", "notice"] {
            rig.run(runner).await.unwrap();
        }
        rig.wait(3 * DAY);
    }
    rig.act(Level::Read, "hints", None, json!({}))
        .await
        .unwrap();
    assert_eq!(rig.asked(), [""; 0], "it asked by itself");

    rig.will_answer(list());
    rig.will_answer(answer(200, said.clone()));
    let got = rig
        .act(Level::Write, "ask_registry", None, json!({}))
        .await
        .unwrap();
    assert_eq!(got["runs_out"], "2027-06-30");
    let asked = rig.asked();
    assert!(asked[0].starts_with("GET https://data.iana.org/rdap/dns.json (public)"));
    assert!(asked[1].starts_with("GET https://registry.test/domain/example.test (public)"));
    assert_eq!(domain(&rig).text("runs_out"), "2027-06-30");

    // Switched on, it asks once a week.
    rig.act(Level::Write, "details", None, json!({ "weekly": true }))
        .await
        .unwrap();
    rig.run("dates").await.unwrap();
    assert_eq!(rig.asked().len(), 2);
    rig.wait(8 * DAY);
    rig.will_answer(list());
    rig.will_answer(answer(200, said));
    rig.run("dates").await.unwrap();
    rig.run("dates").await.unwrap();
    assert_eq!(rig.asked().len(), 4);
    // Without the internet everything stays as it is.
    rig.wait(8 * DAY);
    rig.run("dates").await.unwrap();
    assert_eq!(domain(&rig).text("runs_out"), "2027-06-30");
}

#[tokio::test]
async fn a_registry_that_says_nothing_leaves_it_to_people() {
    let rig = example().await;
    for (answers, says) in [
        (vec![], "not answering"),
        (vec![answer(200, json!({ "services": [] }))], "by hand"),
        (
            vec![
                answer(
                    200,
                    json!({ "services": [[["test"], ["https://r.test/"]]] }),
                ),
                answer(404, json!({})),
            ],
            "does not know example.test",
        ),
    ] {
        answers.into_iter().for_each(|one| rig.will_answer(one));
        let e = rig.act(Level::Write, "ask_registry", None, json!({})).await;
        let e = e.unwrap_err().to_string();
        assert!(e.contains(says), "{e}");
    }
}

#[tokio::test]
async fn says_whether_the_world_asks_us() {
    // The servers of the ending, on this computer.
    let town = Town::start().await;
    let driver = Domains::default().asking_at(town.at.port());
    let rig = rig(driver, json!({ "name": "example.co.test" }))
        .await
        .unwrap();
    let look = || rig.act(Level::Write, "look", None, json!({}));
    let e = look().await.unwrap_err().to_string();
    assert!(e.contains("name servers of the internet"), "{e}");
    rig.world_says("NS", "co.test", &["127.0.0.1."]);
    assert_eq!(look().await.unwrap()["state"], "nothing");
    town.hands_on("example.co.test", &[("ns.old.test", "")]);
    assert_eq!(look().await.unwrap()["state"], "others");
    let ids: Vec<_> = rig.records("server").iter().map(|s| s.id.clone()).collect();
    for (id, host) in ids.iter().zip(["ns1", "ns2"]) {
        let save = json!({ "id": id, "host": host, "ipv4": "192.0.2.53" });
        rig.act(Level::Write, "save_server", None, save)
            .await
            .unwrap();
    }
    let (one, two) = ("ns1.example.co.test", "ns2.example.co.test");
    town.hands_on(
        "example.co.test",
        &[(one, "192.0.2.53"), (two, "192.0.2.9")],
    );
    let seen = look().await.unwrap();
    assert_eq!(seen["state"], "partly");
    assert_eq!(seen["servers"][1]["state"], "other_address");
    town.hands_on(
        "example.co.test",
        &[(one, "192.0.2.53"), (two, "192.0.2.53")],
    );
    rig.world_says(
        "SOA",
        "example.co.test",
        &["ns1.example.co.test. h.example.co.test. 77 1 1 1 1"],
    );
    let seen = look().await.unwrap();
    assert_eq!(
        (&seen["state"], &seen["serial"]),
        (&json!("ours"), &json!(77))
    );
    assert_eq!(domain(&rig).fields["seen"], seen);
}

#[tokio::test]
async fn a_copy_follows_the_other_server() {
    let town = Town::start().await;
    town.has(
        "example.test",
        &[("@", "A", "192.0.2.1"), ("t", "TXT", "a \"b\" ü")],
        1,
    );
    let from = town.at.to_string();
    let input = |key: &str| json!({ "name": "example.test", "from": from, "key_name": "second", "key": key });
    // Whoever typed something wrong hears it, and nothing is made.
    let e = rig_error(input("d3Jvbmc=")).await;
    assert!(e.contains("does not have the same key"), "{e}");
    let mut nowhere = input(KEY);
    nowhere["from"] = "127.0.0.1:1".into();
    let e = rig_error(nowhere).await;
    assert!(e.contains("is not answering"), "{e}");
    let e = rig_error(
        json!({ "name": "other.test", "from": from, "key_name": "second",
        "key": KEY }),
    )
    .await;
    assert!(e.contains("does not let us"), "{e}");

    let rig = rig(Domains::default(), input(KEY)).await.unwrap();
    let first = [
        "@ A 192.0.2.1",
        "@ NS ns1.example.test",
        "ns1 A 192.0.2.53",
        "t TXT a \"b\" ü",
    ];
    assert_eq!(lines(&rig), first);
    let kept = rig.records("record");
    // Nobody changes it here, by hand or on a device.
    let more = json!({ "name": "x", "type": "A", "value": "192.0.2.7" });
    let e = rig.act(Level::Admin, "add", None, more).await.unwrap_err();
    assert!(e.to_string().contains("Change it there"), "{e}");
    let gone = Change::Remove {
        kind: "record".into(),
        id: kept[0].id.clone(),
    };
    assert!(rig.from_device(gone).await.is_err());

    // Nothing new, nothing saved.
    let before = domain(&rig);
    rig.wait(5 * 60_000);
    rig.run("fetch").await.unwrap();
    assert_eq!(domain(&rig), before);
    town.has(
        "example.test",
        &[("@", "A", "192.0.2.1"), ("new", "A", "192.0.2.8")],
        2,
    );
    rig.run("fetch").await.unwrap();
    let now = [
        "@ A 192.0.2.1",
        "@ NS ns1.example.test",
        "new A 192.0.2.8",
        "ns1 A 192.0.2.53",
    ];
    assert_eq!(lines(&rig), now);
    // What stayed is still the same record.
    let same = rig
        .records("record")
        .iter()
        .filter(|r| kept.contains(r))
        .count();
    assert_eq!(same, 3);

    // The other one is gone. It goes on with what it has, and says so.
    rig.give("dana", Some(Level::Admin));
    town.stop();
    for _ in 0..4 {
        rig.run("fetch").await.unwrap();
    }
    assert_eq!(rig.told("dana").len(), 1);
    assert_eq!(lines(&rig), now);
    let health = Domains::default()
        .health(&rig.cx("dana", Level::Read))
        .await
        .unwrap();
    assert!(matches!(health, Health::Stuck { .. }), "{health:?}");

    // From now on it is looked after here, with the name servers it had.
    rig.act(Level::Admin, "unfollow", None, json!({}))
        .await
        .unwrap();
    let server = &rig.records("server")[0];
    assert_eq!(
        (server.text("host"), server.text("ipv4")),
        ("ns1.example.test", "192.0.2.53")
    );
    add(&rig, "x", "A", "192.0.2.7").await;
}

#[tokio::test]
async fn whoever_fetches_it_hears_of_changes() {
    let town = Town::start().await;
    town.forgets("example.test");
    let rig = example().await;
    let share = json!({ "address": town.at.to_string(), "key_name": "second", "key": KEY });
    let e = rig
        .act(Level::Write, "share_zone", None, share.clone())
        .await
        .unwrap_err();
    assert_eq!(
        e,
        Error::NoAccess {
            needs: Level::Admin
        }
    );
    rig.act(Level::Admin, "share_zone", None, share)
        .await
        .unwrap();
    rig.run("notice").await.unwrap();
    rig.run("tell").await.unwrap();
    // It does not look after this domain yet.
    let problem = |rig: &Rig| rig.records("reader")[0].text("problem").to_owned();
    assert!(
        problem(&rig).contains("does not look after"),
        "{}",
        problem(&rig)
    );
    town.copies("example.test");
    rig.run("tell").await.unwrap();
    assert_eq!((town.told(), problem(&rig).as_str()), (1, ""));

    // Only what the world can see is worth a word.
    let wakes = || rig.wakes().get("tell").copied();
    rig.run("notice").await.unwrap();
    assert_eq!(wakes(), None);
    rig.act(
        Level::Write,
        "details",
        None,
        json!({ "registrar": "Names" }),
    )
    .await
    .unwrap();
    rig.run("notice").await.unwrap();
    assert_eq!(wakes(), None);
    add(&rig, "www", "A", "192.0.2.1").await;
    rig.run("notice").await.unwrap();
    assert!(wakes().is_some());
    rig.run("tell").await.unwrap();
    // Also when something goes.
    let id = rig.records("record")[0].id.clone();
    rig.act(Level::Write, "remove", Some(&id), json!({}))
        .await
        .unwrap();
    rig.run("notice").await.unwrap();
    assert!(wakes().is_some());

    // The key opens nothing once nobody is left who uses it.
    let id = rig.records("reader")[0].id.clone();
    rig.act(Level::Admin, "drop_reader", Some(&id), json!({}))
        .await
        .unwrap();
    assert_eq!(domain(&rig).text("key_name"), "");
}

async fn act(
    rig: &Rig,
    level: Level,
    action: &str,
    on: Option<&str>,
    input: Value,
) -> Result<Value> {
    rig.act(level, action, on, input).await
}

async fn mail(rig: &Rig) -> Value {
    act(rig, Level::Read, "mail", None, json!({}))
        .await
        .unwrap()
}

/// What each record for mail is, by ID.
async fn states(rig: &Rig) -> Vec<String> {
    let said = mail(rig).await;
    let needs = said["needs"].as_array().unwrap().iter();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let all = needs.map(|need| format!("{} {}", text(&need["id"]), text(&need["state"])));
    all.collect()
}

#[tokio::test]
async fn mail_needs_a_few_records_and_adds_them() {
    let rig = example().await;
    assert_eq!(mail(&rig).await["on"], false);
    let hi = json!({ "name": "Hi", "to": "node:inbox1" });
    let added = act(&rig, Level::Write, "add_address", None, hi.clone())
        .await
        .unwrap();
    assert_eq!(added["address"], "hi@example.test");
    assert_eq!(added["records_missing"], 5);
    let address = rig.records("address").pop().unwrap();
    assert_eq!(address.text("to"), "node:inbox1");
    // Each only once, and only for an inbox.
    for (name, to) in [
        ("HI@example.test", "node:inbox2"),
        ("a@other.test", "node:inbox1"),
        ("a b", "node:inbox1"),
        ("ok", "node:inbox1#message/m1"),
        ("ok", "/inbox"),
    ] {
        let input = json!({ "name": name, "to": to });
        let no = act(&rig, Level::Write, "add_address", None, input).await;
        assert!(
            matches!(no, Err(Error::BadInput { .. })),
            "{name} {to}: {no:?}"
        );
    }
    let said = mail(&rig).await;
    assert_eq!(
        (&said["on"], &said["host"]),
        (&json!(true), &json!("mail.example.test"))
    );
    let missing = ["mx", "address", "spf", "dkim", "dmarc", "reports"];
    assert_eq!(
        states(&rig).await,
        missing.map(|id| format!("{id} missing"))
    );

    // Where the server is only the person knows.
    let done = act(&rig, Level::Write, "mail_records", None, json!({}))
        .await
        .unwrap();
    assert_eq!(done, json!({ "added": 4, "left": ["address"] }));
    let done = json!({ "ipv4": "192.0.2.25", "ipv6": "2001:db8::25" });
    let done = act(&rig, Level::Write, "mail_records", None, done)
        .await
        .unwrap();
    assert_eq!(done["added"], 2);
    let is = lines(&rig);
    assert_eq!(is[0], "@ MX 10 mail.example.test");
    assert_eq!(is[1], "@ TXT v=spf1 mx ~all");
    assert_eq!(is[2], "_dmarc TXT v=DMARC1; p=quarantine");
    assert!(
        is[5].starts_with("nodeblack._domainkey TXT v=DKIM1; k=rsa; p="),
        "{is:?}"
    );
    let there = [
        "mx there",
        "address there",
        "spf there",
        "dkim there",
        "dmarc there",
    ];
    assert_eq!(states(&rig).await[..5], there);
    // Pressed again, nothing happens, and nothing about it is odd.
    let done = act(&rig, Level::Write, "mail_records", None, json!({}))
        .await
        .unwrap();
    assert_eq!(done["added"], 0);
    let hints = act(&rig, Level::Read, "hints", None, json!({}))
        .await
        .unwrap();
    assert_eq!(hints["hints"], json!([]));
    // One that knows where it is does not ask.
    let rig = example().await;
    let ns = json!({ "host": "ns1", "ipv4": "192.0.2.53" });
    act(&rig, Level::Write, "save_server", None, ns)
        .await
        .unwrap();
    act(&rig, Level::Write, "mail_on", None, json!({}))
        .await
        .unwrap();
    let done = act(&rig, Level::Write, "mail_records", None, json!({}))
        .await
        .unwrap();
    assert_eq!(done, json!({ "added": 5, "left": [] }));
    assert!(lines(&rig).contains(&"mail A 192.0.2.53".to_owned()));
}

#[tokio::test]
async fn mail_that_is_elsewhere_stays_there_until_somebody_says_so() {
    let rig = example().await;
    add(&rig, "@", "MX", "1 smtp.google.test").await;
    add(&rig, "@", "MX", "5 alt.google.test").await;
    add(&rig, "@", "TXT", "v=spf1 include:_spf.google.test -all").await;
    add(&rig, "_dmarc", "TXT", "v=DMARC1; p=none").await;
    act(&rig, Level::Write, "mail_on", None, json!({}))
        .await
        .unwrap();
    assert_eq!(
        states(&rig).await[..5],
        [
            "mx other",
            "address missing",
            "spf other",
            "dkim missing",
            "dmarc there"
        ]
    );
    let ip = json!({ "ipv4": "192.0.2.25" });
    let done = act(&rig, Level::Write, "mail_records", None, ip)
        .await
        .unwrap();
    assert_eq!(done, json!({ "added": 2, "left": ["mx", "spf"] }));
    let off = |rig: &Rig| {
        rig.records("record")
            .iter()
            .filter(|r| r.yes("off"))
            .count()
    };
    assert_eq!(off(&rig), 0);
    let one = json!({ "replace": true, "only": ["spf"] });
    act(&rig, Level::Write, "mail_records", None, one)
        .await
        .unwrap();
    assert_eq!(off(&rig), 1);
    let new = "@ TXT v=spf1 include:_spf.google.test mx -all".to_owned();
    assert!(lines(&rig).contains(&new), "{:?}", lines(&rig));
    let all = json!({ "replace": true });
    act(&rig, Level::Write, "mail_records", None, all)
        .await
        .unwrap();
    assert_eq!(off(&rig), 3, "switched off and not removed");
    let ours = "@ MX 10 mail.example.test".to_owned();
    assert!(lines(&rig).contains(&ours));
    rig.undo();
    assert_eq!(off(&rig), 1);
    assert_eq!(states(&rig).await[0], "mx other");
}

#[tokio::test]
async fn who_gets_to_see_all_mail_is_for_admins() {
    let rig = example().await;
    act(&rig, Level::Write, "mail_on", None, json!({}))
        .await
        .unwrap();
    let relay = json!({
        "relay_host": "smtp.other.test", "relay_user": "me", "relay_password": "hush",
        "relay_spf": "include:spf.other.test",
    });
    for (action, input) in [("mail_settings", relay.clone()), ("mail_off", json!({}))] {
        let no = act(&rig, Level::Write, action, None, input).await;
        assert_eq!(
            no,
            Err(Error::NoAccess {
                needs: Level::Admin
            }),
            "{action}"
        );
    }
    // Nor from a device, past the action.
    let mut domain = domain(&rig);
    domain.fields["mail"]["relay_host"] = "smtp.eve.test".into();
    let no = rig.from_device(Change::Put(domain)).await;
    assert_eq!(
        no,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    );
    let address = Record::new("address", "x").with("address", "x@example.test");
    let no = rig
        .from_device(Change::Put(address.with("to", "node:n1")))
        .await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    act(&rig, Level::Admin, "mail_settings", None, relay)
        .await
        .unwrap();
    let said = mail(&rig).await;
    assert_eq!(said["relay_password"], true);
    assert_eq!(said["sending"]["relay_user"], "me");
    assert!(!said.to_string().contains("hush"));
    let spf = said["needs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "spf");
    assert_eq!(spf.unwrap()["value"], "v=spf1 include:spf.other.test ~all");
    // One at home has no name, only an address.
    let home = json!({ "relay_host": "192.168.1.5" });
    act(&rig, Level::Admin, "mail_settings", None, home)
        .await
        .unwrap();
    let odd = json!({ "relay_host": "a b" });
    let no = act(&rig, Level::Admin, "mail_settings", None, odd).await;
    assert!(matches!(no, Err(Error::BadInput { field, .. }) if field == "relay_host"));
    // Without the other server nothing is left of it.
    let straight = json!({ "relay_host": null });
    act(&rig, Level::Admin, "mail_settings", None, straight)
        .await
        .unwrap();
    assert_eq!(mail(&rig).await["sending"], json!({}));
}

#[tokio::test]
async fn sees_what_the_world_says_about_its_mail() {
    let rig = example().await;
    act(&rig, Level::Write, "mail_on", None, json!({}))
        .await
        .unwrap();
    let ip = json!({ "ipv4": "192.0.2.25" });
    act(&rig, Level::Write, "mail_records", None, ip)
        .await
        .unwrap();
    let look = async || {
        let said = act(&rig, Level::Write, "look_at_mail", None, json!({})).await;
        said.map(|said| {
            let all = said["sees"].as_array().unwrap().iter();
            let text = |one: &Value| one.as_str().unwrap().to_owned();
            let all = all.map(|one| format!("{} {}", text(&one["id"]), text(&one["state"])));
            all.collect::<Vec<_>>()
        })
    };
    assert!(matches!(look().await, Err(Error::Unavailable { .. })));
    rig.world_says("MX", "example.test", &["1 smtp.google.test."]);
    assert_eq!(
        look().await.unwrap(),
        [
            "mx other",
            "address missing",
            "back missing",
            "spf missing",
            "dkim missing",
            "dmarc missing"
        ]
    );
    rig.world_says(
        "MX",
        "example.test",
        &["20 b.test.", "10 Mail.example.test."],
    );
    rig.world_says("A", "mail.example.test", &["192.0.2.25"]);
    rig.world_says("PTR", "25.2.0.192.in-addr.arpa", &["mail.example.test."]);
    rig.world_says(
        "TXT",
        "example.test",
        &["\"google=1\"", "\"v=spf1 mx ~all\""],
    );
    rig.world_says("TXT", "_dmarc.example.test", &["\"v=DMARC1; p=none\""]);
    let key = lines(&rig)
        .into_iter()
        .find(|line| line.contains("DKIM1"))
        .unwrap();
    let key = key.split_once("TXT ").unwrap().1.to_owned();
    // Long texts come in pieces.
    let pieces = format!("\"{}\" \"{}\"", &key[..30], &key[30..]);
    rig.world_says("TXT", "nodeblack._domainkey.example.test", &[&pieces]);
    let fine = ["mx", "address", "back", "spf", "dkim", "dmarc"].map(|id| format!("{id} fine"));
    assert_eq!(look().await.unwrap(), fine);
}
