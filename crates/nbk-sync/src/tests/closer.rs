//! One promise at a time.

use super::faults::with_flaw;
use super::play::{Actor, Dice, Play, made};
use super::world::{Line, TOP, World, id};
use crate::{Device, Heard, Keep, NoPlace, Note, Ran, Settings, Step};
use nbk_core::op::{self, Answer, Op};
use nbk_core::{Error, Level, NodeId, Request, Target};
use nbk_driver::{Change, Is, Query, Record, Sort, Test, Value, json};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::MutexGuard;

/// Two devices of Sam and one of Dana, all of them up to date.
pub struct Desk(pub Play);

pub const MAC: usize = 0;
pub const DANA: usize = 1;
pub const PHONE: usize = 2;

impl Desk {
    pub fn new() -> Self {
        let mut play = Play::new(1);
        play.begin().unwrap();
        Self(play)
    }
    pub fn on(&mut self, who: usize) -> &mut Actor {
        &mut self.0.actors[who]
    }
    pub fn device(&mut self, who: usize) -> Device {
        self.on(who).device()
    }
    pub fn world(&self) -> MutexGuard<'_, World> {
        crate::hold(&self.0.world)
    }
    pub fn do_it(&mut self, who: usize, op: impl Into<Op>) -> Result<Ran, Error> {
        self.device(who).run(Request::from(op.into()))
    }
    pub fn settle(&mut self) {
        for _ in 0..3 {
            for actor in &mut self.0.actors {
                actor.settle().unwrap();
            }
        }
    }
    /// Makes a file, and gives its ID.
    pub fn file(&mut self, who: usize, folder: &NodeId, name: &str, text: &str) -> NodeId {
        let create = op::Create {
            r#in: folder.clone().into(),
            id: None,
            name: name.into(),
            kind: None,
            input: Default::default(),
            text: Some(text.into()),
            blob: None,
            rename: false,
            dated: None,
        };
        made(self.do_it(who, create).unwrap()).node
    }
    pub fn folder(&mut self, who: usize, folder: &NodeId, name: &str) -> NodeId {
        let create = op::Create {
            r#in: folder.clone().into(),
            id: None,
            name: name.into(),
            kind: Some("folder".into()),
            input: Default::default(),
            text: None,
            blob: None,
            rename: false,
            dated: None,
        };
        made(self.do_it(who, create).unwrap()).node
    }
    pub fn calendar(&mut self, who: usize, name: &str) -> NodeId {
        let create = op::Create {
            r#in: id(TOP).into(),
            id: None,
            name: name.into(),
            kind: None,
            input: Default::default(),
            text: None,
            blob: None,
            rename: false,
            dated: None,
        };
        made(self.do_it(who, create).unwrap()).node
    }
    pub fn write(&mut self, who: usize, node: &NodeId, text: &str) {
        self.try_write(who, node, text, None).unwrap();
    }
    pub fn try_write(
        &mut self,
        who: usize,
        node: &NodeId,
        text: &str,
        base: Option<i64>,
    ) -> Result<Ran, Error> {
        let write = op::Write {
            r#ref: node.clone().into(),
            text: Some(text.into()),
            blob: None,
            base,
        };
        self.do_it(who, write)
    }
    pub fn merge(&mut self, who: usize, node: &NodeId, changes: Vec<Change>) {
        let merge = op::Merge {
            r#ref: node.clone().into(),
            base: 0,
            mine: None,
            changes,
            at: None,
        };
        self.do_it(who, merge).unwrap();
    }
    /// The names in a folder, as a device shows them.
    pub fn names(&mut self, who: usize, folder: &NodeId) -> Vec<String> {
        let list = op::List {
            r#ref: folder.clone().into(),
            after: None,
            limit: None,
        };
        match self.do_it(who, list).unwrap() {
            Ran::Done(Answer::List(page)) => page.items.into_iter().map(|e| e.name).collect(),
            other => panic!("{other:?}"),
        }
    }
    pub fn text(&mut self, who: usize, path: &str) -> Result<String, Error> {
        let read = op::Read {
            r#ref: path.parse().unwrap(),
            rev: None,
            blob: None,
            r#as: None,
            from: None,
            to: None,
        };
        match self.do_it(who, read)? {
            Ran::Done(Answer::Read(contents)) => Ok(contents.text.unwrap()),
            other => panic!("{other:?}"),
        }
    }
    pub fn events(&mut self, who: usize, calendar: &NodeId) -> Vec<Record> {
        let query = op::Records {
            r#ref: calendar.clone().into(),
            query: Query::of("event", 100),
        };
        match self.do_it(who, query).unwrap() {
            Ran::Done(Answer::Records(found)) => found.items,
            other => panic!("{other:?}"),
        }
    }
    pub fn notes(&mut self, who: usize) -> Vec<Note> {
        let notes = self.device(who).status().unwrap().notes;
        notes.into_iter().map(|(_, note)| note).collect()
    }
}

pub fn event(id: &str, title: &str) -> Change {
    Change::Put(Record::new("event", id).with("title", title))
}

/// The same question gets the same answer here and on the server, because both
/// do what the contract says.
#[test]
fn queries_are_answered_as_the_contract_says() {
    let mut desk = Desk::new();
    let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
    let mut dice = Dice::new(3);
    let values = [
        Value::Null,
        json!(1),
        json!(1.0),
        json!(2),
        json!(-3),
        json!("a"),
        json!("B"),
        json!("b"),
        json!("ab"),
        json!(true),
        json!(["a", 1]),
    ];
    let mut all = Vec::new();
    for n in 0..60 {
        let mut record = Record::new("event", format!("e{n:02}"));
        for field in ["title", "start", "place"] {
            let value = dice.pick(&values).unwrap().clone();
            if !value.is_null() {
                record = record.with(field, value);
            }
        }
        all.push(record);
    }
    desk.merge(
        MAC,
        &calendar,
        all.iter().cloned().map(Change::Put).collect(),
    );
    // One was removed here, and nobody may find it.
    let kind = "event".to_owned();
    let gone = all.pop().unwrap().id;
    desk.merge(MAC, &calendar, vec![Change::Remove { kind, id: gone }]);

    let fields = ["title", "start", "place", "@id"];
    let is = [
        Is::Equal,
        Is::Not,
        Is::OneOf,
        Is::Below,
        Is::AtLeast,
        Is::Has,
        Is::Missing,
        Is::There,
    ];
    for _ in 0..400 {
        let mut query = Query::of("event", 1 + dice.below(70));
        for _ in 0..dice.below(3) {
            let mut test = || {
                let how = *dice.pick(&is).unwrap();
                let value = match how {
                    Is::OneOf => json!([dice.pick(&values), dice.pick(&values)]),
                    _ => dice.pick(&values).unwrap().clone(),
                };
                Test::only(dice.pick(&fields).unwrap(), how, value)
            };
            let (a, b) = (test(), test());
            query = query.test(match dice.below(4) {
                0 => Test::any(vec![a, b]),
                1 => Test::None { none: vec![a] },
                2 => Test::All { all: vec![a, b] },
                _ => a,
            });
        }
        for _ in 0..dice.below(3) {
            query.sort.push(Sort {
                field: dice.pick(&fields).unwrap().to_string(),
                down: dice.often(50),
                empty_last: dice.often(50),
            });
        }
        if dice.often(30) {
            query.after = Some(query.place(dice.pick(&all).unwrap()));
        }
        let mut right: Vec<_> = all.iter().filter(|r| query.holds(r)).collect();
        let place = |r: &Record| query.place(r);
        right.sort_by(|a, b| query.order(&place(a), &place(b)));
        if let Some(after) = &query.after {
            right.retain(|r| query.order(&place(r), after).is_gt());
        }
        let count = right.len();
        right.truncate(query.limit);
        let ask = op::Records {
            r#ref: calendar.clone().into(),
            query: query.clone(),
        };
        let Ran::Done(Answer::Records(found)) = desk.do_it(MAC, ask).unwrap() else {
            panic!("records were something else");
        };
        assert_eq!(found.items.iter().collect::<Vec<_>>(), right, "{query:?}");
        assert_eq!(found.more, count > query.limit, "{query:?}");
        let tally = op::CountRecords {
            r#ref: calendar.clone().into(),
            query: Query {
                after: None,
                ..query.clone()
            },
            by: None,
            sums: vec![],
        };
        let Ran::Done(Answer::CountRecords(counted)) = desk.do_it(MAC, tally).unwrap() else {
            panic!("a count was something else");
        };
        let all = all.iter().filter(|r| query.holds(r)).count() as u64;
        assert_eq!(counted[0].count, all, "{query:?}");
    }
}

/// Without a connection everything that was kept can be used and changed, and
/// that is still so after the app was killed.
#[test]
fn a_change_shows_at_once_and_waits_its_turn() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    let plan = desk.file(MAC, &folder, "plan.md", "one");
    let calendar = desk.file(MAC, &folder, "team.cal", "");
    desk.settle();

    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "two");
    desk.file(MAC, &folder, "new.md", "brand new");
    desk.merge(MAC, &calendar, vec![event("e1", "Standup")]);
    let rename = op::Move {
        r#ref: plan.clone().into(),
        to: None,
        name: Some("Plan B.md".into()),
        base: None,
        rename: false,
    };
    desk.do_it(MAC, rename).unwrap();
    let look = |desk: &mut Desk| {
        assert_eq!(
            desk.names(MAC, &folder),
            ["new.md", "Plan B.md", "team.cal"]
        );
        assert_eq!(desk.text(MAC, "/work/Plan B.md").unwrap(), "two");
        assert_eq!(desk.text(MAC, "/work/new.md").unwrap(), "brand new");
        assert_eq!(desk.events(MAC, &calendar)[0].text("title"), "Standup");
    };
    look(&mut desk);
    desk.on(MAC).step().unwrap();
    desk.on(MAC).end();
    look(&mut desk);
    let status = desk.device(MAC).status().unwrap();
    assert_eq!((status.waiting, status.online), (4, false));
    assert!(desk.device(MAC).waits(&plan).unwrap());
    assert_eq!(desk.text(DANA, "/work/plan.md").unwrap(), "one");

    desk.on(MAC).line.plug(true);
    desk.settle();
    look(&mut desk);
    assert_eq!(desk.device(MAC).status().unwrap().waiting, 0);
    assert!(!desk.device(MAC).waits(&plan).unwrap());
    assert_eq!(desk.text(DANA, "/work/Plan B.md").unwrap(), "two");
    assert_eq!(desk.events(DANA, &calendar)[0].text("title"), "Standup");
}

/// Two people wrote in the same file while apart.
/// The phone has only looked at the top. It never opened the folders there, and still
/// draws them full or empty as they are.
#[test]
fn a_folder_that_was_never_opened_here_says_whether_it_is_empty() {
    let mut desk = Desk::new();
    let boats = desk.folder(MAC, &id(TOP), "boats");
    let other = desk.folder(MAC, &id(TOP), "other");
    desk.settle();
    let full = |desk: &mut Desk, who: usize| {
        let list = op::List {
            r#ref: id(TOP).into(),
            after: None,
            limit: None,
        };
        let Ran::Done(Answer::List(page)) = desk.do_it(who, list).unwrap() else {
            panic!("another answer");
        };
        let of = |id: &NodeId| {
            let found = page.items.iter().find(|entry| entry.r#ref.node == *id);
            found.unwrap().filled.unwrap()
        };
        (of(&boats), of(&other))
    };
    assert_eq!(full(&mut desk, PHONE), (false, false));
    let file = desk.file(MAC, &boats, "a.md", "one");
    // Whoever makes something sees that at once, and the others when they hear of it.
    assert_eq!(full(&mut desk, MAC), (true, false));
    desk.settle();
    assert_eq!(full(&mut desk, PHONE), (true, false));
    let to = op::Move {
        r#ref: file.clone().into(),
        to: Some(other.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(MAC, to).unwrap();
    desk.settle();
    assert_eq!(full(&mut desk, PHONE), (false, true));
    let trash = op::Trash {
        r#ref: file.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.settle();
    for who in [MAC, DANA, PHONE] {
        assert_eq!(full(&mut desk, who), (false, false), "{who}");
    }
}

#[test]
fn both_versions_are_there_with_names_that_say_whose() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "from the Mac");
    desk.write(MAC, &plan, "from the Mac, better");
    desk.write(DANA, &plan, "from Dana");
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(
            desk.names(who, &id(TOP)),
            ["plan (from Sam's Mac).md", "plan.md"]
        );
        assert_eq!(desk.text(who, "/plan.md").unwrap(), "from Dana");
        let theirs = desk.text(who, "/plan (from Sam's Mac).md").unwrap();
        assert_eq!(theirs, "from the Mac, better");
    }
    let notes = desk.notes(MAC);
    assert!(
        matches!(&notes[..], [Note::BothKept { name, fresh, .. }]
            if name == "plan.md" && fresh == "plan (from Sam's Mac).md"),
        "{notes:?}"
    );
    // The version in between is in the history of the second one.
    let world = desk.world();
    let copy = world.child(&id(TOP), "plan (from Sam's Mac).md").unwrap();
    assert_eq!(world.nodes[&copy].versions.len(), 2);
}

/// An editor that was open while a newer version arrived does not overwrite it.
/// Something passes by on the server under a name that the next one in the line wants.
/// Here it is called something else by then, and it only gets that name after the next
/// one went out.
#[test]
fn a_name_that_only_the_server_has_is_taken_too() {
    let mut desk = Desk::new();
    desk.on(MAC).line.plug(false);
    let rename = |desk: &mut Desk, node: NodeId, name: &str| {
        let away = op::Move {
            r#ref: node.into(),
            to: None,
            name: Some(name.into()),
            base: None,
            rename: false,
        };
        desk.do_it(MAC, away).unwrap();
    };
    let first = desk.file(MAC, &id(TOP), "plan.md", "first");
    let second = desk.file(MAC, &id(TOP), "plan (from Sam's Mac).md", "second");
    rename(&mut desk, second, "b.md");
    rename(&mut desk, first, "a.md");
    desk.file(DANA, &id(TOP), "plan.md", "Dana's");
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    let status = desk.device(MAC).status().unwrap();
    assert_eq!((status.waiting, status.stuck), (0, vec![]));
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["a.md", "b.md", "plan.md"]);
    }
    for (at, text) in [
        ("/a.md", "first"),
        ("/b.md", "second"),
        ("/plan.md", "Dana's"),
    ] {
        assert_eq!(desk.text(DANA, at).unwrap(), text);
    }
}

/// Something that is closed to us has the name. We know which folder it is in, although
/// the server does not say it for things like that.
#[test]
fn a_closed_thing_keeps_its_name() {
    let mut desk = Desk::new();
    desk.on(MAC).line.plug(false);
    let ours = desk.file(MAC, &id(TOP), "plan (from Sam's Mac).md", "ours");
    let away = op::Move {
        r#ref: ours.into(),
        to: None,
        name: Some("mine.md".into()),
        base: None,
        rename: false,
    };
    desk.do_it(MAC, away).unwrap();
    let closed = desk.folder(DANA, &id(TOP), "plan (from Sam's Mac).md");
    desk.on(DANA).settle().unwrap();
    desk.world().limit(&closed, true);
    desk.on(MAC).line.plug(true);
    desk.settle();
    let status = desk.device(MAC).status().unwrap();
    assert_eq!((status.waiting, status.stuck), (0, vec![]));
    let names = ["mine.md", "plan (from Sam's Mac).md"];
    assert_eq!(desk.names(MAC, &id(TOP)), names);
    assert_eq!(desk.text(DANA, "/mine.md").unwrap(), "ours");
}

/// Somebody threw a folder away without a connection, and may not do that by now. There
/// were things in it that they had not seen, with names that it has here as well.
#[test]
fn a_folder_that_comes_back_has_every_name_once() {
    let mut desk = Desk::new();
    desk.on(DANA).line.plug(false);
    let work = desk.folder(MAC, &id(TOP), "work");
    desk.on(MAC).settle().unwrap();
    // Dana hears of the folder, and of nothing in it.
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    for _ in 0..20 {
        if desk.names(DANA, &id(TOP)).is_empty() {
            desk.on(DANA).step().unwrap();
        }
    }
    assert_eq!(desk.names(DANA, &id(TOP)), ["work"]);
    desk.on(DANA).line.plug(false);
    desk.file(MAC, &work, "plan.md", "Sam's");
    let docs = desk.folder(MAC, &work, "docs");
    desk.file(MAC, &docs, "plan.md", "Sam's, further in");
    desk.on(MAC).settle().unwrap();
    desk.file(DANA, &work, "Plan.md", "Dana's");
    let ours = desk.folder(DANA, &work, "Docs");
    desk.file(DANA, &ours, "Plan.md", "Dana's, further in");
    let trash = op::Trash {
        r#ref: work.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    desk.settle();
    let ours = "Plan (from Dana's PC).md";
    assert_eq!(desk.names(DANA, &work), ["docs", ours, "plan.md"]);
    assert_eq!(desk.names(DANA, &docs), [ours, "plan.md"]);
    assert_eq!(desk.text(DANA, "/work/plan.md").unwrap(), "Sam's");
    let read = desk.text(DANA, &format!("/work/docs/{ours}"));
    assert_eq!(read.unwrap(), "Dana's, further in");
}

/// A file was changed and thrown away, and a new one got its name. The change is
/// refused, so the old one is there again.
#[test]
fn a_file_that_comes_back_does_not_share_its_name() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "Sam's");
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.write(DANA, &plan, "Dana's");
    let trash = op::Trash {
        r#ref: plan.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.file(DANA, &id(TOP), "plan.md", "Dana's new one");
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    desk.settle();
    let names = desk.names(DANA, &id(TOP));
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "Sam's");
    let new = names.iter().find(|name| *name != "plan.md").unwrap();
    let new = desk.text(DANA, &format!("/{new}"));
    assert_eq!(new.unwrap(), "Dana's new one");
}

/// Something new was moved into a folder that is closed to us by now, so it is back
/// where it was made. Somebody else put something there meanwhile.
#[test]
fn what_is_back_where_it_was_made_does_not_share_its_name() {
    let mut desk = Desk::new();
    let closed = desk.folder(MAC, &id(TOP), "closed");
    desk.settle();
    desk.on(DANA).line.plug(false);
    // This is the first to go out, and tells Dana's device that the folder is closed.
    desk.file(DANA, &closed, "notes.md", "Dana's notes");
    let ours = desk.file(DANA, &id(TOP), "plan.md", "Dana's");
    let away = op::Move {
        r#ref: ours.into(),
        to: Some(closed.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, away).unwrap();
    desk.file(MAC, &id(TOP), "plan.md", "Sam's");
    desk.on(MAC).settle().unwrap();
    {
        let mut world = desk.world();
        world.limit(&closed, true);
        world.share(TOP, "dana", Some(Level::Read));
    }
    desk.on(DANA).line.plug(true);
    desk.settle();
    let ours = "plan (from Dana's PC).md";
    assert_eq!(desk.names(DANA, &id(TOP)), ["closed", ours, "plan.md"]);
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "Sam's");
    let read = desk.text(DANA, &format!("/{ours}"));
    assert_eq!(read.unwrap(), "Dana's");
}

/// Somebody wrote a file more than once without a connection, and others threw its
/// folder away. It is one file again, with everything that was written, and not one for
/// each time.
#[test]
fn a_rescued_file_is_there_once_with_all_its_versions() {
    let mut desk = Desk::new();
    let work = desk.folder(MAC, &id(TOP), "work");
    let plan = desk.file(MAC, &work, "plan.md", "one");
    desk.settle();
    desk.text(DANA, "/work/plan.md").unwrap();
    desk.settle();
    desk.on(DANA).line.plug(false);
    for text in ["two", "three", "four"] {
        desk.write(DANA, &plan, text);
        // Something else in between, so each is a change of its own.
        desk.file(DANA, &id(TOP), &format!("{text}.md"), text);
    }
    let trash = op::Trash {
        r#ref: work.into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        let names = ["four.md", "three.md", "two.md", "work"];
        assert_eq!(desk.names(who, &id(TOP)), names);
        assert_eq!(desk.text(who, "/work/plan.md").unwrap(), "four");
    }
    let world = desk.world();
    let work = world.child(&id(TOP), "work").unwrap();
    let inside = world
        .nodes
        .values()
        .filter(|node| node.parent.as_ref() == Some(&work));
    let versions: Vec<_> = inside.map(|node| node.versions.len()).collect();
    assert_eq!(versions, [3], "one file with three versions");
}

/// What the server does not take is not on its way, and neither is what is in it. So
/// whoever waits for the end of it does not wait for ever.
#[test]
fn what_cannot_go_out_is_not_waited_for() {
    let mut desk = Desk::new();
    desk.on(DANA).line.plug(false);
    let mine = desk.folder(DANA, &id(TOP), "mine");
    desk.file(DANA, &mine, "plan.md", "Dana's");
    let old = desk.file(DANA, &id(TOP), "old.md", "nobody needs this");
    let trash = op::Trash {
        r#ref: old.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    desk.settle();
    let status = desk.device(DANA).status().unwrap();
    let stuck: Vec<_> = status.stuck.iter().map(|one| &*one.name).collect();
    assert_eq!((status.waiting, stuck), (0, vec!["mine"]));
    assert_eq!(desk.names(DANA, &id(TOP)), ["mine"]);
    assert_eq!(desk.text(DANA, "/mine/plan.md").unwrap(), "Dana's");
    // What was thrown away is nowhere on the server, so it can still be had here.
    let kept = |note: &(i64, Note)| matches!(&note.1, Note::Kept { name, .. } if name == "/old.md");
    assert!(status.notes.iter().any(kept), "{:?}", status.notes);
    // Once Dana may, it all goes out.
    desk.world().share(TOP, "dana", Some(Level::Write));
    desk.settle();
    let status = desk.device(DANA).status().unwrap();
    assert_eq!((status.waiting, status.stuck), (0, vec![]));
    assert_eq!(desk.text(MAC, "/mine/plan.md").unwrap(), "Dana's");
    assert_eq!(desk.names(MAC, &id(TOP)), ["mine"]);
}

/// A new folder was thrown away before the server heard of it, and others threw away the
/// folder it was in. A new file in it is kept, and something that was moved into it is
/// back where it was, with what was written to it.
#[test]
fn nothing_is_left_of_a_folder_that_never_got_away() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    let new = desk.folder(DANA, &docs, "new");
    desk.file(DANA, &new, "notes.md", "Dana's notes");
    let into = op::Move {
        r#ref: plan.clone().into(),
        to: Some(new.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, into).unwrap();
    desk.write(DANA, &plan, "two");
    let trash = |node: NodeId| op::Trash {
        r#ref: node.into(),
        base: None,
    };
    desk.do_it(DANA, trash(new)).unwrap();
    desk.do_it(MAC, trash(docs)).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    let status = desk.device(DANA).status().unwrap();
    assert_eq!((status.waiting, status.stuck), (0, vec![]));
    let kept = |note: &(i64, Note)| matches!(&note.1, Note::Kept { name, .. } if name.ends_with("notes.md"));
    assert!(status.notes.iter().any(kept), "{:?}", status.notes);
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["plan.md"]);
        assert_eq!(desk.text(who, "/plan.md").unwrap(), "two");
    }
}

/// The server made two folders of ours, and the connection ended before we heard so.
/// Then we were cut off for a while. What others put in one comes here, and the one that
/// they threw away is not here any more.
#[test]
fn a_folder_of_ours_is_looked_at_after_we_were_cut_off() {
    let mut desk = Desk::new();
    desk.on(DANA).line.plug(false);
    let work = desk.folder(DANA, &id(TOP), "work");
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    // It asks for news, and then sends the folder.
    desk.on(DANA).line.breaks_in(1, true);
    for _ in 0..3 {
        desk.on(DANA).step().unwrap();
    }
    assert!(desk.world().nodes.contains_key(&work));
    assert_eq!(desk.device(DANA).status().unwrap().waiting, 1);
    let old = desk.folder(DANA, &id(TOP), "old");
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    desk.on(DANA).line.breaks_in(2, true);
    for _ in 0..4 {
        desk.on(DANA).step().unwrap();
    }
    assert!(desk.world().nodes.contains_key(&old));
    desk.on(MAC).settle().unwrap();
    desk.file(MAC, &work, "plan.md", "Sam's");
    let trash = op::Trash {
        r#ref: old.into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.on(DANA).line.cut_off(true);
    desk.on(DANA).settle().unwrap();
    desk.on(DANA).line.cut_off(false);
    desk.settle();
    assert_eq!(desk.names(DANA, &id(TOP)), ["work"]);
    assert_eq!(desk.names(DANA, &work), ["plan.md"]);
    assert_eq!(desk.text(DANA, "/work/plan.md").unwrap(), "Sam's");
}

/// The phone knows already that a folder is closed when such an answer arrives. Once it
/// asks for the folder again, it asks for what is supposed to be in there as well.
#[test]
fn a_late_answer_does_not_last_in_a_closed_folder() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    desk.settle();
    for folder in [&id(TOP), &docs] {
        desk.names(PHONE, folder);
        desk.settle();
    }
    let known = |c: &_| crate::nodes::find(c, &plan);
    let device = desk.device(PHONE);
    let late = device.it.db.read(known).unwrap().unwrap().told.unwrap();
    desk.world().limit(&docs, true);
    desk.settle();
    assert_eq!(device.it.db.read(known).unwrap(), None);
    let here = device.it.here();
    let tell = |tx: &crate::db::Tx<'_>| {
        crate::hear::tell(tx, &here, late.clone(), crate::hear::From::Others)
    };
    device.it.note(tell).unwrap();
    assert!(device.it.db.read(known).unwrap().is_some());
    device.it.check(&docs).unwrap();
    desk.settle();
    assert_eq!(device.it.db.read(known).unwrap(), None);
}

/// Dana takes a folder out of another one, puts something else into it that was in a third
/// one, and throws that away. Others threw away the one that the first was in. So it is
/// made anew, and what was put into it does not go with the third.
#[test]
fn a_folder_waits_for_what_goes_into_a_new_one() {
    let mut desk = Desk::new();
    let outer = desk.folder(MAC, &id(TOP), "outer");
    let work = desk.folder(MAC, &outer, "work");
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    let to = |node: &NodeId, to: NodeId| op::Move {
        r#ref: node.clone().into(),
        to: Some(to.into()),
        name: None,
        base: None,
        rename: false,
    };
    let trash = |node: NodeId| op::Trash {
        r#ref: node.into(),
        base: None,
    };
    desk.do_it(DANA, to(&work, id(TOP))).unwrap();
    desk.do_it(DANA, to(&plan, work)).unwrap();
    desk.do_it(DANA, trash(docs)).unwrap();
    desk.do_it(MAC, trash(outer)).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    assert!(!desk.world().is_trashed(&plan));
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["work"]);
        assert_eq!(desk.text(who, "/work/plan.md").unwrap(), "one");
    }
}

/// Dana renames a folder, and the answer gets lost. Somebody else gives it another name,
/// and Dana makes something with that very name. Once the answer from before is there, the
/// folder has the name that it got last, and Dana's new file steps aside.
#[test]
fn a_name_from_others_counts_once_ours_was_sent() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    desk.settle();
    let name = |name: &str| op::Move {
        r#ref: docs.clone().into(),
        to: None,
        name: Some(name.into()),
        base: None,
        rename: false,
    };
    desk.on(DANA).line.plug(false);
    desk.do_it(DANA, name("ours")).unwrap();
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    desk.on(DANA).step().unwrap();
    desk.on(DANA).line.breaks_in(0, true);
    desk.on(DANA).step().unwrap();
    desk.on(MAC).settle().unwrap();
    assert_eq!(desk.names(MAC, &id(TOP)), ["ours"]);
    desk.do_it(MAC, name("theirs")).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.file(DANA, &id(TOP), "theirs", "Dana's");
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    for _ in 0..200 {
        let more = desk.on(DANA).step().unwrap();
        assert_eq!(desk.on(DANA).twice(), None);
        if !more {
            break;
        }
    }
    desk.settle();
    let names = ["theirs", "theirs (from Dana's PC)"];
    assert_eq!(desk.names(DANA, &id(TOP)), names);
}

/// Dana moves something, and the answer gets lost. Then Sam moves it on.
fn moved_on(desk: &mut Desk, node: &NodeId, dana: &NodeId, sam: &NodeId) {
    let to = |to: &NodeId| op::Move {
        r#ref: node.clone().into(),
        to: Some(to.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.on(DANA).line.plug(false);
    desk.do_it(DANA, to(dana)).unwrap();
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    desk.on(DANA).step().unwrap();
    desk.on(DANA).line.breaks_in(0, true);
    desk.on(DANA).step().unwrap();
    desk.on(MAC).settle().unwrap();
    desk.do_it(MAC, to(sam)).unwrap();
    desk.on(MAC).settle().unwrap();
}

/// Dana moves a file out of a folder, and the answer gets lost. Sam moves it into another
/// folder, and Dana, who does not know of that, throws that one away. The file stays, and
/// so does the folder that Sam put it in.
#[test]
fn what_others_moved_on_stays_when_its_folder_goes() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let old = desk.folder(MAC, &id(TOP), "old");
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    desk.settle();
    moved_on(&mut desk, &plan, &id(TOP), &old);
    let trash = op::Trash {
        r#ref: old.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    assert!(!desk.world().is_trashed(&plan));
    for who in [MAC, DANA] {
        assert_eq!(desk.text(who, "/old/plan.md").unwrap(), "one");
    }
}

/// The same with a folder, and Dana moves the one that Sam put it in into it. Neither ends
/// up inside the other on the way.
#[test]
fn what_others_moved_on_is_never_inside_itself() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let old = desk.folder(MAC, &id(TOP), "old");
    let work = desk.folder(MAC, &docs, "work");
    desk.settle();
    moved_on(&mut desk, &work, &id(TOP), &old);
    let into = op::Move {
        r#ref: old.clone().into(),
        to: Some(work.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, into).unwrap();
    desk.on(DANA).line.plug(true);
    desk.device(DANA).nudge();
    for _ in 0..200 {
        let more = desk.on(DANA).step().unwrap();
        let top = desk.names(DANA, &id(TOP));
        assert!(top == ["docs", "old"] || top == ["docs", "work"], "{top:?}");
        if !more {
            break;
        }
    }
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["docs", "old"]);
        assert_eq!(desk.names(who, &old), ["work"]);
    }
}

/// On the phone, Sam moves a file from one folder to another and throws that one away.
/// Others threw away both. The phone hears of the first, forgets it, and only then hears
/// of the second. The file is in the trash, and the phone does not go on showing it.
#[test]
fn what_is_back_in_a_folder_that_is_gone_is_gone_as_well() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let work = desk.folder(MAC, &id(TOP), "work");
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    desk.settle();
    for folder in [&id(TOP), &docs, &work] {
        desk.names(PHONE, folder);
        desk.settle();
    }
    desk.on(PHONE).line.plug(false);
    let on = op::Move {
        r#ref: plan.clone().into(),
        to: Some(work.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    let trash = |node: &NodeId| op::Trash {
        r#ref: node.clone().into(),
        base: None,
    };
    desk.do_it(PHONE, on).unwrap();
    desk.do_it(PHONE, trash(&work)).unwrap();
    desk.do_it(MAC, trash(&docs)).unwrap();
    // More than what the server says at once.
    for n in 0..5 {
        desk.file(MAC, &id(TOP), &format!("{n}.md"), "more");
    }
    desk.do_it(MAC, trash(&work)).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(PHONE).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    let live = |c: &_| crate::nodes::is_live(c, &plan);
    assert!(!desk.device(PHONE).it.db.read(live).unwrap());
}

/// Somebody else moved a folder into one that we do not know, and threw that away. So
/// there is no place for what is new in it. All of that is in the notes, and nothing
/// waits for ever.
#[test]
fn nothing_new_is_left_behind_in_a_folder_that_was_set_aside() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    desk.settle();
    desk.on(MAC).line.plug(false);
    let new = desk.folder(MAC, &docs, "new");
    desk.file(MAC, &new, "plan.md", "Sam's");
    let other = desk.folder(DANA, &id(TOP), "other");
    let into = op::Move {
        r#ref: docs.into(),
        to: Some(other.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, into).unwrap();
    let trash = op::Trash {
        r#ref: other.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    let status = desk.device(MAC).status().unwrap();
    assert_eq!((status.waiting, status.stuck), (0, vec![]));
}

/// Sam made a folder in another one, took it out, and put that other one into it. Others
/// threw away the folder that it was in before. So it is made anew, and the two do not
/// wait for each other.
#[test]
fn two_new_folders_do_not_wait_for_each_other() {
    let mut desk = Desk::new();
    let outer = desk.folder(MAC, &id(TOP), "outer");
    let docs = desk.folder(MAC, &outer, "docs");
    desk.file(MAC, &docs, "plan.md", "Sam's");
    desk.settle();
    desk.on(MAC).line.plug(false);
    let new = desk.folder(MAC, &docs, "new");
    let to = |node: &NodeId, to: NodeId| op::Move {
        r#ref: node.clone().into(),
        to: Some(to.into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(MAC, to(&new, id(TOP))).unwrap();
    desk.do_it(MAC, to(&docs, new)).unwrap();
    let trash = op::Trash {
        r#ref: outer.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    for who in [MAC, DANA] {
        let plan = desk.text(who, "/new/docs/plan.md");
        assert_eq!(plan.unwrap(), "Sam's");
    }
}

/// Sam renames a file on the phone, and the answer gets lost. By the time that it is sent
/// again, the file is in a folder that is closed to Sam. The server only repeats what it
/// said at first, and the phone does not go on showing the file because of that.
#[test]
fn an_answer_from_before_opens_nothing() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    assert_eq!(desk.names(PHONE, &id(TOP)), ["plan.md"]);
    desk.settle();
    desk.on(PHONE).line.plug(false);
    let to = |to: Option<&NodeId>, name: Option<&str>| op::Move {
        r#ref: plan.clone().into(),
        to: to.map(|to| to.clone().into()),
        name: name.map(Into::into),
        base: None,
        rename: false,
    };
    desk.do_it(PHONE, to(None, Some("new.md"))).unwrap();
    desk.on(PHONE).line.plug(true);
    desk.device(PHONE).nudge();
    // The phone hears that there is nothing new, and a moment later there is.
    desk.on(PHONE).step().unwrap();
    let work = desk.folder(MAC, &id(TOP), "work");
    desk.do_it(MAC, to(Some(&work), None)).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(PHONE).line.breaks_in(0, true);
    desk.on(PHONE).step().unwrap();
    desk.world().limit(&work, true);
    desk.on(PHONE).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    assert!(desk.text(PHONE, "/work/new.md").is_err());
    let known = |c: &_| crate::nodes::find(c, &plan);
    assert_eq!(desk.device(PHONE).it.db.read(known).unwrap(), None);
}

/// Somebody threw a folder away before their device had looked into it. That means
/// everything in it, seen or not. Only after the server was put back is it different,
/// see `what_is_new_in_a_folder_that_was_never_opened_is_not_thrown_away`.
#[test]
fn a_folder_that_was_never_opened_goes_with_everything_in_it() {
    let mut desk = Desk::new();
    let work = desk.folder(PHONE, &id(TOP), "work");
    desk.file(PHONE, &work, "plan.md", "one");
    desk.on(PHONE).settle().unwrap();
    // The Mac hears of the folder, and is about to look into it.
    desk.device(MAC).nudge();
    for _ in 0..20 {
        if desk.names(MAC, &id(TOP)).is_empty() {
            desk.on(MAC).step().unwrap();
        }
    }
    let trash = op::Trash {
        r#ref: work.clone().into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.settle();
    assert!(desk.world().is_trashed(&work));
    assert!(desk.names(DANA, &id(TOP)).is_empty());
}

/// Something was moved out of a folder, and then the folder was thrown away. Where it
/// went is closed to us by now, so it is back in there, and does not go with the rest.
#[test]
fn what_was_moved_out_first_does_not_go_with_the_folder() {
    let mut desk = Desk::new();
    let closed = desk.folder(MAC, &id(TOP), "closed");
    let outer = desk.folder(MAC, &id(TOP), "outer");
    let inner = desk.folder(MAC, &outer, "inner");
    desk.file(MAC, &inner, "plan.md", "Sam's");
    desk.file(MAC, &outer, "old.md", "nobody needs this");
    desk.settle();
    desk.names(DANA, &outer);
    desk.names(DANA, &inner);
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.file(DANA, &closed, "notes.md", "Dana's notes");
    let out = op::Move {
        r#ref: inner.clone().into(),
        to: Some(closed.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, out).unwrap();
    let trash = op::Trash {
        r#ref: outer.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.world().limit(&closed, true);
    desk.on(DANA).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &outer), ["inner"]);
        let plan = desk.text(who, "/outer/inner/plan.md");
        assert_eq!(plan.unwrap(), "Sam's");
    }
}

/// Two folders changed places, and one of them was thrown away. We hear of that one
/// first, and until we hear of the other, each of them is in the other.
#[test]
fn folders_that_changed_places_do_not_go_in_circles() {
    let mut desk = Desk::new();
    let outer = desk.folder(MAC, &id(TOP), "outer");
    let inner = desk.folder(MAC, &outer, "inner");
    let plan = desk.file(MAC, &inner, "plan.md", "one");
    desk.settle();
    desk.names(DANA, &outer);
    desk.names(DANA, &inner);
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.write(DANA, &plan, "Dana's");
    desk.file(DANA, &outer, "new.md", "Dana's too");
    let to = |node: &NodeId, to: &NodeId, name: Option<&str>| op::Move {
        r#ref: node.clone().into(),
        to: Some(to.clone().into()),
        name: name.map(Into::into),
        base: None,
        rename: false,
    };
    desk.do_it(MAC, to(&inner, &id(TOP), None)).unwrap();
    desk.do_it(MAC, to(&outer, &inner, None)).unwrap();
    let trash = op::Trash {
        r#ref: outer.clone().into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    // The last that happened to it, so this is the last we hear.
    desk.do_it(MAC, to(&inner, &id(TOP), Some("inside")))
        .unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["inside"]);
        assert_eq!(desk.names(who, &inner), ["outer", "plan.md"]);
        assert_eq!(desk.text(who, "/inside/plan.md").unwrap(), "Dana's");
        let new = desk.text(who, "/inside/outer/new.md");
        assert_eq!(new.unwrap(), "Dana's too");
    }
}

/// The same, but it only shows once we take back what we did: until then our own move
/// has the folder somewhere else.
#[test]
fn a_move_that_is_taken_back_does_not_lead_in_circles() {
    let mut desk = Desk::new();
    let work = desk.folder(MAC, &id(TOP), "work");
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let desks = desk.folder(MAC, &id(TOP), "desks");
    desk.settle();
    desk.on(DANA).line.plug(false);
    let to = |node: &NodeId, to: &NodeId| op::Move {
        r#ref: node.clone().into(),
        to: Some(to.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, to(&work, &desks)).unwrap();
    desk.file(DANA, &work, "new.md", "Dana's");
    desk.do_it(DANA, to(&docs, &work)).unwrap();
    desk.do_it(MAC, to(&work, &docs)).unwrap();
    let trash = op::Trash {
        r#ref: work.clone().into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &id(TOP)), ["desks", "docs"]);
        let new = desk.text(who, "/docs/work/new.md");
        assert_eq!(new.unwrap(), "Dana's");
    }
}

#[test]
fn a_write_says_what_it_was_made_from() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    let get = op::Get {
        r#ref: plan.clone().into(),
    };
    let Ran::Done(Answer::Get(before)) = desk.do_it(MAC, get).unwrap() else {
        panic!("a node was something else");
    };
    desk.write(DANA, &plan, "from Dana");
    desk.settle();
    desk.try_write(MAC, &plan, "typed on top of one", before.rev)
        .unwrap();
    desk.settle();
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "from Dana");
    let mine = desk.text(DANA, "/plan (from Sam's Mac).md").unwrap();
    assert_eq!(mine, "typed on top of one");
}

/// A phone that was offline renames an event, and the web moved it.
#[test]
fn records_come_together_field_by_field() {
    let mut desk = Desk::new();
    let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
    desk.merge(
        MAC,
        &calendar,
        vec![event("e1", "Standup"), event("e2", "Lunch")],
    );
    desk.settle();
    desk.on(MAC).line.plug(false);
    let patch =
        |field: &str, value: &str| Change::Patch(Record::new("event", "e1").with(field, value));
    desk.merge(MAC, &calendar, vec![patch("title", "Daily")]);
    desk.merge(DANA, &calendar, vec![patch("place", "Roof")]);
    // Dana removed what the Mac edits. The edit is worth more.
    let kind = "event".to_owned();
    desk.merge(
        MAC,
        &calendar,
        vec![Change::Patch(
            Record::new("event", "e2").with("place", "Bar"),
        )],
    );
    desk.merge(
        DANA,
        &calendar,
        vec![Change::Remove {
            kind,
            id: "e2".into(),
        }],
    );
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        let events = desk.events(who, &calendar);
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(
            (events[0].text("title"), events[0].text("place")),
            ("Daily", "Roof")
        );
        assert_eq!(
            (events[1].text("title"), events[1].text("place")),
            ("Lunch", "Bar")
        );
    }
}

#[test]
fn what_the_server_refuses_comes_back_with_the_reason() {
    let mut desk = Desk::new();
    let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
    desk.merge(MAC, &calendar, vec![event("e1", "Standup")]);
    desk.settle();
    desk.merge(MAC, &calendar, vec![event("e1", "forbidden")]);
    assert_eq!(desk.events(MAC, &calendar)[0].text("title"), "forbidden");
    desk.settle();
    assert_eq!(desk.events(MAC, &calendar)[0].text("title"), "Standup");
    let notes = desk.notes(MAC);
    let [
        Note::Refused {
            why,
            did,
            was,
            name,
            ..
        },
    ] = &notes[..]
    else {
        panic!("{notes:?}");
    };
    assert_eq!((name.as_str(), did.as_str()), ("team.cal", "merge"));
    assert_eq!(*why, Error::bad_input("title", "says something forbidden"));
    assert!(was.to_string().contains("forbidden"));
    let number = desk.device(MAC).status().unwrap().notes[0].0;
    desk.device(MAC).dismiss(number).unwrap();
    assert!(desk.notes(MAC).is_empty());
}

#[test]
fn an_action_waits_only_if_it_may() {
    let mut desk = Desk::new();
    let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
    desk.settle();
    let call = |action: &str| op::Call {
        r#ref: calendar.clone().into(),
        action: action.into(),
        on: None,
        input: Default::default(),
        base: None,
    };
    let done = desk.do_it(MAC, call("tidy")).unwrap();
    assert!(matches!(done, Ran::Done(Answer::Call(_))), "{done:?}");
    desk.on(MAC).line.plug(false);
    let waits = desk.do_it(MAC, call("tidy")).unwrap();
    assert!(matches!(waits, Ran::Waits(_)), "{waits:?}");
    // Six hours late is worse than an error.
    let refused = desk.do_it(MAC, call("restart"));
    assert!(
        matches!(refused, Err(Error::Unavailable { .. })),
        "{refused:?}"
    );
    let share = op::Share {
        r#ref: calendar.clone().into(),
        user: "dana".into(),
        level: Level::Read,
        only_here: false,
        until: None,
    };
    let refused = desk.do_it(MAC, share);
    assert!(
        matches!(refused, Err(Error::Unavailable { .. })),
        "{refused:?}"
    );
    assert_eq!(desk.device(MAC).status().unwrap().waiting, 1);
    desk.on(MAC).line.plug(true);
    desk.settle();
    assert_eq!(desk.device(MAC).status().unwrap().waiting, 0);
}

/// With Read, changes only flow to you.
#[test]
fn with_read_yours_is_kept_beside_and_the_original_comes_back() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    let plan = desk.file(MAC, &folder, "plan.md", "one");
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.settle();
    desk.write(DANA, &plan, "Dana was here");
    let trash = op::Trash {
        r#ref: desk.file(MAC, &folder, "other.md", "stays").into(),
        base: None,
    };
    desk.settle();
    desk.do_it(DANA, trash).unwrap();
    desk.settle();
    let mine = "plan (from Dana's PC).md";
    assert_eq!(desk.names(DANA, &folder), ["other.md", mine, "plan.md"]);
    assert_eq!(desk.text(DANA, "/work/plan.md").unwrap(), "one");
    assert_eq!(
        desk.text(DANA, &format!("/work/{mine}")).unwrap(),
        "Dana was here"
    );
    assert_eq!(desk.names(MAC, &folder), ["other.md", "plan.md"]);
    let stuck = desk.device(DANA).status().unwrap().stuck;
    assert_eq!(stuck.len(), 1);
    let needs = Level::Write;
    assert_eq!(
        (stuck[0].name.as_str(), &stuck[0].why),
        (mine, &Error::NoAccess { needs })
    );
    // Later Dana may write, and it goes out by itself.
    desk.world().share(TOP, "dana", Some(Level::Write));
    desk.settle();
    assert_eq!(desk.names(MAC, &folder), ["other.md", mine, "plan.md"]);
}

#[test]
fn when_access_is_taken_away_only_your_own_unsent_work_stays() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    let deep = desk.folder(MAC, &folder, "deep");
    let plan = desk.file(MAC, &deep, "plan.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.write(DANA, &plan, "Dana's own words");
    {
        let mut world = desk.world();
        world.share(TOP, "dana", None);
    }
    desk.on(DANA).line.plug(true);
    desk.settle();
    for path in ["/work", "/work/deep/plan.md"] {
        let gone = desk.text(DANA, path);
        assert!(
            matches!(gone, Err(Error::NotFound { .. } | Error::NoAccess { .. })),
            "{gone:?}"
        );
    }
    let notes = desk.notes(DANA);
    let [Note::Kept { name, hash, .. }] = &notes[..] else {
        panic!("{notes:?}");
    };
    assert!(name.ends_with("plan.md"), "{name}");
    let mut text = String::new();
    let mut file = desk.device(DANA).kept(hash).unwrap();
    file.read_to_string(&mut text).unwrap();
    assert_eq!(text, "Dana's own words");
    // Nothing else is left, and what was kept goes when it is not needed.
    let device = desk.device(DANA);
    device.it.make_room_for_test(0).unwrap();
    assert_eq!(device.status().unwrap().bytes, text.len() as u64);
}

/// Something only Sam can open, in a folder that is open to Dana.
fn closed_to_dana(desk: &mut Desk, node: &NodeId) {
    let mut world = desk.world();
    world.share(node.as_str(), "sam", Some(Level::Write));
    world.limit(node, true);
}

/// What one device kept because there was no place for it.
fn kept(desk: &mut Desk, who: usize) -> Vec<(String, NoPlace, String)> {
    let device = desk.device(who);
    let notes = desk.notes(who).into_iter().filter_map(|note| match note {
        Note::Kept {
            name, why, hash, ..
        } => {
            let mut text = String::new();
            device
                .kept(&hash)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            // The top has no name here.
            Some((name.trim_start_matches('/').to_owned(), why, text))
        }
        _ => None,
    });
    let mut notes: Vec<_> = notes.collect();
    notes.sort();
    notes
}

/// The names of everything on the server that is not in the trash.
fn on_the_server(desk: &Desk) -> Vec<String> {
    let world = desk.world();
    let there = world.nodes.iter();
    let there = there.filter(|(node, _)| node.as_str() != TOP && !world.is_trashed(node));
    there.map(|(_, node)| node.name.clone()).collect()
}

/// Both sides changed something that is closed to others in a folder that is not.
/// A second version next to it would be open to all of them.
#[test]
fn a_second_version_of_something_closed_shows_it_to_nobody() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    closed_to_dana(&mut desk, &plan);
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "from the Mac");
    desk.write(PHONE, &plan, "from the phone");
    desk.settle();
    desk.on(MAC).line.plug(true);
    desk.settle();
    assert_eq!(desk.names(DANA, &id(TOP)), ["plan.md"]);
    assert_eq!(desk.text(MAC, "/plan.md").unwrap(), "from the phone");
    let mine = ("plan.md".into(), NoPlace::Closed, "from the Mac".into());
    assert_eq!(kept(&mut desk, MAC), [mine]);
}

/// Sam may only read it, and may write in the folder around it.
#[test]
fn a_change_to_something_closed_that_one_may_only_read_stays_here() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    closed_to_dana(&mut desk, &plan);
    desk.world().share(plan.as_str(), "sam", Some(Level::Read));
    desk.settle();
    desk.write(MAC, &plan, "from the Mac");
    desk.settle();
    assert_eq!(desk.names(DANA, &id(TOP)), ["plan.md"]);
    let mine = ("plan.md".into(), NoPlace::Closed, "from the Mac".into());
    assert_eq!(kept(&mut desk, MAC), [mine]);
}

/// A closed folder is thrown away while something in it is changed. A new one
/// with the old name would be open.
#[test]
fn a_closed_folder_does_not_come_back_as_an_open_one() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "closed");
    let deep = desk.folder(MAC, &folder, "deep");
    let plan = desk.file(MAC, &deep, "plan.md", "one");
    desk.settle();
    closed_to_dana(&mut desk, &folder);
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "from the Mac");
    desk.file(MAC, &folder, "new.md", "new");
    let trash = op::Trash {
        r#ref: folder.into(),
        base: None,
    };
    desk.do_it(PHONE, trash).unwrap();
    desk.settle();
    desk.on(MAC).line.plug(true);
    desk.settle();
    assert_eq!(on_the_server(&desk), Vec::<String>::new());
    let closed = NoPlace::Closed;
    let all = [
        ("closed/deep/plan.md".into(), closed, "from the Mac".into()),
        ("closed/new.md".into(), closed, "new".into()),
    ];
    assert_eq!(kept(&mut desk, MAC), all);
}

/// The same for one that was moved out of a folder that is gone.
#[test]
fn a_closed_folder_that_was_moved_out_is_not_copied() {
    let mut desk = Desk::new();
    let around = desk.folder(MAC, &id(TOP), "box");
    let folder = desk.folder(MAC, &around, "closed");
    let plan = desk.file(MAC, &folder, "plan.md", "one");
    desk.settle();
    closed_to_dana(&mut desk, &folder);
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "from the Mac");
    let out = op::Move {
        r#ref: folder.into(),
        to: Some(id(TOP).into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(MAC, out).unwrap();
    let trash = op::Trash {
        r#ref: around.into(),
        base: None,
    };
    desk.do_it(PHONE, trash).unwrap();
    desk.settle();
    desk.on(MAC).line.plug(true);
    desk.settle();
    assert_eq!(on_the_server(&desk), Vec::<String>::new());
    let kept = kept(&mut desk, MAC);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].2, "from the Mac");
}

/// The key of a device stops working. Nothing is shown and nothing is lost, also
/// if the program starts again without a connection.
#[test]
fn signed_out_shows_nothing_and_keeps_everything() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "written on a train");
    desk.on(MAC).line.plug(true);
    desk.on(MAC).line.sign_out(true);
    let heard = desk.device(MAC).hear();
    desk.settle();
    let shows = |desk: &mut Desk| {
        let device = desk.device(MAC);
        let status = device.status().unwrap();
        assert!(status.signed_out && status.notes.is_empty(), "{status:?}");
        for no in [
            desk.text(MAC, "/plan.md").map(|_| ()),
            desk.try_write(MAC, &plan, "x", None).map(|_| ()),
            device.is_here(&plan).map(|_| ()),
            device.chosen().map(|_| ()),
        ] {
            assert_eq!(no, Err(Error::SignedOut));
        }
    };
    shows(&mut desk);
    assert!(heard.try_iter().any(|it| it == Heard::SignedOut(true)));
    desk.on(MAC).end();
    desk.on(MAC).line.plug(false);
    shows(&mut desk);
    // It cannot ask, so it cannot know that this is over.
    desk.settle();
    shows(&mut desk);

    desk.on(MAC).line.plug(true);
    desk.on(MAC).line.sign_out(false);
    let heard = desk.device(MAC).hear();
    desk.settle();
    assert!(heard.try_iter().any(|it| it == Heard::SignedOut(false)));
    assert_eq!(desk.text(MAC, "/plan.md").unwrap(), "written on a train");
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "written on a train");
}

/// Whether some text is anywhere in what a device wrote to its disk.
fn is_on_disk(folder: &Path, text: &str) -> bool {
    std::fs::read_dir(folder).unwrap().any(|file| {
        let path = file.unwrap().path();
        if path.is_dir() {
            return is_on_disk(&path, text);
        }
        let bytes = std::fs::read(&path).unwrap();
        bytes.windows(text.len()).any(|at| at == text.as_bytes())
    })
}

/// Somebody cuts a device off. What the server has goes, also from the inside of
/// the files on the disk. What was never sent stays, and goes out if the same
/// person is let in again.
#[test]
fn cut_off_leaves_only_what_was_never_sent() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    let plan = desk.file(MAC, &folder, "plan.md", "a zebra");
    desk.file(MAC, &folder, "other.md", "an okapi");
    let calendar = desk.calendar(MAC, "days.cal");
    desk.merge(MAC, &calendar, vec![event("e1", "a walrus")]);
    desk.settle();
    desk.on(MAC).line.plug(false);
    desk.write(MAC, &plan, "a train");
    desk.file(MAC, &folder, "new.md", "a tunnel");
    desk.merge(MAC, &calendar, vec![event("e2", "a station")]);
    let disk = desk.on(MAC).disk();
    let all = ["a zebra", "an okapi", "a walrus", "other.md"];
    let mine = ["a train", "a tunnel", "a station"];
    for text in all.iter().chain(&mine) {
        assert!(is_on_disk(&disk, text), "{text} should be there at first");
    }
    desk.on(MAC).line.plug(true);
    desk.on(MAC).line.cut_off(true);
    desk.settle();
    let status = desk.device(MAC).status().unwrap();
    assert!(status.signed_out && status.cut_off, "{status:?}");
    assert_eq!(desk.text(MAC, "/work/plan.md"), Err(Error::CutOff));
    for text in all {
        assert!(!is_on_disk(&disk, text), "{text} is still on the disk");
    }
    for text in mine {
        assert!(is_on_disk(&disk, text), "{text} was never sent and is gone");
    }
    // It starts again, and is still cut off.
    desk.on(MAC).end();
    desk.settle();
    assert_eq!(desk.text(MAC, "/work/plan.md"), Err(Error::CutOff));

    desk.on(MAC).line.cut_off(false);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.text(who, "/work/plan.md").unwrap(), "a train");
        assert_eq!(desk.text(who, "/work/new.md").unwrap(), "a tunnel");
        assert_eq!(desk.text(who, "/work/other.md").unwrap(), "an okapi");
        let titles = desk.events(who, &calendar);
        assert_eq!(titles.len(), 2, "{titles:?}");
    }
    assert_eq!(desk.notes(MAC), []);
}

/// Somebody throws a folder away on a device that is cut off before it can say so.
/// Meanwhile somebody else puts something in it. When the device is let in again, it
/// does not know of that, so it leaves the folder alone.
#[test]
fn a_folder_is_not_thrown_away_by_somebody_who_forgot_what_is_in_it() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    desk.file(MAC, &folder, "old.md", "old");
    desk.settle();
    desk.on(MAC).line.plug(false);
    let trash = op::Trash {
        r#ref: folder.clone().into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.file(DANA, &folder, "new.md", "Dana's");
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.on(MAC).line.cut_off(true);
    desk.settle();
    desk.on(MAC).line.cut_off(false);
    desk.settle();
    assert_eq!(desk.text(DANA, "/work/new.md").unwrap(), "Dana's");
    assert_eq!(desk.names(MAC, &folder), ["new.md", "old.md"]);
}

/// Somebody signs in for the first time and makes a folder at once, before the
/// device has looked at anything.
#[test]
fn a_folder_can_be_the_very_first_thing() {
    let desk = Desk::new();
    let state = tempfile::tempdir().unwrap();
    let line = Line::new(&desk.0.world, "sam");
    let device = Device::open(state.path(), line, Settings::default()).unwrap();
    let create = op::Create {
        r#in: "/".parse().unwrap(),
        id: None,
        name: "first".into(),
        kind: Some("folder".into()),
        input: Default::default(),
        text: None,
        blob: None,
        rename: false,
        dated: None,
    };
    let made = made(device.run(Request::from(Op::from(create))).unwrap()).node;
    let get = op::Get {
        r#ref: made.clone().into(),
    };
    let Ran::Done(Answer::Get(entry)) = device.run(Request::from(Op::from(get))).unwrap() else {
        panic!("it is here");
    };
    assert!(entry.holds_nodes, "{entry:?}");
    device.nudge();
    while device.step().unwrap() == Step::Did {}
    assert!(desk.world().nodes[&made].holds);
}

/// The server has trouble. A device waits longer each time before it asks again, or
/// all of them together would keep it down.
#[test]
fn a_server_in_trouble_is_left_in_peace() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.on(MAC).line.in_trouble(true);
    desk.write(MAC, &plan, "two");
    let device = desk.device(MAC);
    let before = desk.on(MAC).line.asked();
    for _ in 0..50 {
        device.nudge();
        while device.step().unwrap() == Step::Did {}
    }
    let asked = desk.on(MAC).line.asked() - before;
    assert!(asked < 5, "asked {asked} times in no time");
    desk.on(MAC).line.in_trouble(false);
    desk.settle();
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "two");
}

/// Other people have accounts on the same computer.
#[cfg(unix)]
#[test]
fn only_its_owner_can_look_into_what_a_device_holds() {
    use std::os::unix::fs::PermissionsExt;
    let mut desk = Desk::new();
    desk.device(MAC);
    let folder = std::fs::metadata(desk.on(MAC).disk()).unwrap();
    assert_eq!(folder.permissions().mode() & 0o077, 0);
}

/// Dana signs in where Sam was, and the app opens the same folder by mistake.
#[test]
fn somebody_else_gets_nothing_and_changes_nothing() {
    let mut desk = Desk::new();
    let folder = tempfile::tempdir().unwrap();
    let private = desk.file(MAC, &id(TOP), "private.md", "only for Sam");
    desk.settle();
    closed_to_dana(&mut desk, &private);
    let open = |desk: &Desk, who: &str| {
        let line = Line::new(&desk.0.world, who);
        Device::open(folder.path(), line, Settings::default()).unwrap()
    };
    let work = |device: &Device| {
        device.nudge();
        while device.step().unwrap() == Step::Did {}
    };
    let read = |device: &Device| {
        let read = op::Read {
            r#ref: private.clone().into(),
            rev: None,
            blob: None,
            r#as: None,
            from: None,
            to: None,
        };
        device.run(Request::from(Op::from(read)))
    };
    let device = open(&desk, "sam");
    device.always(&id(TOP).into(), true).unwrap();
    work(&device);
    assert!(read(&device).is_ok());
    drop(device);

    let device = open(&desk, "dana");
    work(&device);
    assert_eq!(read(&device), Err(Error::SignedOut));
    assert!(device.status().unwrap().signed_out);
    drop(device);

    // All of it is still there for Sam, although Dana cannot open it.
    let device = open(&desk, "sam");
    work(&device);
    assert!(device.is_here(&private).unwrap());
    assert!(read(&device).is_ok());
}

/// Tests are worth something only if they fail when it is wrong.
#[test]
fn flaws_are_noticed_one_by_one() {
    use super::attack;
    let closed = "puts a copy of something closed where others can open it";
    let only_copy = "clears what the server does not have";
    let tests: [(&'static str, fn()); 18] = [
        (
            "lets two things have one name after sparing one",
            what_is_spared_shares_its_name_with_nothing,
        ),
        (
            "looks for a name where it is not",
            a_name_is_looked_for_where_the_thing_still_is,
        ),
        (
            "takes what is left for all there is",
            a_device_that_is_let_in_again_gets_everything,
        ),
        (
            "lets two things have one name after a refusal",
            a_name_that_comes_back_is_there_once,
        ),
        (
            "makes something in a folder that is gone",
            what_was_moved_to_a_folder_that_is_gone_gets_a_place,
        ),
        (
            "throws away what it does not know any more",
            a_folder_is_not_thrown_away_by_somebody_who_forgot_what_is_in_it,
        ),
        (
            "throws away what it does not know any more",
            super::older::what_is_new_in_a_folder_that_was_never_opened_is_not_thrown_away,
        ),
        (
            "throws away what could not be moved out",
            what_could_not_be_moved_out_is_not_thrown_away,
        ),
        (
            "keeps its copies after it was cut off",
            cut_off_leaves_only_what_was_never_sent,
        ),
        (
            closed,
            a_second_version_of_something_closed_shows_it_to_nobody,
        ),
        (
            closed,
            a_change_to_something_closed_that_one_may_only_read_stays_here,
        ),
        (closed, a_closed_folder_does_not_come_back_as_an_open_one),
        (closed, a_closed_folder_that_was_moved_out_is_not_copied),
        (
            "shows everything to somebody who is signed out",
            signed_out_shows_nothing_and_keeps_everything,
        ),
        (
            "shows somebody what is not theirs",
            somebody_else_gets_nothing_and_changes_nothing,
        ),
        (only_copy, attack::a_file_of_a_waiting_event_is_not_cleared),
        (
            only_copy,
            attack::a_file_that_was_just_handed_over_is_not_cleared,
        ),
        (
            "takes a late answer for the newest",
            attack::a_late_answer_does_not_hide_what_is_newer,
        ),
    ];
    for (at, (flaw, test)) in tests.into_iter().enumerate() {
        let done = std::panic::catch_unwind(|| with_flaw(Some(flaw), test));
        assert!(done.is_err(), "test {at} does not notice: {flaw}");
    }
}

/// Dana moves a file out of a folder and throws the folder away. The server refuses
/// the move, because Dana may only read the other folder. So the file is still in the
/// first one, and nobody meant to throw that away.
#[test]
fn what_could_not_be_moved_out_is_not_thrown_away() {
    let mut desk = Desk::new();
    let (from, to) = (
        desk.folder(MAC, &id(TOP), "from"),
        desk.folder(MAC, &id(TOP), "to"),
    );
    let plan = desk.file(MAC, &from, "plan.md", "one");
    desk.file(MAC, &from, "old.md", "not needed");
    desk.settle();
    {
        let mut world = desk.world();
        world.share(TOP, "dana", Some(Level::Read));
        world.share(from.as_str(), "dana", Some(Level::Write));
    }
    desk.on(DANA).line.plug(false);
    let out = op::Move {
        r#ref: plan.clone().into(),
        to: Some(to.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, out).unwrap();
    let trash = op::Trash {
        r#ref: from.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    for who in [MAC, DANA] {
        assert_eq!(desk.names(who, &from), ["plan.md"]);
        assert_eq!(desk.names(who, &to), Vec::<String>::new());
    }
}

/// Dana gives a folder and a file other names, throws another file away, and makes new
/// ones with the old names. The server refuses, because Dana may only read there by now, so the old ones are
/// back under their names.
#[test]
fn a_name_that_comes_back_is_there_once() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    let notes = desk.file(MAC, &id(TOP), "notes.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    for (node, name) in [(&docs, "papers"), (&plan, "old plan.md")] {
        let rename = op::Move {
            r#ref: node.clone().into(),
            to: None,
            name: Some(name.into()),
            base: None,
            rename: false,
        };
        desk.do_it(DANA, rename).unwrap();
    }
    let trash = op::Trash {
        r#ref: notes.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    let new = desk.folder(DANA, &id(TOP), "docs");
    desk.file(DANA, &new, "a.md", "a");
    desk.file(DANA, &id(TOP), "plan.md", "new");
    desk.file(DANA, &id(TOP), "notes.md", "new");
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    desk.settle();
    let names = desk.names(DANA, &id(TOP));
    let both = |name: &str| [format!("{name} (from Dana's PC).md"), format!("{name}.md")];
    let mut right = vec!["docs".to_owned()];
    right.extend(both("notes").into_iter().chain(both("plan")));
    assert_eq!(names, right);
    assert_eq!(desk.text(DANA, "/plan.md").unwrap(), "one");
    assert_eq!(desk.text(DANA, "/docs/a.md").unwrap(), "a");
}

/// Dana throws a folder away on a train and makes a new one with its name. Sam changed
/// something in the old one meanwhile, so that is back. The server cannot tell her that
/// the name is taken, because by now she may only read there. A random play found two
/// with one name.
#[test]
fn what_is_spared_shares_its_name_with_nothing() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let older = desk.file(MAC, &docs, "older.md", "one");
    let boats = desk.folder(MAC, &id(TOP), "boats");
    let ropes = desk.file(MAC, &boats, "ropes.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    for folder in [&docs, &boats] {
        let trash = op::Trash {
            r#ref: folder.clone().into(),
            base: None,
        };
        desk.do_it(DANA, trash).unwrap();
    }
    let new = desk.folder(DANA, &id(TOP), "docs");
    desk.file(DANA, &new, "new.md", "new");
    // This one is no folder, so the two cannot become one.
    desk.file(DANA, &id(TOP), "boats", "a list of boats");
    // Dana's device hears that she may only read, and then the connection ends once more.
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.on(DANA).line.plug(true);
    let knows = |desk: &mut Desk| {
        let device = desk.device(DANA);
        let node = device.it.db.read(|c| crate::nodes::find(c, &boats));
        node.unwrap().unwrap().level() == Some(Level::Read)
    };
    while !knows(&mut desk) {
        desk.on(DANA).step().unwrap();
    }
    desk.on(DANA).line.plug(false);
    desk.write(MAC, &older, "two");
    desk.write(MAC, &ropes, "two");
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    let names = desk.names(DANA, &id(TOP));
    assert_eq!(names, ["boats", "boats (from Dana's PC)", "docs"]);
    let all = [
        ("/docs/older.md", "two"),
        ("/docs/new.md", "new"),
        ("/boats/ropes.md", "two"),
        ("/boats (from Dana's PC)", "a list of boats"),
    ];
    for (path, text) in all {
        assert_eq!(desk.text(DANA, path).unwrap(), text, "{path}");
    }
    assert_eq!(desk.names(MAC, &id(TOP)), ["boats", "docs"]);
}

/// Dana makes a file on a train and moves it to another folder. By the time it goes
/// out, Dana may only read the first folder, and Sam has thrown the second one away.
#[test]
fn what_was_moved_to_a_folder_that_is_gone_gets_a_place() {
    let mut desk = Desk::new();
    let (first, second) = (
        desk.folder(MAC, &id(TOP), "first"),
        desk.folder(MAC, &id(TOP), "second"),
    );
    desk.settle();
    desk.on(DANA).line.plug(false);
    let new = desk.file(DANA, &first, "new.md", "Dana's");
    let to = op::Move {
        r#ref: new.into(),
        to: Some(second.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, to).unwrap();
    {
        let mut world = desk.world();
        world.share(first.as_str(), "dana", Some(Level::Read));
        world.share(first.as_str(), "sam", Some(Level::Write));
        world.limit(&first, true);
    }
    let trash = op::Trash {
        r#ref: second.into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    let status = desk.device(DANA).status().unwrap();
    assert!(status.waiting == 0 && status.stuck.is_empty(), "{status:?}");
    assert_eq!(desk.text(MAC, "/second/new.md").unwrap(), "Dana's");
}

/// Sam renames something on a train, and then moves it. Meanwhile Dana took that name in
/// the first folder, and also the one that something gets when its name is taken. What is
/// in the way is where the thing still is, not where it will be.
#[test]
fn a_name_is_looked_for_where_the_thing_still_is() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    desk.settle();
    desk.on(MAC).line.plug(false);
    for (to, name) in [(None, Some("notes.md")), (Some(id(TOP).into()), None)] {
        let step = op::Move {
            r#ref: plan.clone().into(),
            to,
            name: name.map(Into::into),
            base: None,
            rename: false,
        };
        desk.do_it(MAC, step).unwrap();
    }
    for name in ["notes.md", "notes (from Sam's Mac).md"] {
        desk.file(DANA, &docs, name, "in the way");
    }
    desk.on(DANA).settle().unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    let status = desk.device(MAC).status().unwrap();
    assert!(status.waiting == 0 && status.stuck.is_empty(), "{status:?}");
    assert_eq!(desk.text(DANA, "/notes.md").unwrap(), "one");
    assert_eq!(desk.names(DANA, &docs).len(), 2);
}

/// A device was cut off while something in a folder waited to go out, so that folder is
/// still known. The server says no to it, so the folder is exactly as it was. Once
/// everything should be on the device again, that folder is looked into all the same.
#[test]
fn a_device_that_is_let_in_again_gets_everything() {
    let mut desk = Desk::new();
    let work = desk.folder(MAC, &id(TOP), "work");
    let deep = desk.folder(MAC, &work, "deep");
    let plan = desk.file(MAC, &work, "plan.md", "one");
    desk.file(MAC, &deep, "a.md", "a");
    desk.world().share(TOP, "dana", Some(Level::Read));
    desk.settle();
    desk.on(DANA).line.plug(false);
    let trash = op::Trash {
        r#ref: plan.into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.on(DANA).line.plug(true);
    desk.on(DANA).line.cut_off(true);
    desk.settle();
    desk.on(DANA).line.cut_off(false);
    desk.on(DANA).settle().unwrap();
    let top = Target::from(id(TOP));
    desk.device(DANA).always(&top, true).unwrap();
    desk.settle();
    desk.on(DANA).line.plug(false);
    assert_eq!(desk.text(DANA, "/work/plan.md").unwrap(), "one");
    assert_eq!(desk.text(DANA, "/work/deep/a.md").unwrap(), "a");
}

/// Somebody shares a deep folder, and the one above it is closed.
#[test]
fn something_deeper_that_is_still_shared_stays() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    let deep = desk.folder(MAC, &folder, "deep");
    desk.file(MAC, &deep, "plan.md", "one");
    desk.settle();
    {
        let mut world = desk.world();
        world.share(deep.as_str(), "dana", Some(Level::Read));
        world.share(TOP, "dana", None);
    }
    desk.settle();
    assert_eq!(desk.names(DANA, &deep), ["plan.md"]);
    let closed = desk.device(DANA).run(Request::from(Op::from(op::Get {
        r#ref: folder.into(),
    })));
    assert!(matches!(closed, Err(Error::NoAccess { .. })), "{closed:?}");
}

/// Only what is missing is sent again after a cut, in both directions.
#[test]
fn large_files_go_on_where_they_were_cut() {
    let mut desk = Desk::new();
    // Parts have 64 bytes here.
    let text = "0123456789".repeat(100);
    let big = desk.file(MAC, &id(TOP), "big.bin", &text);
    desk.on(MAC).line.breaks_in(6, false);
    while desk.on(MAC).step().unwrap() {}
    assert!(!desk.device(MAC).status().unwrap().online);
    assert!(desk.world().sent > 100);
    desk.on(MAC).line.plug(true);
    desk.on(MAC).settle().unwrap();
    let sent = desk.world().sent;
    assert!(
        sent <= 1000 + 64,
        "{sent} bytes were sent for a file of 1000"
    );

    desk.on(DANA).line.is_short(700, false);
    desk.on(DANA).settle().unwrap();
    assert_eq!(desk.text(DANA, "/big.bin").unwrap(), text);
    let read = desk.world().read;
    assert!(read <= 1000, "{read} bytes were read for a file of 1000");
    assert!(desk.device(DANA).is_here(&big).unwrap());
}

#[test]
fn room_is_made_from_what_was_not_used_for_the_longest_time() {
    let mut desk = Desk::new();
    // The phone has room for 300 bytes.
    let text = |n: usize| format!("{n}").repeat(100);
    let files: Vec<_> = (0..5)
        .map(|n| desk.file(MAC, &id(TOP), &format!("{n}.txt"), &text(n)))
        .collect();
    let folder = desk.folder(MAC, &id(TOP), "kept");
    let kept = desk.file(MAC, &folder, "kept.txt", &text(9));
    desk.settle();
    desk.device(PHONE)
        .always(&Target::from(folder), true)
        .unwrap();
    desk.settle();
    for n in [0, 1, 2, 0, 3] {
        desk.text(PHONE, &format!("/{n}.txt")).unwrap();
        // A clock that somebody turns back changes nothing.
        let clock = desk.on(PHONE).clock.clone();
        clock
            .now
            .fetch_sub(1_000_000, std::sync::atomic::Ordering::Relaxed);
    }
    desk.on(PHONE).line.plug(false);
    let device = desk.device(PHONE);
    let here = |n: usize| device.is_here(&files[n]).unwrap();
    assert_eq!([0, 1, 2, 3, 4].map(here), [true, false, true, true, false]);
    assert!(device.is_here(&kept).unwrap());
    assert_eq!(device.keeps(&kept).unwrap(), Keep::Always);
    let chosen = device.chosen().unwrap();
    assert_eq!(
        chosen.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["kept"]
    );
    assert_eq!(device.keeps(&files[1]).unwrap(), Keep::Online);
    let missing = desk.text(PHONE, "/1.txt");
    assert!(
        matches!(missing, Err(Error::Unavailable { .. })),
        "{missing:?}"
    );
    // What the server does not have yet is not cleared, however much that is.
    for n in 0..5 {
        desk.write(PHONE, &files[n.min(3)], &format!("new {n} ").repeat(30));
    }
    let status = desk.device(PHONE).status().unwrap();
    assert_eq!(status.waiting, 5);
    desk.on(PHONE).line.plug(true);
    desk.settle();
    assert_eq!(desk.text(MAC, "/3.txt").unwrap(), "new 4 ".repeat(30));
}

/// Somebody deletes a folder, and somebody else edits something deep in it.
#[test]
fn an_edit_is_worth_more_than_throwing_away() {
    for edit_first in [true, false] {
        let mut desk = Desk::new();
        let folder = desk.folder(MAC, &id(TOP), "work");
        let deep = desk.folder(MAC, &folder, "deep");
        let plan = desk.file(MAC, &deep, "plan.md", "one");
        desk.file(MAC, &deep, "other.md", "two");
        desk.settle();
        for who in [MAC, DANA] {
            desk.on(who).line.plug(false);
        }
        desk.write(DANA, &plan, "still needed");
        let trash = op::Trash {
            r#ref: folder.clone().into(),
            base: None,
        };
        desk.do_it(MAC, trash).unwrap();
        for who in if edit_first { [DANA, MAC] } else { [MAC, DANA] } {
            desk.on(who).line.plug(true);
            desk.on(who).settle().unwrap();
        }
        desk.settle();
        for who in [MAC, DANA] {
            let text = desk.text(who, "/work/deep/plan.md");
            assert_eq!(text.unwrap(), "still needed", "edit first: {edit_first}");
            let gone = desk.text(who, "/work/deep/other.md");
            assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
        }
    }
}

/// Work goes on in several threads at once, on two devices.
#[test]
fn several_threads_get_the_same_done() {
    let mut desk = Desk::new();
    let folder = desk.folder(MAC, &id(TOP), "work");
    // Before the first cut, or nobody mends the line that it needs.
    desk.settle();
    let (mac, dana) = (desk.device(MAC), desk.device(DANA));
    let mut threads = mac.start(4);
    threads.extend(dana.start(4));
    let mut texts = Vec::new();
    for n in 0..40 {
        let who = if n % 2 == 0 { MAC } else { DANA };
        if n == 4 {
            // By now Dana can see it.
            let mut tries = 0;
            while dana.keeps(&folder).unwrap() != Keep::Always {
                dana.nudge();
                std::thread::sleep(std::time::Duration::from_millis(20));
                tries += 1;
                assert!(tries < 1000, "the folder never arrived");
            }
        }
        let at = if n < 4 { id(TOP) } else { folder.clone() };
        let text = format!("{n} ").repeat(50);
        desk.file(who, &at, &format!("{n}.txt"), &text);
        texts.push(text);
        if n % 7 == 0 {
            desk.on(who).line.breaks_in(3, n % 2 == 0);
        }
        if n % 7 == 3 {
            desk.on(who).line.plug(true);
        }
    }
    for who in [MAC, DANA] {
        desk.on(who).line.plug(true);
    }
    let mut tries = 0;
    loop {
        for device in [&mac, &dana] {
            device.nudge();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let rests = |device: &Device| {
            let status = device.status().unwrap();
            status.waiting + status.coming == 0 && status.online
        };
        let (a, b) = (desk.names(MAC, &folder), desk.names(DANA, &folder));
        if rests(&mac) && rests(&dana) && a == b && a.len() == 36 {
            break;
        }
        tries += 1;
        // A clock that does not move would never try anything again.
        for who in [MAC, DANA] {
            let clock = desk.on(who).clock.clone();
            clock
                .running
                .fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
        }
        assert!(tries < 1200, "{:?} {:?}", mac.status(), dana.status());
    }
    mac.stop();
    dana.stop();
    for thread in threads {
        thread.join().unwrap();
    }
    for who in [MAC, DANA] {
        for (n, text) in texts.iter().enumerate() {
            let path = if n < 4 {
                format!("/{n}.txt")
            } else {
                format!("/work/{n}.txt")
            };
            assert_eq!(desk.text(who, &path).unwrap(), *text);
        }
    }
    let world = desk.world();
    let copies = world
        .nodes
        .values()
        .filter(|node| node.name.contains("(from"));
    assert_eq!(copies.count(), 0, "nobody changed the same thing");
}

/// Bytes that somebody hands over are stored as they are.
#[test]
fn any_bytes_are_kept_as_they_are() {
    let mut desk = Desk::new();
    let bytes: Vec<u8> = (0..=255).cycle().take(5000).collect();
    let create = op::Create {
        r#in: id(TOP).into(),
        id: None,
        name: "all.bin".into(),
        kind: None,
        input: Default::default(),
        text: None,
        blob: None,
        rename: false,
        dated: None,
    };
    let device = desk.device(MAC);
    let request = Request::from(Op::from(create));
    device
        .send(request, Box::new(Cursor::new(bytes.clone())))
        .unwrap();
    desk.settle();
    let read = op::Read {
        r#ref: "/all.bin".parse().unwrap(),
        rev: None,
        blob: None,
        r#as: None,
        from: Some(100),
        to: Some(4000),
    };
    let (contents, mut from) = desk.device(DANA).open_contents(read).unwrap();
    let mut there = Vec::new();
    from.read_to_end(&mut there).unwrap();
    assert_eq!(there, bytes[100..4000]);
    assert_eq!(contents.bytes, Some(3900));
}

/// A phone hands over a film as a file, and wants to know how far it is.
#[test]
fn a_file_is_taken_over_and_says_how_far_it_is() {
    let mut desk = Desk::new();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("film.mp4");
    let bytes: Vec<u8> = (0..=255).cycle().take(2000).collect();
    std::fs::write(&file, &bytes).unwrap();
    let create = |name: &str| Request {
        op: Op::from(op::Create {
            r#in: id(TOP).into(),
            id: None,
            name: name.into(),
            kind: None,
            input: Default::default(),
            text: None,
            blob: None,
            rename: false,
            dated: None,
        }),
        id: Some(format!("request of {name}")),
    };
    let device = desk.device(MAC);
    let wrong = device.send_file(create("a/b"), &file);
    assert!(matches!(wrong, Err(Error::BadInput { .. })), "{wrong:?}");
    assert!(file.exists(), "it did not work, so the file is still there");
    let heard = device.hear();
    device.send_file(create("film.mp4"), &file).unwrap();
    assert!(!file.exists());
    desk.on(MAC).line.breaks_in(4, false);
    while desk.on(MAC).step().unwrap() {}
    // Nothing is tried before its time, unless somebody says so.
    desk.on(MAC).line.plug(true);
    device.again().unwrap();
    while desk.on(MAC).step().unwrap() {}
    desk.settle();
    let moved: Vec<_> = heard
        .try_iter()
        .filter_map(|heard| match heard {
            crate::Heard::Moving(it) => Some(*it),
            _ => None,
        })
        .collect();
    let last = moved.last().unwrap();
    assert_eq!((last.done, last.bytes), (2000, 2000));
    assert_eq!(last.request.as_deref(), Some("request of film.mp4"));
    assert!(last.node.is_some());
    let mut there = Vec::new();
    let read = op::Read {
        r#ref: "/film.mp4".parse().unwrap(),
        rev: None,
        blob: None,
        r#as: None,
        from: None,
        to: None,
    };
    let (_, mut from) = desk.device(DANA).open_contents(read).unwrap();
    from.read_to_end(&mut there).unwrap();
    assert_eq!(there, bytes);
}

/// Without a connection, Dana renames a file and then moves it into a new folder.
/// Meanwhile somebody else took the name. The server knows nothing of the folder yet,
/// and the name was taken where the file still is.
#[test]
fn a_taken_name_is_looked_for_where_the_file_is() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    let to = |to: Option<&NodeId>, name: Option<&str>| op::Move {
        r#ref: plan.clone().into(),
        to: to.map(|to| to.clone().into()),
        name: name.map(Into::into),
        base: None,
        rename: false,
    };
    desk.do_it(DANA, to(None, Some("work"))).unwrap();
    let docs = desk.folder(DANA, &id(TOP), "docs");
    desk.do_it(DANA, to(Some(&docs), Some("last.md"))).unwrap();
    desk.file(MAC, &id(TOP), "work", "by Sam");
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    assert_eq!(desk.text(MAC, "/docs/last.md").unwrap(), "one");
    assert_eq!(desk.text(DANA, "/work").unwrap(), "by Sam");
}

/// Dana changes a calendar, moves it into a folder and throws that away, all without
/// a connection. Somebody else threw the folder away first. So the calendar stays
/// where it was, and does not show an event that is only in the notes.
#[test]
fn what_is_only_in_the_notes_is_not_shown() {
    let mut desk = Desk::new();
    let calendar = desk.calendar(MAC, "team.cal");
    let docs = desk.folder(MAC, &id(TOP), "docs");
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.merge(DANA, &calendar, vec![event("e1", "Lunch")]);
    let into = op::Move {
        r#ref: calendar.clone().into(),
        to: Some(docs.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    desk.do_it(DANA, into).unwrap();
    for who in [DANA, MAC] {
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(who, trash).unwrap();
    }
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    desk.settle();
    let there = desk.world().nodes[&calendar].records.len();
    assert_eq!(desk.events(DANA, &calendar).len(), there);
    desk.0.look().unwrap();
}

/// Sam's Mac makes a file, and the answer gets lost. Dana writes in it. The Mac has
/// thrown away the folder meanwhile, and only then hears that there is more in it
/// than what it made.
#[test]
fn what_others_wrote_in_something_we_made_does_not_go_with_the_folder() {
    let mut desk = Desk::new();
    let docs = desk.folder(MAC, &id(TOP), "docs");
    desk.settle();
    let plan = desk.file(MAC, &docs, "plan.md", "one");
    // It hears the news, sends the contents, and the answer to making it gets lost.
    desk.on(MAC).line.breaks_in(2, true);
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).settle().unwrap();
    desk.write(DANA, &plan, "by Dana");
    desk.on(DANA).settle().unwrap();
    let trash = op::Trash {
        r#ref: docs.clone().into(),
        base: None,
    };
    desk.do_it(MAC, trash).unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    assert_eq!(desk.text(MAC, "/docs/plan.md").unwrap(), "by Dana");
    assert_eq!(desk.text(DANA, "/docs/plan.md").unwrap(), "by Dana");
}

/// Without a connection, Dana changes a file, throws it away and makes a new one with
/// another name. Somebody else changed the first one too and gave it that very name. It
/// stays then, and Dana's new one has to step aside.
#[test]
fn a_file_that_comes_back_does_not_share_its_new_name() {
    let mut desk = Desk::new();
    let docs = desk.file(MAC, &id(TOP), "docs", "one");
    desk.settle();
    desk.on(DANA).line.plug(false);
    desk.write(DANA, &docs, "by Dana");
    let trash = op::Trash {
        r#ref: docs.clone().into(),
        base: None,
    };
    desk.do_it(DANA, trash).unwrap();
    desk.file(DANA, &id(TOP), "a", "new");
    desk.write(MAC, &docs, "by Sam");
    let rename = op::Move {
        r#ref: docs.clone().into(),
        to: None,
        name: Some("a".into()),
        base: None,
        rename: false,
    };
    desk.do_it(MAC, rename).unwrap();
    desk.on(MAC).settle().unwrap();
    desk.on(DANA).line.plug(true);
    for _ in 0..200 {
        let more = desk.on(DANA).step().unwrap();
        assert_eq!(desk.on(DANA).twice(), None);
        if !more {
            break;
        }
    }
    desk.settle();
    desk.0.look().unwrap();
    assert_eq!(desk.text(DANA, "/a").unwrap(), "by Sam");
}

/// Sam's phone puts a file in one folder and throws another one away. The Mac knows
/// of neither, throws the first folder away and moves the file into the second. So
/// both folders are gone, and nobody threw the file away.
#[test]
fn a_file_does_not_go_with_two_folders_that_it_was_moved_into() {
    let mut desk = Desk::new();
    let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
    let docs = desk.folder(MAC, &id(TOP), "docs");
    let work = desk.folder(MAC, &id(TOP), "work");
    desk.settle();
    desk.on(MAC).line.plug(false);
    let to = |folder: &NodeId| op::Move {
        r#ref: plan.clone().into(),
        to: Some(folder.clone().into()),
        name: None,
        base: None,
        rename: false,
    };
    let trash = |folder: &NodeId| op::Trash {
        r#ref: folder.clone().into(),
        base: None,
    };
    desk.do_it(PHONE, to(&docs)).unwrap();
    desk.do_it(PHONE, trash(&work)).unwrap();
    desk.on(PHONE).settle().unwrap();
    desk.do_it(MAC, trash(&docs)).unwrap();
    desk.do_it(MAC, to(&work)).unwrap();
    desk.on(MAC).line.plug(true);
    desk.settle();
    desk.0.look().unwrap();
    assert!(!desk.world().is_trashed(&plan));
    assert_eq!(desk.text(DANA, "/docs/plan.md").unwrap(), "one");
}

/// Only one program may work on what a device holds.
#[test]
fn a_device_is_open_once() {
    let mut desk = Desk::new();
    let device = desk.device(MAC);
    let again = desk.on(MAC).open_again();
    assert!(matches!(again, Err(crate::Error::InUse { .. })));
    drop(device);
}
