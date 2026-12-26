//! Tries to make somebody lose what they wrote on a device, or keep what is not
//! theirs any more. Written by somebody who did not write any of the rest.

use super::play::{Play, made};
use super::world::{Line, TOP, World, id};
use crate::cache::hash_of;
use crate::{Device, Ran, Server, Settings, Step};
use nbk_core::op::{self, Answer, Op};
use nbk_core::{Bytes, Contents, Error, Event, NodeId, Request};
use nbk_driver::{Change, Record, Value, json};
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, MutexGuard};

const MAC: usize = 0;
const DANA: usize = 1;
/// Has room for 300 bytes of what it can get again.
const PHONE: usize = 2;

fn create(folder: &NodeId, name: &str, text: Option<&str>) -> Op {
    op::Create {
        r#in: folder.clone().into(),
        id: None,
        name: name.into(),
        kind: None,
        input: Default::default(),
        text: text.map(Into::into),
        blob: None,
        rename: false,
        dated: None,
    }
    .into()
}

fn write(node: &NodeId, text: &str) -> Op {
    op::Write {
        r#ref: node.clone().into(),
        text: Some(text.into()),
        blob: None,
        base: None,
    }
    .into()
}

fn event_with(calendar: &NodeId, file: &str) -> Op {
    let fields = json!({ "title": "Tea", "file": file });
    let record = Record {
        kind: "event".into(),
        id: "e1".into(),
        fields: fields.as_object().cloned().unwrap(),
    };
    op::Merge {
        mine: None,
        r#ref: calendar.clone().into(),
        base: 0,
        changes: vec![Change::Put(record)],
        at: None,
    }
    .into()
}

fn attach(device: &Device, bytes: &str) -> String {
    let upload = Request::from(Op::from(op::Upload { label: None }));
    let bytes = Box::new(Cursor::new(bytes.to_owned().into_bytes()));
    match device.send(upload, bytes).unwrap() {
        Ran::Done(Answer::Upload(blob)) => blob.id,
        other => panic!("{other:?}"),
    }
}

/// Two devices of Sam and one of Dana, all of them up to date.
struct Desk(Play);

impl Desk {
    fn new() -> Self {
        let mut play = Play::new(1);
        play.begin().unwrap();
        Self(play)
    }
    fn device(&mut self, who: usize) -> Device {
        self.0.actors[who].device()
    }
    fn plug(&mut self, who: usize, on: bool) {
        self.0.actors[who].line.plug(on);
    }
    fn world(&self) -> MutexGuard<'_, World> {
        crate::hold(&self.0.world)
    }
    fn run(&mut self, who: usize, op: Op) -> Ran {
        self.device(who).run(Request::from(op)).unwrap()
    }
    fn make(&mut self, who: usize, name: &str, text: Option<&str>) -> NodeId {
        made(self.run(who, create(&id(TOP), name, text))).node
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            for actor in &mut self.0.actors {
                actor.settle().unwrap();
            }
        }
    }
    fn text(&mut self, who: usize, node: &NodeId) -> Result<String, Error> {
        let read = op::Read {
            r#ref: node.clone().into(),
            rev: None,
            blob: None,
            r#as: None,
            from: None,
            to: None,
        };
        match self.device(who).run(Request::from(Op::from(read)))? {
            Ran::Done(Answer::Read(contents)) => Ok(contents.text.unwrap()),
            other => panic!("{other:?}"),
        }
    }
    fn event_files(&self, calendar: &NodeId) -> Vec<Value> {
        let world = self.world();
        let events = world.nodes[calendar].records.values();
        events.map(|(_, fields)| fields["file"].clone()).collect()
    }
}

/// On the phone, without a connection: somebody attaches a photo to an event, and
/// then writes something else. The phone makes room. The photo is nowhere else
/// yet.
#[test]
pub fn a_file_of_a_waiting_event_is_not_cleared() {
    let mut desk = Desk::new();
    let calendar = desk.make(MAC, "days.cal", None);
    let notes = desk.make(MAC, "notes.txt", Some("old"));
    desk.settle();
    desk.plug(PHONE, false);
    // More than the phone has room for, so it matters whether it is needed.
    let photo = "a photo ".repeat(60);
    let device = desk.device(PHONE);
    let file = attach(&device, &photo);
    desk.run(PHONE, event_with(&calendar, &file));
    desk.run(PHONE, write(&notes, &"a long text ".repeat(40)));
    assert!(
        device.it.held(&file).unwrap().is_some(),
        "the only copy of the photo was cleared to make room"
    );
    desk.plug(PHONE, true);
    desk.settle();
    assert_eq!(desk.event_files(&calendar), [json!(file)]);
    assert!(desk.world().blobs.contains_key(&file));
}

/// The same, and the room is needed right after the photo was handed over, before
/// anything mentions it. An app does the two one after the other.
#[test]
pub fn a_file_that_was_just_handed_over_is_not_cleared() {
    let mut desk = Desk::new();
    let calendar = desk.make(MAC, "days.cal", None);
    let notes = desk.make(MAC, "notes.txt", Some("old"));
    desk.settle();
    desk.plug(PHONE, false);
    let device = desk.device(PHONE);
    let file = attach(&device, &"a photo ".repeat(60));
    desk.run(PHONE, write(&notes, &"a long text ".repeat(40)));
    desk.run(PHONE, event_with(&calendar, &file));
    assert!(device.it.held(&file).unwrap().is_some());
    desk.plug(PHONE, true);
    desk.settle();
    assert_eq!(desk.event_files(&calendar), [json!(file)]);
}

/// The way to a server that starts again right before it gets a change to
/// records. What it was sent for that change it only had in memory.
struct Restarts {
    line: Arc<Line>,
    world: Arc<Mutex<World>>,
    once: Mutex<bool>,
}

impl Server for Restarts {
    fn run(&self, request: Request) -> nbk_core::Result<Answer> {
        if matches!(request.op, Op::Merge(_)) && std::mem::take(&mut *self.once.lock().unwrap()) {
            self.world.lock().unwrap().restart();
        }
        self.line.run(request)
    }
    fn send(&self, request: Request, bytes: Bytes) -> nbk_core::Result<Answer> {
        self.line.send(request, bytes)
    }
    fn open(&self, read: op::Read) -> nbk_core::Result<(Contents, Bytes)> {
        self.line.open(read)
    }
    fn watch(
        &self,
        watch: op::Watch,
    ) -> nbk_core::Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        self.line.watch(watch)
    }
}

/// The server starts again between the photo and the event that has it. The
/// device still has both, so it only has to send them again.
#[test]
fn a_server_that_starts_again_does_not_cost_an_event() {
    let mut desk = Desk::new();
    let calendar = desk.make(MAC, "days.cal", None);
    desk.settle();
    let folder = tempfile::tempdir().unwrap();
    let server = Restarts {
        line: Line::new(&desk.0.world, "sam"),
        world: desk.0.world.clone(),
        once: Mutex::new(true),
    };
    let device = Device::open(folder.path(), Arc::new(server), Settings::default()).unwrap();
    let settle = || {
        device.nudge();
        for _ in 0..200 {
            if let Step::Idle(_) = device.step().unwrap() {
                return;
            }
        }
    };
    device.always(&calendar.clone().into(), true).unwrap();
    settle();
    let file = attach(&device, "a photo");
    device
        .run(Request::from(event_with(&calendar, &file)))
        .unwrap();
    settle();
    let notes = device.status().unwrap().notes;
    assert_eq!(desk.event_files(&calendar), [json!(file)], "{notes:#?}");
}

/// Dana may not see the folder any more. What was in it has to go from the disk
/// of the device, and not only from its list.
#[test]
fn contents_go_with_the_access() {
    let mut desk = Desk::new();
    let text = "what Dana may not read any more";
    let plan = desk.make(MAC, "plan.md", Some(text));
    desk.settle();
    assert_eq!(desk.text(DANA, &plan).unwrap(), text);
    desk.world().share(TOP, "dana", None);
    desk.settle();
    let device = desk.device(DANA);
    let hash = hash_of(text.as_bytes());
    let mut left = String::new();
    if let Ok(mut file) = device.it.cache.read(&hash) {
        file.read_to_string(&mut left).unwrap();
    }
    assert_eq!(left, "", "it is still on the disk of Dana's PC");
}

/// What happens after a merge is done on the server, and before the device gets
/// the answer.
type Meanwhile = Box<dyn FnOnce() + Send>;

/// The way to a server whose answer to a merge takes a moment.
struct Slow {
    line: Arc<Line>,
    then: Arc<Mutex<Option<Meanwhile>>>,
}

impl Server for Slow {
    fn run(&self, request: Request) -> nbk_core::Result<Answer> {
        let is_merge = matches!(request.op, Op::Merge(_));
        let answer = self.line.run(request);
        let then = self.then.lock().unwrap().take_if(|_| is_merge);
        if let Some(then) = then {
            then();
        }
        answer
    }
    fn send(&self, request: Request, bytes: Bytes) -> nbk_core::Result<Answer> {
        self.line.send(request, bytes)
    }
    fn open(&self, read: op::Read) -> nbk_core::Result<(Contents, Bytes)> {
        self.line.open(read)
    }
    fn watch(
        &self,
        watch: op::Watch,
    ) -> nbk_core::Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        self.line.watch(watch)
    }
}

fn title(calendar: &NodeId, text: &str) -> Op {
    let fields = json!({ "title": text });
    let record = Record {
        kind: "event".into(),
        id: "e1".into(),
        fields: fields.as_object().cloned().unwrap(),
    };
    op::Merge {
        mine: None,
        r#ref: calendar.clone().into(),
        base: 0,
        changes: vec![Change::Patch(record)],
        at: None,
    }
    .into()
}

fn rest(device: &Device) {
    for _ in 0..200 {
        if let Step::Idle(_) = device.step().unwrap() {
            return;
        }
    }
    panic!("it never comes to rest");
}

/// Sam changes a title. It is done on the server, then Dana changes it again, and
/// another thread of the device hears of that. Only then the answer to Sam's
/// change arrives. What Dana wrote is newer, and has to stay on the screen.
#[test]
pub fn a_late_answer_does_not_hide_what_is_newer() {
    let mut desk = Desk::new();
    let calendar = desk.make(MAC, "days.cal", None);
    desk.settle();
    desk.run(MAC, title(&calendar, "first"));
    desk.settle();
    let folder = tempfile::tempdir().unwrap();
    let then: Arc<Mutex<Option<Meanwhile>>> = Arc::default();
    let server = Slow {
        line: Line::new(&desk.0.world, "sam"),
        then: then.clone(),
    };
    let device = Device::open(folder.path(), Arc::new(server), Settings::default()).unwrap();
    rest(&device);
    device.always(&calendar.clone().into(), true).unwrap();
    rest(&device);

    let (other, dana) = (device.clone(), Line::new(&desk.0.world, "dana"));
    let hers = title(&calendar, "Dana's, and newer");
    let meanwhile = move || {
        dana.run(Request::from(hers)).unwrap();
        // The thread that hears of it. This one still waits for its answer.
        let hears = std::thread::spawn(move || {
            other.nudge();
            rest(&other);
        });
        hears.join().unwrap();
    };
    *then.lock().unwrap() = Some(Box::new(meanwhile));
    device
        .run(Request::from(title(&calendar, "Sam's")))
        .unwrap();
    rest(&device);
    assert!(then.lock().unwrap().is_none());
    for _ in 0..3 {
        device.nudge();
        rest(&device);
    }
    let shown = device
        .it
        .db
        .read(|c| {
            let sql = "SELECT fields FROM records WHERE id = 'e1'";
            Ok(c.query_row(sql, [], |r| r.get::<_, String>(0))?)
        })
        .unwrap();
    let there = desk.world().nodes[&calendar]
        .records
        .values()
        .next()
        .cloned();
    let there = Value::Object(there.unwrap().1).to_string();
    assert_eq!(shown, there, "the device never comes back in step");
}

/// A mail with a file: the app hands the file to the device and then uses an
/// action with it. The server has to get the file.
#[test]
fn an_action_brings_its_files_along() {
    let mut desk = Desk::new();
    let calendar = desk.make(MAC, "days.cal", None);
    desk.settle();
    let device = desk.device(MAC);
    let file = attach(&device, "a file for the action");
    let input = json!({ "file": file });
    let call = op::Call {
        r#ref: calendar.into(),
        action: "tidy".into(),
        on: None,
        input: input.as_object().cloned().unwrap(),
        base: None,
    };
    let _ = device.run(Request::from(Op::from(call)));
    desk.settle();
    assert!(
        desk.world().blobs.contains_key(&file),
        "the action was sent, and its file is still only on the Mac"
    );
}
