//! How fast lists are with a large inbox, on the real store. Prints what it
//! measures.
//!
//! `cargo run -p nbk-mail --example speed -- 200000`. SQLite is always built at
//! full speed, and the rest hardly matters here.

use nbk_driver::*;
use nbk_mail::{Mail, Reader};
use nbk_store::{Base, By, Create, Save, Storage, Store};
use std::sync::Arc;
use std::time::Instant;

type Done<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Done<()> {
    let count = std::env::args().nth(1).and_then(|n| n.parse().ok());
    let count: usize = count.unwrap_or(200_000);
    let folder = tempfile::tempdir()?;
    let store = Store::open(folder.path())?;
    let kind = Mail::new(Reader::Here).manifest().kinds.remove(0);
    let kind = Arc::new(kind);
    let by = By {
        at: 1,
        ..By::default()
    };
    for (id, parent) in [("top", None), ("in", Some("top".to_owned()))] {
        store.create(Create {
            id: id.into(),
            parent,
            name: id.into(),
            kind: kind.clone(),
            by: by.clone(),
            outcome: Outcome::default(),
            blobs: vec![],
            also: vec![],
            said: vec![],
            tell: vec![],
            dated: None,
        })?;
    }

    // Two messages for each conversation. Most are in the archive, one in a
    // thousand is in the inbox, and three are in a folder nobody uses.
    let start = Instant::now();
    let threads = count / 2;
    for from in (0..threads).step_by(500) {
        let mut out = Outcome::default();
        for n in from..(from + 500).min(threads) {
            let at = 1_600_000_000_000 + n as i64 * 1000;
            let thread = format!("t{:020}", n * 7919 % threads);
            let place = match n {
                n if n % 1000 == 0 => "inbox",
                n if n < 3 => "rare",
                _ => "archive",
            };
            let mut record = Record::new("thread", &thread)
                .with("subject", format!("What we talked about, number {n}"))
                .with("at", at)
                .with(
                    "who",
                    json!(["Dana Lee", "me", format!("Person {}", n % 500)]),
                )
                .with(
                    "start",
                    "The first words of the last message, as a list shows them, \
                    which are about as long as this.",
                )
                .with("count", 2)
                .with("folders", json!([place]));
            if place == "inbox" {
                record = record.with("inbox", at).with("unread", 1);
            }
            out = out.put(record);
            for k in 0..2 {
                let id = format!("m{:020}", (n * 2 + k) * 7919 % count);
                let mut message = Record::new("message", id)
                    .with("thread", thread.as_str())
                    .with("at", at)
                    .with("from", format!("person{}@example.test", n % 500))
                    .with("name", format!("Person {}", n % 500))
                    .with("to", json!(["Sam <sam@example.test>"]))
                    .with("subject", format!("Re: What we talked about, number {n}"))
                    .with(
                        "start",
                        "The first words of the message, about as long as this.",
                    )
                    .with("folders", json!([place]))
                    .with("mid", format!("{n}.{k}.abcdefghijkl@mail.example.test"))
                    .with("bytes", 5000)
                    .with("there", json!({ format!("{place}.1000:{n}"): "\\Seen" }));
                if place == "inbox" {
                    message = message.with("unread", true);
                }
                out = out.put(message);
            }
        }
        store.save(Save {
            node: "in".into(),
            kind: kind.clone(),
            by: by.clone(),
            base: Base::Touched(i64::MAX),
            runner: None,
            woken: None,
            outcome: out,
            blobs: vec![],
            tell: vec![],
            only_for: None,
            undo: nbk_driver::Undo::Automatic,
            needs: None,
        })?;
    }
    println!("{count} messages saved in {:?}", start.elapsed());

    let time = |what: &str, query: &Query| -> Done<Option<Place>> {
        let mut all = Vec::new();
        let mut found = Vec::new();
        for _ in 0..9 {
            let start = Instant::now();
            found = store.records("in", query)?.it;
            all.push(start.elapsed());
        }
        all.sort();
        println!(
            "{what}: {} in {:?}, at best {:?}",
            found.len(),
            all[4],
            all[0]
        );
        Ok(found.last().map(|last| query.place(last)))
    };
    let inbox = Query::of("thread", 50)
        .only("inbox", Is::There, ())
        .down("inbox");
    time("the inbox", &inbox)?;
    let all = Query::of("thread", 50).down("at");
    let folder = |f: &str| all.clone().only("folders", Is::Has, f);
    time("everything", &all)?;
    time("a large folder", &folder("archive"))?;
    time("a folder with three", &folder("rare"))?;
    time("a folder with nothing", &folder("none"))?;
    let mut deep = all.clone();
    deep.after = Some(Place {
        values: vec![json!(1_600_000_000_000_i64 + threads as i64 * 100)],
        id: String::new(),
    });
    time("far down in everything", &deep)?;
    let one = Query::of("message", 50).only("thread", Is::Equal, format!("t{:020}", 42));
    time("one conversation", &one)?;
    let unread = Query::of("message", 50)
        .only("unread", Is::There, ())
        .down("unread");
    time("unread", &unread)?;
    let words = Query::of("message", 50)
        .only("subject", Is::Has, "number 77777")
        .down("at");
    time("a word in a subject", &words)?;

    let start = Instant::now();
    for n in 0..100 {
        store.put_blob("messages", &mut format!("message {n}").as_bytes())?;
    }
    println!("100 blobs one after the other: {:?}", start.elapsed());
    let start = Instant::now();
    std::thread::scope(|all| {
        for part in 0..16 {
            let store = &store;
            all.spawn(move || {
                for n in 0..25 {
                    let text = format!("message {part} {n}");
                    let _ = store.put_blob("messages", &mut text.as_bytes());
                }
            });
        }
    });
    println!("400 blobs, 16 at a time: {:?}", start.elapsed());
    Ok(())
}
