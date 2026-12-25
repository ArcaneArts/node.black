//! Folders, and files that no other driver knows better.
//!
//! A file is only its bytes. What else it can be stands below it, and is worked
//! out when somebody looks:
//!
//! | Below a file | Is |
//! | --- | --- |
//! | `text.md` | Its text as Markdown, for an AI or for reading along |
//! | `about.json` | What it is, by its contents, and what a picture or a song says about itself |
//! | `small.jpg` | A small copy of a picture, the cover of a song, or the picture some documents bring |
//! | `preview.jpg` | A copy of a picture that every browser can show, as large as it or nearly |
//! | `plays.mp4`, `plays.m4a` | A copy of a film or a song that every browser plays. `plays.json` has it made, and says how far it is. |
//! | `inside/…` | The files in an archive |
//! | `parts/…` | The files that came with a letter |
//! | `mails/…` | The letters in a mailbox, each like a `.eml` |
//!
//! A file in an archive, a letter or a mailbox has the same things below it.
//!
//! A file with settings, such as JSON or YAML, has an action that changes one value
//! and nothing else in it, see `settings.rs`.
//!
//! `log.json` and `log/…` are for reading and searching a log of any length, see
//! `log.rs`. `table/0/100` is a hundred rows of the first sheet of a table, from row 100
//! on, as JSON. `letter.json` is a letter with its page made safe, and
//! `people.json` everybody in a file with contacts. They are for a screen and are
//! not listed.

mod below;
mod kept;
mod letters;
mod log;
mod reader;
mod room;
mod settings;
mod spots;

use kept::Kept;
use nbk_driver::*;
use nbk_formats::film::Films;
use nbk_formats::kind::{self, Group};
use nbk_formats::{Apart, Error as Unread};
use reader::Reader;
use room::{Held, Room};
use spots::Spots;

/// Adds the `folder` and `file` kinds.
#[derive(Debug, Clone, Default)]
pub struct Files {
    reader: Reader,
    room: Room,
    kept: Kept,
    spots: Spots,
    films: Option<Films>,
}

/// How much of a plain text search gets to see. Nobody looks for a word in the
/// middle of a long log by typing it there.
const SEEN: u64 = 1 << 20;
/// The largest file that is taken apart to get at its text.
const LARGEST: u64 = 64 << 20;

impl Files {
    /// Takes files apart in a process of their own. Without this it happens
    /// right here, which is only for phones and tests.
    pub fn apart(mut self, apart: Apart) -> Self {
        self.reader = Reader::Apart(apart);
        self
    }

    /// Makes copies of films that a browser does not play, if a program for that is
    /// installed. Without this there are none.
    pub fn films(mut self, films: Films) -> Self {
        self.films = Some(films);
        self
    }
}

#[async_trait]
impl Driver for Files {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "files".into(),
            version: "0.2.0".into(),
            contract: CONTRACT,
            kinds: vec![
                Kind {
                    holds_nodes: true,
                    ..Kind::file("folder", "Folder")
                },
                Kind {
                    actions: vec![settings::action()],
                    activity: settings::activity(),
                    ..Kind::file("file", "File")
                },
            ],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        self.change_settings(cx, call).await
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let mut piece = Piece {
            title: cx.node.name.clone(),
            ..Piece::default()
        };
        // The beginning is enough for a plain text, however long the file is.
        let mut held = self.room.read(cx, SEEN).await?;
        if held.bytes.is_empty() {
            return Ok(vec![piece]);
        }
        let mut kind = self.reader.kind(&held.bytes, &cx.node.name).await?;
        if !held.all && !is_plain(&kind) {
            // Give the room back first, or two of these could wait for each other.
            drop(held);
            held = self.room.read(cx, LARGEST).await?;
            kind = self.reader.kind(&held.bytes, &cx.node.name).await?;
        }
        let Held {
            bytes: start, all, ..
        } = &mut held;
        let (start, all) = (std::mem::take(start), *all);
        let word = serde_json::to_value(kind.group).unwrap_or_default();
        piece.facts.insert("type".into(), word);
        if is_plain(&kind) {
            let end = start.len().min(SEEN as usize);
            piece.text = nbk_formats::text::decode(&start[..end]).text;
            return Ok(vec![piece]);
        }
        // What a picture or a song says about itself.
        if all && kind.group == Group::Picture {
            let said = self.reader.photo(start).await.unwrap_or_default();
            piece.when = said.taken.as_deref().and_then(moment);
            piece.text = said.camera.unwrap_or_default();
            return Ok(vec![piece]);
        }
        if all && matches!(kind.group, Group::Sound | Group::Video) {
            let said = self.reader.media(start).await.unwrap_or_default();
            piece.when = said.taken.as_deref().and_then(moment);
            let words = [said.title, said.artist, said.album, said.genre];
            piece.text = words.into_iter().flatten().collect::<Vec<_>>().join("\n");
            return Ok(vec![piece]);
        }
        if !all {
            // Too large to take apart. It can still be found by its name.
            return Ok(vec![piece]);
        }
        let found = self.reader.found(start, &cx.node.name).await;
        drop(held);
        match found {
            Ok(found) => {
                // The title inside is worth finding, and people know a file by
                // its name.
                let begins: String = found.text.chars().take(400).collect();
                let title = found.title;
                let title = title.filter(|t| *t != piece.title && !begins.contains(t.as_str()));
                piece.text = title
                    .into_iter()
                    .chain([found.text])
                    .collect::<Vec<_>>()
                    .join("\n");
                piece.when = found.when;
                if !found.links.is_empty() {
                    piece.facts.insert("has".into(), json!(["link"]));
                    piece.facts.insert("links".into(), found.links.into());
                }
            }
            // Later it may work.
            Err(e @ Unread::NotWorking { .. }) => return Err(e.into()),
            // A damaged or locked file has nothing to say. That is no reason to
            // stop looking at the others.
            Err(_) => {}
        }
        Ok(vec![piece])
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        for _ in 0..AGAIN {
            match self.below(cx, at, after, limit).await {
                Err(Error::Conflict { .. }) => {}
                done => return done,
            }
        }
        self.below(cx, at, after, limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        self.read_from(cx, at, 0).await
    }

    async fn read_from(&self, cx: &Cx, at: &str, from: u64) -> Result<Body> {
        // Whoever reads on from the middle has the beginning of the one before.
        for _ in (0..AGAIN).take_while(|_| from == 0) {
            match self.read_below(cx, at, from).await {
                Err(Error::Conflict { .. }) => {}
                done => return done,
            }
        }
        self.read_below(cx, at, from).await
    }
}

/// How often it begins again if somebody saves the file while it is being read. They
/// asked for the file as it is, and that is the new one.
const AGAIN: usize = 4;

/// `2026-12-24T12:30:00`, with a `Z` if it is in UTC. A camera only knows its own
/// clock, so without one it may be some hours off.
pub(crate) fn moment(text: &str) -> Option<Time> {
    let at: jiff::civil::DateTime = text.trim_end_matches('Z').parse().ok()?;
    let at = jiff::tz::TimeZone::UTC.to_timestamp(at).ok()?;
    Some(at.as_millisecond())
}

/// Text that is only text, where the beginning can be read by itself.
fn is_plain(kind: &kind::Kind) -> bool {
    matches!(
        kind.group,
        Group::Text | Group::Markdown | Group::Code | Group::Data | Group::Log | Group::Diff
    )
}
