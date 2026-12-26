//! One hard case at a time, in a real folder on this computer.

use super::hands::below;
use super::play::Play;
use super::world::{Line, TOP, id};
use crate::folder::disk::{Disk, NewFile, Seen, Source, ThisDisk};
use crate::{Away, Connect, Decision, Device, Folder, FolderState, Heard, Settings, Step, Why};
use nbk_core::op::{self, Op};
use nbk_core::{Error, Level, NodeId, Request};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use unicode_normalization::UnicodeNormalization;

pub(super) const SAM: usize = 0;
pub(super) const DANA: usize = 1;

/// Sam's Mac has everything in a real folder. Dana's PC has it as well, and no
/// folder.
pub(super) struct Case {
    pub play: Play,
    disks: tempfile::TempDir,
    pub root: PathBuf,
    pub number: i64,
}

/// Text by path. A folder has none.
pub(super) type Tree = BTreeMap<String, Option<String>>;

pub(super) fn tree(of: &[(&str, Option<&str>)]) -> Tree {
    let owned = |(path, text): &(&str, Option<&str>)| ((*path).into(), text.map(Into::into));
    of.iter().map(owned).collect()
}

impl Case {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// The same with a folder that the app put there.
    pub fn made() -> Self {
        Self::connected(|_| {}, Connect::Made)
    }

    /// The same with something in the folder before it is connected.
    pub fn with(before: impl FnOnce(&Path)) -> Self {
        Self::connected(before, Connect::Existing)
    }

    pub fn connected(before: impl FnOnce(&Path), how: Connect) -> Self {
        let mut play = Play::new(1);
        for actor in &mut play.actors {
            // Long enough for everything on the disk to be quiet and looked at.
            actor.naps = 7;
        }
        play.begin().unwrap();
        let disks = tempfile::tempdir().unwrap();
        let root = disks.path().canonicalize().unwrap().join("Work");
        fs::create_dir(&root).unwrap();
        before(&root);
        let device = play.actors[SAM].device();
        let number = device.connect(&id(TOP).into(), &root, how);
        let mut case = Self {
            play,
            disks,
            root,
            number: number.unwrap(),
        };
        case.settle();
        case
    }

    pub fn settle(&mut self) {
        for _ in 0..2 {
            self.play.settle_all().unwrap();
        }
    }

    pub fn device(&mut self, who: usize) -> Device {
        self.play.actors[who].device()
    }

    pub fn folder(&mut self) -> Folder {
        let number = self.number;
        let all = self.device(SAM).folders().unwrap();
        all.into_iter().find(|one| one.id == number).unwrap()
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    pub fn write(&self, path: &str, text: &str) {
        fs::write(self.at(path), text).unwrap();
    }

    /// Everything on the server that is not in the trash.
    pub fn there(&self) -> Tree {
        let world = crate::hold(&self.play.world);
        let mut out = Tree::new();
        for (node, it) in &world.nodes {
            if node.as_str() == TOP || world.is_trashed(node) {
                continue;
            }
            let names = world.way(node).into_iter().skip(1);
            let names: Vec<_> = names.map(|id| world.nodes[&id].name.clone()).collect();
            let text = it.hash().map(|hash| world.blobs[hash].clone());
            let text = text.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            out.insert(names.join("/"), text);
        }
        out
    }

    /// Everything in the real folder.
    pub fn here(&self) -> Tree {
        let (folders, files) = below(&self.root);
        let name = |path: &Path| {
            let path = path.strip_prefix(&self.root).unwrap().display().to_string();
            path.nfc().collect::<String>()
        };
        let folders = folders[1..].iter().map(|path| (name(path), None));
        let files = files.iter().map(|path| {
            let text = fs::read(path).unwrap();
            (
                name(path),
                Some(String::from_utf8_lossy(&text).into_owned()),
            )
        });
        folders.chain(files).collect()
    }

    #[track_caller]
    pub fn both_are(&self, of: &[(&str, Option<&str>)]) {
        let right = tree(of);
        assert_eq!(self.there(), right, "on the server");
        assert_eq!(self.here(), right, "on the disk");
    }

    /// The node at a path, and how many versions it has.
    pub fn node(&self, path: &str) -> (NodeId, usize) {
        let world = crate::hold(&self.play.world);
        let names: Vec<_> = path.split('/').collect();
        let found = world.nodes.iter().find(|(node, _)| {
            let way = world.way(node).into_iter().skip(1);
            let way: Vec<_> = way.map(|id| world.nodes[&id].name.clone()).collect();
            way == names && !world.is_trashed(node)
        });
        let (node, it) = found.unwrap_or_else(|| panic!("{path} is not there"));
        (node.clone(), it.versions.len())
    }

    /// Somebody does something elsewhere.
    pub fn dana(&mut self, op: impl Into<Op>) {
        self.device(DANA).run(Request::from(op.into())).unwrap();
    }

    pub fn dana_writes(&mut self, path: &str, text: &str) {
        let node = self.node(path).0;
        self.dana(op::Write {
            r#ref: node.into(),
            text: Some(text.into()),
            blob: None,
            base: None,
        });
    }

    pub fn dana_makes(&mut self, name: &str, text: Option<&str>) {
        self.dana(op::Create {
            r#in: id(TOP).into(),
            id: None,
            name: name.into(),
            kind: text.is_none().then(|| "folder".into()),
            input: Default::default(),
            text: text.map(Into::into),
            blob: None,
            rename: false,
            dated: None,
        });
    }

    pub fn dana_moves(&mut self, path: &str, to: Option<&str>, name: Option<&str>) {
        let to = to.map(|to| self.node(to).0.into());
        let node = self.node(path).0;
        self.dana(op::Move {
            r#ref: node.into(),
            to,
            name: name.map(Into::into),
            base: None,
            rename: false,
        });
    }

    pub fn whys(&mut self) -> Vec<(String, Why)> {
        let problems = self.folder().problems.into_iter();
        let mut out: Vec<_> = problems
            .map(|one| (one.path.display().to_string(), one.why))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

/// Both sides had something. What is the same is one thing, and what is not is
/// there twice.
#[test]
fn a_folder_with_things_in_it_is_put_together_with_a_node_that_has_some() {
    let mut case = Case::with(|root| {
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(root.join("docs/plan.md"), "ours").unwrap();
        fs::write(root.join("only here.txt"), "here").unwrap();
    });
    case.both_are(&[
        ("docs", None),
        ("docs/plan.md", Some("ours")),
        ("only here.txt", Some("here")),
    ]);
    // Somebody lets go of it, and connects it again after both sides changed.
    let number = case.number;
    case.device(SAM).disconnect(number).unwrap();
    assert!(!case.at(".node.black").exists(), "nothing of ours stays");
    case.write("docs/plan.md", "ours, later");
    case.write("same.txt", "the same");
    case.dana_writes("docs/plan.md", "theirs");
    case.dana_makes("same.txt", Some("the same"));
    case.settle();
    let root = case.root.clone();
    let again = case
        .device(SAM)
        .connect(&id(TOP).into(), &root, Connect::Existing);
    case.number = again.unwrap();
    case.settle();
    case.both_are(&[
        ("docs", None),
        ("docs/plan (from Sam's Mac).md", Some("ours, later")),
        ("docs/plan.md", Some("theirs")),
        ("only here.txt", Some("here")),
        ("same.txt", Some("the same")),
    ]);
}

/// A file that is on another server, where somebody else changes it. All the server
/// knows is that it is different.
#[test]
fn a_file_from_elsewhere_is_like_any_other() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    let node = case.node("plan.md").0;
    crate::hold(&case.play.world).write_there(&node, "from elsewhere");
    case.settle();
    case.both_are(&[("plan.md", Some("from elsewhere"))]);
    // It came once, and nobody sends it back.
    let read = crate::hold(&case.play.world).read;
    case.settle();
    assert_eq!(case.node("plan.md").1, 2);
    assert_eq!(crate::hold(&case.play.world).read, read);
    // Apps do not take the mark for a hash.
    let get = op::Get {
        r#ref: node.clone().into(),
    };
    let answer = case.device(SAM).run(Request::from(Op::from(get)));
    let Ok(crate::Ran::Done(op::Answer::Get(entry))) = answer else {
        panic!("{answer:?}");
    };
    let hash = crate::cache::hash_of(b"from elsewhere");
    assert_eq!(entry.hash, Some(hash));

    // Both change it.
    case.write("plan.md", "from the disk");
    crate::hold(&case.play.world).write_there(&node, "elsewhere again");
    case.settle();
    case.both_are(&[
        ("plan (from Sam's Mac).md", Some("from the disk")),
        ("plan.md", Some("elsewhere again")),
    ]);
}

/// Word, Photoshop and TextEdit write a new file and put it in the place of the
/// old one. Vim moves the old one out of the way first. It stays one node with a
/// history.
#[test]
fn a_file_that_is_saved_by_another_taking_its_place_stays_the_same_node() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    let (node, _) = case.node("plan.md");

    case.write("plan.md.sb-1234", "two");
    fs::rename(case.at("plan.md.sb-1234"), case.at("plan.md")).unwrap();
    case.settle();

    fs::rename(case.at("plan.md"), case.at("plan.md~")).unwrap();
    case.write("plan.md", "three");
    fs::remove_file(case.at("plan.md~")).unwrap();
    case.settle();

    fs::rename(case.at("plan.md"), case.at("~WRL0001.tmp")).unwrap();
    case.write("~WRD0000.tmp", "four");
    fs::rename(case.at("~WRD0000.tmp"), case.at("plan.md")).unwrap();
    fs::remove_file(case.at("~WRL0001.tmp")).unwrap();
    case.settle();

    case.both_are(&[("plan.md", Some("four"))]);
    assert_eq!(case.node("plan.md"), (node, 4));
}

/// Between removing the old file and writing the new one, a program can take a
/// moment. Nothing is thrown away in that moment.
#[test]
fn something_that_is_missing_for_a_moment_is_not_thrown_away() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    let before = case.node("plan.md");
    fs::remove_file(case.at("plan.md")).unwrap();
    let device = case.device(SAM);
    device.look_now(case.number);
    while device.step().unwrap() == Step::Did {}
    assert_eq!(case.node("plan.md"), before, "too quick");
    case.write("plan.md", "one");
    case.settle();
    assert_eq!(case.node("plan.md"), before);
}

/// A program is still writing. Half of a file is never a version.
#[test]
fn a_file_that_is_still_being_written_waits() {
    let mut case = Case::new();
    let device = case.device(SAM);
    let clock = case.play.actors[SAM].clock.clone();
    let mut text = String::new();
    for part in ["one", " and two", " and three"] {
        text += part;
        case.write("film.txt", &text);
        device.look_now(case.number);
        // A second is not long enough, and there is more by then.
        clock.running.fetch_add(1000, Ordering::Relaxed);
        while device.step().unwrap() == Step::Did {}
        assert_eq!(case.there(), tree(&[]));
    }
    case.settle();
    case.both_are(&[("film.txt", Some(&text))]);
    assert_eq!(case.node("film.txt").1, 1);
}

/// Somebody saves a file at some moment while a new version of it arrives, for
/// every moment there is. Both versions are there in the end.
#[test]
fn saving_at_any_moment_loses_nothing() {
    for moment in 0.. {
        let mut case = Case::new();
        case.write("plan.md", "one");
        case.settle();
        case.dana_writes("plan.md", "from Dana");
        case.play.actors[DANA].settle().unwrap();
        let (file, passed) = (case.at("plan.md"), std::cell::Cell::new(0));
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let did = done.clone();
        super::faults::meanwhile(Some(Box::new(move || {
            if passed.replace(passed.get() + 1) == moment {
                fs::write(&file, "from the disk, a moment later").unwrap();
                did.set(true);
            }
        })));
        for _ in 0..2 {
            case.play.actors[SAM].settle().unwrap();
        }
        super::faults::meanwhile(None);
        case.settle();
        if !done.get() {
            assert!(moment > 10, "there are more moments than that");
            return;
        }
        let here = case.here();
        assert_eq!(here, case.there(), "saved at moment {moment}");
        let texts: Vec<_> = here.values().flatten().map(String::as_str).collect();
        assert!(
            texts.contains(&"from the disk, a moment later"),
            "saved at moment {moment}: {here:?}"
        );
        let world = crate::hold(&case.play.world);
        let kept = |text: &str| world.blobs.values().any(|blob| blob == text.as_bytes());
        assert!(kept("from Dana"), "moment {moment}");
    }
}

/// Somebody moves a file away here. Elsewhere it gets another name, and a new file
/// gets the old one.
#[test]
fn a_place_is_only_taken_once_it_is_known_where_the_old_one_went() {
    let mut case = Case::new();
    fs::create_dir(case.at("x")).unwrap();
    case.write("a.txt", "one");
    case.settle();
    let node = case.node("a.txt").0;
    case.dana_moves("a.txt", None, Some("b.txt"));
    case.dana_makes("a.txt", Some("another"));
    case.play.actors[DANA].settle().unwrap();
    fs::rename(case.at("a.txt"), case.at("x/a.txt")).unwrap();
    case.settle();
    assert_eq!(case.there(), case.here());
    assert_eq!(case.there()["a.txt"], Some("another".into()));
    let world = crate::hold(&case.play.world);
    assert_eq!(world.nodes[&node].parent, {
        let x = world.nodes.iter().find(|(_, it)| it.name == "x");
        Some(x.unwrap().0.clone())
    });
}

/// Moves are moves, also of folders with much in them, and not deleting and
/// making.
#[test]
fn moving_and_renaming_keeps_the_nodes() {
    let mut case = Case::new();
    fs::create_dir_all(case.at("a/deep")).unwrap();
    case.write("a/deep/plan.md", "one");
    case.write("a/notes.txt", "notes");
    fs::create_dir(case.at("b")).unwrap();
    case.settle();
    let (folder, plan) = (case.node("a").0, case.node("a/deep/plan.md").0);
    fs::rename(case.at("a"), case.at("b/c")).unwrap();
    fs::rename(case.at("b/c/deep/plan.md"), case.at("Plan B.md")).unwrap();
    case.settle();
    case.both_are(&[
        ("Plan B.md", Some("one")),
        ("b", None),
        ("b/c", None),
        ("b/c/deep", None),
        ("b/c/notes.txt", Some("notes")),
    ]);
    assert_eq!(
        (case.node("b/c").0, case.node("Plan B.md").0),
        (folder, plan)
    );
    // And from elsewhere to the disk, where the file stays the same file.
    let number = |path: PathBuf| ThisDisk.look(&path).unwrap().unwrap().file;
    let before = number(case.at("b/c/notes.txt"));
    case.dana_moves("b/c", Some("b/c").filter(|_| false), Some("d"));
    case.settle();
    assert_eq!(number(case.at("b/d/notes.txt")), before);
}

/// Two names change places, on the disk and elsewhere.
#[test]
fn two_things_can_change_places() {
    let mut case = Case::new();
    case.write("a.txt", "one");
    case.write("b.txt", "two");
    fs::create_dir(case.at("x")).unwrap();
    fs::create_dir(case.at("y")).unwrap();
    case.write("x/in x.txt", "x");
    case.settle();
    let a = case.node("a.txt").0;
    fs::rename(case.at("a.txt"), case.at("c")).unwrap();
    fs::rename(case.at("b.txt"), case.at("a.txt")).unwrap();
    fs::rename(case.at("c"), case.at("b.txt")).unwrap();
    case.settle();
    assert_eq!(case.there()["b.txt"], Some("one".into()));
    let _ = a;
    for (from, to) in [("x", "z"), ("y", "x"), ("z", "y")] {
        case.dana_moves(from, None, Some(to));
        case.play.actors[DANA].settle().unwrap();
    }
    case.settle();
    case.both_are(&[
        ("a.txt", Some("two")),
        ("b.txt", Some("one")),
        ("x", None),
        ("y", None),
        ("y/in x.txt", Some("x")),
    ]);
}

/// The disk was taken out, and on some systems leaves an empty folder. That is not
/// somebody who deleted everything.
#[test]
fn a_disk_that_is_not_there_deletes_nothing() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    let away = case.disks.path().join("taken out");
    fs::rename(&case.root, &away).unwrap();
    case.settle();
    assert_eq!(case.folder().state, FolderState::Away(Away::Missing));
    fs::create_dir(&case.root).unwrap();
    case.dana_writes("plan.md", "two");
    case.settle();
    assert_eq!(case.folder().state, FolderState::Away(Away::Another));
    assert_eq!(case.there(), tree(&[("plan.md", Some("two"))]));
    assert_eq!(case.here(), tree(&[]), "nothing goes to the wrong place");
    fs::remove_dir(&case.root).unwrap();
    fs::rename(&away, &case.root).unwrap();
    case.settle();
    assert_eq!(case.folder().state, FolderState::Fine);
    case.both_are(&[("plan.md", Some("two"))]);
}

/// Somebody made another folder with the old name, with things of its own.
#[test]
fn another_folder_in_the_old_place_is_left_alone() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.write("notes.txt", "notes");
    case.settle();
    fs::remove_dir_all(&case.root).unwrap();
    fs::create_dir(&case.root).unwrap();
    case.write("private.txt", "nobody's business");
    case.settle();
    assert_eq!(case.folder().state, FolderState::Away(Away::Another));
    assert_eq!(case.there().len(), 2, "{:?}", case.there());
    assert_eq!(
        case.here(),
        tree(&[("private.txt", Some("nobody's business"))])
    );
}

/// Somebody tidied up and removed our hidden folder. It is still the same one.
#[test]
fn without_our_mark_it_is_known_by_what_is_in_it() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    fs::remove_dir_all(case.at(".node.black")).unwrap();
    case.write("plan.md", "two");
    case.settle();
    assert_eq!(case.folder().state, FolderState::Fine);
    case.both_are(&[("plan.md", Some("two"))]);
}

/// It was moved while the program did not run, and somebody says where it is.
#[test]
fn a_folder_that_was_moved_goes_on_where_it_is_now() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    case.play.actors[SAM].end();
    let new = case.root.with_file_name("Moved");
    fs::rename(&case.root, &new).unwrap();
    fs::write(new.join("plan.md"), "two").unwrap();
    case.settle();
    assert_eq!(case.folder().state, FolderState::Away(Away::Missing));
    let number = case.number;
    case.device(SAM).moved(number, &new).unwrap();
    case.root = new;
    case.settle();
    assert_eq!(case.folder().state, FolderState::Fine);
    case.both_are(&[("plan.md", Some("two"))]);
}

/// Sam's own folder is always synced to begin with. Then Sam brings a folder from
/// Documents, which goes into that one in the tree. On this computer it stays where
/// it is, and is there only once.
struct Harbor {
    case: Case,
    photos: PathBuf,
    number: i64,
}

impl Harbor {
    fn new() -> Self {
        let mut case = Case::made();
        case.write("own.txt", "own");
        case.settle();
        let photos = case.disks.path().canonicalize().unwrap().join("Harbor");
        fs::create_dir_all(photos.join("raw")).unwrap();
        fs::write(photos.join("raw/1.jpg"), "one").unwrap();
        let number = case.device(SAM).bring(&photos, &id(TOP).into(), None);
        let number = number.unwrap();
        case.settle();
        Self {
            case,
            photos,
            number,
        }
    }

    fn photo(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.photos.join(name)).ok()
    }

    #[track_caller]
    fn all_is_well(&mut self) {
        for folder in self.case.device(SAM).folders().unwrap() {
            let fine = (&FolderState::Fine, 0);
            assert_eq!((&folder.state, folder.left), fine, "{folder:?}");
        }
    }
}

#[test]
fn a_folder_of_its_own_is_left_out_of_the_one_around_it() {
    let mut it = Harbor::new();
    it.all_is_well();
    let there = tree(&[
        ("Harbor", None),
        ("Harbor/raw", None),
        ("Harbor/raw/1.jpg", Some("one")),
        ("own.txt", Some("own")),
    ]);
    assert_eq!(it.case.there(), there);
    assert_eq!(it.case.here(), tree(&[("own.txt", Some("own"))]));
    // Both go on by themselves, in both directions.
    fs::write(it.photos.join("2.jpg"), "two").unwrap();
    it.case.write("own.txt", "mine");
    it.case.dana_writes("Harbor/raw/1.jpg", "one, by Dana");
    it.case.settle();
    it.all_is_well();
    assert_eq!(it.photo("raw/1.jpg"), Some("one, by Dana".into()));
    assert_eq!(it.case.there()["Harbor/2.jpg"], Some("two".into()));
    assert_eq!(it.case.here(), tree(&[("own.txt", Some("mine"))]));
    // The same node cannot have two.
    let free = tempfile::tempdir().unwrap();
    let harbor = it.case.node("Harbor").0;
    let twice = it.case.device(SAM);
    let twice = twice.connect(&harbor.into(), free.path(), Connect::Existing);
    assert!(matches!(twice, Err(Error::Refused { .. })), "{twice:?}");
}

/// Once it has no folder of its own any more, it is in the one around it like
/// everything else.
#[test]
fn a_folder_that_is_let_go_comes_into_the_one_around_it() {
    for put_away in [true, false] {
        let mut it = Harbor::new();
        let device = it.case.device(SAM);
        if put_away {
            device.put_away(it.number).unwrap();
        } else {
            device.disconnect(it.number).unwrap();
        }
        it.case.settle();
        assert_eq!(it.case.here(), it.case.there(), "put away: {put_away}");
        let stays = (!put_away).then(|| "one".to_owned());
        assert_eq!(it.photo("raw/1.jpg"), stays);
    }
}

/// Somebody makes a folder with the same name by hand, next to where it would be.
#[test]
fn the_same_name_by_hand_is_another_folder() {
    let mut it = Harbor::new();
    fs::create_dir(it.case.at("Harbor")).unwrap();
    it.case.write("Harbor/other.txt", "other");
    it.case.settle();
    it.all_is_well();
    assert_eq!(
        it.photo("other.txt"),
        None,
        "it is not the one in Documents"
    );
    let there = it.case.there();
    let other: Vec<_> = there
        .keys()
        .filter(|path| path.ends_with("other.txt"))
        .collect();
    assert_eq!(other.len(), 1, "{there:?}");
    assert!(!other[0].starts_with("Harbor/"), "{there:?}");
    assert_eq!(it.case.here()[other[0].as_str()], Some("other".into()));
}

/// The folder around it is thrown away on this computer. What was never on the disk
/// there stays, and so does the folder in Documents.
#[test]
fn throwing_away_what_is_around_it_leaves_it_alone() {
    let mut it = Harbor::new();
    it.case.dana_makes("projects", None);
    it.case.settle();
    it.case.dana_moves("Harbor", Some("projects"), None);
    it.case.settle();
    it.case.write("projects/old.txt", "old");
    it.case.settle();
    it.all_is_well();
    fs::remove_dir_all(it.case.at("projects")).unwrap();
    it.case.settle();
    let there = it.case.there();
    assert!(there.contains_key("projects/Harbor/raw/1.jpg"), "{there:?}");
    assert!(!there.contains_key("projects/old.txt"), "{there:?}");
    assert_eq!(it.photo("raw/1.jpg"), Some("one".into()));
}

/// If a folder cannot be connected, nothing of the try is left.
#[test]
fn a_folder_that_cannot_be_brought_leaves_nothing_behind() {
    let mut it = Harbor::new();
    let before = it.case.there();
    let device = it.case.device(SAM);
    let deep = it.photos.join("raw");
    let twice = device.bring(&deep, &id(TOP).into(), None);
    assert!(matches!(twice, Err(Error::Refused { .. })), "{twice:?}");
    let free = tempfile::tempdir().unwrap();
    let nowhere = device.bring(free.path(), &"/not there".parse().unwrap(), None);
    assert!(nowhere.is_err());
    it.case.settle();
    assert_eq!(it.case.there(), before);
    assert_eq!(it.case.device(SAM).folders().unwrap().len(), 2);
}

/// A folder is connected around one that has its own already.
#[test]
fn a_folder_around_another_one_leaves_that_out_too() {
    let mut case = Case::new();
    let number = case.number;
    case.device(SAM).disconnect(number).unwrap();
    case.dana_makes("inner", None);
    case.dana_makes("own.txt", Some("own"));
    case.settle();
    let inner = case.disks.path().canonicalize().unwrap().join("Inner");
    let node = case.node("inner").0;
    let device = case.device(SAM);
    device.connect(&node.into(), &inner, Connect::Made).unwrap();
    fs::write(inner.join("a.txt"), "a").unwrap();
    case.settle();
    let root = case.root.clone();
    let around = device.connect(&id(TOP).into(), &root, Connect::Existing);
    case.number = around.unwrap();
    case.settle();
    assert_eq!(case.here(), tree(&[("own.txt", Some("own"))]));
    assert_eq!(case.there()["inner/a.txt"], Some("a".into()));
    // What is on the disk in one folder is not taken out of there.
    case.dana_makes("later", None);
    case.settle();
    let later = case.node("later").0;
    let free = tempfile::tempdir().unwrap();
    let no = device.connect(&later.into(), free.path(), Connect::Existing);
    assert!(matches!(no, Err(Error::Refused { .. })), "{no:?}");
}

/// What would end badly is refused right away, with a reason.
#[test]
fn some_folders_cannot_be_connected() {
    let mut case = Case::new();
    let device = case.device(SAM);
    case.dana_makes("other", None);
    case.settle();
    let other = case.node("other").0;
    fs::create_dir(case.at("inside")).unwrap();
    let git = case.disks.path().join("code");
    fs::create_dir_all(git.join(".git")).unwrap();
    let state = case.play.actors[SAM].disk();
    let around = case.disks.path().to_owned();
    #[allow(deprecated)]
    let home = std::env::home_dir().unwrap();
    let mut wrong = vec![
        case.root.clone(),
        case.at("inside"),
        around,
        git,
        state.clone(),
        state.join("contents"),
        state.parent().unwrap().to_owned(),
        PathBuf::from("/"),
        home.clone(),
        case.disks.path().join("not there"),
    ];
    wrong.extend(home.parent().map(PathBuf::from));
    for path in wrong {
        let done = device.connect(&other.clone().into(), &path, Connect::Existing);
        assert!(done.is_err(), "{} was connected", path.display());
    }
    // The same node twice, and one that is on the disk in another already.
    let free = tempfile::tempdir().unwrap();
    for node in [id(TOP), other] {
        let done = device.connect(&node.into(), free.path(), Connect::Existing);
        let why = done.unwrap_err();
        assert!(matches!(why, Error::Refused { .. }), "{why}");
    }
}

/// Two devices on one folder, such as one on a shared disk, would undo each
/// other's work.
#[test]
fn one_folder_belongs_to_one_device() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    let root = case.root.clone();
    let device = case.device(DANA);
    let number = device
        .connect(&id(TOP).into(), &root, Connect::Existing)
        .unwrap();
    case.settle();
    let folder = device.folders().unwrap().remove(0);
    let by = FolderState::Away(Away::TakenBy("Sam's Mac".into()));
    assert_eq!((folder.id, folder.state), (number, by));
    case.both_are(&[("plan.md", Some("one"))]);
}

/// Names that some systems do not have, or have in two ways.
#[test]
fn names_come_back_the_way_they_were() {
    let mut case = Case::new();
    let long = format!("{}.txt", "n".repeat(251));
    // A Mac writes this é as two characters.
    let two = "Cafe\u{301}.txt";
    for name in ["a:b?.txt", "CON", "aux.txt", "dot.", two, &long] {
        case.write(name, name);
    }
    case.settle();
    let there = case.there();
    for name in ["a:b?.txt", "CON", "aux.txt", "dot.", "Caf\u{e9}.txt", &long] {
        assert!(there.contains_key(name), "{name} is missing: {there:?}");
    }
    assert_eq!(there.len(), 6);
    assert_eq!(case.folder().left, 0);
    // Changing it elsewhere finds the same file again.
    case.dana_writes("Caf\u{e9}.txt", "elsewhere");
    case.settle();
    assert_eq!(fs::read_to_string(case.at(two)).unwrap(), "elsewhere");
    assert_eq!(case.here().len(), 6, "{:?}", case.here());
}

/// Only the letter case is different. On most Macs the two names are one file.
#[test]
fn a_name_can_change_its_letters() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    fs::create_dir(case.at("docs")).unwrap();
    case.write("docs/a", "a");
    case.settle();
    let node = case.node("plan.md").0;
    fs::rename(case.at("plan.md"), case.at("Plan.md")).unwrap();
    case.settle();
    assert_eq!(case.node("Plan.md").0, node);
    case.dana_moves("Plan.md", None, Some("PLAN.md"));
    case.dana_moves("docs", None, Some("Docs"));
    case.settle();
    case.both_are(&[
        ("Docs", None),
        ("Docs/a", Some("a")),
        ("PLAN.md", Some("one")),
    ]);
}

/// A name nobody else could use stays here, and people hear why.
#[test]
fn a_name_that_cannot_travel_says_so() {
    let mut case = Case::new();
    case.write("fine.txt", "fine");
    case.write("photo\u{202e}gpj.exe", "a trick");
    case.settle();
    assert_eq!(case.there(), tree(&[("fine.txt", Some("fine"))]));
    let whys = case.whys();
    assert!(matches!(&whys[..], [(_, Why::Name(_))]), "{whys:?}");
    assert_eq!(case.folder().left, 0, "it does not wait for anything");
    fs::rename(case.at("photo\u{202e}gpj.exe"), case.at("photo.exe")).unwrap();
    case.settle();
    assert_eq!(case.whys(), []);
    assert!(case.there().contains_key("photo.exe"));
}

/// What means nothing on another computer stays here, and nothing follows a link
/// out of the folder.
#[cfg(unix)]
#[test]
fn what_is_only_for_this_computer_stays_here() {
    let mut case = Case::new();
    let outside = case.disks.path().join("secret");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("key"), "do not send").unwrap();
    std::os::unix::fs::symlink(&outside, case.at("a link")).unwrap();
    std::os::unix::fs::symlink(outside.join("key"), case.at("a file")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(case.at("a socket")).unwrap();
    for name in [".DS_Store", "~$plan.docx", ".plan.md.swp", "film.mp4.part"] {
        case.write(name, "only here");
    }
    fs::create_dir_all(case.at("code/.git")).unwrap();
    case.write("code/.git/HEAD", "ref: refs/heads/main");
    case.write("code/main.rs", "fn main() {}");
    case.write(".env", "that is a file like any other");
    case.settle();
    let env = Some("that is a file like any other");
    assert_eq!(case.there(), tree(&[(".env", env)]));
    let whys = case.whys();
    let whys: Vec<_> = whys.iter().map(|(at, why)| (at.as_str(), why)).collect();
    assert_eq!(
        whys,
        [
            ("a file", &Why::Link),
            ("a link", &Why::Link),
            ("a socket", &Why::NotAFile),
            ("code", &Why::Repository),
        ]
    );
    // Elsewhere somebody makes something with the name of the link.
    case.dana_makes("a link", Some("a file"));
    case.settle();
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
    assert!(case.at("a link").is_symlink(), "it is still there");
    assert_eq!(fs::read_to_string(case.at("a link 2")).unwrap(), "a file");
    assert_eq!(case.folder().left, 0);
}

/// A folder that this computer does not let us read is not an empty one.
#[cfg(unix)]
#[test]
fn what_we_may_not_read_is_not_gone() {
    use std::os::unix::fs::PermissionsExt;
    let allow = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let mut case = Case::new();
    fs::create_dir(case.at("docs")).unwrap();
    case.write("docs/plan.md", "one");
    case.write("notes.txt", "notes");
    case.settle();
    let all = case.there();
    allow(&case.at("docs"), 0o000);
    case.write("notes.txt", "more notes");
    case.settle();
    assert_eq!(case.there().len(), all.len(), "{:?}", case.there());
    assert_eq!(case.whys(), [("docs".into(), Why::NotAllowed)]);
    allow(&case.at("docs"), 0o755);
    // And the whole folder.
    let root = case.root.clone();
    allow(&root, 0o000);
    case.settle();
    let state = case.folder().state;
    allow(&root, 0o755);
    assert_eq!(state, FolderState::Away(Away::NotAllowed));
    case.settle();
    case.both_are(&[
        ("docs", None),
        ("docs/plan.md", Some("one")),
        ("notes.txt", Some("more notes")),
    ]);
}

fn fill(case: &Case, count: usize) {
    for n in 0..count {
        fs::create_dir_all(case.at(&format!("docs/{}", n % 5))).unwrap();
        case.write(&format!("docs/{}/{n}.txt", n % 5), &format!("file {n}"));
    }
}

/// Half of a folder is gone at once. Nothing is thrown away until somebody says
/// that it was meant that way.
#[test]
fn when_much_is_gone_it_asks() {
    let mut case = Case::new();
    fill(&case, 40);
    case.settle();
    let (all, here) = (case.there(), case.here());
    fs::remove_dir_all(case.at("docs")).unwrap();
    case.settle();
    assert_eq!(case.folder().state, FolderState::Asks { gone: 40, of: 40 });
    assert_eq!(case.there(), all);
    let number = case.number;
    case.device(SAM).decide(number, Decision::PutBack).unwrap();
    case.settle();
    assert_eq!((case.here(), case.there()), (here, all));
    assert_eq!(case.folder().state, FolderState::Fine);

    fs::remove_dir_all(case.at("docs")).unwrap();
    case.settle();
    case.device(SAM)
        .decide(number, Decision::ThrowAway)
        .unwrap();
    case.settle();
    case.both_are(&[]);
    // A few files are nobody's question.
    fill(&case, 5);
    case.settle();
    fs::remove_dir_all(case.at("docs")).unwrap();
    case.settle();
    case.both_are(&[]);
}

/// Everything was removed here, and somebody else changed one of the files. That
/// one is worth more.
#[test]
fn what_was_changed_elsewhere_survives_being_removed_here() {
    let mut case = Case::new();
    fs::create_dir(case.at("docs")).unwrap();
    case.write("docs/plan.md", "one");
    case.write("docs/notes.txt", "notes");
    case.settle();
    case.dana_writes("docs/plan.md", "two");
    case.play.actors[DANA].settle().unwrap();
    fs::remove_dir_all(case.at("docs")).unwrap();
    case.settle();
    case.both_are(&[("docs", None), ("docs/plan.md", Some("two"))]);
}

/// Both changed the same file, one of them on the disk.
#[test]
fn both_versions_are_on_the_disk() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    case.dana_writes("plan.md", "from Dana");
    case.play.actors[DANA].settle().unwrap();
    case.write("plan.md", "from the disk");
    case.settle();
    case.both_are(&[
        ("plan (from Sam's Mac).md", Some("from the disk")),
        ("plan.md", Some("from Dana")),
    ]);
}

/// With Read, what is changed on the disk stays there beside the original.
#[test]
fn with_read_the_disk_keeps_yours_beside_the_original() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    crate::hold(&case.play.world).share(TOP, "sam", Some(Level::Read));
    case.settle();
    case.write("plan.md", "mine");
    fs::remove_file(case.at("plan.md")).unwrap();
    case.write("plan.md", "mine");
    case.settle();
    assert_eq!(case.there(), tree(&[("plan.md", Some("one"))]));
    let mine = ("plan (from Sam's Mac).md", Some("mine"));
    assert_eq!(case.here(), tree(&[mine, ("plan.md", Some("one"))]));
}

/// Access is taken away. A folder somebody had before stays as it is, and nothing
/// is deleted on the server.
#[test]
fn a_folder_of_yours_stays_when_access_is_taken_away() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    crate::hold(&case.play.world).share(TOP, "sam", None);
    case.settle();
    assert_eq!(case.folder().state, FolderState::Lost);
    case.both_are(&[("plan.md", Some("one"))]);
    fs::remove_file(case.at("plan.md")).unwrap();
    case.settle();
    assert_eq!(case.there(), tree(&[("plan.md", Some("one"))]));
}

/// Dana moves a file out of a folder and closes the folder to Sam. At the same time
/// Sam gives the file another name on the disk, still in there.
#[test]
fn what_left_a_folder_before_it_closed_goes_to_its_place() {
    let mut case = Case::new();
    for folder in ["docs", "open"] {
        fs::create_dir(case.at(folder)).unwrap();
    }
    case.write("docs/plan.md", "one");
    case.write("docs/other.md", "other");
    case.settle();
    case.play.actors[SAM].line.plug(false);
    case.dana_moves("docs/plan.md", Some("open"), None);
    case.play.actors[DANA].settle().unwrap();
    let docs = case.node("docs").0;
    {
        let mut world = crate::hold(&case.play.world);
        world.share(docs.as_str(), "dana", Some(Level::Write));
        world.limit(&docs, true);
    }
    fs::rename(case.at("docs/plan.md"), case.at("docs/mine.md")).unwrap();
    case.settle();
    let here = case.here();
    let mine: Vec<_> = here
        .iter()
        .filter(|(_, text)| **text == Some("one".into()))
        .collect();
    assert_eq!(mine.len(), 1, "{here:?}");
    assert!(mine[0].0.starts_with("open/"), "{here:?}");
    assert_eq!(case.folder().left, 0);
}

/// The node gets another name elsewhere. The folder on this computer keeps its
/// own, because other programs know it by that.
#[test]
fn the_folder_itself_keeps_its_name() {
    let mut case = Case::new();
    let free = case.disks.path().join("Holidays");
    fs::create_dir(&free).unwrap();
    fs::write(free.join("list.txt"), "a towel").unwrap();
    let number = case.number;
    case.device(SAM).disconnect(number).unwrap();
    let new = case.device(SAM).bring(&free, &id(TOP).into(), None);
    case.number = new.unwrap();
    case.root = free.canonicalize().unwrap();
    case.settle();
    assert_eq!(case.there()["Holidays/list.txt"], Some("a towel".into()));
    case.dana_moves("Holidays", None, Some("Summer"));
    case.dana_writes("Holidays/list.txt", "two towels");
    case.settle();
    let folder = case.folder();
    assert_eq!(
        (folder.name.as_str(), &folder.path, folder.state),
        ("Summer", &case.root, FolderState::Fine)
    );
    assert_eq!(case.here(), tree(&[("list.txt", Some("two towels"))]));
}

/// Two computers bring a folder with the same name at the same time. The second finds
/// one there and takes it, with everything that is in both.
#[test]
fn a_folder_that_somebody_else_made_first_is_the_same_one() {
    let mut case = Case::new();
    let free = case.disks.path().join("Holidays");
    fs::create_dir_all(free.join("photos")).unwrap();
    fs::write(free.join("list.txt"), "a towel").unwrap();
    fs::write(free.join("photos/1.jpg"), "one").unwrap();
    let number = case.number;
    case.device(SAM).disconnect(number).unwrap();
    case.settle();
    case.play.actors[SAM].line.plug(false);
    let new = case.device(SAM).bring(&free, &id(TOP).into(), None);
    case.number = new.unwrap();
    case.root = free.canonicalize().unwrap();
    case.dana_makes("Holidays", None);
    case.dana_makes("photos", None);
    case.dana_makes("2.jpg", Some("two"));
    case.play.actors[DANA].settle().unwrap();
    case.dana_moves("2.jpg", Some("photos"), None);
    case.dana_moves("photos", Some("Holidays"), None);
    case.play.actors[DANA].settle().unwrap();
    case.play.actors[SAM].line.plug(true);
    case.settle();
    let folder = case.folder();
    assert_eq!((folder.state, folder.left), (FolderState::Fine, 0));
    let both = [
        ("list.txt", Some("a towel")),
        ("photos", None),
        ("photos/1.jpg", Some("one")),
        ("photos/2.jpg", Some("two")),
    ];
    assert_eq!(case.here(), tree(&both));
    let there = case.there();
    let names: Vec<_> = there.keys().map(String::as_str).collect();
    let all = both.map(|(path, _)| format!("Holidays/{path}"));
    assert_eq!(names[0], "Holidays");
    assert_eq!(names[1..], all);
    // It goes on from there like any other.
    case.write("list.txt", "two towels");
    case.settle();
    assert_eq!(case.there()["Holidays/list.txt"], Some("two towels".into()));
    // Whoever says what it is called gets that, and not another one like it.
    let more = case.disks.path().join("more");
    fs::create_dir(&more).unwrap();
    let device = case.device(SAM);
    let taken = device.bring(&more, &id(TOP).into(), Some("Holidays"));
    assert!(matches!(taken, Err(Error::Taken { .. })), "{taken:?}");
    assert_eq!(device.folders().unwrap().len(), 1);
}

/// Whoever shows a folder hears when there is something new to show.
#[test]
fn it_says_so_when_less_is_left() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    case.dana_writes("plan.md", "two");
    case.dana_makes("new.txt", Some("new"));
    case.play.actors[DANA].settle().unwrap();
    let device = case.device(SAM);
    let heard = device.hear();
    device.nudge();
    // A screen that is opened while something is left, and then only looks again when
    // it is told to.
    let mut shows = 0;
    for _ in 0..200 {
        if device.step().unwrap() != Step::Did {
            let clock = case.play.actors[SAM].clock.clone();
            clock.running.fetch_add(400, Ordering::Relaxed);
        }
        let told = heard.try_iter().any(|it| matches!(it, Heard::Folder(_)));
        if told || shows == 0 {
            shows = shows.max(1) * case.folder().left;
        }
        if shows == 0 && told {
            break;
        }
    }
    assert_eq!((case.folder().left, shows), (0, 0));
    assert_eq!(case.here()["new.txt"], Some("new".into()));
}

/// A build writes hundreds of files. They arrive, and are not sent one by one
/// while it is still going on.
#[test]
fn hundreds_of_files_at_once() {
    let mut case = Case::new();
    fill(&case, 200);
    case.settle();
    case.settle();
    assert_eq!(case.folder().left, 0);
    assert_eq!(case.there(), case.here());
    assert_eq!(case.there().len(), 200 + 6);
}

/// A disk that can be full, and that lets somebody write to a file while it is
/// read.
#[derive(Default)]
struct Odd {
    full: AtomicBool,
    /// Writes one more byte to a file each time it was opened.
    grows: AtomicBool,
    broken: AtomicBool,
    opened: AtomicU64,
    shared: AtomicU64,
}

impl Odd {
    fn may(&self, to: &Path) -> io::Result<()> {
        if self.full.load(Ordering::SeqCst) && !to.ends_with("folder.json") {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

impl Disk for Odd {
    fn look(&self, path: &Path) -> io::Result<Option<Seen>> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(io::Error::other("Input/output error"));
        }
        ThisDisk.look(path)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<(OsString, Seen)>> {
        ThisDisk.list(folder)
    }
    fn open(&self, file: &Path) -> io::Result<(Box<dyn Source>, Seen)> {
        let open = ThisDisk.open(file)?;
        if self.grows.load(Ordering::SeqCst) && !file.starts_with("contents") {
            use std::io::Write;
            self.opened.fetch_add(1, Ordering::SeqCst);
            let mut more = fs::File::options().append(true).open(file)?;
            more.write_all(b"+")?;
        }
        Ok(open)
    }
    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        self.may(folder)?;
        ThisDisk.make_folder(folder)
    }
    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>> {
        self.may(file)?;
        ThisDisk.create(file)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        if self.full.load(Ordering::SeqCst) {
            // Half of it fits.
            let bytes = fs::read(from)?;
            fs::write(to, &bytes[..bytes.len() / 2])?;
        }
        self.may(to)?;
        ThisDisk.copy(from, to)
    }
    fn share(&self, from: &Path, to: &Path) -> io::Result<()> {
        ThisDisk.share(from, to)?;
        self.shared.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        ThisDisk.rename(from, to)
    }
    fn swap(&self, _: &Path, _: &Path) -> io::Result<()> {
        // As on a disk that comes from another computer.
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove_file(&self, file: &Path) -> io::Result<()> {
        ThisDisk.remove_file(file)
    }
    fn remove_folder(&self, folder: &Path) -> io::Result<()> {
        ThisDisk.remove_folder(folder)
    }
    fn dress(&self, file: &Path, changed: Option<i64>, like: Option<&Path>) -> io::Result<()> {
        ThisDisk.dress(file, changed, like)
    }
    fn flush(&self, file: &Path) -> io::Result<()> {
        ThisDisk.flush(file)
    }
}

/// Sam's Mac on such a disk.
struct OddCase {
    case: Case,
    disk: Arc<Odd>,
    device: Device,
    clock: Arc<super::play::TestClock>,
    _state: tempfile::TempDir,
}

impl OddCase {
    fn new() -> Self {
        let mut case = Case::new();
        // Another device of Sam, with a folder of its own.
        let number = case.number;
        case.device(SAM).disconnect(number).unwrap();
        let state = tempfile::tempdir().unwrap();
        let disk = Arc::new(Odd::default());
        let clock = Arc::new(super::play::TestClock::default());
        let device = Device::open_on(
            state.path(),
            Line::new(&case.play.world, "sam"),
            disk.clone(),
            Settings {
                name: "odd".into(),
                ..Settings::default()
            },
            clock.clone(),
        );
        let device = device.unwrap();
        let new = device.connect(&id(TOP).into(), &case.root, Connect::Existing);
        case.number = new.unwrap();
        let odd = Self {
            case,
            disk,
            device,
            clock,
            _state: state,
        };
        odd.settle();
        odd
    }

    fn settle(&self) {
        for _ in 0..8 {
            self.device.nudge();
            for _ in 0..500 {
                if self.device.step().unwrap() != Step::Did {
                    break;
                }
            }
            self.clock.running.fetch_add(400_000, Ordering::Relaxed);
        }
    }

    fn folder(&self) -> Folder {
        self.device.folders().unwrap().remove(0)
    }
}

/// The disk is full. Nothing half written is ever in the folder, and it goes on by
/// itself once there is room.
#[test]
fn a_full_disk_leaves_everything_whole() {
    let mut odd = OddCase::new();
    odd.case.write("plan.md", "the first words");
    odd.settle();
    odd.disk.full.store(true, Ordering::SeqCst);
    odd.case
        .dana_writes("plan.md", "many more words than before");
    odd.case.dana_makes("new.txt", Some("something new"));
    odd.case.play.actors[DANA].settle().unwrap();
    odd.settle();
    assert_eq!(
        odd.case.here(),
        tree(&[("plan.md", Some("the first words"))])
    );
    let folder = odd.folder();
    assert_eq!(folder.state, FolderState::Fine);
    assert!(folder.left > 0);
    let full = folder.problems.iter().any(|one| one.why == Why::Full);
    assert!(full, "{:?}", folder.problems);
    odd.disk.full.store(false, Ordering::SeqCst);
    odd.settle();
    odd.case.both_are(&[
        ("new.txt", Some("something new")),
        ("plan.md", Some("many more words than before")),
    ]);
    assert_eq!(odd.folder().problems, []);
}

/// Somebody writes to a file at the very moment it is read. What goes out is never
/// a mix of before and after.
#[test]
fn a_file_that_changes_while_it_is_read_is_not_sent() {
    let odd = OddCase::new();
    odd.disk.grows.store(true, Ordering::SeqCst);
    odd.case.write("log.txt", "a");
    odd.settle();
    assert!(odd.disk.opened.load(Ordering::SeqCst) > 0, "it was tried");
    assert_eq!(odd.case.there(), tree(&[]));
    odd.disk.grows.store(false, Ordering::SeqCst);
    odd.settle();
    assert_eq!(odd.case.there(), odd.case.here());
    assert_eq!(odd.case.there().len(), 1);
}

/// A random play ended with two folders that were written down as being inside each
/// other. Neither had a place on the disk then, and nothing ever put them there again.
#[test]
fn folders_that_are_inside_each_other_get_a_place_again() {
    let mut case = Case::new();
    fs::create_dir_all(case.at("boats/old")).unwrap();
    fs::create_dir(case.at("plans")).unwrap();
    case.write("boats/old/tern.txt", "tern");
    case.write("plans/one.txt", "one");
    case.settle();
    let all = case.here();
    let (boats, plans) = (case.node("boats").0, case.node("plans").0);
    let number = case.number;
    let device = case.device(SAM);
    device
        .it
        .note(|tx| {
            for (node, parent) in [(&boats, &plans), (&plans, &boats)] {
                let mut row = crate::folder::row(tx, number, node)?.unwrap();
                row.parent = Some(parent.clone());
                crate::folder::store(tx, number, &row)?;
            }
            Ok(())
        })
        .unwrap();
    case.settle();
    assert_eq!(case.folder().left, 0);
    assert_eq!(case.here(), all);
    assert_eq!(case.there(), all);
    // They are the ones they were, and not new ones.
    assert_eq!((case.node("boats").0, case.node("plans").0), (boats, plans));
}

/// Dana replaces a folder with a file that was in it. On Sam's disk the file has to go
/// where the folder still is, and that cannot go before the file has left. A random play
/// found the two waiting for each other for good.
#[test]
fn a_file_takes_the_place_of_the_folder_it_was_in() {
    let mut case = Case::new();
    fs::create_dir(case.at("plans")).unwrap();
    fs::create_dir_all(case.at("deep/more")).unwrap();
    case.write("plans/one.txt", "plans");
    case.write("deep/one.txt", "deep");
    case.write("deep/more/two.txt", "two");
    case.settle();
    case.play.actors[SAM].line.plug(false);
    let to = |from: &str, name: &str| op::Move {
        r#ref: from.parse().unwrap(),
        to: Some(id(TOP).into()),
        name: Some(name.into()),
        base: None,
        rename: false,
    };
    let trash = |what: &str| op::Trash {
        r#ref: what.parse().unwrap(),
        base: None,
    };
    case.dana(to("/plans/one.txt", "aside"));
    case.dana(trash("/plans"));
    case.dana(to("/aside", "plans"));
    // The same with a folder two floors down.
    case.dana(to("/deep/more", "aside"));
    case.dana(trash("/deep"));
    case.dana(to("/aside", "deep"));
    case.play.actors[SAM].line.plug(true);
    case.settle();
    case.both_are(&[
        ("deep", None),
        ("deep/two.txt", Some("two")),
        ("plans", Some("plans")),
    ]);
    assert_eq!((case.folder().left, case.whys()), (0, vec![]));
}

/// Somebody switches "Always sync" off because their disk is full. Then the room has to
/// be free, and not only the files gone from where people see them.
#[test]
fn what_nobody_keeps_any_more_takes_no_room() {
    let mut case = Case::made();
    case.dana_makes("film.txt", Some("a film"));
    case.settle();
    let hash = crate::cache::hash_of(b"a film");
    let number = case.number;
    let device = case.device(SAM);
    let there = |device: &Device| {
        let bytes = device.status().unwrap().bytes;
        (device.it.cache.has(&hash), bytes > 0)
    };
    let copies = crate::cache::copies_are_free();
    assert_eq!(there(&device), (copies, copies));
    // It waits to go out, so it is nowhere else.
    case.play.actors[SAM].line.plug(false);
    case.write("train.txt", "on a train");
    device.put_away(number).unwrap();
    case.play.actors[SAM].settle().unwrap();
    assert!(case.at("train.txt").exists() && case.at("film.txt").exists());

    case.play.actors[SAM].line.plug(true);
    // Only this one. When all of them settle, each is told to keep everything again.
    for _ in 0..3 {
        case.play.actors[SAM].settle().unwrap();
    }
    assert_eq!(there(&device), (false, false));
    let words = [
        ("film.txt", Some("a film")),
        ("train.txt", Some("on a train")),
    ];
    assert_eq!(case.there(), tree(&words));

    // The same without a folder on the disk.
    device.always(&id(TOP).into(), true).unwrap();
    case.settle();
    assert_eq!(there(&device), (true, true));
    device.always(&id(TOP).into(), false).unwrap();
    case.play.actors[SAM].settle().unwrap();
    assert_eq!(there(&device), (false, false));
}

/// Somebody puts a file in the folder. Until it was read, nobody else has it, and the
/// device must not say that everything is in step.
#[test]
fn what_was_seen_and_not_read_yet_is_left() {
    let mut case = Case::new();
    case.settle();
    assert_eq!((case.folder().left, case.folder().looked), (0, true));
    for n in 0..450 {
        case.write(&format!("{n}.txt"), &n.to_string());
    }
    let number = case.number;
    let device = case.device(SAM);
    let clock = case.play.actors[SAM].clock.clone();
    let mut most = 0;
    let mut said = Vec::new();
    for _ in 0..40 {
        device.look_now(number);
        while device.step().unwrap() == Step::Did {
            let all = case.there().len();
            let folder = case.folder();
            most = most.max(folder.unread);
            // Whoever hears that nothing is left can turn the computer off.
            if folder.left == 0 && device.status().unwrap().waiting == 0 && most > 0 {
                said.push(all);
            }
        }
        clock.running.fetch_add(800, Ordering::Relaxed);
    }
    assert_eq!(most, 450);
    assert!(
        !said.is_empty() && said.iter().all(|all| *all == 450),
        "{said:?}"
    );

    // Started again, it knows nothing of what happened meanwhile.
    drop(device);
    case.play.actors[SAM].end();
    case.write("while it was off.txt", "off");
    assert!(!case.folder().looked);
    case.settle();
    assert_eq!((case.folder().left, case.folder().looked), (0, true));
    assert_eq!(case.there().len(), 451);
}

/// A film of 3 GB takes 3 GB, and not 6. Where a disk can share the bytes of two files,
/// there is a copy that nobody can change. Elsewhere there is none of something large.
#[test]
fn a_large_file_does_not_take_its_room_twice() {
    let odd = OddCase::new();
    let film = "a film ".repeat(300_000);
    odd.case.write("film.txt", &film);
    odd.case.write("small.txt", "small");
    odd.settle();
    assert_eq!(odd.case.there(), odd.case.here());
    let hash = crate::cache::hash_of(film.as_bytes());
    let has_copy = odd.device.it.cache.has(&hash);
    let shared = odd.disk.shared.load(Ordering::SeqCst);
    assert_eq!(has_copy, shared > 0, "a copy that was not shared");
    if cfg!(target_vendor = "apple") && std::env::var("NBK_PLAIN").is_err() {
        assert!(shared > 0, "this disk can do it");
    }
    // It is whole, whatever happens to the one it was made from.
    odd.case.write("film.txt", "cut");
    odd.settle();
    odd.case
        .both_are(&[("film.txt", Some("cut")), ("small.txt", Some("small"))]);
}

/// The disk stops answering. That deletes nothing.
#[test]
fn a_broken_disk_deletes_nothing() {
    let odd = OddCase::new();
    odd.case.write("plan.md", "one");
    odd.settle();
    odd.disk.broken.store(true, Ordering::SeqCst);
    odd.settle();
    assert!(matches!(
        odd.folder().state,
        FolderState::Away(Away::Broken(_))
    ));
    odd.disk.broken.store(false, Ordering::SeqCst);
    odd.settle();
    assert_eq!(odd.folder().state, FolderState::Fine);
    odd.case.both_are(&[("plan.md", Some("one"))]);
}

/// Somebody does not want a folder on this computer any more. What they changed goes
/// out first, and only what the server has goes from the disk.
#[test]
fn putting_a_folder_away_takes_only_what_the_server_has() {
    let mut case = Case::made();
    fs::create_dir(case.at("docs")).unwrap();
    case.write("docs/plan.md", "one");
    case.write("notes.txt", "notes");
    case.write("film.mp4.part", "half a film");
    case.settle();
    case.play.actors[SAM].line.plug(false);
    case.write("docs/plan.md", "two, on a train");
    case.write("new.txt", "new");
    let number = case.number;
    case.device(SAM).put_away(number).unwrap();
    for _ in 0..3 {
        case.play.actors[SAM].settle().unwrap();
    }
    assert_eq!(case.folder().state, FolderState::Leaving);
    assert_eq!(case.here().len(), 5, "it waits for a connection");
    case.settle();
    let all = tree(&[
        ("docs", None),
        ("docs/plan.md", Some("two, on a train")),
        ("new.txt", Some("new")),
        ("notes.txt", Some("notes")),
    ]);
    assert_eq!(case.there(), all);
    assert_eq!(case.folder().state, FolderState::PutAway { kept: 1 });
    assert_eq!(case.here(), tree(&[("film.mp4.part", Some("half a film"))]));
    // Nothing that is done in there has a meaning any more.
    case.write("later.txt", "later");
    case.dana_writes("notes.txt", "more notes");
    case.settle();
    assert_eq!(case.there().len(), all.len());
    assert_eq!(case.here().len(), 2);
    for left in ["later.txt", "film.mp4.part"] {
        fs::remove_file(case.at(left)).unwrap();
    }
    case.device(SAM).disconnect(number).unwrap();
    assert!(!case.root.exists(), "an empty folder that we made goes too");
}

/// The server does not take a change. So the file stays when the folder goes.
#[test]
fn what_the_server_refused_stays_when_a_folder_is_put_away() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    crate::hold(&case.play.world).share(TOP, "sam", Some(Level::Read));
    case.settle();
    case.write("plan.md", "mine");
    case.settle();
    let number = case.number;
    case.device(SAM).put_away(number).unwrap();
    case.settle();
    assert_eq!(case.folder().state, FolderState::PutAway { kept: 1 });
    let mine = ("plan (from Sam's Mac).md", Some("mine"));
    assert_eq!(case.here(), tree(&[mine]));
    assert_eq!(case.there(), tree(&[("plan.md", Some("one"))]));
}

/// Somebody writes to a file in the very moment that the folder goes.
#[test]
fn a_file_that_changes_while_the_folder_goes_stays() {
    let mut case = Case::made();
    case.write("a.txt", "a");
    case.write("b.txt", "b");
    case.settle();
    let number = case.number;
    case.device(SAM).put_away(number).unwrap();
    let late = case.at("b.txt");
    super::faults::meanwhile(Some(Box::new(move || {
        // From the first file that goes on.
        if !late.with_file_name("a.txt").exists() && late.exists() {
            fs::write(&late, "b, and more").unwrap();
        }
    })));
    case.settle();
    super::faults::meanwhile(None);
    assert_eq!(case.folder().state, FolderState::PutAway { kept: 1 });
    assert_eq!(case.here(), tree(&[("b.txt", Some("b, and more"))]));
}

/// Somebody cuts this computer off. What the app put there goes, and what was never
/// sent stays. A folder somebody had before is their own.
#[test]
fn being_cut_off_leaves_your_own_files() {
    for how in [Connect::Made, Connect::Existing] {
        let mut case = Case::connected(|_| {}, how);
        fs::create_dir(case.at("docs")).unwrap();
        case.write("docs/plan.md", "one");
        case.write("notes.txt", "notes");
        case.settle();
        case.play.actors[SAM].line.plug(false);
        case.write("docs/plan.md", "two, on a train");
        case.write("new.txt", "new");
        case.play.actors[SAM].settle().unwrap();
        // Nobody has looked at this one yet.
        case.write("newer.txt", "newer");
        case.play.actors[SAM].line.plug(true);
        case.play.actors[SAM].line.cut_off(true);
        for _ in 0..2 {
            case.play.actors[SAM].settle().unwrap();
        }
        let mut left = tree(&[
            ("docs", None),
            ("docs/plan.md", Some("two, on a train")),
            ("new.txt", Some("new")),
            ("newer.txt", Some("newer")),
        ]);
        if how == Connect::Existing {
            left.insert("notes.txt".into(), Some("notes".into()));
        }
        assert_eq!(case.here(), left, "{how:?}");
        assert_eq!(case.there().len(), 3, "and nothing is deleted there");
    }
}

/// Access is taken away from a folder that the app put there.
#[test]
fn a_folder_of_ours_goes_when_access_is_taken_away() {
    let mut case = Case::made();
    case.write("plan.md", "one");
    case.write("notes.txt", "notes");
    case.settle();
    case.play.actors[SAM].line.plug(false);
    case.write("plan.md", "two, on a train");
    case.play.actors[SAM].settle().unwrap();
    crate::hold(&case.play.world).share(TOP, "sam", None);
    case.settle();
    assert_eq!(case.folder().state, FolderState::Lost);
    assert_eq!(case.here(), tree(&[("plan.md", Some("two, on a train"))]));
    assert_eq!(case.there().len(), 2);
}

/// Nobody is signed in any more. A real folder is made of ordinary files, so they
/// stay, and what is changed in them meanwhile is not lost.
#[test]
fn signing_out_leaves_the_folder_as_it_is() {
    let mut case = Case::new();
    case.write("plan.md", "one");
    case.settle();
    case.play.actors[SAM].line.sign_out(true);
    let heard = case.device(SAM).hear();
    for _ in 0..3 {
        case.play.actors[SAM].settle().unwrap();
    }
    assert!(heard.try_iter().any(|it| it == Heard::SignedOut(true)));
    assert_eq!(case.device(SAM).folders(), Err(Error::SignedOut));
    case.write("plan.md", "two");
    case.write("new.txt", "new");
    case.play.actors[SAM].settle().unwrap();
    assert_eq!(case.there(), tree(&[("plan.md", Some("one"))]));
    case.play.actors[SAM].line.sign_out(false);
    case.settle();
    case.both_are(&[("new.txt", Some("new")), ("plan.md", Some("two"))]);
}

/// Somebody signs out on this computer. The server says the same about their key then
/// as if it was cut off, and this device can still be in the middle of asking it
/// something. Once that took everything from the disk, and nothing ever came again.
#[test]
fn signing_out_here_is_not_being_cut_off() {
    for how in [Connect::Made, Connect::Existing] {
        let mut case = Case::connected(|_| {}, how);
        case.write("plan.md", "one");
        case.settle();
        case.play.actors[SAM].line.plug(false);
        case.write("train.md", "not sent yet");
        case.play.actors[SAM].settle().unwrap();

        case.device(SAM).sign_out();
        case.play.actors[SAM].line.plug(true);
        case.play.actors[SAM].line.cut_off(true);
        for _ in 0..3 {
            case.play.actors[SAM].settle().unwrap();
        }
        let status = case.device(SAM).status().unwrap();
        assert!(status.signed_out && !status.cut_off, "{status:?}");
        let all = [("plan.md", Some("one")), ("train.md", Some("not sent yet"))];
        assert_eq!(case.here(), tree(&all), "{how:?}");

        // The same person signs in again, and the program was started anew meanwhile.
        case.play.actors[SAM].end();
        case.write("plan.md", "two");
        case.play.actors[SAM].line.cut_off(false);
        case.settle();
        assert_eq!(case.folder().state, FolderState::Fine);
        case.both_are(&[("plan.md", Some("two")), ("train.md", Some("not sent yet"))]);
    }
}

/// On most disks a file in a folder is the only copy on this computer. When nobody
/// keeps the folder in step any more, what has to be here comes again.
#[test]
fn what_went_with_a_folder_comes_again() {
    super::faults::on_a_plain_disk(|| {
        let mut case = Case::new();
        case.write("plan.md", "one");
        case.settle();
        case.device(SAM).it.clear_useless().unwrap();
        let hash = crate::cache::hash_of(b"one");
        let place = case.device(SAM).it.find_contents(&hash).unwrap();
        assert_eq!(place, Some(case.at("plan.md")), "it is here once");
        let number = case.number;
        case.device(SAM).disconnect(number).unwrap();
        case.settle();
        fs::remove_file(case.at("plan.md")).unwrap();
        let place = case.device(SAM).it.find_contents(&hash).unwrap();
        assert!(place.is_some(), "it can be opened without a connection");
    });
}

/// Somebody else threw a folder away that this file was moved out of, so it becomes a
/// new one. Before that goes out, somebody writes to the file, and what the new one was
/// made from is nowhere any more. That does not hold up everything else.
#[test]
fn what_was_written_over_holds_nothing_up() {
    super::faults::on_a_plain_disk(|| {
        let mut case = Case::new();
        fs::create_dir(case.at("docs")).unwrap();
        case.write("docs/plan.md", "one");
        case.settle();
        case.device(SAM).it.clear_useless().unwrap();
        case.play.actors[SAM].line.plug(false);
        fs::rename(case.at("docs/plan.md"), case.at("plan.md")).unwrap();
        case.play.actors[SAM].settle().unwrap();
        let docs = case.node("docs").0;
        case.dana(op::Trash {
            r#ref: docs.into(),
            base: None,
        });
        case.play.actors[1].settle().unwrap();
        case.play.actors[SAM].line.plug(true);
        let device = case.device(SAM);
        let makes = |device: &Device| {
            let waits = device.it.db.read(crate::waiting::everything).unwrap();
            let make =
                |one: &crate::waiting::Wait| matches!(one.what, crate::waiting::What::Make { .. });
            waits.iter().any(make)
        };
        device.nudge();
        for _ in 0..100 {
            if makes(&device) {
                break;
            }
            let actor = &mut case.play.actors[SAM];
            if !actor.step().unwrap() {
                let ticks = std::sync::atomic::Ordering::Relaxed;
                actor.clock.running.fetch_add(400_000, ticks);
            }
        }
        assert!(makes(&device), "it is about to become a new one");
        drop(device);
        case.write("plan.md", "two");
        fs::rename(case.at("plan.md"), case.at("final.md")).unwrap();
        case.write("later.txt", "later");
        case.settle();
        let device = case.device(SAM);
        let waits = device.it.db.read(crate::waiting::everything).unwrap();
        assert_eq!(waits, [], "nothing waits");
        drop(device);
        case.both_are(&[("final.md", Some("two")), ("later.txt", Some("later"))]);
    });
}

/// Tests are worth something only if they fail when it is wrong.
#[test]
fn flaws_on_the_disk_are_noticed() {
    let tests: [(&'static str, fn()); 17] = [
        (
            "leaves folders that are inside each other",
            folders_that_are_inside_each_other_get_a_place_again,
        ),
        (
            "waits for something that has left already",
            a_file_takes_the_place_of_the_folder_it_was_in,
        ),
        (
            "keeps what nobody wants here any more",
            what_nobody_keeps_any_more_takes_no_room,
        ),
        (
            "says that all is well while it has not read everything",
            what_was_seen_and_not_read_yet_is_left,
        ),
        (
            "takes signing out for being cut off",
            signing_out_here_is_not_being_cut_off,
        ),
        (
            "does not get again what went with a folder",
            what_went_with_a_folder_comes_again,
        ),
        (
            "waits for what is gone",
            what_was_written_over_holds_nothing_up,
        ),
        (
            "puts a folder of its own into the one around it",
            a_folder_of_its_own_is_left_out_of_the_one_around_it,
        ),
        (
            "does not say when less is left",
            it_says_so_when_less_is_left,
        ),
        (
            "does not wait until a file is quiet",
            a_file_that_is_still_being_written_waits,
        ),
        (
            "reads a file that is being written",
            a_file_that_changes_while_it_is_read_is_not_sent,
        ),
        (
            "throws away half of a folder without asking",
            when_much_is_gone_it_asks,
        ),
        (
            "throws away what was never on the disk",
            what_was_changed_elsewhere_survives_being_removed_here,
        ),
        (
            "removes a file without looking at it",
            a_file_that_changes_while_the_folder_goes_stays,
        ),
        (
            "replaces a file without looking at it",
            saving_at_any_moment_loses_nothing,
        ),
        (
            "takes what is there now for what we put there",
            saving_at_any_moment_loses_nothing,
        ),
        (
            "takes away what the server does not have",
            what_the_server_refused_stays_when_a_folder_is_put_away,
        ),
    ];
    let mut missed = Vec::new();
    for (flaw, test) in tests {
        let done = std::panic::catch_unwind(|| super::faults::with_flaw(Some(flaw), test));
        super::faults::meanwhile(None);
        if done.is_ok() {
            missed.push(flaw);
        }
    }
    assert!(missed.is_empty(), "nobody noticed: {missed:#?}");
}
