//! A message as a record: what it says, where it is here, and where it is on
//! the server.

use crate::address;
use crate::net::imap::Got;
use crate::work::Set;
use nbk_driver::{Fields, Record, Time, Value, json};
use nbk_formats::mail::{Mail, Part};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// An ID that always comes out the same for the same parts.
pub(crate) fn id(prefix: &str, parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    let digits = b"abcdefghijklmnopqrstuvwxyz234567";
    let hash = hash.finalize();
    let bits = hash.iter().take(20).map(|b| digits[usize::from(b & 31)]);
    prefix.chars().chain(bits.map(char::from)).collect()
}

/// The ID of a message comes from what never changes about it. So it is the same
/// after it was moved, after the server renumbered everything, and after the
/// account was connected again, and links to it keep working.
///
/// Two different messages without a message ID can say the same in all of these,
/// if a program wrote them in the same second. Their size tells them apart.
pub(crate) fn id_of(mail: &Mail, bytes: u64) -> String {
    let from = mail.from.first().map(|p| p.address.to_lowercase());
    let sent = mail.sent.map(|s| s.at.to_string());
    let size = format!("no ID, {bytes} bytes");
    id(
        "m",
        &[
            mail.id.as_deref().unwrap_or(&size),
            &sent.unwrap_or_default(),
            &from.unwrap_or_default(),
            &mail.subject,
        ],
    )
}

/// How a message is marked and where it is, on one side.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Side {
    pub unread: bool,
    pub starred: bool,
    pub answered: bool,
    pub forwarded: bool,
    pub folders: BTreeSet<String>,
    pub labels: BTreeSet<String>,
}

/// What is known about the folders of an account.
#[derive(Debug, Clone, Default)]
pub(crate) struct Folders {
    pub gmail: bool,
    /// The ID of each label, by its name on the server.
    pub labels: BTreeMap<String, String>,
}

/// A message's places on the server, with its flags there: `inbox.1001:7` is
/// number 7 in the inbox, as numbered since 1001.
pub(crate) type There = BTreeMap<String, String>;

pub(crate) fn place(folder: &str, validity: u32, uid: u32) -> String {
    format!("{folder}.{validity}:{uid}")
}

/// Takes a place apart: the folder, its validity, and the number, which is 0 if
/// the server has not said it yet.
pub(crate) fn read_place(place: &str) -> Option<(&str, u32, u32)> {
    let (folder, rest) = place.split_once('.')?;
    let (validity, uid) = rest.split_once(':')?;
    Some((folder, validity.parse().ok()?, uid.parse().ok()?))
}

/// Flags and labels in one line. A label gets a `=` in front.
pub(crate) fn marks(flags: &[String], labels: &[String]) -> String {
    let labels = labels
        .iter()
        .map(|l| format!("={}", l.replace('%', "%25").replace(' ', "%20")));
    let mut all: Vec<_> = flags.iter().cloned().chain(labels).collect();
    all.sort();
    all.dedup();
    all.join(" ")
}

pub(crate) fn there(message: &Record) -> There {
    let all = message.fields.get("there").and_then(Value::as_object);
    let one = |(k, v): (&String, &Value)| Some((k.clone(), v.as_str()?.to_owned()));
    all.into_iter().flatten().filter_map(one).collect()
}

pub(crate) fn set_there(message: &mut Record, there: &There) {
    message.set("there", (!there.is_empty()).then(|| json!(there)));
}

impl Side {
    /// The side of the server.
    pub fn there(there: &There, folders: &Folders) -> Self {
        let mut out = Self::default();
        for (place, marks) in there {
            let Some((folder, _, _)) = read_place(place) else {
                continue;
            };
            let words: Vec<&str> = marks.split(' ').collect();
            let has = |flag: &str| words.iter().any(|w| w.eq_ignore_ascii_case(flag));
            if has("\\Deleted") {
                // Waiting to be cleaned up, and gone as far as people care.
                continue;
            }
            out.unread |= !has("\\Seen");
            out.starred |= has("\\Flagged") || has("=\\Starred");
            out.answered |= has("\\Answered");
            out.forwarded |= has("$Forwarded");
            let mut inside = BTreeSet::new();
            for word in &words {
                let label = match word.strip_prefix('=') {
                    Some(label) => label.replace("%20", " ").replace("%25", "%"),
                    None if folders.gmail => continue,
                    None => (*word).to_owned(),
                };
                match label.as_str() {
                    "\\Inbox" => drop(inside.insert("inbox")),
                    "\\Sent" => drop(inside.insert("sent")),
                    "\\Draft" => drop(inside.insert("drafts")),
                    _ => out.labels.extend(folders.labels.get(&label).cloned()),
                }
            }
            if folders.gmail && folder == "archive" && !inside.is_empty() {
                out.folders.extend(inside.into_iter().map(str::to_owned));
            } else {
                out.folders.insert(folder.to_owned());
            }
        }
        out
    }

    /// Our side.
    pub fn here(message: &Record) -> Self {
        let set = |field: &str| {
            let all = message.texts(field).into_iter();
            all.map(str::to_owned).collect()
        };
        Self {
            unread: message.yes("unread"),
            starred: message.yes("starred"),
            answered: message.yes("answered"),
            forwarded: message.yes("forwarded"),
            folders: set("folders"),
            labels: set("labels"),
        }
    }

    /// On Gmail the archive is where a message is if it is nowhere else.
    pub fn tidy(mut self, folders: &Folders) -> Self {
        let elsewhere = ["inbox", "sent", "drafts"];
        if folders.gmail && elsewhere.iter().any(|f| self.folders.contains(*f)) {
            self.folders.remove("archive");
        }
        self
    }

    pub fn write(&self, message: &mut Record) {
        message.flag("unread", self.unread);
        message.flag("starred", self.starred);
        message.flag("answered", self.answered);
        message.flag("forwarded", self.forwarded);
        for (field, set) in [("folders", &self.folders), ("labels", &self.labels)] {
            let all: Vec<_> = set.iter().cloned().collect();
            message.set(field, (!all.is_empty()).then_some(all));
        }
    }

    /// Brings in what changed on the server from `before` to `now`, and leaves
    /// alone what only changed here. Each flag, folder and label counts by
    /// itself, so there is nothing to argue about: if both sides changed the
    /// same one, they agree.
    pub fn follow(&mut self, before: &Self, now: &Self) {
        let one = |mine: &mut bool, before: bool, now: bool| {
            if before != now {
                *mine = now;
            }
        };
        one(&mut self.unread, before.unread, now.unread);
        one(&mut self.starred, before.starred, now.starred);
        one(&mut self.answered, before.answered, now.answered);
        one(&mut self.forwarded, before.forwarded, now.forwarded);
        let set = |mine: &mut BTreeSet<String>, before: &BTreeSet<_>, now: &BTreeSet<_>| {
            mine.retain(|one| !before.contains(one) || now.contains(one));
            mine.extend(now.difference(before).cloned());
        };
        set(&mut self.folders, &before.folders, &now.folders);
        set(&mut self.labels, &before.labels, &now.labels);
    }
}

/// Changes what the server says about a message, and lets our side follow.
pub(crate) fn heard(message: &mut Record, now: &There, folders: &Folders) {
    let before = Side::there(&there(message), folders);
    let mut ours = Side::here(message).tidy(folders);
    ours.follow(&before, &Side::there(now, folders));
    ours.write(message);
    set_there(message, now);
}

/// Longer lists of addresses and files are cut. The whole message still has
/// them, and every list and every device holds this record.
const MANY: usize = 200;
/// No real address or message ID is longer, in bytes.
const LONG: usize = 500;

/// A new record for a message, from its headers.
pub(crate) fn from_head(mail: &Mail, got: &Got, now: Time) -> Record {
    let mut out = Record::new("message", id_of(mail, got.size));
    // A server can say anything. A message from next year would stay on top.
    let sent = mail.sent.map(|s| s.at);
    let at = got.at.or(sent).unwrap_or(now).clamp(0, now + 60_000);
    out.set("at", Some(at));
    out.set("sent", sent);
    out.set("bytes", Some(got.size));
    head(&mut out, mail);
    out
}

/// Everything the headers say.
pub(crate) fn head(out: &mut Record, mail: &Mail) {
    let some = |text: &str| Some(cut(text, 1000)).filter(|t| !t.is_empty());
    let from = mail.from.first().cloned().unwrap_or_default();
    out.set("from", some(&from.address));
    out.set("name", some(&address::short(&from)));
    out.set("subject", some(&mail.subject));
    out.set("mid", some(mail.id.as_deref().unwrap_or_default()));
    let lists = [
        ("to", &mail.to),
        ("cc", &mail.cc),
        ("bcc", &mail.bcc),
        ("reply_to", &mail.reply_to),
    ];
    for (field, people) in lists {
        let real = people.iter().filter(|p| p.address.len() <= LONG);
        let short = real.take(MANY).map(|p| {
            address::write(&nbk_formats::mail::Person {
                name: p.name.as_deref().map(|n| cut(n, 200)),
                address: p.address.clone(),
            })
        });
        let all: Vec<_> = short.collect();
        out.set(field, (!all.is_empty()).then_some(all));
    }
    let mut refs: Vec<_> = mail.references.iter().chain(&mail.in_reply_to).collect();
    refs.retain(|r| r.len() <= LONG);
    refs.dedup();
    // The first says which conversation it is, and the last what it answers.
    if refs.len() > 20 {
        refs.drain(1..refs.len() - 19);
    }
    out.set("refs", (!refs.is_empty()).then(|| json!(refs)));
    let says = |name: &str, what: &[&str]| {
        let value = mail.header(name).unwrap_or_default().to_lowercase();
        what.iter().any(|w| value.contains(w))
    };
    let bulk = mail.header("List-Id").is_some()
        || mail.header("List-Unsubscribe").is_some()
        || says("Precedence", &["bulk", "list", "junk"])
        || says("Auto-Submitted", &["auto-"]);
    out.flag("bulk", bulk);
}

/// Everything that only the whole message says.
pub(crate) fn fill(out: &mut Record, mail: &Mail) {
    out.set("start", Some(start(&mail.text)).filter(|t| !t.is_empty()));
    let files: Vec<_> = mail
        .attachments()
        // An invitation is shown as one, and not as a file.
        .filter(|p| p.name.is_some() || p.media != "text/calendar")
        .take(MANY)
        .map(|p| {
            json!({
                "index": p.index,
                "name": file_name(p),
                "media": cut(&p.media, 200),
                "bytes": p.bytes,
            })
        })
        .collect();
    out.set("files", (!files.is_empty()).then_some(files));
    let invites = mail.parts.iter().any(|p| p.media == "text/calendar");
    out.flag("invites", invites);
}

/// What to call a part when it is saved as a file.
pub(crate) fn file_name(part: &Part) -> String {
    match (&part.name, part.media.as_str()) {
        (Some(name), _) => name.clone(),
        (None, "text/calendar") => "invite.ics".into(),
        (None, _) => "file".into(),
    }
}

/// The first words of a text, without what it quotes and without the invisible
/// padding that newsletters put there.
fn start(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('>') || line.starts_with("--") && line.len() < 4 {
            continue;
        }
        for word in line.split_whitespace() {
            let shown = |c: &char| {
                !c.is_control()
                    && !matches!(c, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            };
            let word: String = word.chars().filter(shown).collect();
            if word.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&word);
        }
        if out.len() > 200 {
            break;
        }
    }
    cut(&out, 200)
}

/// At most this many bytes, and never half a letter.
pub(crate) fn cut(text: &str, most: usize) -> String {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim().to_owned()
}

/// The files a message came with.
pub(crate) fn files(message: &Record) -> Vec<Fields> {
    let all = message.fields.get("files").and_then(Value::as_array);
    let all = all.into_iter().flatten();
    all.filter_map(|f| f.as_object().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(flags: &str, folders: &[&str]) -> Side {
        Side {
            unread: flags.contains('u'),
            starred: flags.contains('s'),
            folders: folders.iter().map(|f| (*f).to_owned()).collect(),
            ..Side::default()
        }
    }

    #[test]
    fn both_sides_changed() {
        // Read on the phone, starred and archived here.
        let mut ours = side("us", &["archive"]);
        ours.follow(&side("u", &["inbox"]), &side("", &["inbox"]));
        assert_eq!(ours, side("s", &["archive"]));
        // Moved to the trash on the phone. Nothing changed here.
        let mut ours = side("u", &["inbox"]);
        ours.follow(&side("u", &["inbox"]), &side("u", &["trash"]));
        assert_eq!(ours, side("u", &["trash"]));
        // The same thing on both sides.
        let mut ours = side("", &["archive"]);
        ours.follow(&side("u", &["inbox"]), &side("", &["archive"]));
        assert_eq!(ours, side("", &["archive"]));
    }

    #[test]
    fn gmail_has_labels_for_folders() {
        let folders = Folders {
            gmail: true,
            labels: [("Big trip".to_owned(), "l1".to_owned())].into(),
        };
        let read = |labels: &[&str]| {
            let labels: Vec<_> = labels.iter().map(|l| (*l).to_owned()).collect();
            let marks = marks(&["\\Seen".into()], &labels);
            Side::there(&[("archive.5:1".to_owned(), marks)].into(), &folders)
        };
        assert_eq!(read(&["\\Inbox", "\\Important"]), side("", &["inbox"]));
        assert_eq!(read(&[]), side("", &["archive"]));
        assert_eq!(read(&["\\Inbox", "\\Sent"]).folders.len(), 2);
        let trip = read(&["Big trip"]);
        assert_eq!(trip.labels, ["l1".to_owned()].into());
        assert_eq!(trip.folders, ["archive".to_owned()].into());
    }

    #[test]
    fn the_first_words() {
        let text = "\u{200b}\u{34f} \u{200b}\n> old\nHello   there,\n\nsee you\u{ad} at 9\n";
        assert_eq!(start(text), "Hello there, see you at 9");
        assert!(start(&"ü".repeat(500)).len() <= 200);
    }

    #[test]
    fn places() {
        assert_eq!(read_place(&place("inbox", 3, 7)), Some(("inbox", 3, 7)));
        assert_eq!(read_place("inbox"), None);
        assert_eq!(id("m", &["ab", "c"]).len(), 21);
        assert_ne!(id("m", &["ab", "c"]), id("m", &["a", "bc"]));
    }
}
