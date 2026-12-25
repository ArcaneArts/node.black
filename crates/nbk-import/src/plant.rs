//! Folders and files out of a zip, for the services whose exports are mostly that.

use crate::hand::Contents;
use crate::work::{Did, End, Work, name_or};
use nbk_core::{Error, NodeId};
use nbk_driver::Value;
use nbk_formats::Error as Unreadable;
use std::collections::BTreeMap;
use std::io::Write as _;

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

/// How much of a file is in memory at once.
const PIECE: u64 = 32 << 20;
/// The largest file that comes out of an archive.
const LARGEST: u64 = 20 << 30;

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
    let piece = |from| async move {
        let source = export.nth(item.archive)?;
        let read = export.formats.export_part(source, item.entry, from, PIECE);
        Ok::<_, End>(read.await?.0)
    };
    let first = piece(0).await?;
    if (first.len() as u64) < PIECE {
        return Ok(Contents::Bytes(first));
    }
    let disk = |e: std::io::Error| Error::broken(format!("unpacking a file: {e}"));
    let mut file = tempfile::tempfile_in(work.it.folder()).map_err(disk)?;
    let (mut some, mut from) = (first, 0);
    loop {
        from += some.len() as u64;
        let full = some.len() as u64 == PIECE;
        file = tokio::task::spawn_blocking(move || file.write_all(&some).map(|()| file))
            .await
            .map_err(|e| Error::broken(e.to_string()))?
            .map_err(disk)?;
        if !full {
            return Ok(Contents::File(file));
        }
        if from >= LARGEST {
            return Err(Unreadable::too_much(nbk_formats::Limit::Output).into());
        }
        work.go_on()?;
        some = piece(from).await?;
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
