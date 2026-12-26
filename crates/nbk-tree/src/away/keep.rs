//! Copies of what was replaced or removed over there, so that it can be taken
//! back. There is room for so many bytes of them, and the oldest go first.

use super::{Lane, write};
use crate::Inner;
use crate::drivers::Work;
use crate::place::Place;
use nbk_core::{NodeId, Result, Rev, Time};
use nbk_store::{Held, Keep, Lies, Settled, Version};
use serde::{Deserialize, Serialize};

/// Which copies there are, by node and revision. They go with the connected
/// folder.
const COPIES: &str = "away-copies";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Copy {
    node: NodeId,
    rev: Rev,
    bytes: u64,
    at: Time,
}

impl Copy {
    fn key(&self) -> String {
        format!("{}/{}", self.node, self.rev)
    }
}

/// What became of a version that somebody may want back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Copied {
    /// It is here, or the server keeps it.
    Kept,
    /// It is larger than everything that is kept together.
    TooLarge,
}

impl Inner {
    fn copies(&self, root: &Place) -> Result<Vec<Copy>> {
        let kept = self.storage.kept_by(COPIES, Some(root.id.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?;
        let all = kept.into_iter().map(|kept| super::read(kept.value));
        let mut all: Vec<Copy> = all.collect::<Result<_>>()?;
        all.sort_by_key(|copy| copy.at);
        Ok(all)
    }

    /// How many bytes of copies there are, for whoever looks after the folder.
    pub(super) fn copied(&self, root: &Place) -> Result<u64> {
        Ok(self.copies(root)?.iter().map(|copy| copy.bytes).sum())
    }

    /// Lets go of the oldest copies until there is room for more.
    fn make_room_for(&self, root: &Place, more: u64) -> Result<()> {
        let all = self.copies(root)?;
        let mut total: u64 = all.iter().map(|copy| copy.bytes).sum();
        let most = self.keeps(root);
        for copy in all {
            if total + more <= most {
                break;
            }
            total -= copy.bytes;
            self.let_copy_go(root, &copy.node, copy.rev)?;
            match self
                .storage
                .settle(copy.node.as_str(), copy.rev, Settled::There)
            {
                // Its node was deleted for good, and the copy with it.
                Ok(()) | Err(nbk_store::Error::NotFound { .. }) => {}
                Err(e) => return Err(self.wrong(e)),
            }
        }
        Ok(())
    }

    /// Forgets that a version is a copy. It is over there again, or gone.
    pub(super) fn let_copy_go(&self, root: &Place, node: &NodeId, rev: Rev) -> Result<()> {
        self.keep_away(vec![Keep {
            kind: COPIES.into(),
            key: format!("{node}/{rev}"),
            owner: Some(root.id.to_string()),
            value: None,
        }])
    }

    /// Writes down that the bytes of a version are here now. The tree may name them by their
    /// hash from here on, so what is known over there has to know that first. If it
    /// did not, the file would look as if somebody had changed it.
    pub(super) fn is_brought(&self, node: &NodeId, version: &Version, held: Held) -> Result<()> {
        if let Some(mut known) = self.known_there(node)?
            && let Some(file) = known.file.as_mut().filter(|file| file.is(&version.blob.id))
        {
            file.read = Some(held.blob().id.clone());
            self.write_known(vec![(node.clone(), Some(known))])?;
        }
        let settled = self
            .storage
            .settle(node.as_str(), version.rev, Settled::Here(held));
        settled.map_err(|e| self.wrong(e))
    }

    /// Makes sure that a version can be taken back after it is gone over there.
    pub(super) fn keep_copy(
        &self,
        root: &Place,
        node: &NodeId,
        version: &Version,
        work: &Work,
    ) -> Result<Copied> {
        let bytes = version.blob.bytes;
        if bytes > self.keeps(root) {
            return Ok(Copied::TooLarge);
        }
        self.make_room_for(root, bytes)?;
        if version.lies != Lies::Here {
            let held: Held = self.bring(node, &version.blob, Lane::Held, work)?;
            self.is_brought(node, version, held)?;
        }
        let copy = Copy {
            node: node.clone(),
            rev: version.rev,
            bytes,
            at: (self.clock)(),
        };
        self.keep_away(vec![Keep {
            kind: COPIES.into(),
            key: copy.key(),
            owner: Some(root.id.to_string()),
            value: Some(write(&copy)?),
        }])?;
        Ok(Copied::Kept)
    }
}
