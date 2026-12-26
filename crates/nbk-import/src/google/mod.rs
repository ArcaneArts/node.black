//! Google Takeout: a folder for each service, in one archive or in many.
//!
//! | In there | Becomes |
//! | --- | --- |
//! | Drive, and whatever we do not know | Files in their folders |
//! | Calendar | A calendar for each |
//! | Keep | Notes |
//! | Photos | Pictures by year, and albums that lead to them |
//! | Chat | Channels in a closed folder, if somebody asks for them |
//! | Tasks | A table for each list |
//! | Mail | An inbox that only whoever imports can open |
//! | Contacts | The files they are, which open here |
//!
//! Google names the folders in the language of the account, so what one is comes
//! from what is in it, and never from its name.

mod chat;
mod mail;
mod photos;
mod tasks;

use crate::archives::Archives;
use crate::hand::{Contents, Hand};
use crate::jobs::{With, count};
use crate::plant::{Folders, Item, UNREADABLE, only_this};
use crate::slack;
use crate::work::{Did, End, Found, Work, name_or, part};
use chat::Talk;
use nbk_core::{Crumb, Error, ImportLeft, NodeId, op};
use nbk_driver::{Value, json};
use nbk_formats::export::google::tasks::List;
use nbk_formats::export::google::{Note, ROOT, number};
use photos::Photos;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NAME: &str = "Google";
/// How many files are done before that is written down.
const STEP: usize = 100;
/// More than this is not looked through for the other archives.
const BESIDE: usize = 20_000;
const DAY: i64 = 24 * 60 * 60 * 1000;
const TRASHED: (&str, &str) = ("notes in the trash", "You threw them away.");
const PHOTOS_TRASHED: (&str, &str) = ("photos in the trash", "You threw them away.");
const EVENTS: (&str, &str) = (
    "events that make no sense",
    "They are damaged in the file, or in a time zone that nobody knows.",
);

/// What one of Google's folders is.
enum Kind {
    Calendars,
    Keep,
    Photos(Photos),
    Chat(Vec<Talk>),
    Tasks(Vec<List>),
    /// And whatever stands beside it.
    Mail,
    Files,
}

struct Service {
    name: String,
    kind: Kind,
    items: Vec<Item>,
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn ending(path: &str) -> String {
    let ending = last(path).rsplit_once('.').map(|(_, ending)| ending);
    ending.unwrap_or_default().to_ascii_lowercase()
}

fn stem(path: &str) -> &str {
    let at = path.rfind('/').map_or(0, |at| at + 1);
    path[at..].rfind('.').map_or(path, |dot| &path[..at + dot])
}

fn is_media(name: &str) -> bool {
    const ALL: [&str; 25] = [
        "jpg", "jpeg", "png", "gif", "heic", "heif", "webp", "avif", "bmp", "tif", "tiff", "dng",
        "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "mp4", "mov", "m4v", "avi", "3gp", "mkv",
    ];
    ALL.contains(&ending(name).as_str())
}

/// Finds the other archives of the same Takeout beside one of them.
pub(crate) async fn beside(hand: &Hand, file: &Crumb) -> Did<Vec<With>> {
    let Some((start, mine)) = number(&file.name) else {
        return Ok(Vec::new());
    };
    let get = op::Get {
        r#ref: file.r#ref.clone().into(),
    };
    let Some(folder) = hand.look(get).await?.above.pop() else {
        return Ok(Vec::new());
    };
    let (mut out, mut after, mut seen) = (BTreeMap::new(), None, 0);
    while seen < BESIDE {
        let ask = op::List {
            r#ref: folder.r#ref.clone().into(),
            after,
            limit: Some(1000),
        };
        let page = hand.look(ask).await?;
        seen += page.items.len();
        for entry in page.items {
            let (Some((first, n)), Some(rev), Some(bytes)) =
                (number(&entry.name), entry.rev, entry.bytes)
            else {
                continue;
            };
            if first == start && n != mine {
                let file = Crumb {
                    r#ref: entry.r#ref,
                    name: entry.name,
                };
                out.insert(n, With { file, rev, bytes });
            }
        }
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    Ok(out.into_values().collect())
}

/// Numbers between the first and the last archive that are not there.
fn gaps<'a>(names: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let there: BTreeSet<u32> = names.filter_map(|name| Some(number(name)?.1)).collect();
    let last = there.last().copied().unwrap_or(0).min(999);
    (1..last).filter(|n| !there.contains(n)).collect()
}

/// All files, in the order of their paths, and whether that is all of them.
async fn list(archives: &Archives<'_>) -> Did<(Vec<Item>, bool)> {
    let (mut all, mut cut) = (Vec::new(), false);
    for n in 0..archives.all.len() {
        let listing = archives.list(n).await?;
        cut |= listing.cut;
        for entry in listing.entries.into_iter().filter(|entry| !entry.folder) {
            let mut item = Item::from((n, entry));
            if let Some(path) = item.path.strip_prefix(ROOT) {
                item.path = path.to_owned();
                all.push(item);
            }
        }
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all.dedup_by(|a, b| a.path == b.path);
    // Some have the time they were packed, which says nothing about them.
    let packed = all.iter().filter_map(|item| item.dated).max();
    let old = packed.map_or(0, |packed| packed - 2 * DAY);
    for item in &mut all {
        item.dated = item.dated.filter(|dated| (1..old).contains(dated));
    }
    Ok((all, cut))
}

/// Everything by the service it is from.
async fn services(archives: &Archives<'_>, all: Vec<Item>) -> Did<Vec<Service>> {
    let mut by: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for item in all {
        // `archive_browser.html` stands beside them, and only explains.
        if item.path.contains('/') {
            by.entry(item.first().to_owned()).or_default().push(item);
        }
    }
    let mut out = Vec::new();
    for (name, items) in by {
        let kind = kind(archives, &items).await?;
        out.push(Service { name, kind, items });
    }
    Ok(out)
}

async fn kind(archives: &Archives<'_>, all: &[Item]) -> Did<Kind> {
    if all.iter().all(|item| ending(&item.path) == "ics") {
        return Ok(Kind::Calendars);
    }
    if mail::is_one(all) {
        return Ok(Kind::Mail);
    }
    if chat::is_one(all) {
        return Ok(Kind::Chat(chat::read(archives, all).await?));
    }
    if photos::is_one(all) {
        return Ok(Kind::Photos(photos::read(archives, all).await?));
    }
    let pages: BTreeSet<&str> = all
        .iter()
        .filter(|item| ending(&item.path) == "html")
        .map(|item| stem(&item.path))
        .collect();
    // Every note is there twice, for programs and for people.
    let twice = |item: &Item| ending(&item.path) == "json" && pages.contains(stem(&item.path));
    if all.iter().any(twice) {
        return Ok(Kind::Keep);
    }
    if let [one] = all
        && ending(&one.path) == "json"
    {
        let (given, bit) = archives.one(one).await?;
        if let Ok(lists) = archives.formats.task_lists(given, bit).await {
            return Ok(Kind::Tasks(lists));
        }
    }
    Ok(Kind::Files)
}

/// The notes in a folder of Keep, without the files that belong to them.
fn notes(all: &[Item]) -> Vec<&Item> {
    let notes = all.iter().filter(|item| ending(&item.path) == "json");
    notes.collect()
}

fn tasks_in(lists: &[List]) -> u64 {
    lists.iter().map(|list| list.tasks.len() as u64).sum()
}

pub(crate) async fn look(archives: &Archives<'_>, names: &[String]) -> Did<Found> {
    let (items, cut) = list(archives).await?;
    let mut parts = Vec::new();
    let mut sums: BTreeMap<&str, u64> = BTreeMap::new();
    let (mut mail, mut pictures, mut trashed) = (false, false, 0);
    for service in services(archives, items).await? {
        let Service { name, kind, items } = &service;
        let all = items.len() as u64;
        let (becomes, holds) = match kind {
            Kind::Calendars => ("calendar", vec![("calendars", all)]),
            Kind::Keep => ("note", vec![("notes", notes(items).len() as u64)]),
            Kind::Files => ("folder", vec![("files", all)]),
            Kind::Tasks(lists) => ("table", vec![("tasks", tasks_in(lists))]),
            Kind::Photos(photos) => {
                pictures = true;
                trashed += photos.trashed;
                let albums = photos.folders.iter().filter(|one| one.album).count() as u64;
                let own = photos.count - photos.same.len() as u64;
                ("folder", vec![("photos", own), ("albums", albums)])
            }
            Kind::Mail => {
                mail = true;
                let (one, all) = mail::one(name, items);
                *sums.entry("megabytes of mail").or_default() += all;
                parts.push(one);
                continue;
            }
            Kind::Chat(talks) => {
                *sums.entry("closed conversations").or_default() += talks.len() as u64;
                parts.extend(talks.iter().map(chat::one));
                continue;
            }
        };
        let total = match kind {
            Kind::Photos(photos) => photos.count,
            _ => holds[0].1,
        };
        let mut one = part(name, name, becomes, total);
        one.holds = holds.iter().map(|(what, n)| count(what, *n)).collect();
        one.holds.retain(|one| one.count > 0);
        for (what, n) in holds {
            *sums.entry(what).or_default() += n;
        }
        if total > 0 {
            parts.push(one);
        }
    }
    let order = [
        "files",
        "photos",
        "albums",
        "calendars",
        "notes",
        "tasks",
        "megabytes of mail",
        "closed conversations",
    ];
    let holds = order.iter().filter_map(|what| {
        let sum = sums.get(what).copied().unwrap_or_default();
        (sum > 0).then(|| count(what, sum))
    });
    let holds = holds.collect();
    let mut left = Vec::new();
    let mut leave = |what: &str, count: Option<u64>, why: &str| {
        left.push(ImportLeft {
            what: what.into(),
            count,
            why: why.into(),
        });
    };
    for n in gaps(names.iter().map(String::as_str)).iter().take(20) {
        leave(
            &format!("everything in part {n:03}"),
            None,
            "That file of the Takeout is not beside the others. Put it there, and look into it again.",
        );
    }
    leave(
        "who has access, and older versions",
        None,
        "Google does not put them in this kind of file. Comments are only there inside Word files, sheets and slides.",
    );
    if pictures {
        leave(
            "names of people in photos, and which ones you liked",
            None,
            "There is no place for them here. A place that somebody added by hand is not in the photo either.",
        );
    }
    if trashed > 0 {
        leave(PHOTOS_TRASHED.0, Some(trashed), PHOTOS_TRASHED.1);
    }
    if mail {
        leave(
            "filters and settings of Gmail",
            None,
            "Gmail describes them in its own way. Rules can be made in the inbox.",
        );
    }
    if cut {
        leave(
            "the end of the file",
            None,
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

pub(crate) async fn bring(work: &Work<'_>, archives: &Archives<'_>) -> Did<()> {
    let job = work.job()?;
    let (items, _) = list(archives).await?;
    let top = work.hand.node(&["top"])?;
    let services = services(archives, items).await?;
    // An album can have a longer name than its folder.
    let albums: BTreeMap<String, String> = services
        .iter()
        .filter_map(|service| match &service.kind {
            Kind::Photos(photos) => Some(&photos.folders),
            _ => None,
        })
        .flatten()
        .map(|folder| (folder.path().to_owned(), folder.name.clone()))
        .collect();
    let named = |path: &str| {
        albums
            .get(path)
            .map_or(last(path), String::as_str)
            .to_owned()
    };
    let mut folders = Folders::new(work, top, named);
    let mut lost = Lost::default();
    let is_on = |id: &str| job.import.parts.iter().any(|part| part.id == id && part.on);
    for service in &services {
        if let Kind::Chat(talks) = &service.kind {
            for talk in talks.iter().filter(|talk| is_on(&talk.path)) {
                chat::bring(work, archives, talk, &mut lost).await?;
            }
            continue;
        }
        if matches!(service.kind, Kind::Mail) {
            if is_on(&service.name) {
                mail::bring(work, archives, &service.name, &service.items, &mut lost).await?;
            }
            continue;
        }
        if is_on(&service.name) {
            let from = job.at.get(&service.name).and_then(Value::as_u64);
            one(
                work,
                archives,
                &mut folders,
                service,
                from.unwrap_or(0),
                &mut lost,
            )
            .await?;
        }
    }
    let shut = job.import.parts.iter().filter(|part| !part.on);
    let (shut, out): (Vec<_>, Vec<_>) = shut.partition(|part| part.closed);
    work.it.jobs.change(work.id, |job| {
        let all = [
            UNREADABLE,
            TRASHED,
            EVENTS,
            mail::UNREAD,
            chat::UNDATED,
            slack::EMPTY,
            slack::TWICE,
            slack::EARLY,
        ];
        for (what, why) in all {
            let count = job.lost.get(what).copied().unwrap_or_default();
            job.leave(what, count, why);
        }
        let why =
            "Only the people in them could read them there. You can bring them in for yourself.";
        job.leave("closed conversations", shut.len() as u64, why);
        job.leave(
            "things at the top",
            out.len() as u64,
            "That was your choice.",
        );
    })?;
    Ok(())
}

/// Brings in one service, after the first `from` things in it.
async fn one(
    work: &Work<'_>,
    archives: &Archives<'_>,
    folders: &mut Folders<'_>,
    service: &Service,
    from: u64,
    lost: &mut Lost,
) -> Did<()> {
    let from = usize::try_from(from).unwrap_or(0);
    let items = &service.items;
    let all: Vec<&Item> = match service.kind {
        Kind::Keep => notes(items),
        _ => items.iter().collect(),
    };
    let done = |done: usize, lost: &mut Lost| {
        let gone = [
            (UNREADABLE.0, std::mem::take(&mut lost.files)),
            (TRASHED.0, std::mem::take(&mut lost.trashed)),
            (EVENTS.0, std::mem::take(&mut lost.events)),
        ];
        work.done(&service.name, done as u64, json!(done), &gone)
    };
    match &service.kind {
        Kind::Chat(_) | Kind::Mail => {}
        Kind::Tasks(lists) => {
            let folder = folders.at(&service.name).await?;
            let mut sum = 0;
            for (n, list) in lists.iter().enumerate() {
                work.go_on()?;
                let at = format!("{} {n}", service.name);
                tasks::bring(work, &folder, &at, list).await?;
                sum += list.tasks.len();
                done(sum, lost)?;
            }
        }
        Kind::Photos(photos) => {
            let all = photos.folders.iter();
            let all: Vec<_> = all
                .flat_map(|folder| folder.all.iter().map(move |(n, facts)| (folder, *n, facts)))
                .collect();
            for (n, some) in all.chunks(STEP).enumerate() {
                work.go_on()?;
                let now = n * STEP + some.len();
                if now > from {
                    photos::bring(work, archives, folders, items, some, photos, lost).await?;
                    done(now, lost)?;
                }
            }
            photos::said(work, folders, items, photos).await?;
        }
        Kind::Keep | Kind::Files | Kind::Calendars => {
            // Beside the notes: their pictures, by name, and the names without the
            // ending, because Google writes `.jpeg` and packs `.jpg`.
            let beside = items.iter().filter(|_| matches!(service.kind, Kind::Keep));
            let beside: BTreeMap<&str, &Item> = beside
                .filter(|item| !matches!(ending(&item.path).as_str(), "json" | "html"))
                .flat_map(|item| [(item.path.as_str(), item), (stem(&item.path), item)])
                .collect();
            for (n, some) in all.chunks(STEP).enumerate() {
                work.go_on()?;
                let now = n * STEP + some.len();
                if now <= from {
                    continue;
                }
                match service.kind {
                    Kind::Keep => keep(work, archives, folders, some, &beside, lost).await?,
                    Kind::Calendars => {
                        for item in some {
                            calendar(work, archives, folders, item, lost).await?;
                        }
                    }
                    _ => files(work, archives, folders, some, lost).await?,
                }
                done(now, lost)?;
            }
        }
    }
    Ok(())
}

/// Puts files where they were.
async fn files(
    work: &Work<'_>,
    archives: &Archives<'_>,
    folders: &mut Folders<'_>,
    some: &[&Item],
    lost: &mut Lost,
) -> Did<()> {
    for (item, got) in some.iter().zip(archives.take(some).await?) {
        let (folder, name) = item.split();
        let folder = folders.at(folder).await?;
        let node = work.hand.node(&["item", &item.path])?;
        let put = match got.map_err(End::from) {
            Ok(contents) => {
                let name = name_or(name, "File");
                let put = work.hand.put(node, &folder, &name, contents, item.dated);
                put.await.map(drop).map_err(End::from)
            }
            Err(end) => Err(end),
        };
        match put {
            Err(end) if only_this(&end) => lost.files += 1,
            put => put?,
        }
    }
    Ok(())
}

/// Takes one file out and puts it in a folder. `None` if only this one is the
/// trouble.
async fn taken(
    work: &Work<'_>,
    archives: &Archives<'_>,
    item: &Item,
    folder: &NodeId,
    name: &str,
    dated: Option<i64>,
    lost: &mut Lost,
) -> Did<Option<NodeId>> {
    let node = work.hand.node(&["item", &item.path])?;
    let got = archives.take(&[item]).await?.pop();
    let got = got.ok_or_else(|| Error::broken("nothing came out of an archive"))?;
    let name = name_or(name, "File");
    let put = match got.map_err(End::from) {
        Ok(contents) => {
            let put = work.hand.put(node.clone(), folder, &name, contents, dated);
            put.await.map(drop).map_err(End::from)
        }
        Err(end) => Err(end),
    };
    match put {
        Ok(()) => Ok(Some(node)),
        Err(end) if only_this(&end) => {
            lost.files += 1;
            Ok(None)
        }
        Err(end) => Err(end),
    }
}

async fn calendar(
    work: &Work<'_>,
    archives: &Archives<'_>,
    folders: &mut Folders<'_>,
    item: &Item,
    lost: &mut Lost,
) -> Did<()> {
    let contents: Contents = match archives.take(&[item]).await?.pop() {
        Some(Ok(contents)) => contents,
        _ => {
            lost.files += 1;
            return Ok(());
        }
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
    archives: &Archives<'_>,
    folders: &mut Folders<'_>,
    some: &[&Item],
    beside: &BTreeMap<&str, &Item>,
    lost: &mut Lost,
) -> Did<()> {
    let read = archives.read(some, |formats, given, bits| {
        Box::pin(async move { formats.keep_notes(given, bits).await })
    });
    let read = read.await?;
    for (item, read) in some.iter().zip(read) {
        let note = match read {
            Ok(note) => note,
            // Something else that is JSON.
            Err(_) => {
                files(work, archives, folders, &[*item], lost).await?;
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
            let pictures = folders.at(&format!("{folder}/Pictures")).await?;
            let shown = name_or(found.split().1, "Picture");
            let took = taken(work, archives, found, &pictures, &shown, note.at, lost);
            let Some(node) = took.await? else {
                continue;
            };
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
        work.hand.put(node, &home, &name, contents, note.at).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_part_that_is_missing() {
        let name = |n: u32| format!("takeout-20250401T080000Z-2-{n:03}.zip");
        let there = [name(1), name(4), name(2), "takeout.zip".into()];
        assert_eq!(gaps(there.iter().map(String::as_str)), [3]);
        assert_eq!(number(&name(12)), Some(("takeout-20250401T080000Z-2", 12)));
        for not in [
            "takeout.zip",
            "takeout-20250401T080000Z.zip",
            "takeout-20250401T080000Z-01.zip",
            "takeout-2025-04-01-001.zip",
            "Takeout-20250401T080000Z-001 2.zip",
        ] {
            assert_eq!(number(not), None, "{not}");
        }
    }

    #[test]
    fn names_and_endings() {
        assert_eq!(stem("a.b/c"), "a.b/c");
        assert_eq!(stem("a.b/c.d.e"), "a.b/c.d");
        assert_eq!(ending("a.b/c"), "");
        assert!(is_media("x/Y.HEIC") && !is_media("x.docx"));
    }
}
