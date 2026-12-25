//! What happens when the files cannot be read or saved for a while, and when a
//! connection is slow to die.

use nbk_live::{File, Files, Join, Live, Pace, Save, Trouble, Who};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One file that can be out of reach.
struct One {
    versions: Mutex<Vec<Vec<u8>>>,
    broken: AtomicBool,
}

impl One {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            versions: Mutex::new(vec![text.into()]),
            broken: AtomicBool::new(false),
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
        let mut versions = self.0.versions.lock().unwrap();
        if i64::try_from(versions.len()).unwrap() != save.base {
            return Err(Trouble::Stale);
        }
        versions.push(save.bytes.clone());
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
    Who { id, name }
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
