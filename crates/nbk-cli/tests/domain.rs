//! A domain on the real program: a server at home where people change it, and one
//! with a public address that fetches it from there. Both are on this computer,
//! and so is the only name server they may ask. It writes down every question, so
//! that nothing gets out unnoticed.

mod pair;

use hickory_proto::op::{Message, ResponseCode};
use hickory_proto::rr::RecordType;
use pair::{Nbk, Sam, World, question, until};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const A: RecordType = RecordType::A;
const AT: &str = "/example.test";
const KEY: &str = "YSBzZWNyZXQgZm9yIHR3bw==";

#[track_caller]
fn add(sam: &Sam, name: &str, kind: &str, value: &str) -> Value {
    let record = json!({ "name": name, "type": kind, "value": value });
    sam.call(AT, "add", None, record)
}

#[test]
fn a_domain_is_answered_for_from_two_servers() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (world, outside) = World::begin(&runtime);
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (home, public) = (
        Sam::start(here.path(), outside, &[]),
        Sam::start(there.path(), outside, &[]),
    );

    // At home: a domain, its records, and an undo.
    let new = json!({ "in": "/", "name": "example.test", "kind": "domain" });
    home.ok("create", new.clone());
    let www = ("www.example.test.", A);
    add(&home, "www", "A", "192.0.2.1");
    until("the first record", || {
        home.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    let added = add(&home, "shop", "CNAME", "www");
    until("a second one", || {
        home.asks("shop.example.test.", A).1.len() == 2
    });
    home.ok("undo", json!({ "changes": [added["change"]] }));
    until("the undo", || {
        home.asks("shop.example.test.", A).0 == ResponseCode::NXDomain
    });
    // There is only one of each, wherever it is.
    let mut twice = new;
    twice["name"] = "EXAMPLE.test.".into();
    let no = home.post("/v1/create", &twice).unwrap_err();
    assert!(no["why"].as_str().unwrap().contains("already"), "{no}");
    // It answers for nobody else, and never asks around for them.
    assert_eq!(home.asks("other.test.", A).0, ResponseCode::Refused);
    // All of it is for nobody without the key.
    let mut line = TcpStream::connect(home.nbk.dns).unwrap();
    line.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let all = question("example.test.", RecordType::AXFR);
    line.write_all(&(all.len() as u16).to_be_bytes()).unwrap();
    line.write_all(&all).unwrap();
    let mut long = [0; 2];
    line.read_exact(&mut long).unwrap();
    let mut bytes = vec![0; u16::from_be_bytes(long).into()];
    line.read_exact(&mut bytes).unwrap();
    let answer = Message::from_vec(&bytes).unwrap();
    assert_eq!(answer.metadata.response_code, ResponseCode::Refused);

    // The public one fetches it, once both know the key and may talk to each other.
    let from = home.nbk.dns.to_string();
    let copy = json!({
        "in": "/", "name": "example.test", "kind": "domain",
        "input": { "from": from, "key_name": "second", "key": KEY },
    });
    let no = public.post("/v1/create", &copy).unwrap_err();
    assert!(
        no["why"].as_str().unwrap().contains("private network"),
        "{no}"
    );
    for sam in [&home, &public] {
        sam.ok("allow_servers", json!({ "servers": ["127.0.0.1"] }));
    }
    let no = public.post("/v1/create", &copy).unwrap_err();
    assert!(
        no["why"].as_str().unwrap().contains("does not let us"),
        "{no}"
    );
    let share = json!({
        "address": public.nbk.dns.to_string(), "key_name": "second", "key": KEY,
    });
    home.call(AT, "share_zone", None, share);
    until("the public one has it", || {
        public.post("/v1/create", &copy).is_ok()
    });
    until("it answers there", || {
        public.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    let soa = |sam: &Sam| sam.asks("example.test.", RecordType::SOA).1;
    until("both have the same number", || soa(&public) == soa(&home));

    // A change at home is on the other one within seconds, because it is told.
    let start = Instant::now();
    add(&home, "new", "A", "192.0.2.8");
    until("the news", || {
        public.asks("new.example.test.", A).1 == ["192.0.2.8"]
    });
    println!("a change took {:?} to the other server", start.elapsed());
    let no = public.post(
        "/v1/call",
        &json!({ "ref": "/example.test", "action": "add",
            "input": { "name": "x", "type": "A", "value": "192.0.2.9" } }),
    );
    assert!(
        no.unwrap_err()["why"]
            .as_str()
            .unwrap()
            .contains("Change it there")
    );

    // Home is gone. The other one goes on. After a restart home answers from the
    // first question on, and the numbers go on as well.
    let (at, key, before) = (home.nbk.dns, home.key.clone(), soa(&home));
    drop(home);
    assert_eq!(public.asks(www.0, www.1).1, ["192.0.2.1"]);
    let nbk = Nbk::start(here.path(), at, outside, &[]);
    let home = Sam { nbk, key };
    until("home is back", || {
        home.asks(www.0, www.1).1 == ["192.0.2.1"]
    });
    // It noted whom it told of the change, perhaps after we looked. So the number may
    // be higher, and never lower, or the other one would think it has all of it.
    let number = |soa: &[String]| -> u64 {
        let number = soa[0].split(' ').nth(2).unwrap();
        number.parse().unwrap()
    };
    let now = soa(&home);
    assert!(number(&now) >= number(&before), "{now:?} after {before:?}");

    // The secret is nowhere to be read.
    let said = home
        .ok("get", json!({ "ref": "/example.test" }))
        .to_string()
        + &home
            .ok("activity", json!({ "under": "/example.test" }))
            .to_string()
        + &home
            .ok(
                "query",
                json!({ "ref": "/example.test", "query": { "kind": "domain" } }),
            )
            .to_string();
    assert!(!said.contains(KEY) && said.contains("second"), "{said}");

    // Without the internet a look at it says so, and nothing else happens.
    let look = json!({ "ref": "/example.test", "action": "look", "input": {} });
    let no = home.post("/v1/call", &look).unwrap_err();
    assert!(
        no.to_string().contains("name servers of the internet"),
        "{no}"
    );

    // In the trash it answers for nothing.
    home.ok("trash", json!({ "ref": "/example.test" }));
    until("it is gone", || {
        home.asks(www.0, www.1).0 == ResponseCode::Refused
    });
    home.ok(
        "restore",
        json!({ "ref": home.ok("list_trash", json!({}))["items"][0]["ref"] }),
    );
    until("it is back", || home.asks(www.0, www.1).1 == ["192.0.2.1"]);

    // The only questions that went out are the ones of that look, about the name
    // itself and the endings above it.
    let asked = world.asked();
    let known = ["test.", "."];
    let strange = asked.iter().filter(|name| !known.contains(&name.as_str()));
    assert_eq!(strange.collect::<Vec<_>>(), [""; 0]);
}
