//! Sending what was changed here.
//!
//! A change is sent on top of what we knew when it was made. If the server has
//! something else by then, nothing of either side is overwritten: see `clash`.

use crate::clash::{self, Here};
use crate::db::Tx;
use crate::device::{Inner, Job};
use crate::hear::{self, From};
use crate::nodes::{self, find};
use crate::older::{self, First};
use crate::records;
use crate::server::{ask, send, send_from};
use crate::status::{OnItsWay, Way};
use crate::waiting::{self, Wait, What};
use crate::{Error, Result};
use nbk_core::{Entry, NodeId, Request, Target, Trashed, name_key, op};
use std::io::{Read, Seek, SeekFrom};

/// How often one change is tried in one go, when each answer teaches something.
const TRIES: usize = 9;

/// How often something may be broken before it is put aside for a while.
const BROKEN: u32 = 4;

impl Inner {
    /// Sends one change. Returns when it is done, or when it became something
    /// else.
    pub fn send(&self, seq: i64) -> Result<()> {
        for _ in 0..TRIES {
            let Some(wait) = self.db.read(|c| waiting::find(c, seq))? else {
                return Ok(());
            };
            if wait.stuck.is_some() {
                return Ok(());
            }
            if self.ask_again(&wait)? {
                continue;
            }
            if !self.is_ready(&wait)? {
                return Ok(());
            }
            if self.db.read(|c| older::stays(c, &wait))? {
                return self.stuck(&wait, older::why_it_stays());
            }
            let sent = match &wait.what {
                What::Make { .. } => self.send_make(&wait),
                What::Write { .. } => self.send_write(&wait),
                What::Move { .. } => self.send_move(&wait),
                What::Trash { .. } => self.send_trash(&wait),
                What::Merge { .. } => self.send_merge(&wait),
                What::Ask { .. } => self.send_other(&wait),
            };
            match sent {
                Err(Error::Server(nbk_core::Error::Broken { .. }))
                    if self.tries(&Job::Send(seq)) >= BROKEN =>
                {
                    let Err(Error::Server(why)) = sent else {
                        return Ok(());
                    };
                    return self.stuck(&wait, why);
                }
                Ok(Sent::Again) => {}
                other => return other.map(|_| ()),
            }
        }
        // It keeps changing. Everything else goes first.
        Err(Error::Busy {
            file: "the server".into(),
        })
    }

    /// If the server was put back from a backup, asks it what it has now, before
    /// anything is sent on top of what it had then. Says whether it had to.
    fn ask_again(&self, wait: &Wait) -> Result<bool> {
        let mut asked = false;
        while let Some(first) = self.db.read(|c| older::ask_first(c, wait))? {
            asked = true;
            match first {
                First::Node(node) => _ = self.check(&node)?,
                First::Records(node) => {
                    self.fetch_records(&node)?;
                    self.compare_records(&node)?;
                }
            }
        }
        Ok(asked)
    }

    /// Whether the folder it goes in is on the server by now.
    fn is_ready(&self, wait: &Wait) -> Result<bool> {
        let Some(into) = &wait.into else {
            return Ok(true);
        };
        let folder = self.db.read(|c| find(c, into))?;
        Ok(folder.is_none_or(|folder| folder.told.is_some()))
    }

    /// Makes one request for a change. The ID is always the same, so the server
    /// does it once.
    fn request(&self, wait: &Wait, op: op::Op) -> nbk_core::Result<op::Answer> {
        if broken!("forgets a change before the server has it") {
            let _ = self.note(|tx| waiting::remove(tx, wait.seq));
        }
        let mut id = wait.request.clone();
        if broken!("sends the same thing as if it was new") {
            id += &format!(" {}", self.clock.running().as_nanos());
        }
        passed!("a change is about to be sent");
        let answer = self.server.run(Request { op, id: Some(id) });
        passed!("a change was sent");
        answer
    }

    /// Writes down that a change was done, together with what the server said.
    fn sent(&self, wait: &Wait, then: impl FnOnce(&Tx<'_>, &Here) -> Result<()>) -> Result<Sent> {
        let here = self.here();
        self.note(|tx| {
            let was = match &wait.node {
                Some(node) => find(tx, &nodes::resolve(tx, node)?)?.and_then(|node| node.parent),
                None => None,
            };
            // While it was on its way, we may have heard something that made it
            // into something else. That still has to happen.
            let now = waiting::find(tx, wait.seq)?;
            if now.is_some_and(|now| now.request == wait.request) {
                waiting::remove(tx, wait.seq)?;
                // The server has these now.
                for hash in wait.mentions() {
                    let sql = "DELETE FROM handed WHERE hash = ?1 AND tick <= ?2";
                    crate::db::run(tx, sql, &[&hash, &wait.tick])?;
                }
            }
            crate::about::set_sent(tx)?;
            then(tx, &here)?;
            if let Some(node) = &wait.node {
                let node = nodes::resolve(tx, node)?;
                nodes::refresh(tx, &node)?;
                // Somebody else may have moved it or given it another name by now, and until
                // this was sent, ours was in front of that.
                clash::lands(tx, &here, &node, was.as_ref())?;
            }
            hear::sweep(tx)
        })?;
        passed!("a change was confirmed");
        Ok(Sent::Done)
    }

    fn send_make(&self, wait: &Wait) -> Result<Sent> {
        let What::Make {
            name,
            kind,
            say_kind,
            input,
            hash,
            ..
        } = &wait.what
        else {
            return Ok(Sent::Done);
        };
        let (Some(node), Some(folder)) = (&wait.node, &wait.into) else {
            return Ok(Sent::Done);
        };
        if !self.upload_for(wait)? {
            return self.nothing_to_send(wait);
        }
        let create = op::Create {
            r#in: Target::from(folder.clone()),
            id: Some(node.clone()),
            name: name.clone(),
            kind: say_kind.then(|| kind.clone()),
            input: input.clone(),
            text: None,
            blob: hash.clone(),
            rename: false,
            dated: None,
        };
        let e = match self.request(wait, create.into()) {
            Ok(op::Answer::Create(made)) => {
                return self.sent(wait, |tx, here| hear::tell(tx, here, made.entry, From::Us));
            }
            Ok(_) => return Err(wrong_answer()),
            Err(e) => e,
        };
        match e {
            nbk_core::Error::Taken { .. } => self.name_is_taken(wait, folder, name),
            _ if needs_upload(&e) => Ok(Sent::Again),
            nbk_core::Error::NotFound { .. }
            | nbk_core::Error::NoAccess { .. }
            | nbk_core::Error::Refused { .. } => {
                // Perhaps the folder is gone, or closed to us. Then this has
                // become something else.
                self.check(folder)?;
                // Or it is there: the answer got lost, and another device made it again
                // after the server was put back.
                self.check(node)?;
                let now = self.db.read(|c| waiting::find(c, wait.seq))?;
                match now {
                    Some(now) if now == *wait => self.stuck(wait, e).map(|()| Sent::Done),
                    _ => Ok(Sent::Again),
                }
            }
            e => self.give_up(wait, e),
        }
    }

    fn send_write(&self, wait: &Wait) -> Result<Sent> {
        let (Some(id), What::Write { hash, on, .. }) = (&wait.node, &wait.what) else {
            return Ok(Sent::Done);
        };
        let Some(node) = self.db.read(|c| find(c, id))? else {
            return self.set_aside(wait);
        };
        let Some(told) = &node.told else {
            return Ok(Sent::Done);
        };
        if told.hash.as_ref() == Some(hash) {
            // Somebody made the same change, or we did and the answer got lost.
            return self.sent(wait, |_, _| Ok(()));
        }
        if told.hash != *on && !broken!("writes over what somebody else wrote") {
            return self.keep_both(wait);
        }
        if !self.upload_for(wait)? {
            return self.nothing_to_send(wait);
        }
        let base = if broken!("writes over what somebody else wrote") {
            None
        } else {
            told.rev
        };
        let write = op::Write {
            r#ref: Target::from(id.clone()),
            text: None,
            blob: Some(hash.clone()),
            base,
        };
        let e = match self.request(wait, write.into()) {
            Ok(op::Answer::Write(entry)) => {
                return self.sent(wait, |tx, here| hear::tell(tx, here, entry, From::Us));
            }
            Ok(_) => return Err(wrong_answer()),
            Err(e) => e,
        };
        match e {
            _ if needs_upload(&e) => Ok(Sent::Again),
            nbk_core::Error::Conflict { .. } | nbk_core::Error::NotFound { .. } => {
                self.check(id)?;
                Ok(Sent::Again)
            }
            nbk_core::Error::Full { .. } => self.stuck(wait, e).map(|()| Sent::Done),
            nbk_core::Error::Unavailable { .. }
            | nbk_core::Error::SignedOut
            | nbk_core::Error::CutOff
            | nbk_core::Error::Broken { .. } => Err(e.into()),
            // We may only read it, or it cannot be written. The original comes
            // back and ours goes beside it.
            _ => {
                self.check(id)?;
                let now = self.db.read(|c| waiting::find(c, wait.seq))?;
                match now {
                    Some(now) if now == *wait => self.keep_both(wait),
                    _ => Ok(Sent::Again),
                }
            }
        }
    }

    fn send_move(&self, wait: &Wait) -> Result<Sent> {
        let (Some(id), What::Move { name, .. }) = (&wait.node, &wait.what) else {
            return Ok(Sent::Done);
        };
        let r#move = op::Move {
            r#ref: Target::from(id.clone()),
            to: wait.into.clone().map(Target::from),
            name: name.clone(),
            base: None,
            rename: false,
        };
        let e = match self.request(wait, r#move.into()) {
            Ok(op::Answer::Move(entry)) => {
                return self.sent(wait, |tx, here| hear::tell(tx, here, entry, From::Us));
            }
            Ok(_) => return Err(wrong_answer()),
            Err(e) => e,
        };
        if let nbk_core::Error::Taken { .. } = &e
            && let Some(node) = self.db.read(|c| find(c, id))?
            && let at = match broken!("looks for a name where it is not") {
                true => node.parent.as_ref(),
                false => node.told_parent(),
            }
            // Without a new place, it is the folder where the server has it. Here it can
            // be somewhere else already, because of what comes after this.
            && let Some(folder) = wait.into.as_ref().or(at).cloned()
        {
            let name = name.clone().unwrap_or(node.name);
            return self.name_is_taken(wait, &folder, &name);
        }
        if let Some(into) = &wait.into {
            self.check(into)?;
        }
        self.look_and_refuse(wait, id, e)
    }

    fn send_trash(&self, wait: &Wait) -> Result<Sent> {
        let (Some(id), What::Trash { on, .. }) = (&wait.node, &wait.what) else {
            return Ok(Sent::Done);
        };
        let Some(node) = self.db.read(|c| find(c, id))? else {
            return self.sent(wait, |_, _| Ok(()));
        };
        let Some(told) = &node.told else {
            return Ok(Sent::Done);
        };
        let careless = broken!("throws away what somebody else changed");
        if told.trashed.is_some() {
            return self.sent(wait, |_, _| Ok(()));
        }
        if told.hash != *on && !careless {
            let here = self.here();
            self.note(|tx| clash::spare(tx, &here, id, true))?;
            return Ok(Sent::Again);
        }
        if node.holds && !careless {
            // Somebody may have put something in it a moment ago.
            self.catch_up()?;
            let (now, looks) = self.db.read(|c| {
                let looks = crate::about::again(c)? || nodes::is_looked_at(c, id)?;
                Ok((waiting::find(c, wait.seq)?, looks))
            })?;
            if now.as_ref() != Some(wait) {
                return Ok(Sent::Again);
            }
            if self.waits_for_others(wait, id)? {
                return Ok(Sent::Again);
            }
            if looks && !broken!("throws away what it has not looked at again") {
                // Something in it may be different or closed to us, and we find out in a
                // moment.
                let file = node.name.clone();
                return Err(Error::Busy { file });
            }
        }
        let trash = op::Trash {
            r#ref: Target::from(id.clone()),
            base: told.rev.filter(|_| !careless),
        };
        let e = match self.request(wait, trash.into()) {
            Ok(op::Answer::Trash(_)) => {
                let told = told.clone();
                return self.sent(wait, |tx, here| {
                    let me = crate::about::me(tx)?;
                    let trashed = Some(Trashed {
                        by: nbk_core::Who {
                            user: me.map(|me| nbk_core::UserName {
                                id: me.user.id,
                                name: me.user.name,
                            }),
                            through: None,
                            really: None,
                            name: None,
                        },
                        at: here.now,
                    });
                    hear::tell(tx, here, Entry { trashed, ..told }, From::Us)
                });
            }
            Ok(_) => return Err(wrong_answer()),
            Err(e) => e,
        };
        if let nbk_core::Error::Conflict { .. } = &e {
            self.check(id)?;
            return Ok(Sent::Again);
        }
        self.look_and_refuse(wait, id, e)
    }

    /// Something is in this folder on the server, and we are moving it somewhere else.
    /// Perhaps somebody put it there a moment ago. It has to be out before the folder
    /// goes, or it goes along. So the folder waits its turn once more, and if the move
    /// cannot go out yet, neither can this.
    ///
    /// The same with something that we wrote to, if somebody else did too and ours cannot
    /// go out yet. We never saw theirs, so it stays.
    fn waits_for_others(&self, trash: &Wait, folder: &NodeId) -> Result<bool> {
        if broken!("throws away what is still being moved out") {
            return Ok(false);
        }
        let here = self.here();
        self.note(|tx| {
            let held_up = waiting::held_up(tx)?;
            for id in nodes::told_below(tx, folder)? {
                let Some(node) = find(tx, &id)?.filter(|node| node.id != *folder) else {
                    continue;
                };
                let theirs = node.told.and_then(|told| told.hash);
                for wait in waiting::of_node(tx, &id)? {
                    match (&wait.what, held_up.get(&wait.seq)) {
                        (What::Move { .. }, None) if wait.seq > trash.seq => {
                            waiting::put_last(tx, trash)?;
                        }
                        (What::Move { .. }, Some(why)) if nodes::is_live(tx, &id)? => {
                            let mut trash = trash.clone();
                            trash.stuck = Some(why.clone());
                            waiting::store(tx, &trash)?;
                            older::carries(tx, trash.seq)?;
                            tx.touch(folder);
                        }
                        (What::Write { hash, on, .. }, Some(_))
                            if theirs != *on && theirs.as_ref() != Some(hash) =>
                        {
                            clash::keep_both(tx, &here, &wait)?;
                        }
                        // Its folder is still to be made, and that can come after this.
                        (What::Move { .. }, None) if nodes::is_live(tx, &id)? => {
                            waiting::put_last(tx, trash)?;
                        }
                        _ => continue,
                    }
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    fn send_merge(&self, wait: &Wait) -> Result<Sent> {
        let (Some(id), What::Merge { base, changes, .. }) = (&wait.node, &wait.what) else {
            return Ok(Sent::Done);
        };
        if !self.still_missing(wait, id)? {
            return Ok(Sent::Again);
        }
        let merge = op::Merge {
            r#ref: Target::from(id.clone()),
            base: *base,
            // Which of the later revisions are from here is not kept yet. Then
            // the server takes those of the same person for ours.
            mine: None,
            changes: changes.clone(),
            at: Some(wait.at),
        };
        let attached = self.upload_attached(wait)?;
        match self.request(wait, merge.into()) {
            Ok(op::Answer::Merge(met)) => {
                self.sent(wait, |tx, _| records::sent(tx, id, changes, &met))
            }
            Ok(_) => Err(wrong_answer()),
            // The server started again in between, and has to get the files once
            // more.
            Err(e) if attached && needs_upload(&e) => Ok(Sent::Again),
            Err(e) => self.look_and_refuse(wait, id, e),
        }
    }

    /// Any other operation that waited.
    fn send_other(&self, wait: &Wait) -> Result<Sent> {
        let What::Ask { op, input } = &wait.what else {
            return Ok(Sent::Done);
        };
        let mut op = op::Op::parse(op, input.clone())?;
        if let op::Op::SetChoices(ask) = &mut op {
            // What was chosen elsewhere meanwhile is newer than this. How long
            // ago holds up even if the clock of this device is wrong.
            let waited = self.clock.now().saturating_sub(wait.at);
            let waited = u64::try_from(waited).unwrap_or_default();
            ask.ago = Some(ask.ago.unwrap_or_default().saturating_add(waited));
        }
        let attached = self.upload_attached(wait)?;
        match self.request(wait, op) {
            Err(e) if attached && needs_upload(&e) => Ok(Sent::Again),
            Ok(answer) => {
                let entry = match answer {
                    op::Answer::Link(entry) | op::Answer::Restore(entry) => Some(entry),
                    _ => None,
                };
                self.sent(wait, |tx, here| match entry {
                    Some(entry) if hear::follows(tx, &entry)? => {
                        hear::tell(tx, here, entry, From::Us)
                    }
                    _ => Ok(()),
                })
            }
            Err(e) => match &wait.node {
                Some(id) => self.look_and_refuse(wait, id, e),
                None => self.refuse(wait, e),
            },
        }
    }

    /// The server said no. Looks at the node, because we may have heard too late
    /// that it is gone, and takes the change back if that did not explain it.
    fn look_and_refuse(&self, wait: &Wait, id: &NodeId, e: nbk_core::Error) -> Result<Sent> {
        use nbk_core::Error as Server;
        match e {
            Server::Unavailable { .. }
            | Server::SignedOut
            | Server::CutOff
            | Server::Broken { .. } => {
                return Err(e.into());
            }
            Server::Full { .. } => return self.stuck(wait, e).map(|()| Sent::Done),
            _ => {}
        }
        self.check(id)?;
        let now = self.db.read(|c| waiting::find(c, wait.seq))?;
        match now {
            Some(now) if now == *wait => self.refuse(wait, e),
            _ => Ok(Sent::Again),
        }
    }

    fn give_up(&self, wait: &Wait, e: nbk_core::Error) -> Result<Sent> {
        use nbk_core::Error as Server;
        match e {
            Server::Unavailable { .. }
            | Server::SignedOut
            | Server::CutOff
            | Server::Broken { .. } => Err(e.into()),
            e => self.stuck(wait, e).map(|()| Sent::Done),
        }
    }

    /// It stays here, visible, and people can see why it does not go anywhere.
    fn stuck(&self, wait: &Wait, why: nbk_core::Error) -> Result<()> {
        let here = self.here();
        self.note(|tx| {
            if let Some(mut now) = waiting::find(tx, wait.seq)? {
                if let (What::Make { .. }, Some(node)) = (&now.what, &now.node) {
                    if clash::make_it_where_it_can_be(tx, &here, node)? {
                        // Perhaps we may put it where it is by now.
                        return Ok(());
                    }
                    if find(tx, node)?.is_some_and(|node| node.gone) {
                        return clash::never_got_away(tx, &here, node);
                    }
                }
                now.stuck = Some(why);
                waiting::store(tx, &now)?;
                now.node.iter().for_each(|node| tx.touch(node));
            }
            clash::come_back(tx, &here)
        })
    }

    fn refuse(&self, wait: &Wait, why: nbk_core::Error) -> Result<Sent> {
        let here = self.here();
        self.note(|tx| clash::refuse(tx, &here, wait, why))?;
        Ok(Sent::Done)
    }

    fn set_aside(&self, wait: &Wait) -> Result<Sent> {
        let here = self.here();
        self.note(|tx| clash::set_aside(tx, &here, wait))?;
        Ok(Sent::Done)
    }

    fn keep_both(&self, wait: &Wait) -> Result<Sent> {
        let here = self.here();
        self.note(|tx| clash::keep_both(tx, &here, wait))?;
        Ok(Sent::Done)
    }

    /// Something else has the name. Finds out what it is, which makes ours the
    /// same thing or gives it another name.
    fn name_is_taken(&self, wait: &Wait, folder: &NodeId, name: &str) -> Result<Sent> {
        let listed = match self.list(folder) {
            Ok(listed) => listed,
            Err(e) if crate::work::is_closed(&e) => {
                self.check(folder)?;
                return Ok(Sent::Again);
            }
            Err(e) => return Err(e),
        };
        let key = name_key(name);
        let there = listed
            .into_iter()
            .find(|entry| name_key(&entry.name) == key);
        let here = self.here();
        self.note(|tx| {
            if let Some(there) = there {
                if Some(&there.r#ref.node) == wait.node.as_ref() {
                    // It is ours after all, from a time that we do not remember. Or
                    // another device made it again, perhaps with more in it.
                    let ours = find(tx, &there.r#ref.node)?.is_none_or(|node| !node.before);
                    let from = if ours { From::Us } else { From::Others };
                    return hear::tell(tx, &here, there, from);
                }
                hear::tell(tx, &here, there, From::Others)?;
            }
            clash::make_way(tx, &here, folder, name)?;
            if waiting::find(tx, wait.seq)?.as_ref() == Some(wait) {
                clash::pass_by(tx, &here, wait.seq, folder)?;
            }
            Ok(())
        })?;
        Ok(Sent::Again)
    }

    fn nothing_to_send(&self, wait: &Wait) -> Result<Sent> {
        let here = self.here();
        self.note(|tx| clash::nothing_to_send(tx, &here, wait))?;
        Ok(Sent::Again)
    }

    /// Brings the contents of a change to the server. `false` if they are nowhere any
    /// more.
    fn upload_for(&self, wait: &Wait) -> Result<bool> {
        let Some((hash, bytes)) = wait.contents() else {
            return Ok(true);
        };
        // If somebody wrote to the file they are in, that is only known once the
        // folder was looked at. Until then they count as being there.
        if !self.db.read(|c| nodes::is_near(c, hash))? && !broken!("waits for what is gone") {
            return Ok(false);
        }
        let name = match &wait.node {
            Some(id) => self.db.read(|c| find(c, id))?.map(|node| node.name),
            None => None,
        };
        let name = name.unwrap_or_default();
        let moving = self.moving(&name, Way::Up, bytes, 0);
        let moving = moving.of(wait.node.as_ref(), Some(&wait.request));
        self.upload(&name, hash, bytes, &moving)?;
        Ok(true)
    }

    /// The same for files that records or an action mention and that are here. Says
    /// whether there were any.
    fn upload_attached(&self, wait: &Wait) -> Result<bool> {
        let mut any = false;
        for hash in wait.mentions() {
            if let Some(bytes) = self.held(&hash)? {
                let moving = self.moving("", Way::Up, bytes, 0);
                let moving = moving.of(wait.node.as_ref(), Some(&wait.request));
                self.upload("", &hash, bytes, &moving)?;
                any = true;
            }
        }
        Ok(any)
    }

    pub fn upload(&self, name: &str, hash: &str, bytes: u64, moving: &OnItsWay<'_>) -> Result<()> {
        let server = &*self.server;
        // It can be in somebody's folder, where it may change while we read. The
        // server checks the hash of the whole, and so do we.
        let Some(place) = self.find_contents(hash)? else {
            return Err(Error::Busy { file: name.into() });
        };
        let mut file = std::fs::File::open(&place).map_err(|e| Error::io(&place, &e))?;
        let about = |e: std::io::Error| Error::io(&place, &e);
        let mut part = Vec::new();
        if bytes <= self.settings.part {
            file.read_to_end(&mut part).map_err(about)?;
            if crate::cache::hash_of(&part) != hash {
                return Err(Error::Busy { file: name.into() });
            }
            let blob = send(server, op::Upload { label: None }, part)?;
            if blob.id != hash {
                return Err(Error::Damaged { file: name.into() });
            }
            moving.at(bytes);
            return Ok(());
        }
        let ask_part = |start| op::UploadPart {
            hash: hash.to_owned(),
            bytes,
            start,
            label: None,
        };
        let mut there = match ask(server, ask_part(0), None) {
            Ok(there) => there,
            // An older server. Then a cut means to start over.
            Err(Error::Server(nbk_core::Error::Unsupported { .. })) => {
                let blob = send_from(server, op::Upload { label: None }, Box::new(file))?;
                return match blob.id == hash {
                    true => Ok(()),
                    false => Err(Error::Damaged { file: name.into() }),
                };
            }
            Err(e) => return Err(e),
        };
        while there.blob.is_none() {
            let start = there.have;
            moving.at(start);
            file.seek(SeekFrom::Start(start)).map_err(about)?;
            part.clear();
            let read = (&mut file).take(self.settings.part).read_to_end(&mut part);
            if read.map_err(about)? == 0 {
                return Err(Error::Damaged { file: name.into() });
            }
            there = send(server, ask_part(start), std::mem::take(&mut part))?;
            passed!("a part was sent");
            if there.have <= start && there.blob.is_none() {
                // All of it was there, and it was not what it should have been.
                return Err(Error::Damaged { file: name.into() });
            }
        }
        moving.at(bytes);
        Ok(())
    }
}

/// What came of trying to send a change.
enum Sent {
    /// There is nothing more to do for it now.
    Done,
    /// We learned something. Look at it again.
    Again,
}

/// The server does not have the contents any more that we had sent before.
fn needs_upload(e: &nbk_core::Error) -> bool {
    matches!(e, nbk_core::Error::BadInput { field, .. } if field == "blob")
}

fn wrong_answer() -> Error {
    nbk_core::Error::broken("the server gave the answer to something else").into()
}
