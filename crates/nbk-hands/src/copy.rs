//! Copying between computers and the tree.
//!
//! It is made of the same operations that a person has, for whoever started it. So
//! there is no other way in or out here, and it ends when they lose their access.

use crate::{Hands, hold};
use nbk_core::op::{Create, Customize, Get, List, Read, Upload};
use nbk_core::{
    Answer, Caller, Copying, Core, Entry, Error, LeftOut, Op, Part, Request, Result, Target, Time,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How long what is over can be seen.
const KEPT: Time = 60 * 60 * 1000;
/// How many somebody can have at once.
const MOST: usize = 5;
/// How much of what was left out is told.
const TOLD: usize = 100;
/// After so many things in a row that did not work, nothing will.
const PATIENCE: usize = 20;

#[derive(Default)]
pub(crate) struct Copies(Mutex<Vec<Arc<One>>>);

struct One {
    caller: Caller,
    at: Time,
    stop: AtomicBool,
    bytes: Arc<AtomicU64>,
    state: Mutex<Copying>,
    ended: Mutex<Option<Time>>,
}

/// Something that is left to do.
struct Left {
    from: Entry,
    /// The folder it goes into.
    into: Target,
    /// Its path from what was copied, for whoever reads what was left out.
    path: String,
}

/// Counts what goes by.
struct Counting {
    bytes: nbk_core::Bytes,
    all: Arc<One>,
}

impl std::io::Read for Counting {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.all.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("somebody stopped it"));
        }
        let long = self.bytes.read(into)?;
        self.all.bytes.fetch_add(long as u64, Ordering::Relaxed);
        Ok(long)
    }
}

impl One {
    /// Whether it was started through the same connection. Another one of the same
    /// person may be kept to a few folders, and should not hear of others.
    fn is_from(&self, caller: &Caller) -> bool {
        let of = |one: &Caller| (one.user.clone(), one.connection.clone(), one.really.clone());
        of(&self.caller) == of(caller)
    }

    fn now(&self) -> Copying {
        let mut now = hold(&self.state).clone();
        now.bytes = self.bytes.load(Ordering::Relaxed);
        now
    }

    fn leave_out(&self, path: String, why: String) {
        let mut state = hold(&self.state);
        if state.left_out.len() < TOLD {
            state.left_out.push(LeftOut { path, why });
        }
    }
}

/// Whether an error is about whoever copies, and not about one file.
fn ends_it(e: &Error) -> bool {
    matches!(e, Error::SignedOut | Error::CutOff | Error::Full { .. })
}

/// Whether something is in a folder, or is that folder.
fn is_in(what: &Entry, folder: &Entry) -> bool {
    let above = what.above.iter().map(|one| &one.r#ref);
    above.chain([&what.r#ref]).any(|one| *one == folder.r#ref)
}

impl Hands {
    async fn entry_at(&self, caller: &Caller, at: Target) -> Result<Entry> {
        let get = Request::from(Op::from(Get { r#ref: at }));
        match self.run(caller, get).await? {
            Answer::Get(entry) => Ok(entry),
            _ => Err(Error::broken("the answer of another operation")),
        }
    }

    pub(crate) async fn copy(
        &self,
        caller: &Caller,
        from: Vec<Target>,
        to: Target,
    ) -> Result<Copying> {
        if from.is_empty() {
            return Err(Error::bad_input("from", "needs something to copy"));
        }
        let into = self.entry_at(caller, to).await?;
        // A computer itself holds what it gives, and nothing can be put beside that.
        if !into.holds_nodes {
            let why = "is no folder. For a computer, choose one of its folders";
            return Err(Error::bad_input("to", why));
        }
        let mut left = Vec::new();
        for one in from {
            let one = self.entry_at(caller, one).await?;
            if is_in(&into, &one) {
                return Err(Error::refused("a folder cannot be copied into itself"));
            }
            left.push(Left {
                path: one.name.clone(),
                from: one,
                into: into.r#ref.clone().into(),
            });
        }
        let now = self.0.now();
        let one = Arc::new(One {
            caller: caller.clone(),
            at: now,
            stop: AtomicBool::new(false),
            bytes: Arc::default(),
            state: Mutex::new(Copying {
                id: crate::files::id_of(None)?,
                names: left.iter().map(|one| one.from.name.clone()).collect(),
                to: into.r#ref.clone(),
                to_name: into.name.clone(),
                busy: true,
                files: 0,
                bytes: 0,
                now: None,
                left_out: vec![],
                why: None,
                at: now,
            }),
            ended: Mutex::default(),
        });
        {
            let mut all = hold(&self.0.copies.0);
            all.retain(|one| hold(&one.ended).is_none_or(|ended| ended + KEPT > now));
            let theirs = all.iter().filter(|one| one.caller.user == caller.user);
            if theirs.filter(|one| hold(&one.ended).is_none()).count() >= MOST {
                return Err(Error::refused(format!(
                    "you are copying {MOST} things already. Wait until one is done"
                )));
            }
            all.push(one.clone());
        }
        let (hands, goes_on) = (self.clone(), one.clone());
        // First things first: what was given first is taken from the end.
        left.reverse();
        tokio::spawn(async move {
            let why = hands.copy_all(&goes_on, left).await.err();
            let mut state = hold(&goes_on.state);
            (state.busy, state.now) = (false, None);
            state.why = why.map(|why| why.to_string());
            *hold(&goes_on.ended) = Some(hands.0.now());
        });
        Ok(one.now())
    }

    pub(crate) fn copies_of(&self, caller: &Caller) -> Vec<Copying> {
        let now = self.0.now();
        let all = hold(&self.0.copies.0);
        let theirs = all.iter().filter(|one| one.is_from(caller));
        let seen = theirs.filter(|one| hold(&one.ended).is_none_or(|at| at + KEPT > now));
        let mut seen: Vec<_> = seen.collect();
        seen.sort_by_key(|one| std::cmp::Reverse(one.at));
        seen.into_iter().map(|one| one.now()).collect()
    }

    pub(crate) fn stop_copy(&self, caller: &Caller, id: &str) -> Result<()> {
        let all = hold(&self.0.copies.0);
        let theirs = all.iter().filter(|one| one.is_from(caller));
        let one = theirs.into_iter().find(|one| hold(&one.state).id == id);
        let one = one.ok_or_else(|| Error::not_found(format!("copy {id}")))?;
        one.stop.store(true, Ordering::Relaxed);
        Ok(())
    }

    async fn copy_all(&self, one: &Arc<One>, mut left: Vec<Left>) -> Result<()> {
        let mut wrong = 0;
        while let Some(next) = left.pop() {
            if one.stop.load(Ordering::Relaxed) {
                return Err(Error::refused("somebody stopped it"));
            }
            hold(&one.state).now = Some(next.path.clone());
            let path = next.path.clone();
            match self.copy_one(one, next).await {
                Ok(more) => {
                    left.extend(more.into_iter().rev());
                    wrong = 0;
                }
                Err(e) if ends_it(&e) => return Err(e),
                Err(e) => {
                    if one.stop.load(Ordering::Relaxed) {
                        return Err(Error::refused("somebody stopped it"));
                    }
                    wrong += 1;
                    one.leave_out(path, e.to_string());
                    if wrong >= PATIENCE {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    /// Copies one thing. Gives what is in it, if it is a folder.
    async fn copy_one(&self, one: &Arc<One>, next: Left) -> Result<Vec<Left>> {
        let Left { from, into, path } = next;
        let caller = &one.caller;
        let at = Target::from(from.r#ref.clone());
        let create = |name: String, kind: Option<&str>| Create {
            r#in: into.clone(),
            id: None,
            name,
            kind: kind.map(str::to_owned),
            input: Default::default(),
            text: None,
            blob: None,
            rename: true,
            dated: None,
        };
        if from.level.is_none() {
            return Err(Error::refused("it is closed to you"));
        }
        let is_link = from.link.is_some() || from.facts.get("link").is_some_and(|it| it == true);
        if !from.holds_nodes {
            if from.kind == "other" && matches!(from.r#ref.part, Some(Part::Path(_))) {
                return Err(Error::refused("it is no file with contents"));
            }
            let read = Read {
                r#ref: at,
                rev: None,
                blob: None,
                r#as: None,
                from: None,
                to: None,
            };
            let (contents, bytes) = self.open_any(caller, read).await?;
            let counted = Counting {
                bytes,
                all: one.clone(),
            };
            let new = Request::from(Op::from(create(contents.name, None)));
            if let Answer::Create(made) = self.send(caller, new, Box::new(counted)).await? {
                self.look_like(caller, &from, made.entry.r#ref).await;
            }
            hold(&one.state).files += 1;
            return Ok(vec![]);
        }
        // It could lead to a folder that it is in itself, and never end.
        if is_link {
            return Err(Error::refused("it is a link to a folder"));
        }
        let new = Request::from(Op::from(create(from.name.clone(), Some("folder"))));
        let Answer::Create(made) = self.run(caller, new).await? else {
            return Err(Error::broken("the answer of another operation"));
        };
        self.look_like(caller, &from, made.entry.r#ref.clone())
            .await;
        let into = Target::from(made.entry.r#ref);
        let (mut more, mut after) = (Vec::new(), None);
        loop {
            let list = List {
                r#ref: at.clone(),
                after,
                limit: Some(500),
            };
            let list = Request::from(Op::from(list));
            let Answer::List(page) = self.run(caller, list).await? else {
                return Err(Error::broken("the answer of another operation"));
            };
            more.extend(page.items.into_iter().map(|one| Left {
                path: format!("{path}/{}", one.name),
                from: one,
                into: into.clone(),
            }));
            after = page.next;
            if after.is_none() {
                return Ok(more);
            }
        }
    }

    /// Gives a copy the color, the emoji and the picture of what it was made from. A copy
    /// without them is still one, so nothing is said if it does not work, such as on a
    /// computer, which has no place for that.
    async fn look_like(&self, caller: &Caller, from: &Entry, copy: nbk_core::Ref) {
        let Some(look) = from.look.clone() else {
            return;
        };
        let picture = match &look.picture {
            Some(blob) => self.picture_of(caller, from, blob).await.ok(),
            None => None,
        };
        let same = Customize {
            r#ref: copy.into(),
            color: look.color,
            emoji: look.emoji,
            picture,
        };
        let _ = self.run(caller, Request::from(Op::from(same))).await;
    }

    /// Stores the picture of a node once more, for another one.
    async fn picture_of(&self, caller: &Caller, from: &Entry, blob: &str) -> Result<String> {
        let read = Read {
            r#ref: from.r#ref.clone().into(),
            rev: None,
            blob: Some(blob.to_owned()),
            r#as: None,
            from: None,
            to: None,
        };
        let (_, bytes) = self.open_any(caller, read).await?;
        let label = Some("picture".into());
        let upload = Request::from(Op::from(Upload { label }));
        match self.send(caller, upload, bytes).await? {
            Answer::Upload(blob) => Ok(blob.id),
            _ => Err(Error::broken("the answer of another operation")),
        }
    }

    async fn open_any(
        &self,
        caller: &Caller,
        read: Read,
    ) -> Result<(nbk_core::Contents, nbk_core::Bytes)> {
        Core::open(self, caller, read).await
    }
}
