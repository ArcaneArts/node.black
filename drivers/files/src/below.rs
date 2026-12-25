//! What stands below a file without being stored.

use crate::{Files, kept, letters, packs::name_in, room::Held};
use nbk_driver::*;
use nbk_formats::archive::Entry;
use nbk_formats::kind::{Group, Kind};
use std::collections::BTreeMap;
use tokio::sync::OwnedSemaphorePermit;

const TEXT: &str = "text.md";
const ABOUT: &str = "about.json";
const INSIDE: &str = "inside";
const SMALL: &str = "small.jpg";
const PARTS: &str = "parts";
const MAILS: &str = "mails";
const LETTER: &str = "letter.json";
const PEOPLE: &str = "people.json";
/// How wide the page of a letter is laid out. Most are made for this.
const WIDTH: u32 = 600;
/// How many rows of a table are given at a time.
const ROWS: usize = 100;
/// The longest side of a small copy, enough for a large tile on a sharp screen.
const SIDE: u32 = 640;
/// The largest file that is taken apart because somebody looks.
const LARGEST: u64 = 128 << 20;

/// How many files in files are opened on the way to one.
const DEEP: usize = 4;

/// The end of a path: a file, and what is asked of it.
struct Way<'a> {
    file: Held,
    name: String,
    /// What is left of the path. Empty for the file itself.
    rest: &'a str,
    /// Kept until the answer is ready.
    _unpacked: Option<OwnedSemaphorePermit>,
}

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
        if at == INSIDE
            && let Some(one) = self.only_one(cx).await?
        {
            let more = after.is_none_or(|after| one.path.as_str() > after) && limit > 0;
            return Ok(Vec::from_iter(more.then_some(one)));
        }
        let way = self.way(cx, at).await?;
        let mut before = at[..at.len() - way.rest.len()].to_owned();
        if !before.is_empty() && !before.ends_with('/') {
            before.push('/');
        }
        let inner = |path: &str| path.strip_prefix(before.as_str()).map(str::to_owned);
        let found = if way.rest.is_empty() {
            self.forms(&way.file.bytes, &way.name).await?
        } else if way.rest == PARTS {
            self.expect(&way, Group::Mail).await?;
            letters::parts(&self.reader.mail(way.file.bytes).await?)
        } else if way.rest == MAILS {
            self.expect(&way, Group::Mailbox).await?;
            // A mailbox can be long, so it is read from where the last page ended.
            let last = after.and_then(inner);
            let last = last
                .as_deref()
                .and_then(letters::letter_at)
                .map(|(at, _)| at);
            let (from, over) = last.map_or((0, 0), |at| (at, 1));
            let page = self
                .reader
                .mailbox(way.file.bytes, from, limit.saturating_add(over));
            let found = letters::letters(&page.await?.messages);
            let found = found.into_iter().skip(over).map(|one| Thing {
                path: format!("{before}{}", one.path),
                ..one
            });
            return Ok(found.collect());
        } else {
            let folder = inside(way.rest).ok_or_else(|| Error::not_found(at))?;
            let found = children(&self.entries(&way.file, &way.name).await?, folder);
            if found.is_empty() && !folder.is_empty() {
                return Err(Error::not_found(at));
            }
            found.into_values().collect()
        };
        let found = found.into_iter().map(|one| Thing {
            path: format!("{before}{}", one.path),
            ..one
        });
        let found = found.filter(|one| after.is_none_or(|after| one.path.as_str() > after));
        Ok(found.take(limit).collect())
    }

    /// The other forms a file has.
    async fn forms(&self, file: &[u8], name: &str) -> Result<Vec<Thing>> {
        if file.is_empty() {
            return Ok(Vec::new());
        }
        let kind = self.reader.kind(file, name).await?;
        let mut out = vec![thing(ABOUT, What::File, None)];
        if kind.group == Group::Archive {
            out.push(thing(INSIDE, What::Folder, None));
        }
        // A picture that does not even say how large it is has no small copy.
        let start = &file[..file.len().min(1 << 20)];
        let real = kind.group != Group::Picture || self.reader.photo(start.to_vec()).await.is_ok();
        if has_small(&kind) && real {
            out.push(thing(SMALL, What::File, None));
        }
        if kind.group == Group::Mail {
            out.push(thing(PARTS, What::Folder, None));
        }
        if kind.group == Group::Mailbox {
            out.push(thing(MAILS, What::Folder, None));
        }
        if has_text(&kind) {
            out.push(thing(TEXT, What::File, None));
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    pub(crate) async fn read_below(&self, cx: &Cx, at: &str) -> Result<Body> {
        if cx.node.kind != "file" || at.is_empty() {
            return Err(Error::not_found(at));
        }
        let mut way = self.way(cx, at).await?;
        let (file, all) = (std::mem::take(&mut way.file.bytes), way.file.all);
        let name = &way.name;
        if let Some((sheet, from)) = rows(way.rest) {
            let kind = self.reader.kind(&file, name).await?;
            if file.is_empty() || !is_table(&kind) {
                return Err(Error::not_found(at));
            }
            whole(all)?;
            let grid = self.reader.grid(file, sheet, from, ROWS).await?;
            return Ok(Body::of(json!(grid).to_string()));
        }
        match way.rest {
            // A file in an archive, as it is.
            "" => Ok(Body::of(file)),
            TEXT => {
                if file.is_empty() {
                    return Ok(Body::empty());
                }
                whole(all)?;
                Ok(Body::of(self.reader.markdown(file, name).await?))
            }
            ABOUT => {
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
            LETTER | PEOPLE => {
                let group = self.reader.kind(&file, name).await?.group;
                whole(all)?;
                let answer = match (way.rest, group) {
                    (LETTER, Group::Mail) => {
                        let (mail, page) = self.reader.letter(file, WIDTH).await?;
                        letters::letter(&mail, page.as_ref())
                    }
                    (PEOPLE, Group::Contacts) => json!(self.reader.people(file).await?),
                    _ => return Err(Error::not_found(at)),
                };
                Ok(Body::of(answer.to_string()))
            }
            SMALL => {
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
            _ => Err(Error::not_found(at)),
        }
    }

    /// Follows a path from the node's own file into archives, as far as it leads
    /// to files.
    async fn way<'a>(&self, cx: &Cx, at: &'a str) -> Result<Way<'a>> {
        // First this and then the room for the file. The other way round, two of
        // these could wait for each other.
        let deeper = inside(at).is_some_and(|path| !path.is_empty())
            || letters::part_at(at).is_some()
            || letters::letter_at(at).is_some();
        let _unpacked = match deeper {
            true => Some(self.room.unpack().await?),
            false => None,
        };
        let mut way = Way {
            file: self.room.read(cx, LARGEST).await?,
            name: cx.node.name.clone(),
            rest: at,
            _unpacked,
        };
        for _ in 0..DEEP {
            if let Some((index, name, rest)) = letters::part_at(way.rest) {
                self.expect(&way, Group::Mail).await?;
                let file = std::mem::take(&mut way.file.bytes);
                way.file = Held::unpacked(self.reader.mail_part(file, index).await?);
                (way.name, way.rest) = (name.to_owned(), rest);
                continue;
            }
            if let Some((start, rest)) = letters::letter_at(way.rest) {
                self.expect(&way, Group::Mailbox).await?;
                let file = std::mem::take(&mut way.file.bytes);
                way.file = Held::unpacked(self.reader.mailbox_one(file, start).await?);
                (way.name, way.rest) = (format!("{start}.eml"), rest);
                continue;
            }
            let Some(path) = inside(way.rest).filter(|path| !path.is_empty()) else {
                break;
            };
            let entries = self.entries(&way.file, &way.name).await?;
            let Some((entry, rest)) = leads_to(&entries, path) else {
                break;
            };
            if entry.locked {
                return Err(Error::unsupported("a file with a password"));
            }
            let file = std::mem::take(&mut way.file.bytes);
            way.file = Held::unpacked(self.reader.archive_one(file, entry.index).await?);
            way.name = entry.path.rsplit('/').next().unwrap_or_default().to_owned();
            way.rest = rest;
        }
        Ok(way)
    }

    /// An error if a file is of another kind, or too large.
    async fn expect(&self, way: &Way<'_>, group: Group) -> Result<()> {
        whole(way.file.all || way.file.bytes.is_empty())?;
        match self.reader.kind(&way.file.bytes, &way.name).await?.group == group {
            true => Ok(()),
            false => Err(Error::not_found(way.rest)),
        }
    }

    async fn entries(&self, file: &Held, name: &str) -> Result<Vec<Entry>> {
        whole(file.all || file.bytes.is_empty())?;
        // A Word file is a zip as well, and nobody wants to look at its parts.
        if self.reader.kind(&file.bytes, name).await?.group != Group::Archive {
            return Err(Error::not_found(INSIDE));
        }
        let mut entries = self.reader.archive(file.bytes.clone()).await?.entries;
        // One file that was packed by itself does not always say its name.
        if file.bytes.starts_with(b"\x1f\x8b")
            && let [one] = entries.as_mut_slice()
            && one.path == "contents"
        {
            one.path = name_in(name).to_owned();
        }
        Ok(entries)
    }

    /// A file in another one, or what is packed in it if it is a `.gz`.
    pub(crate) async fn within(&self, cx: &Cx, at: &str) -> Result<Vec<u8>> {
        let mut way = self.way(cx, at).await?;
        if !way.rest.is_empty() {
            return Err(Error::not_found(at));
        }
        whole(way.file.all)?;
        let file = std::mem::take(&mut way.file.bytes);
        if !file.starts_with(b"\x1f\x8b") {
            return Ok(file);
        }
        match self.reader.archive(file.clone()).await?.entries.as_slice() {
            [one] if one.path == "contents" => Ok(self.reader.archive_one(file, 0).await?),
            _ => Ok(file),
        }
    }
}

/// The file in an archive that a path leads to, and what is left of the path.
fn leads_to<'a, 'b>(entries: &'a [Entry], path: &'b str) -> Option<(&'a Entry, &'b str)> {
    // The last one with a name is the one that unpacking leaves.
    let files = || entries.iter().rev().filter(|e| !e.folder);
    let whole = files().find(|e| e.path == path).map(|e| (e, ""));
    whole.or_else(|| {
        files().find_map(|e| {
            let rest = path.strip_prefix(e.path.as_str())?.strip_prefix('/')?;
            (!rest.is_empty()).then_some((e, rest))
        })
    })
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
        Group::Picture | Group::Sound | Group::Video | Group::Font | Group::Other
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
