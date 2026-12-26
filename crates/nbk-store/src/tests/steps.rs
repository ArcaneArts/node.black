//! One long story, told step by step, and killed at every place in it.
//!
//! A clean run says what the files must hold after each step. After a kill they
//! have to hold exactly that, for the last step that was confirmed or for the
//! one that was being tried. Then the story goes on from there, with the same
//! request IDs, and has to end the same.

use super::dump::{everything, recount};
use super::faults::{self, QUICK, TRACE};
use super::kill::{Journal, die_at, journal, places, run, side_by_side};
use super::kinds::*;
use crate::types::*;
use crate::{Error, Held, Result, Secret, Storage, Store};
use nbk_driver::{Activity, Change, Level, Undo, Value, Wake, json};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Where a child finds what a clean run gave.
const CLEAN: &str = "NBK_CLEAN";
/// Which chapter a child tells, by the step it starts at.
const CHAPTER: &str = "NBK_CHAPTER";
/// A file that takes up room on a small disk.
const BALLAST: &str = "NBK_BALLAST";
/// How many bytes are left on it.
const SPARE: &str = "NBK_SPARE";

type Step = fn(&Store, By) -> Result<Saved>;

fn rev(store: &Store, node: &str) -> i64 {
    store.entry(node).map_or(0, |entry| entry.rev)
}
fn inside(store: &Store, node: &str) -> Base {
    Base::Whole(store.entry(node).map_or(0, |e| e.inside.unwrap_or(0)))
}
fn blob(store: &Store, label: &str, bytes: &[u8]) -> Result<Held> {
    store.put_blob(label, &mut &bytes[..])
}
fn folder(store: &Store, id: &str, parent: Option<&str>, by: By) -> Result<Saved> {
    store.create(create(id, parent, page(), by))
}
fn write(store: &Store, by: By, bytes: &[u8]) -> Result<Saved> {
    let held = blob(store, "text", bytes)?;
    let base = Base::Whole(rev(store, "readme"));
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("readme", page(), by, base, changes);
    save.blobs = vec![held];
    save.runner = Some("preview".into());
    save.outcome.memo = json!(bytes.len());
    store.save(save)
}
fn wake(runner: &str, at: i64) -> Wake {
    Wake {
        runner: runner.into(),
        at,
        mine: false,
    }
}
fn tell(user: &str, group: Option<&str>) -> Tell {
    Tell {
        user: user.into(),
        group: group.map(Into::into),
        value: json!({ "news": 1 }),
        blob: None,
    }
}
fn said(what: &str) -> Activity {
    let values = fields(json!({ "what": what, "title": "Tea", "secret": "not in the line" }));
    Activity::new("said", values)
}

const STEPS: &[Step] = &[
    |s, by| folder(s, "top", None, by),
    |s, by| folder(s, "people", Some("top"), by),
    |s, by| folder(s, "sam", Some("people"), by),
    |s, by| {
        let to = To::Account(Some(Account::default()));
        edit(s, "sam", by, to)
    },
    // A page, two versions, and back to the first.
    |s, by| {
        let held = blob(s, "text", b"one")?;
        let mut new = create("readme", Some("top"), page(), by);
        new.outcome = outcome(vec![Change::Contents(held.blob().clone())]);
        new.outcome.activity = vec![said("hello")];
        new.blobs = vec![held];
        s.create(new)
    },
    |s, by| write(s, by, b"two, which is longer"),
    |s, by| write(s, by, b"one"),
    // A page gets a file of its own with its first comment, and not with one that
    // is refused.
    |s, by| {
        let changes = vec![Change::Patch(thing("nobody", json!({})))];
        s.save(save(
            "readme",
            page_with_things(),
            by,
            Base::Whole(0),
            changes,
        ))
    },
    |s, by| {
        let held = blob(s, "files", b"a big file")?;
        let changes = vec![Change::Put(thing(
            "a",
            json!({ "files": [held.blob().id] }),
        ))];
        let mut save = save("readme", page_with_things(), by, Base::Whole(0), changes);
        save.blobs = vec![held];
        save.runner = Some("preview".into());
        save.outcome.memo = json!("from inside");
        s.save(save)
    },
    // Something with records and blobs in it from the start.
    |s, by| {
        let held = blob(s, "covers", b"a cover")?;
        let mut new = create("list", Some("top"), things(), by);
        let cover = held.blob().id.clone();
        new.outcome = outcome(vec![Change::Put(thing(
            "a",
            json!({ "title": "Tea", "cover": cover }),
        ))]);
        new.outcome.reply = json!({ "made": "a" });
        new.outcome.activity = vec![said("hi")];
        new.blobs = vec![held];
        s.create(new)
    },
    |s, by| {
        // One is shared with the page, one with another record.
        let (one, two) = (blob(s, "files", b"one")?, blob(s, "files", b"a big file")?);
        let cover = blob(s, "covers", b"a cover")?;
        let ids = json!([one.blob().id, two.blob().id]);
        let changes = vec![
            Change::Put(thing(
                "b",
                json!({ "title": "Bread", "rank": 20, "files": ids }),
            )),
            Change::Put(thing(
                "c",
                json!({ "rank": 10, "score": 0.1, "cover": cover.blob().id }),
            )),
            Change::Patch(thing(
                "c",
                json!({ "done": true, "about": ["node:sam", "nowhere"] }),
            )),
        ];
        let mut save = save("list", things(), by, inside(s, "list"), changes);
        save.outcome.reply = json!([1, 2, 3]);
        save.outcome.activity = vec![said("one"), said("two")];
        save.outcome.wakes = vec![wake("remind", 5), wake("remind", i64::MAX)];
        // With a file that nothing but the notice needs.
        let invite = blob(s, "files", b"an invitation")?;
        let with_file = Tell {
            blob: Some(invite.blob().clone()),
            ..tell("lee", None)
        };
        save.tell = vec![tell("sam", Some("news")), with_file];
        save.blobs = vec![one, two, cover, invite];
        s.save(save)
    },
    // Changes a field, clears one, and lets go of a blob. Cleans up while the
    // new blob is stored and not mentioned yet, and while another never will be.
    |s, by| {
        drop(blob(s, "files", b"never mentioned")?);
        let new = blob(s, "covers", b"a new cover")?;
        s.clean_up()?;
        s.tidy()?;
        let cover = new.blob().id.clone();
        let patch = json!({ "title": "Rye", "rank": null, "files": [], "cover": cover });
        let changes = vec![Change::Patch(thing("b", patch))];
        let mut save = save("list", things(), by, inside(s, "list"), changes);
        save.blobs = vec![new];
        s.save(save)
    },
    // Removes one and brings an old blob back in another.
    |s, by| {
        let big = blob(s, "files", b"a big file")?;
        let changes = vec![
            remove("a"),
            Change::Patch(thing("b", json!({ "files": [big.blob().id] }))),
        ];
        s.save(save("list", things(), by, inside(s, "list"), changes))
    },
    // Only a memo, and only something to say.
    |s, by| {
        let mut save = save("list", things(), by, inside(s, "list"), vec![]);
        // It was asked to run, and asks to run again.
        save.runner = Some("remind".into());
        save.woken = s
            .due(i64::MAX, 1)?
            .pop()
            .map(|due| (due.runner, due.number));
        save.outcome.memo = json!({ "until": 5 });
        save.outcome.wakes = vec![wake("remind", i64::MAX)];
        s.save(save)
    },
    |s, by| {
        let mut save = save("list", things(), by, inside(s, "list"), vec![]);
        save.outcome.activity = vec![said("soon")];
        save.tell = vec![tell("sam", Some("news"))];
        s.save(save)
    },
    |s, by| edit(s, "list", by, To::Settings(json!({ "color": "red" }))),
    |s, by| {
        let share = Some(Share {
            level: Level::Write,
            only_here: true,
            until: Some(9),
        });
        edit(
            s,
            "list",
            by,
            To::Share {
                user: "sam".into(),
                share,
            },
        )
    },
    |s, by| {
        let to = To::Place {
            parent: "people".into(),
            name: "Our list".into(),
        };
        edit(s, "list", by, to)
    },
    |s, by| {
        let secret = Some(Secret::new("do not print this"));
        edit(
            s,
            "list",
            by,
            To::Secret {
                name: "mail".into(),
                secret,
            },
        )
    },
    // One that comes and goes, with things in it and a folder.
    |s, by| s.create(create("brief", Some("top"), things(), by)),
    |s, by| {
        let held = blob(s, "files", b"soon gone")?;
        let changes = vec![Change::Put(thing("x", json!({ "cover": held.blob().id })))];
        let mut save = save("brief", things(), by, inside(s, "brief"), changes);
        save.blobs = vec![held];
        s.save(save)
    },
    |s, by| {
        // The same request as before. Nothing may happen.
        let by = By {
            request: Some("step 20".into()),
            ..by
        };
        let changes = vec![Change::Put(thing("y", json!({})))];
        s.save(save("brief", things(), by, Base::Whole(0), changes))
    },
    // A folder is made, filled and measured, each by itself.
    |s, _| {
        let folder = s.folder("brief")?;
        // The disk may get full right here as well.
        let full = |e| Error::io(&folder, &e);
        std::fs::create_dir_all(folder.join("objects/pack")).map_err(full)?;
        std::fs::write(folder.join("objects/pack/one"), "12345").map_err(full)?;
        assert_eq!(s.measure("brief")?, 5);
        Ok(Saved {
            node: "brief".into(),
            rev: 1,
            change: None,
            reply: Value::Null,
            repeated: false,
            shown: true,
        })
    },
    |s, by| delete(s, "brief", by),
    |s, by| {
        let gone = delete(s, "readme", by);
        // Whether this works says nothing about the node.
        let _ = s.clean_up();
        gone
    },
    // Several at once, and several that are refused together.
    |s, by| {
        let mut new = create("dana", Some("people"), page(), by);
        let level = Level::Admin;
        let share = Some(Share {
            level,
            only_here: false,
            until: None,
        });
        new.also = vec![
            To::Account(Some(Account::default())),
            To::Share {
                user: "dana".into(),
                share,
            },
            To::Limited(true),
        ];
        s.create(new)
    },
    |s, by| {
        both(
            s,
            by,
            To::Trashed(true),
            To::Link(Some("node:list#thing/b".into())),
        )
    },
    |s, by| {
        both(
            s,
            by,
            To::Trashed(false),
            To::Place {
                parent: "nowhere".into(),
                name: "x".into(),
            },
        )
    },
    // One person's own business.
    |s, by| {
        let changes = vec![Change::Put(thing("read by sam", json!({ "rank": 5 })))];
        let mut save = save("list", things(), by, inside(s, "list"), changes);
        save.only_for = Some("sam".into());
        save.undo = Undo::Never;
        s.save(save)
    },
    // The same place and the same ID again.
    |s, by| s.create(create("brief", Some("top"), things(), by)),
    // Four that are refused.
    |s, by| s.create(create("other", Some("nowhere"), things(), by)),
    |s, by| {
        let mut new = create("other", Some("top"), things(), by);
        new.name = "My brief".into();
        new.outcome = outcome(vec![Change::Put(thing("x", json!({})))]);
        s.create(new)
    },
    |s, by| {
        let changes = vec![Change::Put(thing("z", json!({}))), remove("nobody")];
        s.save(save("list", things(), by, inside(s, "list"), changes))
    },
    |s, by| {
        let changes = vec![Change::Put(thing("z", json!({})))];
        s.save(save("list", things(), by, Base::Whole(1), changes))
    },
];

fn edit(store: &Store, node: &str, by: By, to: To) -> Result<Saved> {
    let base = rev(store, node);
    let line = Line {
        id: "edited".into(),
        text: "edited this".into(),
        values: fields(json!({})),
        by: None,
    };
    store.edit(Edit {
        node: node.into(),
        by,
        base,
        to,
        said: vec![line],
        tell: vec![],
    })
}

/// Edits two nodes in one step.
fn both(store: &Store, by: By, sam: To, people: To) -> Result<Saved> {
    let edit = |node: &str, to| Edit {
        node: node.into(),
        by: by.clone(),
        base: rev(store, node),
        to,
        said: vec![],
        tell: vec![],
    };
    let mut saved = store.edit_all(vec![edit("sam", sam), edit("people", people)])?;
    assert_eq!(saved.len(), 2);
    Ok(saved.remove(0))
}

fn delete(store: &Store, node: &str, by: By) -> Result<Saved> {
    let base = rev(store, node);
    store.delete(Delete {
        node: node.into(),
        by,
        base,
        said: vec![],
    })
}

/// Where chapters start. The store is closed before each and opened again, so
/// the first change to a file after a start is in the story too.
const CHAPTERS: &[usize] = &[0, 5, 8, 12, 14, 20, 22];

/// The step that does several things which are each done by themselves.
const A_FOLDER: usize = 22;

/// The steps of the chapter that starts here.
fn chapter(start: usize) -> std::ops::Range<usize> {
    let next = CHAPTERS.iter().find(|next| **next > start);
    start..next.copied().unwrap_or(STEPS.len())
}

/// Does one step. Returns the answer as text, without whether it was repeated,
/// because that is the one thing a retry may change.
fn take(store: &Store, i: usize) -> String {
    let answer = act(store, i).map(|mut saved| {
        assert!(saved.shown, "at step {i}");
        saved.repeated = false;
        saved
    });
    format!("{answer:?}")
}

/// Tells the first chapter, all of it.
pub fn story(store: &Store) {
    for i in chapter(0) {
        take(store, i);
    }
}

fn act(store: &Store, i: usize) -> Result<Saved> {
    // From a day before the end of 2026, half a day at a time.
    let at = 1_798_675_200_000 + i as i64 * 43_200_000;
    let by = by(at, &format!("step {i}"));
    STEPS[i](store, by)
}

/// What a clean run gives: the answers, and what is in the files before the
/// first step and after each.
#[derive(Serialize, Deserialize)]
struct Clean {
    answers: Vec<String>,
    files: Vec<Vec<String>>,
    /// The files themselves at the start of each chapter, to start from there.
    #[serde(skip)]
    starts: BTreeMap<usize, Files>,
}

/// Everything in a folder, by path. A folder has no bytes.
pub type Files = BTreeMap<PathBuf, Option<Vec<u8>>>;

pub fn pack(top: &Path) -> Files {
    let mut files = Files::new();
    let mut folders = vec![top.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(top).unwrap().to_owned();
            if path.is_dir() {
                files.insert(name, None);
                folders.push(path);
            } else {
                files.insert(name, Some(std::fs::read(path).unwrap()));
            }
        }
    }
    files
}

fn unpack(files: &Files, top: &Path) {
    std::fs::create_dir_all(top).unwrap();
    for (name, bytes) in files {
        match bytes {
            None => std::fs::create_dir(top.join(name)).unwrap(),
            Some(bytes) => std::fs::write(top.join(name), bytes).unwrap(),
        }
    }
}

fn clean() -> &'static Clean {
    static CLEAN: OnceLock<Clean> = OnceLock::new();
    CLEAN.get_or_init(run_clean)
}

fn run_clean() -> Clean {
    let home = tempfile::tempdir().unwrap();
    let mut clean = Clean {
        answers: vec![],
        files: vec![],
        starts: BTreeMap::new(),
    };
    for start in CHAPTERS {
        clean.starts.insert(*start, pack(home.path()));
        let store = Store::open(home.path()).unwrap();
        if *start == 0 {
            clean.files.push(everything(home.path()));
        }
        for i in chapter(*start) {
            clean.answers.push(take(&store, i));
            clean.files.push(everything(home.path()));
            assert_eq!(recount(home.path()), Vec::<String>::new(), "after step {i}");
        }
    }
    clean
}

/// The step this chapter starts at, and how many after it were confirmed.
fn progress(folder: &Path) -> (usize, Vec<(Value, bool)>) {
    let start = std::env::var(CHAPTER).unwrap().parse().unwrap();
    (start, journal(&folder.join("journal")))
}

/// In the child: tells one chapter.
pub fn scenario(folder: &Path) {
    let (start, _) = progress(folder);
    let journal = Journal::open(&folder.join("journal"));
    let store = Store::open(&folder.join("store")).unwrap();
    for i in chapter(start) {
        journal.trying(&json!(i));
        take(&store, i);
        journal.confirmed(&json!(i));
    }
}

/// In the child: only opens the store and closes it again.
pub fn just_open(folder: &Path) {
    drop(Store::open(&folder.join("store")).unwrap());
}

/// What is wrong with the files, if they are not as they were before a step or
/// after it.
///
/// Only the step with a folder does several things that are each done by
/// themselves. So folders, their size and the totals may be from before or after,
/// one by one.
fn compare(found: &[String], before: &[String], after: &[String]) -> Option<String> {
    if found == before || found == after {
        return None;
    }
    let by_itself = ["folder ", "org folders:", "org nodes:"];
    let by_itself = |row: &&String| by_itself.iter().any(|start| row.starts_with(start));
    let together = |rows: &[String]| -> Vec<String> {
        rows.iter().filter(|r| !by_itself(r)).cloned().collect()
    };
    let known = |row: &String| before.contains(row) || after.contains(row);
    let has_folders = |rows: &[String]| rows.iter().filter(|r| r.starts_with("folder ")).count();
    if has_folders(before) < has_folders(after)
        && found.iter().filter(by_itself).all(known)
        && together(before) == together(found)
        && together(after) == together(found)
    {
        return None;
    }
    let differs = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|row| !b.contains(row)).cloned().collect()
    };
    let (more, less) = (differs(found, before), differs(before, found));
    Some(format!(
        "there is too much: {more:#?} and too little: {less:#?}"
    ))
}

fn known_clean() -> Clean {
    let clean = std::fs::read(std::env::var(CLEAN).unwrap()).unwrap();
    serde_json::from_slice(&clean).unwrap()
}

/// In the child: tells a chapter while the disk gets full somewhere. Whoever is
/// told that something was not saved makes room and tries again.
pub fn scenario_on_a_full_disk(folder: &Path) {
    let clean = known_clean();
    let start = std::env::var(CHAPTER).unwrap().parse().unwrap();
    let folder = folder.join("store");
    let mut was_full = false;
    let mut open = || {
        Store::open(&folder).unwrap_or_else(|e| {
            assert!(!e.is_refusal() && room(), "{e:?}");
            was_full = true;
            Store::open(&folder).unwrap()
        })
    };
    let store = open();
    if let Ok(spare) = std::env::var(SPARE) {
        fill_the_disk(spare.parse().unwrap());
    }
    for i in chapter(start) {
        let (before, after) = (&clean.files[i], &clean.files[i + 1]);
        let mut told = false;
        // Until it works, and then the same request once more.
        for _ in 0..2 {
            loop {
                let answer = act(&store, i);
                match answer {
                    Err(e) if !e.is_refusal() => {
                        let there_was_none = room();
                        assert!(there_was_none, "step {i} failed for no reason: {e}");
                        was_full = true;
                        // What was not confirmed is not there, and what was is.
                        let now = if told { after } else { before };
                        let other = if i == A_FOLDER { after } else { now };
                        if let Some(wrong) = compare(&everything(&folder), now, other) {
                            panic!("step {i} failed with {e}, and {wrong}");
                        }
                    }
                    // It was saved, and only the central database could not be
                    // told. So it is told now, and asked again.
                    Ok(saved) if !saved.shown => {
                        assert!(room(), "step {i} was not passed on for no reason");
                        was_full = true;
                        told = true;
                        store.tidy().unwrap();
                    }
                    answer => {
                        let answer = answer.map(|saved| Saved {
                            repeated: false,
                            ..saved
                        });
                        assert_eq!(format!("{answer:?}"), clean.answers[i], "step {i}");
                        told = true;
                        break;
                    }
                }
            }
        }
        // Something that can wait may have failed without anyone being told.
        if std::env::var(SPARE).is_err() {
            was_full |= room();
        }
    }
    drop(store);
    was_full |= room();
    // What could wait and did not work out is done at the next start.
    let mut open_again = || {
        Store::open(&folder).or_else(|e| {
            was_full |= room();
            assert!(!e.is_refusal(), "{e:?}");
            Store::open(&folder)
        })
    };
    drop(open_again().unwrap());
    was_full |= room();
    drop(Store::open(&folder).unwrap());
    assert_eq!(everything(&folder), clean.files[chapter(start).end]);
    assert_eq!(recount(&folder), Vec::<String>::new());
    assert!(
        was_full || std::env::var(SPARE).is_ok(),
        "nothing ever failed"
    );
}

/// Makes room again. Returns whether there was none.
fn room() -> bool {
    let ballast = std::env::var(BALLAST).ok();
    let removed = ballast.is_some_and(|ballast| {
        let there = Path::new(&ballast).exists();
        if there {
            std::fs::remove_file(ballast).unwrap();
        }
        there
    });
    faults::make_room() || removed
}

/// Takes up all the room there is on a small disk, except for some bytes. Those
/// are taken first and given back, because a full disk does not even let a file
/// become shorter.
fn fill_the_disk(spare: usize) {
    let ballast = std::env::var(BALLAST).unwrap();
    let kept = format!("{ballast} to spare");
    let write = |path: &str, parts: &[usize], most: usize| {
        let mut file = std::fs::File::create(path).unwrap();
        let mut left = most;
        for part in parts {
            while left > 0 {
                match file.write(&vec![7; (*part).min(left)]) {
                    Ok(written) => left -= written,
                    Err(_) => break,
                }
            }
        }
        let _ = file.sync_all();
    };
    write(&kept, &[1 << 12], spare);
    write(&ballast, &[1 << 20, 1 << 16, 1 << 12, 1 << 9], usize::MAX);
    std::fs::remove_file(kept).unwrap();
}

/// In the child: whether what is there is right, and whether the chapter can go
/// on from there. If it ends in the same files, so would the rest of the story.
pub fn check(folder: &Path) {
    let clean = known_clean();
    let (start, steps) = progress(folder);
    let done = start + steps.iter().filter(|(_, confirmed)| *confirmed).count();
    let tried = start + steps.len();
    let folder = folder.join("store");
    let store = Store::open(&folder).unwrap();
    assert_eq!(recount(&folder), Vec::<String>::new());
    let found = everything(&folder);
    if let Some(wrong) = compare(&found, &clean.files[done], &clean.files[tried]) {
        panic!("after step {done} {wrong}");
    }
    let rest = done..chapter(start).end;
    let end = rest.end;
    for i in rest {
        assert_eq!(take(&store, i), clean.answers[i], "step {i}");
    }
    assert_eq!(everything(&folder), clean.files[end]);
    drop(store);
    assert_eq!(recount(&folder), Vec::<String>::new());
}

fn names(places: &[String]) -> Vec<String> {
    places
        .iter()
        .map(|p| p.split('#').next().unwrap().to_owned())
        .collect()
}

/// Something wrong with a store on purpose.
struct Flaw {
    how: &'static str,
    /// What the test has to say about it.
    reason: &'static str,
    /// Where dying shows it. These places go first, only to save time.
    where_: &'static str,
}

/// Kills the story at every place it passes, and says what was wrong
/// afterwards. With a flaw, it stops when it has found that.
fn kill_everywhere(flaw: Option<Flaw>) -> Vec<String> {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("clean");
    std::fs::write(&path, serde_json::to_vec(clean()).unwrap()).unwrap();
    let how = format!("{},{}", QUICK.1, flaw.as_ref().map_or("", |f| f.how));
    let numbers: Vec<String> = (0..STEPS.len()).map(|n| n.to_string()).collect();
    // What a child has to know to tell the chapter that starts here.
    let about = |start: usize| -> Vec<(&str, &str)> {
        let (broken, clean) = ((QUICK.0, how.as_str()), (CLEAN, path.to_str().unwrap()));
        vec![broken, clean, (CHAPTER, &numbers[start])]
    };
    let begin = |start: usize| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        unpack(&clean().starts[&start], &folder.path().join("store"));
        folder
    };
    let wrong = Mutex::new(Vec::new());
    // Checks a folder, and says which places it passed while picking up.
    let check = |start: usize, folder: &Path, context: &str| -> Vec<String> {
        let trace = folder.join("trace");
        let traced = [about(start), vec![(TRACE, trace.to_str().unwrap())]].concat();
        if let Err(said) = run("store: check", folder, &traced) {
            wrong.lock().unwrap().push(format!("{context}: {said}"));
        }
        let passed = std::fs::read_to_string(trace).unwrap_or_default();
        let passed = passed.lines().map(str::to_owned);
        let picking_up = passed.take_while(|p| !p.starts_with("the store is open"));
        picking_up.collect()
    };

    let mut all: Vec<(usize, String)> = Vec::new();
    for start in CHAPTERS {
        let whole = begin(*start);
        let passed = places("store", whole.path(), &about(*start));
        all.extend(passed.into_iter().map(|place| (*start, place)));
        if flaw.is_none() {
            check(*start, whole.path(), "without dying");
        }
    }
    assert!(all.len() > 200, "{}", all.len());
    if let Some(flaw) = &flaw {
        all.sort_by_key(|(_, place)| !place.starts_with(flaw.where_));
    }
    let found = || match &flaw {
        Some(flaw) => wrong
            .lock()
            .unwrap()
            .iter()
            .any(|w: &String| w.contains(flaw.reason)),
        None => false,
    };

    // Dying again while picking up what was left. Many places leave the same
    // work behind, so each way that goes is tried once.
    let ways = Mutex::new(HashSet::new());
    side_by_side(&all, |(start, place)| {
        if found() {
            return;
        }
        // Everything happens the same way each time, so what a death leaves
        // behind can be had again.
        let died = || {
            let folder = begin(*start);
            die_at(place, "store", folder.path(), &about(*start));
            folder
        };
        let context = format!("in chapter {start} at {place}");
        let picking_up = check(*start, died().path(), &context);
        if flaw.is_none() && ways.lock().unwrap().insert(names(&picking_up)) {
            for second in &picking_up {
                let twice = died();
                die_at(second, "store: open", twice.path(), &about(*start));
                check(
                    *start,
                    twice.path(),
                    &format!("{context} and then at {second}"),
                );
            }
        }
    });
    let ways = ways.into_inner().unwrap();
    assert!(flaw.is_some() || ways.len() > 3, "{ways:#?}");
    wrong.into_inner().unwrap()
}

#[test]
fn dying_at_any_step_loses_nothing() {
    assert_eq!(kill_everywhere(None), Vec::<String>::new());
}

/// Runs the kill test on a store with a flaw, which it has to find.
fn catches(how: &'static str, reason: &'static str, where_: &'static str) {
    let flaw = Flaw {
        how,
        reason,
        where_,
    };
    let wrong = kill_everywhere(Some(flaw)).join("\n");
    assert!(wrong.contains(reason), "a store that {how}: {wrong:?}");
}

#[test]
fn catches_a_store_that_confirms_before_saving() {
    catches(
        "confirms before saving",
        "too little: [\n",
        "a change is confirmed and not saved#1",
    );
}

#[test]
fn catches_a_store_that_counts_a_repeated_note_twice() {
    catches(
        "counts a repeated note twice",
        "went 0 to 1 after",
        "a note is passed on",
    );
}

#[test]
fn catches_a_store_that_mentions_a_blob_before_it_is_in_place() {
    let how = "mentions a blob before it is in place";
    catches(how, "is mentioned and not there", "a write is on disk#1");
}

#[test]
fn catches_a_store_that_saves_records_and_their_note_separately() {
    let how = "saves records and their note separately";
    // The store works out most of such a note by itself, as after an older
    // central database was put back. Who asked and what was said is gone.
    let reason = "'inside', 0, 1, 'null', NULL, NULL, 'never'";
    catches(how, reason, "a change is saved without its note");
}

#[test]
fn catches_a_store_that_does_not_mark_a_file_before_changing_it() {
    let how = "does not mark a file before changing it";
    catches(how, "org.db heard", "a change is in its node file");
}

#[test]
fn catches_a_store_that_removes_a_file_before_its_node() {
    let how = "removes a file before its node";
    catches(
        how,
        "nodes with a file are",
        "a file is gone before its node",
    );
}

#[test]
fn catches_a_store_that_logs_a_repeated_line_twice() {
    let how = "logs a repeated line twice";
    catches(how, "is there twice", "lines are in a log");
}

#[test]
fn catches_a_store_that_cleans_up_blobs_that_are_held() {
    let how = "cleans up blobs that are held";
    catches(how, "is mentioned and not there", "a blob is removed");
}

/// Makes the files of a closed store the way version 1 made them. The clean run
/// is from this version, so this takes back what version 2 did.
fn first_version(files: &Files) -> Files {
    let folder = tempfile::tempdir().unwrap();
    unpack(files, folder.path());
    let sql = |path: &Path, sql: &str| {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(sql).unwrap();
    };
    sql(
        &folder.path().join("org.db"),
        "DROP TABLE pictured; ALTER TABLE nodes DROP COLUMN look;
         DROP TABLE about; ALTER TABLE marks DROP COLUMN gone;
         DROP TABLE kept; DROP TABLE points; ALTER TABLE changes DROP COLUMN undo;
         ALTER TABLE changes DROP COLUMN needs;
         ALTER TABLE contents DROP COLUMN away;
         DROP INDEX changes_of_place; DROP INDEX nodes_by_parent;
         ALTER TABLE nodes DROP COLUMN total_now; ALTER TABLE nodes DROP COLUMN total_old;
         ALTER TABLE nodes DROP COLUMN total_trash;
         ALTER TABLE requests DROP COLUMN others;
         DROP INDEX changes_by_user; DROP INDEX changes_by_request;
         ALTER TABLE changes DROP COLUMN only_for; ALTER TABLE changes DROP COLUMN request;
         DROP INDEX nodes_by_name; DROP INDEX nodes_by_kind;
         DROP INDEX nodes_trashed; DROP INDEX nodes_limited;
         ALTER TABLE nodes DROP COLUMN name_key; ALTER TABLE nodes DROP COLUMN trashed;
         ALTER TABLE nodes DROP COLUMN limited; ALTER TABLE nodes DROP COLUMN link;
         ALTER TABLE nodes DROP COLUMN changed_user;
         ALTER TABLE nodes DROP COLUMN changed_through;
         ALTER TABLE nodes DROP COLUMN changed_really;
         CREATE UNIQUE INDEX nodes_by_name ON nodes (parent, name);
         CREATE INDEX nodes_by_kind ON nodes (kind) WHERE own_file = 1;
         DROP TABLE folders; DROP TABLE secrets; DROP TABLE notices; DROP TABLE wakes;
         ALTER TABLE changes DROP COLUMN really;
         ALTER TABLE usage RENAME TO usage_now;
         CREATE TABLE usage (node TEXT NOT NULL, label TEXT NOT NULL, now INTEGER NOT NULL,
           old INTEGER NOT NULL, PRIMARY KEY (node, label)) STRICT, WITHOUT ROWID;
         INSERT INTO usage SELECT node, label, now, old FROM usage_now;
         DROP TABLE usage_now;
         PRAGMA user_version = 1;",
    );
    for (kind, table, more) in [
        (
            "nodes",
            "saves",
            "DROP INDEX changes_by_rev; DROP INDEX changes_by_kind;",
        ),
        (
            "logs",
            "opens",
            "DROP TABLE activity_below; DROP TABLE opens_below;
             ALTER TABLE activity DROP COLUMN through;",
        ),
    ] {
        for (path, _) in files.iter().filter(|(p, _)| p.starts_with(kind)) {
            if path.extension().is_some_and(|e| e == "db") {
                let back = format!(
                    "{more} ALTER TABLE {table} DROP COLUMN really; PRAGMA user_version = 1;"
                );
                sql(&folder.path().join(path), &back);
            }
        }
    }
    std::fs::remove_dir(folder.path().join("folders")).unwrap();
    pack(folder.path())
}

/// The files of a store that version 1 made, after a few steps of the story.
pub fn an_old_store(folder: &Path) {
    unpack(&first_version(&clean().starts[&CHAPTERS[1]]), folder);
}

#[test]
fn the_story_covers_what_it_should() {
    // If someone removes a step, the kill test gets weaker without failing.
    let clean = clean();
    let refused: Vec<_> = clean
        .answers
        .iter()
        .filter(|a| a.starts_with("Err"))
        .collect();
    assert_eq!(refused.len(), 6, "{refused:#?}");
    assert!(refused[0].contains("thing nobody"), "{refused:?}");
    assert!(refused[1].contains("node nowhere"), "{refused:?}");
    assert!(refused[2].contains("node nowhere"), "{refused:?}");
    assert!(
        refused[3].contains("Taken") && refused[3].contains("My brief"),
        "{refused:?}"
    );
    assert!(refused[4].contains("thing nobody"), "{refused:?}");
    assert!(
        refused[5].contains("Stale") && refused[5].contains("current: 5"),
        "{refused:?}"
    );
    assert_eq!(
        clean.answers[20], clean.answers[21],
        "the same request, the same answer"
    );
    let end = clean.files.last().unwrap().join("\n");
    assert!(
        !end.contains("not in the line"),
        "a line keeps only what it mentions"
    );
}

/// An older store is brought up to date when it is opened, and so is each file in
/// it. Dying anywhere in that is no different from any other death.
#[test]
fn an_older_store_is_upgraded_even_if_it_dies() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("clean");
    std::fs::write(&path, serde_json::to_vec(clean()).unwrap()).unwrap();
    // Before the first comment, folder and secret, which version 1 did not have.
    let start = CHAPTERS[1];
    let number = start.to_string();
    let how = [QUICK, (CLEAN, path.to_str().unwrap()), (CHAPTER, &number)];
    let old = first_version(&clean().starts[&start]);
    let begin = || {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        unpack(&old, &folder.path().join("store"));
        folder
    };
    let whole = begin();
    let all = places("store: open", whole.path(), &how);
    let upgrades = all
        .iter()
        .filter(|p| p.starts_with("a file is one version further"));
    assert!(upgrades.count() > 0, "{all:?}");
    run("store: check", whole.path(), &how).unwrap();
    side_by_side(&all, |place| {
        let folder = begin();
        die_at(place, "store: open", folder.path(), &how);
        if let Err(said) = run("store: check", folder.path(), &how) {
            panic!("at {place}: {said}");
        }
    });
}

#[test]
fn a_store_from_a_newer_version_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    unpack(&clean().starts[CHAPTERS.last().unwrap()], folder.path());
    let newer = |file: &str, version: u32| {
        let conn = rusqlite::Connection::open(folder.path().join(file)).unwrap();
        conn.pragma_update(None, "user_version", version).unwrap();
    };
    // One node from a newer version. Everything else still works.
    newer("nodes/list.db", 99);
    let before = std::fs::read(folder.path().join("nodes/list.db")).unwrap();
    let store = Store::open(folder.path()).unwrap();
    let refused = store.record("list", "thing", "b").unwrap_err();
    assert!(
        refused.to_string().contains("nodes/list.db has version 99"),
        "{refused}"
    );
    assert!(!store.children("top", None, 100).unwrap().is_empty());
    drop(store);
    assert!(before == std::fs::read(folder.path().join("nodes/list.db")).unwrap());

    newer("org.db", 99);
    let files = pack(folder.path());
    let refused = Store::open(folder.path()).err().unwrap();
    assert!(
        refused.to_string().contains("org.db has version 99"),
        "{refused}"
    );
    let mut after = pack(folder.path());
    // SQLite makes these two while it looks. They say nothing.
    after.retain(|path, _| files.contains_key(path) || !path.starts_with("org.db"));
    after.remove(Path::new("org.db-wal"));
    after.remove(Path::new("org.db-shm"));
    assert!(files == after, "something was changed");
}

/// Every step that can fail does, one after the other, and everything after it
/// fails too until somebody makes room.
#[test]
fn a_full_disk_confirms_nothing_and_breaks_nothing() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("clean");
    std::fs::write(&path, serde_json::to_vec(clean()).unwrap()).unwrap();
    let numbers: Vec<String> = CHAPTERS.iter().map(usize::to_string).collect();
    let about = |chapter: usize| {
        let clean = (CLEAN, path.to_str().unwrap());
        vec![QUICK, clean, (CHAPTER, &*numbers[chapter])]
    };
    let begin = |chapter: usize| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        unpack(
            &clean().starts[&CHAPTERS[chapter]],
            &folder.path().join("store"),
        );
        folder
    };
    let mut all: Vec<(usize, String)> = Vec::new();
    for chapter in 0..CHAPTERS.len() {
        let folder = begin(chapter);
        let steps = folder.path().join("steps");
        let mut about = about(chapter);
        about.push((faults::STEPS, steps.to_str().unwrap()));
        run("store", folder.path(), &about).unwrap();
        let steps = std::fs::read_to_string(steps).unwrap();
        all.extend(steps.lines().map(|step| (chapter, step.to_owned())));
    }
    assert!(all.len() > 100, "{all:?}");
    side_by_side(&all, |(chapter, step)| {
        let folder = begin(*chapter);
        let mut about = about(*chapter);
        about.push((faults::FULL_AT, step));
        if let Err(said) = run("store: full", folder.path(), &about) {
            panic!("in chapter {chapter} at {step}: {said}");
        }
    });
}

/// The same on a disk that really is full, so the errors come from the system at
/// whatever moment they do. Only a Mac can make a small disk without asking
/// for a password.
#[cfg(target_os = "macos")]
#[test]
fn a_disk_that_is_really_full_breaks_nothing() {
    struct SmallDisk(PathBuf);
    impl SmallDisk {
        fn new(home: &Path, number: usize) -> Self {
            let (image, at) = (
                home.join(format!("{number}.dmg")),
                home.join(format!("disk {number}")),
            );
            std::fs::create_dir(&at).unwrap();
            let hdiutil = |args: &[&str]| {
                let done = std::process::Command::new("hdiutil")
                    .args(args)
                    .output()
                    .unwrap();
                assert!(
                    done.status.success(),
                    "{}",
                    String::from_utf8_lossy(&done.stderr)
                );
            };
            let (image, on) = (image.to_str().unwrap(), at.to_str().unwrap());
            hdiutil(&[
                "create", "-size", "40m", "-fs", "APFS", "-volname", "small", image,
            ]);
            hdiutil(&[
                "attach",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
                on,
                image,
            ]);
            Self(at)
        }
    }
    impl Drop for SmallDisk {
        fn drop(&mut self) {
            let mut detach = std::process::Command::new("hdiutil");
            let _ = detach.args(["detach", "-force"]).arg(&self.0).output();
        }
    }

    let home = super::power::place_for_disks();
    let path = home.path().join("clean");
    std::fs::write(&path, serde_json::to_vec(clean()).unwrap()).unwrap();
    // From nothing at all to more than a chapter needs.
    let spare: Vec<usize> = (0..8)
        .map(|n| n * 12_000)
        .chain((1..9).map(|n| n * 90_000))
        .collect();
    let mut all: Vec<(usize, usize)> = Vec::new();
    for spare in spare {
        all.extend(CHAPTERS.iter().map(|chapter| (*chapter, spare)));
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for number in 0..3 {
            let (home, path, all, next) = (home.path(), &path, &all, &next);
            scope.spawn(move || {
                let disk = SmallDisk::new(home, number);
                let ballast = disk.0.join("ballast");
                while let Some((start, spare)) =
                    all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let folder = disk.0.join("story");
                    unpack(&clean().starts[start], &folder.join("store"));
                    let (start, spare) = (start.to_string(), spare.to_string());
                    let about = [
                        QUICK,
                        (CLEAN, path.to_str().unwrap()),
                        (CHAPTER, &start),
                        (SPARE, &spare),
                        (BALLAST, ballast.to_str().unwrap()),
                    ];
                    if let Err(said) = run("store: full", &folder, &about) {
                        panic!("in chapter {start} with {spare} bytes left: {said}");
                    }
                    std::fs::remove_dir_all(&folder).unwrap();
                    let _ = std::fs::remove_file(&ballast);
                }
            });
        }
    });
}
