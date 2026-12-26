//! Google Chat: a folder for each conversation, with `messages.json`,
//! `group_info.json` and the files that were sent.

use super::super::bits::{Bit, json};
use super::super::slack::{Message, Reaction};
use super::super::words::{Names, markdown};
use super::super::{one_line, plain};
use crate::{Result, safe_name};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// The largest conversation. That is a million messages and more.
const LARGEST: u64 = 480 << 20;
const SMALL: u64 = 16 << 20;
const WHAT: &str = "a conversation of Google Chat";

/// Who and what a conversation is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Group {
    /// Its name. A direct message has none.
    pub name: String,
    /// Who is in it, by name and address.
    pub people: Vec<(String, String)>,
}

/// Some of what was said, in order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Said {
    /// The messages. `ts` is the ID that Google gave each one.
    pub messages: Vec<Message>,
    /// The files that were sent with them, by the number of the message: what each
    /// was called, and what it is called in the archive.
    pub files: Vec<(usize, String, String)>,
    /// How many there are in all.
    pub total: usize,
    /// How many have no date that can be read. They have that of the one before.
    pub undated: u64,
}

/// Something that may be missing, or `null`, or of another kind than expected. One
/// odd thing costs only itself.
fn soft<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    from: D,
) -> std::result::Result<T, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPerson {
    #[serde(deserialize_with = "soft")]
    name: String,
    #[serde(deserialize_with = "soft")]
    email: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGroup {
    #[serde(deserialize_with = "soft")]
    name: String,
    members: Vec<RawPerson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawUser {
    user: Option<RawPerson>,
}

#[derive(Deserialize)]
struct RawAll {
    messages: Vec<serde_json::Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawMessage {
    #[serde(deserialize_with = "soft")]
    message_id: String,
    #[serde(deserialize_with = "soft")]
    topic_id: String,
    #[serde(deserialize_with = "soft")]
    creator: RawPerson,
    #[serde(deserialize_with = "soft")]
    created_date: String,
    #[serde(deserialize_with = "soft")]
    updated_date: String,
    #[serde(deserialize_with = "soft")]
    text: String,
    #[serde(deserialize_with = "soft")]
    reactions: Vec<RawReaction>,
    #[serde(deserialize_with = "soft")]
    attached_files: Vec<RawFile>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawReaction {
    emoji: RawEmoji,
    reactor_emails: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawEmoji {
    unicode: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawFile {
    #[serde(deserialize_with = "soft")]
    original_name: String,
    #[serde(deserialize_with = "soft")]
    export_name: String,
}

/// Reads `group_info.json`.
pub fn group(given: &[u8], bit: &Bit) -> Result<Group> {
    let raw: RawGroup = json(given, bit, SMALL, WHAT)?;
    let people = raw.members.iter();
    Ok(Group {
        name: one_line(&raw.name),
        people: people
            .map(|one| (one_line(&one.name), one.email.trim().to_ascii_lowercase()))
            .collect(),
    })
}

/// Whose export it is, from `user_info.json`: their address.
pub fn owner(given: &[u8], bit: &Bit) -> Result<String> {
    let raw: RawUser = json(given, bit, SMALL, WHAT)?;
    let user = raw.user.unwrap_or_default();
    Ok(user.email.trim().to_ascii_lowercase())
}

/// `Tuesday, September 15, 2020 at 11:19:21 PM UTC`. Google writes these in English
/// in every language we know of.
fn date(text: &str) -> Option<i64> {
    let text = text.replace(['\u{202f}', '\u{a0}'], " ");
    let text = text.trim().strip_suffix("UTC")?.trim_end();
    let (_, text) = text.split_once(", ")?;
    let read = ["%B %d, %Y at %I:%M:%S %p", "%d %B %Y at %H:%M:%S"];
    let read = read
        .iter()
        .find_map(|how| DateTime::strptime(how, text).ok());
    let at = TimeZone::UTC.to_timestamp(read?).ok()?;
    Some(at.as_millisecond())
}

/// Reads `most` of the messages, after leaving out the first `from`.
pub fn messages(given: &[u8], bit: &Bit, from: usize, most: usize) -> Result<Said> {
    let raw: RawAll = json(given, bit, LARGEST, WHAT)?;
    let mut out = Said {
        total: raw.messages.len(),
        ..Said::default()
    };
    // The first message of a topic is what the others answer.
    let mut first: BTreeMap<String, String> = BTreeMap::new();
    let mut before = 0;
    let names = Names::default();
    for (n, value) in raw.messages.into_iter().enumerate() {
        if n >= from.saturating_add(most) {
            break;
        }
        let one: RawMessage = serde_json::from_value(value).unwrap_or_default();
        let id = match one.message_id.as_str() {
            "" => format!("number {n}"),
            id => id.to_owned(),
        };
        let at = date(&one.created_date);
        let thread = match one.topic_id.as_str() {
            "" => None,
            topic => first.get(topic).cloned().or_else(|| {
                first.insert(topic.to_owned(), id.clone());
                None
            }),
        };
        before = at.unwrap_or(before);
        if n < from {
            continue;
        }
        out.undated += u64::from(at.is_none());
        let text = plain(&one.text);
        let text = text.replace('&', "&amp;");
        let text = text.replace('<', "&lt;").replace('>', "&gt;");
        let files = one.attached_files.into_iter();
        out.files.extend(files.filter_map(|file| {
            let kept = safe_name(&file.export_name)?;
            let name = one_line(&file.original_name);
            let name = if name.is_empty() { kept.clone() } else { name };
            Some((out.messages.len(), name, kept))
        }));
        let name = one_line(&one.creator.name);
        let reactions = one.reactions.into_iter().take(50);
        out.messages.push(Message {
            ts: id,
            at: before,
            name: if name.is_empty() {
                "Somebody".into()
            } else {
                name
            },
            text: markdown(&text, &names),
            thread,
            edited: date(&one.updated_date),
            reactions: reactions
                .map(|one| Reaction {
                    emoji: one_line(&one.emoji.unicode),
                    count: one.reactor_emails.len() as u64,
                    // Only addresses are known, and those are nobody's business.
                    names: vec![],
                })
                .filter(|one| !one.emoji.is_empty() && one.count > 0)
                .collect(),
            ..Message::default()
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_of_google_chat() {
        let at = |text: &str| date(text);
        assert_eq!(
            at("Tuesday, September 15, 2020 at 11:19:21\u{202f}PM UTC"),
            Some(1_600_211_961_000)
        );
        assert_eq!(
            at("Tuesday, 15 September 2020 at 23:19:21 UTC"),
            Some(1_600_211_961_000)
        );
        for not in [
            "",
            "yesterday",
            "Tuesday, September 15, 2020 at 11:19:21 PM CET",
        ] {
            assert_eq!(at(not), None, "{not}");
        }
    }
}
