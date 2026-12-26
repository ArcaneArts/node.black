//! Between the words of storage and the words of the core.

use crate::Inner;
use nbk_core::{Error, NodeId, Result, Share};
use nbk_store::Error as Stored;
use std::collections::BTreeMap;

/// An ID from storage.
pub(crate) fn id(text: &str) -> Result<NodeId> {
    let wrong = |_| Error::broken(format!("storage has a node called {text:?}"));
    text.parse().map_err(wrong)
}

pub(crate) fn shares(all: BTreeMap<String, nbk_store::Share>) -> Result<BTreeMap<NodeId, Share>> {
    let one = |(user, share): (String, nbk_store::Share)| {
        let share = Share {
            level: share.level,
            only_here: share.only_here,
            until: share.until,
        };
        Ok((id(&user)?, share))
    };
    all.into_iter().map(one).collect()
}

pub(crate) fn share(share: Share) -> nbk_store::Share {
    nbk_store::Share {
        level: share.level,
        only_here: share.only_here,
        until: share.until,
    }
}

impl Inner {
    /// What a caller is told about an error from storage. Where files are on the
    /// server is only for whoever runs it.
    pub fn wrong(&self, e: Stored) -> Error {
        match e {
            Stored::NotFound { what } => Error::NotFound { what },
            Stored::Stale { what, current } => {
                let current = Some(current);
                Error::Conflict { what, current }
            }
            Stored::Refused { why } => Error::Refused { why },
            // The same as for the contents of a file, so whoever still has it can
            // send it again.
            Stored::NoBlob { .. } => Error::bad_input("blob", "upload it first"),
            Stored::Taken { name } => Error::Taken { name },
            Stored::Source { why } => Error::bad_input("contents", why),
            Stored::Full { .. } => {
                (self.trouble)(&e.to_string());
                let what = "the server".into();
                Error::Full { what }
            }
            // Any of these can be all there is to see of a disk that is not there. SQLite
            // for one says that a database is damaged.
            Stored::Disk { .. }
            | Stored::Missing { .. }
            | Stored::Damaged { .. }
            | Stored::Interrupted
                if self.is_the_disk_gone() =>
            {
                crate::disk::not_answering()
            }
            _ => {
                (self.trouble)(&e.to_string());
                Error::broken("the server cannot use its storage")
            }
        }
    }
}
