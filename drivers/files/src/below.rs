//! What stands below a file without being stored.

use crate::{Files, letters, moment, room::Held, spots::Spot};
use nbk_driver::*;
use nbk_formats::archive::{Entry, Listing};
use nbk_formats::film::State;
use nbk_formats::kind::{Group, Kind};
use std::collections::BTreeMap;
use std::io::SeekFrom;
use std::sync::Arc;
use tokio::io::AsyncSeekExt;
use tokio::sync::OwnedSemaphorePermit;

const TEXT: &str = "text.md";
const ABOUT: &str = "about.json";
const INSIDE: &str = "inside";
const SMALL: &str = "small.jpg";
const PREVIEW: &str = "preview.jpg";
const PLAYS: &str = "plays.json";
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
/// The same for one that takes the place of the picture. A large screen has as
/// many.
const LARGE: u32 = 3200;
/// The largest file that is taken apart because somebody looks.
pub(crate) const LARGEST: u64 = 128 << 20;

/// How many files in files are opened on the way to one.
const DEEP: usize = 4;

/// The end of a path: a file, and what is asked of it.
pub(crate) struct Way<'a> {
    pub spot: Spot,
    pub name: String,
    /// What is left of the path. Empty for the file itself.
    pub rest: &'a str,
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
        let way = self.way(cx, at).await?;
        let mut before = at[..at.len() - way.rest.len()].to_owned();
        if !before.is_empty() && !before.ends_with('/') {
            before.push('/');
        }
        let inner = |path: &str| path.strip_prefix(before.as_str()).map(str::to_owned);
        let found = if way.rest.is_empty() {
            self.forms(cx, &way).await?
        } else if way.rest == PARTS {
            let file = self.expect(cx, &way, Group::Mail).await?;
            letters::parts(&self.reader.mail(file.bytes.clone()).await?)
        } else if way.rest == MAILS {
            let file = self.expect(cx, &way, Group::Mailbox).await?;
            // A mailbox can be long, so it is read from where the last page ended.
            let last = after.and_then(inner);
            let last = last
                .as_deref()
                .and_then(letters::letter_at)
                .map(|(at, _)| at);
            let (from, over) = last.map_or((0, 0), |at| (at, 1));
            let most = limit.saturating_add(over);
            let page = self.reader.mailbox(file.bytes.clone(), from, most);
            let found = letters::letters(&page.await?.messages);
            let found = found.into_iter().skip(over).map(|one| Thing {
                path: format!("{before}{}", one.path),
                ..one
            });
            return Ok(found.collect());
        } else {
            let folder = inside(way.rest).ok_or_else(|| Error::not_found(at))?;
            let listing = self.listing(cx, &way).await?;
            let mut found = children(&listing.entries, folder);
            if found.is_empty() && !folder.is_empty() {
                return Err(Error::not_found(at));
            }
            if listing.one
                && let Some(one) = found.values_mut().next()
            {
                // Only known once somebody went through it.
                let inner = self.one_in(cx, &way.spot).await?;
                one.bytes = inner.and_then(|inner| inner.long());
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
    async fn forms(&self, cx: &Cx, way: &Way<'_>) -> Result<Vec<Thing>> {
        // A picture that does not even say how large it is has no small copy.
        let start = self.part(cx, &way.spot, 0, 1 << 20).await?;
        if start.is_empty() {
            return Ok(Vec::new());
        }
        let kind = self.kind(cx, &way.spot, &way.name).await?;
        let mut out = vec![thing(ABOUT, What::File, None)];
        if kind.group == Group::Archive {
            out.push(thing(INSIDE, What::Folder, None));
        }
        // What a camera has to show can come later than this.
        let enough = kind.media != "image/x-raw";
        let real =
            kind.group != Group::Picture || !enough || self.reader.photo(start).await.is_ok();
        if has_small(&kind) && real {
            out.push(thing(SMALL, What::File, None));
            if kind.group == Group::Picture {
                out.push(thing(PREVIEW, What::File, None));
            }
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

    pub(crate) async fn read_below(&self, cx: &Cx, at: &str, from: u64) -> Result<Body> {
        if cx.node.kind != "file" || at.is_empty() {
            return Err(Error::not_found(at));
        }
        let made = match self.about_log(cx, at).await? {
            Some(answer) => answer.to_string().into_bytes(),
            None => {
                let way = self.way(cx, at).await?;
                if way.rest.is_empty() {
                    // A file in an archive, as it is.
                    return self.stream(cx, &way.spot, from).await;
                }
                if matches!(way.rest, "plays.mp4" | "plays.m4a") {
                    return self.played(&way, from).await;
                }
                self.made(cx, at, &way).await?
            }
        };
        let mut body = Body::of(made);
        body.skip(from).await?;
        Ok(body)
    }

    /// What a file can be as well, made from it.
    async fn made(&self, cx: &Cx, at: &str, way: &Way<'_>) -> Result<Vec<u8>> {
        let missing = || Error::not_found(at);
        let sheet = rows(way.rest);
        let known = [TEXT, ABOUT, LETTER, PEOPLE, SMALL, PREVIEW, PLAYS];
        if sheet.is_none() && !known.contains(&way.rest) {
            return Err(missing());
        }
        // Neither the picture nor what it is has to be read for a copy that is
        // here already.
        let side = match way.rest {
            SMALL => SIDE,
            PREVIEW => LARGE,
            _ => 0,
        };
        let copy = format!("{} {side}", way.spot.id());
        if side > 0
            && let Some(copy) = self.kept.get(&copy)
        {
            return Ok(copy);
        }
        let name = &way.name;
        // Looked at before all of it is read, or a film would be.
        let kind = self.kind(cx, &way.spot, name).await?;
        let fits = match way.rest {
            LETTER => kind.group == Group::Mail,
            PEOPLE => kind.group == Group::Contacts,
            TEXT | ABOUT | SMALL => true,
            PREVIEW => kind.group == Group::Picture,
            PLAYS => matches!(kind.group, Group::Sound | Group::Video),
            _ => is_table(&kind),
        };
        let long = way.spot.long();
        if !fits || (long == Some(0) && way.rest != TEXT && way.rest != ABOUT) {
            return Err(missing());
        }
        if way.rest == ABOUT && !matches!(kind.group, Group::Picture | Group::Sound | Group::Video)
        {
            return self.about(cx, way, &kind).await;
        }
        if way.rest == PLAYS {
            return self.plays(cx, way, kind.group == Group::Sound).await;
        }
        let held = self.held(cx, &way.spot, LARGEST).await?;
        if way.rest != ABOUT {
            whole(held.all)?;
        }
        let file = held.bytes.clone();
        if let Some((sheet, from)) = sheet {
            let grid = self.reader.grid(file, sheet, from, ROWS).await?;
            return Ok(json!(grid).to_string().into_bytes());
        }
        match way.rest {
            TEXT if file.is_empty() => Ok(Vec::new()),
            TEXT => Ok(self.reader.markdown(file, name).await?.into_bytes()),
            ABOUT => {
                let mut about = json!({ "kind": kind, "bytes": long });
                // What cannot be read is left out. The rest is still true.
                let more = match kind.group {
                    Group::Picture => self.reader.photo(file).await.map(|p| ("picture", json!(p))),
                    _ => self.reader.media(file).await.map(|m| ("media", json!(m))),
                };
                if let Ok((name, more)) = more {
                    about[name] = more;
                }
                if kind.group != Group::Picture
                    && let Some(films) = &self.films
                {
                    about["copies"] = films.work().await.into();
                }
                Ok(about.to_string().into_bytes())
            }
            LETTER => {
                let (mail, page) = self.reader.letter(file, WIDTH).await?;
                Ok(letters::letter(&mail, page.as_ref())
                    .to_string()
                    .into_bytes())
            }
            PEOPLE => Ok(json!(self.reader.people(file).await?)
                .to_string()
                .into_bytes()),
            _ => {
                let made = match way.rest {
                    PREVIEW => self.reader.preview(file, side).await?,
                    _ => self.reader.small(file, side).await?,
                };
                self.kept.put(copy, &made.bytes);
                Ok(made.bytes)
            }
        }
    }

    /// Has a copy made that plays everywhere, if nobody did, and says how far it
    /// is.
    async fn plays(&self, cx: &Cx, way: &Way<'_>, sound: bool) -> Result<Vec<u8>> {
        let films = match &self.films {
            Some(films) if films.work().await => films,
            _ => {
                return Err(Error::unsupported(
                    "a copy that plays, without ffmpeg on the server",
                ));
            }
        };
        let id = way.spot.id();
        if films.state(id).is_none() {
            // How long it is only says how much is done.
            let start = self.held(cx, &way.spot, LARGEST).await?;
            let seconds = match start.all {
                true => self.reader.media(start.bytes.clone()).await.ok(),
                false => None,
            };
            drop(start);
            let film = self.stream(cx, &way.spot, 0).await?;
            let seconds = seconds.and_then(|media| media.seconds);
            films.make(id, film.from, seconds, sound).await?;
        }
        let said = match films.state(id) {
            Some(State::Ready) => json!({ "state": "ready" }),
            Some(State::Failed(why)) => json!({ "state": "failed", "why": why }),
            Some(State::Making(done)) => json!({ "state": "making", "done": done }),
            None => json!({ "state": "making", "done": null }),
        };
        Ok(said.to_string().into_bytes())
    }

    /// A copy that was made, from a byte on.
    async fn played(&self, way: &Way<'_>, from: u64) -> Result<Body> {
        let missing = || Error::not_found("a copy that plays");
        let films = self.films.as_ref().ok_or_else(missing)?;
        let file = films.file(way.spot.id()).ok_or_else(missing)?;
        let wrong = |e: std::io::Error| Error::broken(format!("reading a copy: {e}"));
        let mut file = tokio::fs::File::open(file).await.map_err(wrong)?;
        let long = file.metadata().await.map_err(wrong)?.len();
        file.seek(SeekFrom::Start(from.min(long)))
            .await
            .map_err(wrong)?;
        Ok(Body {
            bytes: Some(long),
            from: Box::new(file),
        })
    }

    /// `about.json` of something that does not say anything about itself. An
    /// archive says how much is in it.
    async fn about(&self, cx: &Cx, way: &Way<'_>, kind: &Kind) -> Result<Vec<u8>> {
        let mut about = json!({ "kind": kind, "bytes": way.spot.long() });
        if kind.group == Group::Archive
            && let Ok(listing) = self.listing(cx, way).await
        {
            let files = listing.entries.iter().filter(|one| !one.folder).count();
            about["archive"] = json!({ "files": files, "cut": listing.cut });
        }
        Ok(about.to_string().into_bytes())
    }

    /// Follows a path from the node's own file into archives, as far as it leads
    /// to files.
    pub(crate) async fn way<'a>(&self, cx: &Cx, at: &'a str) -> Result<Way<'a>> {
        let mut way = Way {
            spot: self.contents(cx).await?,
            name: cx.node.name.clone(),
            rest: at,
            _unpacked: None,
        };
        for _ in 0..DEEP {
            let part = letters::part_at(way.rest);
            let letter = letters::letter_at(way.rest);
            if part.is_some() || letter.is_some() {
                // First this and then the room for the file. The other way round,
                // two of these could wait for each other.
                if way._unpacked.is_none() {
                    way._unpacked = Some(self.room.unpack().await?);
                }
            }
            if let Some((index, name, rest)) = part {
                let file = self.expect(cx, &way, Group::Mail).await?;
                let part = self.reader.mail_part(file.bytes.clone(), index).await?;
                way.spot = way.spot.holding(&format!("part {index}"), part);
                (way.name, way.rest) = (name.to_owned(), rest);
                continue;
            }
            if let Some((start, rest)) = letter {
                let file = self.expect(cx, &way, Group::Mailbox).await?;
                let letter = self.reader.mailbox_one(file.bytes.clone(), start).await?;
                way.spot = way.spot.holding(&format!("letter {start}"), letter);
                (way.name, way.rest) = (format!("{start}.eml"), rest);
                continue;
            }
            let Some(path) = inside(way.rest).filter(|path| !path.is_empty()) else {
                break;
            };
            let listing = self.listing(cx, &way).await?;
            let Some((entry, rest)) = leads_to(&listing.entries, path) else {
                break;
            };
            let name = entry.path.rsplit('/').next().unwrap_or_default().to_owned();
            way.spot = self.enter(cx, &way.spot, &listing, entry).await?;
            (way.name, way.rest) = (name, rest);
        }
        Ok(way)
    }

    /// All of a file, or an error if it is of another kind, or too large.
    async fn expect(&self, cx: &Cx, way: &Way<'_>, group: Group) -> Result<Held> {
        if self.kind(cx, &way.spot, &way.name).await?.group != group {
            return Err(Error::not_found(way.rest));
        }
        let held = self.held(cx, &way.spot, LARGEST).await?;
        whole(held.all)?;
        Ok(held)
    }

    /// What is in an archive.
    async fn listing(&self, cx: &Cx, way: &Way<'_>) -> Result<Arc<Listing>> {
        // A Word file is a zip as well, and nobody wants to look at its parts.
        let missing = || Error::not_found(INSIDE);
        if self.kind(cx, &way.spot, &way.name).await?.group != Group::Archive {
            return Err(missing());
        }
        let listing = self.list_in(cx, &way.spot).await?.ok_or_else(missing)?;
        if !listing.one {
            return Ok(listing);
        }
        // One file that was packed by itself does not always say its name.
        let mut named = Listing::clone(&listing);
        for one in &mut named.entries {
            one.path = name_in(&way.name).to_owned();
        }
        Ok(Arc::new(named))
    }
}

/// The name of what is in a `.gz`.
fn name_in(name: &str) -> &str {
    let bare = name
        .len()
        .checked_sub(3)
        .map(|at| name.split_at_checked(at));
    match bare.flatten() {
        Some((bare, ending)) if ending.eq_ignore_ascii_case(".gz") && !bare.is_empty() => bare,
        _ => "contents",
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

pub(crate) fn whole(all: bool) -> Result<()> {
    let why = "is too large to be taken apart here. Download it";
    all.then_some(())
        .ok_or_else(|| Error::bad_input("file", why))
}

/// Whether it is a picture that we can make smaller. A song with a cover and
/// some documents have one as well, and only a try shows that.
fn has_small(kind: &Kind) -> bool {
    let known = [
        "bmp",
        "gif",
        "heic",
        "jpeg",
        "png",
        "qoi",
        "tiff",
        "vnd.adobe.photoshop",
        "vnd.ms-dds",
        "webp",
        "x-icon",
        "x-portable-anymap",
        "x-raw",
        "x-tga",
    ];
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
            false => Thing {
                changed: entry.modified.as_deref().and_then(moment),
                ..thing(&path, What::File, Some(entry.bytes))
            },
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
