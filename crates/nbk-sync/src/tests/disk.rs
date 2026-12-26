//! Real folders on this computer, with somebody working in them.
//!
//! ```text
//! NBK_SEED=17 NBK_ROUNDS=200 cargo test -p nbk-sync one_disk_play -- --nocapture
//! ```

use super::faults;
use super::hands::{Deeds, Hands, below};
use super::play::{EVERYTHING, Play, RESTORES, Saved, Trouble, number};
use super::world::{TOP, id};
use crate::nodes;
use crate::{Connect, Decision, FolderState};
use nbk_core::{NodeId, Target};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Two of the devices have all of it in a real folder.
struct DiskPlay {
    play: Play,
    hands: Vec<Rc<RefCell<Hands>>>,
    folders: Vec<i64>,
    deeds: Rc<RefCell<Deeds>>,
    disks: tempfile::TempDir,
    count: usize,
    /// How many deeds were told to the play.
    told: usize,
    /// Places we had to leave. What somebody did there last is still there.
    left: Vec<PathBuf>,
}

impl DiskPlay {
    fn new(seed: u64) -> Result<Self, String> {
        let play = Play::new(seed);
        let disks = tempfile::tempdir().unwrap();
        let mut it = Self {
            play,
            hands: Vec::new(),
            folders: Vec::new(),
            deeds: Rc::default(),
            disks,
            count: 0,
            told: 0,
            left: Vec::new(),
        };
        for who in 0..2 {
            let path = it.fresh_folder();
            if who == 0 {
                // Somebody had things in it before.
                fs::create_dir(path.join("docs")).unwrap();
                for name in ["old.txt", "docs/older.txt"] {
                    let text = format!("{name} from before");
                    fs::write(path.join(name), &text).unwrap();
                    let hash = crate::cache::hash_of(text.as_bytes());
                    it.play.saved.push(("Sam's Mac", Saved::OnDisk(hash, None)));
                }
            }
            let name = it.play.actors[who].name;
            let hands = Hands::new(path.clone(), name, seed * 2 + who as u64, &it.deeds);
            it.hands.push(Rc::new(RefCell::new(hands)));
            it.play.actors[who].naps = 7;
            it.play.actors[who].settle()?;
            let how = if who == 0 {
                Connect::Existing
            } else {
                Connect::Made
            };
            it.connect(who, &path, how)?;
        }
        it.end()?;
        Ok(it)
    }

    fn fresh_folder(&mut self) -> PathBuf {
        self.count += 1;
        let path = self.disks.path().join(format!("{}", self.count));
        fs::create_dir(&path).unwrap();
        path.canonicalize().unwrap()
    }

    fn connect(&mut self, who: usize, path: &Path, how: Connect) -> Result<(), String> {
        let top = Target::from(id(TOP));
        let device = self.play.actors[who].device();
        let folder = device.connect(&top, path, how).map_err(|e| e.to_string())?;
        self.folders.truncate(who);
        self.folders.push(folder);
        self.hands[who].borrow_mut().root = path.to_owned();
        Ok(())
    }

    fn round(&mut self, trouble: Trouble) -> Result<(), String> {
        let done = if self.play.dice.often(40) {
            let who = self.play.dice.below(2);
            self.hands[who].borrow_mut().meddle();
            Ok(())
        } else {
            // Somebody may also do something in the very moment that the device
            // does.
            let both = self.hands.clone();
            let mut dice = super::play::Dice::new(self.play.dice.next());
            faults::meanwhile(Some(Box::new(move || {
                if dice.often(4) {
                    let who = dice.below(both.len());
                    both[who].borrow_mut().meddle();
                }
            })));
            let done = self.play.round(trouble);
            faults::meanwhile(None);
            done
        };
        self.tell();
        done
    }

    /// Lets the play know what was done on the disk.
    fn tell(&mut self) {
        let mut deeds = self.deeds.borrow_mut();
        let story = std::mem::take(&mut deeds.story);
        self.play.also(story);
        for (hash, on) in &deeds.saved[self.told..] {
            let saved = Saved::OnDisk(hash.clone(), on.clone());
            self.play.saved.push(("somebody on a disk", saved));
        }
        self.told = deeds.saved.len();
        self.play.thrown.extend(deeds.thrown.iter().cloned());
    }

    fn end(&mut self) -> Result<(), String> {
        for hands in &self.hands {
            hands.borrow_mut().finish();
        }
        self.tell();
        for _ in 0..4 {
            self.play.settle_all()?;
            let mut asked = false;
            for who in 0..self.folders.len() {
                let device = self.play.actors[who].device();
                let all = device.folders().map_err(|e| e.to_string())?;
                let state = all
                    .iter()
                    .find(|f| f.id == self.folders[who])
                    .map(|f| &f.state);
                match state {
                    Some(FolderState::Asks { .. }) => {
                        let decision = match self.play.dice.often(50) {
                            true => Decision::PutBack,
                            false => Decision::ThrowAway,
                        };
                        self.play.also(vec![format!("{who} says {decision:?}")]);
                        device.decide(self.folders[who], decision).unwrap();
                        asked = true;
                    }
                    Some(FolderState::Lost) if self.play.may_open(who, &id(TOP)) => {
                        // It is shared again, and gets a new place.
                        device.disconnect(self.folders[who]).unwrap();
                        self.left.push(self.hands[who].borrow().root.clone());
                        let path = self.fresh_folder();
                        let rest = self.folders.split_off(who + 1);
                        self.connect(who, &path, Connect::Made)?;
                        self.folders.extend(rest);
                        asked = true;
                    }
                    _ => {}
                }
            }
            if !asked {
                break;
            }
        }
        let mut left = self.left.clone();
        left.extend(self.hands.iter().map(|hands| hands.borrow().root.clone()));
        for file in left.iter().flat_map(|folder| below(folder).1) {
            let bytes = fs::read(file).unwrap();
            self.play.thrown.insert(crate::cache::hash_of(&bytes));
        }
        self.play.look()?;
        for who in 0..self.folders.len() {
            self.compare(who)?;
        }
        Ok(())
    }

    /// Every byte in a folder against what the device knows, which was compared
    /// with the server before.
    fn compare(&mut self, who: usize) -> Result<(), String> {
        let name = self.play.actors[who].name;
        let device = self.play.actors[who].device();
        let folder = device.folders().map_err(|e| e.to_string())?;
        let folder = folder
            .into_iter()
            .find(|f| f.id == self.folders[who])
            .unwrap();
        if folder.state == FolderState::Lost {
            return Ok(());
        }
        if folder.state != FolderState::Fine || folder.left > 0 {
            let rows = device.it.db.read(|c| {
                let mut out = Vec::new();
                for row in crate::folder::rows(c, folder.id)? {
                    let node = nodes::find(c, &row.node)?;
                    let place = node.map(|node| (node.parent, node.name, node.hash));
                    let there = (row.parent, row.name, row.hash);
                    if place.as_ref() != Some(&there) {
                        out.push(format!(
                            "{} is {there:?} on the disk and {place:?}",
                            row.node
                        ));
                    }
                }
                for row in crate::folder::rows(c, folder.id)? {
                    let node = nodes::find(c, &row.node)?;
                    let node = node.map(|it| (it.gone, it.level(), it.hash.is_some(), it.name));
                    out.push(format!(
                        "row {} {:?} {:?}: {node:?}",
                        row.node, row.parent, row.name
                    ));
                }
                for wait in crate::waiting::everything(c)? {
                    out.push(format!("{wait:?}"));
                }
                for id in nodes::below(c, &folder.node)? {
                    let node = nodes::get(c, &id)?;
                    let row = crate::folder::row(c, folder.id, &id)?;
                    if row.is_none() && nodes::is_live(c, &id)? {
                        let waits = crate::waiting::of_node(c, &id)?;
                        out.push(format!("{node:?} is not there, and waits: {waits:?}"));
                    }
                }
                Ok(out)
            });
            let rows = rows.unwrap().join("\n  ");
            let (folders, files) = below(&folder.path);
            return Err(format!(
                "the folder of {name} is not at rest: {folder:?}\n  {rows}\n  there are {folders:?} and {files:?}"
            ));
        }
        let mut there: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let (folders, files) = below(&folder.path);
        let within = |path: &Path| {
            let path = path.strip_prefix(&folder.path).unwrap();
            path.display().to_string()
        };
        for one in &folders[1..] {
            there.insert(within(one), None);
        }
        for one in &files {
            there.insert(within(one), Some(fs::read(one).unwrap()));
        }
        let mut right: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let (folder_id, folder_problems) = (folder.id, folder.problems.clone());
        let world = crate::hold(&self.play.world);
        let seen = device.it.db.read(|c| {
            let mut left: Vec<(NodeId, String)> = vec![(id(TOP), String::new())];
            while let Some((folder, path)) = left.pop() {
                let within = |name: &str| match path.is_empty() {
                    true => name.to_owned(),
                    false => format!("{path}/{name}"),
                };
                let mut inside = Vec::new();
                for node in nodes::children(c, &folder)? {
                    if !node.is_closed() && node.kind != "calendar" {
                        let row = crate::folder::row(c, folder_id, &node.id)?;
                        inside.push((node, row.map(|row| row.name)));
                    }
                }
                // Something that stays has its place, so what has that name is beside
                // it. That can be the very name of something else, which has to give
                // way as well then.
                let mut taken: BTreeSet<String> = folder_problems
                    .iter()
                    .map(|one| nbk_core::name_key(&one.path.display().to_string()))
                    .collect();
                let mut aside: BTreeSet<NodeId> = BTreeSet::new();
                loop {
                    let next = inside.iter().find_map(|(node, on_disk)| {
                        let on_disk = on_disk.as_ref().filter(|name| **name != node.name)?;
                        let gives_way = !aside.contains(&node.id)
                            && taken.contains(&nbk_core::name_key(&within(&node.name)));
                        gives_way.then(|| (node.id.clone(), within(on_disk)))
                    });
                    let Some((node, on_disk)) = next else { break };
                    taken.insert(nbk_core::name_key(&on_disk));
                    aside.insert(node);
                }
                for (node, on_disk) in inside {
                    let path = match on_disk.filter(|_| aside.contains(&node.id)) {
                        Some(on_disk) => within(&on_disk),
                        None => within(&node.name),
                    };
                    let bytes = node.hash.as_ref().map(|hash| {
                        let kept = || fs::read(device.it.cache.place(hash)).unwrap_or_default();
                        world.blobs.get(hash).cloned().unwrap_or_else(kept)
                    });
                    right.insert(path.clone(), bytes);
                    if node.holds {
                        left.push((node.id, path));
                    }
                }
            }
            Ok(())
        });
        seen.map_err(|e| e.to_string())?;
        // A name can be written in two ways on a Mac.
        use unicode_normalization::UnicodeNormalization;
        let there: BTreeMap<String, _> = there
            .into_iter()
            .map(|(k, v)| (k.nfc().collect(), v))
            .collect();
        // What is in a folder that was closed to us stays where it was, with the
        // folders around it.
        let closed: Vec<String> = folder
            .problems
            .iter()
            .filter(|one| matches!(one.why, crate::Why::Closed | crate::Why::InTheWay))
            .map(|one| one.path.display().to_string().nfc().collect())
            .collect();
        let only_here = |path: &String| {
            let around = |one: &String| {
                let of = |a: &String, b: &String| a == b || a.starts_with(&format!("{b}/"));
                of(one, path) || of(path, one)
            };
            !right.contains_key(path) && closed.iter().any(around)
        };
        let there: BTreeMap<String, _> = there
            .into_iter()
            .filter(|(path, _)| !only_here(path))
            .collect();
        if there == right {
            return Ok(());
        }
        let text = |it: Option<&Option<Vec<u8>>>| match it {
            None => "nothing".to_owned(),
            Some(None) => "a folder".to_owned(),
            Some(Some(bytes)) => {
                String::from_utf8_lossy(&bytes[..bytes.len().min(30)]).into_owned()
            }
        };
        let mut wrong = Vec::new();
        for path in there.keys().chain(right.keys()) {
            let (a, b) = (there.get(path), right.get(path));
            if a != b {
                wrong.push(format!("{path}: {} and not {}", text(a), text(b)));
            }
        }
        wrong.dedup();
        let problems = folder.problems;
        Err(format!(
            "in the folder of {name}: {}, {problems:?}",
            wrong.join("; ")
        ))
    }
}

/// Plays once from start to end.
fn play(seed: u64, rounds: usize, trouble: Trouble) -> Result<(), String> {
    let mut story = String::new();
    let done = catch_unwind(AssertUnwindSafe(|| {
        let mut play = DiskPlay::new(seed)?;
        let done = (|| {
            for round in 0..rounds {
                play.round(trouble)?;
                if round % 60 == 59 {
                    play.end()?;
                }
            }
            play.end()
        })();
        story = play.play.story();
        done
    }));
    faults::meanwhile(None);
    faults::die_in(None);
    let done = done.unwrap_or_else(|why| {
        let text = why.downcast_ref::<String>().cloned();
        Err(text.unwrap_or_else(|| "a panic".into()))
    });
    done.map_err(|e: String| format!("seed {seed}, {rounds} rounds: {e}\n{story}"))
}

#[test]
fn one_disk_play() {
    let (seed, rounds) = (number("NBK_SEED", 1), number("NBK_ROUNDS", 120));
    let trouble = match number("NBK_RESTORES", 0) {
        0 => EVERYTHING,
        _ => RESTORES,
    };
    play(seed as u64, rounds, trouble).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_disk_without_trouble() {
    let trouble = Trouble {
        cuts: false,
        kills: false,
        access: false,
        restores: false,
        alone: false,
        elsewhere: false,
        room: false,
    };
    for seed in 0..number("NBK_SEEDS", 4) as u64 {
        play(3000 + seed, 100, trouble).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The same with a server that is put back from a backup now and then.
#[test]
fn many_disk_plays_with_backups() {
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 12) as u64);
    let rounds = number("NBK_ROUNDS", 100);
    match super::play::side_by_side(from..from + seeds, None, |seed| {
        play(seed, rounds, RESTORES)
    }) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn many_disk_plays() {
    let (from, seeds) = (number("NBK_FROM", 0) as u64, number("NBK_SEEDS", 12) as u64);
    let rounds = number("NBK_ROUNDS", 100);
    match super::play::side_by_side(from..from + seeds, None, |seed| {
        play(seed, rounds, EVERYTHING)
    }) {
        Ok(played) => println!("{played} plays of {rounds} rounds from seed {from}"),
        Err(e) => panic!("{e}"),
    }
}
