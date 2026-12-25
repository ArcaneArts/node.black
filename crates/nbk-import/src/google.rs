//! Google Takeout: a folder for each service. Files stay files in their folders,
//! calendars become calendars, and the notes of Keep notes. Contacts and mail stay
//! the files they are, which open here.
//!
//! Google names the folders in the language of the account, so what one is comes
//! from what is in it, and never from its name.

use crate::hand::Contents;
use crate::jobs::count;
use crate::plant::{Folders, Item, UNREADABLE, only_this, take_out};
use crate::work::{Did, Export, Found, Work, name_or, part};
use nbk_core::{Error, ImportLeft};
use nbk_driver::{Value, json};
use nbk_formats::export::google::{Note, ROOT};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NAME: &str = "Google";
/// How many notes are read in one go, and how many files are done before that is
/// written down.
const STEP: usize = 50;
const TRASHED: (&str, &str) = ("notes in the trash", "You threw them away.");
const EVENTS: (&str, &str) = (
    "events that make no sense",
    "They are damaged in the file, or in a time zone that nobody knows.",
);

/// What one of Google's folders is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Calendars,
    Keep,
    Files,
}

fn ending(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or_default();
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.unwrap_or_default().to_ascii_lowercase()
}

fn stem(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(stem, _)| stem)
}

/// Everything by the service it is from.
fn services(items: Vec<Item>) -> BTreeMap<String, (Kind, Vec<Item>)> {
    let mut out: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for item in items {
        // `archive_browser.html` stands beside them, and only explains.
        if item.path.contains('/') {
            out.entry(item.first().to_owned()).or_default().push(item);
        }
    }
    let kind = |all: &[Item]| {
        let every = |is: &str| all.iter().all(|item| ending(&item.path) == is);
        let pages: BTreeSet<&str> = all
            .iter()
            .filter(|item| ending(&item.path) == "html")
            .map(|item| stem(&item.path))
            .collect();
        // Every note is there twice, for programs and for people.
        let twice = |item: &Item| ending(&item.path) == "json" && pages.contains(stem(&item.path));
        match () {
            () if every("ics") => Kind::Calendars,
            () if all.iter().any(twice) => Kind::Keep,
            () => Kind::Files,
        }
    };
    out.into_iter()
        .map(|(name, all)| (name, (kind(&all), all)))
        .collect()
}

async fn list(export: &Export) -> Did<(Vec<Item>, bool)> {
    let listing = export.formats.export_files(export.again()?).await?;
    let mut seen = BTreeSet::new();
    let all = listing.entries.into_iter().filter(|entry| !entry.folder);
    let all = all.filter_map(|entry| {
        let path = entry.path.strip_prefix(ROOT)?.to_owned();
        seen.insert(path.clone()).then_some(Item {
            archive: 0,
            entry: entry.index,
            path,
        })
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((all, listing.cut))
}

/// The notes in a folder of Keep, and the files that belong to them.
fn notes(all: &[Item]) -> Vec<&Item> {
    let notes = all.iter().filter(|item| ending(&item.path) == "json");
    notes.collect()
}

pub(crate) async fn look(export: &Export) -> Did<Found> {
    let (items, cut) = list(export).await?;
    let mut parts = Vec::new();
    let (mut files, mut calendars, mut kept, mut mail) = (0, 0, 0, 0);
    for (name, (kind, all)) in services(items) {
        let (becomes, what, n) = match kind {
            Kind::Calendars => ("calendar", "calendars", all.len()),
            Kind::Keep => ("note", "notes", notes(&all).len()),
            Kind::Files => ("folder", "files", all.len()),
        };
        let n = n as u64;
        match kind {
            Kind::Calendars => calendars += n,
            Kind::Keep => kept += n,
            Kind::Files => files += n,
        }
        mail += all.iter().filter(|it| ending(&it.path) == "mbox").count() as u64;
        let mut one = part(&name, &name, becomes, n);
        one.holds = vec![count(what, n)];
        parts.push(one);
    }
    let mut holds = vec![
        count("files", files),
        count("calendars", calendars),
        count("notes", kept),
    ];
    holds.retain(|one| one.count > 0);
    let mut left = Vec::new();
    let mut leave = |what: &str, why: &str| {
        left.push(ImportLeft {
            what: what.into(),
            count: None,
            why: why.into(),
        });
    };
    leave(
        "who has access, comments and older versions",
        "Google does not put them in this kind of file.",
    );
    if mail > 0 {
        leave(
            "an inbox",
            "An inbox belongs to an account at a mail server. Your mail stays one file, and you can open it and read what is in it.",
        );
    }
    if cut {
        leave(
            "the end of the file",
            "It has more files in it than can be read in one go.",
        );
    }
    Ok(Found {
        service: NAME,
        name: "Google Takeout".into(),
        holds,
        parts,
        left,
    })
}

/// What is counted on the way.
#[derive(Default)]
struct Lost {
    files: u64,
    trashed: u64,
    events: u64,
}

pub(crate) async fn bring(work: &Work<'_>) -> Did<()> {
    let job = work.job()?;
    let (items, _) = list(work.export).await?;
    let top = work.hand.node(&["top"])?;
    let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    let mut folders = Folders::new(work, top, last);
    let mut lost = Lost::default();
    let services = services(items);
    for part in job.import.parts.iter().filter(|part| part.on) {
        let Some((kind, all)) = services.get(&part.id) else {
            continue;
        };
        let from = match job.at.get(&part.id) {
            Some(at) => at.as_u64().unwrap_or(0) as usize,
            None => 0,
        };
        let all: Vec<&Item> = match kind {
            Kind::Keep => notes(all),
            _ => all.iter().collect(),
        };
        // Beside the notes: their pictures, by name, and the names without the
        // ending, because Google writes `.jpeg` and packs `.jpg`.
        let beside = services[&part.id].1.iter().filter(|_| *kind == Kind::Keep);
        let beside: BTreeMap<&str, &Item> = beside
            .filter(|item| !matches!(ending(&item.path).as_str(), "json" | "html"))
            .flat_map(|item| [(item.path.as_str(), item), (stem(&item.path), item)])
            .collect();
        for (n, some) in all.chunks(STEP).enumerate() {
            work.go_on()?;
            let done = n * STEP + some.len();
            if done <= from {
                continue;
            }
            match kind {
                Kind::Files => {
                    for item in some {
                        file(work, &mut folders, item, &mut lost).await?;
                    }
                }
                Kind::Calendars => {
                    for item in some {
                        calendar(work, &mut folders, item, &mut lost).await?;
                    }
                }
                Kind::Keep => keep(work, &mut folders, some, &beside, &mut lost).await?,
            }
            let gone = [
                (UNREADABLE.0, std::mem::take(&mut lost.files)),
                (TRASHED.0, std::mem::take(&mut lost.trashed)),
                (EVENTS.0, std::mem::take(&mut lost.events)),
            ];
            work.done(&part.id, done as u64, json!(done), &gone)?;
        }
    }
    work.it.jobs.change(work.id, |job| {
        for (what, why) in [UNREADABLE, TRASHED, EVENTS] {
            let count = job.lost.get(what).copied().unwrap_or_default();
            job.leave(what, count, why);
        }
        let out = job.import.parts.iter().filter(|part| !part.on).count();
        job.leave("things at the top", out as u64, "That was your choice.");
    })?;
    Ok(())
}

/// Takes one file out. `None` if only this one is the trouble.
async fn taken(work: &Work<'_>, item: &Item, lost: &mut Lost) -> Did<Option<Contents>> {
    match take_out(work, item).await {
        Ok(contents) => Ok(Some(contents)),
        Err(end) if only_this(&end) => {
            lost.files += 1;
            Ok(None)
        }
        Err(end) => Err(end),
    }
}

async fn file(work: &Work<'_>, folders: &mut Folders<'_>, item: &Item, lost: &mut Lost) -> Did<()> {
    let Some(contents) = taken(work, item, lost).await? else {
        return Ok(());
    };
    let (folder, name) = item.split();
    let folder = folders.at(folder).await?;
    let node = work.hand.node(&["item", &item.path])?;
    let name = name_or(name, "File");
    work.hand.put(node, &folder, &name, contents).await?;
    Ok(())
}

async fn calendar(
    work: &Work<'_>,
    folders: &mut Folders<'_>,
    item: &Item,
    lost: &mut Lost,
) -> Did<()> {
    let Some(contents) = taken(work, item, lost).await? else {
        return Ok(());
    };
    let (folder, name) = item.split();
    let folder = folders.at(folder).await?;
    let node = work.hand.node(&["item", &item.path])?;
    let name = name_or(stem(name), "Calendar");
    let hand = work.hand;
    hand.make(node.clone(), &folder, &name, "calendar", Value::Null)
        .await?;
    let blob = hand.upload(&contents).await?;
    let step = format!("fill-{node}");
    let filled = hand.act(&step, &node, "receive", json!({ "file": blob }));
    match filled.await {
        Ok(reply) => {
            let out = reply["left_out"].as_array().map_or(0, Vec::len);
            lost.events += out as u64;
            Ok(())
        }
        // Something in there makes no sense to a calendar. It stays an empty one,
        // and the file is counted.
        Err(Error::BadInput { .. } | Error::Unsupported { .. }) => {
            lost.files += 1;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// A label as a note has it: one word after a `#`.
fn tag(label: &str) -> String {
    let word = |c: char| if c.is_alphanumeric() { c } else { '-' };
    let word: String = label.chars().map(word).collect();
    let word = word.trim_matches('-');
    match word.is_empty() {
        true => String::new(),
        false => format!("#{word}"),
    }
}

/// What a note without a title is called: how it begins.
fn called(note: &Note) -> String {
    let first = |text: &str| {
        let line = text.lines().find(|line| !line.trim().is_empty())?;
        let line = line.trim_start_matches(['-', ' ', '[', ']', 'x', '\\']);
        let short: String = line.chars().take(60).collect();
        Some(short.trim().to_owned()).filter(|short| !short.is_empty())
    };
    let named = Some(note.title.clone()).filter(|title| !title.is_empty());
    let named = named.or_else(|| first(&note.text));
    name_or(&named.unwrap_or_default(), "Note")
}

async fn keep(
    work: &Work<'_>,
    folders: &mut Folders<'_>,
    some: &[&Item],
    beside: &BTreeMap<&str, &Item>,
    lost: &mut Lost,
) -> Did<()> {
    let entries = some.iter().map(|item| item.entry).collect();
    let formats = &work.export.formats;
    let read = formats.keep_notes(work.export.again()?, entries).await?;
    for (item, read) in some.iter().zip(read) {
        let note = match read {
            Ok(note) => note,
            // Something else that is JSON.
            Err(_) => {
                file(work, folders, item, lost).await?;
                continue;
            }
        };
        if note.trashed {
            lost.trashed += 1;
            continue;
        }
        let (folder, _) = item.split();
        let home = match note.archived {
            true => folders.at(&format!("{folder}/Archived")).await?,
            false => folders.at(folder).await?,
        };
        let mut parts = Vec::new();
        if !note.title.is_empty() {
            let title = nbk_formats::export::as_text(&note.title);
            parts.push(format!("# {title}"));
        }
        if !note.text.is_empty() {
            parts.push(note.text.clone());
        }
        for name in &note.files {
            let path = format!("{folder}/{name}");
            let found = beside.get(path.as_str());
            let Some(found) = found.or_else(|| beside.get(stem(&path))) else {
                lost.files += 1;
                continue;
            };
            let Some(contents) = taken(work, found, lost).await? else {
                continue;
            };
            let node = work.hand.node(&["item", &found.path])?;
            let pictures = folders.at(&format!("{folder}/Pictures")).await?;
            let shown = name_or(found.split().1, "Picture");
            work.hand
                .put(node.clone(), &pictures, &shown, contents)
                .await?;
            let shown = nbk_formats::export::as_text(&shown);
            parts.push(format!("![{shown}](node:{node})"));
        }
        let tags: Vec<_> = note.labels.iter().map(|label| tag(label)).collect();
        let tags: Vec<_> = tags.into_iter().filter(|tag| !tag.is_empty()).collect();
        if !tags.is_empty() {
            parts.push(tags.join(" "));
        }
        if let Some(day) = note.at.and_then(nbk_formats::export::day) {
            parts.push(format!("*From Google Keep, changed {day}*"));
        }
        let text = parts.join("\n\n") + "\n";
        let node = work.hand.node(&["item", &item.path])?;
        let name = format!("{}.md", called(&note));
        let contents = Contents::Bytes(text.into_bytes());
        work.hand.put(node, &home, &name, contents).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(paths: &[&str]) -> Vec<Item> {
        let one = |(entry, path): (usize, &&str)| Item {
            archive: 0,
            entry,
            path: (*path).to_owned(),
        };
        paths.iter().enumerate().map(one).collect()
    }

    /// Whatever they are called in the language of the account.
    #[test]
    fn a_folder_is_what_is_in_it() {
        let all = services(items(&[
            "archive_browser.html",
            "Kalender/Familie.ics",
            "Kalender/Arbeit.ics",
            "Notizen/Einkauf.json",
            "Notizen/Einkauf.html",
            "Notizen/bild.jpg",
            "Drive/plan.json",
            "Drive/a/b.docx",
        ]));
        let kinds: Vec<_> = all
            .iter()
            .map(|(name, (kind, _))| (name.as_str(), *kind))
            .collect();
        let expected = [
            ("Drive", Kind::Files),
            ("Kalender", Kind::Calendars),
            ("Notizen", Kind::Keep),
        ];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn a_note_without_a_title_is_called_by_its_words() {
        let note = |text: &str| Note {
            text: text.into(),
            ..Note::default()
        };
        assert_eq!(called(&note("\n- [x] Buy rope\n- [ ] Glue")), "Buy rope");
        assert_eq!(called(&note("")), "Note");
        assert_eq!(tag("Boat show!"), "#Boat-show");
        assert_eq!(tag("!"), "");
    }
}
