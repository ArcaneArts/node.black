use crate::mail;
use crate::mbox::{Cut, cut, gmail_labels, gmail_thread, letters, list, messages, one};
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

#[test]
fn cuts_a_mailbox_into_pieces_that_make_the_whole() {
    let whole: Vec<_> = messages(BOX.as_bytes(), 1 << 20)
        .map(Result::unwrap)
        .collect();
    for (most, bytes) in [
        (1, 1 << 20),
        (2, 1 << 20),
        (9, 1 << 20),
        (9, 1),
        (9, 200),
        (0, 0),
    ] {
        let (mut from, mut found) = (0, Vec::new());
        loop {
            let piece = cut(Cursor::new(BOX), from, most, bytes).unwrap();
            assert!(piece.messages > 0 && piece.end > from, "{piece:?}");
            let part = &BOX.as_bytes()[from as usize..piece.end as usize];
            assert!(piece.messages == 1 || part.len() as u64 <= bytes);
            let read = letters(part, true, 1 << 20).unwrap();
            assert_eq!(read.list.len(), piece.messages);
            found.extend(read.each().map(|(letter, bytes)| (letter.mail, bytes)));
            from = piece.end;
            if !piece.more {
                break;
            }
        }
        assert_eq!(from, BOX.len() as u64);
        assert_eq!(found.len(), whole.len());
        for ((mail, bytes), whole) in found.iter().zip(&whole) {
            assert_eq!(bytes, &whole.bytes, "{most} {bytes:?}");
            assert_eq!(
                mail.as_ref().unwrap().subject,
                mail::read(bytes).unwrap().subject
            );
        }
    }
    let nothing = cut(Cursor::new(""), 0, 9, 9).unwrap();
    assert_eq!(nothing, Cut::default());
    let other = cut(Cursor::new("Dear Sam"), 0, 9, 9);
    assert_eq!(other, Err(Error::not_that("a mailbox")));
}

#[test]
fn one_letter_does_not_spoil_the_others() {
    let file = format!(
        "From a 12:00\nSubject: One\n\nx\n\nFrom b 12:00\n\u{1}\u{2}\n\n\
         From c 12:00\nSubject: Large\n\n{}\n\nFrom d 12:00\nSubject: Two\n\ny\n",
        "z".repeat(5000)
    );
    let read = letters(file.as_bytes(), true, 1000).unwrap();
    let all: Vec<_> = read.each().collect();
    let subjects: Vec<_> = all
        .iter()
        .map(|(l, _)| l.mail.as_ref().map(|m| m.subject.as_str()))
        .collect();
    assert_eq!(subjects, [Some("One"), None, None, Some("Two")]);
    assert_eq!(all[2].1, b"", "too large to keep");
    assert_eq!(all[3].1, b"Subject: Two\n\ny\n");
    // Without reading them it still knows where they are.
    let bare = letters(file.as_bytes(), false, 1000).unwrap();
    let bare: Vec<_> = bare.each().collect();
    assert!(bare.iter().all(|(l, _)| l.mail.is_none()));
    assert_eq!(bare[3].1, all[3].1);
}

#[test]
fn knows_the_labels_of_google() {
    let labels = |line: &str| {
        let mail = mail::read(format!("{line}\nSubject: x\n\nx\n").as_bytes()).unwrap();
        gmail_labels(&mail)
    };
    assert_eq!(
        labels("X-Gmail-Labels: Archived,Important,Opened,Category Updates,jobs").unwrap(),
        [
            "Archived",
            "Important",
            "Opened",
            "Category Updates",
            "jobs"
        ]
    );
    assert_eq!(
        labels("X-Gmail-Labels: \"Boats, small\",Inbox,\r\n Work/Kits,Inbox").unwrap(),
        ["Boats, small", "Inbox", "Work/Kits"]
    );
    // In another language, and so long that it takes two pieces.
    assert_eq!(
        labels(
            "X-Gmail-Labels: =?UTF-8?Q?Posteingang,Ge=C3=B6ffnet,B=C3=BC?=\r\n \
             =?UTF-8?Q?ro_am_Hafen,\"Kn=C3=B6pfe,_rot\"?="
        )
        .unwrap(),
        ["Posteingang", "Geöffnet", "Büro am Hafen", "Knöpfe, rot"]
    );
    assert_eq!(
        labels("X-Gmail-Labels: \"never ends, a").unwrap(),
        ["never ends, a"]
    );
    assert_eq!(labels("X-Gmail-Labels: ,, ,").unwrap(), [""; 0]);
    assert_eq!(labels("X-Other: Inbox"), None);

    let thread = |id: &str| {
        let mail = mail::read(format!("X-GM-THRID: {id}\nSubject: x\n\nx\n").as_bytes());
        gmail_thread(&mail.unwrap()).map(str::to_owned)
    };
    assert_eq!(
        thread("1486538249999999999").unwrap(),
        "1486538249999999999"
    );
    assert_eq!(thread("12 or 13"), None);
    assert_eq!(thread(&"1".repeat(100)), None);
}
