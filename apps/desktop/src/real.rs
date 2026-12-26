//! The real engine: a [`Device`], as the desktop sees it.

use crate::awake::{LOOKS, Moment};
use crate::engine::*;
use crate::notice::filled;
use crate::places::Chosen;
use crate::watch::Eyes;
use nbk_core::op::{Activity, Answer, GetMe, GetNoticeSettings, Op};
use nbk_core::{Entry, Error, NodeId, NoticeSettings, Request, Target, Time};
use nbk_sync::{Connect, Decision, Device, Ran, Way};
use std::collections::HashSet;
use std::fs::{self, File};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{io, thread};

/// How long something that went wrong counts, if it does not happen again. The engine tries again
/// after five minutes at the latest.
const STILL: Duration = Duration::from_secs(6 * 60);
/// What only the server knows is asked for at most this often.
const SELDOM: Duration = Duration::from_secs(15);
/// And at least this often, because nothing tells us that it is different.
const SOMETIMES: Duration = Duration::from_secs(10 * 60);
/// How much of what changed last is asked for, in each thing that is kept here.
const LATELY: usize = 20;
/// In how many of those at most.
const PLACES: usize = 8;

/// The engine of this computer.
#[derive(Clone)]
pub struct Real(Arc<Inner>);

struct Inner {
    device: Device,
    trouble: Mutex<Option<(Trouble, Instant)>>,
    /// What only the server knows, as it was the last time.
    told: Mutex<Told>,
    listeners: Mutex<Vec<Sender<Heard>>>,
    ask: Mutex<Sender<()>>,
    eyes: Mutex<Eyes>,
    moment: Box<dyn Fn(Time) -> String + Send + Sync>,
}

struct Told {
    me: Option<NodeId>,
    lately: Vec<Change>,
    quiet: NoticeSettings,
}

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Real {
    /// Watches a device, which has to be started by whoever made it. `moment` writes a time the way
    /// this person reads it.
    pub fn new(device: Device, moment: impl Fn(Time) -> String + Send + Sync + 'static) -> Self {
        let heard = device.hear();
        let (ask, asked) = channel();
        let real = Self(Arc::new(Inner {
            device,
            trouble: Mutex::default(),
            told: Mutex::new(Told {
                me: None,
                lately: vec![],
                quiet: NoticeSettings {
                    hours: vec![],
                    zone: "UTC".into(),
                    until: None,
                    nodes: vec![],
                },
            }),
            listeners: Mutex::default(),
            ask: Mutex::new(ask),
            eyes: Mutex::default(),
            moment: Box::new(moment),
        }));
        // All of them hold on weakly, so that they end when nobody needs the engine any more.
        let of = Arc::downgrade(&real.0);
        thread::spawn(move || {
            if let Some(it) = of.upgrade() {
                it.watch();
            }
            for one in heard {
                let Some(it) = of.upgrade() else { return };
                it.heard(one);
            }
        });
        let of = Arc::downgrade(&real.0);
        thread::spawn(move || {
            loop {
                match of.upgrade() {
                    Some(it) => it.ask_server(),
                    None => return,
                }
                thread::sleep(SELDOM);
                use std::sync::mpsc::RecvTimeoutError::Disconnected;
                if asked.recv_timeout(SOMETIMES) == Err(Disconnected) {
                    return;
                }
                while asked.try_recv().is_ok() {}
            }
        });
        let of = Arc::downgrade(&real.0);
        thread::spawn(move || {
            let mut before = Moment::now();
            loop {
                thread::sleep(LOOKS);
                let Some(it) = of.upgrade() else { return };
                let now = Moment::now();
                if now.is_news_after(&before) {
                    it.device.nudge();
                }
                before = now;
            }
        });
        real
    }
}

impl Inner {
    /// Watches the folders there are now.
    fn watch(self: &Arc<Self>) {
        let of = Arc::downgrade(self);
        let changed = move |id| {
            if let Some(it) = of.upgrade() {
                it.device.look_now(id);
            }
        };
        // Signed out there are none, and nothing is synced either.
        let folders = self.device.folders().unwrap_or_default();
        hold(&self.eyes).on(&folders, changed);
    }

    fn heard(self: &Arc<Self>, one: nbk_sync::Heard) {
        use nbk_sync::{Error as Here, Heard as Said};
        match one {
            Said::Notice(notice) => return self.tell(&Heard::Notice(notice)),
            Said::Trouble(error) => {
                let trouble = match &error {
                    Here::Full => Trouble::Full,
                    Here::Newer | Here::InUse { .. } | Here::Disk { .. } | Here::Broken { .. } => {
                        Trouble::Broken(error.to_string())
                    }
                    // Tried again by itself, and nobody can do anything about it. That somebody
                    // else is signed in is in the status, as signed out.
                    Here::Server(_)
                    | Here::Busy { .. }
                    | Here::Damaged { .. }
                    | Here::SomebodyElse => return,
                };
                *hold(&self.trouble) = Some((trouble, Instant::now()));
            }
            Said::Node(_) | Said::Online(true) => {
                let _ = hold(&self.ask).send(());
            }
            // Whoever sits here now sees nothing of what the last one did.
            Said::SignedOut(true) => {
                let mut told = hold(&self.told);
                (told.me, told.lately) = (None, vec![]);
                drop(told);
                self.watch();
            }
            Said::SignedOut(false) => {
                let _ = hold(&self.ask).send(());
                self.watch();
            }
            Said::Folder(_) => self.watch(),
            Said::Online(false) | Said::Moving(_) => {}
        }
        self.tell(&Heard::Different);
    }

    fn tell(&self, what: &Heard) {
        hold(&self.listeners).retain(|one| one.send(what.clone()).is_ok());
    }

    fn ask(&self, op: impl Into<Op>) -> Result<Answer, Error> {
        match self.device.run(Request::from(op.into()))? {
            Ran::Done(answer) => Ok(answer),
            // It waits for a connection, and this wants to know now.
            Ran::Waits(_) => Err(Error::Unavailable {
                what: "the server".into(),
            }),
        }
    }

    /// Whose computer this is. Their ID is also that of their folder.
    fn me(&self) -> Result<NodeId, Error> {
        if let Some(me) = &hold(&self.told).me {
            return Ok(me.clone());
        }
        let Answer::GetMe(me) = self.ask(GetMe {})? else {
            return Err(Error::broken("asked who I am and heard something else"));
        };
        let me = me.user.id;
        hold(&self.told).me = Some(me.clone());
        Ok(me)
    }

    /// What changed last in what is always synced here. The tray is about this computer, and what
    /// everybody does everywhere would be noise in it. Nothing if the server does not say.
    fn lately(&self) -> Option<Vec<Change>> {
        let me = self.me().ok();
        let mut all = Vec::new();
        for one in self.device.chosen().ok()?.into_iter().take(PLACES) {
            let activity = Activity {
                under: Some(one.r#ref.into()),
                user: None,
                through: None,
                after: None,
                limit: Some(LATELY),
            };
            let Ok(Answer::Activity(page)) = self.ask(activity) else {
                return None;
            };
            all.extend(page.items);
        }
        all.sort_by_key(|one| std::cmp::Reverse(one.at));
        Some(changes(all, me.as_ref(), &*self.moment))
    }

    /// Asks for what only the server knows. Whatever does not work stays as it was.
    fn ask_server(&self) {
        let lately = self.lately();
        let quiet = match self.ask(GetNoticeSettings {}) {
            Ok(Answer::GetNoticeSettings(settings)) => Some(settings),
            _ => None,
        };
        let mut told = hold(&self.told);
        let different = lately.as_ref().is_some_and(|new| *new != told.lately);
        told.lately = lately.unwrap_or_else(|| std::mem::take(&mut told.lately));
        if let Some(quiet) = quiet {
            told.quiet = quiet;
        }
        drop(told);
        if different {
            self.tell(&Heard::Different);
        }
    }

    fn folder(&self, folder: i64) -> Result<Folder, Error> {
        let all = self.device.folders()?;
        let found = all.into_iter().find(|one| one.id == folder);
        found.ok_or_else(|| Error::not_found("that folder"))
    }
}

/// What changed last, each thing once. Ten saves of one file in a row are one line.
fn changes(
    all: Vec<nbk_core::Happened>,
    me: Option<&NodeId>,
    moment: &dyn Fn(Time) -> String,
) -> Vec<Change> {
    let mut seen = HashSet::new();
    all.into_iter()
        .filter(|one| !one.said.is_empty() && seen.insert(one.r#ref.node.clone()))
        .map(|one| {
            let user = one.who.user.as_ref();
            // A script of their own is somebody else here. That is what people want to
            // notice. An AI is its avatar, and history says no more either.
            let by_me = one.who.through.is_none() && user.is_some_and(|user| Some(&user.id) == me);
            let name = match &one.who.through {
                Some(through) => Some(&through.name),
                None => user.map(|user| &user.name),
            };
            let did: Vec<String> = one.said.iter().map(|said| filled(said, moment)).collect();
            Change {
                who: name.filter(|_| !by_me).cloned(),
                did: did.join(", "),
                node: one.r#ref.node,
                name: one.name,
                at: one.at,
            }
        })
        .collect()
}

/// The path as people write it, which is without the name of the organization. The same as `pathOf`
/// in `packages/client`.
fn place_of(entry: &Entry) -> String {
    let names = path_of(entry);
    format!("/{}", names[1.min(names.len())..].join("/"))
}

fn path_of(entry: &Entry) -> Vec<String> {
    let above = entry.above.iter().map(|one| one.name.clone());
    above.chain([entry.name.clone()]).collect()
}

impl Engine for Real {
    fn status(&self) -> Result<Status, Error> {
        let it = &self.0;
        let now = it.device.status().map_err(Error::from)?;
        let trouble = {
            let mut trouble = hold(&it.trouble);
            trouble.take_if(|(_, since)| since.elapsed() > STILL);
            trouble.as_ref().map(|(what, _)| what.clone())
        };
        let moving = now.moving.into_iter().map(|one| Moving {
            id: one.id,
            node: one.node,
            name: one.name,
            up: one.way == Way::Up,
            bytes: one.bytes,
            done: one.done,
            speed: one.speed,
        });
        let stuck = now.stuck.into_iter().map(|one| Stuck {
            node: one.node,
            name: one.name,
            why: one.why,
            held: one.held,
        });
        Ok(Status {
            online: now.online,
            signed_out: now.signed_out,
            cut_off: now.cut_off,
            paused: now.paused,
            waiting: now.waiting,
            coming: now.coming,
            moving: moving.collect(),
            folders: now.folders,
            stuck: stuck.collect(),
            notes: now.notes,
            trouble,
            lately: hold(&it.told).lately.clone(),
        })
    }

    fn pause(&self, on: bool) -> Result<(), Error> {
        Ok(self.0.device.pause(on)?)
    }

    fn again(&self) -> Result<(), Error> {
        *hold(&self.0.trouble) = None;
        Ok(self.0.device.again()?)
    }

    fn give_back(&self) -> Result<(), Error> {
        Ok(self.0.device.give_back()?)
    }

    fn chosen(&self) -> Result<Vec<Chosen>, Error> {
        let all = self.0.device.chosen()?;
        // A single file that is always synced is kept by the engine, and opened in the app.
        let folders = all
            .into_iter()
            .filter(|one| one.holds_nodes || one.kind == nbk_checkout::KIND);
        let chosen = |one: Entry| Chosen {
            path: path_of(&one),
            node: one.r#ref.node,
        };
        Ok(folders.map(chosen).collect())
    }

    fn always(&self, node: &NodeId, on: bool) -> Result<(), Error> {
        self.0.device.always(&node.clone().into(), on)
    }

    fn bring(&self, folder: &Path, into: Option<&NodeId>) -> Result<Brought, Error> {
        let it = &self.0;
        let mine = into.is_none();
        let into: Target = match into {
            Some(into) => into.clone().into(),
            None => it.me()?.into(),
        };
        let id = it.device.bring(folder, &into, None)?;
        let made = it.folder(id)?;
        let place = match it.ask(nbk_core::op::Get {
            r#ref: made.node.clone().into(),
        }) {
            Ok(Answer::Get(entry)) => place_of(&entry),
            _ => made.name.clone(),
        };
        Ok(Brought {
            node: made.node,
            name: made.name,
            place,
            mine,
        })
    }

    fn put(&self, node: &NodeId, folder: &Path) -> Result<(), Error> {
        let node = node.clone().into();
        self.0
            .device
            .connect(&node, folder, Connect::Made)
            .map(|_| ())
    }

    fn put_away(&self, folder: i64) -> Result<(), Error> {
        self.0.device.put_away(folder)
    }

    fn let_go(&self, folder: i64) -> Result<(), Error> {
        self.0.device.disconnect(folder)
    }

    fn moved(&self, folder: i64, to: &Path) -> Result<(), Error> {
        self.0.device.moved(folder, to)
    }

    fn decide(&self, folder: i64, what: Decide) -> Result<(), Error> {
        let what = match what {
            Decide::PutBack => Decision::PutBack,
            Decide::RemoveEverywhere => Decision::ThrowAway,
        };
        self.0.device.decide(folder, what)
    }

    fn save(&self, note: i64, to: &Path) -> Result<(), Error> {
        let notes = self.0.device.status().map_err(Error::from)?.notes;
        let kept = notes.into_iter().find_map(|(id, one)| match one {
            Note::Kept { hash, .. } if id == note => Some(hash),
            _ => None,
        });
        let kept = kept.ok_or_else(|| Error::not_found("that work"))?;
        let mut from = self.0.device.kept(&kept).map_err(Error::from)?;
        write_whole(&mut from, to).map_err(|error| match error.kind() {
            io::ErrorKind::StorageFull => Error::Full {
                what: "this disk".into(),
            },
            _ => Error::refused(format!("{}: {error}", to.display())),
        })
    }

    fn dismiss(&self, note: i64) -> Result<(), Error> {
        Ok(self.0.device.dismiss(note)?)
    }

    fn quiet(&self) -> NoticeSettings {
        hold(&self.0.told).quiet.clone()
    }

    fn hear(&self) -> Receiver<Heard> {
        let (to, from) = channel();
        hold(&self.0.listeners).push(to);
        from
    }
}

/// Writes a file beside its place and moves it there once all of it is on the disk. So what was
/// there before is either still whole or replaced as a whole.
fn write_whole(from: &mut File, to: &Path) -> io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let new = to.with_file_name(format!(".{name}.nbk-new"));
    let done = (|| {
        let mut file = File::create(&new)?;
        io::copy(from, &mut file)?;
        file.sync_all()?;
        fs::rename(&new, to)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_core::op::{Read, Watch};
    use nbk_core::{Bytes, Contents, Event, Happened};
    use nbk_sync::Server;
    use serde_json::json;

    /// Nobody answers.
    struct Nobody;
    fn nobody<T>() -> nbk_core::Result<T> {
        let what = "the server".into();
        Err(Error::Unavailable { what })
    }
    impl Server for Nobody {
        fn run(&self, _: Request) -> nbk_core::Result<Answer> {
            nobody()
        }
        fn send(&self, _: Request, _: Bytes) -> nbk_core::Result<Answer> {
            nobody()
        }
        fn open(&self, _: Read) -> nbk_core::Result<(Contents, Bytes)> {
            nobody()
        }
        fn watch(
            &self,
            _: Watch,
        ) -> nbk_core::Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
            nobody()
        }
    }

    #[test]
    fn a_device_without_a_connection_still_answers() {
        let folder = tempfile::tempdir().unwrap();
        let device = Device::open(folder.path(), Arc::new(Nobody), Default::default()).unwrap();
        let real = Real::new(device, |at| at.to_string());
        let now = real.status().unwrap();
        assert!(!now.online && !now.signed_out && now.folders.is_empty());
        assert_eq!(real.chosen().unwrap(), []);
        assert!(real.quiet().hours.is_empty());
        real.pause(true).unwrap();
        assert!(real.status().unwrap().paused);
        // It has to know whose folder it goes in.
        let mine = tempfile::tempdir().unwrap();
        assert!(matches!(
            real.bring(mine.path(), None),
            Err(Error::Unavailable { .. })
        ));
        assert!(real.save(1, &mine.path().join("a")).is_err());
    }

    fn happened(node: &str, user: &str, through: Option<&str>, said: &str) -> Happened {
        let through = through.map(|name| json!({ "id": "c", "name": name }));
        let said = json!({ "id": "x", "text": said, "values": { "to": "Friday" }, "holds": {} });
        let said = if said["text"] == "" {
            json!([])
        } else {
            json!([said])
        };
        serde_json::from_value(json!({
            // The number is missing for much of what people did, so it says nothing.
            "change": null, "what": "nothing", "rev": null, "can_undo": false,
            "ref": format!("node:{node}"), "name": node, "at": 5, "said": said,
            "who": { "user": { "id": user, "name": user }, "through": through, "really": null },
        }))
        .unwrap()
    }

    #[test]
    fn what_changed_last_says_each_thing_once_and_by_whom() {
        let me: NodeId = "sam".parse().unwrap();
        let all = vec![
            happened("a", "dana", None, "changed it"),
            happened("a", "sam", None, "added it"),
            happened("b", "sam", None, "added it"),
            happened("c", "sam", Some("Claude"), "moved it to {to}"),
            happened("d", "sam", None, ""),
        ];
        let said: Vec<_> = changes(all, Some(&me), &|at| at.to_string())
            .into_iter()
            .map(|one| (one.name, one.did, one.who))
            .collect();
        let line = |name: &str, did: &str, who: Option<&str>| {
            (name.to_owned(), did.to_owned(), who.map(str::to_owned))
        };
        assert_eq!(
            said,
            [
                line("a", "changed it", Some("dana")),
                line("b", "added it", None),
                // A script of their own did it, and that is what they want to see.
                line("c", "moved it to Friday", Some("Claude")),
            ]
        );
    }

    #[test]
    fn a_file_is_replaced_whole_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::write(&from, "new").unwrap();
        fs::write(&to, "old").unwrap();
        write_whole(&mut File::open(&from).unwrap(), &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "new");
        // A folder stands there, so it does not work, and leaves nothing behind.
        let taken = folder.path().join("taken");
        fs::create_dir(&taken).unwrap();
        assert!(write_whole(&mut File::open(&from).unwrap(), &taken).is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
    }
}
