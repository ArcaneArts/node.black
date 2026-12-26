//! What happens in the background: looking into a file, and making what is in it.

use crate::archives::{Archive, Archives};
use crate::hand::{Contents, Hand};
use crate::jobs::Job;
use crate::plant::{self, Item};
use crate::{Inner, google, notion, slack, trello};
use nbk_core::{Caller, Crumb, Entry, Error, ImportPart, ImportState, NodeId, Part, Ref, Rev};
use nbk_driver::Value;
use nbk_formats::export::Service;
use nbk_formats::export::google::is_one;
use nbk_formats::{Apart, Error as Unreadable, Source};
use std::fs::File;
use std::sync::Arc;

/// Why something ended before its end.
#[derive(Debug)]
pub(crate) enum End {
    /// Somebody stopped it.
    Asked,
    /// Something was refused, or does not work.
    Core(Error),
    /// The file cannot be read.
    File(Unreadable),
}

impl From<Error> for End {
    fn from(e: Error) -> Self {
        Self::Core(e)
    }
}
impl From<Unreadable> for End {
    fn from(e: Unreadable) -> Self {
        Self::File(e)
    }
}

pub(crate) type Did<T> = std::result::Result<T, End>;

/// Why it ended, for whoever started it.
fn words(end: &End) -> String {
    let said = match end {
        End::Asked => return String::new(),
        End::File(Unreadable::NotThat { .. }) => {
            return "This is not a file from a service we know: Google, Notion, Slack or Trello."
                .into();
        }
        End::File(e) => e.to_string(),
        End::Core(Error::NoAccess { .. }) => "you may not add things there any more".into(),
        End::Core(Error::CutOff | Error::SignedOut) => "you were signed out".into(),
        End::Core(e) => e.to_string(),
    };
    let mut letters = said.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
}

/// An open export. Each reader gets it from the start.
pub(crate) struct Export {
    /// The file it came in, and at which revision.
    file: Ref,
    pub rev: Rev,
    /// More than one if it was packed in parts, each with the way to it in the
    /// file.
    files: Vec<(File, String)>,
    pub formats: Apart,
}

impl Export {
    pub fn again(&self) -> Did<Source> {
        self.nth(0)
    }
    /// How many archives there are.
    pub fn count(&self) -> usize {
        self.files.len()
    }
    pub fn nth(&self, n: usize) -> Did<Source> {
        let file = self.files.get(n);
        let (file, _) = file.ok_or_else(|| Error::broken("there is no such archive"))?;
        let file = file.try_clone().map_err(Unreadable::not_working)?;
        Ok(Source::File(file))
    }
    /// Where a file in one of the archives can be read by anybody who can open the
    /// whole.
    pub fn place(&self, item: &Item) -> Did<Ref> {
        let archive = self.files.get(item.archive);
        let (_, way) = archive.ok_or_else(|| Error::broken("there is no such archive"))?;
        Ok(Ref {
            node: self.file.node.clone(),
            part: Some(Part::Path(format!("{way}inside/{}", item.whole))),
        })
    }
}

/// What the makers of each service work with.
pub(crate) struct Work<'a> {
    pub it: &'a Inner,
    pub hand: &'a Hand,
    pub id: &'a str,
    /// The file, copied. For one that is read where it is, there is nothing in it.
    pub export: &'a Export,
}

impl Work<'_> {
    pub fn job(&self) -> Did<Job> {
        let job = self.it.jobs.get(self.id);
        Ok(job.ok_or_else(|| Error::not_found(format!("import {}", self.id)))?)
    }

    /// Ends here if somebody asked for that. Between two steps, never in one.
    pub fn go_on(&self) -> Did<()> {
        match self.it.jobs.is_to_stop(self.id) {
            true => Err(End::Asked),
            false => Ok(()),
        }
    }

    /// Writes down how far a part is, and in the same step what did not come
    /// along since the last time. `at` is what the maker needs to go on.
    pub fn done(&self, part: &str, done: u64, at: Value, lost: &[(&str, u64)]) -> Did<()> {
        self.it.jobs.progress(self.id, |job| {
            if let Some(part) = job.import.parts.iter_mut().find(|p| p.id == part) {
                part.done = done.min(part.total);
            }
            job.at.insert(part.to_owned(), at);
            for (what, count) in lost.iter().filter(|(_, count)| *count > 0) {
                *job.lost.entry((*what).to_owned()).or_default() += count;
            }
            job.settle();
        })?;
        Ok(())
    }

    /// Remembers something for going on.
    pub fn mark(&self, name: &str, value: Value) -> Did<()> {
        self.it.jobs.progress(self.id, |job| {
            job.at.insert(name.to_owned(), value);
        })?;
        Ok(())
    }

    /// Writes down what a part became.
    pub fn became(&self, part: &str, node: &NodeId) -> Did<()> {
        self.it.jobs.progress(self.id, |job| {
            if let Some(part) = job.import.parts.iter_mut().find(|p| p.id == part) {
                part.made = Some(node.clone().into());
            }
        })?;
        Ok(())
    }

    /// What time it is here.
    pub fn now(&self) -> i64 {
        self.it.now()
    }
}

/// A part as it is before anything was made.
pub(crate) fn part(id: &str, name: &str, kind: &str, total: u64) -> ImportPart {
    ImportPart {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: kind.to_owned(),
        closed: false,
        on: true,
        holds: vec![],
        done: 0,
        total,
        made: None,
    }
}

/// A name as a node can have it, or another one.
pub(crate) fn name_or(name: &str, otherwise: &str) -> String {
    let safe = nbk_formats::safe_name(&name.replace('/', "-"));
    let safe = safe.filter(|name| nbk_core::check_name(name).is_ok());
    safe.unwrap_or_else(|| otherwise.to_owned())
}

/// A text in pieces of at most this many characters, cut at the end of a line if
/// there is one.
pub(crate) fn pieces(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim_end();
    while let Some((cut, _)) = rest.char_indices().nth(most) {
        let line = rest[..cut].rfind('\n').filter(|at| *at > cut / 2);
        let (piece, more) = rest.split_at(line.unwrap_or(cut));
        out.push(piece.trim_end().to_owned());
        rest = more.trim_start_matches('\n');
    }
    out.push(rest.to_owned());
    out.retain(|piece| !piece.trim().is_empty());
    out
}

/// The first step, which is where somebody without access finds out.
pub(crate) async fn begin(it: &Inner, hand: &Hand, id: &str) -> nbk_core::Result<()> {
    let job = it.jobs.get(id);
    let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
    if !job.import.made.is_empty() {
        return Ok(());
    }
    let to = job.import.to.as_ref();
    let to = to.ok_or_else(|| Error::bad_input("to", "is required"))?;
    let top: Entry = match job.import.service.as_str() {
        trello::NAME => trello::begin(hand, &to.node, &job).await?,
        _ => {
            let node = hand.node(&["top"])?;
            let name = &job.import.name;
            let input = Value::Null;
            hand.make(node, &to.node, name, "folder", input).await?
        }
    };
    let made = |job: &mut Job| {
        job.import.name = top.name.clone();
        job.import.made.push(Crumb {
            r#ref: top.r#ref.clone(),
            name: top.name.clone(),
        });
    };
    it.jobs.change(id, made)
}

impl Inner {
    /// Copies the file to a place where any part of it can be read. It has no
    /// name there, and is gone once nobody has it open.
    async fn copy(&self, hand: &Hand, file: Ref, rev: Rev) -> Did<Export> {
        let whole = self.save(hand, &Contents::There(file.clone(), rev)).await?;
        Ok(Export {
            file,
            rev,
            files: vec![(whole, String::new())],
            formats: self.formats.clone(),
        })
    }

    async fn save(&self, hand: &Hand, contents: &Contents) -> Did<File> {
        let mut bytes = hand.open(contents).await?;
        let folder = self.folder.clone();
        let copied = tokio::task::spawn_blocking(move || {
            let mut file = tempfile::tempfile_in(folder)?;
            std::io::copy(&mut bytes, &mut file)?;
            Ok::<_, std::io::Error>(file)
        });
        let copied = copied.await.map_err(|e| Error::broken(e.to_string()))?;
        Ok(copied.map_err(|e| Error::broken(format!("copying the file: {e}")))?)
    }

    /// The archives of an import, if it is one that can be read where it is. Those
    /// of Google are far too large for a copy.
    async fn archives<'a>(&'a self, hand: &'a Hand, job: &Job) -> Did<Option<Archives<'a>>> {
        let first = Archive {
            file: job.import.file.r#ref.clone(),
            rev: job.rev,
            bytes: job.bytes,
        };
        let others = job.with.iter().map(|with| Archive {
            file: with.file.r#ref.clone(),
            rev: with.rev,
            bytes: with.bytes,
        });
        let out = Archives {
            hand,
            formats: &self.formats,
            all: std::iter::once(first).chain(others).collect(),
        };
        if job.import.service == google::NAME {
            return Ok(Some(out));
        }
        // Whatever is wrong with it is said by whoever reads it as something else.
        match out.list(0).await {
            Ok(listing) if is_one(&listing) => Ok(Some(out)),
            Ok(_) | Err(End::File(_)) => Ok(None),
            Err(end) => Err(end),
        }
    }

    /// Looks into a Takeout, with everything beside it that belongs to it.
    async fn look_at_google(&self, id: &str, hand: &Hand, job: &Job) -> Did<Option<Found>> {
        if self.archives(hand, job).await?.is_none() {
            return Ok(None);
        }
        let with = google::beside(hand, &job.import.file).await?;
        self.jobs.change(id, |job| {
            job.import.with = with.iter().map(|with| with.file.clone()).collect();
            job.import.service = google::NAME.into();
            job.with = with;
        })?;
        let job = self.jobs.get(id);
        let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
        let all = std::iter::once(&job.import.file).chain(&job.import.with);
        let names: Vec<String> = all.map(|file| file.name.clone()).collect();
        match self.archives(hand, &job).await? {
            Some(archives) => Ok(Some(google::look(&archives, &names).await?)),
            None => Ok(None),
        }
    }

    /// Notion packs an export twice: a zip with zips in it.
    async fn unpack(&self, hand: &Hand, export: Export) -> Did<Export> {
        let packed = notion::packed(&export).await?;
        if packed.is_empty() {
            return Ok(export);
        }
        let mut files = Vec::new();
        for item in &packed {
            let contents = plant::take_out(&export, item).await?;
            let file = self.save(hand, &contents).await?;
            files.push((file, format!("inside/{}/", item.whole)));
        }
        Ok(Export { files, ..export })
    }

    /// Finds out what is in a file.
    pub(crate) async fn look_into(self: Arc<Self>, id: &str, caller: Caller) {
        let looked = async {
            let _turn = self.turns.acquire().await;
            let job = self.jobs.get(id);
            let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
            let hand = Hand::new(self.core.clone(), caller, id);
            if let Some(found) = self.look_at_google(id, &hand, &job).await? {
                return Ok(found);
            }
            let file = job.import.file.r#ref.clone();
            let export = self.copy(&hand, file, job.rev).await?;
            let service = export.formats.export_service(export.again()?).await?;
            match service {
                Service::Slack => slack::look(&export, &job.import.file.name).await,
                Service::Trello => trello::look(&export).await,
                Service::Notion => notion::look(&self.unpack(&hand, export).await?).await,
                Service::Google => Err(Error::broken("a Takeout is read where it is").into()),
            }
        };
        let looked: Did<Found> = looked.await;
        // If this cannot be written down, it stays as it is, and asking again
        // looks again.
        let _ = match looked {
            Ok(found) => self.jobs.change(id, |job| {
                job.import.service = found.service.to_owned();
                job.import.name = found.name;
                job.import.holds = found.holds;
                job.import.parts = found.parts;
                job.import.left = found.left;
                job.import.state = ImportState::Ready;
                job.settle();
            }),
            Err(end) => self.jobs.stop(id, ImportState::Failed, Some(words(&end))),
        };
    }

    /// Makes everything that is not there yet.
    pub(crate) async fn bring(self: Arc<Self>, id: &str, hand: Hand) {
        let brought = async {
            let _turn = self.turns.acquire().await;
            let job = self.jobs.get(id);
            let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
            let file = job.import.file.r#ref.clone();
            if job.import.service == google::NAME {
                let archives = self.archives(&hand, &job).await?;
                let archives = archives.ok_or_else(|| Error::broken("it is no Takeout"))?;
                let nothing = Export {
                    file,
                    rev: job.rev,
                    files: vec![],
                    formats: self.formats.clone(),
                };
                let work = Work {
                    it: &self,
                    hand: &hand,
                    id,
                    export: &nothing,
                };
                return google::bring(&work, &archives).await;
            }
            let export = self.copy(&hand, file, job.rev).await?;
            let export = match job.import.service.as_str() {
                notion::NAME => self.unpack(&hand, export).await?,
                _ => export,
            };
            let work = Work {
                it: &self,
                hand: &hand,
                id,
                export: &export,
            };
            match job.import.service.as_str() {
                trello::NAME => trello::bring(&work).await,
                notion::NAME => notion::bring(&work).await,
                _ => slack::bring(&work).await,
            }
        };
        let brought: Did<()> = brought.await;
        let _ = match brought {
            Ok(()) => self.jobs.change(id, |job| {
                job.import.state = ImportState::Done;
                job.import.why = None;
                job.import.ended = Some(self.now());
            }),
            Err(end) => {
                let why = Some(words(&end)).filter(|why| !why.is_empty());
                self.jobs.stop(id, ImportState::Stopped, why)
            }
        };
    }
}

/// What looking into a file found.
pub(crate) struct Found {
    pub service: &'static str,
    pub name: String,
    pub holds: Vec<nbk_core::ImportCount>,
    pub parts: Vec<ImportPart>,
    pub left: Vec<nbk_core::ImportLeft>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_in_pieces() {
        assert_eq!(pieces("short", 10), ["short"]);
        assert_eq!(pieces("", 10), Vec::<String>::new());
        assert_eq!(pieces("one line\nand more", 12), ["one line", "and more"]);
        assert_eq!(pieces("äöüäöü", 4), ["äöüä", "öü"]);
        let long = "word ".repeat(10_000);
        let all = pieces(&long, 20_000);
        assert!(all.iter().all(|piece| piece.chars().count() <= 20_000));
        assert_eq!(all.concat().replace(' ', ""), "word".repeat(10_000));
    }

    #[test]
    fn names_for_nodes() {
        assert_eq!(name_or("a/b", "x"), "a-b");
        for nothing in ["", "..", " "] {
            assert_eq!(name_or(nothing, "x"), "x");
        }
    }

    #[test]
    fn why_it_ended_in_words() {
        let full = End::Core(Error::Full {
            what: "launch".into(),
        });
        assert_eq!(words(&full), "There is no room left in launch.");
        assert_eq!(words(&End::Asked), "");
    }
}
