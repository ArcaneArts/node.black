//! A large inbox.

use crate::{Case, SAM};
use nbk_mail_testserver::{Abilities, Bytes};
use std::time::Instant;

/// Message `n` of many. Each third one answers the one before it.
fn made(n: u32) -> Vec<u8> {
    let (subject, answers) = match n % 3 {
        0 => (format!("Topic {n}"), String::new()),
        k => {
            let first = n - k;
            let refs = format!("In-Reply-To: <{first}@big>\r\nReferences: <{first}@big>\r\n");
            (format!("Re: Topic {first}"), refs)
        }
    };
    format!(
        "{answers}From: Person {p} <p{p}@example.test>\r\nTo: {SAM}\r\n\
         Date: Thu, 24 Dec 2026 10:00:00 +0000\r\nMessage-ID: <{n}@big>\r\n\
         Subject: {subject}\r\n\r\nText of message {n}.\r\n",
        p = n % 500
    )
    .into_bytes()
}

/// Imports so many, and says how long it took.
pub async fn import(count: u32) -> Case {
    let case = Case::new(Abilities::default()).await;
    let all = (0..count).map(|n| {
        let at = 1_700_000_000 + i64::from(n);
        let seen = if n % 20 == 0 { vec![] } else { vec!["\\Seen"] };
        (at, seen, Bytes::Made(made, n))
    });
    case.server.put_many(SAM, "INBOX", all);
    case.connect().await.unwrap();
    let start = Instant::now();
    case.sync().await;
    println!("{count} messages in {:?}", start.elapsed());
    case
}

#[tokio::test]
async fn takes_in_a_lot() {
    let case = import(900).await;
    assert_eq!(case.rig.records("message").len(), 900);
    let threads = case.rig.records("thread");
    assert_eq!(threads.len(), 300);
    assert!(threads.iter().all(|t| t.number("count") == Some(3)));
    let wanted = case.rig.records("message");
    assert!(wanted.iter().all(|m| !m.text("raw").is_empty()));
    case.in_step();
}
