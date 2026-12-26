//! A request that comes again because its answer got lost.
//!
//! What it did is done, and storage does not do it twice. But most operations
//! look at the tree before they save, and by now they would find their own work
//! in the way: the name is taken, by what they made. So this comes before any of
//! that, and gives the answer once more.

use crate::Inner;
use crate::people::Me;
use nbk_core::*;
use nbk_store::{By, Error as Stored, Saved};

impl Inner {
    /// The answer to a request that was done before, or `None` if it was not, or
    /// if the operation finds that out by itself.
    pub fn done_before(&self, me: &Me, by: &By, op: &Op) -> Result<Option<Answer>> {
        let Some(request) = &by.request else {
            return Ok(None);
        };
        if op.about().does == Does::Looks {
            return Ok(None);
        }
        let Some(saved) = self.saved_before(me, request, op)? else {
            return Ok(None);
        };
        let node: NodeId = crate::stored::id(&saved.node)?;
        // They get no more than what they may see now, even if it is their own
        // work.
        let entry = || {
            let entry = self.entry_now(me, &node)?;
            match entry.level {
                Some(_) => Ok(entry),
                None => Err(Error::NoAccess { needs: Level::Read }),
            }
        };
        Ok(Some(match op {
            Op::Create(_) => Answer::Create(Made {
                entry: entry()?,
                reply: saved.reply,
            }),
            Op::Link(_) => Answer::Link(entry()?),
            Op::Move(_) => Answer::Move(entry()?),
            Op::Customize(_) => Answer::Customize(entry()?),
            Op::Write(_) => Answer::Write(entry()?),
            Op::Restore(_) => Answer::Restore(entry()?),
            Op::Trash(_) => Answer::Trash(Done {}),
            Op::Delete(_) => Answer::Delete(Done {}),
            Op::Call(_) => Answer::Call(Called {
                reply: saved.reply,
                rev: saved.rev,
                change: saved.change,
            }),
            Op::CallAll(_) => Answer::CallAll(crate::several::called_all(saved)),
            Op::SetSettings(_) | Op::SetQuota(_) => {
                let is_admin = entry()?.level >= Some(Level::Admin);
                let mut settings = self.place(&node)?.0.bag.settings(saved.rev);
                if !is_admin {
                    settings.servers.clear();
                    settings.own = Default::default();
                }
                match op {
                    Op::SetQuota(_) => {
                        settings.servers.clear();
                        Answer::SetQuota(settings)
                    }
                    _ => Answer::SetSettings(settings),
                }
            }
            Op::AllowServers(_) => {
                self.needs_top(me)?;
                Answer::AllowServers(self.place(&node)?.0.bag.settings(saved.rev))
            }
            Op::SetDefaults(_) => {
                self.needs_top(me)?;
                Answer::SetDefaults(self.get_choices(me)?)
            }
            Op::Share(_) => Answer::Share(self.access_now(me, &node)?),
            Op::Unshare(_) => Answer::Unshare(self.access_now(me, &node)?),
            Op::Limit(_) => Answer::Limit(self.access_now(me, &node)?),
            _ => return Ok(None),
        }))
    }

    /// What a request saved. The central database knows most of them. One that
    /// was saved inside a node may only be known there, if the program ended right
    /// after it.
    fn saved_before(&self, me: &Me, request: &str, op: &Op) -> Result<Option<Saved>> {
        let ask = |node: &str| match self.storage.answered(node, request) {
            Ok(saved) => Ok(saved),
            // It is gone, perhaps because of this request.
            Err(Stored::NotFound { .. }) => Ok(None),
            Err(e) => Err(self.wrong(e)),
        };
        if let Some(saved) = ask(crate::TOP)? {
            return Ok(Some(saved));
        }
        let node = match op.target() {
            None => return Ok(None),
            Some(Target::Ref(at)) => at.node.clone(),
            Some(path) => match self.find(me, path, true) {
                Ok(found) => found.place.id.clone(),
                // Whatever is wrong with it, the operation will say so.
                Err(_) => return Ok(None),
            },
        };
        ask(node.as_str())
    }
}
