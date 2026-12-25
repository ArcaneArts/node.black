//! What stands below a file without being stored.

use crate::{Files, kept, room::Held};
use nbk_driver::*;
use nbk_formats::archive::Entry;
use nbk_formats::kind::{Group, Kind};
use std::collections::BTreeMap;

const TEXT: &str = "text.md";
const ABOUT: &str = "about.json";
const INSIDE: &str = "inside";
const SMALL: &str = "small.jpg";
/// How many rows of a table are given at a time.
const ROWS: usize = 100;
/// The longest side of a small copy, enough for a large tile on a sharp screen.
const SIDE: u32 = 640;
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
            let held = self.room.read(cx, LARGEST).await?;
            let file = &held.bytes;
            if file.is_empty() {
                return Ok(Vec::new());
            }
            let kind = self.reader.kind(file, &cx.node.name).await?;
            let mut out = vec![thing(ABOUT, What::File, None)];
            if kind.group == Group::Archive {
                out.push(thing(INSIDE, What::Folder, None));
            }
            // A picture that does not even say how large it is has no small copy.
            let start = &file[..file.len().min(1 << 20)];
            let real =
                kind.group != Group::Picture || self.reader.photo(start.to_vec()).await.is_ok();
            if has_small(&kind) && real {
                out.push(thing(SMALL, What::File, None));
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
        if let Some((sheet, from)) = rows(at) {
            let mut held = self.room.read(cx, LARGEST).await?;
            let (file, all) = (std::mem::take(&mut held.bytes), held.all);
            let kind = self.reader.kind(&file, name).await?;
            if file.is_empty() || !is_table(&kind) {
                return Err(Error::not_found(at));
            }
            whole(all)?;
            let grid = self.reader.grid(file, sheet, from, ROWS).await?;
            return Ok(Body::of(json!(grid).to_string()));
        }
        match at {
            TEXT => {
                let mut held = self.room.read(cx, LARGEST).await?;
                let (file, all) = (std::mem::take(&mut held.bytes), held.all);
                if file.is_empty() {
                    return Ok(Body::empty());
                }
                whole(all)?;
                Ok(Body::of(self.reader.markdown(file, name).await?))
            }
            ABOUT => {
                let mut held = self.room.read(cx, LARGEST).await?;
                let (file, all) = (std::mem::take(&mut held.bytes), held.all);
                let kind = self.reader.kind(&file, name).await?;
                let mut about = json!({ "kind": kind, "bytes": all.then_some(file.len()) });
                // What cannot be read is left out. The rest is still true.
                let more = match kind.group {
                    Group::Picture => self.reader.photo(file).await.map(|p| ("picture", json!(p))),
                    Group::Sound | Group::Video => {
                        self.reader.media(file).await.map(|m| ("media", json!(m)))
                    }
                    _ => Ok(("", Value::Null)),
                };
                if let Ok((name @ ("picture" | "media"), more)) = more {
                    about[name] = more;
                }
                Ok(Body::of(about.to_string()))
            }
            SMALL => {
                let mut held = self.room.read(cx, LARGEST).await?;
                let (file, all) = (std::mem::take(&mut held.bytes), held.all);
                if file.is_empty() {
                    return Err(Error::not_found(at));
                }
                whole(all)?;
                let of = kept::of(&file);
                if let Some(small) = self.kept.get(&of) {
                    return Ok(Body::of(small));
                }
                let small = self.reader.small(file, SIDE).await?.bytes;
                self.kept.put(of, &small);
                Ok(Body::of(small))
            }
            _ => {
                let path = inside(at).filter(|p| !p.is_empty());
                let path = path.ok_or_else(|| Error::not_found(at))?;
                let (mut held, entries) = self.entries(cx).await?;
                let file = std::mem::take(&mut held.bytes);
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

    async fn entries(&self, cx: &Cx) -> Result<(Held, Vec<Entry>)> {
        let held = self.room.read(cx, LARGEST).await?;
        whole(held.all || held.bytes.is_empty())?;
        // A Word file is a zip as well, and nobody wants to look at its parts.
        if self.reader.kind(&held.bytes, &cx.node.name).await?.group != Group::Archive {
            return Err(Error::not_found(INSIDE));
        }
        let entries = self.reader.archive(held.bytes.clone()).await?.entries;
        Ok((held, entries))
    }
}

fn whole(all: bool) -> Result<()> {
    let why = "is too large to be taken apart here. Download it";
    all.then_some(())
        .ok_or_else(|| Error::bad_input("file", why))
}

/// Whether it is a picture that we can make smaller. A song with a cover and
/// some documents have one as well, and only a try shows that.
fn has_small(kind: &Kind) -> bool {
    let known = ["bmp", "gif", "jpeg", "png", "tiff", "webp", "x-icon"];
    let picture = kind.media.strip_prefix("image/");
    picture.is_some_and(|p| known.contains(&p)) || kind.media.starts_with("application/vnd.apple.")
}

/// Whether there may be text in it. Only a try shows whether there is.
fn has_text(kind: &Kind) -> bool {
    !matches!(
        kind.group,
        Group::Picture | Group::Sound | Group::Video | Group::Font | Group::Rtf | Group::Other
    )
}

/// Whether it has rows and columns.
fn is_table(kind: &Kind) -> bool {
    kind.group == Group::Table
        || (kind.group == Group::Office && kind.media.contains("spreadsheet"))
}

/// `table/2/300`: the third sheet, from its row 300. Both count from 0.
fn rows(at: &str) -> Option<(usize, usize)> {
    let (sheet, from) = at.strip_prefix("table/")?.split_once('/')?;
    Some((sheet.parse().ok()?, from.parse().ok()?))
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
