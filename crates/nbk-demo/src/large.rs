//! Much more than anybody has, to measure with. Each part can be had alone.
//!
//! It goes through the same operations as everything else, in steps as large as
//! they allow. Where there is no large step, many callers do it side by side.
//! Their saves share a flush, so this is as fast as saving safely gets.

use crate::script::Stage;
use crate::{Error, Result};
use nbk_core::{Caller, Core, Op, Request, Time};
use nbk_driver::{Value, json};
use nbk_tree::Tree;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::task::JoinSet;

/// How many callers work side by side.
const HANDS: usize = 64;
/// How many files are in each of many folders.
const IN_A_FOLDER: usize = 100;
/// How many messages a device sends at once.
const MESSAGES: usize = 1000;
/// How many rows are added at once.
const ROWS: usize = 10_000;

/// What there can be much of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Much {
    /// Files spread over many folders.
    Nodes,
    /// Files in one folder.
    Files,
    /// Rows in one table.
    Rows,
    /// Messages in one channel.
    Messages,
}

impl Much {
    const ALL: [(Self, &str, usize); 4] = [
        (Self::Nodes, "nodes", 2_000_000),
        (Self::Files, "files", 50_000),
        (Self::Rows, "rows", 100_000),
        (Self::Messages, "messages", 100_000),
    ];
}

/// One part of a large demo, and how much of it: `files`, or `files=500`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Large {
    /// What.
    pub what: Much,
    /// How many.
    pub count: usize,
}

impl FromStr for Large {
    type Err = String;
    fn from_str(text: &str) -> std::result::Result<Self, String> {
        let (name, count) = match text.split_once('=') {
            Some((name, count)) => (name, Some(count)),
            None => (text, None),
        };
        let found = Much::ALL.iter().find(|(_, known, _)| *known == name);
        let Some((what, _, usual)) = found else {
            let all: Vec<_> = Much::ALL.iter().map(|(_, name, _)| *name).collect();
            return Err(format!("can be {}", all.join(", ")));
        };
        let count = count.map_or(Ok(*usual), str::parse);
        Ok(Self {
            what: *what,
            count: count.map_err(|_| format!("{text} has no number after the ="))?,
        })
    }
}

impl fmt::Display for Large {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let found = Much::ALL.iter().find(|(what, ..)| *what == self.what);
        write!(
            f,
            "{}={}",
            found.map_or("", |(_, name, _)| name),
            self.count
        )
    }
}

/// Somebody who does one operation after another.
#[derive(Clone)]
struct Hand {
    tree: Tree,
    who: Caller,
}

impl Hand {
    async fn run(&self, op: &str, input: Value) -> nbk_core::Result<Value> {
        let request = Request::from(Op::parse(op, input)?);
        let answer = self.tree.run(&self.who, request).await?;
        serde_json::to_value(answer).map_err(|e| nbk_core::Error::broken(e.to_string()))
    }

    async fn make(&self, folder: &str, name: &str, kind: &str) -> nbk_core::Result<String> {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.run("create", new).await?;
        let made = made["entry"]["ref"].as_str().map(str::to_owned);
        made.ok_or_else(|| nbk_core::Error::broken("something was made that has no ref"))
    }
}

/// Does something for every number below `count`, many at a time. Stops at the
/// first error.
async fn each<F>(count: usize, act: impl Fn(usize) -> F + Clone + Send + 'static) -> Result<()>
where
    F: Future<Output = nbk_core::Result<()>> + Send,
{
    let next = Arc::new(AtomicUsize::new(0));
    let mut hands: JoinSet<nbk_core::Result<()>> = JoinSet::new();
    for _ in 0..HANDS.min(count) {
        let (next, act) = (next.clone(), act.clone());
        hands.spawn(async move {
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= count {
                    return Ok(());
                }
                act(n).await?;
            }
        });
    }
    while let Some(done) = hands.join_next().await {
        done.map_err(|e| Error::Script(e.to_string()))??;
    }
    Ok(())
}

/// Words that are different in each, so that a search has something to do.
fn words(n: usize) -> String {
    const WORDS: [&str; 16] = [
        "rope", "oar", "tide", "plank", "harbor", "varnish", "rudder", "fog", "jetty", "clamp",
        "spruce", "bronze", "keel", "mooring", "lantern", "chart",
    ];
    let word = |by: usize| WORDS[(n / by) % WORDS.len()];
    format!("{} {} {} {n}", word(1), word(16), word(256))
}

/// Adds these to an organization that was just filled.
pub(crate) async fn add(stage: &Stage, all: &[Large], now: Time) -> Result<()> {
    if all.is_empty() {
        return Ok(());
    }
    let hand = |who: &str| -> Result<Hand> {
        Ok(Hand {
            tree: stage.tree.clone(),
            who: stage.caller(who)?.clone(),
        })
    };
    let (dana, sam, lee) = (hand("dana")?, hand("sam")?, hand("lee")?);
    let top = dana.make("/", "large", "folder").await?;
    for Large { what, count } in all.iter().copied() {
        match what {
            Much::Files => files(&dana, &top, count).await?,
            Much::Nodes => nodes(&dana, &top, count).await?,
            Much::Rows => rows(&dana, &top, count).await?,
            Much::Messages => messages([&dana, &sam, &lee], &top, count, now).await?,
        }
    }
    Ok(())
}

async fn file(hand: Hand, folder: String, n: usize) -> nbk_core::Result<()> {
    let name = format!("{n:07} {}.txt", words(n).replace(&format!(" {n}"), ""));
    let new = json!({ "in": folder, "name": name, "text": words(n) });
    hand.run("create", new).await.map(drop)
}

async fn files(dana: &Hand, top: &str, count: usize) -> Result<()> {
    let folder = dana.make(top, "one folder", "folder").await?;
    let dana = dana.clone();
    each(count, move |n| file(dana.clone(), folder.clone(), n)).await
}

/// Folders of a hundred files each, in folders of a hundred.
async fn nodes(dana: &Hand, top: &str, count: usize) -> Result<()> {
    let spread = dana.make(top, "many folders", "folder").await?;
    let folders = count.div_ceil(IN_A_FOLDER);
    let mut shelves = Vec::new();
    for n in 0..folders.div_ceil(IN_A_FOLDER) {
        shelves.push(
            dana.make(&spread, &format!("shelf {n:03}"), "folder")
                .await?,
        );
    }
    let (dana, shelves) = (dana.clone(), Arc::new(shelves));
    each(folders, move |n| {
        let (dana, shelves) = (dana.clone(), shelves.clone());
        async move {
            let shelf = &shelves[n / IN_A_FOLDER];
            let folder = dana.make(shelf, &format!("box {n:05}"), "folder").await?;
            let first = n * IN_A_FOLDER;
            for n in first..count.min(first + IN_A_FOLDER) {
                file(dana.clone(), folder.clone(), n).await?;
            }
            Ok(())
        }
    })
    .await
}

async fn rows(dana: &Hand, top: &str, count: usize) -> Result<()> {
    let new = json!({
        "in": top, "name": "many rows", "kind": "table", "input": { "template": "tasks" },
    });
    let made = dana.run("create", new).await?;
    let table = made["entry"]["ref"].clone();
    let who = dana.who.user.to_string();
    let mut done = 0;
    while done < count {
        let end = count.min(done + ROWS);
        let one = |n: usize| {
            let status = ["To do", "Doing", "Done"][n % 3];
            let priority = ["Urgent", "High", "Normal", "Low"][n / 3 % 4];
            json!({
                "title": words(n),
                "status": status,
                "priority": priority,
                "due": format!("2027-{:02}-{:02}", n / 28 % 12 + 1, n % 28 + 1),
                "who": if n.is_multiple_of(5) { json!([who]) } else { json!([]) },
            })
        };
        let rows: Vec<_> = (done..end).map(one).collect();
        let input = json!({ "rows": rows });
        let add = json!({ "ref": table, "action": "add_many", "input": input });
        dana.run("call", add).await?;
        done = end;
    }
    Ok(())
}

/// Three people take turns, each with a device that sends what it has.
async fn messages(people: [&Hand; 3], top: &str, count: usize, now: Time) -> Result<()> {
    let channel = people[0].make(top, "a long talk", "channel").await?;
    let mut done = 0;
    for turn in 0.. {
        if done >= count {
            break;
        }
        let hand = people[turn % people.len()];
        let end = count.min(done + MESSAGES);
        let one = |n: usize| {
            // One a minute, up to now.
            let at = now - (count - n) as i64 * 60_000;
            let fields = json!({
                "from": hand.who.user, "at": at, "n": n + 1, "line": n + 1, "text": words(n),
            });
            json!({ "put": { "kind": "message", "id": format!("large{n:08}"), "fields": fields } })
        };
        let changes: Vec<_> = (done..end).map(one).collect();
        let entry = hand.run("get", json!({ "ref": channel })).await?;
        let base = entry["inside"].as_i64().unwrap_or(0);
        let merge = json!({ "ref": channel, "base": base, "changes": changes });
        hand.run("merge", merge).await?;
        done = end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_can_have_a_number() {
        let files: Large = "files".parse().unwrap();
        assert_eq!((files.what, files.count), (Much::Files, 50_000));
        let rows: Large = "rows=300".parse().unwrap();
        assert_eq!(rows.to_string(), "rows=300");
        assert!("boats".parse::<Large>().unwrap_err().contains("messages"));
        assert!("rows=many".parse::<Large>().is_err());
    }
}
