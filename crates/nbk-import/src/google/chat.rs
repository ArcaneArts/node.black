//! Google Chat. Whoever takes their things out gets every conversation they are in,
//! also those that only two people could read. So all of them are closed here too,
//! and only come along if somebody asks for them.

use super::{Lost, taken};
use crate::archives::Archives;
use crate::jobs::count;
use crate::plant::Item;
use crate::slack::{self, closed_folder, prepare};
use crate::work::{Did, Work, name_or, part, pieces};
use nbk_core::{Error, ImportPart, NodeId};
use nbk_driver::{Value, json};
use nbk_formats::export::google::chat::Group;
use std::collections::{BTreeMap, BTreeSet};

/// How many messages are read at once, and saved in one step.
const READ: usize = 5000;
const STEP: usize = 500;
/// The longest message there can be here, in characters.
const LONGEST: usize = 20_000;

pub(super) const UNDATED: (&str, &str) = (
    "messages with a date that nobody can read",
    "They have the date of the message before.",
);

/// A conversation.
pub(super) struct Talk {
    /// Its folder in the export.
    pub path: String,
    pub name: String,
    /// `messages.json`
    messages: Item,
    /// What was sent, by the name of the file.
    files: BTreeMap<String, Item>,
    pub total: usize,
}

/// Whether the files of a service are conversations.
pub(super) fn is_one(items: &[Item]) -> bool {
    items.iter().any(|item| said_in(&item.path).is_some())
}

/// `Google Chat/Groups/DM abc/messages.json` is what was said in `DM abc`.
fn said_in(path: &str) -> Option<&str> {
    let folder = path.strip_suffix("/messages.json")?;
    let (_, name) = folder.rsplit_once('/')?;
    ["DM ", "Space "]
        .iter()
        .any(|start| name.starts_with(start))
        .then_some(folder)
}

/// What two or more people call a conversation without a name.
fn called(group: &Group, owners: &BTreeSet<String>) -> String {
    if !group.name.is_empty() {
        return group.name.clone();
    }
    let others = group.people.iter().filter(|(_, at)| !owners.contains(at));
    let names: Vec<&str> = others
        .map(|(name, _)| name.as_str())
        .filter(|name| !name.is_empty())
        .collect();
    let more = names.len().saturating_sub(4);
    let mut out = names[..names.len() - more].join(", ");
    if more > 0 {
        out += &format!(" and {more} more");
    }
    match out.is_empty() {
        true => "A conversation".into(),
        false => out,
    }
}

/// Finds all conversations.
pub(super) async fn read(archives: &Archives<'_>, items: &[Item]) -> Did<Vec<Talk>> {
    let mut owners = BTreeSet::new();
    for item in items.iter().filter(|it| it.split().1 == "user_info.json") {
        let (given, bit) = archives.one(item).await?;
        owners.extend(archives.formats.chat_owner(given, bit).await.ok());
    }
    let mut by: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    for item in items {
        by.entry(item.split().0).or_default().push(item);
    }
    let mut out = Vec::new();
    for item in items {
        let Some(path) = said_in(&item.path) else {
            continue;
        };
        let beside = &by[path];
        let about = beside.iter().find(|it| it.split().1 == "group_info.json");
        let group = match about {
            Some(about) => {
                let (given, bit) = archives.one(about).await?;
                let read = archives.formats.chat_group(given, bit).await;
                read.unwrap_or_default()
            }
            None => Group::default(),
        };
        let (given, bit) = archives.one(item).await?;
        // One that cannot be read has nothing in it that we could show.
        let read = archives.formats.chat_messages(given, bit, 0, 0).await;
        let files = beside.iter().filter(|it| ending_is_not_ours(it));
        out.push(Talk {
            path: path.to_owned(),
            name: called(&group, &owners),
            messages: item.clone(),
            files: files
                .map(|it| (it.split().1.to_owned(), (*it).clone()))
                .collect(),
            total: read.map_or(0, |read| read.total),
        });
    }
    out.retain(|talk| talk.total > 0);
    Ok(out)
}

fn ending_is_not_ours(item: &Item) -> bool {
    !["messages.json", "group_info.json"].contains(&item.split().1)
}

/// The part of the import for a conversation.
pub(super) fn one(talk: &Talk) -> ImportPart {
    let total = talk.total as u64;
    let mut one = part(&talk.path, &talk.name, "channel", total);
    one.closed = true;
    one.holds = vec![count("messages", total)];
    one.holds.push(count("files", talk.files.len() as u64));
    one.holds.retain(|one| one.count > 0);
    one
}

/// Brings in one conversation, from the message it stopped at.
pub(super) async fn bring(
    work: &Work<'_>,
    archives: &Archives<'_>,
    talk: &Talk,
    lost: &mut Lost,
) -> Did<()> {
    let hand = work.hand;
    let job = work.job()?;
    let folder = closed_folder(work, &job.import.name).await?;
    let node = hand.node(&["part", &talk.path])?;
    let name = name_or(&talk.name, "A conversation");
    let input = json!({ "topic": "", "description": "", "section": "" });
    hand.make(node.clone(), &folder, &name, "channel", input)
        .await?;
    work.became(&talk.path, &node)?;
    let mut from = job.at.get(&talk.path).and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut kept: Option<NodeId> = None;
    while from < talk.total {
        work.go_on()?;
        let (given, bit) = archives.one(&talk.messages).await?;
        let read = archives
            .formats
            .chat_messages(given, bit, from, READ)
            .await?;
        if read.messages.is_empty() {
            return Err(Error::broken("the reader gave no message").into());
        }
        let count = read.messages.len();
        let mut said = read.messages;
        for (n, name, file) in read.files {
            let to = match talk.files.get(&file) {
                None => None,
                Some(item) => {
                    let into = match &kept {
                        Some(into) => into.clone(),
                        None => {
                            let into = hand.node(&["files", &talk.path])?;
                            let name = name_or(&format!("{}, files", talk.name), "files");
                            hand.make(into.clone(), &folder, &name, "folder", Value::Null)
                                .await?;
                            kept.insert(into).clone()
                        }
                    };
                    let dated = Some(said[n].at).filter(|at| *at > 0);
                    taken(work, archives, item, &into, &name, dated, lost).await?
                }
            };
            let name = nbk_formats::export::as_text(&name);
            let line = match to {
                Some(node) => format!("[{name}](node:{node})"),
                None => name,
            };
            let text = &mut said[n].text;
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&line);
        }
        let mut gone = vec![(UNDATED.0, read.undated)];
        for some in said.chunks(STEP) {
            let some = prepare(work, &talk.path, &node, some.to_vec(), |text| text);
            let (messages, mut lost) = some.await?;
            for some in messages.chunks(STEP) {
                let first = some[0]["id"].as_str().unwrap_or_default();
                let step = format!("talk-{node}-{first}");
                let input = json!({ "service": super::NAME, "messages": some });
                let reply = hand.act(&step, &node, "bring_in", input).await?;
                let there = reply["there"].as_u64().unwrap_or_default();
                lost.push((slack::TWICE.0, there));
            }
            gone.extend(lost);
        }
        from += count;
        gone.push((super::UNREADABLE.0, std::mem::take(&mut lost.files)));
        work.done(&talk.path, from as u64, json!(from), &gone)?;
    }
    debug_assert!(pieces("", LONGEST).is_empty());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_conversation_is_called() {
        let owners = BTreeSet::from(["me@example.org".to_owned()]);
        let person = |name: &str, at: &str| (name.to_owned(), at.to_owned());
        let mut group = Group {
            name: String::new(),
            people: vec![
                person("Me", "me@example.org"),
                person("Rosa", "rosa@example.org"),
            ],
        };
        assert_eq!(called(&group, &owners), "Rosa");
        for n in 0..5 {
            group.people.push(person(&format!("P{n}"), ""));
        }
        assert_eq!(called(&group, &owners), "Rosa, P0, P1, P2 and 2 more");
        group.name = "Boats".into();
        assert_eq!(called(&group, &owners), "Boats");
        assert_eq!(called(&Group::default(), &owners), "A conversation");
        assert_eq!(
            said_in("Google Chat/Groups/DM a/messages.json"),
            Some("Google Chat/Groups/DM a")
        );
        assert_eq!(said_in("Drive/a/messages.json"), None);
    }
}
