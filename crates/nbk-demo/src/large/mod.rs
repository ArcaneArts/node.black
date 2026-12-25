//! Much more than anybody has, to measure with. Each part can be had alone.
//!
//! It goes through the same operations as everything else, in steps as large as
//! they allow. Where there is no large step, many callers do it side by side.
//! Their saves share a flush, so this is as fast as saving safely gets.
//!
//! The same numbers always give the same organization, apart from the IDs.

mod inside;
mod spread;

use crate::script::Stage;
use crate::{Clock, Error, Result};
use nbk_core::{Bytes, Caller, Core, Op, Request, Time};
use nbk_driver::{Value, json};
use nbk_tree::Tree;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::Cursor;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use tokio::task::JoinSet;

/// How many callers work side by side.
const HANDS: usize = 64;

/// What there can be much of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Much {
    /// Files and folders, spread the way people do it: most folders have a few
    /// things in them, and some have thousands.
    Nodes,
    /// Files in one folder.
    Files,
    /// Rows in one table.
    Rows,
    /// Messages in one channel.
    Messages,
    /// Events in one calendar.
    Events,
    /// Messages in one inbox.
    Mail,
    /// Commits in one repository.
    Commits,
    /// Colleagues, who can open some of all this. One more, Vera, was given
    /// hundreds of small things one by one.
    People,
}

impl Much {
    const ALL: [(Self, &str, usize); 8] = [
        (Self::Nodes, "nodes", 2_000_000),
        (Self::Files, "files", 50_000),
        (Self::Rows, "rows", 100_000),
        (Self::Messages, "messages", 100_000),
        (Self::Events, "events", 20_000),
        (Self::Mail, "mail", 200_000),
        (Self::Commits, "commits", 100_000),
        (Self::People, "people", 50),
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
        self.make_with(folder, name, kind, json!({})).await
    }

    async fn make_with(
        &self,
        folder: &str,
        name: &str,
        kind: &str,
        input: Value,
    ) -> nbk_core::Result<String> {
        let new = json!({ "in": folder, "name": name, "kind": kind, "input": input });
        let made = self.run("create", new).await?;
        let made = made["entry"]["ref"].as_str().map(str::to_owned);
        made.ok_or_else(|| nbk_core::Error::broken("something was made that has no ref"))
    }

    async fn act(&self, at: &str, action: &str, input: Value) -> nbk_core::Result<Value> {
        let call = json!({ "ref": at, "action": action, "input": input });
        self.run("call", call).await
    }

    /// Stores bytes, to be mentioned in what follows.
    async fn upload(&self, bytes: Vec<u8>) -> nbk_core::Result<String> {
        let request = Request::from(Op::parse("upload", json!({}))?);
        let bytes: Bytes = Box::new(Cursor::new(bytes));
        let answer = self.tree.send(&self.who, request, bytes).await?;
        let answer = serde_json::to_value(answer);
        let answer = answer.map_err(|e| nbk_core::Error::broken(e.to_string()))?;
        let id = answer["id"].as_str().map(str::to_owned);
        id.ok_or_else(|| nbk_core::Error::broken("bytes were stored that have no ID"))
    }

    async fn share(&self, at: &str, user: &str, level: &str, only: bool) -> nbk_core::Result<()> {
        let share = json!({ "ref": at, "user": user, "level": level, "only_here": only });
        self.run("share", share).await.map(drop)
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

/// Chance that is the same for the same number.
fn mix(n: usize, salt: u64) -> usize {
    let mut x = (n as u64 ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_add(salt)
        .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ (x >> 29)) as usize
}

/// A word that is in a great many places.
fn word(n: usize, salt: u64) -> &'static str {
    const WORDS: [&str; 32] = [
        "rope", "oar", "tide", "plank", "harbor", "varnish", "rudder", "fog", "jetty", "clamp",
        "spruce", "bronze", "keel", "mooring", "lantern", "chart", "invoice", "meeting", "budget",
        "summer", "delivery", "customer", "drawing", "order", "photo", "repair", "season",
        "supplier", "contract", "launch", "winter", "sail",
    ];
    WORDS[mix(n, salt) % WORDS.len()]
}

/// One of about 40,000 that are in only a few.
fn rare(n: usize, salt: u64) -> String {
    let (consonants, vowels) = (b"bdfgklmnprstvz", b"aeiou");
    let mut left = mix(n, salt) % 343_000;
    let mut out = String::new();
    for at in 0..6 {
        let from: &[u8] = if at % 2 == 0 { consonants } else { vowels };
        out.push(char::from(from[left % from.len()]));
        left /= from.len();
    }
    out
}

/// About this many words, the way they come in a letter: small ones, a few that
/// are everywhere, and now and then one that is not.
fn prose(n: usize, salt: u64, words: usize) -> String {
    const SMALL: [&str; 8] = ["the", "and", "is", "to", "for", "we", "it", "with"];
    let mut out = String::new();
    for at in 0..words {
        let salt = salt + 10 * at as u64;
        match mix(n, salt) % 8 {
            0 => out += &rare(n, salt + 1),
            1 | 2 => out += word(n, salt + 1),
            _ => out += SMALL[mix(n, salt + 1) % SMALL.len()],
        }
        out.push(if at % 12 == 11 { '\n' } else { ' ' });
    }
    out.truncate(out.trim_end().len());
    out
}

/// What the parts work with.
struct Yard {
    dana: Hand,
    sam: Hand,
    lee: Hand,
    clock: Clock,
    /// The folder all of it goes in.
    top: String,
    /// Now, for whoever looks at it later.
    start: Time,
}

impl Yard {
    fn hands(&self) -> [&Hand; 3] {
        [&self.dana, &self.sam, &self.lee]
    }
}

/// Adds these to an organization that was just filled.
pub(crate) async fn add(
    stage: &mut Stage,
    all: &[Large],
    clock: &Clock,
    start: Time,
) -> Result<()> {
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
    for hand in [&sam, &lee] {
        let share = dana.share(&top, hand.who.user.as_str(), "write", false);
        share.await?;
    }
    let yard = Yard {
        dana,
        sam,
        lee,
        clock: clock.clone(),
        top,
        start,
    };
    let mut spread = spread::Spread::default();
    let mut whole = Vec::new();
    for part in all.iter().copied() {
        let (began, count) = (Instant::now(), part.count);
        match part.what {
            Much::Nodes => spread = spread::nodes(&yard, count).await?,
            Much::Files => whole.push(("files", spread::files(&yard, count).await?)),
            Much::Rows => whole.push(("rows", inside::rows(&yard, count).await?)),
            Much::Messages => whole.push(("messages", inside::messages(&yard, count).await?)),
            Much::Events => whole.push(("events", inside::events(&yard, count).await?)),
            Much::Mail => whole.push(("mail", inside::mail(&yard, count).await?)),
            Much::Commits => whole.push(("commits", inside::commits(&yard, count).await?)),
            Much::People => continue,
        }
        clock.set(start);
        println!("{part} took {:.0} s", began.elapsed().as_secs_f32());
    }
    // Last, because they are given what is there by now.
    if let Some(people) = all.iter().find(|part| part.what == Much::People) {
        let began = Instant::now();
        spread::people(stage, &yard, &spread, &whole, people.count).await?;
        println!("{people} took {:.0} s", began.elapsed().as_secs_f32());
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

    #[test]
    fn some_words_are_everywhere_and_others_are_not() {
        let mut common = 0;
        let mut seen = std::collections::BTreeMap::<String, usize>::new();
        for n in 0..5_000 {
            let text = prose(n, 7, 60);
            common += usize::from(text.split_whitespace().any(|w| w == "harbor"));
            *seen.entry(rare(n, 7)).or_default() += 1;
        }
        assert!((1_000..4_000).contains(&common), "{common}");
        assert!(seen.len() > 4_500, "{}", seen.len());
        assert!(seen.values().all(|times| *times < 6));
    }
}
