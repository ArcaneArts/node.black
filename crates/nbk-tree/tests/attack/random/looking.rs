//! What people see.

use super::Say::{Cannot, Yes};
use super::{World, differs, entry, gone, has, how, resolve};
use crate::model::{Id, Model, Node, What, refs_in, words_in};
use nbk_core::{Does, Error, Level, Needs, OPERATIONS};
use nbk_driver::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

impl World {
    /// Compares everything that says who may see what, for everybody.
    pub(super) async fn compare_all(&mut self) {
        let mut asks = Vec::new();
        for seat in 0..self.seats.len() {
            for id in self.model.nodes.keys() {
                asks.push((seat, id.clone()));
            }
        }
        for some in asks.chunks(64) {
            let mut answers = Vec::new();
            for (seat, id) in some.iter().cloned() {
                let (ground, caller) = (self.ground.clone(), self.seats[seat].caller.clone());
                answers.push(tokio::spawn(async move {
                    let ask = async |op: &str| ground.run(&caller, op, json!({ "ref": id })).await;
                    let all = [
                        ("get", ask("get").await),
                        ("list", ask("list").await),
                        ("get_access", ask("get_access").await),
                        ("describe", ask("describe").await),
                    ];
                    (seat, id, all)
                }));
            }
            for answer in answers {
                let (seat, id, all) = answer.await.unwrap();
                for (op, answer) in all {
                    self.compare(seat, op, &id, answer);
                }
            }
        }
    }

    fn compare(&mut self, n: usize, op: &str, id: &str, answer: nbk_core::Result<Value>) {
        let told = match &answer {
            Ok(it) => it.to_string(),
            Err(e) => format!("{e:?}"),
        };
        self.scan(n, &format!("{op} {id}"), &told);
        let (model, seat) = (&self.model, &self.seats[n]);
        let at = match op {
            "get" => id.to_owned(),
            _ => model.follow(seat, id).unwrap_or_default(),
        };
        let say = match model.nodes.contains_key(&at) {
            true => has(model, seat, &at, Level::Read, false),
            // A link to something that was deleted.
            false if model.works(seat) => Cannot,
            false => gone(model, seat),
        };
        let place = model.path(id);
        let start = format!("LOOK {op} {place} by {}", seat.name);
        let Ok(answer) = &answer else {
            // Only folders are listed by the core.
            let fine = op == "list" && say == Yes && !model.holds_nodes(&at);
            if how(&answer) != say && !fine {
                let wrong = format!("{start}: expected {say:?}, got {told}");
                self.wrong.push(wrong);
            }
            return;
        };
        let mut wrong = Vec::new();
        if say != Yes {
            wrong.push(format!("expected {say:?}"));
        }
        match op {
            "get" => wrong.extend(differs(&entry(model, seat, &at), answer)),
            "list" if model.holds_nodes(&at) => {
                let items = answer["items"].as_array().unwrap();
                let mut expected = model.children(&at);
                // What is in the trash is gone for whoever cannot put it back, and
                // they are not told that there is something either.
                expected.retain(|id| !model.in_trash(&at) || model.sees(seat, id));
                if items.len() != expected.len() {
                    wrong.push(format!("{} items, not {}", items.len(), expected.len()));
                }
                for (id, item) in expected.iter().zip(items) {
                    wrong.extend(differs(&entry(model, seat, id), item));
                }
            }
            "get_access" => {
                let level_in = |model: &Model, user: &str| model.level_of(user, &at);
                let mut open = model.clone();
                open.nodes.get_mut(&at).unwrap().limited = false;
                let (mut users, mut kept_out) = (BTreeMap::new(), BTreeMap::new());
                for user in model.nodes.keys().filter(|id| model.is_user(id)) {
                    match (level_in(model, user), level_in(&open, user)) {
                        (Some(level), _) => users.insert(user[5..].to_owned(), json!(level)),
                        (None, Some(level)) => kept_out.insert(user[5..].to_owned(), json!(level)),
                        _ => None,
                    };
                }
                // Links that anybody can use are only told to Admins.
                let admin = model.level(seat, &at) == Some(Level::Admin);
                let links = self.openings.iter().filter(|_| admin);
                let links = links.filter(|one| one.counts(model) && one.shows(model, &at));
                let links: BTreeSet<_> = links.map(|one| json!(one.id).to_string()).collect();
                let got = answer["links"].as_array().unwrap().iter();
                let got: BTreeSet<_> = got.map(|link| link["id"].to_string()).collect();
                if got != links {
                    wrong.push(format!("links: {links:?} is {got:?}"));
                }
                for (field, expected) in [("users", users), ("kept_out", kept_out)] {
                    let got = answer[field].as_array().unwrap().iter();
                    let got = got.map(|has| {
                        let id = has["user"]["id"].as_str().unwrap().to_owned();
                        (id, has["level"].clone())
                    });
                    let got: BTreeMap<_, _> = got.collect();
                    if got != expected {
                        wrong.push(format!("{field}: {expected:?} is {got:?}"));
                    }
                }
            }
            "describe" => {
                let level = model.level(seat, &at);
                wrong.extend(differs(&entry(model, seat, &at), &answer["entry"]));
                let may = answer["operations"].as_array().unwrap();
                for op in OPERATIONS {
                    let Needs::Level(needs) = op.needs else {
                        continue;
                    };
                    if may.contains(&json!(op.id)) != (level >= Some(needs)) {
                        wrong.push(format!("says the wrong thing about {}", op.id));
                    }
                }
            }
            _ => {}
        }
        if !wrong.is_empty() {
            self.wrong.push(format!("{start}: {}", wrong.join("; ")));
        }
    }

    /// Compares the lists of what somebody has everywhere.
    pub(super) async fn compare_lists(&mut self) {
        for n in 0..self.seats.len() {
            for (op, input) in [
                ("find", json!({ "kind": "board", "limit": 1000 })),
                ("shared", json!({ "limit": 1000 })),
                ("list_trash", json!({ "limit": 1000 })),
            ] {
                let answer = self.ground.run(&self.seats[n].caller, op, input).await;
                let told = format!("{answer:?}");
                self.scan(n, op, &told);
                let (model, seat) = (&self.model, &self.seats[n]);
                let fits = |id: &&Id| {
                    let node = &model.nodes[*id];
                    let above = node.parent.as_ref();
                    let closed = above.is_some_and(|above| !model.opens(seat, above));
                    let there = model.opens(seat, id) && !model.in_trash(id);
                    match op {
                        "find" => there && node.what == What::Board,
                        "shared" => there && closed && node.shares.contains_key(&seat.user),
                        _ => node.trashed && model.level(seat, id) >= Some(Level::Write),
                    }
                };
                let expected: BTreeSet<_> = model.nodes.keys().filter(fits).collect();
                let Ok(answer) = &answer else {
                    if how(&answer) != gone(model, seat) || model.works(seat) {
                        self.wrong
                            .push(format!("LIST {op} by {}: {told}", seat.name));
                    }
                    continue;
                };
                let items = answer["items"].as_array().unwrap().iter();
                let got: BTreeSet<_> = items.map(|it| it["ref"].as_str().unwrap()).collect();
                let same = got.len() == expected.len()
                    && expected.iter().all(|id| got.contains(id.as_str()));
                if !same || !model.works(seat) {
                    self.wrong.push(format!(
                        "LIST {op} by {}: {expected:?} is {got:?}",
                        seat.name
                    ));
                }
            }
        }
    }

    /// Searches for words that are somewhere, and compares what is found with
    /// what the model says can be.
    pub(super) async fn compare_searches(&mut self) {
        self.ground.settle().await;
        for _ in 0..25 {
            let id = self.any_node();
            let node = &self.model.nodes[&id];
            let mut words: Vec<_> = words_in(&node.name).into_iter().collect();
            words.extend(node.says.iter().cloned());
            words.extend(node.drafting.values().cloned());
            if words.is_empty() {
                continue;
            }
            let word = self.dice.pick(&words);
            let n = self.dice.below(self.seats.len());
            let ask = json!({ "text": word, "limit": 200 });
            let caller = &self.seats[n].caller;
            let answer = self.ground.run(caller, "search", ask).await;
            let told = format!("{answer:?}");
            self.scan(n, &format!("search for {word}"), &told);
            let (model, seat) = (&self.model, &self.seats[n]);
            let there = |id: &str| {
                let node = model.nodes.get(id);
                node.is_some() && model.opens(seat, id) && !model.in_trash(id)
            };
            let has = |(id, node): &(&Id, &Node)| {
                let named = words_in(&node.name).contains(&word);
                let own = node.drafting.get(&seat.user) == Some(&word);
                let says = named || own || node.says.contains(&word);
                says && there(id) && node.link.as_ref().is_none_or(|to| there(to))
            };
            let expected: BTreeSet<_> = match model.works(seat) {
                true => model.nodes.iter().filter(has).map(|(id, _)| id.clone()),
                false => continue,
            }
            .collect();
            let Ok(answer) = &answer else {
                self.wrong
                    .push(format!("SEARCH {word} by {}: {told}", seat.name));
                continue;
            };
            let items = answer["items"].as_array().unwrap().iter();
            let got = items.flat_map(|it| refs_in(it["ref"].as_str().unwrap()));
            let got: BTreeSet<_> = got.collect();
            if got != expected {
                let place = model.path(&id);
                self.wrong.push(format!(
                    "SEARCH {word} at {place} by {}: {expected:?} is {got:?}",
                    seat.name
                ));
            }
        }
    }

    /// Goes to places by path, also through links, to things in the trash and to
    /// things that are not there.
    pub(super) async fn walk(&mut self) {
        for _ in 0..10 {
            let n = self.dice.below(self.seats.len());
            let id = self.any_node();
            let mut path = self.model.path(&id);
            if let Some(to) = self.model.nodes[&id].link.clone()
                && self.model.nodes.contains_key(&to)
            {
                let inside = self.model.children(&to);
                if !inside.is_empty() {
                    let into = self.dice.pick(&inside);
                    path = format!("{path}/{}", self.model.nodes[&into].name);
                }
            }
            if self.dice.one_in(4) {
                path += "/nothing";
            }
            if path.is_empty() {
                continue;
            }
            let (model, seat) = (&self.model, &self.seats[n]);
            let (say, at) = match resolve(model, seat, &path) {
                Ok(at) => (has(model, seat, &at, Level::Read, false), at),
                Err(say) => (say, String::new()),
            };
            let get = json!({ "ref": path });
            let answer = self.ground.run(&seat.caller, "get", get).await;
            let same = answer.as_ref().is_ok_and(|it| it["ref"] == json!(at));
            if how(&answer) != say || say == Yes && !same {
                self.wrong.push(format!(
                    "PATH {path} by {}: expected {say:?}, got {answer:?}",
                    seat.name
                ));
            }
            let told = format!("{answer:?}");
            self.scan(n, &path, &told);
        }
    }

    /// Asks anything that only looks, and searches the answer for words that are
    /// none of their business. What the answer should be is not known here.
    pub(super) async fn pry(&mut self) {
        let looks = OPERATIONS.iter().filter(|op| op.does == Does::Looks);
        let looks: Vec<_> = looks.collect();
        for _ in 0..15 {
            let n = self.dice.below(self.seats.len());
            let op = self.dice.pick(&looks);
            let (at, other) = (self.any_node(), self.any_node());
            let users: Vec<_> = self.seats.iter().map(|seat| seat.user.clone()).collect();
            let user = self.dice.pick(&users)[5..].to_owned();
            let kind = self.dice.pick(&["note", "draft", "vote"]);
            let under = self.dice.one_in(2).then_some(other);
            let input = match op.id {
                "watch" => continue,
                "find" => json!({ "under": under }),
                "search" | "suggest" => json!({ "text": "u", "under": under }),
                "list_trash" | "activity" => json!({ "under": under }),
                "kinds"
                | "shared"
                | "me"
                | "users"
                | "notices"
                | "get_notice_settings"
                | "get_choices"
                | "imports"
                | "copies"
                | "get_backups"
                | "calls"
                | "copies" => {
                    json!({})
                }
                "changes" => json!({ "after": self.dice.one_in(4).then_some(0) }),
                "read_notice" => json!({ "id": self.dice.below(30).to_string() }),
                "connections" | "opened_by" | "opened_in" | "given" => json!({ "user": user }),
                "get_job" | "job_output" => json!({ "id": self.dice.below(30).to_string() }),
                "get_record" => json!({ "ref": format!("{at}#{kind}/mine") }),
                "query" | "tally" => json!({ "ref": at, "query": { "kind": kind } }),
                "record_changes" => json!({ "ref": at, "after": 0 }),
                "near" | "piece_hashes" => json!({ "ref": at, "hash": "0".repeat(64) }),
                "may_give" => json!({ "permits": [] }),
                "read" => json!({ "ref": at, "rev": self.dice.one_in(3).then_some(1) }),
                _ => json!({ "ref": at }),
            };
            let asked = format!("{} {input}", op.id);
            let answer = self.ground.run(&self.seats[n].caller, op.id, input).await;
            if let Err(Error::BadInput { why, .. }) = &answer
                && (why.contains("required") || why.contains("no such field"))
            {
                self.wrong
                    .push(format!("the test asks wrongly: {asked}: {why}"));
            }
            let told = answer.map_or_else(|e| format!("{e:?}"), |it| it.to_string());
            self.scan(n, &asked, &told);
        }
    }
}
