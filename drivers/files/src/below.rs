//! What stands below a file without being stored.

use crate::{Files, open};
use nbk_driver::*;
use nbk_formats::archive::Entry;
use nbk_formats::kind::{Group, Kind};
use std::collections::BTreeMap;

const TEXT: &str = "text.md";
const ABOUT: &str = "about.json";
const INSIDE: &str = "inside";
/// The largest file that is taken apart because somebody looks.
const LARGEST: u64 = 128 << 20;

impl Files {
    pub(crate) async fn below(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        if cx.node.kind != "file" {
            return if at.is_empty() {
                Ok(Vec::new())
            } else {
                Err(Error::not_found(at))
            };
        }
        if at.is_empty() {
            let Some((file, _)) = open(cx, LARGEST).await? else {
                return Ok(Vec::new());
            };
            let kind = self.reader.kind(&file, &cx.node.name).await?;
            let mut out = vec![thing(ABOUT, What::File, None)];
            if kind.group == Group::Archive {
                out.push(thing(INSIDE, What::Folder, None));
            }
            if has_text(&kind) {
                out.push(thing(TEXT, What::File, None));
            }
            out.retain(|one| after.is_none_or(|after| one.path.as_str() > after));
            out.truncate(limit);
            return Ok(out);
        }
        let folder = inside(at).ok_or_else(|| Error::not_found(at))?;
        let (_, entries) = self.entries(cx).await?;
        let found = children(&entries, folder);
        if found.is_empty() && !folder.is_empty() {
            return Err(Error::not_found(at));
        }
        let all = found.into_values();
        let all = all.filter(|one| after.is_none_or(|after| one.path.as_str() > after));
        Ok(all.take(limit).collect())
    }

    pub(crate) async fn read_below(&self, cx: &Cx, at: &str) -> Result<Body> {
        if cx.node.kind != "file" {
            return Err(Error::not_found(at));
        }
        let name = &cx.node.name;
        match at {
            TEXT => {
                let (file, all) = open(cx, LARGEST).await?.unwrap_or_default();
                if file.is_empty() {
                    return Ok(Body::empty());
                }
                whole(all)?;
                Ok(Body::of(self.reader.markdown(file, name).await?))
            }
            ABOUT => {
                let (file, all) = open(cx, LARGEST).await?.unwrap_or_default();
                let kind = self.reader.kind(&file, name).await?;
                let about = json!({ "kind": kind, "bytes": all.then_some(file.len()) });
                Ok(Body::of(about.to_string()))
            }
            _ => {
                let path = inside(at).filter(|p| !p.is_empty());
                let path = path.ok_or_else(|| Error::not_found(at))?;
                let (file, entries) = self.entries(cx).await?;
                // The last one with a name is the one that unpacking leaves.
                let found = entries.iter().rev().find(|e| !e.folder && e.path == path);
                let found = found.ok_or_else(|| Error::not_found(at))?;
                if found.locked {
                    return Err(Error::unsupported("a file with a password"));
                }
                Ok(Body::of(self.reader.archive_one(file, found.index).await?))
            }
        }
    }

    async fn entries(&self, cx: &Cx) -> Result<(Vec<u8>, Vec<Entry>)> {
        let (file, all) = open(cx, LARGEST).await?.unwrap_or_default();
        whole(all)?;
        // A Word file is a zip as well, and nobody wants to look at its parts.
        if self.reader.kind(&file, &cx.node.name).await?.group != Group::Archive {
            return Err(Error::not_found(INSIDE));
        }
        let entries = self.reader.archive(file.clone()).await?.entries;
        Ok((file, entries))
    }
}

fn whole(all: bool) -> Result<()> {
    let why = "is too large to be taken apart here. Download it";
    all.then_some(())
        .ok_or_else(|| Error::bad_input("file", why))
}

/// Whether there may be text in it. Only a try shows whether there is.
fn has_text(kind: &Kind) -> bool {
    !matches!(
        kind.group,
        Group::Picture | Group::Sound | Group::Video | Group::Font | Group::Rtf | Group::Other
    )
}

/// The part of a path that is inside the archive.
fn inside(at: &str) -> Option<&str> {
    let rest = at.strip_prefix(INSIDE)?;
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix('/')
    }
}

fn thing(path: &str, what: What, bytes: Option<u64>) -> Thing {
    Thing {
        path: path.into(),
        what,
        bytes,
        changed: None,
        facts: Fields::new(),
    }
}

/// What is directly in a folder of an archive. Many archives do not list their
/// folders, so those come from the paths of the files.
fn children(entries: &[Entry], folder: &str) -> BTreeMap<String, Thing> {
    let mut out = BTreeMap::new();
    for entry in entries {
        let rest = match folder.is_empty() {
            true => Some(entry.path.as_str()),
            false => entry
                .path
                .strip_prefix(folder)
                .and_then(|r| r.strip_prefix('/')),
        };
        let Some(rest) = rest.filter(|r| !r.is_empty()) else {
            continue;
        };
        let (name, deeper) = rest
            .split_once('/')
            .map_or((rest, false), |(name, _)| (name, true));
        let path = match folder.is_empty() {
            true => format!("{INSIDE}/{name}"),
            false => format!("{INSIDE}/{folder}/{name}"),
        };
        let one = match deeper || entry.folder {
            true => thing(&path, What::Folder, None),
            false => thing(&path, What::File, Some(entry.bytes)),
        };
        // A name that is a folder somewhere is a folder.
        match out.get(&path) {
            Some(Thing {
                what: What::Folder, ..
            }) => {}
            _ => drop(out.insert(path, one)),
        }
    }
    out
}
