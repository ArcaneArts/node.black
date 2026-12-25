//! Nothing is ever sent twice, and nobody is left guessing.

use crate::{Case, DANA, SAM, mail};
use nbk_driver::*;
use nbk_mail_testserver::Abilities;

const SECOND: i64 = 1000;

async fn write(case: &Case, more: Value) -> String {
    let mut letter = json!({ "to": [format!("Dana <{DANA}>")], "subject": "Hi", "text": "Hello" });
    let all = letter.as_object_mut().unwrap();
    all.extend(more.as_object().cloned().unwrap_or_default());
    let done = case.act("send", "", letter).await;
    done["id"].as_str().unwrap().to_owned()
}

fn state(case: &Case) -> Vec<String> {
    let all = case.rig.records("outgoing").into_iter();
    all.map(|o| o.text("state").to_owned()).collect()
}

/// Lets the outbox run for a while, without the sync.
async fn pass(case: &Case, time: i64) {
    let until = case.rig.now() + time;
    while case.rig.now() < until {
        case.rig.run("send").await.unwrap();
        case.rig.wait(10 * SECOND);
    }
}

#[tokio::test]
async fn goes_out_once_and_ends_up_among_the_sent() {
    for abilities in [Abilities::default(), Abilities::old()] {
        let case = Case::connected(abilities).await;
        write(&case, json!({ "bcc": ["lee@example.test"] })).await;
        // There is time to think again.
        case.rig.run("send").await.unwrap();
        assert_eq!(case.server.received().len(), 0);
        case.server.add("lee@example.test", "three");
        pass(&case, 60 * SECOND).await;
        let sent = case.server.received();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, [DANA, "lee@example.test"]);
        assert!(!sent[0].text.contains("lee@"), "the others may not know");
        assert_eq!(case.rig.records("outgoing"), []);
        case.sync().await;
        case.rig.wait(60 * SECOND);
        case.sync().await;
        assert_eq!(case.subjects("Sent"), ["Hi"]);
        assert!(
            case.server.folder(SAM, "Sent")[0]
                .text
                .contains("Bcc: lee@")
        );
        let message = case.message("Hello");
        assert!(message.yes("mine") && !message.yes("upload") && !message.yes("unread"));
        assert_eq!(case.rig.records("message").len(), 1);
        assert_eq!(case.rig.records("person").len(), 2);
        case.in_step();
    }
}

/// An address that a domain here gave, and took away again, does not go out through
/// the account beside it.
#[tokio::test]
async fn an_account_does_not_send_for_a_domain_of_ours() {
    let case = Case::connected(Abilities::default()).await;
    let domain = json!({ "name": "own.test", "post": { "host": "mail.own.test" } });
    let rig = &case.rig;
    rig.elsewhere("domains", "dom", "domain", domain).unwrap();
    let address = json!({ "address": "hi@own.test", "to": "node:node1" });
    rig.elsewhere("addresses", "dom", "hi", address).unwrap();
    rig.run("own").await.unwrap();
    assert_eq!(rig.records("identity").len(), 2);
    let first = rig.records("identity").into_iter().find(|i| i.yes("first"));
    assert_eq!(first.unwrap().text("address"), SAM, "it stays the first");
    let letter = json!({ "from": "hi@own.test", "to": [DANA], "text": "x" });
    let send = async || rig.act(Level::Write, "send", None, letter.clone()).await;
    assert!(send().await.is_ok());
    rig.undo();
    rig.nothing_elsewhere();
    let no = send().await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
}

#[tokio::test]
async fn a_server_that_files_what_it_sends() {
    let abilities = Abilities {
        files_sent: true,
        ..Abilities::default()
    };
    let case = Case::connected(abilities).await;
    write(&case, json!({})).await;
    pass(&case, 60 * SECOND).await;
    case.sync().await;
    case.rig.wait(60 * SECOND);
    case.sync().await;
    assert_eq!(case.subjects("Sent"), ["Hi"], "one copy and not two");
    assert_eq!(case.rig.records("message").len(), 1);
}

#[tokio::test]
async fn can_be_stopped_until_it_goes() {
    let case = Case::connected(Abilities::default()).await;
    let id = write(&case, json!({})).await;
    case.rig.undo();
    pass(&case, 60 * SECOND).await;
    assert_eq!(case.server.received().len(), 0, "undone");
    assert!(!id.is_empty());

    let id = write(&case, json!({})).await;
    case.act("stop", &id, Value::Null).await;
    pass(&case, 60 * SECOND).await;
    assert_eq!(
        (case.server.received().len(), state(&case)),
        (0, vec!["stopped".into()])
    );
    let draft = case.act("edit", &id, Value::Null).await;
    let draft = draft["id"].as_str().unwrap();
    assert_eq!(case.rig.records("draft")[0].text("text"), "Hello");
    case.act("send_draft", draft, Value::Null).await;
    pass(&case, 60 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
    assert_eq!(case.rig.records("draft"), []);
}

#[tokio::test]
async fn later_means_later() {
    let case = Case::connected(Abilities::default()).await;
    let at = case.rig.now() + 3_600 * SECOND;
    case.rig.run("send").await.unwrap();
    write(&case, json!({ "at": at })).await;
    assert_eq!(case.rig.wakes()["send"], at);
    pass(&case, 3_500 * SECOND).await;
    assert_eq!(case.server.received().len(), 0);
    pass(&case, 200 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
}

/// An automation answers a letter, and at the other end a machine answers that. It
/// must not go on without anybody.
#[tokio::test]
async fn what_nobody_wrote_waits_until_somebody_sends_it() {
    let case = Case::connected(Abilities::default()).await;
    let cx = case.rig.cx_for(Caller {
        user: Some("sam".into()),
        through: Some("Mail to bugs".into()),
        ai: true,
        by_itself: true,
        level: Level::Write,
        ..Caller::nobody()
    });
    let act = async |action: &str, on: Option<Record>, input: Value| {
        let call = Call {
            action: action.into(),
            on,
            input: input.as_object().cloned().unwrap_or_default(),
            ..Call::default()
        };
        let done = crate::driver().act(&cx, &call).await?;
        case.rig.save_for_test(&cx, done).await
    };
    let letter = json!({ "to": [DANA], "subject": "Hi", "text": "x" });
    act("send", None, letter).await.unwrap();
    pass(&case, 3 * 24 * 3600 * SECOND).await;
    assert_eq!(case.server.received().len(), 0);
    let told = "Mail to bugs wrote Hi to dana. It waits until somebody sends it";
    assert_eq!(case.rig.notices(), [(To::Everyone, told.to_owned())]);
    let out = case.rig.records("outgoing").remove(0);
    assert!(act("retry", Some(out.clone()), Value::Null).await.is_err());
    case.act("retry", &out.id, Value::Null).await;
    pass(&case, 60 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
}

#[tokio::test]
async fn mail_from_an_ai_waits() {
    let case = Case::connected(Abilities::default()).await;
    let cx = |through: Option<&str>| {
        case.rig.cx_for(Caller {
            user: Some("sam".into()),
            name: "Sam".into(),
            through: through.map(str::to_owned),
            ai: true,
            level: Level::Write,
            ..Caller::nobody()
        })
    };
    let send = async |cx: &Cx, action: &str, on: Option<Record>, input: Value| {
        let call = Call {
            action: action.into(),
            on,
            input: input.as_object().cloned().unwrap_or_default(),
            ..Call::default()
        };
        let mail = crate::driver();
        let done = mail.act(cx, &call).await.unwrap();
        case.rig.save_for_test(cx, done).await.unwrap();
    };
    let cx = cx(Some("Claude"));
    // It asks to be faster, and is not.
    let now = case.rig.now();
    send(&cx, "choose", None, json!({ "undo": 0 })).await;
    send(
        &cx,
        "send",
        None,
        json!({ "to": [DANA], "subject": "Hi", "text": "x", "at": now }),
    )
    .await;
    let out = case.rig.records("outgoing").remove(0);
    assert!(out.yes("ai") && out.text("through") == "Claude");
    assert_eq!(out.number("at"), Some(now + 60 * SECOND));
    let told = "Claude sends Hi to dana in a minute, unless you stop it";
    assert_eq!(case.rig.notices(), [(To::Everyone, told.to_owned())]);
    pass(&case, 50 * SECOND).await;
    assert_eq!(case.server.received().len(), 0);
    case.act("stop", &out.id, Value::Null).await;
    // Stopping and starting again is not a way around it either.
    let stopped = case.rig.records("outgoing").remove(0);
    let cx = case.rig.cx_for(Caller {
        ai: true,
        ..case.rig.cx("sam", Level::Write).caller
    });
    send(&cx, "retry", Some(stopped), Value::Null).await;
    pass(&case, 50 * SECOND).await;
    assert_eq!(case.server.received().len(), 0);
    pass(&case, 60 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
    // One that waits for hours does not go out in a minute.
    let at = case.rig.now() + 5 * 3600 * SECOND;
    let input = json!({ "to": [DANA], "subject": "Tomorrow", "text": "x", "at": at });
    send(&cx, "send", None, input).await;
    let told = case.rig.notices().pop().unwrap().1;
    assert!(
        told.ends_with("sends Tomorrow to dana later, unless you stop it"),
        "{told}"
    );
}

#[tokio::test]
async fn refused_for_good() {
    let case = Case::connected(Abilities::default()).await;
    write(&case, json!({ "to": [DANA, "nobody@example.test"] })).await;
    pass(&case, 600 * SECOND).await;
    // Not half of them: the person can put it right and send it once.
    assert_eq!(case.server.received().len(), 0);
    assert_eq!(state(&case), ["failed"]);
    let out = &case.rig.records("outgoing")[0];
    assert!(out.text("problem").contains("nobody@example.test"));
    let told = case.rig.notices();
    assert_eq!(told.len(), 1);
    assert!(
        told[0].1.starts_with("Hi did not go out: nobody@"),
        "{told:?}"
    );
}

#[tokio::test]
async fn refused_for_now() {
    let case = Case::connected(Abilities::default()).await;
    case.server
        .fault(|f| f.refuse_message = Some("451 4.7.1 try again later"));
    write(&case, json!({})).await;
    pass(&case, 120 * SECOND).await;
    assert_eq!(
        (state(&case), case.rig.notices().len()),
        (vec!["waiting".into()], 0)
    );
    case.server.fault(|f| f.refuse_message = None);
    pass(&case, 600 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
    // Every try had the same ID, so that nobody could get two.
    assert_eq!(case.rig.records("outgoing"), []);
}

#[tokio::test]
async fn a_server_that_is_not_there() {
    let case = Case::connected(Abilities::default()).await;
    case.server.password(SAM, "other");
    write(&case, json!({})).await;
    pass(&case, 300 * SECOND).await;
    assert_eq!(state(&case), ["waiting"]);
    case.server.password(SAM, "one");
    pass(&case, 900 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
}

#[tokio::test]
async fn cut_off_in_the_middle_of_a_message() {
    let case = Case::connected(Abilities::default()).await;
    case.server.fault(|f| f.hang_up_in_message = true);
    write(&case, json!({ "text": "long ".repeat(50_000) })).await;
    pass(&case, 600 * SECOND).await;
    let count = case.server.received().len();
    // The end never got there, so it is safe to try again. If it is not clear
    // that it did not, it may only be in doubt.
    match state(&case).first().map(String::as_str) {
        None => assert_eq!(count, 1),
        Some("unknown") => assert_eq!(count, 0),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn taken_without_a_word() {
    // The server has it and hung up before it could say so.
    let case = Case::connected(Abilities::default()).await;
    case.server.fault(|f| f.take_and_hang_up = true);
    let id = write(&case, json!({})).await;
    pass(&case, 3_600 * SECOND).await;
    assert_eq!(case.server.received().len(), 1, "never a second time");
    assert_eq!(state(&case), ["unknown"]);
    let told = "It is not known whether Hi went out".to_owned();
    assert_eq!(case.rig.notices(), [(To::User("sam".into()), told)]);
    // Dana says that it arrived.
    case.act("it_arrived", &id, Value::Null).await;
    case.sync().await;
    case.rig.wait(60 * SECOND);
    case.sync().await;
    assert_eq!(case.subjects("Sent"), ["Hi"]);
    assert_eq!((case.server.received().len(), state(&case).len()), (1, 0));
}

#[tokio::test]
async fn taken_without_a_word_but_filed() {
    // Here the copy among the sent ones proves that it went out.
    let abilities = Abilities {
        files_sent: true,
        ..Abilities::default()
    };
    let case = Case::connected(abilities).await;
    case.server.fault(|f| f.take_and_hang_up = true);
    write(&case, json!({})).await;
    pass(&case, 600 * SECOND).await;
    assert_eq!(case.server.received().len(), 1);
    assert_eq!((state(&case).len(), case.rig.notices().len()), (0, 0));
}

#[tokio::test]
async fn a_crash_right_after_it_went() {
    let case = Case::connected(Abilities::default()).await;
    let id = write(&case, json!({})).await;
    let sent = Outcome::default().patch(Record::new("outgoing", &id).with("state", "sent"));
    let cx = case.rig.cx_for(Caller::nobody());
    case.rig.save_for_test(&cx, sent).await.unwrap();
    pass(&case, 600 * SECOND).await;
    assert_eq!((case.server.received().len(), state(&case).len()), (0, 0));
    assert!(case.message("Hello").texts("folders").contains(&"sent"));
    assert_eq!(case.rig.notices(), []);
}

#[tokio::test]
async fn a_crash_at_any_moment() {
    // A run that was cut off leaves "sending" behind, and that is all the next
    // one knows. Whatever really happened, it must not send again by itself.
    for really_went in [false, true] {
        for filed in [false, true] {
            let case = Case::connected(Abilities::default()).await;
            let id = write(&case, json!({})).await;
            let sending = Record::new("outgoing", &id).with("state", "sending");
            let cx = case.rig.cx_for(Caller::nobody());
            let crashed = Outcome::default().patch(sending);
            case.rig.save_for_test(&cx, crashed).await.unwrap();
            if really_went && filed {
                let mid = case.rig.records("outgoing")[0].text("mid").to_owned();
                let copy = mail(&mid, SAM, "Hi", "", "Hello");
                case.server
                    .put(SAM, "Sent", 1_798_000_000, &["\\Seen"], copy);
            }
            pass(&case, 3_600 * SECOND).await;
            assert_eq!(case.server.received().len(), 0);
            let expected: &[&str] = if really_went && filed {
                &[]
            } else {
                &["unknown"]
            };
            assert_eq!(state(&case), expected);
            if expected.is_empty() {
                continue;
            }
            // Now a person decides.
            case.act("retry", &id, Value::Null).await;
            pass(&case, 60 * SECOND).await;
            assert_eq!(case.server.received().len(), 1);
        }
    }
}
