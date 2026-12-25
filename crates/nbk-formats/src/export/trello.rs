//! What Trello gives a member of a board: the whole board as one JSON file, with
//! the names of the fields from its REST API.
//!
//! Only the newest 1,000 things that happened are in it, so older comments are
//! missing. Trello says so itself. Attachments are links.

use super::words::{address, bracketed, outside};
use super::{one_line, plain, unpointed};
use crate::source::ReadSeek;
use crate::{Error, Result};
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{BufReader, SeekFrom};
use std::marker::PhantomData;

/// How many things that happened a file has at most.
const HAPPENED: u64 = 1000;

/// A board.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Board {
    /// Its name.
    pub name: String,
    /// What it is about, in Markdown.
    pub about: String,
    /// Its lists, from left to right. Also archived ones that have cards.
    pub lists: Vec<List>,
    /// Its labels that have a name or are used.
    pub labels: Vec<Label>,
    /// Everybody who is on a card, by name.
    pub people: Vec<String>,
    /// Fields that people added.
    pub fields: Vec<Field>,
    /// Its cards, list by list and from top to bottom.
    pub cards: Vec<Card>,
    /// Older comments are missing in the file.
    pub cut: bool,
    /// Cards that make no sense, such as one in no list.
    pub broken: u64,
}

/// A list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct List {
    /// Its name. No two are the same.
    pub name: String,
    /// It was put away.
    pub archived: bool,
}

/// A label.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Label {
    /// Its name, or its color if it has none. No two are the same.
    pub name: String,
    /// The word Trello has for its color, such as `green_dark`.
    pub color: String,
}

/// A field that people added.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Field {
    /// Its name. No two are the same.
    pub name: String,
    /// What it holds.
    pub holds: Holds,
    /// What can be chosen.
    pub options: Vec<Label>,
}

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// Text.
    #[default]
    Text,
    /// A number.
    Number,
    /// A moment.
    Date,
    /// Yes or no.
    Checkbox,
    /// One of several.
    Choice,
}

/// A value of a field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    /// Yes or no.
    Yes(bool),
    /// A number.
    Number(f64),
    /// Text, a moment, or the name of what was chosen.
    Text(String),
}

/// A card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Card {
    /// Trello's ID.
    pub id: String,
    /// The short ID in its address.
    pub short: String,
    /// Its title.
    pub name: String,
    /// What is written on it, in Markdown.
    pub text: String,
    /// The place of its list in [`Board::lists`].
    pub list: usize,
    /// It was put away.
    pub archived: bool,
    /// The places of its labels in [`Board::labels`].
    pub labels: Vec<usize>,
    /// The places of its people in [`Board::people`].
    pub people: Vec<usize>,
    /// When work on it starts, as Trello writes it.
    pub start: Option<String>,
    /// When it is due, as Trello writes it.
    pub due: Option<String>,
    /// Somebody ticked the date.
    pub done: bool,
    /// When it was made, in milliseconds since 1970.
    pub made: Option<i64>,
    /// Its checklists.
    pub checklists: Vec<Checklist>,
    /// What is attached, as links.
    pub links: Vec<Link>,
    /// Values by the place of their field in [`Board::fields`].
    pub values: Vec<(usize, Value)>,
    /// What people said, the first first.
    pub comments: Vec<Comment>,
}

impl Card {
    /// Everything that is written on it as one page of Markdown: the text, the
    /// checklists and what is attached.
    pub fn page(&self) -> String {
        let mut parts = Vec::new();
        if !self.text.is_empty() {
            parts.push(self.text.clone());
        }
        for list in self.checklists.iter().filter(|list| !list.items.is_empty()) {
            let name = match list.name.as_str() {
                "" => "Checklist",
                name => name,
            };
            let item = |(item, done): &(String, bool)| {
                format!("- [{}] {item}", if *done { "x" } else { " " })
            };
            let items: Vec<_> = list.items.iter().map(item).collect();
            parts.push(format!("### {}\n\n{}", bracketed(name), items.join("\n")));
        }
        if !self.links.is_empty() {
            let link = |link: &Link| format!("- [{}](<{}>)", bracketed(&link.name), link.to);
            let links: Vec<_> = self.links.iter().map(link).collect();
            parts.push(format!("### Attached in Trello\n\n{}", links.join("\n")));
        }
        parts.join("\n\n")
    }
}

/// A checklist.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Checklist {
    /// Its name.
    pub name: String,
    /// What is on it, and whether that is done.
    pub items: Vec<(String, bool)>,
}

/// Something that is attached.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Link {
    /// Its name.
    pub name: String,
    /// Where it is.
    pub to: String,
    /// It is a file at Trello, and not a page somewhere else.
    pub file: bool,
}

/// Something somebody said.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Comment {
    /// Who. A name, and nothing more is known.
    pub name: String,
    /// When, in milliseconds since 1970.
    pub at: Option<i64>,
    /// What, in Markdown.
    pub text: String,
}

/// Enough to know one, without keeping any of it.
#[derive(Deserialize)]
#[allow(dead_code, reason = "they only have to be there")]
struct Shape {
    id: String,
    name: String,
    cards: Vec<IgnoredAny>,
    lists: Vec<IgnoredAny>,
}

pub(super) fn is_one(mut file: impl ReadSeek) -> bool {
    let start = file.seek(SeekFrom::Start(0)).is_ok();
    start && serde_json::from_reader::<_, Shape>(BufReader::new(file)).is_ok()
}

/// A field can be missing or null, and one that is something else counts as
/// missing. So one odd card does not cost the board.
fn soft<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    from: D,
) -> std::result::Result<T, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The same for a list: what makes no sense in it is left out. One entry is in
/// memory at a time, because a list can be nearly the whole file.
fn softly<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    from: D,
) -> std::result::Result<Vec<T>, D::Error> {
    from.deserialize_any(Softly(PhantomData))
}

struct Softly<T>(PhantomData<T>);

impl<'de, T: serde::de::DeserializeOwned> Visitor<'de> for Softly<T> {
    type Value = Vec<T>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> std::result::Result<Vec<T>, A::Error> {
        let mut out = Vec::new();
        while let Some(one) = all.next_element::<serde_json::Value>()? {
            out.extend(serde_json::from_value(one).ok());
        }
        Ok(out)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut all: A) -> std::result::Result<Vec<T>, A::Error> {
        while all.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Vec::new())
    }
    fn visit_unit<E>(self) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
    fn visit_bool<E>(self, _: bool) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
    fn visit_i64<E>(self, _: i64) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
    fn visit_u64<E>(self, _: u64) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
    fn visit_f64<E>(self, _: f64) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
    fn visit_str<E>(self, _: &str) -> std::result::Result<Vec<T>, E> {
        Ok(Vec::new())
    }
}

#[derive(Deserialize)]
struct RawBoard {
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    desc: String,
    #[serde(default, deserialize_with = "softly")]
    lists: Vec<RawList>,
    #[serde(default, deserialize_with = "softly")]
    labels: Vec<RawLabel>,
    #[serde(default, deserialize_with = "softly")]
    members: Vec<RawMember>,
    #[serde(default, deserialize_with = "softly")]
    cards: Vec<RawCard>,
    #[serde(default, deserialize_with = "softly")]
    checklists: Vec<RawChecklist>,
    #[serde(default, rename = "customFields", deserialize_with = "softly")]
    fields: Vec<RawField>,
    #[serde(default, deserialize_with = "softly")]
    actions: Vec<RawAction>,
}

#[derive(Deserialize)]
struct RawList {
    id: String,
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    closed: bool,
    #[serde(default, deserialize_with = "soft")]
    pos: f64,
}

#[derive(Deserialize)]
struct RawLabel {
    id: String,
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    color: String,
}

#[derive(Deserialize)]
struct RawMember {
    id: String,
    #[serde(default, rename = "fullName", deserialize_with = "soft")]
    full_name: String,
    #[serde(default, deserialize_with = "soft")]
    username: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCard {
    id: String,
    #[serde(default, deserialize_with = "soft")]
    short_link: String,
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    desc: String,
    #[serde(default, deserialize_with = "soft")]
    closed: bool,
    #[serde(default, deserialize_with = "soft")]
    pos: f64,
    #[serde(default, deserialize_with = "soft")]
    id_list: String,
    #[serde(default, deserialize_with = "softly")]
    id_labels: Vec<String>,
    #[serde(default, deserialize_with = "softly")]
    id_members: Vec<String>,
    #[serde(default, deserialize_with = "soft")]
    start: Option<String>,
    #[serde(default, deserialize_with = "soft")]
    due: Option<String>,
    #[serde(default, deserialize_with = "soft")]
    due_complete: bool,
    #[serde(default, deserialize_with = "softly")]
    attachments: Vec<RawAttachment>,
    #[serde(default, deserialize_with = "softly")]
    custom_field_items: Vec<RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAttachment {
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    url: String,
    #[serde(default, deserialize_with = "soft")]
    is_upload: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawChecklist {
    #[serde(default, deserialize_with = "soft")]
    id_card: String,
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    pos: f64,
    #[serde(default, deserialize_with = "softly")]
    check_items: Vec<RawItem>,
}

#[derive(Deserialize)]
struct RawItem {
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, deserialize_with = "soft")]
    state: String,
    #[serde(default, deserialize_with = "soft")]
    pos: f64,
}

#[derive(Deserialize)]
struct RawField {
    id: String,
    #[serde(default, deserialize_with = "soft")]
    name: String,
    #[serde(default, rename = "type", deserialize_with = "soft")]
    holds: String,
    #[serde(default, deserialize_with = "softly")]
    options: Vec<RawOption>,
}

#[derive(Deserialize)]
struct RawOption {
    id: String,
    #[serde(default, deserialize_with = "soft")]
    value: RawOptionText,
    #[serde(default, deserialize_with = "soft")]
    color: String,
}

#[derive(Deserialize, Default)]
struct RawOptionText {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawValue {
    id_custom_field: String,
    #[serde(default, deserialize_with = "soft")]
    id_value: Option<String>,
    #[serde(default, deserialize_with = "soft")]
    value: RawContents,
}

/// Trello writes every one of these as text.
#[derive(Deserialize, Default)]
struct RawContents {
    text: Option<String>,
    number: Option<String>,
    date: Option<String>,
    checked: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAction {
    #[serde(default, rename = "type", deserialize_with = "soft")]
    kind: String,
    #[serde(default, deserialize_with = "soft")]
    date: String,
    #[serde(default, deserialize_with = "soft")]
    data: RawData,
    #[serde(default, deserialize_with = "soft")]
    member_creator: Option<RawMember>,
}

#[derive(Deserialize, Default)]
struct RawData {
    #[serde(default)]
    text: String,
    #[serde(default)]
    card: Option<RawId>,
}

#[derive(Deserialize)]
struct RawId {
    id: String,
}

/// Names that are all different, as `Review`, `Review 2`.
#[derive(Default)]
struct Different(BTreeSet<String>);

impl Different {
    fn name(&mut self, name: &str, otherwise: &str) -> String {
        // Our tables use braces in formulas.
        let name = one_line(&name.replace(['{', '}'], ""));
        let name = if name.is_empty() {
            otherwise.to_owned()
        } else {
            name
        };
        let mut out = name.clone();
        let mut n = 2;
        while !self.0.insert(out.to_lowercase()) {
            out = format!("{name} {n}");
            n += 1;
        }
        out
    }
}

fn by_place<T>(all: &mut [T], pos: impl Fn(&T) -> f64) {
    all.sort_by(|a, b| pos(a).total_cmp(&pos(b)));
}

/// Reads a board.
pub fn read(mut file: impl ReadSeek) -> Result<Board> {
    file.seek(SeekFrom::Start(0))?;
    let raw: RawBoard =
        serde_json::from_reader(BufReader::new(file)).map_err(|e| match e.is_eof() {
            true => Error::damaged("it stops halfway"),
            false => Error::not_that("a Trello board"),
        })?;
    if raw.lists.is_empty() && raw.cards.is_empty() {
        return Err(Error::not_that("a Trello board"));
    }
    let mut out = Board {
        name: one_line(&raw.name),
        about: outside(&raw.desc),
        cut: raw.actions.len() as u64 >= HAPPENED,
        ..Board::default()
    };

    let mut lists = raw.lists;
    by_place(&mut lists, |list| list.pos);
    let used: BTreeSet<_> = raw.cards.iter().map(|card| card.id_list.clone()).collect();
    lists.retain(|list| !list.closed || used.contains(&list.id));
    let (mut at_list, mut names) = (BTreeMap::new(), Different::default());
    for list in lists {
        at_list.entry(list.id).or_insert(out.lists.len());
        out.lists.push(List {
            name: names.name(&list.name, "List"),
            archived: list.closed,
        });
    }

    let used: BTreeSet<_> = raw
        .cards
        .iter()
        .flat_map(|card| card.id_labels.iter().cloned())
        .collect();
    let (mut at_label, mut names) = (BTreeMap::new(), Different::default());
    for label in raw.labels {
        if label.name.trim().is_empty() && !used.contains(&label.id) {
            continue;
        }
        let color = one_line(&label.color);
        // `green_dark` is Green to people.
        let mut word = color.split('_').next().unwrap_or_default().chars();
        let otherwise = match word.next() {
            None => "Label".to_owned(),
            Some(first) => first.to_uppercase().chain(word).collect(),
        };
        at_label.entry(label.id).or_insert(out.labels.len());
        out.labels.push(Label {
            name: names.name(&label.name, &otherwise),
            color,
        });
    }

    let people: BTreeMap<String, String> = raw
        .members
        .into_iter()
        .map(|member| (member.id.clone(), called(&member)))
        .collect();

    let (mut at_field, mut names) = (BTreeMap::new(), Different::default());
    let mut choices = BTreeMap::new();
    for field in raw.fields {
        let mut options = Different::default();
        let mut all = Vec::new();
        for option in field.options {
            let name = options.name(&option.value.text, "Choice");
            choices.insert(option.id, name.clone());
            all.push(Label {
                name,
                color: one_line(&option.color),
            });
        }
        at_field.entry(field.id).or_insert(out.fields.len());
        out.fields.push(Field {
            name: names.name(&field.name, "Field"),
            holds: match field.holds.as_str() {
                "number" => Holds::Number,
                "date" => Holds::Date,
                "checkbox" => Holds::Checkbox,
                "list" => Holds::Choice,
                _ => Holds::Text,
            },
            options: all,
        });
    }

    let mut checklists: BTreeMap<String, Vec<RawChecklist>> = BTreeMap::new();
    for list in raw.checklists {
        checklists
            .entry(list.id_card.clone())
            .or_default()
            .push(list);
    }
    let mut comments: BTreeMap<String, Vec<Comment>> = BTreeMap::new();
    for action in raw.actions {
        if let ("commentCard", Some(card)) = (action.kind.as_str(), action.data.card) {
            let text = outside(&action.data.text);
            if !text.is_empty() {
                comments.entry(card.id).or_default().push(Comment {
                    name: action
                        .member_creator
                        .map_or_else(|| "Somebody".into(), |member| called(&member)),
                    at: moment(&action.date),
                    text,
                });
            }
        }
    }

    let mut cards = raw.cards;
    let mut seen = BTreeSet::new();
    let before = cards.len();
    cards.retain(|card| at_list.contains_key(&card.id_list) && seen.insert(card.id.clone()));
    out.broken = (before - cards.len()) as u64;
    by_place(&mut cards, |card| card.pos);
    cards.sort_by_key(|card| at_list[&card.id_list]);
    for card in cards {
        let list = at_list[&card.id_list];
        let places = |ids: &[String], known: &BTreeMap<String, usize>| {
            let mut all: Vec<usize> = ids.iter().filter_map(|id| known.get(id).copied()).collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let mut on = Vec::new();
        for id in &card.id_members {
            let name = people.get(id).cloned();
            let name = name.unwrap_or_else(|| "Somebody".into());
            let known = out.people.iter().position(|known| *known == name);
            let at = known.unwrap_or_else(|| {
                out.people.push(name);
                out.people.len() - 1
            });
            if !on.contains(&at) {
                on.push(at);
            }
        }
        let mut lists = checklists.remove(&card.id).unwrap_or_default();
        by_place(&mut lists, |list| list.pos);
        // The newest comes first in the file.
        let mut said = comments.remove(&card.id).unwrap_or_default();
        said.reverse();
        said.sort_by_key(|comment| comment.at);
        let name = one_line(&card.name);
        let long = plain(&card.name).trim().chars().count() > name.chars().count();
        let text = match long {
            // Nothing of a title is lost only because it is long.
            true => outside(&format!("{}\n\n{}", card.name, card.desc)),
            false => outside(&card.desc),
        };
        out.cards.push(Card {
            made: made(&card.id),
            short: one_line(&card.short_link),
            name: match name.is_empty() {
                true => "Card without a name".into(),
                false => name,
            },
            text,
            list,
            archived: card.closed || out.lists[list].archived,
            labels: places(&card.id_labels, &at_label),
            people: on,
            start: card.start.filter(|at| moment(at).is_some()),
            due: card.due.filter(|at| moment(at).is_some()),
            done: card.due_complete,
            checklists: lists.into_iter().map(checklist).collect(),
            links: card.attachments.into_iter().filter_map(attached).collect(),
            values: values(card.custom_field_items, &at_field, &choices, &out.fields),
            comments: said,
            id: card.id,
        });
    }
    Ok(out)
}

impl Comment {
    /// The comment with who said it and when, as Markdown. It is written here by
    /// somebody else, so it says whose words these are.
    pub fn page(&self) -> String {
        let day = self
            .at
            .and_then(|at| jiff::Timestamp::from_millisecond(at).ok());
        let day = day.map(|at| at.strftime(", %-d %B %Y").to_string());
        let name = super::as_text(&self.name);
        format!(
            "**{name}** in Trello{}:\n\n{}",
            day.unwrap_or_default(),
            self.text
        )
    }
}

fn called(member: &RawMember) -> String {
    let full = one_line(&member.full_name);
    let short = one_line(&member.username);
    [full, short, "Somebody".into()]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default()
}

fn checklist(mut raw: RawChecklist) -> Checklist {
    by_place(&mut raw.check_items, |item| item.pos);
    let item = |item: RawItem| {
        let name = outside(&item.name.replace(['\n', '\r'], " "));
        (!name.is_empty()).then_some((name, item.state == "complete"))
    };
    Checklist {
        name: one_line(&raw.name),
        items: raw.check_items.into_iter().filter_map(item).collect(),
    }
}

fn attached(raw: RawAttachment) -> Option<Link> {
    let to = address(&raw.url)?;
    let name = one_line(&raw.name);
    Some(Link {
        name: if name.is_empty() { one_line(&to) } else { name },
        to,
        file: raw.is_upload,
    })
}

fn values(
    raw: Vec<RawValue>,
    at: &BTreeMap<String, usize>,
    choices: &BTreeMap<String, String>,
    fields: &[Field],
) -> Vec<(usize, Value)> {
    let one = |raw: RawValue| {
        let at = *at.get(&raw.id_custom_field)?;
        let value = match fields[at].holds {
            Holds::Text => Value::Text(unpointed(&plain(&raw.value.text?))),
            Holds::Number => {
                let number: f64 = raw.value.number?.trim().parse().ok()?;
                number.is_finite().then_some(Value::Number(number))?
            }
            Holds::Date => Value::Text(raw.value.date.filter(|at| moment(at).is_some())?),
            Holds::Checkbox => Value::Yes(raw.value.checked? == "true"),
            Holds::Choice => Value::Text(choices.get(&raw.id_value?)?.clone()),
        };
        Some((at, value))
    };
    raw.into_iter().filter_map(one).collect()
}

/// `2026-12-24T17:00:00.000Z`
fn moment(text: &str) -> Option<i64> {
    let at: jiff::Timestamp = text.parse().ok()?;
    Some(at.as_millisecond())
}

/// The first eight digits of an ID say when it was made, in seconds.
fn made(id: &str) -> Option<i64> {
    let whole = id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let seconds = i64::from_str_radix(id.get(..8).filter(|_| whole)?, 16).ok()?;
    (seconds > 0).then_some(seconds * 1000)
}
