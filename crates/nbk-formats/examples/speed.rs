//! Measures the readers on files it makes up:
//!
//! ```text
//! cargo run --release -p nbk-formats --example speed
//! ```

use nbk_formats::{Apart, ics, mail, mbox, vcf};
use std::hint::black_box;
use std::time::Instant;

fn main() {
    // This program is its own reader, as `nbk` is.
    nbk_formats::apart::serve_if_asked();

    let event = "BEGIN:VEVENT\r\nUID:e@example.org\r\nDTSTART;TZID=Europe/Amsterdam:20261224T093000\r\nDTEND;TZID=Europe/Amsterdam:20261224T100000\r\nSUMMARY:Standup with everybody\r\nDESCRIPTION:Bring what you did yesterday\\, and cake\r\nATTENDEE;CN=Lee:mailto:lee@example.org\r\nEND:VEVENT\r\n";
    let calendar = format!(
        "BEGIN:VCALENDAR\r\n{}END:VCALENDAR\r\n",
        event.repeat(20_000)
    );
    let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:van Dijk;Dana;;;\r\nFN:Dana van Dijk\r\nTEL;TYPE=CELL:+31 6 12345678\r\nEMAIL;TYPE=WORK:dana@example.org\r\nEND:VCARD\r\n";
    let cards = card.repeat(20_000);
    let line = "All work and no play makes the build slow. ";
    let letter = format!(
        "From: Dana <dana@example.org>\r\nTo: lee@example.org\r\nSubject: Notes\r\nDate: Thu, 24 Dec 2026 12:30:00 +0100\r\nMessage-ID: <1@example.org>\r\nContent-Type: multipart/alternative; boundary=x\r\n\r\n--x\r\n\r\n{0}\r\n--x\r\nContent-Type: text/html\r\n\r\n<p>{0}</p>\r\n--x--\r\n",
        line.repeat(100)
    );
    let attached = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwAD\r\n";
    let heavy = format!(
        "From: dana@example.org\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\n\r\nSee this.\r\n--x\r\nContent-Type: image/png; name=a.png\r\nContent-Transfer-Encoding: base64\r\n\r\n{}--x--\r\n",
        attached.repeat(350_000)
    );
    let mailbox = format!("From a@example.org Thu Dec 24 12:00:00 2026\n{letter}\n").repeat(20_000);

    time("a calendar of 20,000 events", calendar.len(), || {
        black_box(ics::read(calendar.as_bytes()).unwrap());
    });
    time("20,000 contacts", cards.len(), || {
        black_box(vcf::contacts(cards.as_bytes()).unwrap());
    });
    time("a mail", letter.len(), || {
        black_box(mail::read(letter.as_bytes()).unwrap());
    });
    time("a mail with a large attachment", heavy.len(), || {
        black_box(mail::read(heavy.as_bytes()).unwrap());
    });
    time(
        "a mailbox of 20,000 messages, headers only",
        mailbox.len(),
        || {
            let all = mbox::list(std::io::Cursor::new(&mailbox), 0, 50_000).unwrap();
            assert_eq!(all.messages.len(), 20_000);
        },
    );

    let run = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let apart = Apart::this_program().unwrap();
    time("a mail, in a process of its own", letter.len(), || {
        black_box(run.block_on(apart.mail(letter.as_str())).unwrap());
    });
    time("a large mail, in a process of its own", heavy.len(), || {
        black_box(run.block_on(apart.mail(heavy.as_str())).unwrap());
    });
}

/// Prints the middle of several runs.
fn time(what: &str, bytes: usize, run: impl Fn()) {
    let started = Instant::now();
    let mut all = Vec::new();
    while all.len() < 5 || (started.elapsed().as_secs() < 1 && all.len() < 500) {
        let before = Instant::now();
        run();
        all.push(before.elapsed());
    }
    all.sort();
    println!(
        "{what:45} {:8.2} MB  {:>10.2?}  (fastest {:.2?})",
        bytes as f64 / 1e6,
        all[all.len() / 2],
        all[0]
    );
}
