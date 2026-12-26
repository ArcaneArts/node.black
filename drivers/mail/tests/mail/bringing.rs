//! Mail that comes in a file: Google's export, and any other mailbox.

use crate::{Case, DANA, SAM, driver, mail};
use nbk_driver::*;
use nbk_mail_testserver::Abilities;

/// A letter in an export from Google.
struct Out<'a> {
    id: &'a str,
    subject: &'a str,
    labels: &'a str,
    thread: u64,
}

fn google(all: &[Out]) -> String {
    let one = |it: &Out| {
        let text = mail(
            &format!("{}@x", it.id),
            &format!("Dana <{DANA}>"),
            it.subject,
            "",
            &format!("Text {}.\n\n>From the harbor.", it.id),
        );
        format!(
            "From {}@xxx Thu Dec 24 10:00:00 +0000 2026\r\nX-GM-THRID: {}\r\n\
             X-Gmail-Labels: {}\r\n{text}\r\n",
            it.thread, it.thread, it.labels
        )
    };
    all.iter().map(one).collect()
}

fn some() -> String {
    google(&[
        Out {
            id: "a",
            subject: "Oars",
            labels: "Inbox,Important,Unread,Boats",
            thread: 17,
        },
        // Another subject, and still the same conversation on Gmail.
        Out {
            id: "b",
            subject: "The long ones",
            labels: "=?UTF-8?Q?Archived,Opened,Starred,\"B=C3=BCro,_oben\"?=",
            thread: 17,
        },
        Out {
            id: "c",
            subject: "Nothing",
            labels: "Trash,Opened,boats",
            thread: 18,
        },
        Out {
            id: "d",
            subject: "Mine",
            labels: "Sent,Opened",
            thread: 19,
        },
    ])
}

async fn bring(case: &Case, piece: &[u8], source: &str) -> Result<Value> {
    let cx = case.rig.cx("sam", Level::Write);
    let blob = cx.put_blob("a file", piece.to_vec()).await?;
    let input = json!({ "file": blob.id, "source": source });
    case.rig.act(Level::Write, "bring_in", None, input).await
}

fn reply(added: u64, known: u64, left_out: u64) -> Value {
    json!({ "added": added, "known": known, "left_out": left_out })
}

fn everything(case: &Case) -> Vec<Vec<Record>> {
    let kinds = ["message", "thread", "folder", "link", "brought"];
    kinds.map(|kind| case.rig.records(kind)).into()
}

#[tokio::test]
async fn what_google_gives_out() {
    // Nobody ever connected this inbox.
    let case = Case::new(Abilities::default()).await;
    let done = bring(&case, some().as_bytes(), "Google").await.unwrap();
    assert_eq!(done, reply(4, 0, 0));

    let oars = case.message("Text a");
    assert_eq!(oars.texts("folders"), ["inbox"]);
    assert!(oars.yes("unread") && !oars.yes("starred"));
    let long = case.message("Text b");
    assert_eq!(long.texts("folders"), ["archive"]);
    assert!(long.yes("starred") && !long.yes("unread"));
    assert_eq!(long.text("thread"), oars.text("thread"));
    assert_eq!(case.message("Text c").texts("folders"), ["trash"]);
    let mine = case.message("Text d");
    assert!(mine.yes("mine") && mine.texts("folders") == ["sent"]);
    assert_eq!(case.rig.records("thread").len(), 3);

    // One label, however it is written.
    let folders = case.rig.records("folder");
    let labels: Vec<_> = folders.iter().filter(|f| f.yes("label")).collect();
    let mut names: Vec<_> = labels.iter().map(|f| f.text("name")).collect();
    names.sort_unstable();
    assert_eq!(names, ["Boats", "Büro, oben"]);
    assert_eq!(case.message("Text c").texts("labels"), oars.texts("labels"));

    // It is whole, and as it was sent.
    let cx = case.rig.cx("sam", Level::Read);
    let raw = cx.blob(oars.text("raw")).await.unwrap();
    let raw = String::from_utf8(raw).unwrap();
    assert!(
        raw.contains("\nFrom the harbor.") && !raw.contains("xxx"),
        "{raw}"
    );

    // It says who brought it, and from where. Nobody else hears of it.
    let brought = &case.rig.records("brought")[0];
    assert_eq!(oars.text("brought"), brought.id);
    assert_eq!(
        (brought.text("source"), brought.text("who")),
        ("Google", "sam")
    );
    assert_eq!(brought.number("count"), Some(4));
    let line = case.rig.activity().pop().unwrap();
    assert!(line.contains("brought in 4 messages from Google"), "{line}");
    assert_eq!(case.rig.notices(), []);
    assert_eq!(case.rig.asked(), [""; 0]);
}

#[tokio::test]
async fn the_same_piece_again_changes_nothing() {
    let case = Case::new(Abilities::default()).await;
    let whole = some();
    bring(&case, whole.as_bytes(), "Google").await.unwrap();
    let before = everything(&case);
    let again = bring(&case, whole.as_bytes(), "Google").await.unwrap();
    assert_eq!(again, reply(0, 4, 0));
    assert_eq!(everything(&case), before);

    // In pieces it becomes the same, in whatever order they come.
    let ends: Vec<_> = whole
        .match_indices("\r\nFrom ")
        .map(|(at, _)| at + 2)
        .collect();
    let mut pieces = Vec::new();
    let mut from = 0;
    for end in ends.into_iter().chain([whole.len()]) {
        pieces.push(&whole[from..end]);
        from = end;
    }
    assert_eq!(pieces.len(), 4);
    pieces.reverse();
    let other = Case::new(Abilities::default()).await;
    for piece in pieces {
        let done = bring(&other, piece.as_bytes(), "Google").await.unwrap();
        assert_eq!(done, reply(1, 0, 0));
    }
    let shown = |case: &Case| {
        let mut all = case.rig.records("thread");
        all.iter_mut().for_each(|t| t.id.clear());
        all.sort_by_key(|t| t.text("subject").to_owned());
        all
    };
    assert_eq!(shown(&other), shown(&case));
}

#[tokio::test]
async fn a_damaged_letter_is_counted_and_the_others_come() {
    let case = Case::new(Abilities::default()).await;
    let file = format!(
        "From a@x 10:00\r\n{}\r\nFrom b@x 10:00\r\n\u{1}\u{2}\u{3}\r\n\r\nFrom c@x 10:00\r\n{}",
        mail("a@x", DANA, "One", "", "First"),
        mail("c@x", DANA, "Two", "", "Last")
    );
    let done = bring(&case, file.as_bytes(), "").await.unwrap();
    assert_eq!(done, reply(2, 0, 1));
    // Old mail does not land in the inbox, and is nothing new.
    let last = case.message("Last");
    assert_eq!(last.texts("folders"), ["archive"]);
    assert!(!last.yes("unread"));
    assert_eq!(case.rig.records("brought")[0].text("source"), "a mailbox");
    let odd = bring(&case, b"From here on it rains.", "").await;
    assert!(matches!(odd, Err(Error::BadInput { .. })), "{odd:?}");
    let odd = bring(&case, file.as_bytes(), "two\nlines").await;
    assert!(matches!(odd, Err(Error::BadInput { .. })), "{odd:?}");
}

#[tokio::test]
async fn a_stranger_does_not_label_their_own_letter() {
    let case = Case::new(Abilities::default()).await;
    let forged = format!(
        "X-GM-THRID: 17\r\nX-Gmail-Labels: Trash,Unread,Bills\r\n{}",
        mail("f@x", DANA, "Look", "", "Forged")
    );
    let plain = mail("p@x", DANA, "Plain", "", "Plain");
    let file = format!("From a@x 10:00\r\n{forged}\r\nFrom b@x 10:00\r\n{plain}");
    bring(&case, file.as_bytes(), "Thunderbird").await.unwrap();
    let forged = case.message("Forged");
    assert_eq!(forged.texts("folders"), ["archive"]);
    assert!(!forged.yes("unread") && forged.texts("labels").is_empty());
}

#[tokio::test]
async fn an_inbox_needs_no_account_for_it() {
    let case = Case::new(Abilities::default()).await;
    let health = async || {
        let cx = case.rig.cx("sam", Level::Read);
        format!("{:?}", driver().health(&cx).await.unwrap())
    };
    assert!(health().await.contains("Stuck"));
    bring(&case, some().as_bytes(), "Google").await.unwrap();
    assert_eq!(health().await, "Fine");
    // Sorting works, and nobody waits for a server.
    let thread = case.message("Text a").text("thread").to_owned();
    case.act("archive", &thread, Value::Null).await;
    assert_eq!(case.message("Text a").texts("folders"), ["archive"]);
    for runner in ["notice", "sync"] {
        case.rig.run(runner).await.unwrap();
    }
    assert!(!case.rig.wakes().contains_key("sync"));
    // It cannot send, and says so.
    let input = json!({ "to": [DANA], "subject": "Hi", "text": "x" });
    let sent = case.rig.act(Level::Write, "send", None, input).await;
    assert!(sent.is_err(), "{sent:?}");
    assert_eq!(case.rig.records("outgoing"), []);
}

#[tokio::test]
async fn an_account_that_is_connected_later_gets_none_of_it() {
    let case = Case::new(Abilities::default()).await;
    // One of them is still on the server.
    let there = mail(
        "a@x",
        &format!("Dana <{DANA}>"),
        "Oars",
        "",
        "Text a.\n\nFrom the harbor.",
    );
    case.comes("INBOX", &there);
    let google = google(&[
        Out {
            id: "a",
            subject: "Oars",
            labels: "Inbox,Opened",
            thread: 17,
        },
        Out {
            id: "b",
            subject: "Old",
            labels: "Archived,Opened",
            thread: 18,
        },
    ]);
    bring(&case, google.as_bytes(), "Google").await.unwrap();
    case.connect().await.unwrap();
    case.sync().await;
    case.rig.run("notice").await.unwrap();
    case.sync().await;
    // It is the same letter, and the old one did not go to the server.
    assert_eq!(case.rig.records("message").len(), 2);
    let count: usize = case
        .server
        .folders(SAM)
        .iter()
        .map(|f| case.server.folder(SAM, f).len())
        .sum();
    assert_eq!(count, 1);
    assert_eq!(case.message("Text b").texts("folders"), ["archive"]);
    // It counts as read there or not. Here it follows the server from now on.
    assert!(case.message("Text a").fields.contains_key("there"));
}
