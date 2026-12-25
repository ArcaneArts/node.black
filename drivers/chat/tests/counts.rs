//! What is unread, against a model that is slow and obvious.

use nbk_chat::{CHANNEL, Chat};
use nbk_driver::*;
use nbk_driver_test::Rig;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The same numbers every time, from a seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

const PEOPLE: [&str; 3] = ["sam", "dana", "lee"];

/// Remembers one mark for each thread and never throws one away.
#[derive(Default)]
struct Person {
    channel: i64,
    threads: BTreeMap<String, i64>,
    chose: BTreeMap<String, bool>,
    /// Threads they marked as unread. Those count even if they are not in them.
    back: BTreeSet<String>,
}

impl Person {
    fn hears(&self, root: &Record, me: &str) -> bool {
        let chose = self.chose.get(&root.id).copied();
        chose.unwrap_or_else(|| root.texts("people").contains(&me))
    }

    fn expects(&self, me: &str, all: &[Record]) -> (u64, u64, u64) {
        let news = |m: &&Record| m.text("from") != me && !m.fields.contains_key("gone");
        let calls = |m: &&Record| {
            m.texts("calls")
                .iter()
                .any(|c| *c == me || *c == "everyone")
        };
        let mine: Vec<_> = all
            .iter()
            .filter(|m| m.number("line").is_some_and(|line| line > self.channel))
            .filter(news)
            .collect();
        let mut mentions = mine.iter().copied().filter(calls).count();
        let mut threads = BTreeSet::new();
        for root in all
            .iter()
            .filter(|m| self.hears(m, me) || self.back.contains(&m.id))
        {
            let mark = self.threads.get(&root.id).copied().unwrap_or(0);
            let new = all
                .iter()
                .filter(|m| m.text("thread") == root.id && m.number("n") > Some(mark))
                .filter(news);
            for reply in new {
                threads.insert(&root.id);
                mentions += usize::from(calls(&reply));
            }
        }
        (mine.len() as u64, mentions as u64, threads.len() as u64)
    }
}

async fn counted(rig: &Rig, user: &str) -> (u64, u64, u64) {
    let stats = Chat.stats(&rig.cx(user, Level::Read)).await.unwrap();
    (stats[0].count, stats[1].count, stats[2].count)
}

async fn play(seed: u64) {
    let rig = Rig::create(Arc::new(Chat), CHANNEL, Value::Null)
        .await
        .unwrap();
    let mut dice = Dice(seed);
    let mut people: BTreeMap<&str, Person> = PEOPLE.map(|p| (p, Person::default())).into();
    for step in 0..150 {
        let user = PEOPLE[dice.roll(3)];
        let all = rig.records("message");
        let last = all.iter().filter_map(|m| m.number("n")).max().unwrap_or(0);
        let any = (!all.is_empty()).then(|| all[dice.roll(all.len())].clone());
        let act = |action: &'static str, on: Option<String>, input: Value| {
            let rig = &rig;
            async move {
                rig.act_as(user, Level::Write, action, on.as_deref(), input)
                    .await
            }
        };
        let me = people.get_mut(user).unwrap();
        let root = any.as_ref().map(|m| match m.text("thread") {
            "" => m.id.clone(),
            thread => thread.to_owned(),
        });
        let did = match (dice.roll(12), any, root) {
            (0..=2, _, _) | (_, None, _) | (_, _, None) => {
                let text = ["hi", "hi @node:sam", "hi @node:lee", "@everyone"][dice.roll(4)];
                act("send", None, json!({ "text": text })).await
            }
            (3..=5, Some(at), _) => {
                let text = ["yes", "yes @node:dana", "yes @node:lee"][dice.roll(3)];
                let also = dice.roll(4) == 0;
                act(
                    "send",
                    None,
                    json!({ "text": text, "thread": at.id, "also": also }),
                )
                .await
            }
            (6, _, _) => {
                let to = dice.roll(last as usize + 1) as i64;
                me.channel = me.channel.max(to);
                act("read", None, json!({ "to": to })).await
            }
            (7, _, Some(root)) => {
                me.threads.insert(root.clone(), last);
                me.back.remove(&root);
                act("read", None, json!({ "thread": root })).await
            }
            (8, Some(at), Some(root)) => {
                let before = at.number("n").unwrap() - 1;
                if at.fields.contains_key("line") {
                    me.channel = before;
                } else {
                    me.threads.insert(root.clone(), before);
                    me.back.insert(root);
                }
                act("unread", Some(at.id), Value::Null).await
            }
            (9, _, Some(root)) => {
                let on = dice.roll(2) == 0;
                let record = all.iter().find(|m| m.id == root).unwrap();
                let joins = on && !me.hears(record, user);
                if joins {
                    me.threads.insert(root.clone(), last);
                }
                if joins || !on {
                    me.back.remove(&root);
                }
                me.chose.insert(root.clone(), on);
                act("follow", Some(root), json!({ "on": on })).await
            }
            (10, Some(at), _) => match at.text("from") == user {
                true => act("delete", Some(at.id), Value::Null).await,
                false => Ok(Value::Null),
            },
            _ => {
                if dice.roll(4) == 0 {
                    let roots = all.iter().map(|m| (m.id.clone(), last));
                    me.threads.extend(roots);
                    me.back.clear();
                    act("read", None, json!({ "threads": true })).await
                } else {
                    Ok(Value::Null)
                }
            }
        };
        did.unwrap();
        let all = rig.records("message");
        for (name, person) in &people {
            let (is, expected) = (counted(&rig, name).await, person.expects(name, &all));
            assert_eq!(is, expected, "{name} after step {step} of seed {seed}");
        }
    }
}

/// The seeds are split over four tests, which run side by side.
async fn some(rest: u64) {
    for seed in (0..16).filter(|seed| seed % 4 == rest) {
        play(seed).await;
    }
}

#[tokio::test]
async fn counts_stay_right_whatever_happens() {
    some(0).await;
}

#[tokio::test]
async fn counts_stay_right_whatever_happens_2() {
    some(1).await;
}

#[tokio::test]
async fn counts_stay_right_whatever_happens_3() {
    some(2).await;
}

#[tokio::test]
async fn counts_stay_right_whatever_happens_4() {
    some(3).await;
}
