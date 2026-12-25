//! Measures the real store, with everything it does to be safe.
//!
//! ```text
//! cargo run --release -p nbk-store --example measure -- <folder> [nodes]
//! ```
//!
//! The first run fills the folder, which takes a while, and later ones use it
//! again. Everything is measured three times, with the load of the computer next
//! to it, and how long the disk takes for one flush without the store. Numbers
//! from a busy computer only say how things compare within one run.

use nbk_driver::{
    Change, FieldDef, Holds, Is, Kind, Outcome, Query, Record, RecordDef, Test, Undo, json,
};
use nbk_store::*;
use std::error::Error as Any;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type Done<T = ()> = std::result::Result<T, Box<dyn Any + Send + Sync>>;

const DAY: i64 = 86_400_000;
const START: i64 = 1_798_000_000_000;
/// Files in one folder.
const FILES: usize = 100;
const CALENDARS: usize = 1_000;
const EVENTS: usize = 500;
const MESSAGES: usize = 200_000;
/// Messages in one save of an import.
const PART: usize = 500;

fn main() -> Done {
    let mut args = std::env::args().skip(1);
    let folder = args.next().ok_or("say in which folder")?;
    let nodes: usize = args.next().map_or(Ok(2_000_000), |n| n.parse())?;
    let folder = Path::new(&folder);
    let began = Instant::now();
    let store = Store::open(folder)?;
    println!("Opened after {:?}. {}", began.elapsed(), load());
    let folders = fill(&store, nodes)?;
    println!(
        "\n{nodes} nodes. org.db is {} MB.",
        size(&folder.join("org.db"))? / 1_000_000
    );
    println!("\n| What | Typical | Slowest 1% | Load |\n| --- | --- | --- | --- |");
    for _ in 0..3 {
        flushes(folder)?;
        look(&store, folders)?;
        calendars(&store)?;
        import(&store)?;
        many_at_once(&store)?;
        ids(&store)?;
        println!("| | | | |");
    }
    Ok(())
}

// ---- what is in it

fn kind(id: &str, records: Vec<RecordDef>) -> Arc<Kind> {
    let mut kind = if records.is_empty() {
        Kind::file(id, id)
    } else {
        Kind::records(id, id)
    };
    kind.records = records;
    Arc::new(kind)
}

fn file() -> Arc<Kind> {
    kind("a_file", vec![])
}

fn dates() -> Arc<Kind> {
    let start = FieldDef::new("start", "Start", Holds::Time).indexed();
    let title = FieldDef::new("title", "Title", Holds::Text);
    kind("dates", vec![RecordDef::new("date", vec![start, title])])
}

fn letters() -> Arc<Kind> {
    let at = FieldDef::new("at", "At", Holds::Time).indexed();
    let text = |id: &str| FieldDef::new(id, id, Holds::Text);
    let fields = vec![at, text("subject"), text("from"), text("body")];
    kind("letters", vec![RecordDef::new("letter", fields)])
}

fn by(at: i64) -> By {
    By {
        user: Some("sam".into()),
        at,
        ..By::default()
    }
}

fn create(id: String, parent: Option<String>, name: String, kind: Arc<Kind>) -> Create {
    Create {
        id,
        parent,
        name,
        kind,
        by: by(START),
        outcome: Outcome::default(),
        blobs: vec![],
        also: vec![],
        said: vec![],
        tell: vec![],
        dated: None,
    }
}

fn save(node: &str, kind: Arc<Kind>, changes: Vec<Change>) -> Save {
    Save {
        node: node.into(),
        kind,
        by: by(START + 1),
        base: Base::Touched(i64::MAX),
        runner: None,
        woken: None,
        outcome: Outcome {
            changes,
            ..Outcome::default()
        },
        blobs: vec![],
        tell: vec![],
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    }
}

fn date(id: usize, day: i64) -> Change {
    Change::Put(Record {
        kind: "date".into(),
        id: format!("d{id}"),
        fields: json!({ "start": START + day * DAY, "title": format!("Meeting {id}") })
            .as_object()
            .cloned()
            .unwrap_or_default(),
    })
}

/// Does something for each number, from many threads, so they share flushes.
fn each(threads: usize, count: usize, act: impl Fn(usize) -> Done + Sync) -> Done {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| -> Done {
                    loop {
                        let n = next.fetch_add(1, Ordering::Relaxed);
                        if n >= count {
                            return Ok(());
                        }
                        act(n)?;
                    }
                })
            })
            .collect();
        let ends = all
            .into_iter()
            .map(|t| t.join().map_err(|_| "a thread panicked")?);
        ends.collect()
    })
}

/// An ID that sorts by when it was made, with something random at the end.
fn sorted_id(n: usize) -> String {
    format!("{n:08x}{:06x}", scattered(n) & 0xff_ffff)
}

/// The same number every time, and nothing like the one before it.
fn scattered(n: usize) -> u64 {
    let n = (n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (n ^ (n >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9)
}

/// Makes the tree, unless it is there: areas with projects with files. Returns
/// how many projects there are.
fn fill(store: &Store, nodes: usize) -> Done<usize> {
    let projects = nodes / FILES;
    if store
        .kept("measure", "filled")?
        .is_some_and(|k| k.value == json!(nodes))
    {
        return Ok(projects);
    }
    println!("Filling it. {}", load());
    let began = Instant::now();
    let make = |id: String, parent: &str, name: String| {
        store.create(create(id, Some(parent.into()), name, file()))
    };
    store.create(create("top".into(), None, "Top".into(), file()))?;
    for area in 0..100 {
        make(format!("a{area}"), "top", format!("Area {area}"))?;
    }
    each(256, projects, |p| {
        make(
            format!("p{p}"),
            &format!("a{}", p % 100),
            format!("Project {p}"),
        )?;
        Ok(())
    })?;
    // All files have the same contents, or storing two million blobs would take
    // most of a day. In the databases that makes no difference.
    let held = store.put_blob("text", &mut &b"The same in every file."[..])?;
    each(256, nodes, |n| {
        let id = sorted_id(n);
        let parent = Some(format!("p{}", n % projects));
        let mut new = create(id, parent, format!("Some file {n}.md"), file());
        new.outcome.changes = vec![Change::Contents(held.blob().clone())];
        new.blobs = vec![held.clone()];
        store.create(new)?;
        if n % (nodes / 10).max(1) == 0 {
            println!("{n} files after {:?}. {}", began.elapsed(), load());
        }
        Ok(())
    })?;
    each(32, CALENDARS, |c| {
        let name = format!("Calendar {c}");
        let mut new = create(format!("c{c}"), Some("top".into()), name, dates());
        // Two years, spread out.
        let day = |e: usize| (e * 7919 % 730) as i64;
        new.outcome.changes = (0..EVENTS).map(|e| date(e, day(e))).collect();
        store.create(new)?;
        Ok(())
    })?;
    let filled = Keep {
        kind: "measure".into(),
        key: "filled".into(),
        owner: None,
        value: Some(json!(nodes)),
    };
    store.keep(vec![filled])?;
    println!("Filled after {:?}. {}", began.elapsed(), load());
    Ok(projects)
}

// ---- measuring

fn load() -> String {
    let said = std::process::Command::new("uptime").output();
    let said = said.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let said = said.unwrap_or_default();
    let load = said.rsplit(':').next().unwrap_or_default();
    load.split([' ', ','])
        .find(|s| !s.is_empty())
        .unwrap_or("?")
        .to_owned()
}

fn size(file: &Path) -> Done<u64> {
    Ok(std::fs::metadata(file)?.len())
}

fn show(what: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let at = |part: usize| {
        let time = times.get(times.len() * part / 100).or(times.last());
        time.map_or("nothing".into(), |t| {
            format!("{:.2} ms", t.as_secs_f64() * 1e3)
        })
    };
    println!("| {what} | {} | {} | {} |", at(50), at(99), load());
}

fn time(times: usize, mut act: impl FnMut(usize) -> Done) -> Done<Vec<Duration>> {
    let mut all = Vec::with_capacity(times);
    for n in 0..times {
        let began = Instant::now();
        act(n)?;
        all.push(began.elapsed());
    }
    Ok(all)
}

/// Any number below another, the same ones every time.
fn any(n: usize, below: usize) -> usize {
    (n.wrapping_mul(2_654_435_761) ^ (n >> 3)) % below
}

/// What the disk itself takes right now. No save can be faster than this.
fn flushes(folder: &Path) -> Done {
    let path = folder.join("flushed");
    let mut file = std::fs::File::create(&path)?;
    let times = time(200, |_| {
        file.write_all(&[1; 4096])?;
        Ok(file.sync_all()?)
    })?;
    show("One flush of a file, without the store", times);
    Ok(std::fs::remove_file(path)?)
}

fn look(store: &Store, folders: usize) -> Done {
    let folder = |n: usize| format!("p{}", any(n, folders));
    show(
        "List a folder of 100 files",
        time(5_000, |n| {
            let found = store.children(&folder(n), None, 200)?;
            if found.len() < FILES {
                return Err("a folder has too few files".into());
            }
            Ok(())
        })?,
    );
    show(
        "Find a file by its path, three names deep",
        time(5_000, |n| {
            let project = any(n, folders);
            let mut at = "top".to_owned();
            for name in [
                format!("area {}", project % 100),
                format!("PROJECT {project}"),
            ] {
                at = store.child(&at, &name)?.ok_or("no such name")?.id;
            }
            store
                .child(&at, &format!("some file {project}.md"))?
                .ok_or("no such file")?;
            Ok(())
        })?,
    );
    show(
        "The total of everything, for a quota",
        time(5_000, |_| {
            store.total("top")?;
            Ok(())
        })?,
    );
    Ok(())
}

fn calendars(store: &Store) -> Done {
    let week = |n: usize| {
        let from = START + any(n, 700) as i64 * DAY;
        let until = |is, at: i64| Test::only("start", is, at);
        Query {
            kind: "date".into(),
            only: vec![until(Is::AtLeast, from), until(Is::Below, from + 7 * DAY)],
            limit: 1_000,
            ..Query::default()
        }
    };
    // Far more calendars than may be open, so nearly every one is opened first.
    let scattered = time(1_000, |n| {
        store.records(&format!("c{}", any(n, CALENDARS)), &week(n))?;
        Ok(())
    })?;
    show("Open a calendar and read a week", scattered);
    let one = time(5_000, |n| {
        store.records("c7", &week(n))?;
        Ok(())
    })?;
    show("Read a week of a calendar that is open", one);
    Ok(())
}

/// Two small saves by one person: a name in the tree, and an event.
fn small_saves(store: &Store, until: impl Fn(usize) -> bool) -> Done<[Vec<Duration>; 2]> {
    let (mut names, mut events) = (Vec::new(), Vec::new());
    let rename = |name: String| -> Done {
        let base = store.entry("a5")?.rev;
        let parent = "top".into();
        store.edit(Edit {
            node: "a5".into(),
            by: by(START + 2),
            base,
            to: To::Place { parent, name },
            said: vec![],
            tell: vec![],
        })?;
        Ok(())
    };
    let mut n = 0;
    while until(n) {
        let began = Instant::now();
        rename(format!("Area 5 {n}"))?;
        names.push(began.elapsed());
        let began = Instant::now();
        store.save(save("c5", dates(), vec![date(n % 50, any(n, 700) as i64)]))?;
        events.push(began.elapsed());
        n += 1;
    }
    // The next round looks for it by this name.
    rename("Area 5".into())?;
    Ok([names, events])
}

fn import(store: &Store) -> Done {
    let [names, events] = small_saves(store, |n| n < 100)?;
    show("Rename a folder, nobody else is saving", names);
    show("Move an event, nobody else is saving", events);

    static INBOX: AtomicUsize = AtomicUsize::new(0);
    let inbox = format!(
        "inbox-{}-{}",
        std::process::id(),
        INBOX.fetch_add(1, Ordering::Relaxed)
    );
    store.create(create(
        inbox.clone(),
        Some("top".into()),
        inbox.clone(),
        letters(),
    ))?;
    let importing = AtomicBool::new(true);
    let letter = |n: usize| {
        let fields = json!({
            "at": START + n as i64 * 60_000,
            "subject": format!("About number {n}"),
            "from": format!("person{}@example.com", n % 300),
            "body": "Some words that people write to each other. ".repeat(20),
        });
        Change::Put(Record {
            kind: "letter".into(),
            id: format!("m{n}"),
            fields: fields.as_object().cloned().unwrap_or_default(),
        })
    };
    let began = Instant::now();
    let ([names, events], took) = std::thread::scope(|scope| {
        let import = scope.spawn(|| -> Done<Duration> {
            let all = (0..MESSAGES).step_by(PART).try_for_each(|from| -> Done {
                let part = (from..from + PART).map(letter).collect();
                store.save(save(&inbox, letters(), part))?;
                Ok(())
            });
            importing.store(false, Ordering::Relaxed);
            all.map(|()| began.elapsed())
        });
        let others = small_saves(store, |_| importing.load(Ordering::Relaxed));
        let took = import.join().map_err(|_| "the import panicked")?;
        Ok::<_, Box<dyn Any + Send + Sync>>((others?, took?))
    })?;
    show("Rename a folder during an import", names);
    show("Move an event during an import", events);
    println!(
        "| Import {MESSAGES} messages, {PART} in a save | {:.1} s | | {} |",
        took.as_secs_f64(),
        load()
    );
    let gone = Delete {
        node: inbox,
        by: by(START + 3),
        base: 1,
        said: vec![],
    };
    store.delete(gone)?;
    Ok(())
}

/// Makes files with two kinds of IDs, many at once, as when a folder is
/// uploaded. The difference is how many places in the database each one touches.
fn ids(store: &Store) -> Done {
    static ROUND: AtomicUsize = AtomicUsize::new(0);
    let round = format!(
        "{:x}{:x}",
        std::process::id(),
        ROUND.fetch_add(1, Ordering::Relaxed)
    );
    type Id<'a> = &'a (dyn Fn(usize) -> String + Sync);
    let sorted: Id<'_> = &|n| format!("zz{round}{n:08x}");
    let random: Id<'_> = &|n| format!("{:016x}-{round}", scattered(n));
    for (what, id) in [("sort by time", sorted), ("are random", random)] {
        const NEW: usize = 20_000;
        let began = Instant::now();
        each(256, NEW, |n| {
            let parent = Some(format!("p{}", n % 50));
            store.create(create(id(n), parent, format!("{} {n}", id(0)), file()))?;
            Ok(())
        })?;
        let each_second = NEW as f64 / began.elapsed().as_secs_f64();
        println!(
            "| Make files with IDs that {what} | {each_second:.0} a second | | {} |",
            load()
        );
        each(256, NEW, |n| {
            let (node, by, said) = (id(n), by(START), vec![]);
            store.delete(Delete {
                node,
                by,
                base: 1,
                said,
            })?;
            Ok(())
        })?;
    }
    Ok(())
}

fn many_at_once(store: &Store) -> Done {
    let run = |what: &str, threads: usize, act: &(dyn Fn(usize, usize) -> Done + Sync)| -> Done {
        let began = Instant::now();
        let saved = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let all: Vec<_> = (0..threads)
                .map(|thread| {
                    let saved = &saved;
                    scope.spawn(move || -> Done {
                        let mut n = 0;
                        while began.elapsed() < Duration::from_secs(3) {
                            act(thread, n)?;
                            saved.fetch_add(1, Ordering::Relaxed);
                            n += 1;
                        }
                        Ok(())
                    })
                })
                .collect();
            let ends = all
                .into_iter()
                .map(|t| t.join().map_err(|_| "a thread panicked")?);
            ends.collect::<Done>()
        })?;
        let each = saved.load(Ordering::Relaxed) as f64 / began.elapsed().as_secs_f64();
        println!("| {what} | {each:.0} a second | | {} |", load());
        Ok(())
    };
    let put = |node: &str, thread: usize, n: usize| -> Done {
        let change = date(1_000 + thread * 50 + n % 50, any(n, 700) as i64);
        store.save(save(node, dates(), vec![change]))?;
        Ok(())
    };
    run("Save events, one at a time", 1, &|t, n| put("c3", t, n))?;
    run("Save events, 64 people in one calendar", 64, &|t, n| {
        put("c3", t, n)
    })?;
    run("Save events, 16 people in 16 calendars", 16, &|t, n| {
        put(&format!("c{}", 10 + t), t, n)
    })?;
    run("Change settings of 64 folders, 64 people", 64, &|t, n| {
        let node = format!("p{t}");
        let base = store.entry(&node)?.rev;
        let to = To::Settings(json!({ "n": n }));
        let (by, said, tell) = (by(START + 4), vec![], vec![]);
        store.edit(Edit {
            node,
            by,
            base,
            to,
            said,
            tell,
        })?;
        Ok(())
    })
}
