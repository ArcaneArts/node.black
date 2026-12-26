//! The server is put back from a backup, and devices know more than it does.

use super::closer::{DANA, Desk, MAC, PHONE, event};
use super::faults::with_flaw;
use super::world::{TOP, id};
use crate::cache::hash_of;
use crate::{NoPlace, Note, older};
use nbk_core::{Level, NodeId, Request, name_key, op};
use nbk_driver::{Change, Record};

/// Every test runs twice: once with a server that noticed, so that it goes on
/// with new numbers, and once with one that did not, because all of it was put
/// back. That one gives out the same numbers again, for other changes.
fn both_ways(test: impl Fn(bool)) {
    test(true);
    test(false);
}

impl Desk {
    /// The path of everything that is on the server and not in the trash.
    fn paths(&self) -> Vec<(String, NodeId)> {
        let world = self.world();
        let there = world.nodes.keys().filter(|id| !world.is_trashed(id));
        let mut paths: Vec<_> = there
            .map(|id| {
                let way = world.way(id);
                let names = way.iter().map(|id| world.nodes[id].name.as_str());
                (names.collect::<Vec<_>>().join("/"), id.clone())
            })
            .collect();
        paths.sort();
        paths
    }
    /// The same without the IDs.
    fn there(&self) -> Vec<String> {
        self.paths()
            .into_iter()
            .skip(1)
            .map(|(path, _)| path)
            .collect()
    }
    /// What a file on the server says.
    fn says(&self, path: &str) -> String {
        let paths = self.paths();
        let found = paths.iter().find(|(there, _)| there == path);
        let (_, id) = found.unwrap_or_else(|| panic!("{path} is not in {paths:?}"));
        let world = self.world();
        let hash = world.nodes[id].hash().unwrap();
        String::from_utf8(world.blobs[hash].clone()).unwrap()
    }
    fn title(&self, calendar: &NodeId, event: &str) -> Option<String> {
        let world = self.world();
        let key = ("event".to_owned(), event.to_owned());
        let record = world.nodes[calendar].records.get(&key)?;
        Some(record.1["title"].as_str()?.to_owned())
    }
    /// Somebody writes who only uses the web, so no device knows of it.
    fn web(&mut self, op: impl Into<op::Op>) {
        let request = Request::from(op.into());
        self.world().run(&id("dana"), request, None).unwrap();
    }
    fn web_writes(&mut self, node: &NodeId, text: &str) {
        let upload = Request::from(op::Op::from(op::Upload { label: None }));
        let bytes = Some(text.as_bytes().to_vec());
        self.world().run(&id("dana"), upload, bytes).unwrap();
        self.web(op::Write {
            r#ref: node.clone().into(),
            text: None,
            blob: Some(hash_of(text.as_bytes())),
            base: None,
        });
    }
    /// Nothing waits for an answer any more, and everybody has the same.
    fn all_is_well(&mut self) {
        self.settle();
        self.0.look().unwrap();
        for who in [MAC, DANA, PHONE] {
            let device = self.device(who);
            assert_eq!(
                device.it.db.read(older::left).unwrap(),
                Vec::<NodeId>::new()
            );
        }
    }
}

/// Dana wrote after the server was put back. Sam's Mac had a later change than
/// the server has now, and must still hear of it. What the Mac had stays too, and
/// two devices that have it make one copy.
#[test]
fn a_device_hears_what_others_write_after_that() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        desk.settle();
        let backup = desk.world().clone();
        for text in ["two", "three", "four"] {
            desk.write(MAC, &plan, text);
            desk.settle();
        }
        desk.world().put_back(backup, skips);
        desk.web_writes(&plan, "Dana, after that");
        desk.settle();
        assert_eq!(desk.text(MAC, "/plan.md").unwrap(), "Dana, after that");
        assert_eq!(desk.there(), ["/plan (before the restore).md", "/plan.md"]);
        assert_eq!(desk.says("/plan (before the restore).md"), "four");
        desk.write(MAC, &plan, "Sam, on top of what Dana wrote");
        desk.all_is_well();
        assert_eq!(desk.says("/plan.md"), "Sam, on top of what Dana wrote");
        assert_eq!(desk.there().len(), 2);
    });
}

/// What was made after the backup is only on devices. It comes back with the same
/// IDs, so links to it still work, and there is one of each.
#[test]
fn what_the_server_does_not_know_comes_back() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let inner = desk.folder(MAC, &docs, "inner");
        desk.file(DANA, &id(TOP), "note.txt", "by Dana");
        desk.file(MAC, &inner, "plan.md", "in a folder in a folder");
        let calendar = desk.file(MAC, &inner, "team.cal", "");
        desk.merge(
            MAC,
            &calendar,
            vec![event("e1", "Lunch"), event("e2", "Tea")],
        );
        desk.settle();
        let before = desk.paths();
        assert_eq!(before.len(), 6);
        desk.world().put_back(backup, skips);
        assert_eq!(desk.paths().len(), 1);
        desk.all_is_well();
        assert_eq!(desk.paths(), before);
        assert_eq!(desk.says("/docs/inner/plan.md"), "in a folder in a folder");
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Lunch");
        assert_eq!(desk.title(&calendar, "e2").unwrap(), "Tea");
        assert_eq!(desk.events(DANA, &calendar).len(), 2);
    });
}

/// The backup is from after the last news the Mac heard, and from before its own
/// change. So the server still has the change the Mac knows by its number, and only
/// a new start says that something may be gone.
#[test]
fn an_answer_from_a_moment_ago_is_doubted_too() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.calendar(MAC, "team.cal");
        desk.settle();
        let backup = desk.world().clone();
        desk.file(MAC, &id(TOP), "plan.md", "one");
        desk.merge(MAC, &calendar, vec![event("e1", "Lunch")]);
        let mac = desk.device(MAC);
        while !mac
            .it
            .db
            .read(crate::waiting::everything)
            .unwrap()
            .is_empty()
        {
            desk.on(MAC).step().unwrap();
        }
        assert_eq!(desk.says("/plan.md"), "one");
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/plan.md", "/team.cal"]);
        assert_eq!(desk.says("/plan.md"), "one");
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Lunch");
    });
}

/// The server only starts again. Then nobody asks for everything once more.
#[test]
fn a_new_start_alone_costs_nothing() {
    let mut desk = Desk::new();
    desk.file(MAC, &id(TOP), "plan.md", "one");
    desk.settle();
    desk.world().restart();
    let mac = desk.device(MAC);
    mac.it.catch_up().unwrap();
    assert!(!mac.it.db.read(crate::about::again).unwrap());
    assert!(mac.it.db.read(older::left).unwrap().is_empty());
}

/// Records go back in one by one. What somebody did since is right.
#[test]
fn records_come_back_and_nothing_newer_is_changed() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
        let first = ["same", "changed", "removed", "edited"];
        let first = first.map(|name| event(name, "first"));
        desk.merge(MAC, &calendar, first.to_vec());
        desk.settle();
        let backup = desk.world().clone();
        let later = vec![event("changed", "later"), event("new", "later")];
        desk.merge(MAC, &calendar, later);
        desk.settle();
        // Not sent yet when it happens.
        desk.on(MAC).line.plug(false);
        let place = Record::new("event", "new").with("place", "here");
        desk.merge(MAC, &calendar, vec![Change::Patch(place)]);
        desk.world().put_back(backup, skips);
        let merge = |change| op::Merge {
            r#ref: calendar.clone().into(),
            base: 0,
            changes: vec![change],
            mine: None,
            at: None,
        };
        let kind = "event".to_owned();
        let gone = "removed".to_owned();
        desk.web(merge(Change::Remove { kind, id: gone }));
        desk.web(merge(event("edited", "since")));
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.title(&calendar, "same").unwrap(), "first");
        assert_eq!(desk.title(&calendar, "removed"), None);
        assert_eq!(desk.title(&calendar, "edited").unwrap(), "since");
        assert_eq!(desk.title(&calendar, "changed").unwrap(), "first");
        assert_eq!(desk.title(&calendar, "new").unwrap(), "later");
        let new = desk.events(DANA, &calendar);
        let new = new.iter().find(|event| event.id == "new").unwrap();
        assert_eq!(new.text("place"), "here");
        // The one that is different is in the notes, and not lost.
        for who in [MAC, DANA] {
            let notes = desk.notes(who);
            let is_it = |note: &&Note| matches!(note, Note::Refused { was, .. } if was.to_string().contains("later"));
            assert_eq!(notes.iter().filter(is_it).count(), 1, "{notes:?}");
        }
    });
}

/// Dana's PC was off for all of it. By then the Mac had made everything again, and
/// somebody had gone on from there.
#[test]
fn a_device_that_comes_late_changes_nothing_newer() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
        desk.merge(
            MAC,
            &calendar,
            vec![event("e1", "Lunch"), event("e2", "Tea")],
        );
        desk.settle();
        desk.on(DANA).line.plug(false);
        desk.write(MAC, &plan, "two");
        desk.settle();
        desk.world().put_back(backup, skips);
        desk.settle();
        desk.merge(MAC, &calendar, vec![event("e1", "Late lunch")]);
        let kind = "event".to_owned();
        let gone = "e2".to_owned();
        desk.merge(MAC, &calendar, vec![Change::Remove { kind, id: gone }]);
        desk.settle();
        desk.on(DANA).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.says("/plan.md"), "two");
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Late lunch");
        assert_eq!(desk.title(&calendar, "e2"), None);
    });
}

/// Two devices are about to make the same thing again, and one is faster.
#[test]
fn the_same_thing_is_made_again_once() {
    both_ways(|skips| {
        for renamed in [false, true] {
            let mut desk = Desk::new();
            desk.settle();
            let backup = desk.world().clone();
            let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
            let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
            desk.merge(MAC, &calendar, vec![event("e1", "Lunch")]);
            desk.settle();
            desk.world().put_back(backup, skips);
            // Dana's PC finds out what is missing, and gets no further.
            let device = desk.device(DANA);
            device.it.catch_up().unwrap();
            for node in [&plan, &calendar] {
                device.it.check(node).unwrap();
            }
            desk.on(DANA).line.plug(false);
            desk.on(MAC).settle().unwrap();
            if renamed {
                let rename = op::Move {
                    r#ref: plan.clone().into(),
                    to: None,
                    name: Some("other.md".into()),
                    base: None,
                    rename: false,
                };
                desk.web(rename);
                desk.web_writes(&plan, "since");
            }
            desk.on(DANA).line.plug(true);
            desk.on(DANA).settle().unwrap();
            desk.all_is_well();
            assert_eq!(desk.title(&calendar, "e1").unwrap(), "Lunch");
            match renamed {
                false => assert_eq!(desk.there(), ["/plan.md", "/team.cal"]),
                true => {
                    let old = "/other (before the restore).md";
                    assert_eq!(desk.there(), [old, "/other.md", "/team.cal"]);
                    assert_eq!(desk.says(old), "one");
                    assert_eq!(desk.says("/other.md"), "since");
                }
            }
        }
    });
}

/// The Mac was cut off right before it put a lost event back in. Meanwhile the PC
/// did, and somebody changed one event and removed another. That stays.
#[test]
fn a_late_device_does_not_write_over_what_is_newer() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
        desk.settle();
        let backup = desk.world().clone();
        let events = ["changed", "removed", "same"].map(|name| event(name, "first"));
        desk.merge(MAC, &calendar, events.to_vec());
        desk.settle();
        desk.world().put_back(backup, skips);
        let mac = desk.device(MAC);
        mac.it.catch_up().unwrap();
        mac.it.check(&calendar).unwrap();
        mac.it.fetch_records(&calendar).unwrap();
        mac.it.compare_records(&calendar).unwrap();
        desk.on(MAC).line.plug(false);
        desk.on(DANA).settle().unwrap();
        desk.merge(DANA, &calendar, vec![event("changed", "since")]);
        let kind = "event".to_owned();
        let gone = "removed".to_owned();
        desk.merge(DANA, &calendar, vec![Change::Remove { kind, id: gone }]);
        desk.on(DANA).settle().unwrap();
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.title(&calendar, "changed").unwrap(), "since");
        assert_eq!(desk.title(&calendar, "removed"), None);
        assert_eq!(desk.title(&calendar, "same").unwrap(), "first");
    });
}

/// The Mac made something and never heard that it worked. The PC saw it, the server
/// was put back, and the PC made it again. The Mac is told that the ID is taken, by
/// its own file.
#[test]
fn what_somebody_else_made_again_is_still_ours() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        // It hears the news, sends the contents, and the answer to making it gets lost.
        desk.on(MAC).line.breaks_in(2, true);
        desk.on(MAC).settle().unwrap();
        assert_eq!(desk.says("/plan.md"), "one");
        desk.write(MAC, &plan, "two");
        desk.on(DANA).settle().unwrap();
        desk.world().put_back(backup, skips);
        desk.on(DANA).settle().unwrap();
        let rename = op::Move {
            r#ref: plan.clone().into(),
            to: None,
            name: Some("other.md".into()),
            base: None,
            rename: false,
        };
        desk.web(rename);
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/other.md"]);
        assert_eq!(desk.says("/other.md"), "two");
    });
}

/// The phone has cleared the older contents, and what it wrote on top was not sent
/// yet. The Mac makes the file again first. What the phone wrote goes on top.
#[test]
fn what_was_never_sent_is_no_older_version() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        desk.settle();
        let phone = desk.device(PHONE);
        desk.on(PHONE).line.plug(false);
        desk.write(PHONE, &plan, "written on the phone");
        phone.it.make_room_for_test(0).unwrap();
        desk.world().put_back(backup, skips);
        // The phone finds out what is missing, and gets no further.
        desk.on(PHONE).line.plug(true);
        phone.it.catch_up().unwrap();
        phone.it.check(&plan).unwrap();
        desk.on(PHONE).line.plug(false);
        desk.on(MAC).settle().unwrap();
        assert_eq!(desk.says("/plan.md"), "one");
        desk.on(PHONE).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/plan.md"]);
        assert_eq!(desk.says("/plan.md"), "written on the phone");
    });
}

/// Somebody throws a calendar away while the Mac has not compared its events yet.
#[test]
fn events_that_were_not_compared_yet_are_kept() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.file(MAC, &id(TOP), "team.cal", "");
        desk.settle();
        let backup = desk.world().clone();
        desk.merge(MAC, &calendar, vec![event("e1", "Lunch")]);
        desk.settle();
        desk.world().put_back(backup, skips);
        let mac = desk.device(MAC);
        mac.it.catch_up().unwrap();
        mac.it.check(&calendar).unwrap();
        mac.it.fetch_records(&calendar).unwrap();
        desk.web(op::Trash {
            r#ref: calendar.clone().into(),
            base: None,
        });
        desk.all_is_well();
        let notes = desk.notes(MAC);
        let is_it = |note: &&Note| matches!(note, Note::Refused { was, .. } if was.to_string().contains("Lunch"));
        assert_eq!(notes.iter().filter(is_it).count(), 1, "{notes:?}");
    });
}

/// Dana moved a file out of a folder and threw the folder away, all without a
/// connection. The server lost the file, and the Mac makes it again where it was.
/// Dana's move still counts, and the file does not go with the folder.
#[test]
fn a_move_that_was_never_sent_still_counts() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.settle();
        let backup = desk.world().clone();
        let plan = desk.file(MAC, &docs, "plan.md", "one");
        desk.settle();
        desk.on(DANA).line.plug(false);
        let out = op::Move {
            r#ref: plan.clone().into(),
            to: Some(id(TOP).into()),
            name: Some("mine.md".into()),
            base: None,
            rename: false,
        };
        desk.do_it(DANA, out).unwrap();
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(DANA, trash).unwrap();
        desk.world().put_back(backup, skips);
        // The PC finds out that the file is missing, and gets no further.
        desk.on(DANA).line.plug(true);
        let pc = desk.device(DANA);
        pc.it.catch_up().unwrap();
        pc.it.check(&plan).unwrap();
        desk.on(DANA).line.plug(false);
        desk.on(MAC).settle().unwrap();
        assert_eq!(desk.says("/docs/plan.md"), "one");
        desk.on(DANA).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/mine.md"]);
        assert_eq!(desk.says("/mine.md"), "one");
    });
}

/// What waits to go out was changed on top of something the server lost.
#[test]
fn what_waits_goes_out_after_that() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let old = desk.file(MAC, &id(TOP), "old.md", "one");
        desk.settle();
        let backup = desk.world().clone();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let plan = desk.file(MAC, &docs, "plan.md", "one");
        let thrown = desk.file(MAC, &docs, "thrown.md", "nobody wants it");
        let calendar = desk.file(MAC, &docs, "team.cal", "");
        let team = Record::new("event", "e3").with("place", "Room 1");
        let events = vec![event("e1", "Lunch"), Change::Put(team)];
        desk.merge(MAC, &calendar, events);
        desk.write(MAC, &old, "two");
        desk.settle();
        desk.on(MAC).line.plug(false);
        let place = Record::new("event", "e1").with("place", "here");
        desk.merge(
            MAC,
            &calendar,
            vec![
                Change::Patch(place),
                event("e2", "Tea"),
                event("e3", "Team"),
            ],
        );
        desk.write(MAC, &plan, "a first try");
        desk.write(MAC, &plan, "written on the way");
        desk.write(MAC, &old, "three");
        desk.file(MAC, &docs, "new.md", "made on the way");
        let trash = op::Trash {
            r#ref: thrown.clone().into(),
            base: None,
        };
        desk.do_it(MAC, trash).unwrap();
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.plug(true);
        // The Mac is first, so nobody else brings anything back for it.
        desk.on(MAC).settle().unwrap();
        assert_eq!(desk.says("/docs/plan.md"), "written on the way");
        assert_eq!(desk.says("/docs/new.md"), "made on the way");
        let versions = desk.world().nodes[&plan].versions.clone();
        let versions = versions.into_iter().map(|(_, hash)| hash);
        let wrote = ["one", "a first try", "written on the way"];
        assert!(versions.eq(wrote.map(|text| hash_of(text.as_bytes()))));
        assert_eq!(desk.says("/old (from Sam's Mac).md"), "three");
        assert!(!desk.there().contains(&"/docs/thrown.md".to_owned()));
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Lunch");
        assert_eq!(desk.title(&calendar, "e2").unwrap(), "Tea");
        desk.all_is_well();
        let events = desk.events(DANA, &calendar);
        let places = events.iter().map(|event| event.text("place"));
        assert!(places.eq(["here", "", "Room 1"]), "{events:?}");
    });
}

/// Dana threw a folder away and was not online yet. After the restore somebody put
/// something in it, and wrote in what was there. That stays.
#[test]
fn what_others_put_in_a_folder_is_not_thrown_away() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let inner = desk.folder(MAC, &docs, "inner");
        let plan = desk.file(MAC, &inner, "plan.md", "one");
        desk.file(MAC, &inner, "old.md", "nobody wants it");
        desk.settle();
        let backup = desk.world().clone();
        desk.file(MAC, &id(TOP), "later.md", "so there is a later change");
        desk.settle();
        desk.on(DANA).line.plug(false);
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(DANA, trash).unwrap();
        desk.world().put_back(backup, skips);
        desk.web_writes(&plan, "written since");
        desk.world().make(
            Some(inner.as_str()),
            "new",
            "new.cal",
            "calendar",
            &id("sam"),
        );
        desk.on(DANA).line.plug(true);
        desk.on(DANA).settle().unwrap();
        let there = desk.there();
        assert!(
            there.contains(&"/docs/inner/new.cal".to_owned()),
            "{there:?}"
        );
        assert!(
            !there.contains(&"/docs/inner/old.md".to_owned()),
            "{there:?}"
        );
        assert_eq!(desk.says("/docs/inner/plan.md"), "written since");
        desk.all_is_well();
    });
}

/// Sam threw a folder away on the phone without ever opening it there, and was not
/// online yet. After the restore Dana put something in it. Nobody threw that away.
#[test]
pub(super) fn what_is_new_in_a_folder_that_was_never_opened_is_not_thrown_away() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.settle();
        assert_eq!(desk.names(PHONE, &id(TOP)), ["docs"]);
        desk.settle();
        let backup = desk.world().clone();
        desk.file(MAC, &id(TOP), "later.md", "so there is a later change");
        desk.settle();
        desk.on(PHONE).line.plug(false);
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(PHONE, trash).unwrap();
        desk.world().put_back(backup, skips);
        desk.on(DANA).settle().unwrap();
        desk.file(DANA, &docs, "new.md", "Dana's");
        desk.on(DANA).settle().unwrap();
        desk.on(PHONE).line.plug(true);
        desk.settle();
        assert_eq!(desk.says("/docs/new.md"), "Dana's");
        desk.all_is_well();
    });
}

/// Somebody threw a folder away after the restore, and never saw what was lost
/// with it. Files come back, as they do whenever somebody changed them, and
/// records stay in the notes.
#[test]
fn what_others_threw_away_without_seeing_it_is_kept() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let plan = desk.file(MAC, &docs, "plan.md", "one");
        desk.file(MAC, &docs, "old.md", "the same as before");
        let calendar = desk.file(MAC, &docs, "team.cal", "");
        desk.settle();
        let backup = desk.world().clone();
        desk.write(MAC, &plan, "two");
        desk.file(MAC, &docs, "new.md", "new");
        desk.merge(MAC, &calendar, vec![event("e1", "Lunch")]);
        desk.settle();
        desk.world().put_back(backup, skips);
        desk.web(op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        });
        desk.all_is_well();
        assert_eq!(desk.there(), ["/docs", "/docs/new.md", "/docs/plan.md"]);
        assert_eq!(desk.says("/docs/plan.md"), "two");
        assert_eq!(desk.says("/docs/new.md"), "new");
        let notes = desk.notes(MAC);
        let is_it = |note: &&Note| matches!(note, Note::Refused { was, .. } if was.to_string().contains("Lunch"));
        assert_eq!(notes.iter().filter(is_it).count(), 1, "{notes:?}");
    });
}

/// Nobody gets to see something because the server was put back. Where a device
/// may not put it, it stays on the device, and people are told.
#[test]
fn what_cannot_go_back_stays_on_the_device() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let open = desk.folder(MAC, &id(TOP), "open");
        desk.settle();
        let backup = desk.world().clone();
        let closed = desk.folder(MAC, &id(TOP), "closed");
        desk.settle();
        desk.world().limit(&closed, true);
        desk.world()
            .share(closed.as_str(), "sam", Some(Level::Write));
        desk.settle();
        desk.file(MAC, &closed, "secret.md", "not for Dana");
        desk.settle();
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/open"]);
        let is_it = |note: &Note| matches!(note, Note::Kept { why: NoPlace::Restored, hash, .. } if *hash == hash_of(b"not for Dana"));
        assert_eq!(desk.notes(MAC).iter().filter(|note| is_it(note)).count(), 1);
        assert!(!desk.notes(DANA).iter().any(is_it));

        // Dana may only read by now. Then it stays where it was, on that PC alone, and
        // it says why.
        let backup = desk.world().clone();
        desk.file(DANA, &open, "by Dana.md", "Dana's");
        desk.on(DANA).settle().unwrap();
        desk.world().put_back(backup, skips);
        desk.world().share(TOP, "dana", Some(Level::Read));
        desk.on(DANA).settle().unwrap();
        assert_eq!(desk.there(), ["/open"]);
        assert_eq!(desk.text(DANA, "/open/by Dana.md").unwrap(), "Dana's");
        let device = desk.device(DANA);
        let waits = device.it.db.read(crate::waiting::everything).unwrap();
        assert!(
            matches!(&waits[..], [wait] if wait.stuck.is_some()),
            "{waits:?}"
        );
    });
}

/// Lee is not let in any more, and Sam writes something. Then the server is put back
/// from before that, and Lee is in again. What Sam wrote stays on Sam's devices, in
/// its place, until Sam says that it may go back.
#[test]
fn whoever_got_in_again_does_not_see_what_was_written_meanwhile() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let plan = desk.file(MAC, &docs, "plan.md", "for everybody");
        let calendar = desk.calendar(MAC, "team.cal");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        let backup = desk.world().clone();
        desk.world().share(TOP, "lee", None);
        desk.settle();
        desk.write(MAC, &plan, "Lee must not know");
        desk.file(MAC, &docs, "about Lee.md", "neither this");
        let deep = desk.folder(MAC, &docs, "a name that says it all");
        desk.file(MAC, &deep, "more.md", "nor that");
        desk.merge(MAC, &calendar, vec![event("e1", "Without Lee")]);
        desk.settle();
        // This one was never sent.
        desk.on(MAC).line.plug(false);
        desk.write(MAC, &plan, "Lee must not know this either");
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.plug(true);
        desk.settle();

        assert_eq!(desk.there(), ["/docs", "/docs/plan.md", "/team.cal"]);
        assert_eq!(desk.says("/docs/plan.md"), "for everybody");
        assert_eq!(desk.title(&calendar, "e1"), None);
        assert_eq!(desk.world().leaks, Vec::<String>::new());
        // It is all there on the Mac, and says why it does not go.
        assert_eq!(
            desk.text(MAC, "/docs/about Lee.md").unwrap(),
            "neither this"
        );
        assert_eq!(
            desk.text(MAC, "/docs/plan.md").unwrap(),
            "Lee must not know this either"
        );
        assert_eq!(desk.events(MAC, &calendar).len(), 1);
        for who in [MAC, DANA] {
            let status = desk.device(who).status().unwrap();
            assert!(status.held && !status.stuck.is_empty(), "{status:?}");
            let why = status.stuck[0].why.to_string();
            assert!(why.contains("access again"), "{why}");
        }
        // Trying again is not saying that it may.
        desk.device(MAC).again().unwrap();
        desk.settle();
        assert_eq!(desk.there().len(), 3);
        // Nobody minds something new, in another place.
        desk.file(MAC, &id(TOP), "new.md", "after that");
        desk.settle();
        assert_eq!(desk.says("/new.md"), "after that");

        // Lee is out again, and Sam says so. Dana does not have to say anything.
        desk.world().share(TOP, "lee", None);
        desk.device(MAC).give_back().unwrap();
        desk.settle();
        assert_eq!(desk.world().leaks, Vec::<String>::new());
        assert_eq!(desk.says("/docs/about Lee.md"), "neither this");
        assert_eq!(
            desk.says("/docs/a name that says it all/more.md"),
            "nor that"
        );
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Without Lee");
        for who in [MAC, DANA, PHONE] {
            desk.device(who).give_back().unwrap();
        }
        desk.all_is_well();
        let there = desk.there();
        let copies = there.iter().filter(|path| path.contains("plan"));
        assert!(copies.count() <= 3, "{there:?}");
        for who in [MAC, DANA, PHONE] {
            let status = desk.device(who).status().unwrap();
            assert!(!status.held && status.stuck.is_empty(), "{status:?}");
        }
    });
}

/// After a restore, nothing of Sam's phone may go back yet. A folder that it threw away
/// before has to wait too: something was moved out of it first, and is still in there on
/// the server, with a new file by Dana.
#[test]
fn a_folder_does_not_go_before_what_is_held_back_in_it() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let inner = desk.folder(MAC, &docs, "inner");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        desk.names(PHONE, &docs);
        desk.names(PHONE, &inner);
        desk.settle();
        let backup = desk.world().clone();
        desk.world().share(TOP, "lee", None);
        desk.settle();
        desk.on(PHONE).line.plug(false);
        let out = op::Move {
            r#ref: inner.clone().into(),
            to: Some(id(TOP).into()),
            name: None,
            base: None,
            rename: false,
        };
        desk.do_it(PHONE, out).unwrap();
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(PHONE, trash).unwrap();
        desk.world().put_back(backup, skips);
        desk.on(DANA).settle().unwrap();
        desk.file(DANA, &inner, "new.md", "Dana's");
        desk.on(DANA).settle().unwrap();
        desk.on(PHONE).line.plug(true);
        desk.settle();
        assert_eq!(desk.says("/docs/inner/new.md"), "Dana's");
        for who in [MAC, DANA, PHONE] {
            desk.device(who).give_back().unwrap();
        }
        desk.all_is_well();
        assert_eq!(desk.there(), ["/inner", "/inner/new.md"]);
        assert_eq!(desk.says("/inner/new.md"), "Dana's");
    });
}

/// The same with a file that Dana changed after the restore. Sam's Mac wrote to it too,
/// and may not send that yet. Sam throws the folder away, and never saw what Dana wrote.
#[test]
fn a_folder_does_not_go_with_a_version_that_nobody_here_saw() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let plan = desk.file(MAC, &docs, "plan.md", "one");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        let backup = desk.world().clone();
        desk.world().share(TOP, "lee", None);
        desk.settle();
        desk.on(MAC).line.plug(false);
        desk.write(MAC, &plan, "Sam's");
        desk.world().put_back(backup, skips);
        desk.web_writes(&plan, "Dana's");
        desk.on(MAC).line.plug(true);
        desk.settle();
        assert_eq!(desk.text(MAC, "/docs/plan.md").unwrap(), "Sam's");
        let trash = op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        };
        desk.do_it(MAC, trash).unwrap();
        desk.settle();
        assert_eq!(desk.says("/docs/plan.md"), "Dana's");
        assert_eq!(desk.text(MAC, "/docs/plan.md").unwrap(), "Dana's");
    });
}

/// Sam made a calendar in a folder without a connection, and moved it to another one.
/// The server was put back and lost the first folder, and others threw the second away.
/// The calendar is in a new folder with that name.
#[test]
fn what_was_moved_on_is_not_made_in_a_folder_that_is_gone() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let work = desk.folder(MAC, &id(TOP), "work");
        desk.settle();
        let backup = desk.world().clone();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.settle();
        desk.on(MAC).line.plug(false);
        let calendar = desk.file(MAC, &docs, "team.cal", "");
        let on = op::Move {
            r#ref: calendar.clone().into(),
            to: Some(work.clone().into()),
            name: None,
            base: None,
            rename: false,
        };
        desk.do_it(MAC, on).unwrap();
        desk.world().put_back(backup, skips);
        // The Mac hears of the restore, and then of the folder that went. Only after that
        // it asks for the other one.
        desk.on(MAC).line.plug(true);
        desk.device(MAC).nudge();
        desk.on(MAC).step().unwrap();
        let trash = op::Trash {
            r#ref: work.clone().into(),
            base: None,
        };
        desk.web(trash);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/docs", "/work", "/work/team.cal"]);
    });
}

/// Two folders changed places since the backup, and one of them got another name a few
/// times. After the restore each is where it was, and has fewer revisions than before.
/// A device that hears of one first must not take what it knew of the other for new.
#[test]
fn folders_that_changed_places_are_as_the_server_has_them() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let outer = desk.folder(MAC, &id(TOP), "outer");
        let inner = desk.folder(MAC, &outer, "inner");
        desk.settle();
        let backup = desk.world().clone();
        let to = |node: &NodeId, to: Option<&NodeId>, name: Option<&str>| op::Move {
            r#ref: node.clone().into(),
            to: to.map(|to| to.clone().into()),
            name: name.map(Into::into),
            base: None,
            rename: false,
        };
        let top = id(TOP);
        desk.do_it(MAC, to(&inner, Some(&top), None)).unwrap();
        desk.do_it(MAC, to(&outer, Some(&inner), None)).unwrap();
        for name in ["one", "two", "three"] {
            for node in [&outer, &inner] {
                desk.do_it(MAC, to(node, None, Some(name))).unwrap();
            }
            desk.settle();
        }
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        for who in [MAC, DANA] {
            assert_eq!(desk.names(who, &id(TOP)), ["outer"]);
            assert_eq!(desk.names(who, &outer), ["inner"]);
        }
    });
}

/// The same with a folder that the Mac let go of: it was thrown away and closed, and the
/// Mac found that out by itself.
#[test]
fn what_we_let_go_of_a_moment_ago_is_there_again() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(DANA, &id(TOP), "docs");
        desk.settle();
        let backup = desk.world().clone();
        desk.web(op::Trash {
            r#ref: docs.clone().into(),
            base: None,
        });
        desk.world().limit(&docs, true);
        let device = desk.device(MAC);
        assert_eq!(device.it.check(&docs).unwrap(), None);
        device.it.look(&id(TOP)).unwrap();
        assert!(desk.names(MAC, &id(TOP)).is_empty());
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        assert_eq!(desk.names(MAC, &id(TOP)), ["docs"]);
    });
}

/// Dana's device hears that a folder was made, and at the same time that it is in the trash
/// by now. Then the connection ends, and the server is put back to when it was not.
#[test]
fn what_we_only_heard_of_in_the_trash_is_there_again() {
    // The news comes in parts, and this ends after one of the first questions.
    for questions in 0..4 {
        both_ways(|skips| {
            let mut desk = Desk::new();
            let closed = desk.folder(MAC, &id(TOP), "closed");
            desk.settle();
            desk.world().limit(&closed, true);
            desk.settle();
            desk.on(DANA).line.plug(false);
            let docs = desk.folder(MAC, &id(TOP), "docs");
            desk.on(MAC).settle().unwrap();
            // Nothing that Dana hears of, so there is nothing else to doubt.
            for n in 0..9 {
                let (into, node) = (Some(closed.as_str()), format!("hidden-{n}"));
                desk.world().make(into, &node, &node, "folder", &id("sam"));
            }
            let backup = desk.world().clone();
            let trash = op::Trash {
                r#ref: docs.into(),
                base: None,
            };
            desk.do_it(MAC, trash).unwrap();
            desk.on(MAC).settle().unwrap();
            desk.on(DANA).line.plug(true);
            desk.on(DANA).line.breaks_in(questions, false);
            desk.device(DANA).nudge();
            desk.on(DANA).step().unwrap();
            desk.world().put_back(backup, skips);
            desk.on(DANA).line.plug(true);
            desk.all_is_well();
            assert!(desk.names(DANA, &id(TOP)).contains(&"docs".into()));
        });
    }
}

/// The server lost an event. Before the Mac could compare its own with what is there now,
/// somebody threw away the folder that the calendar is in. The event is in the notes.
#[test]
fn an_event_that_was_not_compared_yet_does_not_go_with_the_folder() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        let calendar = desk.file(MAC, &docs, "team.cal", "");
        desk.settle();
        let backup = desk.world().clone();
        desk.merge(MAC, &calendar, vec![event("e1", "only here")]);
        desk.settle();
        desk.on(DANA).line.plug(false);
        desk.on(PHONE).line.plug(false);
        desk.world().put_back(backup, skips);
        desk.device(MAC).nudge();
        let is_there = |desk: &mut Desk| {
            let read = |c: &_| crate::records::told(c, &calendar, "event", "e1");
            desk.device(MAC).it.db.read(read).unwrap().is_some()
        };
        for _ in 0..30 {
            if is_there(&mut desk) {
                desk.on(MAC).step().unwrap();
            }
        }
        assert!(!is_there(&mut desk));
        desk.web(op::Trash {
            r#ref: docs.into(),
            base: None,
        });
        desk.on(MAC).settle().unwrap();
        let notes = format!("{:?}", desk.notes(MAC));
        assert!(notes.contains("only here"), "{notes}");
    });
}

/// The Mac came across a folder that had just been closed to Sam, and before it heard of
/// that change, the server was put back to a moment ago. The folder is open again.
#[test]
fn what_was_closed_a_moment_ago_is_open_again() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(DANA, &id(TOP), "docs");
        desk.settle();
        let backup = desk.world().clone();
        desk.world().limit(&docs, true);
        let look = |tx: &crate::db::Tx<'_>| crate::nodes::todo(tx, "look", &id(TOP));
        desk.device(MAC).it.note(look).unwrap();
        desk.on(MAC).step().unwrap();
        let closed = |c: &_| Ok(crate::nodes::get(c, &docs)?.is_closed());
        assert!(desk.device(MAC).it.db.read(closed).unwrap());
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        assert!(!desk.device(MAC).it.db.read(closed).unwrap());
    });
}

/// The server is put back twice, and the Mac does not get to compare anything in
/// between. An event that somebody changed after the first time is only on the Mac then.
#[test]
fn what_came_between_two_restores_is_kept() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.calendar(MAC, "team.cal");
        desk.merge(MAC, &calendar, vec![event("e1", "one")]);
        desk.settle();
        let backup = desk.world().clone();
        desk.file(MAC, &id(TOP), "later.md", "so there is a later change");
        desk.settle();
        desk.on(DANA).line.plug(false);
        desk.on(PHONE).line.plug(false);
        desk.world().put_back(backup.clone(), skips);
        desk.web(op::Merge {
            r#ref: calendar.clone().into(),
            base: 0,
            mine: None,
            changes: vec![event("e1", "two")],
            at: None,
        });
        // The Mac hears of the restore and of the change, and no more than that.
        desk.device(MAC).nudge();
        let title = |desk: &mut Desk| {
            let read = |c: &_| crate::records::told(c, &calendar, "event", "e1");
            let told = desk.device(MAC).it.db.read(read).unwrap().unwrap();
            told["title"].as_str().unwrap().to_owned()
        };
        for _ in 0..30 {
            if title(&mut desk) == "one" {
                desk.on(MAC).step().unwrap();
            }
        }
        assert_eq!(title(&mut desk), "two");
        desk.world().put_back(backup, skips);
        for who in [DANA, PHONE] {
            desk.on(who).line.plug(true);
        }
        desk.settle();
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "one");
        let notes = format!("{:?}", desk.notes(MAC));
        assert!(notes.contains("two"), "{notes}");
    });
}

/// Dana gave an event another title. The server was put back and lost the event, and it
/// was there again before Dana's device may send anything, with another place by Sam.
/// Dana never touched the place.
#[test]
fn an_edit_of_a_lost_record_says_no_more_than_it_did() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let calendar = desk.calendar(MAC, "team.cal");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        let backup = desk.world().clone();
        desk.world().share(TOP, "lee", None);
        let lunch = Record::new("event", "e1").with("title", "Lunch");
        let lunch = lunch.with("place", "Kitchen");
        desk.merge(MAC, &calendar, vec![Change::Put(lunch)]);
        desk.settle();
        assert_eq!(desk.events(DANA, &calendar).len(), 1);
        desk.on(DANA).line.plug(false);
        let title = Record::new("event", "e1").with("title", "Dinner");
        desk.merge(DANA, &calendar, vec![Change::Patch(title)]);
        desk.world().put_back(backup, skips);
        desk.on(DANA).line.plug(true);
        desk.settle();
        assert!(desk.device(DANA).status().unwrap().held);
        desk.world().share(TOP, "lee", None);
        desk.device(MAC).give_back().unwrap();
        desk.settle();
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Lunch");
        let place = Record::new("event", "e1").with("place", "Garden");
        desk.merge(MAC, &calendar, vec![Change::Patch(place)]);
        desk.settle();
        desk.device(DANA).give_back().unwrap();
        desk.settle();
        assert_eq!(desk.title(&calendar, "e1").unwrap(), "Dinner");
        let event = desk.events(MAC, &calendar).remove(0);
        assert_eq!(event.text("place"), "Garden");
    });
}

/// The server is put back twice. Lee loses access after the first time, before the Mac
/// is online again, so the Mac never hears of that.
#[test]
fn what_was_closed_before_a_device_came_back_counts_too() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        let backup = desk.world().clone();
        desk.file(MAC, &docs, "one.md", "one");
        desk.settle();
        desk.world().put_back(backup.clone(), skips);
        desk.world().share(TOP, "lee", None);
        desk.settle();
        desk.file(MAC, &docs, "two.md", "without Lee");
        desk.settle();
        assert_eq!(desk.says("/docs/two.md"), "without Lee");
        desk.world().put_back(backup, skips);
        desk.settle();
        assert!(!desk.there().iter().any(|path| path.contains("two")));
        assert!(desk.device(MAC).status().unwrap().held);
        assert_eq!(desk.world().leaks, Vec::<String>::new());
    });
}

/// The Mac is cut off, the server is put back from before Lee lost access, and only
/// then the Mac is let in again. What it never sent is still not for Lee.
#[test]
fn a_device_that_was_cut_off_meanwhile_minds_who_got_in_again() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        let backup = desk.world().clone();
        desk.world().share(TOP, "lee", None);
        desk.settle();
        desk.on(MAC).line.plug(false);
        desk.file(MAC, &docs, "secret.md", "without Lee");
        desk.on(MAC).line.plug(true);
        desk.on(MAC).line.cut_off(true);
        desk.on(MAC).settle().unwrap();
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.cut_off(false);
        desk.settle();
        assert_eq!(desk.there(), ["/docs"]);
        assert!(desk.device(MAC).status().unwrap().held);
        desk.device(MAC).give_back().unwrap();
        desk.settle();
        assert_eq!(desk.says("/docs/secret.md"), "without Lee");
    });
}

/// Nobody lost access since the backup, only before it. Then nobody has to be asked.
#[test]
fn what_was_closed_before_the_backup_is_no_matter() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.world().share(TOP, "lee", Some(Level::Read));
        desk.settle();
        desk.world().share(TOP, "lee", None);
        desk.settle();
        let backup = desk.world().clone();
        // Somebody new is no matter either.
        desk.world().share(TOP, "noor", Some(Level::Read));
        desk.file(MAC, &docs, "plan.md", "one");
        desk.settle();
        desk.world().put_back(backup, skips);
        desk.all_is_well();
        assert_eq!(desk.says("/docs/plan.md"), "one");
        assert!(!desk.device(MAC).status().unwrap().held);
    });
}

/// Without a connection somebody makes a folder in another one, takes it out, and puts
/// the first one into it. The server has lost that first one meanwhile.
#[test]
fn two_folders_that_changed_places_do_not_wait_for_each_other() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.file(MAC, &docs, "plan.md", "one");
        desk.settle();
        desk.on(MAC).line.plug(false);
        let work = desk.folder(MAC, &docs, "work");
        let into = |what: &NodeId, folder: &NodeId| op::Move {
            r#ref: what.clone().into(),
            to: Some(folder.clone().into()),
            name: None,
            base: None,
            rename: false,
        };
        desk.do_it(MAC, into(&work, &id(TOP))).unwrap();
        desk.do_it(MAC, into(&docs, &work)).unwrap();
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.there(), ["/work", "/work/docs", "/work/docs/plan.md"]);
    });
}

/// The Mac renamed a file without a connection, and hears that the server lost it. Then
/// the phone is faster and makes it again, and somebody else takes the new name. So
/// the Mac has to think of a third one, and does not try the second forever.
#[test]
fn a_name_from_before_that_is_taken_by_now_is_not_tried_forever() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        desk.settle();
        desk.on(MAC).line.plug(false);
        let rename = op::Move {
            r#ref: plan.clone().into(),
            to: Some(id(TOP).into()),
            name: Some("work".into()),
            base: None,
            rename: false,
        };
        desk.do_it(MAC, rename).unwrap();
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.plug(true);
        desk.device(MAC).nudge();
        let decided = |device: &crate::Device| {
            let waits = device.it.db.read(|c| crate::waiting::of_node(c, &plan));
            let waits = waits.unwrap();
            let make =
                |w: &crate::waiting::Wait| matches!(w.what, crate::waiting::What::Make { .. });
            waits.iter().any(make)
        };
        for _ in 0..50 {
            if decided(&desk.device(MAC)) {
                break;
            }
            desk.on(MAC).step().unwrap();
        }
        assert!(decided(&desk.device(MAC)), "it is going to make it again");
        desk.on(MAC).line.plug(false);
        desk.on(PHONE).settle().unwrap();
        desk.on(DANA).settle().unwrap();
        desk.file(DANA, &id(TOP), "work", "by Dana");
        desk.on(DANA).settle().unwrap();
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        assert_eq!(desk.says("/work"), "by Dana");
        let there = desk.there();
        assert!(
            there.len() == 2 && there[0].starts_with("/work"),
            "{there:?}"
        );
        let ours = there.iter().find(|path| *path != "/work").unwrap();
        assert_eq!(desk.says(ours), "one");
    });
}

/// Two versions of ours that do not know of each other: one that the server had, and one
/// that somebody wrote while they still saw the version before. Both stay, beside what
/// the server has.
#[test]
fn a_version_that_goes_on_from_another_one_does_not_replace_ours() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        let plan = desk.file(MAC, &id(TOP), "plan.md", "one");
        desk.settle();
        let seen = desk.world().nodes[&plan].rev;
        let backup = desk.world().clone();
        // Nobody else has seen this one.
        desk.write(MAC, &plan, "two");
        desk.on(MAC).settle().unwrap();
        desk.on(MAC).line.plug(false);
        desk.try_write(MAC, &plan, "three, on top of one", Some(seen))
            .unwrap();
        desk.world().put_back(backup, skips);
        desk.on(MAC).line.plug(true);
        desk.all_is_well();
        let all: Vec<_> = desk.there().iter().map(|path| desk.says(path)).collect();
        for text in ["two", "three, on top of one"] {
            assert_eq!(all.iter().filter(|one| *one == text).count(), 1, "{all:?}");
        }
    });
}

/// Somebody else took the name since.
#[test]
fn a_name_that_was_given_away_is_not_taken_back() {
    both_ways(|skips| {
        let mut desk = Desk::new();
        desk.settle();
        let backup = desk.world().clone();
        let docs = desk.folder(MAC, &id(TOP), "docs");
        desk.file(MAC, &docs, "plan.md", "from before");
        desk.settle();
        desk.world().put_back(backup, skips);
        desk.world()
            .make(Some(TOP), "other-docs", "Docs", "folder", &id("dana"));
        desk.world().make(
            Some("other-docs"),
            "other-plan",
            "plan.md",
            "file",
            &id("dana"),
        );
        desk.web_writes(&id("other-plan"), "Dana's");
        desk.all_is_well();
        let there = desk.there();
        assert_eq!(there.len(), 3, "{there:?}");
        assert_eq!(desk.says("/Docs/plan.md"), "Dana's");
        let ours = there.iter().find(|path| path.contains("plan (from"));
        assert_eq!(desk.says(ours.unwrap()), "from before");
        let mut keys: Vec<_> = there.iter().map(|path| name_key(path)).collect();
        keys.dedup();
        assert_eq!(keys.len(), 3);
    });
}

/// The tests notice if a device does one of these things.
#[test]
fn these_flaws_are_noticed() {
    type Test = fn();
    let others: [(&str, Test); 6] = [
        (
            "takes any version of ours for all of them",
            a_version_that_goes_on_from_another_one_does_not_replace_ours,
        ),
        (
            "forgets who lost access when it is cut off",
            a_device_that_was_cut_off_meanwhile_minds_who_got_in_again,
        ),
        (
            "takes it that nobody lost access since",
            what_was_closed_before_a_device_came_back_counts_too,
        ),
        (
            "shows what is from before to whoever got in again",
            whoever_got_in_again_does_not_see_what_was_written_meanwhile,
        ),
        (
            "puts records back over what is newer",
            a_late_device_does_not_write_over_what_is_newer,
        ),
        (
            "does not doubt what it heard a moment ago",
            an_answer_from_a_moment_ago_is_doubted_too,
        ),
    ];
    for (flaw, test) in others {
        let done = std::panic::catch_unwind(|| with_flaw(Some(flaw), test));
        assert!(done.is_err(), "nobody noticed: {flaw}");
    }
    for flaw in [
        "does not notice that the server was put back",
        "lets a restored server take what is only here",
    ] {
        let test = || with_flaw(Some(flaw), a_device_hears_what_others_write_after_that);
        let done = std::panic::catch_unwind(test);
        assert!(done.is_err(), "nobody noticed: {flaw}");
    }
}
