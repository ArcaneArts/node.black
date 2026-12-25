//! Stops the server at every step it takes on its disk, before and after it,
//! and starts it again. Every word is in the file once, whatever the moment.

use crate::editor::Editor;
use crate::journal::{Left, Steps};
use crate::{Change, File, Files, Join, Live, Pace, Save, Seat, Trouble, Who, length};
use serde_json::Value;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Files in memory, with every version.
#[derive(Default)]
struct Memory {
    versions: Mutex<Vec<Save>>,
    steps: Steps,
}

impl Memory {
    fn put(&self, save: &Save) -> Result<i64, Trouble> {
        let mut versions = self.versions.lock().unwrap();
        let next = usize::try_from(save.base).unwrap();
        match versions.get(next) {
            Some(old) if old.request == save.request => {}
            Some(_) => return Err(Trouble::Stale),
            None => versions.push(save.clone()),
        }
        Ok(save.base + 1)
    }
    fn text(&self) -> String {
        let versions = self.versions.lock().unwrap();
        String::from_utf8(versions.last().unwrap().bytes.clone()).unwrap()
    }
}

/// The file outlives the server, and its answers do not.
struct Lent(Arc<Memory>);

impl Files for Lent {
    fn read(&self, _: &str) -> Result<File, Trouble> {
        let versions = self.0.versions.lock().unwrap();
        let last = versions.last().unwrap();
        Ok(File {
            bytes: last.bytes.clone(),
            revision: i64::try_from(versions.len()).unwrap(),
            by: last.by.join(","),
        })
    }
    fn write(&self, _: &str, save: &Save) -> Result<i64, Trouble> {
        let mut answer = Err(Trouble::Other("the server is dead".to_owned()));
        let done = self.0.steps.take(|| {
            answer = self.0.put(save);
            Ok(())
        });
        if done.is_ok() {
            answer
        } else {
            Err(Trouble::Other("the server is dead".to_owned()))
        }
    }
}

struct Person {
    editor: Editor,
    seat: Option<Seat>,
    send: Sender<Value>,
    hears: Receiver<Value>,
}

impl Person {
    fn new(client: &str) -> Self {
        let (send, hears) = channel();
        let editor = Editor {
            client: client.to_owned(),
            ..Editor::default()
        };
        Self {
            editor,
            seat: None,
            send,
            hears,
        }
    }
    fn come(&mut self, live: &Live) {
        // Nothing from before counts any more.
        (self.send, self.hears) = channel();
        let join = Join {
            client: self.editor.client.clone(),
            session: self.editor.session.clone(),
            version: self.editor.version,
        };
        let who = Who {
            apart: false,
            id: join.client.clone(),
            name: join.client.clone(),
        };
        let send = self.send.clone();
        let reply = move |text: &Arc<str>| {
            let _ = send.send(serde_json::from_str(text).unwrap());
        };
        self.editor.ready = false;
        self.seat = Some(live.join("page", join, who, true, Box::new(reply)));
    }
    fn write(&mut self, word: &str) {
        let text = self.editor.text();
        let at = text.find("words").map_or(0, |at| length(&text[..at]));
        let change = Change::replace(length(&text), at, at, word);
        self.editor.mine.push(change);
    }
    /// Sends and hears until everything is confirmed. False if the server is
    /// dead.
    fn talk(&mut self) -> bool {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.editor.ready || !self.editor.mine.is_empty() {
            if self.seat.is_none() {
                return false;
            }
            if let (Some(seat), Some(say)) = (&self.seat, self.editor.next()) {
                seat.ask(&say.to_string()).unwrap();
            }
            assert!(Instant::now() < end, "no answer");
            let Ok(say) = self.hears.recv_timeout(Duration::from_secs(20)) else {
                panic!("no answer");
            };
            let closed = say["type"] == "closed";
            if say["type"] != "trouble" {
                self.editor.hear(&say);
            }
            if closed {
                self.seat = None;
                return false;
            }
        }
        true
    }
}

const PACE: Pace = Pace {
    quiet: Duration::from_secs(60),
    most: Duration::from_millis(5),
    linger: Duration::from_millis(1),
};

/// What an AI does: reads the file and saves it with one more word.
fn outside(live: &Live, memory: &Memory, word: &str) {
    live.settle("page");
    let base = i64::try_from(memory.versions.lock().unwrap().len()).unwrap();
    let save = Save {
        bytes: (memory.text() + word).into_bytes(),
        base,
        by: vec!["claude".to_owned()],
        request: word.to_owned(),
    };
    live.changed("page", memory.put(&save).unwrap());
}

/// One afternoon in a text. Returns whether the server lived to the end of it.
fn afternoon(folder: &Path, left: Option<Left>) -> bool {
    let steps = Steps::default();
    let memory = Arc::new(Memory {
        steps: steps.clone(),
        ..Memory::default()
    });
    memory.versions.lock().unwrap().push(Save {
        bytes: b"some words\n".to_vec(),
        base: 0,
        by: vec![],
        request: String::new(),
    });
    *steps.left.lock().unwrap() = left;
    let (mut dana, mut sam) = (Person::new("dana"), Person::new("sam"));
    let live = Live::with(folder, Arc::new(Lent(memory.clone())), PACE, steps.clone()).unwrap();
    let mut words = vec![];
    let mut write = |person: &mut Person, word: &str| {
        person.write(word);
        words.push(word.to_owned());
    };
    dana.come(&live);
    dana.talk();
    write(&mut dana, "<1>");
    dana.talk();
    write(&mut dana, "<2>");
    sam.come(&live);
    sam.talk();
    write(&mut sam, "<3>");
    sam.talk();
    dana.talk();
    outside(&live, &memory, "<ai>");
    write(&mut dana, "<4>");
    dana.talk();
    // Sam closes the laptop in the middle of a word.
    write(&mut sam, "<5>");
    sam.seat = None;
    outside(&live, &memory, "<ai2>");
    write(&mut dana, "<6>");
    dana.talk();
    dana.seat = None;
    live.stop();
    let lived = steps.left.lock().unwrap().is_none_or(|left| left.steps > 0);

    // The next morning.
    *steps.left.lock().unwrap() = None;
    let live = Live::with(folder, Arc::new(Lent(memory.clone())), PACE, steps).unwrap();
    for person in [&mut dana, &mut sam] {
        person.come(&live);
        assert!(person.talk());
    }
    live.settle("page");
    let file = memory.text();
    words.extend(["<ai>".to_owned(), "<ai2>".to_owned()]);
    for word in words {
        assert_eq!(file.matches(&word).count(), 1, "{word} in {file:?}");
    }
    (dana.seat, sam.seat) = (None, None);
    live.stop();
    assert_eq!(memory.text(), file);
    let left = std::fs::read_dir(folder).unwrap().flatten();
    let logs = left.filter(|entry| entry.path().extension().is_some_and(|end| end == "log"));
    assert_eq!(logs.count(), 0, "a journal is left");
    lived
}

/// Four at a time, because most of it is waiting for the disk.
fn at_every_step(done: bool) {
    const AT_ONCE: usize = 4;
    let until_it_lives = |first: usize| {
        let mut steps = first;
        loop {
            let folder = tempfile::tempdir().unwrap();
            println!("dead after {steps} steps, the last one {done}");
            if afternoon(folder.path(), Some(Left { steps, done })) {
                return steps;
            }
            steps += AT_ONCE;
        }
    };
    let last = std::thread::scope(|scope| {
        let all: Vec<_> = (0..AT_ONCE)
            .map(|first| scope.spawn(move || until_it_lives(first)))
            .collect();
        all.into_iter().map(|one| one.join().unwrap()).min()
    });
    assert!(last > Some(12), "only {last:?} steps");
}

#[test]
fn an_ordinary_afternoon() {
    assert!(afternoon(tempfile::tempdir().unwrap().path(), None));
}

#[test]
fn dying_before_any_step_loses_and_doubles_nothing() {
    at_every_step(false);
}

#[test]
fn dying_after_any_step_loses_and_doubles_nothing() {
    at_every_step(true);
}
