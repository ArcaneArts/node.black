//! What is new on the server.

use super::{Base, Said, Sync};
use crate::address;
use crate::message::{self, Side};
use crate::net::Heard;
use crate::net::imap::{Got, Status};
use crate::rules;
use crate::thread;
use crate::work::Set;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

impl Sync<'_> {
    /// Looks at every folder, or only at the inbox.
    pub(super) async fn news(&mut self, only_inbox: bool) -> Heard<()> {
        let mut real = self.real();
        if only_inbox {
            // On Gmail new mail is where everything is.
            let first = if self.folders.gmail {
                "archive"
            } else {
                "inbox"
            };
            real.retain(|(id, _)| id == first);
        }
        let paths: Vec<_> = real.iter().map(|(_, path)| path.as_str()).collect();
        let said = self.imap.status(&paths).await?;
        for (folder, path) in &real {
            if let Some(now) = said.get(path) {
                self.folder(folder, path, now).await?;
                self.save().await?;
            }
        }
        if only_inbox {
            return Ok(());
        }
        // Every folder was looked at, so what was not found again is gone.
        for id in std::mem::take(&mut self.memo.lost) {
            let Some(message) = self.work.find("message", &id).await? else {
                continue;
            };
            if message::there(&message).is_empty() && !message.yes("upload") {
                self.work.stale.insert(message.text("thread").to_owned());
                self.work.remove("message", &id);
            }
        }
        self.save().await
    }

    async fn folder(&mut self, folder: &str, path: &str, now: &Status) -> Heard<()> {
        let base = self.base(folder);
        if now.validity == 0 {
            return Ok(());
        }
        if base.validity != now.validity {
            // The first time, or the server has numbered everything again. The
            // messages we know are recognized as they come by.
            let mut old = std::mem::take(&mut base.old);
            if base.validity != 0 {
                old.push(base.validity);
            }
            *base = Base {
                path: path.to_owned(),
                validity: now.validity,
                next: now.next,
                said: Some(now.into()),
                low: Some(now.next),
                old,
                ..Base::default()
            };
            return Ok(());
        }
        let (next, before) = (base.next, base.said);
        let same = before == Some(now.into());
        // Without a number that goes up with every change, we have to ask.
        let must_ask = now.modseq.is_none();
        let owed = !base.owed.is_empty();
        if same && !must_ask && !owed {
            return Ok(());
        }
        self.imap.select(path, false).await?;
        if owed {
            self.ask_again(folder).await?;
        }
        let mut found = 0;
        if before.is_none_or(|b| b.next != now.next) || now.next > next {
            let uids = self.imap.numbers(next, u32::MAX).await?;
            found = uids.len() as u64;
            for uids in uids.chunks(100) {
                self.take_in(folder, uids, true).await?;
                if let Some(last) = uids.last() {
                    self.base(folder).next = last.saturating_add(1);
                }
                self.arrive().await?;
                self.save().await?;
            }
        }
        match (now.modseq, before.and_then(|b| b.modseq)) {
            (Some(new), Some(old)) if new != old && next > 1 => {
                let changed = self.imap.changed(next - 1, old).await?;
                self.marked(folder, changed).await?;
            }
            (None, _) => self.ask_flags(folder, next, same).await?,
            _ => {}
        }
        let expected = before.map(|b| b.count + found);
        self.base(folder).said = Some(now.into());
        if expected != Some(now.count) {
            self.compare(folder).await?;
        }
        Ok(())
    }

    /// Asks for the headers of messages and adds them. A server can list one that
    /// it does not hand over yet, so what did not come is written down.
    pub(super) async fn take_in(&mut self, folder: &str, uids: &[u32], fresh: bool) -> Heard<()> {
        let heads = self.imap.heads(uids).await?;
        let came: BTreeSet<u32> = heads.iter().map(|g| g.uid).collect();
        let owed = &mut self.base(folder).owed;
        for uid in uids {
            if came.contains(uid) {
                owed.remove(uid);
            } else {
                owed.entry(*uid).or_insert(fresh);
            }
        }
        self.add(folder, heads, fresh).await
    }

    /// Asks once more for what the server did not hand over, and forgets what it
    /// does not list any more.
    async fn ask_again(&mut self, folder: &str) -> Heard<()> {
        let owed = self.base(folder).owed.clone();
        for fresh in [true, false] {
            let uids = owed.iter().filter(|(_, new)| **new == fresh);
            let uids: Vec<u32> = uids.map(|(uid, _)| *uid).collect();
            for uids in uids.chunks(100) {
                self.take_in(folder, uids, fresh).await?;
                self.arrive().await?;
                self.save().await?;
            }
        }
        let left = &self.base(folder).owed;
        let first = left.keys().next().copied();
        let last = left.keys().next_back().copied();
        if let Some((first, last)) = first.zip(last) {
            let there = self.imap.numbers(first, last).await?;
            let there: BTreeSet<u32> = there.into_iter().collect();
            let left = &mut self.base(folder).owed;
            left.retain(|uid, _| there.contains(uid));
        }
        Ok(())
    }

    /// For servers that cannot say what changed: the newest messages each time,
    /// and the others in turns.
    async fn ask_flags(&mut self, folder: &str, next: u32, same: bool) -> Heard<()> {
        const SOME: usize = 300;
        let known: Vec<u32> = self.known(folder).await?.into_keys().collect();
        let known = &known[..known.partition_point(|n| *n < next)];
        let recent = known.len().saturating_sub(SOME);
        let mut ask = known[recent..].to_vec();
        if !same || folder != "inbox" {
            // A different part every five minutes, by the clock.
            let turns = recent.div_ceil(SOME).max(1);
            let turn = (self.cx.now / 300_000) as usize % turns * SOME;
            ask.extend(&known[turn.min(recent)..(turn + SOME).min(recent)]);
            ask.sort_unstable();
            ask.dedup();
        }
        let flags = self.imap.flags(&ask).await?;
        self.marked(folder, flags).await
    }

    /// Every number we know in a folder, and the message that has it.
    async fn known(&mut self, folder: &str) -> Heard<BTreeMap<u32, String>> {
        let of = format!("{folder}.{}", self.base(folder).validity);
        let pages = Query::of("page", 0).only("of", Is::Equal, of);
        let mut out = BTreeMap::new();
        for page in self.work.all(pages).await? {
            let uids = page.fields.get("uids").and_then(Value::as_object);
            for (uid, id) in uids.into_iter().flatten() {
                if let (Ok(uid), Some(id)) = (uid.parse(), id.as_str()) {
                    out.insert(uid, id.to_owned());
                }
            }
        }
        Ok(out)
    }

    /// Finds messages that are gone, and any that we missed.
    async fn compare(&mut self, folder: &str) -> Heard<()> {
        let base = self.base(folder);
        let (low, next) = (base.low.unwrap_or(1).max(1), base.next);
        if next <= low {
            return Ok(());
        }
        let there = self.imap.numbers(low, next - 1).await?;
        let there: BTreeSet<u32> = there.into_iter().collect();
        let known = self.known(folder).await?;
        let gone: Vec<u32> = known
            .keys()
            .copied()
            .filter(|uid| *uid >= low && !there.contains(uid))
            .collect();
        self.vanished(folder, &gone).await?;
        // What it owes us was asked for a moment ago.
        let owed = &self.base(folder).owed;
        let missed: Vec<u32> = there
            .into_iter()
            .filter(|uid| !known.contains_key(uid) && !owed.contains_key(uid))
            .collect();
        for uids in missed.chunks(500) {
            self.take_in(folder, uids, false).await?;
            self.save().await?;
        }
        Ok(())
    }

    pub(super) async fn vanished(&mut self, folder: &str, uids: &[u32]) -> Heard<()> {
        self.load_pages(folder, uids).await?;
        for uid in uids {
            let Some(id) = self.message_at(folder, *uid).await? else {
                continue;
            };
            self.number(folder, *uid, None).await?;
            let place = message::place(folder, self.base(folder).validity, *uid);
            self.gone(&id, &place).await?;
        }
        Ok(())
    }

    /// Takes in the flags of messages we have.
    async fn marked(&mut self, folder: &str, all: Vec<Got>) -> Heard<()> {
        let uids: Vec<_> = all.iter().map(|g| g.uid).collect();
        self.load_pages(folder, &uids).await?;
        for all in all.chunks(500) {
            let mut ids = Vec::new();
            for got in all {
                ids.extend(self.message_at(folder, got.uid).await?);
            }
            self.work.load("message", ids).await?;
            for got in all {
                let Some(id) = self.message_at(folder, got.uid).await? else {
                    continue;
                };
                let Some(mut message) = self.work.find("message", &id).await? else {
                    continue;
                };
                let mut there = message::there(&message);
                let marks = self.marks(got).await?;
                let place = message::place(folder, self.base(folder).validity, got.uid);
                if there.get(&place) == Some(&marks) {
                    continue;
                }
                there.insert(place, marks);
                message::heard(&mut message, &there, &self.folders);
                self.work.stale.insert(message.text("thread").to_owned());
                self.work.put(message);
            }
        }
        Ok(())
    }

    async fn marks(&mut self, got: &Got) -> Heard<String> {
        let flags = got.flags.as_deref().unwrap_or_default();
        let labels = got.labels.as_deref().unwrap_or_default();
        match self.folders.gmail {
            true => self.learn(labels).await?,
            false => self.learn(flags).await?,
        }
        Ok(message::marks(flags, labels))
    }

    /// Adds messages from their headers. One we have already only gets another
    /// place.
    pub(super) async fn add(&mut self, folder: &str, all: Vec<Got>, fresh: bool) -> Heard<()> {
        let mut all = all;
        let heads = all.iter_mut().map(|g| g.bytes.take().unwrap_or_default());
        let mails = self.mail.reader.heads(heads.collect()).await?;
        let validity = self.base(folder).validity;
        let mut found: Vec<(Got, Record)> = Vec::new();
        for (got, mail) in all.into_iter().zip(mails) {
            let record = match mail {
                Some(mail) => message::from_head(&mail, &got, self.cx.now),
                // Nothing to recognize it by. It is still somebody's mail.
                None => {
                    let id = message::id("m", &[&message::place(folder, validity, got.uid)]);
                    let mut record = Record::new("message", id);
                    let at = got.at.unwrap_or(self.cx.now).clamp(0, self.cx.now);
                    record.set("at", Some(at));
                    record.set("bytes", Some(got.size));
                    record
                }
            };
            found.push((got, record));
        }
        let ids = found.iter().map(|(_, r)| r.id.clone());
        self.work.load("message", ids).await?;
        let uids: Vec<_> = found.iter().map(|(g, _)| g.uid).collect();
        self.load_pages(folder, &uids).await?;
        let records: Vec<_> = found.iter().map(|(_, r)| r.clone()).collect();
        thread::load(&mut self.work, &records, &[]).await?;

        let coming = format!("{folder}.");
        for (got, new) in found {
            let marks = self.marks(&got).await?;
            let place = message::place(folder, validity, got.uid);
            self.number(folder, got.uid, Some(&new.id)).await?;
            let old = self.work.find("message", &new.id).await?;
            let is_new = old.is_none();
            let mut message = old.unwrap_or(new);
            let mut there = message::there(&message);
            // It was on its way here, and this is where it ended up.
            there.retain(|p, _| !(p.starts_with(&coming) && p.ends_with(":0")));
            there.insert(place, marks);
            message::heard(&mut message, &there, &self.folders);
            message.flag("upload", false);
            if is_new {
                let from = address::plain(message.text("from"));
                let sent = message.texts("folders").contains(&"sent");
                message.flag("mine", self.mine.contains(&from) || sent);
                let big = got.size > self.mail.limits.message as u64;
                message.flag("too_big", big);
                let at = message.number("at");
                message.set("wanted", at.filter(|_| !big));
                let thread = thread::find(&mut self.work, &message, None).await?;
                message.set("thread", Some(thread));
                if fresh {
                    self.fresh.push(message.id.clone());
                }
            }
            self.memo.lost.remove(&message.id);
            self.work.stale.insert(message.text("thread").to_owned());
            self.work.put(message);
        }
        Ok(())
    }

    /// Everything that happens to mail that has just come in: it is fetched
    /// whole, rules are applied, and people are told.
    async fn arrive(&mut self) -> Heard<()> {
        let fresh = std::mem::take(&mut self.fresh);
        if fresh.is_empty() {
            return Ok(());
        }
        let mut wanted = Vec::new();
        for id in &fresh {
            wanted.extend(self.work.find("message", id).await?);
        }
        // Large ones can wait. Their headers are enough for now.
        wanted.retain(|m| m.number("bytes").unwrap_or_default() < 5 << 20);
        self.fetch(wanted).await?;
        rules::arrived(self.mail, &mut self.work, &fresh).await?;
        Ok(())
    }

    /// Fetches whole messages, which all have to be in places we know.
    pub(super) async fn fetch(&mut self, messages: Vec<Record>) -> Heard<()> {
        let mut by_folder: BTreeMap<String, Vec<(u32, Record)>> = BTreeMap::new();
        for message in messages {
            let there = message::there(&message);
            let place = there.keys().find_map(|p| {
                let (folder, validity, uid) = message::read_place(p)?;
                let base = self.memo.folders.get(folder)?;
                (base.validity == validity && uid > 0).then(|| (folder.to_owned(), uid))
            });
            if let Some((folder, uid)) = place {
                by_folder.entry(folder).or_default().push((uid, message));
            }
        }
        for (folder, mut all) in by_folder {
            all.sort_by_key(|(uid, _)| *uid);
            let path = self.base(&folder).path.clone();
            self.imap.select(&path, false).await?;
            let uids: Vec<_> = all.iter().map(|(uid, _)| *uid).collect();
            let mut whole: BTreeMap<_, _> = self
                .imap
                .whole(&uids)
                .await?
                .into_iter()
                .filter_map(|g| Some((g.uid, g.bytes?)))
                .collect();
            for (uid, mut message) in all {
                message.set("wanted", None::<Time>);
                let Some(bytes) = whole.remove(&uid) else {
                    // It is gone, and the next look will find that out.
                    self.work.put(message);
                    continue;
                };
                let mail = self.mail.reader.mail(&bytes).await?;
                if let Some(mail) = &mail {
                    let is = message::id_of(mail, bytes.len() as u64);
                    if is != message.id && message.fields.contains_key("mid") {
                        // Another message has this number now, and the server
                        // did not say so. Look at the folder again.
                        self.vanished(&folder, &[uid]).await?;
                        self.base(&folder).said = None;
                        continue;
                    }
                    message::fill(&mut message, mail);
                }
                let label = match message.fields.contains_key("files") {
                    true => "attachments",
                    false => "messages",
                };
                message.set("bytes", Some(bytes.len()));
                let blob = self.cx.put_blob(label, bytes).await?;
                message.set("raw", Some(blob.id));
                self.work.stale.insert(message.text("thread").to_owned());
                self.work.put(message);
            }
        }
        Ok(())
    }
}

/// Whether a message is in the inbox, on our side.
pub(crate) fn in_inbox(message: &Record) -> bool {
    Side::here(message).folders.contains("inbox")
}

impl Said {
    /// Some messages left, because we took them away.
    pub(super) fn fewer(&mut self, by: usize) {
        self.count = self.count.saturating_sub(by as u64);
    }
}
