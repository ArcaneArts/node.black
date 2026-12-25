//! What happens when the files cannot be read or saved for a while, and when a
//! connection is slow to die.

use nbk_live::{File, Files, Join, Live, Nonsense, Pace, Save, Seat, Trouble, Who};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One file that can be out of reach.
struct One {
    versions: Mutex<Vec<Vec<u8>>>,
    /// Who saved each version after the first.
    by: Mutex<Vec<Vec<String>>>,
    broken: AtomicBool,
    /// Somebody who may not save any more.
    out: Mutex<Option<&'static str>>,
}

impl One {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            versions: Mutex::new(vec![text.into()]),
            by: Mutex::default(),
            broken: AtomicBool::new(false),
            out: Mutex::default(),
        })
    }
    fn works(&self) -> Result<(), Trouble> {
        match self.broken.load(Ordering::SeqCst) {
            true => Err(Trouble::Other("the disk is away".to_owned())),
            false => Ok(()),
        }
    }
    fn text(&self) -> String {
        let versions = self.versions.lock().unwrap();
        String::from_utf8(versions.last().unwrap().clone()).unwrap()
    }
}

struct Lent(Arc<One>);

impl Files for Lent {
    fn read(&self, _: &str) -> Result<File, Trouble> {
        self.0.works()?;
        let versions = self.0.versions.lock().unwrap();
        Ok(File {
            bytes: versions.last().unwrap().clone(),
            revision: i64::try_from(versions.len()).unwrap(),
            by: "claude".to_owned(),
        })
    }
    fn write(&self, _: &str, save: &Save) -> Result<i64, Trouble> {
        self.0.works()?;
        let out = *self.0.out.lock().unwrap();
        if save.by.iter().all(|by| Some(by.as_str()) == out) {
            return Err(Trouble::Refused("not any more".to_owned()));
        }
        let mut versions = self.0.versions.lock().unwrap();
        if i64::try_from(versions.len()).unwrap() != save.base {
            return Err(Trouble::Stale);
        }
        versions.push(save.bytes.clone());
        self.0.by.lock().unwrap().push(save.by.clone());
        Ok(save.base + 1)
    }
}

fn open(files: &Arc<One>, folder: &tempfile::TempDir) -> Live {
    let pace = Pace {
        quiet: Duration::from_millis(20),
        most: Duration::from_millis(60),
        linger: Duration::from_millis(50),
    };
    Live::open(folder.path(), Arc::new(Lent(files.clone())), pace).unwrap()
}

fn sam() -> Who {
    let (id, name) = ("sam".to_owned(), "Sam".to_owned());
    let apart = false;
    Who { id, name, apart }
}

fn first() -> Join {
    serde_json::from_str(r#"{"client":"a","version":0}"#).unwrap()
}

/// Waits for a message of this kind.
fn hear(hears: &Receiver<Value>, kind: &str) -> Value {
    loop {
        let say = hears
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("no {kind} came"));
        if say["type"] == kind {
            return say;
        }
    }
}

#[test]
fn a_version_that_could_not_be_read_comes_later() {
    let folder = tempfile::tempdir().unwrap();
    let files = One::new("one");
    let live = open(&files, &folder);
    let (send, hears) = channel();
    let reply = Box::new(move |text: &Arc<str>| {
        let _ = send.send(serde_json::from_str(text).unwrap());
    });
    let _seat = live.join("page", first(), sam(), true, reply);
    assert_eq!(hear(&hears, "welcome")["text"], "one");
    // An AI saves, and nobody types anything after that.
    files.versions.lock().unwrap().push("one two".into());
    files.broken.store(true, Ordering::SeqCst);
    live.changed("page", 2);
    assert_eq!(hear(&hears, "trouble")["why"], "the disk is away");
    files.broken.store(false, Ordering::SeqCst);
    let updates = hear(&hears, "updates");
    assert_eq!(
        updates["updates"][0]["change"].to_string(),
        r#"[3,[0," two"]]"#
    );
    live.stop();
}

#[test]
fn what_was_typed_waits_until_it_can_be_saved() {
    let folder = tempfile::tempdir().unwrap();
    let files = One::new("one");
    let live = open(&files, &folder);
    let (send, hears) = channel();
    let reply = Box::new(move |text: &Arc<str>| {
        let _ = send.send(serde_json::from_str(text).unwrap());
    });
    let seat = live.join("page", first(), sam(), true, reply);
    hear(&hears, "welcome");
    files.broken.store(true, Ordering::SeqCst);
    seat.ask(r#"{"type":"push","version":0,"changes":[[3,[0," two"]]]}"#)
        .unwrap();
    hear(&hears, "updates");
    hear(&hears, "trouble");
    // The server stops with the disk still away, and is started again later.
    live.stop();
    assert_eq!(files.text(), "one");
    drop(live);
    files.broken.store(false, Ordering::SeqCst);
    let live = open(&files, &folder);
    live.settle("page");
    assert_eq!(files.text(), "one two");
    live.stop();
}

#[test]
fn an_old_connection_of_the_same_editor_is_not_heard_any_more() {
    let folder = tempfile::tempdir().unwrap();
    let files = One::new("one");
    let live = open(&files, &folder);
    let come = || {
        let (send, hears) = channel();
        let reply = Box::new(move |text: &Arc<str>| {
            let _ = send.send(serde_json::from_str(text).unwrap());
        });
        let seat = live.join("page", first(), sam(), true, reply);
        (seat, hears)
    };
    let (old, hears_old) = come();
    hear(&hears_old, "welcome");
    let (new, hears_new) = come();
    assert_eq!(hear(&hears_new, "welcome")["accepted"], 0);
    assert_eq!(hear(&hears_old, "closed")["why"], "stopped");
    // This was on its way when the new connection was made. The editor sends it
    // again there, with what was typed since.
    old.ask(r#"{"type":"push","version":0,"changes":[[3,[0," two"]]]}"#)
        .unwrap();
    new.ask(r#"{"type":"push","version":0,"changes":[[3,[0," two three"]]]}"#)
        .unwrap();
    hear(&hears_new, "updates");
    live.settle("page");
    assert_eq!(files.text(), "one two three");
    drop((old, new));
    live.stop();
}

/// Somebody in the text, and what they hear.
fn come(live: &Live, id: &str, apart: bool) -> (Seat, Receiver<Value>) {
    let (send, hears) = channel();
    let reply = Box::new(move |text: &Arc<str>| {
        let _ = send.send(serde_json::from_str(text).unwrap());
    });
    let who = Who {
        id: id.to_owned(),
        name: id.to_owned(),
        apart,
    };
    let seat = live.join("page", first(), who, true, reply);
    hear(&hears, "welcome");
    (seat, hears)
}

/// Adds a word at the end of a text of this length, once what the same editor
/// sent before was looked at.
fn add(seat: &Seat, version: u64, length: usize, word: &str) {
    let change = format!("[{length},[0,\"{word}\"]]");
    let push = format!(r#"{{"type":"push","version":{version},"changes":[{change}]}}"#);
    for _ in 0..2000 {
        match seat.ask(&push) {
            Err(Nonsense::Early) => std::thread::sleep(Duration::from_millis(5)),
            done => return done.unwrap(),
        }
    }
    panic!("nobody looks at what was sent before");
}

/// Saves only when it has to.
const PATIENT: Pace = Pace {
    quiet: Duration::from_secs(60),
    most: Duration::from_secs(60),
    linger: Duration::from_millis(50),
};

#[test]
fn an_ai_and_a_person_never_share_a_version() {
    let folder = tempfile::tempdir().unwrap();
    let files = One::new("one");
    let live = Live::open(folder.path(), Arc::new(Lent(files.clone())), PATIENT).unwrap();
    let (sam, _sam) = come(&live, "sam", false);
    let (dana, _dana) = come(&live, "dana", false);
    let (claude, _claude) = come(&live, "sam~claude", true);
    // Each of them arrives before the one before was saved. All at once, too.
    add(&sam, 0, 3, " two");
    add(&dana, 1, 7, " three");
    add(&claude, 2, 13, " four");
    add(&claude, 3, 18, " five");
    add(&sam, 4, 23, " six");
    live.settle("page");
    assert_eq!(files.text(), "one two three four five six");
    let by = files.by.lock().unwrap().clone();
    // People who write together share one. That is how it always was.
    let expected: [&[&str]; 3] = [&["sam", "dana"], &["sam~claude"], &["sam"]];
    assert_eq!(by, expected);
    let versions = files.versions.lock().unwrap().clone();
    assert_eq!(versions[1], b"one two three");
    assert_eq!(versions[2], b"one two three four five");
    live.stop();
}

#[test]
fn nobody_waits_for_somebody_who_may_not_save_any_more() {
    let folder = tempfile::tempdir().unwrap();
    let files = One::new("one");
    let live = open(&files, &folder);
    let (sam, hears) = come(&live, "sam", false);
    *files.out.lock().unwrap() = Some("sam");
    add(&sam, 0, 3, " two");
    assert_eq!(hear(&hears, "trouble")["why"], "not any more");
    drop(sam);
    // What Sam typed was taken, so whoever comes next has it and saves it.
    let (dana, hears) = come(&live, "dana", false);
    add(&dana, 1, 7, " three");
    hear(&hears, "saved");
    assert_eq!(files.text(), "one two three");
    drop(dana);
    live.stop();

    // The same if the server stops in between.
    *files.out.lock().unwrap() = Some("dana");
    let live = open(&files, &folder);
    let (dana, hears) = come(&live, "dana", false);
    add(&dana, 0, 13, " four");
    hear(&hears, "trouble");
    drop(dana);
    live.stop();
    drop(live);
    let live = open(&files, &folder);
    let (sam, hears) = come(&live, "sam", false);
    add(&sam, 1, 18, " five");
    hear(&hears, "saved");
    assert_eq!(files.text(), "one two three four five");
    drop(sam);
    live.stop();
}
