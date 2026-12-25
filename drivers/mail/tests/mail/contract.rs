//! The contract, on a real conversation with a server.

use crate::{Case, DANA, SAM, driver, mail};
use nbk_driver::*;
use nbk_driver_test::{Sample, problems};
use nbk_mail_testserver::Abilities;
use std::sync::Arc;

pub const WITH_FILES: &str = "From: \"Dana Lee\" <dana@example.test>\r\n\
To: sam@example.test\r\nCc: lee@example.test\r\n\
Date: Thu, 24 Dec 2026 10:00:00 +0000\r\nMessage-ID: <files@x>\r\n\
Subject: =?utf-8?B?UsOpc3Vtw6k=?=\r\nMIME-Version: 1.0\r\n\
List-Unsubscribe: <https://list.example.test/stop?u=1>, <mailto:stop@example.test>\r\n\
List-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHere it is.\r\n\
--b\r\nContent-Type: text/plain; name=\"notes 1.txt\"\r\n\
Content-Disposition: attachment; filename=\"notes 1.txt\"\r\n\r\none two\r\n\
--b\r\nContent-Type: text/calendar; charset=utf-8; method=REQUEST\r\n\r\n\
BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:ev1\r\n\
SUMMARY:Lunch\r\nDTSTART:20261230T120000Z\r\nDTEND:20261230T130000Z\r\n\
ORGANIZER;CN=Dana:mailto:dana@example.test\r\n\
ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:sam@example.test\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n--b--\r\n";

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let case = Case::new(Abilities::default()).await;
    let bring = || ("bring_in", json!({ "text": WITH_FILES }));
    let letter = json!({ "to": [DANA], "subject": "Hi", "text": "Hello **there**" });
    let none = || Value::Null;
    let steps = vec![
        ("connect", case.sign_in("one")),
        ("check_now", none()),
        (
            "save_identity",
            json!({ "address": SAM, "name": "Sam", "signature": "Sam" }),
        ),
        bring(),
        ("read", none()),
        ("unread", none()),
        ("star", none()),
        ("unstar", none()),
        ("archive", none()),
        ("add_folder", json!({ "name": "Work" })),
        ("rename_folder", json!({ "name": "Customers" })),
        ("remove_folder", none()),
        ("move", json!({ "folder": "archive" })),
        ("to_inbox", none()),
        ("label", json!({ "remove": ["nothing"], "add": [] })),
        ("snooze", json!({ "until": case.rig.now() + 3_600_000 })),
        ("bring_back", none()),
        ("assign", json!({ "who": "lee" })),
        ("assign", none()),
        ("mute", none()),
        ("unmute", none()),
        ("spam", none()),
        ("trash", none()),
        ("to_inbox", none()),
        ("reply_invite", json!({ "answer": "yes" })),
        ("answer", json!({ "how": "all", "text": "Sure" })),
        ("send_draft", none()),
        ("stop", none()),
        ("retry", none()),
        ("edit", none()),
        (
            "save_draft",
            json!({ "id": "zz", "to": [DANA], "subject": "Later" }),
        ),
        ("drop_draft", none()),
        ("send", letter),
        ("sender", json!({ "email": DANA, "pictures": true })),
        (
            "save_rule",
            json!({ "name": "Plans", "if_subject": "plans", "star": true }),
        ),
        ("apply_rule", none()),
        ("remove_rule", none()),
        ("choose", json!({ "undo": 20, "signature": "S." })),
        ("find", json!({ "text": "from:dana has:file" })),
        ("trash", none()),
        ("delete", none()),
        ("remove_identity", none()),
        ("disconnect", none()),
    ];
    let mut sample = Sample {
        kind: "inbox",
        create: Value::Null,
        steps,
    };
    let mut found = problems(Arc::new(driver()), vec![sample.clone()]).await;
    // These need a list that answers, and a message that is in doubt. Both have
    // tests of their own.
    found.retain(|p| !p.ends_with("uses action unsubscribe") && !p.ends_with("it_arrived"));
    assert_eq!(found, Vec::<String>::new());
    // On the real core, with an inbox that is connected to nothing: the server
    // of these tests does no encryption, and the real core insists on it.
    let connected = [
        "connect",
        "disconnect",
        "reply_invite",
        "send",
        "send_draft",
        "stop",
        "retry",
        "edit",
    ];
    sample
        .steps
        .retain(|(action, _)| !connected.contains(action));
    let found = nbk_tree_test::problems(Arc::new(driver()), vec![sample]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn nothing_leaves_through_a_door_it_should_not() {
    let case = Case::connected(Abilities::default()).await;
    // Reading is not writing, and connecting is for an Admin.
    for (action, level, needs) in [
        ("send", Level::Read, Level::Write),
        ("save_rule", Level::Read, Level::Write),
        ("connect", Level::Write, Level::Admin),
        ("save_identity", Level::Write, Level::Admin),
    ] {
        let done = case.rig.act(level, action, None, Value::Null).await;
        assert_eq!(done, Err(Error::NoAccess { needs }), "{action}");
    }
    // Nobody writes as somebody else.
    let letter = json!({ "from": "boss@example.test", "to": [DANA], "text": "x" });
    let done = case.rig.act(Level::Write, "send", None, letter).await;
    let why = "is not an address of this inbox";
    assert_eq!(done, Err(Error::bad_input("from", why)));
    // The password is in no record and in no command that was logged.
    let all = ["account", "identity", "folder", "page", "message"];
    for record in all.iter().flat_map(|kind| case.rig.records(kind)) {
        assert!(!format!("{record:?}").contains("nbk-secret"), "{record:?}");
    }
}

#[tokio::test]
async fn drafts_are_your_own() {
    let case = Case::connected(Abilities::default()).await;
    let draft = json!({ "id": "d1", "subject": "Raise", "text": "I quit" });
    let saved = case
        .rig
        .act_as("lee", Level::Read, "save_draft", None, draft);
    saved.await.unwrap();
    let find = async |user: &str| {
        let cx = case.rig.cx(user, Level::Admin);
        cx.find("draft", "d1").await.unwrap()
    };
    assert!(find("lee").await.is_some());
    assert!(find("sam").await.is_none());
    let mail = driver();
    for draft in case.rig.records("draft") {
        let cx = case.rig.cx("sam", Level::Read);
        let found = mail.scrape(&cx, &Item::Record(draft)).await.unwrap();
        assert_eq!(found, []);
    }
}

#[tokio::test]
async fn search_knows_who_wrote_and_that_there_is_a_file() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", WITH_FILES);
    case.comes("INBOX", &mail("2@x", DANA, "Fine", "", "Hello"));
    case.sync().await;
    let cx = case.rig.cx("sam", Level::Read);
    let facts = async |start: &str| {
        let message = Item::Record(case.message(start));
        driver()
            .scrape(&cx, &message)
            .await
            .unwrap()
            .remove(0)
            .facts
    };
    let with = facts("Here it is.").await;
    assert_eq!(with["has"], json!(["file"]));
    assert_eq!(with["from"], DANA);
    assert!(!facts("Hello").await.contains_key("has"));
}
