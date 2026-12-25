//! Conversations, rules, putting off, and working on one inbox together.

use crate::{Case, DANA, SAM, mail};
use nbk_driver::*;
use nbk_mail_testserver::Abilities;

#[tokio::test]
async fn answers_find_their_conversation_in_any_order() {
    let all = [
        mail("1@x", DANA, "Plans", "", "First"),
        mail("2@x", SAM, "Re: Plans", "1@x", "Second"),
        mail("3@x", DANA, "RE: Plans", "2@x", "Third"),
        mail("4@x", DANA, "AW: [team] Plans", "3@x", "Fourth"),
        mail("5@x", DANA, "Something else", "4@x", "Fifth"),
    ];
    // Every order of the first four.
    let mut orders = vec![vec![]];
    for n in 0..4 {
        orders = orders
            .into_iter()
            .flat_map(|o: Vec<usize>| {
                (0..=o.len()).map(move |at| {
                    let mut o = o.clone();
                    o.insert(at, n);
                    o
                })
            })
            .collect();
    }
    assert_eq!(orders.len(), 24);
    for order in orders {
        let case = Case::connected(Abilities::default()).await;
        for n in order.iter().chain(&[4]) {
            case.server.put(
                SAM,
                "INBOX",
                1_798_000_000 + *n as i64,
                &[],
                all[*n].as_str(),
            );
            case.sync().await;
        }
        let threads = case.rig.records("thread");
        assert_eq!(threads.len(), 2, "{order:?}: {threads:#?}");
        let plans = case.thread("Plans");
        assert_eq!(plans.number("count"), Some(4), "{order:?}");
        assert_eq!(plans.text("start"), "Fourth", "{order:?}");
        assert_eq!(plans.texts("who"), ["dana", "me"], "{order:?}");
    }
}

#[tokio::test]
async fn joining_two_keeps_what_was_decided() {
    let case = Case::connected(Abilities::default()).await;
    // Without the middle one these have nothing to do with each other.
    case.comes("INBOX", &mail("1@x", DANA, "Plans", "", "First"));
    case.comes("INBOX", &mail("3@x", DANA, "Re: Plans", "2@x", "Third"));
    case.sync().await;
    assert_eq!(case.rig.records("thread").len(), 2);
    let third = case.message("Third").text("thread").to_owned();
    case.act("assign", &third, json!({ "who": "lee" })).await;
    case.comes("INBOX", &mail("2@x", DANA, "Re: Plans", "1@x", "Second"));
    case.sync().await;
    let one = case.thread("Plans");
    assert_eq!(
        (one.number("count"), one.text("assigned")),
        (Some(3), "lee")
    );
}

#[tokio::test]
async fn comes_back_when_asked_or_answered() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Plans", "", "First"));
    case.comes("INBOX", &mail("2@x", DANA, "Lunch", "", "Hungry"));
    case.sync().await;
    let until = case.rig.now() + 3_600_000;
    let ids = [case.thread("Plans").id, case.thread("Lunch").id];
    case.act(
        "snooze",
        &ids[0],
        json!({ "until": until, "also": [ids[1]] }),
    )
    .await;
    for id in &ids {
        let thread = case
            .rig
            .records("thread")
            .into_iter()
            .find(|t| t.id == *id)
            .unwrap();
        assert_eq!(
            (thread.number("inbox"), thread.number("snoozed")),
            (None, Some(until))
        );
    }
    // An answer brings it back before that.
    case.comes("INBOX", &mail("3@x", DANA, "Re: Lunch", "2@x", "Now?"));
    case.sync().await;
    assert!(case.thread("Lunch").number("inbox").is_some());
    assert!(case.thread("Plans").number("inbox").is_none());
    case.rig.wait(3_600_000);
    case.rig.run("return").await.unwrap();
    let back = case.thread("Plans");
    assert_eq!(
        (back.number("inbox"), back.number("snoozed")),
        (Some(until), None)
    );
    let told = (To::User("sam".into()), "Plans is back".to_owned());
    assert_eq!(case.rig.notices().last(), Some(&told));
    let past = json!({ "until": 5 });
    let refused = case
        .rig
        .act(Level::Write, "snooze", Some(&ids[0]), past)
        .await;
    assert_eq!(refused, Err(Error::bad_input("until", "is in the past")));
}

#[tokio::test]
async fn rules_sort_new_mail() {
    let case = Case::connected(Abilities::default()).await;
    let folder = case.act("add_folder", "", json!({ "name": "Bills" })).await;
    let label = case
        .act("add_folder", "", json!({ "name": "Pay", "label": true }))
        .await;
    let rule = json!({
        "name": "Bills", "if_from": "shop, bank", "if_words": "invoice",
        "folder": folder["id"], "labels": [label["id"]], "star": true, "assign": "lee",
        "forward": DANA,
    });
    case.act("save_rule", "", rule).await;
    let nothing = json!({ "name": "All", "trash": true });
    let refused = case.rig.act(Level::Write, "save_rule", None, nothing).await;
    assert!(
        matches!(refused, Err(Error::BadInput { .. })),
        "a rule for everything"
    );
    case.sync().await;
    let shop = "The Shop <orders@shop.test>";
    case.comes(
        "INBOX",
        &mail("1@x", shop, "Order", "", "Here is your invoice."),
    );
    case.comes(
        "INBOX",
        &mail("2@x", shop, "Sale", "", "Everything must go"),
    );
    case.sync().await;
    assert_eq!(case.subjects("Bills"), ["Order"]);
    let there = &case.server.folder(SAM, "Bills")[0];
    assert_eq!(there.flags, ["Pay", "\\Flagged"]);
    assert_eq!(case.thread("Order").text("assigned"), "lee");
    assert!(case.thread("Sale").number("inbox").is_some());
    // It is passed on once, however often the server is asked.
    case.sync().await;
    assert_eq!(case.rig.records("outgoing").len(), 1);
    case.rig.wait(1000);
    case.rig.run("send").await.unwrap();
    let sent = case.server.received();
    assert_eq!((sent.len(), sent[0].to[0].as_str()), (1, DANA));
    assert!(sent[0].text.contains("Auto-Submitted: auto-forwarded"));
    // What a rule sent is not passed on again.
    let circle = sent[0].text.replace("Fwd: Order", "Order invoice");
    let circle = circle.replace(&format!("From: Sam <{SAM}>"), &format!("From: {shop}"));
    case.comes("INBOX", &circle);
    case.sync().await;
    assert_eq!(case.rig.records("outgoing").len(), 0);
}

#[tokio::test]
async fn muted_and_blocked() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Party", "", "Who comes?"));
    case.sync().await;
    case.act("mute", &case.thread("Party").id, Value::Null)
        .await;
    let told = case.rig.notices().len();
    case.comes("INBOX", &mail("2@x", DANA, "Re: Party", "1@x", "Me!"));
    case.act(
        "sender",
        "",
        json!({ "email": "eve@example.test", "blocked": true }),
    )
    .await;
    case.comes(
        "INBOX",
        &mail("3@x", "Eve <eve@example.test>", "Win", "", "Money"),
    );
    case.sync().await;
    assert_eq!(case.subjects("Archive"), ["Party", "Re: Party"]);
    assert_eq!(case.subjects("Junk"), ["Win"]);
    assert_eq!(case.rig.notices().len(), told);
}

#[tokio::test]
async fn who_hears_about_new_mail() {
    let case = Case::connected(Abilities::default()).await;
    for user in ["lee", "kim", "max"] {
        case.rig.give(user, Some(Level::Write));
    }
    let choose = async |user: &str, tell: &str| {
        let input = json!({ "tell": tell });
        let done = case.rig.act_as(user, Level::Read, "choose", None, input);
        done.await.unwrap();
    };
    choose("kim", "none").await;
    choose("max", "all").await;
    let dana = format!("Dana <{DANA}>");
    case.comes("INBOX", &mail("1@x", &dana, "Hello", "", "Hi"));
    let news = mail("2@x", &dana, "Sale", "", "Buy").replace("From:", "List-Id: <x>\r\nFrom:");
    case.comes("INBOX", &news);
    case.sync().await;
    assert_eq!(case.rig.told("lee"), ["Dana: Hello"]);
    assert_eq!(case.rig.told("kim"), Vec::<String>::new());
    assert_eq!(case.rig.told("max"), ["Dana: Hello", "Dana: Sale"]);
    // Somebody looks after it, so the others are left alone.
    case.act("assign", &case.thread("Hello").id, json!({ "who": "lee" }))
        .await;
    case.comes("INBOX", &mail("3@x", &dana, "Re: Hello", "1@x", "Hi?"));
    case.sync().await;
    let lee = ["Dana: Hello", "Hello is yours to answer", "Dana: Re: Hello"];
    assert_eq!(case.rig.told("lee"), lee);
    assert_eq!(case.rig.told("max").len(), 2);
}

#[tokio::test]
async fn at_a_glance() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Question", "", "When?"));
    let news = mail("2@x", DANA, "Sale", "", "Buy").replace("From:", "List-Id: <x>\r\nFrom:");
    case.comes("INBOX", &news);
    case.sync().await;
    assert!(case.thread("Question").number("waiting").is_some());
    assert!(case.thread("Sale").number("waiting").is_none());
    let mail = crate::driver();
    let stats = mail.stats(&case.rig.cx("sam", Level::Read)).await.unwrap();
    let stats: Vec<_> = stats.iter().map(|s| (s.id.as_str(), s.count)).collect();
    assert_eq!(stats, [("unread", 2), ("waiting", 1), ("outgoing", 0)]);
    // Answered, so nobody waits any more.
    let answer = case
        .act(
            "answer",
            &case.message("When?").id,
            json!({ "how": "reply" }),
        )
        .await;
    case.act("send_draft", answer["id"].as_str().unwrap(), Value::Null)
        .await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let thread = case.thread("Question");
    assert!(thread.number("waiting").is_none() && thread.yes("answered"));
    case.sync().await;
    let flags = &case.server.folder(SAM, "INBOX")[0].flags;
    assert!(flags.contains(&"\\Answered".to_owned()), "{flags:?}");
}

#[tokio::test]
async fn finds_mail() {
    let case = Case::connected(Abilities::default()).await;
    case.comes(
        "INBOX",
        &mail(
            "1@x",
            &format!("Dana Lee <{DANA}>"),
            "Big plans",
            "",
            "Shall we?",
        ),
    );
    case.comes("INBOX", crate::contract::WITH_FILES);
    case.comes(
        "Archive",
        &mail("3@x", "Kim <kim@example.test>", "Old plans", "", "Maybe"),
    );
    case.sync().await;
    case.act("star", &case.thread("Old plans").id, Value::Null)
        .await;
    let find = async |text: &str| {
        let done = case
            .rig
            .act(Level::Read, "find", None, json!({ "text": text }))
            .await;
        let done = done.unwrap();
        let ids: Vec<_> = done["found"].as_array().unwrap().iter().collect();
        let all = case.rig.records("message");
        let subject = |f: &&Value| {
            let found = all.iter().find(|m| m.id == f["message"]);
            found.unwrap().text("subject").to_owned()
        };
        let mut out: Vec<_> = ids.iter().map(subject).collect();
        out.sort();
        out
    };
    assert_eq!(find("plans").await, ["Big plans", "Old plans"]);
    assert_eq!(find("from:dana").await, ["Big plans", "Résumé"]);
    assert_eq!(find("from:dana -has:file").await, ["Big plans"]);
    assert_eq!(find("in:archive").await, ["Old plans"]);
    assert_eq!(find("is:starred plans").await, ["Old plans"]);
    assert_eq!(find("\"big plans\" is:unread").await, ["Big plans"]);
    assert_eq!(
        find("subject:plans before:2020-01-01").await,
        Vec::<String>::new()
    );
    for bad in ["in:nowhere", "after:tuesday"] {
        let done = case
            .rig
            .act(Level::Read, "find", None, json!({ "text": bad }))
            .await;
        assert!(matches!(done, Err(Error::BadInput { .. })), "{bad}");
    }
}
