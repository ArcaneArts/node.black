//! What making a backup needs from the tree: folders that are still, and somebody
//! to tell when it does not work.

use crate::{TOP, Tree, stored};
use nbk_core::{Error, NoticeKind, Result};
use nbk_driver::json;
use std::time::Duration;

/// How long to wait for a folder that somebody is working in.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

impl Tree {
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
