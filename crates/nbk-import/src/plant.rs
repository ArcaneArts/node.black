//! Folders and files out of a zip, for the services whose exports are mostly that.

use crate::hand::Contents;
use crate::work::{Did, End, Export, Work, name_or};
use nbk_core::{Error, NodeId};
use nbk_driver::Value;
use nbk_formats::Error as Unreadable;
use nbk_formats::archive::{Entry, Kept};
use std::collections::BTreeMap;

/// A file in the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// Which archive it is in, if the export came in several.
    pub archive: usize,
    /// Its number in there.
    pub entry: usize,
    /// Its path, without the folder that everything is in.
    pub path: String,
    /// Its path with that folder.
    pub whole: String,
    /// How large it says it is.
    pub bytes: u64,
    /// Where it is in its archive.
    pub kept: Option<Kept>,
    /// When it was changed last, as far as the archive says.
    pub dated: Option<i64>,
}

impl From<(usize, Entry)> for Item {
    /// Something in the archive with this number.
    fn from((archive, entry): (usize, Entry)) -> Self {
        Self {
            dated: entry.changed(),
            archive,
            entry: entry.index,
            whole: entry.path.clone(),
            path: entry.path,
            bytes: entry.bytes,
            kept: entry.kept,
        }
    }
}

impl Item {
    /// The folder it is in, and its name.
    pub fn split(&self) -> (&str, &str) {
        self.path.rsplit_once('/').unwrap_or(("", &self.path))
    }
    /// The first folder on the way to it, or its own name.
    pub fn first(&self) -> &str {
        self.path.split('/').next().unwrap_or_default()
    }
}

/// Files from this size on are not taken into memory.
const LARGE: u64 = 16 << 20;
/// The largest file that comes out of an archive.
const LARGEST: u64 = 20 << 30;

/// Some files that cannot be read, and what to say about them.
pub(crate) const UNREADABLE: (&str, &str) = (
    "files that cannot be read",
    "They are damaged in the file, have a password, or are far too large.",
);

/// Whether only this file is the trouble, and the rest can go on.
pub(crate) fn only_this(end: &End) -> bool {
    match end {
        End::File(e) => !matches!(e, Unreadable::NotWorking { .. }),
        // A large one, which turned out to be damaged while it was read.
        End::Core(Error::BadInput { .. } | Error::Unsupported { .. }) => true,
        _ => false,
    }
}

/// One file out of an archive.
pub(crate) async fn take_out(export: &Export, item: &Item) -> Did<Contents> {
    let too_much = || Unreadable::too_much(nbk_formats::Limit::Output);
    if item.bytes > LARGEST {
        return Err(too_much().into());
    }
    if item.bytes >= LARGE {
        // Whoever reads it hears at the end if it was not that.
        return Ok(Contents::There(export.place(item)?, export.rev));
    }
    let source = export.nth(item.archive)?;
    let read = export.formats.export_part(source, item.entry, 0, LARGE);
    let bytes = read.await?.0;
    match bytes.len() as u64 == item.bytes {
        true => Ok(bytes.into()),
        false => Err(Unreadable::damaged("a file in it is not as long as it says").into()),
    }
}

/// The folders that were made so far, by their path in the export.
pub(crate) struct Folders<'a> {
    work: &'a Work<'a>,
    made: BTreeMap<String, NodeId>,
    /// What to call one, by its path.
    name: Box<dyn Fn(&str) -> String + Send + Sync + 'a>,
}

impl<'a> Folders<'a> {
    pub fn new(
        work: &'a Work<'a>,
        top: NodeId,
        name: impl Fn(&str) -> String + Send + Sync + 'a,
    ) -> Self {
        Self {
            work,
            made: BTreeMap::from([(String::new(), top)]),
            name: Box::new(name),
        }
    }

    /// A folder, with all the ones it is in.
    pub async fn at(&mut self, path: &str) -> Did<NodeId> {
        if let Some(made) = self.made.get(path) {
            return Ok(made.clone());
        }
        let ends = path.match_indices('/').map(|(at, _)| at);
        let ends: Vec<usize> = ends.chain([path.len()]).collect();
        let mut above = self.made[""].clone();
        for end in ends {
            let here = &path[..end];
            if let Some(made) = self.made.get(here) {
                above = made.clone();
                continue;
            }
            let node = self.work.hand.node(&["folder", here])?;
            let name = name_or(&(self.name)(here), "folder");
            let hand = self.work.hand;
            hand.make(node.clone(), &above, &name, "folder", Value::Null)
                .await?;
            self.made.insert(here.to_owned(), node.clone());
            above = node;
        }
        Ok(above)
    }
}
