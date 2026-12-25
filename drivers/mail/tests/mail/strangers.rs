//! What somebody with bad intentions can put in a mail, or a server in an answer.

use crate::{Case, DANA, SAM, mail};
use nbk_driver::*;
use nbk_mail_testserver::{Abilities, Lie};
use std::time::Duration;
use tokio::io::AsyncReadExt;

async fn page(case: &Case, start: &str) -> Value {
    let cx = case.rig.cx("sam", Level::Read);
    let at = format!("{}/page.json", case.message(start).id);
    let mut body = crate::driver().read(&cx, &at).await.unwrap();
    let mut out = String::new();
    body.from.read_to_string(&mut out).await.unwrap();
    serde_json::from_str(&out).unwrap()
}

/// What a mail with this `From` is warned about.
async fn warned(from: &str) -> Vec<String> {
    let case = Case::connected(Abilities::default()).await;
    // Sam wrote to Dana before, so her name means something.
    let hello = json!({ "to": [format!("Dana Lee <{DANA}>")], "subject": "Hi", "text": "Hello" });
    case.act("send", "", hello).await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    case.comes("INBOX", &mail("1@x", from, "Pay this", "", "Now, please"));
    case.sync().await;
    let page = page(&case, "Now, please").await;
    let all = page["warnings"].as_array().unwrap().iter();
    all.map(|w| w["what"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_name_that_lies_is_pointed_out() {
    for from in [
        "\"dana@example.test\" <eve@evil.test>",
        "\"Dana [dana@example.test]\" <eve@evil.test>",
        "\"dana@example.test:\" <eve@evil.test>",
        "\"dana@example.test.\" <eve@evil.test>",
        "\"|dana@example.test|\" <eve@evil.test>",
        "=?utf-8?Q?dana=E2=80=8B@example.test?= <eve@evil.test>",
        "=?utf-8?Q?dana=EF=BC=A0example.test?= <eve@evil.test>",
    ] {
        assert_eq!(warned(from).await, ["other_name"], "{from}");
    }
    // Two senders, in either way. Servers check the first, and people read one.
    for from in [
        "Dana <dana@example.test>, eve@evil.test",
        "eve@evil.test\r\nFrom: Dana <dana@example.test>",
        "Dana <dana@example.test>\r\nFrom: eve@evil.test",
    ] {
        assert_eq!(warned(from).await, ["several_senders"], "{from}");
    }
    for from in ["Dana Lee", "\"Dana Lee\" <>"] {
        assert_eq!(warned(from).await, ["no_sender"], "{from}");
    }
    // The name of somebody Sam writes to, and not their address.
    for from in [
        "Dana Lee <eve@evil.test>",
        "\"dana  LEE\" <dana.lee@evil.test>",
        "=?utf-8?Q?Dana=E2=80=8B_Lee?= <eve@evil.test>",
    ] {
        assert_eq!(warned(from).await, ["known_name"], "{from}");
    }
    for from in ["Dana Lee <dana@example.test>", "Eve <eve@evil.test>"] {
        assert_eq!(warned(from).await, Vec::<String>::new(), "{from}");
    }
}

/// What a stranger wrote goes into the headers of our answer.
#[tokio::test]
async fn nothing_from_a_stranger_gets_into_our_headers() {
    let case = Case::connected(Abilities::default()).await;
    let long = "x".repeat(5_000);
    let letter = format!(
        "References: <a\rBcc: eve@evil.test> <b\r\n X-Evil: yes> <ok@x> <{long}> <\u{fc}@x>\r\n\
         Reply-To: \"Dana\\\r\n X-Evil: yes\" <{DANA}>\r\n\
         From: =?utf-8?Q?Dana=0D=0ABcc:_eve@evil.test?= <{DANA}>\r\nTo: {SAM}\r\n\
         Message-ID: <c d\re@x>\r\nSubject: =?utf-8?Q?Hi=0D=0ABcc:_eve@evil.test?=\r\n\r\nWell?\r\n"
    );
    case.comes("INBOX", &letter);
    case.sync().await;
    let on = case.message("Well?").id;
    let draft = case.act("answer", &on, json!({ "how": "all" })).await;
    let id = draft["id"].as_str().unwrap();
    case.act("send_draft", id, Value::Null).await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let sent = &case.server.received()[0];
    assert_eq!(sent.to, [DANA]);
    let (head, _) = sent.text.split_once("\r\n\r\n").unwrap();
    let lines: Vec<_> = head.split("\r\n").collect();
    for line in &lines {
        assert!(!line.contains(['\r', '\n']) && line.is_ascii(), "{line:?}");
        assert!(line.len() < 998, "{} letters", line.len());
    }
    let names = lines.iter().filter(|l| !l.starts_with([' ', '\t']));
    let names: Vec<_> = names.map(|l| l.split(':').next().unwrap()).collect();
    let usual = [
        "Date",
        "From",
        "To",
        "Subject",
        "Message-ID",
        // No `In-Reply-To`: the ID of the letter cannot stand in a header.
        "References",
        "MIME-Version",
        "Content-Type",
    ];
    assert_eq!(names, usual, "{head}");
    assert!(head.contains("References: <ok@x>\r\n"), "{head}");
}

/// Every list and every device holds the record of a message.
#[tokio::test]
async fn a_message_cannot_make_a_huge_record() {
    let case = Case::connected(Abilities::default()).await;
    let long = "x".repeat(300_000);
    let many = "\"Somebody\" <a@b.test>, ".repeat(5_000);
    let part = "--p\r\nContent-Disposition: attachment; filename=a.txt\r\n\r\nx\r\n".repeat(20_000);
    let letter = format!(
        "From: {long} <{DANA}>\r\nTo: {long} <a@b.test>, {many}{SAM}\r\nCc: {long}@b.test\r\n\
         Reply-To: {long} <a@b.test>\r\nMessage-ID: <1@x>\r\nReferences: <{long}> <{long}>\r\n\
         Subject: {long}\r\nContent-Type: multipart/mixed; boundary=p\r\n\r\n{part}--p--\r\n"
    );
    case.comes("INBOX", &letter);
    case.sync().await;
    for kind in ["message", "thread"] {
        let all = case.rig.records(kind);
        assert_eq!(all.len(), 1);
        let size = serde_json::to_string(&all[0]).unwrap().len();
        assert!(size < 200_000, "a {kind} of {size} bytes");
    }
}

/// A server that keeps talking and never gets to the point.
#[tokio::test]
async fn an_answer_without_an_end_is_given_up() {
    let case = Case::new(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Hi", "", "Hello"));
    case.connect().await.unwrap();
    case.server.fault(|f| f.lie = Some(Lie::EmptyLines));
    let run = case.rig.run("sync");
    let over = tokio::time::timeout(Duration::from_secs(90), run).await;
    over.expect("it never ends").unwrap();
    case.server.fault(|f| f.lie = None);
    case.rig.wait(30 * 60_000);
    case.sync().await;
    assert_eq!(case.rig.records("message").len(), 1);
}
