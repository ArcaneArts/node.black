//! Mail between two whole programs, each with a domain and an inbox of its own. They
//! are on this computer, and so is the only name server they may ask.

mod pair;

use pair::{Nbk, Sam, World, until};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// A port that nobody has right now.
fn port() -> u16 {
    let any = TcpListener::bind("127.0.0.1:0").unwrap();
    any.local_addr().unwrap().port()
}

/// How a server is started that takes mail at one port and finds others at another.
fn ways(name: &str, own: u16, other: u16) -> Vec<String> {
    let own = format!("127.0.0.1:{own}");
    ["--mail", &own, "--mail-name", name, "--mail-out"]
        .iter()
        .map(|one| (*one).to_owned())
        .chain([other.to_string()])
        .collect()
}

fn start(folder: &Path, world: SocketAddr, ways: &[String]) -> Sam {
    let ways: Vec<_> = ways.iter().map(String::as_str).collect();
    let sam = Sam::start(folder, world, &ways);
    sam.ok("allow_servers", json!({ "servers": ["127.0.0.1"] }));
    sam
}

/// Somebody with an inbox, and an address in a domain of their own.
fn settles(sam: &Sam, domain: &str, name: &str) {
    sam.ok(
        "create",
        json!({ "in": "/", "name": domain, "kind": "domain" }),
    );
    sam.ok(
        "create",
        json!({ "in": "/", "name": name, "kind": "inbox" }),
    );
    let at = format!("/{domain}");
    let address = json!({ "name": name, "to": format!("/{name}") });
    let added = sam.call(&at, "add_address", None, address);
    assert_eq!(added["reply"]["address"], format!("{name}@{domain}"));
    assert_eq!(added["reply"]["records_missing"], 5, "{added}");
    let records = sam.call(&at, "mail_records", None, json!({ "ipv4": "127.0.0.1" }));
    assert_eq!(records["reply"], json!({ "added": 5, "left": [] }));
}

fn all(sam: &Sam, at: &str, kind: &str) -> Vec<Value> {
    let query = json!({ "ref": at, "query": { "kind": kind, "limit": 100 } });
    let found = sam.ok("query", query);
    found["items"].as_array().unwrap().clone()
}

/// The message with this subject, once it is there.
#[track_caller]
fn gets(sam: &Sam, at: &str, subject: &str) -> Value {
    let mut found = None;
    until(subject, || {
        let mut all = all(sam, at, "message").into_iter();
        found = all.find(|it| it["fields"]["subject"] == subject);
        found.is_some()
    });
    found.unwrap()
}

fn sends(sam: &Sam, at: &str, to: &[&str], subject: &str, text: &str) -> Value {
    // Nobody wants to take it back here, so it goes at once.
    sam.call(at, "choose", None, json!({ "undo": 0 }));
    let letter = json!({ "to": to, "subject": subject, "text": text });
    sam.call(at, "send", None, letter)["reply"].clone()
}

/// Talks to a mail server by hand, and gives its answer to every line.
fn says(port: u16, lines: &[&str]) -> Vec<String> {
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut to = stream.try_clone().unwrap();
    let mut from = BufReader::new(stream);
    let mut hear = || {
        let mut whole = String::new();
        loop {
            let mut line = String::new();
            if from.read_line(&mut line).unwrap_or(0) == 0 {
                return whole;
            }
            whole.push_str(&line);
            if line.as_bytes().get(3) == Some(&b' ') {
                return whole;
            }
        }
    };
    let mut out = vec![hear()];
    for line in lines {
        to.write_all(format!("{line}\r\n").as_bytes()).unwrap();
        out.push(hear());
    }
    out
}

fn raw(sam: &Sam, at: &str, message: &Value) -> String {
    let id = message["id"].as_str().unwrap();
    let place = sam.ok("get", json!({ "ref": at }))["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = format!("{}/v1/read", sam.nbk.address);
    let ask = ureq::get(url).query("ref", format!("{place}/{id}/message.eml"));
    let ask = ask.header("authorization", format!("Bearer {}", sam.key));
    ask.call().unwrap().body_mut().read_to_string().unwrap()
}

#[test]
fn two_servers_write_to_each_other() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (world, outside) = World::begin(&runtime);
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (port(), port());
    let (ways_a, ways_b) = (ways("mail.a.test", a, b), ways("mail.b.test", b, a));
    let sam = start(one.path(), outside, &ways_a);
    let lee = start(two.path(), outside, &ways_b);
    settles(&sam, "a.test", "sam");
    settles(&lee, "b.test", "lee");
    world.learns(&sam, "/a.test");
    world.learns(&lee, "/b.test");
    let status = sam.ok("get_status", json!({ "ref": "/sam" }));
    assert_eq!(status["health"], "fine", "{status}");

    // There, with proof of who it is from, and encrypted on the way.
    sends(
        &sam,
        "/sam",
        &["lee@b.test", "nobody@b.test"],
        "The mast",
        "Is it there?",
    );
    let came = gets(&lee, "/lee", "The mast");
    let fields = &came["fields"];
    assert_eq!(fields["folders"], json!(["inbox"]), "{came}");
    assert_eq!(fields["came_to"], "lee@b.test");
    assert_eq!(fields["unread"], true);
    let text = raw(&lee, "/lee", &came);
    for has in [
        "Return-Path: <sam@a.test>\r\nAuthentication-Results: mail.b.test",
        "dkim=pass",
        "dmarc=pass",
        "\tby mail.b.test with ESMTPS;",
        "DKIM-Signature: v=1; a=rsa-sha256; s=nodeblack; d=a.test;",
    ] {
        assert!(text.contains(has), "{has} is not in\n{text}");
    }
    // Sam hears that one of the two does not exist, in the same conversation.
    let told = gets(&sam, "/sam", "Re: The mast");
    assert_eq!(told["fields"]["from"], "mailer-daemon@a.test");
    let text = raw(&sam, "/sam", &told);
    assert!(
        text.contains("nobody@b.test: There is nobody with this address"),
        "{text}"
    );
    until("nothing is left to send", || {
        all(&sam, "/sam", "outgoing").is_empty()
    });

    // Back again, with an answer.
    let on = came["id"].as_str().unwrap();
    let draft = lee.call(
        "/lee",
        "answer",
        Some(on),
        json!({ "how": "reply", "text": "It is." }),
    );
    lee.call("/lee", "choose", None, json!({ "undo": 0 }));
    let draft = draft["reply"]["id"].as_str().unwrap().to_owned();
    lee.call("/lee", "send_draft", Some(&draft), json!({}));
    let from_lee = || {
        let all = all(&sam, "/sam", "message").into_iter();
        let mut all = all.filter(|it| it["fields"]["from"] == "lee@b.test");
        all.next()
    };
    until("the answer", || from_lee().is_some());
    assert_eq!(from_lee().unwrap()["fields"]["folders"], json!(["inbox"]));
    // One conversation: the letter, whom it did not reach, and the answer.
    let threads = all(&sam, "/sam", "thread");
    assert_eq!(threads.len(), 1, "{threads:#?}");
    assert_eq!(threads[0]["fields"]["count"], 3);

    // Somebody who only says that they are Sam is not believed. The domain of Sam
    // says what to do with that.
    let letter = "From: Sam <sam@a.test>\r\nTo: lee@b.test\r\nSubject: Pay this\r\n\
                  Message-ID: <x@a.test>\r\n\r\nNow.\r\n.";
    let said = says(
        b,
        &[
            "EHLO a.test",
            "MAIL FROM:<sam@a.test>",
            "RCPT TO:<lee@b.test>",
            "DATA",
            letter,
        ],
    );
    assert!(said.last().unwrap().starts_with("250"), "{said:?}");
    let forged = gets(&lee, "/lee", "Pay this");
    assert_eq!(forged["fields"]["folders"], json!(["spam"]), "{forged}");
    assert!(
        forged["fields"]["doubt"]
            .as_str()
            .unwrap()
            .contains("a.test")
    );

    // Neither passes anything on, nor says yes to somebody who is not here.
    for to in ["sam@a.test", "someone@elsewhere.test", "nobody@b.test"] {
        let to = format!("RCPT TO:<{to}>");
        let said = says(b, &["EHLO a.test", "MAIL FROM:<sam@a.test>", &to, "DATA"]);
        assert!(
            said[3].starts_with("550") && said[4].starts_with("503"),
            "{said:?}"
        );
    }

    // The other one is not there. It is kept, and goes out once it is back.
    let key = lee.key.clone();
    drop(lee);
    sends(&sam, "/sam", &["lee@b.test"], "Tomorrow", "Nine?");
    let waiting = || all(&sam, "/sam", "outgoing");
    until("the first try", || {
        waiting().iter().any(|it| it["fields"]["tries"] == 1)
    });
    let kept = waiting()[0].clone();
    assert_eq!(kept["fields"]["state"], "waiting", "{kept}");
    let ways_b: Vec<_> = ways_b.iter().map(String::as_str).collect();
    let nbk = Nbk::start(two.path(), "127.0.0.1:0".parse().unwrap(), outside, &ways_b);
    let lee = Sam { nbk, key };
    sam.call("/sam", "retry", kept["id"].as_str(), json!({}));
    gets(&lee, "/lee", "Tomorrow");
    until("it is filed", || waiting().is_empty());

    // In the trash the inbox takes nothing, and nothing is lost by that.
    lee.ok("trash", json!({ "ref": "/lee" }));
    let ask = [
        "EHLO a.test",
        "MAIL FROM:<sam@a.test>",
        "RCPT TO:<lee@b.test>",
    ];
    assert!(says(b, &ask)[3].starts_with("451"), "it has to come again");

    // Nobody was asked about anything but these two domains, and what is above them.
    let strange: Vec<_> = world
        .asked()
        .into_iter()
        .filter(|name| !name.to_lowercase().ends_with("test."))
        .collect();
    assert_eq!(strange, [""; 0]);
}
