//! What making a backup needs from the tree: folders that are still, and somebody
//! to tell when it does not work.

use crate::people::Me;
use crate::{Inner, TOP, Tree, stored};
use nbk_core::op::AddBackup;
use nbk_core::{Backups, Error, NoticeKind, Result};
use nbk_driver::json;
use std::sync::Arc;
use std::time::Duration;

/// How long to wait for a folder that somebody is working in.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// Whoever makes the backups of this organization.
pub trait Safekeeping: Send + Sync {
    /// How they are doing. An error is something in words, for whoever runs the
    /// server.
    fn backups(&self) -> std::result::Result<Backups, String>;
    /// Makes one soon. Does not wait for it.
    fn make_one(&self) -> std::result::Result<(), String>;
    /// Makes them at this place as well. Signs in there first, which can take a while.
    fn add(&self, place: AddBackup) -> Result<()>;
    /// Makes no more of them there.
    fn remove(&self, path: &str) -> Result<()>;
}

impl Inner {
    /// Who makes backups, for somebody who may ask.
    pub fn safekeeping(&self, me: &Me) -> Result<&dyn Safekeeping> {
        self.needs_top(me)?;
        let safe = self.safe.get().map(|safe| &**safe);
        safe.ok_or_else(|| Error::unsupported("this server makes no backups"))
    }
}

impl Inner {
    /// The same for whoever decides where a copy of everything goes. A text can talk an
    /// AI into much, and a key can be stolen, so it takes a person.
    pub fn safekeeping_of(&self, me: &Me) -> Result<&dyn Safekeeping> {
        self.needs_top(me)?;
        me.is_really_them()?;
        self.safekeeping(me)
    }
}

impl Tree {
    /// Says who makes backups, for [`GetBackups`](nbk_core::op::GetBackups). Call it
    /// once.
    pub fn is_kept_by(&self, safe: Arc<dyn Safekeeping>) -> Result<()> {
        let again = |_| Error::refused("somebody makes backups already");
        self.0.safe.set(safe).map_err(again)
    }

    /// Calls `read` while nobody writes in the folder of a node: no driver, no
    /// runner and no program that one of them started. They go on after that.
    ///
    /// Waits, so call it from a thread that may.
    pub fn while_still(&self, node: &str, read: &mut dyn FnMut()) -> Result<()> {
        let node = stored::id(node)?;
        let busy = || Error::Unavailable {
            what: "a node that is busy".into(),
        };
        let _turn = self.0.turn_for(&node, PATIENCE).ok_or_else(busy)?;
        let _still = self.0.still(&node)?;
        read();
        Ok(())
    }

    /// Names in the folder of a node, and in every folder below it, that a backup
    /// reads last, as its driver says. Nothing if there is no such node or driver.
    pub fn copied_last(&self, node: &str) -> Vec<String> {
        let entry = self.0.storage.entry(node).ok();
        let known = entry.and_then(|entry| self.0.drivers.get(&entry.kind).ok());
        known
            .map(|known| known.kind.copy_last.clone())
            .unwrap_or_default()
    }

    /// Tells everybody who runs the organization that something needs them. Said
    /// again before they have seen it, it is still one notice.
    pub fn tell_admins(&self, text: &str) -> Result<()> {
        let tree = &self.0;
        let top = stored::id(TOP)?;
        let (place, _) = tree.place(&top)?;
        let mut tells = Vec::new();
        for admin in tree.admins(&place, (tree.clock)()) {
            let values = json!({ "text": text });
            tells.push(tree.core_tells(NoticeKind::Stuck, &admin, "{text}", values)?);
        }
        tree.tell_now(&top, &tree.nobody(), tells)
    }
}
