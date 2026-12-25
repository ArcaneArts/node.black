//! What Slack gives an owner of a workspace: a zip with `channels.json`,
//! `users.json`, and a folder for each channel with a file for each day. As
//! described in Slack's help, "How to read Slack data exports".
//!
//! Private channels and direct messages are only in some exports, listed in
//! `groups.json`, `dms.json` and `mpims.json`. They come out marked as closed, and
//! whoever asked has to keep them that way.
//!
//! Files are links in there and not files.

use super::words::{Names, address, bracketed, emoji, markdown};
use super::{FILES, each, one_line, plain};
use crate::archive::zip::Zip;
use crate::source::ReadSeek;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What is in an export.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Workspace {
    /// Every conversation that has a folder or is in a list.
    pub channels: Vec<Channel>,
    /// How many people are in it.
    pub people: u64,
    /// The zip has more files than we list.
    pub cut: bool,
}

/// One conversation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Channel {
    /// Slack's ID for it.
    pub id: String,
    /// Its name. For a conversation between people, their names.
    pub name: String,
    /// What kind it was.
    pub kind: Openness,
    /// Its topic.
    pub topic: String,
    /// What it is for.
    pub purpose: String,
    /// Nobody wrote there any more.
    pub archived: bool,
    /// The files with its messages, a day each and the first day first, by their
    /// number in the zip.
    pub days: Vec<Day>,
}

/// Who could read a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Openness {
    /// Everybody in the workspace.
    #[default]
    Open,
    /// Only the people in it.
    Private,
    /// A conversation between two or a few people.
    Direct,
}

/// The file of one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    /// Its number in the zip.
    pub entry: usize,
    /// How large it says it is.
    pub bytes: u64,
}

/// How much is in some days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Count {
    /// What people and apps wrote.
    pub messages: u64,
    /// Links to files.
    pub files: u64,
    /// Lines such as "Kim joined", which are left out.
    pub notes: u64,
    /// Notes about changes and deletions, which are left out.
    pub changes: u64,
    /// Entries that make no sense, and days that cannot be read.
    pub broken: u64,
}

/// Where to go on: which of the days, and how many entries of it are done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Place {
    /// The place in the list of days.
    pub day: usize,
    /// How many entries of that day are done.
    pub entry: usize,
}

/// Some messages of a channel, in order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Page {
    /// What was written.
    pub messages: Vec<Message>,
    /// Where the next page starts. `None` at the end.
    pub next: Option<Place>,
}

/// Something that was written.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Message {
    /// Slack's time stamp, which is also its ID in the channel.
    pub ts: String,
    /// When it was written, in milliseconds since 1970.
    pub at: i64,
    /// Who wrote it. A name, and nothing more is known.
    pub name: String,
    /// An app wrote it.
    pub app: bool,
    /// The text, as Markdown, with its files as links.
    pub text: String,
    /// The message whose thread it is in, by its time stamp.
    pub thread: Option<String>,
    /// It was shown in the channel as well.
    pub also: bool,
    /// When it was changed last.
    pub edited: Option<i64>,
    /// What people thought of it.
    pub reactions: Vec<Reaction>,
}

/// One emoji on a message.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Reaction {
    /// The emoji. One that a company made itself is its name, `:tidewater:`.
    pub emoji: String,
    /// How many people used it.
    pub count: u64,
    /// Who they were, as far as Slack says.
    pub names: Vec<String>,
}

const LISTS: [(&str, Openness); 4] = [
    ("channels.json", Openness::Open),
    ("groups.json", Openness::Private),
    ("mpims.json", Openness::Direct),
    ("dms.json", Openness::Direct),
];
const PEOPLE: [&str; 2] = ["users.json", "org_users.json"];
/// The largest list of channels or people that is read.
const LARGEST_LIST: u64 = 256 << 20;
/// The largest file of one day. It is read bit by bit.
const LARGEST_DAY: u64 = 2 << 30;
/// How much text is enough for one page, whatever number was asked for.
const ENOUGH: usize = 8 << 20;

/// The folder everything is in. Slack has none, and people who unpacked it and
/// packed it again have one.
fn root<R: ReadSeek>(zip: &Zip<R>) -> Option<String> {
    let listing = zip.listing();
    let paths: BTreeSet<&str> = listing.entries.iter().map(|e| e.path.as_str()).collect();
    let mut found = paths.iter().filter_map(|path| {
        let whole = |root: &&str| root.is_empty() || root.ends_with('/');
        let root = PEOPLE
            .iter()
            .find_map(|name| path.strip_suffix(name).filter(whole))?;
        let lists = LISTS
            .iter()
            .any(|(name, _)| paths.contains(format!("{root}{name}").as_str()));
        (lists && !root.starts_with("__MACOSX")).then(|| root.to_owned())
    });
    found.next()
}

/// Whether a zip looks like one of these.
pub(super) fn is_one<R: ReadSeek>(zip: &Zip<R>) -> bool {
    root(zip).is_some()
}

#[derive(Deserialize)]
struct RawPerson {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    real_name: Option<String>,
    #[serde(default)]
    profile: Option<RawProfile>,
}

#[derive(Deserialize, Default)]
struct RawProfile {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    real_name: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// The first that says anything.
fn first(all: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let mut all = all.into_iter().flatten().map(|name| one_line(&name));
    all.find(|name| !name.is_empty())
}

#[derive(Deserialize)]
struct RawChannel {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    is_archived: Option<bool>,
    #[serde(default)]
    members: Option<Vec<String>>,
    #[serde(default)]
    topic: Option<RawTopic>,
    #[serde(default)]
    purpose: Option<RawTopic>,
}

#[derive(Deserialize)]
struct RawTopic {
    #[serde(default)]
    value: Option<String>,
}

/// An open export.
struct Export<R> {
    zip: Zip<R>,
    paths: BTreeMap<String, Day>,
    root: String,
    cut: bool,
}

impl<R: ReadSeek> Export<R> {
    fn open(file: R) -> Result<Self> {
        let zip = Zip::open_large(file, FILES)?;
        let root = root(&zip).ok_or_else(|| Error::not_that("a Slack export"))?;
        let listing = zip.listing();
        let mut paths = BTreeMap::new();
        for one in listing.entries.into_iter().filter(|e| !e.folder) {
            let day = Day {
                entry: one.index,
                bytes: one.bytes,
            };
            // If a name is there twice, the first one counts.
            paths.entry(one.path).or_insert(day);
        }
        Ok(Self {
            zip,
            paths,
            root,
            cut: listing.cut,
        })
    }

    /// Reads one of the lists at the top, if it is there.
    fn list<T: serde::de::DeserializeOwned>(
        &mut self,
        name: &str,
        mut one: impl FnMut(T),
    ) -> Result<bool> {
        let Some(day) = self.paths.get(&format!("{}{name}", self.root)).copied() else {
            return Ok(false);
        };
        let from = self.zip.open_one(day.entry, LARGEST_LIST)?;
        each(from, |_, it| {
            if let Some(it) = it {
                one(it);
            }
            true
        })?;
        Ok(true)
    }

    fn people(&mut self) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        for list in PEOPLE {
            let found = self.list(list, |one: RawPerson| {
                let profile = one.profile.unwrap_or_default();
                let name = first([
                    profile.display_name,
                    profile.real_name,
                    one.real_name,
                    one.name,
                ]);
                out.entry(one.id)
                    .or_insert(name.unwrap_or_else(|| "Somebody".into()));
            })?;
            if found {
                break;
            }
        }
        Ok(out)
    }

    fn channels(&mut self, people: &BTreeMap<String, String>) -> Result<Vec<Channel>> {
        let mut days: BTreeMap<String, Vec<(String, Day)>> = BTreeMap::new();
        for (path, day) in &self.paths {
            let inside = path.strip_prefix(&self.root).unwrap_or_default();
            if let Some((folder, name)) = inside.split_once('/')
                && let Some(date) = name.strip_suffix(".json").filter(|date| is_day(date))
            {
                let folder = days.entry(folder.to_owned()).or_default();
                folder.push((date.to_owned(), *day));
            }
        }
        let mut out: Vec<Channel> = Vec::new();
        let mut seen = BTreeSet::new();
        for (list, kind) in LISTS {
            let mut some: Vec<RawChannel> = Vec::new();
            self.list(list, |one| some.push(one))?;
            for one in some {
                // Listed twice, it is closed if any of the lists says so.
                if !seen.insert(one.id.clone()) {
                    if let Some(known) = out.iter_mut().find(|c| c.id == one.id)
                        && kind != Openness::Open
                    {
                        known.kind = kind;
                    }
                    continue;
                }
                let folder = one.name.as_deref().filter(|name| days.contains_key(*name));
                let folder = folder.unwrap_or(&one.id).to_owned();
                let with = one.members.unwrap_or_default().into_iter().map(|id| {
                    let name = people.get(&id).cloned();
                    name.unwrap_or_else(|| "Somebody".into())
                });
                let name = match kind {
                    Openness::Direct => first([Some(some_names(with.collect()))]),
                    _ => first([one.name.clone()]),
                };
                let text = |topic: Option<RawTopic>| {
                    let value = topic.and_then(|topic| topic.value).unwrap_or_default();
                    markdown(&value, &Names::default())
                };
                out.push(Channel {
                    name: name.unwrap_or_else(|| "channel".into()),
                    kind,
                    topic: one_line(&text(one.topic)),
                    purpose: text(one.purpose),
                    archived: one.is_archived.unwrap_or_default(),
                    days: days.remove(&folder).map(in_order).unwrap_or_default(),
                    id: one.id,
                });
            }
        }
        // A folder that no list knows. Nobody says who could read it, so it
        // counts as closed.
        for (folder, all) in days {
            out.push(Channel {
                id: folder.clone(),
                name: one_line(&folder),
                kind: Openness::Private,
                days: in_order(all),
                ..Channel::default()
            });
        }
        Ok(out)
    }
}

fn in_order(mut days: Vec<(String, Day)>) -> Vec<Day> {
    days.sort_by(|a, b| a.0.cmp(&b.0));
    days.into_iter().map(|(_, day)| day).collect()
}

/// `2026-12-24`
fn is_day(name: &str) -> bool {
    name.parse::<jiff::civil::Date>().is_ok()
}

/// Kim Park, Lena Ortiz and 3 more.
fn some_names(all: Vec<String>) -> String {
    let more = all.len().saturating_sub(4);
    let some = all.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    match more {
        0 => some,
        more => format!("{some} and {more} more"),
    }
}

/// What is in an export. Reads the lists, and no message.
pub fn read(file: impl ReadSeek) -> Result<Workspace> {
    let mut export = Export::open(file)?;
    let people = export.people()?;
    Ok(Workspace {
        channels: export.channels(&people)?,
        people: people.len() as u64,
        cut: export.cut,
    })
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    ts: Option<String>,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    bot_id: Option<String>,
    #[serde(default)]
    bot_profile: Option<RawProfile>,
    #[serde(default)]
    user_profile: Option<RawProfile>,
    #[serde(default)]
    thread_ts: Option<String>,
    #[serde(default)]
    edited: Option<RawEdited>,
    #[serde(default)]
    reactions: Option<Vec<RawReaction>>,
    #[serde(default)]
    files: Option<Vec<RawFile>>,
    #[serde(default)]
    attachments: Option<Vec<RawAttachment>>,
    #[serde(default)]
    blocks: Option<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
struct RawEdited {
    #[serde(default)]
    ts: Option<String>,
}

#[derive(Deserialize)]
struct RawReaction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    count: Option<u64>,
    #[serde(default)]
    users: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct RawFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    permalink: Option<String>,
    #[serde(default)]
    url_private: Option<String>,
}

/// What an app adds to a message, or the start of a page that was linked.
#[derive(Deserialize)]
struct RawAttachment {
    #[serde(default)]
    pretext: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    title_link: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    fallback: Option<String>,
    /// Set if it only shows what is behind a link in the text.
    #[serde(default)]
    from_url: Option<String>,
}

enum Sort {
    Said,
    Note,
    Change,
}

/// What Slack writes down by itself is no message.
fn sort(subtype: Option<&str>) -> Sort {
    let Some(subtype) = subtype else {
        return Sort::Said;
    };
    match subtype {
        "message_changed" | "message_deleted" | "tombstone" | "message_replied" => Sort::Change,
        "bot_add"
        | "bot_remove"
        | "bot_enable"
        | "bot_disable"
        | "pinned_item"
        | "unpinned_item"
        | "reminder_add"
        | "sh_room_created"
        | "app_conversation_join"
        | "huddle_thread"
        | "joiner_notification"
        | "joiner_notification_for_inviter" => Sort::Note,
        "channel_canvas_updated" | "document_mention" => Sort::Note,
        name if name.starts_with("channel_") || name.starts_with("group_") => Sort::Note,
        _ => Sort::Said,
    }
}

/// `1700000000.000100`, in milliseconds. Nothing before 1970 or after the year
/// 9999 is a time.
fn time(ts: &str) -> Option<i64> {
    let (seconds, part) = ts.split_once('.').unwrap_or((ts, ""));
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if seconds.is_empty() || !digits(seconds) || !digits(part) {
        return None;
    }
    let seconds: i64 = seconds.parse().ok()?;
    let thousandth: i64 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    (0..253_402_300_800)
        .contains(&seconds)
        .then(|| seconds * 1000 + thousandth)
}

/// Counts what is in some days, given by their number in the zip.
pub fn count(file: impl ReadSeek, days: &[usize]) -> Result<Count> {
    let mut zip = Zip::open_large(file, FILES)?;
    let mut out = Count::default();
    for day in days {
        let read = zip.open_one(*day, LARGEST_DAY).and_then(|from| {
            each(from, |_, one: Option<Raw>| {
                match one {
                    None => out.broken += 1,
                    Some(one) => match sort(one.subtype.as_deref()) {
                        _ if one.ts.as_deref().and_then(time).is_none() => out.broken += 1,
                        Sort::Note => out.notes += 1,
                        Sort::Change => out.changes += 1,
                        Sort::Said => {
                            out.messages += 1;
                            out.files += one.files.map_or(0, |all| all.len() as u64);
                        }
                    },
                }
                true
            })
        });
        if read.is_err() {
            out.broken += 1;
        }
    }
    Ok(out)
}

/// Some messages of a channel, at most `most`. `days` are the numbers of its days
/// in the zip, always all of them. A link to a channel leads to `mark` and the
/// channel's ID, so `mark` has to be something nobody can guess.
pub fn messages(
    file: impl ReadSeek,
    days: &[usize],
    from: Place,
    most: usize,
    mark: &str,
) -> Result<Page> {
    let mut export = Export::open(file)?;
    let people = export.people()?;
    let mut channels = BTreeMap::new();
    for (list, kind) in LISTS {
        // The name of a closed one is not told to those who read an open one.
        if kind == Openness::Open {
            export.list(list, |one: RawChannel| {
                // It ends up in a link, and must not be able to end it.
                let good = one.id.bytes().all(|b| b.is_ascii_alphanumeric());
                if let Some(name) = first([one.name]).filter(|_| good) {
                    channels.insert(one.id, name);
                }
            })?;
        }
    }
    let names = Names {
        people,
        channels,
        mark: mark.to_owned(),
    };
    let mut out = Page::default();
    let (mut place, mut size) = (from, 0);
    while let Some(day) = days.get(place.day) {
        let mut full = false;
        let read = export.zip.open_one(*day, LARGEST_DAY).and_then(|bytes| {
            each(bytes, |at, one: Option<Raw>| {
                if at < place.entry {
                    return true;
                }
                if out.messages.len() >= most || size >= ENOUGH {
                    full = true;
                    return false;
                }
                place.entry = at + 1;
                if let Some(message) = one.and_then(|one| message(one, &names)) {
                    size += message.text.len() + 200;
                    out.messages.push(message);
                }
                true
            })
        });
        // The rest of a day that is damaged was counted, and is skipped here.
        drop(read);
        if full {
            out.next = Some(place);
            return Ok(out);
        }
        place = Place {
            day: place.day + 1,
            entry: 0,
        };
    }
    Ok(out)
}

fn message(raw: Raw, names: &Names) -> Option<Message> {
    if !matches!(sort(raw.subtype.as_deref()), Sort::Said) {
        return None;
    }
    let ts = raw.ts?;
    let at = time(&ts)?;
    let known = raw.user.as_ref().and_then(|id| names.people.get(id));
    let said = raw.user_profile.unwrap_or_default();
    let bot = raw.bot_profile.unwrap_or_default();
    let app = raw.bot_id.is_some() || raw.subtype.as_deref() == Some("bot_message");
    let name = match app {
        true => first([
            raw.username,
            bot.name,
            known.cloned(),
            Some("An app".into()),
        ]),
        false => first([
            known.cloned(),
            said.display_name,
            said.real_name,
            raw.username,
            Some("Somebody".into()),
        ]),
    };
    let mut text = markdown(raw.text.as_deref().unwrap_or_default(), names);
    if raw.subtype.as_deref() == Some("me_message") && !text.is_empty() {
        text = format!("_{text}_");
    }
    let mut parts = vec![text];
    // The start of a page behind a link says nothing that the link does not.
    let added = raw.attachments.unwrap_or_default();
    let added = added.into_iter().filter(|a| a.from_url.is_none());
    parts.extend(added.map(|one| attachment(one, names)));
    let files: Vec<_> = raw
        .files
        .unwrap_or_default()
        .into_iter()
        .map(link)
        .collect();
    parts.push(files.join("\n"));
    parts.retain(|part| !part.is_empty());
    if parts.is_empty() {
        // Some apps only send a layout. What is written in it is better than
        // nothing.
        let blocks = raw.blocks.unwrap_or_default();
        let words: Vec<_> = blocks.iter().map(|block| written(block, 0)).collect();
        parts.push(markdown(words.join("\n").trim(), names));
    }
    let thread = raw.thread_ts.filter(|thread| *thread != ts);
    Some(Message {
        at,
        name: name.unwrap_or_default(),
        app,
        text: parts.join("\n\n"),
        also: thread.is_some() && raw.subtype.as_deref() == Some("thread_broadcast"),
        thread,
        edited: raw
            .edited
            .and_then(|e| time(&e.ts?))
            .filter(|edited| *edited >= at),
        reactions: reactions(raw.reactions.unwrap_or_default(), names),
        ts,
    })
}

/// The words in a layout, whatever it looks like.
fn written(block: &serde_json::Value, depth: usize) -> String {
    use serde_json::Value;
    match block {
        _ if depth > 10 => String::new(),
        Value::Array(all) => {
            let all = all.iter().map(|one| written(one, depth + 1));
            all.collect()
        }
        Value::Object(fields) => {
            let some = ["text", "elements", "fields"].iter();
            let some = some.filter_map(|name| match fields.get(*name)? {
                Value::String(text) => Some(text.clone()),
                other => Some(written(other, depth + 1)),
            });
            let end = match fields.get("type").and_then(Value::as_str) {
                Some("rich_text_section" | "mrkdwn" | "plain_text") => "\n",
                _ => "",
            };
            some.collect::<String>() + end
        }
        _ => String::new(),
    }
}

fn attachment(one: RawAttachment, names: &Names) -> String {
    let words = |text: Option<String>| {
        text.map(|text| markdown(&text, names))
            .filter(|text| !text.is_empty())
    };
    let title = one.title.map(|title| one_line(&title));
    let title = title.filter(|title| !title.is_empty()).map(|title| {
        match one.title_link.as_deref().and_then(address) {
            Some(to) => format!("[{}](<{to}>)", bracketed(&title)),
            None => format!("**{}**", bracketed(&title)),
        }
    });
    let mut parts: Vec<String> = [words(one.pretext), title, words(one.text)]
        .into_iter()
        .flatten()
        .collect();
    if parts.is_empty() {
        parts.extend(words(one.fallback));
    }
    parts.join("\n")
}

/// A file as a link. It stays at Slack, and Slack asks whoever opens it to sign
/// in. The address in an export can have a key in it that opens every file of
/// the workspace, so that is taken out.
fn link(file: RawFile) -> String {
    let name = first([file.title, file.name]).unwrap_or_else(|| "file".into());
    let to = file.permalink.or(file.url_private);
    let to = to.map(|to| to.split(['?', '#']).next().unwrap_or_default().to_owned());
    match to.as_deref().and_then(address) {
        Some(to) => format!("[{}](<{to}>)", bracketed(&name)),
        // Deleted there, or too old for a free workspace.
        None => format!("{} (not there any more)", bracketed(&name)),
    }
}

fn reactions(all: Vec<RawReaction>, names: &Names) -> Vec<Reaction> {
    const MOST: usize = 50;
    let one = |raw: RawReaction| {
        let name = raw.name?;
        let emoji = match emoji(&name) {
            Some(emoji) => emoji.to_owned(),
            None => format!(":{}:", one_line(&plain(&name)).replace([':', ' '], "")),
        };
        let users = raw.users.unwrap_or_default();
        let known: Vec<_> = users.iter().take(MOST).map(|id| names.person(id)).collect();
        let count = raw.count.unwrap_or(0).max(users.len() as u64);
        (emoji.len() > 2 && count > 0).then_some(Reaction {
            emoji,
            count,
            names: known,
        })
    };
    all.into_iter().take(MOST).filter_map(one).collect()
}
