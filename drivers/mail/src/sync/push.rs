//! Passing on what changed here.

use super::Sync;
use crate::message::{self, Side, There};
use crate::net::{Heard, Trouble};
use crate::work::Set;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// Something to do with messages in one folder on the server. In this order:
/// once a message was moved, its old number means nothing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Do {
    Flag {
        on: bool,
        flag: String,
    },
    /// Only on Gmail.
    Label {
        on: bool,
        label: String,
    },
    Copy {
        to: String,
    },
    /// `path` can be another name for the folder: on Gmail the inbox is a way
    /// into the folder with everything.
    Move {
        to: String,
        path: String,
    },
    Remove,
}

/// What to do in each folder, and with which messages: number and ID.
type Plan = BTreeMap<(Do, String), Vec<(u32, String)>>;

/// How long to wait before we file a sent message ourselves. Many servers do it
/// on their own.
const FILES_ITSELF: i64 = 10_000;

impl Sync<'_> {
    /// Sends everything that is different here.
    pub(super) async fn push(&mut self) -> Heard<()> {
        self.push_folders().await?;
        loop {
            let moved = self.cx.changed("message", self.memo.rev, 500).await?;
            let Some(last) = moved.last() else {
                break;
            };
            let ids = moved.iter().filter(|m| !m.removed);
            let ids: Vec<_> = ids.map(|m| m.id.clone()).collect();
            self.work.load("message", ids.iter().cloned()).await?;
            let mut plan = Plan::new();
            for id in ids {
                let Some(message) = self.work.find("message", &id).await? else {
                    continue;
                };
                if message.yes("upload") && !message.fields.contains_key("folders") {
                    // Deleted before the server ever had it.
                    self.work.remove("message", &id);
                    continue;
                }
                self.plan(&message, &mut plan);
            }
            for ((what, folder), all) in plan {
                self.carry_out(&what, &folder, all).await?;
                // So that a crash repeats one of these at most.
                self.save().await?;
            }
            self.memo.rev = last.rev;
            self.save().await?;
        }
        self.upload().await?;
        self.drop_folders().await
    }

    /// Works out what the server has to do for one message.
    fn plan(&mut self, message: &Record, plan: &mut Plan) {
        if message.yes("upload") {
            self.memo.uploads.insert(message.id.clone());
            return;
        }
        let there = message::there(message);
        let ours = Side::here(message).tidy(&self.folders);
        let before = Side::there(&there, &self.folders);
        if ours == before {
            return;
        }
        // Places whose number we know.
        let mut places: Vec<(&str, u32, BTreeSet<&str>)> = Vec::new();
        for (place, marks) in &there {
            let Some((folder, validity, uid)) = message::read_place(place) else {
                continue;
            };
            let base = self.memo.folders.get(folder);
            if uid > 0 && base.is_some_and(|b| b.validity == validity) {
                places.push((folder, uid, marks.split(' ').collect()));
            }
        }
        if places.is_empty() {
            // It is on its way somewhere. When it is found again it counts as
            // changed, and we come back here.
            return;
        }
        let mut add = |what: Do, folder: &str, uid: u32| {
            let all = plan.entry((what, folder.to_owned())).or_default();
            all.push((uid, message.id.clone()));
        };
        let flags = [
            ("\\Seen", !ours.unread, ours.unread != before.unread),
            ("\\Flagged", ours.starred, ours.starred != before.starred),
            (
                "\\Answered",
                ours.answered,
                ours.answered != before.answered,
            ),
            (
                "$Forwarded",
                ours.forwarded,
                ours.forwarded != before.forwarded,
            ),
        ];
        for (flag, on, differs) in flags {
            for (folder, uid, marks) in places.iter().filter(|_| differs) {
                if marks.contains(flag) != on {
                    let flag = flag.to_owned();
                    add(Do::Flag { on, flag }, folder, *uid);
                }
            }
        }
        let gmail = self.folders.gmail;
        let differ = ours.labels.symmetric_difference(&before.labels);
        for label in differ {
            let on = ours.labels.contains(label);
            let known = self.folders.labels.iter().find(|(_, id)| *id == label);
            let Some((name, _)) = known else {
                continue;
            };
            for (folder, uid, _) in &places {
                let what = match gmail {
                    true => Do::Label {
                        on,
                        label: name.clone(),
                    },
                    false => Do::Flag {
                        on,
                        flag: name.clone(),
                    },
                };
                add(what, folder, *uid);
            }
        }
        if ours.folders == before.folders {
            return;
        }
        if ours.folders.is_empty() {
            // Only deleting for good leaves a message in no folder at all.
            for (folder, uid, _) in &places {
                add(Do::Remove, folder, *uid);
            }
            return;
        }
        if gmail {
            let has = |f: &str| ours.folders.contains(f);
            let want = ["trash", "spam"].into_iter().find(|f| has(f));
            let want = want.unwrap_or("archive");
            for (folder, uid, _) in &places {
                if *folder == want {
                    let inbox = has("inbox");
                    if want == "archive" && inbox != before.folders.contains("inbox") {
                        let label = "\\Inbox".to_owned();
                        add(Do::Label { on: inbox, label }, folder, *uid);
                    }
                    continue;
                }
                let to = if has("inbox") { "inbox" } else { want };
                if let Some(base) = self.memo.folders.get(to) {
                    let (to, path) = (want.to_owned(), base.path.clone());
                    add(Do::Move { to, path }, folder, *uid);
                }
            }
            return;
        }
        let mut leaving: Vec<_> = places
            .iter()
            .filter(|(folder, ..)| !ours.folders.contains(*folder))
            .collect();
        for to in ours.folders.difference(&before.folders) {
            let Some(base) = self.memo.folders.get(to) else {
                continue;
            };
            let to = to.clone();
            match leaving.pop() {
                Some((folder, uid, _)) => {
                    let path = base.path.clone();
                    add(Do::Move { to, path }, folder, *uid);
                }
                None => add(Do::Copy { to }, places[0].0, places[0].1),
            }
        }
        for (folder, uid, _) in leaving {
            add(Do::Remove, folder, *uid);
        }
    }

    async fn carry_out(
        &mut self,
        what: &Do,
        folder: &str,
        mut all: Vec<(u32, String)>,
    ) -> Heard<()> {
        all.sort();
        all.dedup();
        let path = self.base(folder).path.clone();
        self.imap.select(&path, true).await?;
        for all in all.chunks(500) {
            let uids: Vec<_> = all.iter().map(|(uid, _)| *uid).collect();
            let went = match what {
                Do::Flag { on, flag } => {
                    let flag = std::slice::from_ref(flag);
                    self.imap
                        .store(&uids, *on, false, flag)
                        .await
                        .map(|()| None)
                }
                Do::Label { on, label } => {
                    let label = std::slice::from_ref(label);
                    self.imap
                        .store(&uids, *on, true, label)
                        .await
                        .map(|()| None)
                }
                Do::Copy { to } => {
                    let path = self.base(to).path.clone();
                    self.imap.copy(&uids, &path).await
                }
                Do::Move { path, .. } => self.imap.shift(&uids, path).await,
                Do::Remove => self.imap.remove(&uids).await.map(|()| None),
            };
            let went = match went {
                Ok(went) => went,
                Err(Trouble::Refused(why)) => {
                    // The rest may still work. This stays different until
                    // somebody touches it again.
                    self.refused = Some(why);
                    continue;
                }
                Err(other) => return Err(other),
            };
            let went = went.map(|(validity, pairs)| (validity, BTreeMap::from_iter(pairs)));
            for (uid, id) in all {
                self.done(what, folder, *uid, id, went.as_ref()).await?;
            }
        }
        let leaves = matches!(what, Do::Move { .. } | Do::Remove);
        if leaves && let Some(said) = &mut self.base(folder).said {
            said.fewer(all.len());
        }
        Ok(())
    }

    /// Writes down what the server now has.
    async fn done(
        &mut self,
        what: &Do,
        folder: &str,
        uid: u32,
        id: &str,
        went: Option<&(u32, BTreeMap<u32, u32>)>,
    ) -> Heard<()> {
        let Some(mut message) = self.work.find("message", id).await? else {
            return Ok(());
        };
        let mut there = message::there(&message);
        let validity = self.base(folder).validity;
        let place = message::place(folder, validity, uid);
        let marks = there.get(&place).cloned().unwrap_or_default();
        let set = |mark: &str, on: bool| {
            let mut all: BTreeSet<_> = marks.split(' ').filter(|m| !m.is_empty()).collect();
            match on {
                true => all.insert(mark),
                false => all.remove(mark),
            };
            all.into_iter().collect::<Vec<_>>().join(" ")
        };
        match what {
            Do::Flag { on, flag } => drop(there.insert(place, set(flag, *on))),
            Do::Label { on, label } => {
                let mark = message::marks(&[], std::slice::from_ref(label));
                there.insert(place, set(&mark, *on));
            }
            Do::Copy { to } => self.arrived(&mut there, to, uid, id, &marks, went).await?,
            Do::Move { to, path } => {
                there.remove(&place);
                self.number(folder, uid, None).await?;
                let inbox = self.folders.gmail && path.eq_ignore_ascii_case("INBOX");
                let marks = match inbox {
                    true => set("=\\Inbox", true),
                    false => set("=\\Inbox", false),
                };
                self.arrived(&mut there, to, uid, id, &marks, went).await?;
            }
            Do::Remove if self.imap.can("UIDPLUS") => {
                there.remove(&place);
                self.number(folder, uid, None).await?;
            }
            // Marked, and the server or another program cleans it up.
            Do::Remove => drop(there.insert(place, set("\\Deleted", true))),
        }
        message::set_there(&mut message, &there);
        if there.is_empty() {
            self.memo.lost.insert(id.to_owned());
        }
        self.work.put(message);
        Ok(())
    }

    /// Notes where a message ended up. With number 0 if the server did not say,
    /// and then it is recognized when it is seen there.
    async fn arrived(
        &mut self,
        there: &mut There,
        to: &str,
        uid: u32,
        id: &str,
        marks: &str,
        went: Option<&(u32, BTreeMap<u32, u32>)>,
    ) -> Heard<()> {
        let validity = self.base(to).validity;
        let new = match went {
            Some((v, pairs)) if *v == validity => pairs.get(&uid).copied(),
            _ => Some(0),
        };
        // It said where the others went, so this one was gone already.
        let Some(new) = new else {
            return Ok(());
        };
        there.insert(message::place(to, validity, new), marks.to_owned());
        if new > 0 {
            self.number(to, new, Some(id)).await?;
        }
        Ok(())
    }

    /// Puts messages on the server that are only here: copies of what was sent,
    /// and what somebody added from a file.
    async fn upload(&mut self) -> Heard<()> {
        for id in self.memo.uploads.clone() {
            let found = self.work.find("message", &id).await?;
            let Some(mut message) = found.filter(|m| m.yes("upload")) else {
                self.memo.uploads.remove(&id);
                continue;
            };
            let sent = message.texts("folders").contains(&"sent");
            let age = self.cx.now - message.number("at").unwrap_or_default();
            if sent && (0..FILES_ITSELF).contains(&age) {
                let at = self.cx.now + FILES_ITSELF - age;
                self.work.wake("sync", at);
                continue;
            }
            self.memo.uploads.remove(&id);
            let Some((folder, path)) = self.target(&message) else {
                continue;
            };
            self.imap.select(&path, false).await?;
            // It may be there already: the server files what it sends, or we
            // were cut off after putting it there.
            let mid = message.text("mid").to_owned();
            let there = match mid.is_empty() {
                true => Vec::new(),
                false => self.imap.by_message_id(&mid).await?,
            };
            let validity = self.base(&folder).validity;
            let uid = match there.last() {
                Some(uid) => Some(*uid),
                // Gmail always files what it sends, sooner or later.
                None if sent && self.folders.gmail => None,
                None => {
                    let raw = self.cx.blob(message.text("raw")).await?;
                    let side = Side::here(&message);
                    let mut flags = Vec::new();
                    for (flag, on) in [("\\Seen", !side.unread), ("\\Flagged", side.starred)] {
                        flags.extend(on.then(|| flag.to_owned()));
                    }
                    let at = message.number("at").unwrap_or(self.cx.now);
                    match self.imap.append(&path, &flags, at, &raw).await {
                        Ok(got) => got.filter(|(v, _)| *v == validity).map(|(_, uid)| uid),
                        Err(Trouble::Refused(why)) => {
                            self.refused = Some(why);
                            continue;
                        }
                        Err(other) => return Err(other),
                    }
                }
            };
            let side = Side::here(&message);
            let mut marks = Vec::new();
            for (flag, on) in [("\\Seen", !side.unread), ("\\Flagged", side.starred)] {
                marks.extend(on.then(|| flag.to_owned()));
            }
            let labels = match (self.folders.gmail, sent, side.folders.contains("inbox")) {
                (true, true, _) => vec!["\\Sent".to_owned()],
                (true, _, true) => vec!["\\Inbox".to_owned()],
                _ => Vec::new(),
            };
            let place = message::place(&folder, validity, uid.unwrap_or(0));
            let now = [(place, message::marks(&marks, &labels))].into();
            message::set_there(&mut message, &now);
            message.flag("upload", false);
            if let Some(uid) = uid {
                self.number(&folder, uid, Some(&id)).await?;
            }
            self.work.put(message);
            self.save().await?;
        }
        Ok(())
    }

    /// The folder a message should be put in on the server: ours, and its name
    /// there.
    fn target(&self, message: &Record) -> Option<(String, String)> {
        let folders = message.texts("folders");
        let folder = *folders.first()?;
        let path = self.memo.folders.get(folder)?.path.clone();
        let real = match self.folders.gmail {
            true if !matches!(folder, "trash" | "spam") => "archive",
            _ => folder,
        };
        Some((real.to_owned(), path))
    }
}
