//! What may go straight from one device to another, for whoever hands out the
//! permits. See `nbk-near`.
//!
//! None of these finds out who is calling. They take a [`Caller`] that was let in
//! before, and look at what that one may do now.

use crate::{Inner, Tree};
use nbk_core::{Caller, Error, NodeId, Result};
use nbk_driver::{Blob, SyncWay, Value};
use nbk_store::Lies;

impl Inner {
    /// What is in a file, for somebody who may read it at this moment.
    fn contents_for(&self, caller: &Caller, node: &NodeId) -> Result<Option<Blob>> {
        let me = match self.me(caller) {
            Ok(me) => me,
            Err(Error::SignedOut | Error::CutOff) => return Ok(None),
            Err(e) => return Err(e),
        };
        let (place, entry) = match self.place(node) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        // Also not for those who could put it back. Whoever keeps it in step has let
        // go of it.
        if place.in_trash().is_some() || !me.sees(&place) || place.holds_nodes {
            return Ok(None);
        }
        // Something on another server is only known by a mark, or could be another
        // one there by now. And what is no file has no contents of its own.
        let known = self.drivers.get(&entry.kind)?;
        if entry.lies != Lies::Here || known.kind.sync != SyncWay::File {
            return Ok(None);
        }
        let blob = entry.hash.zip(entry.bytes);
        Ok(blob.map(|(id, bytes)| Blob { id, bytes }))
    }
}

impl Tree {
    /// The contents that a caller would get right now if they opened this file.
    /// Nothing if they may not, are signed out, or it is in the trash, and nothing
    /// for whatever is not kept here as it is.
    pub async fn contents_for(&self, caller: &Caller, node: &NodeId) -> Result<Option<Blob>> {
        let (caller, node) = (caller.clone(), node.clone());
        self.wait(move |tree, _| tree.contents_for(&caller, &node))
            .await
    }

    /// Checks that a caller is signed in with an account, and not only here with a
    /// link.
    pub async fn is_somebody(&self, caller: &Caller) -> Result<()> {
        let caller = caller.clone();
        self.wait(move |tree, _| tree.me(&caller).map(drop)).await
    }

    /// What an Admin chose for everybody under this name, as with `set_defaults`.
    pub async fn chosen_for_all(&self, name: &'static str) -> Result<Option<Value>> {
        self.wait(move |tree, _| Ok(tree.top()?.bag.defaults.get(name).cloned()))
            .await
    }
}
