//! Random trees, random sharing, random questions, compared with the slow and
//! plain version.

use super::chance::Chance;
use super::slow;
use super::world::*;
use crate::find::Far;
use crate::source::Gate;
use crate::{Ask, Index};
use nbk_core::{Level, Share, Time};
use nbk_driver::{Fields, Piece};
use std::collections::BTreeSet;

const USERS: [&str; 5] = ["dana", "sam", "lee", "mia", "claude"];
const WORDS: [&str; 24] = [
    "harbor",
    "plan",
    "budget",
    "boat",
    "invoice",
    "report",
    "summer",
    "crew",
    "master",
    "draft",
    "meeting",
    "photo",
    "Müller",
    "HarborMaster",
    "東京都",
    "tide-table",
    "rope",
    "sail",
    "ops",
    "a",
    "re",
    "invoices",
    "2026",
    "zoe",
];

pub struct Game {
    pub world: World,
    chance: Chance,
    made: usize,
    folders: Vec<String>,
    leaves: Vec<String>,
    /// Nodes in which texts have the words of another record.
    mixed: Vec<String>,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let world = World::new();
        for user in USERS {
            world.user(
                user,
                &format!("{} Reyes", user.to_uppercase()),
                user == "claude",
            );
        }
        world.share("top", "dana", Some(share(Level::Admin)));
        world.share("top", "mia", Some(share(Level::Read)));
        let folders = ["top", "dana", "sam", "claude"].map(str::to_owned).to_vec();
        Self {
            world,
            chance: Chance::new(seed),
            made: 0,
            folders,
            leaves: vec![],
            mixed: vec![],
        }
    }

    fn text(&mut self, most: usize) -> String {
        let count = 1 + self.chance.below(most);
        let all: Vec<&str> = (0..count).map(|_| *self.chance.pick(&WORDS)).collect();
        all.join(" ")
    }

    fn any(&mut self) -> String {
        let all = self.folders.len() + self.leaves.len();
        let at = self.chance.below(all);
        self.folders
            .iter()
            .chain(&self.leaves)
            .nth(at)
            .unwrap()
            .clone()
    }

    fn piece(&mut self) -> Piece {
        let mut facts = Fields::new();
        facts.insert("from".into(), (*self.chance.pick(&USERS)).into());
        if self.chance.one_in(3) {
            facts.insert("has".into(), "file".into());
        }
        let ago = self.chance.below(40) as Time * DAY / 4 - 5 * DAY;
        let when = self.world.with(|state| state.now) - ago;
        Piece {
            title: self.text(3),
            text: self.text(12),
            when: (!self.chance.one_in(4)).then_some(when),
            facts,
            ..Piece::default()
        }
    }

    /// Something that changes what there is.
    fn make(&mut self) {
        self.made += 1;
        let new = format!("n{}", self.made);
        let parent = self.chance.pick(&self.folders).clone();
        let name = self.text(3);
        match self.chance.below(15) {
            0..=2 => {
                self.world.node(&new, Some(&parent), &name, "folder");
                self.folders.push(new);
            }
            3..=5 => {
                self.world.node(&new, Some(&parent), &name, "file");
                let text = self.text(20);
                let title = if self.chance.one_in(3) {
                    self.text(2)
                } else {
                    name
                };
                self.world.write(&new, &title, &text);
                let by = id(USERS[self.chance.below(USERS.len())]);
                self.world.edit(&new, |node| node.spot.people = vec![by]);
                self.leaves.push(new);
            }
            6 => {
                self.world.node(&new, Some(&parent), &name, "channel");
                self.leaves.push(new);
            }
            7..=8 => {
                let node = self.any();
                let owner = self.chance.one_in(4).then(|| *self.chance.pick(&USERS));
                let kind = if owner.is_some() { "draft" } else { "message" };
                let part = format!("#{kind}/m{}", self.chance.below(6));
                let piece = self.piece();
                self.world.put(&node, &part, owner, piece);
                if owner.is_none() && self.chance.one_in(2) {
                    self.world.made_with(&node, &part, "#heading/h");
                    self.mixed.push(node);
                }
            }
            9 => {
                let node = self.any();
                let part = format!("#message/m{}", self.chance.below(6));
                self.world.take(&node, &part, None);
            }
            // The name of a status, or whatever else many texts have in them.
            10..=11 if !self.mixed.is_empty() => {
                let node = self.chance.pick(&self.mixed).clone();
                let title = self.text(1);
                let heading = Piece {
                    title,
                    ..Piece::default()
                };
                self.world.put(&node, "#heading/h", None, heading);
                if self.chance.one_in(4) {
                    self.world.take(&node, "#heading/h", None);
                }
            }
            // What a driver lists: some stay, some go and some are new.
            13 => {
                let node = self.any();
                let mut paths = Vec::new();
                for _ in 0..self.chance.below(5) {
                    let name = self.text(1).replace(' ', "-");
                    paths.push(format!("main/{}/{name}.md", self.chance.pick(&WORDS)));
                }
                paths.sort();
                paths.dedup();
                let all: Vec<&str> = paths.iter().map(String::as_str).collect();
                self.world.list(&node, &all);
            }
            12 if !self.leaves.is_empty() => {
                let node = self.chance.pick(&self.leaves).clone();
                let (name, text) = (self.text(2), self.text(20));
                self.world.write(&node, &name, &text);
            }
            _ => {
                let node = self.any();
                if !USERS.contains(&node.as_str()) {
                    self.world.edit(&node, |node| node.spot.name = name);
                }
            }
        }
        self.world.wait(self.chance.below(50) as Time * MINUTE);
    }

    /// Something that changes who can open what, and no words.
    fn turn(&mut self) {
        let node = self.any();
        let user = *self.chance.pick(&USERS);
        match self.chance.below(9) {
            0..=3 => {
                let level = *self.chance.pick(&[Level::Read, Level::Write, Level::Admin]);
                let now = self.world.with(|state| state.now);
                let share = Share {
                    level,
                    only_here: self.chance.one_in(3),
                    until: self.chance.one_in(4).then_some(now + 5 * MINUTE),
                };
                self.world.share(&node, user, Some(share));
            }
            4 => self.world.share(&node, user, None),
            5 if !USERS.contains(&node.as_str()) && node != "top" => {
                self.world.edit(&node, |node| {
                    node.spot.gate = match node.spot.gate {
                        Gate::Limited => Gate::Open,
                        _ => Gate::Limited,
                    }
                });
            }
            6 if !USERS.contains(&node.as_str()) && node != "top" => {
                self.world
                    .edit(&node, |node| node.spot.trashed = !node.spot.trashed);
            }
            7 if !USERS.contains(&node.as_str()) && node != "top" => {
                let to = self.chance.pick(&self.folders).clone();
                let inside = to == node
                    || self
                        .world
                        .with(|state| state.is_below(&id(&to), &id(&node)));
                if !inside {
                    self.world
                        .edit(&node, |node| node.spot.parent = Some(id(&to)));
                }
            }
            _ => self.world.wait(3 * MINUTE),
        }
    }

    pub fn play(&mut self, steps: usize) {
        for _ in 0..steps {
            self.make();
            self.turn();
        }
    }

    pub fn ask(&mut self) -> Ask {
        let mut text = match self.chance.below(8) {
            0 => "from:dana ".to_owned(),
            1 => "has:file ".to_owned(),
            2 => "kind:chan ".to_owned(),
            _ => String::new(),
        };
        let most = 1 + usize::from(self.chance.one_in(3));
        text += &self.text(most);
        match self.chance.below(8) {
            0 => {
                text.pop();
            }
            1 => text += " -draft",
            2 => text = format!("\"{text}\""),
            _ => {}
        }
        let now = self.world.with(|state| state.now);
        let around = |chance: &mut Chance| {
            let ago = chance.below(20 * 24 * 60) as Time * MINUTE;
            chance.one_in(12).then_some(now - ago)
        };
        Ask {
            text,
            under: self.chance.one_in(6).then(|| id(&self.any())),
            kind: self.chance.one_in(10).then(|| "file".into()),
            kinds: self
                .chance
                .one_in(10)
                .then(|| vec!["file".into(), "folder".into()]),
            by: self
                .chance
                .one_in(10)
                .then(|| id(USERS[self.chance.below(USERS.len())])),
            has: self.chance.one_in(12).then(|| "file".into()),
            from: around(&mut self.chance),
            to: around(&mut self.chance),
            ahead: 0,
            after: None,
            limit: 1 + self.chance.below(20),
        }
    }
}

/// No guessing, and caps so low that they are reached all the time.
const NEAR: Far = Far {
    newest: 6,
    to_come: 2,
    enough: 0,
    guesses: 0,
    folders: 12,
};

/// Every page there is, each result once.
fn all_pages(world: &World, index: &Index, user: &str, ask: &Ask, far: Far) -> Vec<String> {
    let mut viewer = world.viewer(user);
    if ask.limit.is_multiple_of(5) {
        viewer.only = Some(
            [id("top"), id("n3"), id("n7")][ask.limit % 3..]
                .iter()
                .cloned()
                .collect(),
        );
    }
    let mut ask = ask.clone();
    let mut out: Vec<String> = Vec::new();
    loop {
        let page = index.search_as_far(world, &viewer, &ask, far).unwrap();
        assert!(
            page.items.len() == ask.limit || page.next.is_none(),
            "a page came up short"
        );
        out.extend(page.items.iter().map(|found| found.r#ref.to_string()));
        match page.next {
            Some(next) => ask.after = Some(next),
            None => break,
        }
    }
    let want = world.with(|state| slow::search(state, &viewer, &ask));
    let found: BTreeSet<String> = out.iter().cloned().collect();
    assert_eq!(found, want, "{user} asked for {ask:?}");
    assert_eq!(found.len(), out.len(), "something is there twice");
    out
}

fn play(seed: u64, rounds: usize) -> usize {
    let mut game = Game::new(seed);
    let (folder, mut index) = empty();
    let mut found = 0;
    for round in 0..rounds {
        for _ in 0..6 {
            game.make();
            game.turn();
        }
        game.world.index(&index);
        for _ in 0..4 {
            // Access counts at once, before the index did any work.
            game.turn();
            for _ in 0..5 {
                let (ask, user) = (game.ask(), *game.chance.pick(&USERS));
                let far = if game.chance.one_in(2) {
                    NEAR
                } else {
                    Far {
                        enough: 0,
                        ..Far::default()
                    }
                };
                found += all_pages(&game.world, &index, user, &ask, far).len();
            }
        }
        if round % 7 == 3 {
            drop(index);
            index = Index::open(&folder.path().join("search.db")).unwrap();
        }
    }
    found
}

fn games(first: u64) {
    let mut found = 0;
    for seed in first..first + 5 {
        found += play(seed, 14);
    }
    assert!(found > 400, "only {found} results, which proves little");
}

#[test]
fn it_finds_what_the_slow_way_finds_1() {
    games(100);
}

#[test]
fn it_finds_what_the_slow_way_finds_2() {
    games(200);
}

#[test]
fn it_finds_what_the_slow_way_finds_3() {
    games(300);
}

#[test]
fn while_the_index_is_behind_nothing_hidden_or_old_is_shown() {
    let (mut found, mut changed) = (0, 0);
    for seed in 9..13 {
        let mut game = Game::new(seed);
        let (_folder, index) = empty();
        for round in 0..25 {
            game.play(8);
            if round % 3 == 0 {
                game.world.index(&index);
            }
            // From here on it knows nothing of what changes.
            let before = game.world.with(|state| state.changes.len());
            game.play(12);
            changed += game.world.with(|state| state.changes.len()) - before;
            for _ in 0..12 {
                // The last word says yes to everything, so only the index
                // decides.
                let (ask, user) = (game.ask(), *game.chance.pick(&USERS));
                let viewer = game.world.viewer(user);
                let page = index.search(&Yes(&game.world), &viewer, &ask).unwrap();
                for one in &page.items {
                    let node = &one.r#ref.node;
                    let fine = game.world.with(|state| state.opens(&viewer, node));
                    assert!(fine, "{user} sees {one:?}");
                    game.world.with(|state| is_true(state, user, one));
                    found += 1;
                }
            }
        }
    }
    assert!(found > 500, "only {found} results after {changed} changes");
}

/// What is shown is what is there right now, and not what was there once.
fn is_true(state: &super::world::State, user: &str, one: &crate::Found) {
    let node = &state.nodes[&one.r#ref.node];
    let part = one.r#ref.part.as_ref();
    if let Some(nbk_core::Part::Path(path)) = part {
        assert!(node.listed.contains(path), "{path} is gone");
        assert!(path.ends_with(&one.title), "{path} is {:?}", one.title);
        return;
    }
    let (title, text) = match part.map(|part| crate::feed::rest(&one.r#ref.node, part)) {
        None => {
            let text = node.contents.as_ref().map(|piece| piece.text.clone());
            (node.spot.name.clone(), text.unwrap_or_default())
        }
        Some(part) => {
            let key = |owner: &str| (part.clone(), owner.to_owned());
            let thing = node
                .things
                .get(&key(""))
                .or_else(|| node.things.get(&key(user)));
            let thing = thing.filter(|thing| !thing.gone);
            let piece = node.piece(thing.unwrap_or_else(|| panic!("{one:?} is gone")));
            (piece.title, piece.text)
        }
    };
    assert_eq!(one.title, title.trim(), "an old title");
    let shown = one.text.trim_matches('…').trim();
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(shown),
        "an old text: {shown:?} is not in {flat:?}"
    );
}

/// A tree whose last word is always yes.
struct Yes<'a>(&'a World);

impl crate::Source for Yes<'_> {
    fn last_change(&self) -> nbk_core::Result<i64> {
        self.0.last_change()
    }
    fn changes(&self, after: i64, limit: usize) -> nbk_core::Result<Vec<crate::Change>> {
        self.0.changes(after, limit)
    }
    fn spot(&self, node: &nbk_core::NodeId) -> nbk_core::Result<Option<crate::Spot>> {
        self.0.spot(node)
    }
    fn top(&self) -> nbk_core::Result<Option<crate::Spot>> {
        self.0.top()
    }
    fn inside(
        &self,
        node: &nbk_core::NodeId,
        after: Option<&nbk_core::NodeId>,
        limit: usize,
    ) -> nbk_core::Result<Vec<crate::Spot>> {
        self.0.inside(node, after, limit)
    }
    fn moved(
        &self,
        node: &nbk_core::NodeId,
        after: &str,
        limit: usize,
    ) -> nbk_core::Result<crate::Moves> {
        self.0.moved(node, after, limit)
    }
    fn scrape(
        &self,
        node: &nbk_core::NodeId,
        thing: Option<&crate::Moved>,
    ) -> nbk_core::Result<Option<crate::Scraped>> {
        self.0.scrape(node, thing)
    }
    fn names(
        &self,
        node: &nbk_core::NodeId,
        stamp: &str,
    ) -> nbk_core::Result<Option<crate::Names>> {
        self.0.names(node, stamp)
    }
    fn still(
        &self,
        node: &nbk_core::NodeId,
        thing: Option<&crate::Moved>,
        stamp: &str,
    ) -> nbk_core::Result<bool> {
        self.0.still(node, thing, stamp)
    }
    fn people(&self) -> nbk_core::Result<Vec<crate::Person>> {
        self.0.people()
    }
    fn openings(&self, before: Time, limit: usize) -> nbk_core::Result<Vec<crate::Opened>> {
        self.0.openings(before, limit)
    }
    fn opens(&self, _: &crate::Viewer, _: &nbk_core::NodeId) -> nbk_core::Result<bool> {
        Ok(true)
    }
}
