//! Random stories about a folder on another server. People here and people there
//! change the same few files, answers get lost, the server goes away, and the
//! program ends in the middle. When everybody has heard everything:
//!
//! - Both sides are the same, name by name and byte by byte.
//! - Every text that somebody wrote here arrived over there at some time, or can
//!   still be read here.
//! - Every text that we replaced or removed over there can still be read here.
//!
//! `AWAY_SEED=17 AWAY_STEPS=60` tells one story again.

use crate::shed::Shed;
use crate::stage::Stage;
use nbk_driver::{Value, json};
use std::collections::BTreeSet;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % sides as u64) as usize
    }
    fn of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        match all.len() {
            0 => None,
            many => Some(all[self.roll(many)].clone()),
        }
    }
}

struct Story {
    stage: Stage,
    shed: Shed,
    dice: Dice,
    count: usize,
    /// Every text that somebody wrote here.
    ours: BTreeSet<String>,
    told: Vec<String>,
}

const NAMES: &[&str] = &["a.txt", "b.txt", "c.txt", "d", "e"];

impl Story {
    async fn new(seed: u64) -> Self {
        let name = format!("story {seed}");
        let files = [("a.txt", "t0"), ("d/b.txt", "t00"), ("d/e/c.txt", "t000")];
        let shed = Shed::new(&name, &files);
        let stage = Stage::new().await;
        let new = json!({ "in": "/", "name": "shed", "kind": "shed", "input": { "shed": name } });
        stage.ok(&stage.dana, "create", new).await;
        Self {
            stage,
            shed,
            dice: Dice(seed.wrapping_mul(7919) + 1),
            count: 0,
            ours: BTreeSet::new(),
            told: vec![],
        }
    }

    /// Does something here. What the tree refuses is refused.
    async fn run(&mut self, id: &str, input: Value) -> Option<Value> {
        let answer = self.stage.run(&self.stage.dana, id, input.clone()).await;
        let how = if answer.is_ok() { "" } else { " (no)" };
        self.told.push(format!("here: {id} {input}{how}"));
        answer.ok()
    }

    /// Everything in the tree below a folder, as path, ref and whether it is one.
    async fn here(&self) -> Vec<(String, String, bool)> {
        let mut out = vec![];
        let mut open = vec!["/shed".to_owned()];
        while let Some(at) = open.pop() {
            let list = json!({ "ref": at, "limit": 1000 });
            let Ok(page) = self.stage.run(&self.stage.dana, "list", list).await else {
                continue;
            };
            for it in page["items"].as_array().unwrap() {
                let path = format!("{at}/{}", it["name"].as_str().unwrap());
                let holds = it["holds_nodes"] == true;
                out.push((path.clone(), it["ref"].as_str().unwrap().into(), holds));
                if holds {
                    open.push(path);
                }
            }
        }
        out
    }

    fn text(&mut self, side: &str) -> String {
        self.count += 1;
        format!("{side}{}", self.count)
    }

    async fn somebody_here(&mut self) {
        let all = self.here().await;
        let folders: Vec<_> = all
            .iter()
            .filter(|it| it.2)
            .map(|it| it.1.clone())
            .collect();
        let files: Vec<_> = all
            .iter()
            .filter(|it| !it.2)
            .map(|it| it.1.clone())
            .collect();
        let any: Vec<_> = all.iter().map(|it| it.1.clone()).collect();
        let folder = match self.dice.roll(3) {
            0 => "/shed".to_owned(),
            _ => self.dice.of(&folders).unwrap_or("/shed".into()),
        };
        let name = self.dice.of(NAMES).unwrap();
        match self.dice.roll(12) {
            0..=1 => {
                let text = self.text("h");
                let new = json!({ "in": folder, "name": name, "text": text });
                if self.run("create", new).await.is_some() {
                    self.ours.insert(text);
                }
            }
            2 => {
                let new = json!({ "in": folder, "name": name, "kind": "folder" });
                self.run("create", new).await;
            }
            3..=6 => {
                let Some(file) = self.dice.of(&files) else {
                    return;
                };
                let text = self.text("h");
                if self
                    .run("write", json!({ "ref": file, "text": text }))
                    .await
                    .is_some()
                {
                    self.ours.insert(text);
                }
            }
            7 => {
                let Some(it) = self.dice.of(&any) else { return };
                self.run("move", json!({ "ref": it, "name": name })).await;
            }
            8 => {
                let Some(it) = self.dice.of(&any) else { return };
                self.run("move", json!({ "ref": it, "to": folder })).await;
            }
            9 => {
                let Some(it) = self.dice.of(&any) else { return };
                self.run("trash", json!({ "ref": it })).await;
            }
            10 => {
                let gone = self
                    .stage
                    .ok(&self.stage.dana, "list_trash", json!({}))
                    .await;
                let gone: Vec<_> = gone["items"].as_array().unwrap().to_vec();
                let Some(it) = self.dice.of(&gone) else {
                    return;
                };
                self.run("restore", json!({ "ref": it["ref"] })).await;
            }
            _ => {
                let since = self.stage.now() - 1;
                self.run("undo_since", json!({ "since": since })).await;
            }
        }
    }

    fn somebody_there(&mut self) {
        let text = self.text("t");
        let shed = self.shed.clone();
        let mut shed = shed.now();
        let all = shed.paths();
        let (name, any) = (self.dice.of(NAMES).unwrap(), self.dice.of(&all));
        let folders: Vec<_> = all
            .iter()
            .filter(|it| it.1)
            .map(|it| it.0.clone())
            .collect();
        let folder = match self.dice.roll(3) {
            0 => None,
            _ => self.dice.of(&folders),
        };
        let at = folder.map_or(name.to_owned(), |folder| format!("{folder}/{name}"));
        let there = all.iter().find(|it| it.0 == at).map(|it| it.1);
        match self.dice.roll(5) {
            0..=2 if there != Some(true) => {
                self.told.push(format!("there: put {at} {text}"));
                shed.put(&at, &text);
            }
            3 => {
                let Some((it, _)) = any else { return };
                self.told.push(format!("there: remove {it}"));
                shed.remove(&it);
            }
            4 => {
                let Some((it, _)) = any else { return };
                if there.is_none() && !format!("{at}/").starts_with(&format!("{it}/")) {
                    self.told.push(format!("there: rename {it} {at}"));
                    shed.rename(&it, &at);
                }
            }
            _ => {}
        }
    }

    async fn step(mut self) -> Self {
        match self.dice.roll(20) {
            0..=7 => self.somebody_here().await,
            8..=11 => self.somebody_there(),
            12..=14 => {
                self.told.push("look".into());
                self.stage.wait(60_000);
                let _ = self.stage.tree.look_everywhere().await;
            }
            15..=17 => {
                self.told.push("carry".into());
                self.stage.wait(60_000);
                let _ = self.stage.tree.carry_everything().await;
            }
            18 => {
                let (down, loses) = (self.dice.roll(3) == 0, self.dice.roll(4));
                self.told.push(format!("down: {down}, loses: {loses}"));
                let mut shed = self.shed.now();
                (shed.down, shed.loses) = (down, loses);
            }
            _ => {
                self.told.push("again".into());
                self.stage = self.stage.again();
            }
        }
        self.stage.wait(10);
        self
    }

    /// Until everybody has heard everything.
    async fn end(&mut self) {
        {
            let mut shed = self.shed.now();
            (shed.down, shed.loses) = (false, 0);
        }
        for _ in 0..40 {
            self.stage.wait(11 * 60 * 1000);
            self.stage.tree.look_everywhere().await.unwrap();
            let all_there = self.stage.tree.carry_everything().await.unwrap();
            if all_there && self.is_the_same().await.is_ok() {
                return;
            }
        }
    }

    async fn is_the_same(&self) -> Result<(), String> {
        let mut here = vec![];
        for (path, at, holds) in self.here().await {
            let path = path.strip_prefix("/shed/").unwrap();
            here.push(match holds {
                true => format!("{path}/"),
                false => {
                    let read = self
                        .stage
                        .run(&self.stage.dana, "read", json!({ "ref": at }));
                    let read = read.await.map_err(|e| format!("{path}: {e}"))?;
                    format!("{path}: {}", read["text"].as_str().unwrap_or("(none)"))
                }
            });
        }
        here.sort();
        let mut there = self.shed.all();
        there.sort();
        match here == there {
            true => Ok(()),
            false => Err(format!("here {here:#?}\nthere {there:#?}")),
        }
    }

    /// Every text that can still be read somewhere in the tree, also in the trash and
    /// in older versions.
    async fn readable(&self) -> BTreeSet<String> {
        let mut nodes = BTreeSet::new();
        let mut after = 0;
        loop {
            let ask = json!({ "after": after, "limit": 1000 });
            let page = self.stage.ok(&self.stage.dana, "changes", ask).await;
            for it in page["items"].as_array().unwrap() {
                nodes.insert(it["ref"].as_str().unwrap().to_owned());
            }
            after = page["last"].as_i64().unwrap();
            if page["more"] != true {
                break;
            }
        }
        let mut out = BTreeSet::new();
        for node in nodes {
            let entry = self
                .stage
                .run(&self.stage.dana, "get", json!({ "ref": node }))
                .await;
            let Ok(entry) = entry else { continue };
            for rev in 1..=entry["rev"].as_i64().unwrap_or(0) {
                let read = json!({ "ref": node, "rev": rev });
                if let Ok(read) = self.stage.run(&self.stage.dana, "read", read).await {
                    out.extend(read["text"].as_str().map(str::to_owned));
                }
            }
        }
        out
    }
}

async fn tell(seed: u64, steps: usize) {
    let mut story = Story::new(seed).await;
    for _ in 0..steps {
        story = story.step().await;
    }
    story.end().await;
    let told = |story: &Story| story.told.join("\n");
    if let Err(why) = story.is_the_same().await {
        let gone = story
            .stage
            .ok(&story.stage.dana, "list_trash", json!({}))
            .await;
        let gone = gone["items"].as_array().unwrap().iter();
        let gone = gone.map(|it| {
            let above: Vec<_> = it["above"].as_array().unwrap().iter().collect();
            let above: Vec<_> = above.iter().map(|it| &it["name"]).collect();
            format!(
                "{} {above:?} {} {} {}",
                it["name"], it["ref"], it["trashed"], it["away"]
            )
        });
        let gone: Vec<_> = gone.collect();
        for (path, at, _) in story.here().await {
            let ask = json!({ "ref": at, "limit": 50 });
            let past = story.stage.ok(&story.stage.dana, "history", ask).await;
            let past = past["items"].as_array().unwrap().iter();
            let past: Vec<_> = past
                .map(|it| format!("{} {}", it["at"], it["what"]))
                .collect();
            story.told.push(format!("{path} is {at}: {past:?}"));
        }
        panic!(
            "seed {seed}: not the same\n{}\n{why}\ngone {gone:#?}",
            told(&story)
        );
    }
    let readable = story.readable().await;
    let (ever, taken) = {
        let shed = story.shed.now();
        (shed.ever.clone(), shed.taken.clone())
    };
    let is_lost = |text: &&String| !ever.contains(*text) && !readable.contains(*text);
    let lost: Vec<_> = story.ours.iter().filter(is_lost).collect();
    assert!(
        lost.is_empty(),
        "seed {seed}: ours are gone: {lost:?}\n{}",
        told(&story)
    );
    let lost: Vec<_> = taken
        .iter()
        .filter(|text| !readable.contains(*text))
        .collect();
    assert!(
        lost.is_empty(),
        "seed {seed}: we took {lost:?}\n{}",
        told(&story)
    );
    let trouble = story.stage.trouble.lock().unwrap().clone();
    assert!(
        trouble.is_empty(),
        "seed {seed}: {trouble:?}\n{}",
        told(&story)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn whatever_happens_both_sides_end_the_same_and_nothing_is_lost() {
    let number = |name: &str| std::env::var(name).ok().and_then(|text| text.parse().ok());
    let steps = number("AWAY_STEPS").unwrap_or(40) as usize;
    if let Some(seed) = number("AWAY_SEED") {
        return tell(seed, steps).await;
    }
    let from = number("AWAY_FROM").unwrap_or(0);
    let mut stories = tokio::task::JoinSet::new();
    for seed in from..from + number("AWAY_STORIES").unwrap_or(40) {
        stories.spawn(tell(seed, steps));
        if stories.len() >= 4 {
            stories.join_next().await.unwrap().unwrap();
        }
    }
    while let Some(told) = stories.join_next().await {
        told.unwrap();
    }
}
