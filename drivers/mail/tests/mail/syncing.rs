//! Both sides change, and end up the same.

use crate::{Case, DANA, SAM, driver, mail};
use nbk_driver::*;
use nbk_mail_testserver::{Abilities, Lie};
use std::time::{Duration, Instant};

fn all() -> [Abilities; 3] {
    let modern = Abilities::default();
    // Does not say where things went, or what changed.
    let middling = Abilities {
        uidplus: false,
        condstore: false,
        esearch: false,
        ..Abilities::default()
    };
    [modern, middling, Abilities::old()]
}

fn some(case: &Case, count: usize) {
    for n in 0..count {
        let text = mail(
            &format!("{n}@x"),
            DANA,
            &format!("Subject {n}"),
            "",
            &format!("Text {n}"),
        );
        case.comes("INBOX", &text);
    }
}

#[tokio::test]
async fn fetches_what_is_there() {
    for abilities in all() {
        let case = Case::new(abilities).await;
        some(&case, 5);
        case.server.put(
            SAM,
            "Sent",
            1,
            &["\\Seen"],
            mail("s@x", SAM, "Mine", "", "Sent"),
        );
        case.connect().await.unwrap();
        case.sync().await;
        assert_eq!(case.rig.records("message").len(), 6);
        assert_eq!(case.rig.records("thread").len(), 6);
        let one = case.message("Text 3");
        assert_eq!((one.text("subject"), one.text("from")), ("Subject 3", DANA));
        assert!(one.yes("unread") && !one.text("raw").is_empty());
        assert!(!one.fields.contains_key("wanted"));
        assert!(case.message("Sent").yes("mine"));
        let account = &case.rig.records("account")[0];
        assert_eq!(
            (account.text("state"), account.number("total")),
            ("fine", Some(6))
        );
        // Mail that was there before is nothing to tell people about.
        assert_eq!(case.rig.notices(), []);
        case.in_step();
        // Nothing to do means nothing is done.
        let before = case.rig.records("message");
        case.sync().await;
        assert_eq!(case.rig.records("message"), before);
    }
}

#[tokio::test]
async fn what_happens_there_happens_here() {
    for abilities in all() {
        let case = Case::new(abilities).await;
        some(&case, 6);
        case.connect().await.unwrap();
        case.sync().await;
        let ids = |case: &Case| {
            let all = case.rig.records("message");
            all.into_iter().map(|m| m.id).collect::<Vec<_>>()
        };
        let before = ids(&case);
        case.server.flag(SAM, "INBOX", 1, "\\Seen", true);
        case.server.flag(SAM, "INBOX", 2, "\\Flagged", true);
        case.server.shift(SAM, "INBOX", 3, "Archive");
        case.server.shift(SAM, "INBOX", 4, "Trash");
        case.server.remove(SAM, "INBOX", 5);
        case.sync().await;
        case.in_step();
        let gone: Vec<_> = before
            .iter()
            .filter(|id| !ids(&case).contains(id))
            .collect();
        assert_eq!(gone.len(), 1, "only the one that was removed");
        assert_eq!(case.message("Text 2").texts("folders"), ["archive"]);
        assert_eq!(case.rig.records("thread").len(), 5);
    }
}

#[tokio::test]
async fn what_happens_here_happens_there() {
    for abilities in all() {
        let case = Case::new(abilities).await;
        some(&case, 6);
        case.connect().await.unwrap();
        case.sync().await;
        let thread = |n: usize| case.thread(&format!("Subject {n}")).id;
        case.act(
            "read",
            &thread(0),
            json!({ "also": [thread(1), thread(2)] }),
        )
        .await;
        case.act("star", &thread(1), Value::Null).await;
        case.act("archive", &thread(2), Value::Null).await;
        case.act("trash", &thread(3), Value::Null).await;
        case.act("spam", &thread(4), Value::Null).await;
        case.sync().await;
        // Without a way to clean up, the old copy stays there, marked.
        let marked = |f: &str| {
            let all = case.server.folder(SAM, f).into_iter();
            all.filter(|m| !m.flags.contains(&"\\Deleted".to_owned()))
                .count()
        };
        assert_eq!(marked("INBOX"), 3);
        assert_eq!(case.subjects("Archive"), ["Subject 2"]);
        assert_eq!(case.subjects("Trash"), ["Subject 3"]);
        assert_eq!(case.subjects("Junk"), ["Subject 4"]);
        let trash = case.thread("Subject 3");
        // Taken back: the server follows.
        case.act("to_inbox", &trash.id, Value::Null).await;
        case.act("unread", &thread(0), Value::Null).await;
        case.sync().await;
        assert_eq!(marked("Trash"), 0);
        assert_eq!(marked("INBOX"), 4);
        assert!(case.thread("Subject 3").number("inbox").is_some());
    }
}

#[tokio::test]
async fn undo_reaches_the_server_too() {
    let case = Case::new(Abilities::default()).await;
    some(&case, 2);
    case.connect().await.unwrap();
    case.sync().await;
    let thread = case.thread("Subject 0").id;
    case.act("archive", &thread, Value::Null).await;
    let archived = case.rig.records("message");
    case.sync().await;
    assert_eq!(case.subjects("Archive"), ["Subject 0"]);
    // What an undo does: only the fields that the action changed go back.
    let message = case.message("Text 0");
    assert!(archived.iter().any(|m| m.id == message.id));
    let back = Record::new("message", &message.id).with("folders", json!(["inbox"]));
    case.rig.from_device(Change::Patch(back)).await.unwrap();
    case.rig.run("notice").await.unwrap();
    assert!(
        case.rig.wakes().contains_key("sync"),
        "somebody has to notice"
    );
    case.sync().await;
    assert_eq!(case.subjects("Archive"), Vec::<String>::new());
    assert!(case.thread("Subject 0").number("inbox").is_some());
    case.in_step();
}

#[tokio::test]
async fn both_at_once() {
    let case = Case::new(Abilities::default()).await;
    some(&case, 3);
    case.connect().await.unwrap();
    case.sync().await;
    // Read on the phone while it is starred and archived here.
    case.server.flag(SAM, "INBOX", 1, "\\Seen", true);
    let thread = case.thread("Subject 0").id;
    case.act("star", &thread, Value::Null).await;
    case.act("archive", &thread, Value::Null).await;
    // Thrown away on the phone while it is archived here.
    case.server.shift(SAM, "INBOX", 2, "Trash");
    case.act("archive", &case.thread("Subject 1").id, Value::Null)
        .await;
    // Removed for good there while it is starred here.
    case.server.remove(SAM, "INBOX", 3);
    case.act("star", &case.thread("Subject 2").id, Value::Null)
        .await;
    case.sync().await;
    case.sync().await;
    let first = case.message("Text 0");
    assert_eq!(first.texts("folders"), ["archive"]);
    assert!(!first.yes("unread") && first.yes("starred"));
    assert_eq!(case.rig.records("message").len(), 2);
    case.in_step();
}

#[tokio::test]
async fn a_server_that_numbers_everything_again() {
    let case = Case::new(Abilities::default()).await;
    some(&case, 8);
    case.connect().await.unwrap();
    case.sync().await;
    let thread = case.thread("Subject 1");
    case.act(
        "snooze",
        &thread.id,
        json!({ "until": case.rig.now() + 999_999 }),
    )
    .await;
    let before = case.rig.records("message");
    case.server.renumber(SAM, "INBOX");
    case.server.remove(SAM, "INBOX", 5);
    // It is moved here before we know the new numbers.
    case.act("archive", &case.thread("Subject 7").id, Value::Null)
        .await;
    case.sync().await;
    case.sync().await;
    let after = case.rig.records("message");
    assert_eq!(after.len(), 7);
    assert!(after.iter().all(|m| before.iter().any(|b| b.id == m.id)));
    // Nothing was fetched a second time, and what people decided is still there.
    assert!(after.iter().all(|m| !m.text("raw").is_empty()));
    assert!(case.thread("Subject 1").number("snoozed").is_some());
    assert_eq!(case.subjects("Archive"), ["Subject 7"]);
    assert_eq!(case.rig.notices(), []);
    let validity = case
        .rig
        .records("page")
        .iter()
        .map(|p| p.text("of").to_owned())
        .max();
    let old =
        case.rig.records("page").into_iter().filter(|p| {
            p.text("of").starts_with("inbox") && Some(p.text("of").to_owned()) != validity
        });
    assert_eq!(old.count(), 0, "old numbers are forgotten");
    case.in_step();
}

#[tokio::test]
async fn cut_off_at_every_point() {
    // However far each connection gets, nothing is lost or doubled, and it
    // always gets there in the end.
    let mut cut = 400;
    while cut < 14_000 {
        let case = Case::new(Abilities::default()).await;
        some(&case, 4);
        case.connect().await.unwrap();
        case.server.fault(|f| f.cut_after = Some(cut));
        let _ = case.rig.run("sync").await;
        case.rig.wait(30 * 60_000);
        case.sync().await;
        assert_eq!(case.rig.records("message").len(), 4, "cut after {cut}");
        case.act("archive", &case.thread("Subject 2").id, Value::Null)
            .await;
        case.act("star", &case.thread("Subject 1").id, Value::Null)
            .await;
        case.server.fault(|f| f.cut_after = Some(cut / 4));
        let _ = case.rig.run("sync").await;
        case.rig.wait(30 * 60_000);
        case.sync().await;
        assert_eq!(case.subjects("Archive"), ["Subject 2"], "cut after {cut}");
        case.in_step();
        cut += 700;
    }
}

#[tokio::test]
async fn cut_off_after_the_server_did_it() {
    for what in ["MOVE", "STORE", "COPY", "EXPUNGE"] {
        let case = Case::new(Abilities {
            moves: what != "COPY" && what != "EXPUNGE",
            ..Abilities::default()
        })
        .await;
        some(&case, 3);
        case.connect().await.unwrap();
        case.sync().await;
        let thread = case.thread("Subject 1").id;
        case.act("star", &thread, Value::Null).await;
        case.act("archive", &thread, Value::Null).await;
        case.server.fault(|f| f.cut_after_doing = Some(what));
        case.rig.run("sync").await.unwrap();
        case.rig.wait(30 * 60_000);
        case.sync().await;
        case.sync().await;
        assert_eq!(case.rig.records("message").len(), 3, "{what}");
        assert_eq!(case.subjects("INBOX"), ["Subject 0", "Subject 2"], "{what}");
        assert!(
            case.subjects("Archive").contains(&"Subject 1".to_owned()),
            "{what}"
        );
        assert_eq!(
            case.message("Text 1").texts("folders"),
            ["archive"],
            "{what}"
        );
        assert!(case.message("Text 1").yes("starred"), "{what}");
    }
}

#[tokio::test]
async fn a_server_that_lies() {
    let started = Instant::now();
    for lie in [
        Lie::MoreThanThere,
        Lie::Unasked,
        Lie::Nonsense,
        Lie::HugeMessage,
        Lie::Nesting,
        Lie::EndlessLine,
    ] {
        let case = Case::new(Abilities::default()).await;
        some(&case, 3);
        case.connect().await.unwrap();
        case.server.fault(|f| f.lie = Some(lie));
        for _ in 0..3 {
            // It may give up, and it may not fall over or go on forever.
            case.rig.run("sync").await.unwrap();
            case.rig.wait(30 * 60_000);
        }
        case.server.fault(|f| f.lie = None);
        case.sync().await;
        assert_eq!(case.rig.records("message").len(), 3, "{lie:?}");
        case.in_step();
    }
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[tokio::test]
async fn says_when_it_does_not_work() {
    let case = Case::new(Abilities::default()).await;
    let wrong = case.sign_in("wrong");
    let refused = case.rig.act(Level::Admin, "connect", None, wrong).await;
    let Err(Error::BadInput { field, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(field, "password");
    assert_eq!(case.rig.records("account"), []);
    case.connect().await.unwrap();
    case.sync().await;
    case.server.password(SAM, "changed");
    let tries = case.server.connections();
    case.rig.run("sync").await.unwrap();
    let account = &case.rig.records("account")[0];
    assert_eq!(account.text("state"), "refused");
    assert!(account.text("problem").contains("password"));
    assert_eq!(case.rig.notices().len(), 1);
    // It does not hammer on the door, and tells people once.
    let next = case.rig.wakes()["sync"];
    assert!(next >= case.rig.now() + 30 * 60_000);
    case.rig.run("sync").await.unwrap();
    case.rig.run("listen").await.unwrap();
    assert_eq!(case.rig.notices().len(), 1);
    assert_eq!(case.server.connections(), tries + 2);
    // Nor does anybody hear of it again because something else broke meanwhile.
    for closed in [true, false] {
        case.server.fault(|f| f.closed = closed);
        for _ in 0..6 {
            case.rig.run("sync").await.unwrap();
        }
    }
    assert_eq!(case.rig.notices().len(), 1);
    // Right again.
    let input = case.sign_in("changed");
    case.rig
        .act(Level::Admin, "connect", None, input)
        .await
        .unwrap();
    case.sync().await;
    assert_eq!(case.rig.records("account")[0].text("state"), "fine");
}

#[tokio::test]
async fn listens_as_soon_as_it_is_connected() {
    // The inbox was there first, and somebody connects it a little later.
    let case = Case::new(Abilities::default()).await;
    let (listened, ()) = tokio::join!(case.rig.run("listen"), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        case.connect().await.unwrap();
        assert_eq!(case.server.connections(), 1);
    });
    listened.unwrap();
    assert_eq!(case.server.connections(), 2, "nobody listens");
}

#[tokio::test]
async fn hears_of_new_mail_at_once() {
    for abilities in [Abilities::default(), Abilities::old()] {
        let case = Case::connected(abilities).await;
        case.rig.run("listen").await.unwrap();
        case.sync().await;
        let (listened, ()) = tokio::join!(case.rig.run("listen"), async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            case.comes(
                "INBOX",
                &mail("n@x", &format!("Dana <{DANA}>"), "News", "", "Hot"),
            );
        });
        listened.unwrap();
        assert!(case.rig.wakes().contains_key("sync"));
        case.sync().await;
        let told = (To::Everyone, "Dana: News".to_owned());
        assert_eq!(case.rig.notices(), [told]);
        // The whole message is here with the first look.
        assert_eq!(case.message("Hot").text("subject"), "News");
    }
}

#[tokio::test]
async fn a_message_that_is_listed_before_it_is_handed_over() {
    for abilities in all() {
        let case = Case::new(abilities).await;
        some(&case, 3);
        case.connect().await.unwrap();
        // One that was there before, and one that comes in later.
        case.server.fault(|f| f.withholds = [2].into());
        case.sync().await;
        assert_eq!(case.rig.records("message").len(), 2);
        let new = case.comes(
            "INBOX",
            &mail("n@x", &format!("Dana <{DANA}>"), "News", "", "Hot"),
        );
        case.server.fault(|f| f.withholds = [2, new].into());
        case.sync().await;
        case.comes("INBOX", &mail("o@x", DANA, "More", "", "Next"));
        case.sync().await;
        assert_eq!(case.message("Next").text("subject"), "More");
        assert_eq!(case.rig.records("message").len(), 3);
        // Nobody is told that everything is here, and it asks again soon.
        let account = &case.rig.records("account")[0];
        assert_eq!(account.text("state"), "fetching");
        assert!(case.rig.wakes()["sync"] <= case.rig.now() + 10_000);

        case.server.fault(|f| f.withholds.clear());
        let told = case.rig.notices().len();
        case.sync().await;
        assert_eq!(case.message("Hot").text("subject"), "News");
        assert_eq!(case.message("Text 1").text("subject"), "Subject 1");
        assert_eq!(case.rig.records("account")[0].text("state"), "fine");
        assert!(!case.rig.wakes().contains_key("sync"));
        // Only the new one is news.
        let news = case.rig.notices().split_off(told);
        assert_eq!(news, [(To::Everyone, "Dana: News".to_owned())]);
        case.in_step();
    }
}

#[tokio::test]
async fn a_message_that_is_never_handed_over() {
    for abilities in all() {
        let case = Case::connected(abilities).await;
        let bad = case.comes("INBOX", &mail("b@x", DANA, "Broken", "", "Never"));
        case.server.fault(|f| f.withholds = [bad].into());
        let mut pauses = Vec::new();
        for _ in 0..12 {
            case.rig.run("sync").await.unwrap();
            pauses.push(case.rig.wakes()["sync"] - case.rig.now());
        }
        // Soon at first, then less and less often, and never not at all.
        assert_eq!(pauses[..3], [5_000, 10_000, 20_000]);
        assert_eq!(pauses[11], 60 * 60_000);
        let account = &case.rig.records("account")[0];
        let why = account.text("problem");
        assert!(why.contains("does not hand over"), "{why}");
        // The rest of the mail goes on.
        case.comes("INBOX", &mail("g@x", DANA, "Good", "", "Fine"));
        case.sync().await;
        assert_eq!(case.message("Fine").text("subject"), "Good");
        // It is gone there, so it is owed no more.
        case.server.remove(SAM, "INBOX", bad);
        case.sync().await;
        let account = &case.rig.records("account")[0];
        assert_eq!(
            (account.text("state"), account.text("problem")),
            ("fine", "")
        );
        assert!(!case.rig.wakes().contains_key("sync"));
        case.in_step();
    }
}

#[tokio::test]
async fn a_server_that_is_gone_for_a_while() {
    let case = Case::connected(Abilities::default()).await;
    case.rig.run("listen").await.unwrap();
    case.sync().await;
    let account = || case.rig.records("account")[0].clone();
    let health = async || {
        let cx = case.rig.cx("sam", Level::Read);
        format!("{:?}", driver().health(&cx).await.unwrap())
    };
    assert_eq!(health().await, "Fine");
    // Whoever listens notices first, and the sync says it.
    case.server.fault(|f| f.closed = true);
    case.rig.run("listen").await.unwrap();
    assert!(case.rig.wakes()["sync"] <= case.rig.now());
    case.rig.run("sync").await.unwrap();
    assert!(health().await.contains("Working"), "{}", health().await);
    let why = account().text("problem").to_owned();
    assert!(why.contains("hung up"), "{why}");
    // Nobody is woken again and again, and it stays that way.
    let next = case.rig.wakes()["sync"];
    assert!(next > case.rig.now());
    for _ in 0..8 {
        assert!(case.rig.run("listen").await.is_err());
        case.rig.run("sync").await.unwrap();
    }
    assert_eq!(account().text("state"), "stuck");
    assert!(health().await.contains("Stuck"), "{}", health().await);
    assert_eq!(case.rig.notices(), []);
    // It is back, and whoever listens finds out.
    some(&case, 1);
    case.server.fault(|f| f.closed = false);
    case.rig.run("listen").await.unwrap();
    assert!(case.rig.wakes()["sync"] <= case.rig.now());
    case.sync().await;
    assert_eq!(case.message("Text 0").text("subject"), "Subject 0");
    assert_eq!(health().await, "Fine");
    case.in_step();
}

#[tokio::test]
async fn a_password_that_comes_a_moment_later() {
    let case = Case::new(Abilities::default()).await;
    some(&case, 1);
    case.connect().await.unwrap();
    case.rig.keep_secret("password", None);
    case.rig.run("sync").await.unwrap();
    assert_eq!(case.rig.records("account")[0].text("state"), "new");
    assert_eq!(case.rig.wakes()["sync"], case.rig.now() + 1000);
    case.rig.keep_secret("password", Some("one"));
    case.sync().await;
    assert_eq!(case.rig.records("account")[0].text("state"), "fine");
    assert_eq!(case.rig.notices(), []);
    // One that never comes is something to say.
    case.rig.keep_secret("password", None);
    for _ in 0..10 {
        case.rig.run("sync").await.unwrap();
    }
    assert_eq!(case.rig.records("account")[0].text("state"), "refused");
    assert_eq!(case.rig.notices().len(), 1);
}

#[tokio::test]
async fn folders_and_labels_on_both_sides() {
    let case = Case::new(Abilities::default()).await;
    some(&case, 3);
    case.server.add_folder(SAM, "Entw&APw-rfe/2026");
    // Against the rules, and seen in the wild.
    case.server.add_folder(SAM, "Büro");
    case.connect().await.unwrap();
    case.sync().await;
    let names = |case: &Case| {
        let all = case.rig.records("folder").into_iter();
        let mut all: Vec<_> = all.map(|f| f.text("name").to_owned()).collect();
        all.sort();
        all
    };
    let usual = [
        "Archive",
        "Büro",
        "Drafts",
        "Entwürfe/2026",
        "INBOX",
        "Junk",
        "Sent",
        "Trash",
    ];
    assert_eq!(names(&case), usual);

    let made = case.act("add_folder", "", json!({ "name": "Größe" })).await;
    let folder = made["id"].as_str().unwrap().to_owned();
    case.act(
        "move",
        &case.thread("Subject 0").id,
        json!({ "folder": folder }),
    )
    .await;
    let made = case
        .act(
            "add_folder",
            "",
            json!({ "name": "Big trip", "label": true }),
        )
        .await;
    let label = made["id"].as_str().unwrap().to_owned();
    case.act(
        "label",
        &case.thread("Subject 1").id,
        json!({ "add": [label] }),
    )
    .await;
    case.sync().await;
    assert_eq!(case.subjects("Gr&APYA3w-e"), ["Subject 0"]);
    let flags = &case.server.folder(SAM, "INBOX")[0].flags;
    assert_eq!(*flags, ["Big_trip"]);
    // A label that another program made up.
    case.server.flag(SAM, "INBOX", 3, "Urgent", true);
    case.sync().await;
    let urgent = case
        .rig
        .records("folder")
        .into_iter()
        .find(|f| f.text("name") == "Urgent");
    let urgent = urgent.unwrap();
    assert!(urgent.yes("label"));
    assert_eq!(case.message("Text 2").texts("labels"), [urgent.id.as_str()]);

    case.act("rename_folder", &folder, json!({ "name": "Size" }))
        .await;
    case.sync().await;
    assert_eq!(case.subjects("Size"), ["Subject 0"]);
    let full = case
        .rig
        .act(Level::Write, "remove_folder", Some(&folder), Value::Null)
        .await;
    assert!(matches!(full, Err(Error::BadInput { .. })), "{full:?}");
    case.act("to_inbox", &case.thread("Subject 0").id, Value::Null)
        .await;
    case.act("remove_folder", &folder, Value::Null).await;
    case.sync().await;
    assert!(!case.server.folders(SAM).contains(&"Size".to_owned()));
    assert_eq!(case.rig.records("message").len(), 3);
    case.in_step();
}

#[tokio::test]
async fn gmail_works_with_labels() {
    let case = Case::new(Abilities::gmail()).await;
    case.server.add_folder(SAM, "Big trip");
    some(&case, 4);
    let trip = mail("t@x", DANA, "Tickets", "", "Trip");
    case.server
        .put(SAM, "Big trip", 1_700_000_000, &["\\Seen"], trip);
    case.connect().await.unwrap();
    case.sync().await;
    assert_eq!(case.rig.records("message").len(), 5);
    let trip = case.message("Trip");
    assert_eq!(trip.texts("folders"), ["archive"]);
    assert_eq!(trip.texts("labels").len(), 1);
    assert_eq!(case.message("Text 0").texts("folders"), ["inbox"]);

    let label = trip.texts("labels")[0].to_owned();
    case.act("archive", &case.thread("Subject 0").id, Value::Null)
        .await;
    case.act(
        "label",
        &case.thread("Subject 1").id,
        json!({ "add": [label] }),
    )
    .await;
    case.act("trash", &case.thread("Subject 2").id, Value::Null)
        .await;
    case.act("star", &case.thread("Subject 3").id, Value::Null)
        .await;
    case.sync().await;
    let there = |subject: &str| {
        let all = case.server.folder(SAM, "[Gmail]/All Mail").into_iter();
        let mut all = all.filter(|m| m.text.contains(&format!("Subject: {subject}\r\n")));
        all.next().unwrap()
    };
    assert_eq!(there("Subject 0").labels, Vec::<String>::new());
    assert_eq!(there("Subject 1").labels, ["Big trip", "\\Inbox"]);
    assert_eq!(there("Subject 3").flags, ["\\Flagged"]);
    assert_eq!(case.subjects("[Gmail]/Trash"), ["Subject 2"]);
    case.act("to_inbox", &case.thread("Subject 2").id, Value::Null)
        .await;
    case.act("to_inbox", &case.thread("Subject 0").id, Value::Null)
        .await;
    case.sync().await;
    case.sync().await;
    assert_eq!(there("Subject 0").labels, ["\\Inbox"]);
    assert_eq!(case.rig.records("message").len(), 5);
    assert_eq!(case.message("Text 2").texts("folders"), ["inbox"]);
}

#[tokio::test]
async fn a_folder_goes_only_when_it_is_empty() {
    let case = Case::new(Abilities::default()).await;
    case.server.add_folder(SAM, "Work");
    case.comes("Work", &mail("1@x", DANA, "One", "", "First"));
    case.connect().await.unwrap();
    case.sync().await;
    let all = case.rig.records("folder").into_iter();
    let work = all
        .into_iter()
        .find(|f| f.text("name") == "Work")
        .unwrap()
        .id;
    // Out of it, and then away with it, before the server hears of either. And
    // somebody else puts something in it at the same time.
    case.act("to_inbox", &case.thread("One").id, Value::Null)
        .await;
    case.act("remove_folder", &work, Value::Null).await;
    case.comes("Work", &mail("2@x", DANA, "Two", "", "Second"));
    case.sync().await;
    assert_eq!(case.rig.records("message").len(), 2);
    assert_eq!(case.subjects("Work"), ["Two"]);
    assert!(
        case.rig.records("folder").iter().any(|f| f.id == work),
        "it came back"
    );
    case.act("trash", &case.thread("Two").id, Value::Null).await;
    case.act("remove_folder", &work, Value::Null).await;
    case.sync().await;
    assert!(!case.server.folders(SAM).contains(&"Work".to_owned()));
    assert_eq!(case.rig.records("message").len(), 2);
    case.in_step();
}
