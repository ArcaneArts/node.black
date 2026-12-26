//! An engine without a server. It holds one scene, and changes it the way the real one would, so
//! the tray can be built, tested and looked at by itself.

use crate::engine::*;
use crate::places::Chosen;
use nbk_core::{Error, Level, NodeId, NoticeSettings};
use serde_json::json;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A moment to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// Everything is the same on both sides.
    InStep,
    /// Two things up, one down.
    Moving,
    /// One of everything that can be in the way.
    Stuck,
    /// The server does not answer.
    Offline,
    /// The key does not work any more.
    SignedOut,
    /// Hardly anything was ever done.
    New,
}

impl std::str::FromStr for Scene {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        let found = Self::ALL.iter().find(|(known, _)| *known == name);
        found
            .map(|(_, scene)| *scene)
            .ok_or_else(|| format!("there is no scene {name}"))
    }
}

impl Scene {
    /// All of them, by the name they have on the command line.
    pub const ALL: [(&str, Self); 6] = [
        ("in-step", Self::InStep),
        ("moving", Self::Moving),
        ("stuck", Self::Stuck),
        ("offline", Self::Offline),
        ("signed-out", Self::SignedOut),
        ("new", Self::New),
    ];
}

/// The engine that is none.
pub struct StandIn {
    now: Mutex<Status>,
    listeners: Mutex<Vec<Sender<Heard>>>,
}

fn id(text: &str) -> NodeId {
    text.parse().expect("the IDs in here are IDs")
}

fn folder(name: &str, path: &str, made: bool) -> Folder {
    Folder {
        id: name.len() as i64,
        path: path.into(),
        node: id(&name.to_lowercase().replace(' ', "-")),
        name: name.into(),
        made,
        state: FolderState::Fine,
        left: 0,
        problems: vec![],
        unread: 0,
        looked: true,
        own: None,
        inside: None,
    }
}

/// A repository in the first folder.
fn checkout(name: &str, about: serde_json::Value) -> Folder {
    Folder {
        inside: Some(3),
        own: Some(nbk_sync::OwnState {
            about,
            ..Default::default()
        }),
        ..folder(name, &format!("/Users/sam/node.black/api/{name}"), true)
    }
}

fn change(name: &str, who: Option<&str>, did: &str, at: i64) -> Change {
    Change {
        node: id("k29x"),
        name: name.into(),
        who: who.map(Into::into),
        did: did.into(),
        at,
    }
}

fn scene(which: Scene) -> Status {
    let mut now = Status {
        online: true,
        folders: vec![
            folder("api", "/Users/sam/node.black/api", true),
            folder("Harbor photos", "/Users/sam/Pictures/Harbor photos", false),
        ],
        lately: vec![
            change("Launch brief.md", Some("Dana"), "changed it", -4 * 60_000),
            change("harbor at dusk.png", None, "added it", -26 * 60_000),
            change("ropes.csv", Some("Claude"), "changed it", -3 * 3_600_000),
        ],
        ..Status::default()
    };
    match which {
        Scene::InStep => {
            now.folders.push(checkout(
                "boathouse",
                json!({ "branch": "main", "commits": 1, "files": 3, "stashes": 0 }),
            ));
            now.folders.push(Folder {
                state: FolderState::PutAway { kept: 0 },
                ..checkout("tide tables", json!({}))
            });
        }
        Scene::Moving => {
            let moving = |number, name: &str, up, bytes, done| Moving {
                id: number,
                node: Some(id("k29x")),
                name: name.into(),
                up,
                bytes,
                done,
                speed: 9_000_000,
            };
            now.moving = vec![
                moving(1, "survey flight 3.mov", true, 2_400_000_000, 1_080_000_000),
                moving(2, "harbor at dusk.png", true, 8_400_000, 1_200_000),
                moving(3, "tide tables 2027.pdf", false, 21_000_000, 17_500_000),
            ];
            now.folders[1].left = 2;
            now.folders
                .push(checkout("boathouse", json!({ "coming": 42 })));
        }
        Scene::Stuck => {
            now.folders[0].problems = ["notes: draft.md", "notes: final.md"]
                .map(|file| Problem {
                    path: file.into(),
                    why: Why::Name("has a colon in it, which Windows cannot have".into()),
                    at: 0,
                })
                .into();
            now.folders[1].state = FolderState::Asks { gone: 214, of: 214 };
            now.stuck = vec![Stuck {
                node: Some(id("budget")),
                name: "budget.csv".into(),
                why: Error::NoAccess {
                    needs: Level::Write,
                },
                held: false,
            }];
            now.notes = vec![(
                7,
                Note::BothKept {
                    node: id("k29x"),
                    name: "Launch brief.md".into(),
                    fresh: "Launch brief (Sam's MacBook).md".into(),
                },
            )];
        }
        Scene::Offline => {
            now.online = false;
            now.waiting = 4;
        }
        Scene::SignedOut => now.signed_out = true,
        Scene::New => {
            now.folders.clear();
            now.lately.clear();
        }
    }
    now
}

impl StandIn {
    /// Starts with one scene.
    pub fn new(which: Scene) -> Self {
        Self {
            now: Mutex::new(scene(which)),
            listeners: Mutex::default(),
        }
    }

    /// How it is right now.
    pub fn now(&self) -> Status {
        self.it().clone()
    }

    fn it(&self) -> MutexGuard<'_, Status> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, how: impl FnOnce(&mut Status)) -> Result<(), Error> {
        how(&mut self.it());
        let mut all = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        all.retain(|one| one.send(Heard::Different).is_ok());
        Ok(())
    }
}

impl Engine for StandIn {
    fn status(&self) -> Result<Status, Error> {
        let mut now = self.now();
        // The scenes count from now, so that they are the same every time.
        let clock = std::time::SystemTime::UNIX_EPOCH.elapsed();
        let clock = clock.map_or(0, |since| since.as_millis() as i64);
        now.lately.iter_mut().for_each(|one| one.at += clock);
        Ok(now)
    }
    fn pause(&self, on: bool) -> Result<(), Error> {
        self.change(|now| now.paused = on)
    }
    fn again(&self) -> Result<(), Error> {
        self.change(|now| {
            now.trouble = None;
            now.stuck.retain(|one| one.held);
        })
    }
    fn give_back(&self) -> Result<(), Error> {
        self.change(|now| now.stuck.retain(|one| !one.held))
    }
    fn chosen(&self) -> Result<Vec<Chosen>, Error> {
        let now = self.it();
        let made = now.folders.iter().filter(|folder| folder.made);
        let chosen = |folder: &Folder| Chosen {
            node: folder.node.clone(),
            path: vec!["projects".into(), folder.name.clone()],
        };
        Ok(made.map(chosen).collect())
    }
    fn always(&self, _: &NodeId, _: bool) -> Result<(), Error> {
        self.change(|_| {})
    }
    fn bring(&self, path: &Path, into: Option<&NodeId>) -> Result<Brought, Error> {
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.ok_or_else(|| Error::refused("this folder has no name"))?;
        let node = id("new");
        self.change(|now| {
            let mut new = folder("new", "", false);
            (new.name, new.path, new.id) = (name.into(), path.into(), 100);
            now.folders.push(new);
        })?;
        Ok(Brought {
            node,
            name: name.into(),
            place: format!("/sam/{name}"),
            mine: into.is_none(),
        })
    }
    fn put(&self, node: &NodeId, path: &Path) -> Result<(), Error> {
        self.change(|now| {
            let mut new = folder("new", "", true);
            (new.node, new.path) = (node.clone(), path.into());
            now.folders.push(new);
        })
    }
    fn put_away(&self, folder: i64) -> Result<(), Error> {
        self.let_go(folder)
    }
    fn let_go(&self, folder: i64) -> Result<(), Error> {
        self.change(|now| now.folders.retain(|one| one.id != folder))
    }
    fn moved(&self, folder: i64, to: &Path) -> Result<(), Error> {
        self.change(|now| {
            for one in now.folders.iter_mut().filter(|one| one.id == folder) {
                (one.path, one.state) = (to.into(), FolderState::Fine);
            }
        })
    }
    fn decide(&self, folder: i64, _: Decide) -> Result<(), Error> {
        self.change(|now| {
            for one in now.folders.iter_mut().filter(|one| one.id == folder) {
                one.state = FolderState::Fine;
            }
        })
    }
    fn save(&self, _: i64, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    fn dismiss(&self, note: i64) -> Result<(), Error> {
        self.change(|now| now.notes.retain(|(id, _)| *id != note))
    }
    fn quiet(&self) -> NoticeSettings {
        NoticeSettings {
            hours: vec![],
            zone: "UTC".into(),
            until: None,
            nodes: vec![],
        }
    }
    fn hear(&self) -> Receiver<Heard> {
        let (to, from) = channel();
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(to);
        from
    }
}
