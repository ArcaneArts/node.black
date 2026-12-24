use crate::mbox::{list, messages, one};
use crate::{Error, Limit};
use std::io::Cursor;

pub const BOX: &str = "From dana@example.org Thu Dec 24 12:00:00 2026\n\
From: dana@example.org\nSubject: One\n\nHello.\n\nFrom here on it rains.\n>From the quoted line\n\n\
From - Thu Dec 24 13:00:00 2026\r\n\
From: lee@example.org\r\nSubject: Two\r\n\r\nHi.\r\n\r\n\
From \n\
From: sam@example.org\nSubject: Three\n\nBye.\n";

#[test]
fn takes_a_mailbox_apart() {
    let all: Vec<_> = messages(BOX.as_bytes(), 1 << 20)
        .map(Result::unwrap)
        .collect();
    let texts: Vec<_> = all
        .iter()
        .map(|m| String::from_utf8_lossy(&m.bytes).into_owned())
        .collect();
    assert_eq!(
        texts,
        [
            "From: dana@example.org\nSubject: One\n\nHello.\n\nFrom here on it rains.\nFrom the quoted line\n",
            "From: lee@example.org\r\nSubject: Two\r\n\r\nHi.\r\n",
            "From: sam@example.org\nSubject: Three\n\nBye.\n",
        ]
    );
    assert!(
        all.iter()
            .all(|m| !m.cut && m.length == m.bytes.len() as u64)
    );
}

#[test]
fn lists_page_by_page_and_opens_one() {
    let first = list(Cursor::new(BOX), 0, 2).unwrap();
    let second = list(Cursor::new(BOX), first.next.unwrap(), 2).unwrap();
    let both: Vec<_> = first.messages.iter().chain(&second.messages).collect();
    assert_eq!(
        both.iter()
            .map(|m| m.head.subject.as_str())
            .collect::<Vec<_>>(),
        ["One", "Two", "Three"]
    );
    assert_eq!(second.next, None);
    for (entry, message) in both.iter().zip(messages(BOX.as_bytes(), 1 << 20)) {
        let message = message.unwrap();
        assert_eq!(entry.at, message.at);
        assert_eq!(
            one(Cursor::new(BOX), entry.at, 1 << 20).unwrap(),
            message.bytes
        );
    }
}

#[test]
fn a_huge_message_is_cut_and_the_next_one_is_fine() {
    let file = format!(
        "From a 12:00\nSubject: Big\n\n{}\n\nFrom b 12:00\nSubject: Small\n\nx\n",
        "y".repeat(300_000)
    );
    let all: Vec<_> = messages(file.as_bytes(), 1000)
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        (all[0].cut, all[0].bytes.len(), all[0].length),
        (true, 1000, 300_015)
    );
    assert_eq!(all[1].bytes, b"Subject: Small\n\nx\n");
    let refused = one(Cursor::new(&file), 0, 1000);
    assert_eq!(refused, Err(Error::too_much(Limit::Output)));
}

#[test]
fn refuses_other_files() {
    assert_eq!(
        list(Cursor::new("Dear Sam"), 0, 9),
        Err(Error::not_that("a mailbox"))
    );
    assert_eq!(
        list(Cursor::new("From here to there\n"), 0, 9),
        Err(Error::not_that("a mailbox"))
    );
    assert_eq!(list(Cursor::new(""), 0, 9).unwrap().messages, []);
}
