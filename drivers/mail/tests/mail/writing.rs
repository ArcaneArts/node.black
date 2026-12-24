//! Answering, files, invitations, and looking at a message.

use crate::contract::WITH_FILES;
use crate::{Case, DANA, SAM, mail};
use nbk_driver::*;
use nbk_mail_testserver::Abilities;
use tokio::io::AsyncReadExt;

async fn read(case: &Case, path: &str) -> Result<Vec<u8>> {
    let cx = case.rig.cx("sam", Level::Read);
    let mut body = crate::driver().read(&cx, path).await?;
    let mut out = Vec::new();
    body.from.read_to_end(&mut out).await.unwrap();
    Ok(out)
}

#[tokio::test]
async fn an_answer_goes_to_the_right_people() {
    let case = Case::connected(Abilities::default()).await;
    let text = mail("1@x", "Dana <dana@example.test>", "Plans", "", "Shall we?");
    let text = text.replace(
        "To: sam@example.test",
        "To: Sam <sam@example.test>, Kim <kim@example.test>\r\nCc: lee@example.test, SAM@example.test",
    );
    case.comes("INBOX", &text);
    let listed = mail("2@x", "Dana <dana@example.test>", "Re: List", "", "Hey");
    let listed = listed.replace("From:", "Reply-To: list@example.test\r\nFrom:");
    case.comes("INBOX", &listed);
    case.sync().await;
    let start = async |message: &str, how: &str| {
        let on = case.message(message).id;
        case.act("answer", &on, json!({ "how": how })).await["draft"].clone()
    };
    let one = start("Shall we?", "reply").await;
    assert_eq!(one["to"], json!(["Dana <dana@example.test>"]));
    assert_eq!(
        (&one["cc"], &one["subject"]),
        (&Value::Null, &json!("Re: Plans"))
    );
    assert_eq!(one["from"], SAM);
    let all = start("Shall we?", "all").await;
    assert_eq!(
        all["cc"],
        json!(["Kim <kim@example.test>", "lee@example.test"])
    );
    let pass = start("Shall we?", "forward").await;
    assert_eq!(
        (&pass["to"], &pass["subject"]),
        (&Value::Null, &json!("Fwd: Plans"))
    );
    let list = start("Hey", "reply").await;
    assert_eq!(list["to"], json!(["list@example.test"]));
    assert_eq!(list["subject"], "Re: List");
    // The address has a signature, until you have your own.
    let identity = case.rig.records("identity")[0].id.clone();
    let input = json!({ "id": identity, "address": SAM, "signature": "Sam\nExample Inc." });
    let done = case
        .rig
        .act(Level::Admin, "save_identity", None, input)
        .await;
    done.unwrap();
    let one = start("Shall we?", "reply").await;
    assert_eq!(one["text"], "\n\nSam\nExample Inc.");
    case.act("choose", "", json!({ "signature": "S." })).await;
    let on = case.message("Shall we?").id;
    let input = json!({ "how": "reply", "text": "Yes" });
    let one = case.act("answer", &on, input).await;
    assert_eq!(one["draft"]["text"], "Yes\n\nS.");
}

#[tokio::test]
async fn two_people_write_to_each_other() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Plans", "", "Shall we?"));
    case.sync().await;
    let on = case.message("Shall we?").id;
    let draft = case
        .act("answer", &on, json!({ "how": "reply", "text": "**Yes**" }))
        .await;
    case.act("send_draft", draft["id"].as_str().unwrap(), Value::Null)
        .await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let got = &case.server.folder(DANA, "INBOX")[0].text;
    assert!(got.contains("In-Reply-To: <1@x>"));
    assert!(got.contains("<strong>Yes</strong>"));
    assert!(got.contains("> Shall we?"));
    let thread = case.thread("Plans");
    assert_eq!(thread.number("count"), Some(2));
    assert_eq!(thread.texts("who"), ["dana", "me"]);
}

#[tokio::test]
async fn files_come_and_go() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", WITH_FILES);
    case.sync().await;
    let message = case.message("Here it is.");
    let cx = case.rig.cx("sam", Level::Read);
    let listed = crate::driver()
        .list(&cx, &message.id, None, 10)
        .await
        .unwrap();
    let path = &listed[0].path;
    assert!(path.ends_with("-notes 1.txt"), "{path}");
    assert_eq!(read(&case, path).await.unwrap(), b"one two");
    let whole = read(&case, &format!("{}/message.eml", message.id))
        .await
        .unwrap();
    assert_eq!(whole, WITH_FILES.as_bytes());
    for path in ["nothing", "../x", "/2-notes 1.txt"] {
        assert!(read(&case, path).await.is_err());
    }
    let other = path.replace("notes 1", "other");
    assert!(
        read(&case, &other).await.is_err(),
        "the name is part of the path"
    );

    // Passed on, with its file, and one more from here.
    let blob = cx.put_blob("attachments", b"new".to_vec()).await.unwrap();
    let draft = case
        .act("answer", &message.id, json!({ "how": "forward" }))
        .await;
    let id = draft["id"].as_str().unwrap();
    let more = json!({ "id": id, "to": [DANA], "files": [blob.id], "names": ["a/b?.txt"] });
    case.act("save_draft", "", more).await;
    case.act("send_draft", id, Value::Null).await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let got = nbk_formats::mail::read(case.server.received()[0].text.as_bytes()).unwrap();
    let names: Vec<_> = got
        .attachments()
        .filter_map(|p| p.name.as_deref())
        .collect();
    assert_eq!(names, ["notes 1.txt", "invite.ics", "b_.txt"]);
    let lost = json!({ "to": [DANA], "files": ["blob0000000000000000"] });
    let done = case.rig.act(Level::Write, "send", None, lost).await;
    assert!(done.is_err());
}

#[tokio::test]
async fn an_invitation_is_an_invitation() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", WITH_FILES);
    case.sync().await;
    let message = case.message("Here it is.");
    assert!(message.yes("invites"));
    let page = read(&case, &format!("{}/page.json", message.id))
        .await
        .unwrap();
    let page: Value = serde_json::from_slice(&page).unwrap();
    let invite = &page["invite"];
    assert_eq!(
        (&invite["title"], &invite["method"]),
        (&json!("Lunch"), &json!("REQUEST"))
    );
    assert_eq!(invite["start"]["at"], 1_798_632_000_000_i64);
    assert_eq!(invite["from"]["address"], DANA);
    assert_eq!(page["unsubscribe"]["how"], "here");

    case.act("reply_invite", &message.id, json!({ "answer": "maybe" }))
        .await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let sent = &case.server.received()[0];
    assert_eq!(sent.to, [DANA]);
    let read = nbk_formats::mail::read(sent.text.as_bytes()).unwrap();
    let part = read
        .parts
        .iter()
        .find(|p| p.media == "text/calendar")
        .unwrap();
    let file = nbk_formats::mail::part(sent.text.as_bytes(), part.index).unwrap();
    let file = String::from_utf8(file).unwrap();
    for line in [
        "METHOD:REPLY",
        "UID:ev1",
        "PARTSTAT=TENTATIVE:mailto:sam@example.test",
    ] {
        assert!(file.contains(line), "{line} in {file}");
    }
    assert!(sent.text.contains("method=REPLY"));
}

#[tokio::test]
async fn sends_an_invitation_from_the_calendar() {
    let case = Case::connected(Abilities::default()).await;
    let file = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:9\r\n\
                DTSTART:20261230T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let cx = case.rig.cx("sam", Level::Write);
    let blob = cx.put_blob("attachments", file.into()).await.unwrap();
    let letter = json!({ "to": [DANA], "subject": "Lunch", "text": "Come!", "invite": blob.id });
    case.act("send", "", letter).await;
    case.rig.wait(60_000);
    case.rig.run("send").await.unwrap();
    let sent = &case.server.received()[0].text;
    assert!(sent.contains("Content-Type: text/calendar; charset=utf-8; method=REQUEST"));
    assert!(sent.contains("filename=\"invite.ics\""));
    let odd = cx.put_blob("attachments", b"hello".to_vec()).await.unwrap();
    let letter = json!({ "to": [DANA], "invite": odd.id });
    let done = case.rig.act(Level::Write, "send", None, letter).await;
    assert_eq!(
        done,
        Err(Error::bad_input("invite", "is not a calendar file"))
    );
}

#[tokio::test]
async fn unsubscribes_in_one_step() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", WITH_FILES);
    case.sync().await;
    let message = case.message("Here it is.");
    let answer = |status| Answer {
        status,
        headers: vec![],
        body: Body::empty(),
    };
    case.rig.will_answer(answer(200));
    case.act("unsubscribe", &message.id, Value::Null).await;
    let asked = case.rig.asked();
    assert!(
        asked
            .last()
            .unwrap()
            .contains("https://list.example.test/stop?u=1"),
        "{asked:?}"
    );
    assert_eq!(case.rig.records("outgoing"), []);
    case.rig.will_answer(answer(500));
    let done = case
        .rig
        .act(Level::Write, "unsubscribe", Some(&message.id), Value::Null)
        .await;
    assert!(matches!(done, Err(Error::Unavailable { .. })));
}

#[tokio::test]
async fn points_out_who_is_not_who_they_say() {
    let case = Case::connected(Abilities::default()).await;
    let text = mail(
        "1@x",
        "\"help@bank.example\" <eve@evil.test>",
        "Urgent",
        "",
        "Pay now",
    );
    let text = text.replace(
        "From:",
        "Authentication-Results: mx.test; dmarc=fail\r\nReply-To: eve@other.test\r\nFrom:",
    );
    case.comes("INBOX", &text);
    case.comes(
        "INBOX",
        &mail("2@x", "Dana <dana@example.test>", "Fine", "", "Hello"),
    );
    case.sync().await;
    let warnings = async |start: &str| {
        let path = format!("{}/page.json", case.message(start).id);
        let page: Value = serde_json::from_slice(&read(&case, &path).await.unwrap()).unwrap();
        let all = page["warnings"].as_array().unwrap().clone();
        all.iter()
            .map(|w| w["what"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let all = ["other_name", "answers_elsewhere", "not_from_there"];
    assert_eq!(warnings("Pay now").await, all);
    assert_eq!(warnings("Hello").await, Vec::<String>::new());
}

#[tokio::test]
async fn a_message_that_was_not_fetched_yet_can_be_read() {
    let case = Case::connected(Abilities::default()).await;
    case.comes("INBOX", &mail("1@x", DANA, "Plans", "", "Shall we?"));
    case.sync().await;
    let mut message = case.message("Shall we?");
    message.fields.remove("raw");
    let cx = case.rig.cx_for(Caller::nobody());
    let id = message.id.clone();
    let out = Outcome::default().change(Change::Put(message));
    case.rig.save_for_test(&cx, out).await.unwrap();
    let whole = read(&case, &format!("{id}/message.eml")).await.unwrap();
    assert!(String::from_utf8(whole).unwrap().contains("Shall we?"));
}
