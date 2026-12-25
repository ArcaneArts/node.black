//! Reading objects in this process.

use super::commits::Headed;
use super::{Commit, Error, Id, Repo, Result};
use gix_object::{Kind, TreeRefIter};
use gix_odb::HeaderExt;
use std::path::Path;
use std::sync::Arc;

/// Folders and commits bigger than this are not looked at. The biggest folder
/// in the wild has some 100,000 files, which is about 5 MB.
const FOLDER_LIMIT: u64 = 64 * 1024 * 1024;

/// How many packs one open repository can keep track of. gitoxide settles this
/// when it opens the folder, by default with little room, and every push can add
/// a pack. A free place costs some 60 bytes.
const PACKS: u16 = 4096;

pub(super) fn store(folder: &Path) -> std::io::Result<Arc<gix_odb::Store>> {
    let kind = gix_hash::Kind::Sha1;
    let options = gix_odb::store::init::Options {
        slots: gix_odb::store::init::Slots::Given(PACKS),
        ..Default::default()
    };
    gix_odb::Store::at_opts(folder.to_owned(), kind, &mut std::iter::empty(), options).map(Arc::new)
}

/// One thread's view of the objects.
pub(super) struct Objects(pub gix_odb::HandleArc);

impl Repo {
    /// Whether there is something with this ID.
    pub fn contains(&self, id: Id) -> bool {
        gix_object::Exists::exists(&self.objects().0, &id.0)
    }

    pub(super) fn objects(&self) -> Objects {
        Objects::of(&self.objects)
    }
}

impl Objects {
    pub fn of(store: &Arc<gix_odb::Store>) -> Self {
        Self(store.to_cache_arc())
    }

    /// What kind of object it is and how big, without reading it.
    pub fn header(&self, id: Id) -> Result<(Kind, u64)> {
        let header = self.0.header(id.0).map_err(|e| self.missing(id, e))?;
        Ok((header.kind(), header.size()))
    }

    /// Reads a whole object, unless it is bigger than `limit`.
    pub fn read(&self, id: Id, limit: u64) -> Result<(Kind, Vec<u8>)> {
        let (_, bytes) = self.header(id)?;
        if bytes > limit {
            return Err(Error::TooBig {
                what: id.to_string(),
                bytes,
                limit,
            });
        }
        let mut data = Vec::new();
        let kind = match gix_object::Find::try_find(&self.0, &id.0, &mut data) {
            Ok(Some(found)) => found.kind,
            Ok(None) => return Err(self.missing(id, "it is gone")),
            Err(e) => return Err(Error::damaged(e)),
        };
        Ok((kind, data))
    }

    /// An object of one kind.
    pub fn expect(&self, id: Id, kind: Kind, limit: u64) -> Result<Vec<u8>> {
        match self.read(id, limit)? {
            (found, data) if found == kind => Ok(data),
            (found, _) => Err(Error::bad(
                id.to_string(),
                format!("is a {found}, not a {kind}"),
            )),
        }
    }

    pub fn commit(&self, id: Id) -> Result<Commit> {
        Commit::read(id, &self.expect(id, Kind::Commit, FOLDER_LIMIT)?)
    }

    /// The folder a commit, a tag or a folder stands for.
    pub fn top(&self, id: Id) -> Result<Id> {
        if id == Id::empty_folder() {
            return Ok(id);
        }
        let id = self.peel(id)?;
        match self.header(id)?.0 {
            Kind::Commit => Ok(self.commit(id)?.folder),
            Kind::Tree => Ok(id),
            other => Err(Error::bad(
                id.to_string(),
                format!("is a {other}, not a commit"),
            )),
        }
    }

    /// What a tag points to, however many tags deep. Anything else is itself.
    pub fn peel(&self, mut id: Id) -> Result<Id> {
        for _ in 0..32 {
            if self.header(id)?.0 != Kind::Tag {
                return Ok(id);
            }
            let data = self.expect(id, Kind::Tag, FOLDER_LIMIT)?;
            id = Headed::read(&data).id("object")?;
        }
        Err(Error::damaged(format!(
            "{id} is a tag of a tag without an end"
        )))
    }

    /// Everything directly in a folder, in Git's own order.
    pub fn entries(&self, folder: Id) -> Result<Vec<gix_object::tree::Entry>> {
        if folder == Id::empty_folder() {
            return Ok(Vec::new());
        }
        let data = self.expect(folder, Kind::Tree, FOLDER_LIMIT)?;
        let entries = TreeRefIter::from_bytes(&data, gix_hash::Kind::Sha1);
        let entries = entries.map(|entry| entry.map(Into::into).map_err(Error::damaged));
        entries.collect()
    }

    fn missing(&self, id: Id, why: impl ToString) -> Error {
        if gix_object::Exists::exists(&self.0, &id.0) {
            Error::damaged(why)
        } else {
            Error::not_found(id.to_string())
        }
    }
}
