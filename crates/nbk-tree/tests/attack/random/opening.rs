//! Links that show something to anybody. They are made and ended at random. After
//! every step somebody who has nothing but the link tries it, and now and then
//! looks at everything there is.

use super::Say::{Cannot, Yes};
use super::{Seat, World, has, how};
use crate::model::{Id, Model, What, refs_in, words_in};
use nbk_core::{Accounts, Error, Level};
use nbk_driver::{Value, json};
use std::collections::BTreeSet;

/// A link, and what it should do.
#[derive(Clone)]
pub(super) struct Opening {
    pub id: String,
    key: String,
    /// Nothing if whoever made it gave it no name.
    pub name: String,
    to: Id,
    maker: Id,
    /// What had a list of its own on the way to it when it was made.
    within: BTreeSet<Id>,
    until: Option<i64>,
    /// The AI or the script that made it.
    through: Option<String>,
    ended: bool,
}

/// Whether something has a list of its own.
fn has_list(model: &Model, id: &Id) -> bool {
    model.nodes[id].limited || model.is_user(id)
}

fn lists(model: &Model, id: &str) -> BTreeSet<Id> {
    let mut up = model.up(id);
    up.retain(|one| has_list(model, one));
    up.into_iter().collect()
}

impl Opening {
    /// Whether it opens anything at all right now.
    pub fn counts(&self, model: &Model) -> bool {
        let there = model.nodes.contains_key(&self.to) && !model.off.contains(&self.maker);
        let cut = self
            .through
            .as_ref()
            .is_some_and(|id| model.cut.contains(id));
        let over = cut || self.ended || self.until.is_some_and(|end| model.now >= end);
        there
            && !over
            && model.level_of(&self.maker, &self.to) == Some(Level::Admin)
            && lists(model, &self.to).is_subset(&self.within)
    }

    /// Whether somebody may hear what it is called: whoever made it, whoever
    /// manages accounts, and every Admin of what it leads to or of something in
    /// there.
    pub fn is_told_to(&self, model: &Model, seat: &Seat) -> bool {
        let decides = |id: &Id| model.level(seat, id) == Some(Level::Admin);
        let shown = |id: &Id| model.nodes.contains_key(&self.to) && model.is_in(id, &self.to);
        let mut all = model.nodes.keys();
        self.maker == seat.user || all.any(|id| (id == "node:users" || shown(id)) && decides(id))
    }

    /// Whether a node is part of what it shows.
    pub fn shows(&self, model: &Model, id: &str) -> bool {
        let up = model.up(id);
        let Some(steps) = up.iter().position(|one| *one == self.to) else {
            return false;
        };
        !up[..steps].iter().any(|one| has_list(model, one)) && !model.in_trash(id)
    }
}

impl World {
    pub(super) async fn open_up(&mut self, seat: usize) {
        if !self.openings.is_empty() && self.dice.one_in(5) {
            return self.end_one(seat).await;
        }
        let at = self.some_node(seat, Level::Admin);
        let who = self.seats[seat].clone();
        let Some(to) = self.model.follow(&who, &at) else {
            return;
        };
        let mut say = has(&self.model, &who, &to, Level::Admin, true);
        if say == Yes && who.really.is_some() {
            say = Cannot;
        }
        let end = self.model.now + 1 + self.dice.below(6000) as i64;
        let until = self.dice.one_in(3).then_some(end);
        // Without a name nobody may learn from it what the folder is called.
        let name = match self.dice.one_in(3) {
            true => None,
            false => Some(self.word()),
        };
        let input = json!({ "ref": at, "name": name, "until": until });
        let mut made = None;
        let then = |_: &mut Model, answer: &Value| made = Some(answer.clone());
        self.act(seat, "make_link", input, say, &to, None, then)
            .await;
        if let Some(made) = made {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            self.openings.push(Opening {
                id: text(&made["connection"]["id"]),
                key: text(&made["key"]),
                name: name.unwrap_or_default(),
                within: lists(&self.model, &to),
                to,
                maker: who.user,
                until,
                through: who.connection,
                ended: false,
            });
            // From here on, and not only after the next step.
            for (seat, ear) in self.seats.iter().zip(&mut self.ears) {
                if self.model.works(seat) {
                    ear.learn(&self.model, seat, &self.openings);
                }
            }
        }
    }

    async fn end_one(&mut self, seat: usize) {
        let n = self.dice.below(self.openings.len());
        let one = self.openings[n].clone();
        if !self.model.nodes.contains_key(&one.to) {
            return;
        }
        let say = has(&self.model, &self.seats[seat], &one.to, Level::Admin, true);
        let input = json!({ "ref": one.to, "id": one.id });
        let mut ended = one.ended;
        let then = |_: &mut Model, _: &Value| ended = true;
        self.act(seat, "end_link", input, say, &one.to, None, then)
            .await;
        self.openings[n].ended = ended;
    }

    /// Tries every link. `all` looks at everything there is with it, and not only
    /// at what it leads to.
    pub(super) async fn try_links(&mut self, all: bool) {
        for one in self.openings.clone() {
            let place = match self.model.nodes.contains_key(&one.to) {
                true => self.model.path(&one.to),
                false => "something that is gone".into(),
            };
            let start = format!("OPEN {} to {place}", one.id);
            let opened = self.ground.tree.open_link(&one.key).await;
            let counts = one.counts(&self.model);
            let anybody = match (opened, counts) {
                (Ok(anybody), true) => anybody,
                (Err(Error::SignedOut), false) => continue,
                (got, _) => {
                    let got = got.map(drop);
                    self.wrong
                        .push(format!("{start}: should count: {counts}, got {got:?}"));
                    continue;
                }
            };
            // What a link leads to is the top for whoever has it.
            let first = self
                .ground
                .run(&anybody, "get", json!({ "ref": "/" }))
                .await;
            let shows = one.shows(&self.model, &one.to);
            let right = match &first {
                Ok(first) => shows && first["ref"] == *one.to && first["above"] == json!([]),
                Err(_) => !shows,
            };
            if !right {
                self.wrong
                    .push(format!("{start}: should show: {shows}, got {first:?}"));
            }
            if all {
                self.look_through(&start, &one, &anybody).await;
            }
        }
    }

    async fn look_through(&mut self, start: &str, one: &Opening, anybody: &nbk_core::Caller) {
        let model = self.model.clone();
        let mut shown = model.all();
        shown.retain(|id| one.shows(&model, id));
        // Names and what is in there now. Not what was, and nobody's name.
        let (mut words, mut refs) = (BTreeSet::new(), BTreeSet::new());
        for id in &shown {
            let node = &model.nodes[id];
            words.extend(words_in(&node.name));
            words.extend(node.says.iter().flat_map(|text| words_in(text)));
            refs.insert(id.clone());
            refs.extend(node.link.clone());
        }
        for id in model.all() {
            let opens = shown.contains(&id);
            for op in ["get", "list", "read"] {
                let what = model.nodes[&id].what;
                let fine = match op {
                    "get" => true,
                    "list" => model.holds_nodes(&id),
                    _ => what == What::Text,
                };
                let got = self.ground.run(anybody, op, json!({ "ref": id })).await;
                let told = match &got {
                    Ok(got) => got.to_string(),
                    Err(e) => format!("{e:?}"),
                };
                let place = model.path(&id);
                if opens && fine && got.is_err() || !opens && got.is_ok() {
                    let went = how(&got);
                    self.wrong.push(format!(
                        "{start}: {op} {place}: open: {opens}, got {went:?}"
                    ));
                }
                let mut leaks: Vec<_> = words_in(&told).difference(&words).cloned().collect();
                let known = |other: &Id| refs.contains(other) || *other == id;
                leaks.extend(refs_in(&told).into_iter().filter(|other| !known(other)));
                if !leaks.is_empty() {
                    self.wrong
                        .push(format!("{start}: {op} {place} told {leaks:?}: {told}"));
                }
                let Ok(got) = got else { continue };
                if op == "get" && (got["level"] != "read" || !got["changed_by"].is_null()) {
                    self.wrong.push(format!("{start}: {op} {place} is {told}"));
                }
                if op == "list" && fine {
                    let items = got["items"].as_array().unwrap().iter();
                    let items = items.map(|item| item["ref"].as_str().unwrap().to_owned());
                    let mut expected = model.children(&id);
                    expected.retain(|id| one.shows(&model, id));
                    if items.collect::<Vec<_>>() != expected {
                        self.wrong
                            .push(format!("{start}: {op} {place} is {told}, not {expected:?}"));
                    }
                }
            }
        }
    }
}
