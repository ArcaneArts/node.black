//! Folders and files out of a zip, for the services whose exports are mostly that.

use crate::hand::Contents;
use crate::work::{Did, End, Work, name_or};
use nbk_core::{Error, NodeId};
use nbk_driver::Value;
use nbk_formats::Error as Unreadable;
use std::collections::BTreeMap;
use std::time::Duration;

/// A file in the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// Which archive it is in, if the export came in several.
    pub archive: usize,
    /// Its number in there.
    pub entry: usize,
    /// Its path, without the folder that everything is in.
    pub path: String,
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

/// The largest file that comes out of an archive in memory.
const SMALL: u64 = 32 << 20;
/// The largest one at all.
const LARGEST: u64 = 200 << 30;
/// How many times larger than the whole archive a file may be, so that a small
/// archive cannot fill the disk. Text gets about ten times smaller in a zip.
const TIMES: u64 = 30;
/// How long the reader may work on a large file.
const LONG: Duration = Duration::from_secs(60 * 60);
/// How often to look whether somebody stopped the import meanwhile.
const LOOK: Duration = Duration::from_millis(500);

/// Some files that cannot be read, and what to say about them.
pub(crate) const UNREADABLE: (&str, &str) = (
    "files that cannot be read",
    "They are damaged in the file, have a password, or are far too large.",
);

/// Whether only this file is the trouble, and the rest can go on.
pub(crate) fn only_this(end: &End) -> bool {
    matches!(end, End::File(e) if !matches!(e, Unreadable::NotWorking { .. }))
}

/// One file out of an archive. A small one is in memory, and a large one on the
/// disk without a name.
pub(crate) async fn take_out(work: &Work<'_>, item: &Item) -> Did<Contents> {
    let export = work.export;
    let source = export.nth(item.archive)?;
    let read = export.formats.export_part(source, item.entry, 0, SMALL);
    let first = read.await?.0;
    if (first.len() as u64) < SMALL {
        return Ok(Contents::Bytes(first));
    }
    drop(first);
    let disk = |e: std::io::Error| Error::broken(format!("unpacking a file: {e}"));
    let packed = export.nth_file(item.archive)?;
    let whole = packed.metadata().map_err(disk)?.len();
    let most = whole.saturating_mul(TIMES).clamp(1 << 30, LARGEST);
    let file = tempfile::tempfile_in(work.it.folder()).map_err(disk)?;
    let to = file.try_clone().map_err(disk)?;
    let formats = export.formats.with(nbk_formats::apart::Limits {
        time: LONG,
        ..export.formats.limits()
    });
    let unpack = formats.unpack(packed, item.entry, most, to);
    tokio::pin!(unpack);
    loop {
        tokio::select! {
            done = &mut unpack => {
                done?;
                return Ok(Contents::File(file));
            }
            () = tokio::time::sleep(LOOK) => work.go_on()?,
        }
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
