//! Several people, AIs and scripts do whatever comes to mind, while everybody
//! looks and listens. Every answer is compared with [`Model`].
//!
//! Every name, text and draft is a word that is used only once. So whatever
//! somebody is told, by any operation, an error or an event, can be searched for
//! words that they were never allowed to know.
//!
//! `ATTACK_SEED` repeats a run, and `ATTACK_STEPS` makes it longer.

use crate::ground::{Ground, browser};
use crate::model::{Id, Model, Node, Seat, Share, What, words_in};
use nbk_core::{Accounts, Core, Does, Error, Event, Events, Level, Needs, OPERATIONS, op};
use nbk_driver::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

/// Numbers that look random and are the same for the same seed.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

/// How something went, or how it should.
#[derive(Clone, Debug, PartialEq)]
enum Say {
    Yes,
    /// They may not.
    No(Level),
    /// They may, and it does not work that way.
    Cannot,
    SignedOut,
}

use Say::{Cannot, No, SignedOut, Yes};

fn how<T>(answer: &nbk_core::Result<T>) -> Say {
    match answer {
        Ok(_) => Yes,
        Err(Error::NoAccess { needs }) => No(*needs),
        Err(Error::SignedOut) => SignedOut,
        Err(_) => Cannot,
    }
}

/// Whether a seat has a level at a node. If it is closed, that is all there is to
/// say, so it does not matter what else would have been needed.
fn has(model: &Model, seat: &Seat, id: &str, needs: Level) -> Say {
    if !model.works(seat) {
        return gone(model, seat);
    }
    match model.level(seat, id) {
        None => No(Level::Read),
        Some(level) if level < needs => No(needs),
        Some(_) => Yes,
    }
}

/// What somebody hears who is not let in at all.
fn gone(model: &Model, seat: &Seat) -> Say {
    let runs = |who: &Id| model.level_of(who, &model.top) == Some(Level::Admin);
    match &seat.really {
        Some(really) if !model.off.contains(really) && !runs(really) => No(Level::Admin),
        _ => SignedOut,
    }
}

/// A node as somebody should see it.
fn entry(model: &Model, seat: &Seat, id: &str) -> Value {
    let node = &model.nodes[id];
    let level = model.level(seat, id);
    let mut out = json!({
        "ref": id, "name": node.name, "holds_nodes": model.holds_nodes(id), "level": level,
    });
    let more = if level.is_none() {
        json!({
            "above": [], "limited": false, "link": null, "total": null, "bytes": null, "rev": null,
            "inside": null, "made": null, "changed": null, "changed_by": null, "trashed": null,
        })
    } else {
        let above = model.up(id).into_iter().skip(1);
        let above = above.take_while(|up| model.opens(seat, up));
        let above = above.map(|up| json!({ "ref": up, "name": model.nodes[&up].name }));
        let mut above: Vec<_> = above.collect();
        above.reverse();
        json!({
            "above": above, "limited": node.limited, "link": node.link,
            "total": model.total(seat, id),
        })
    };
    let more = more.as_object().unwrap().clone();
    out.as_object_mut().unwrap().extend(more);
    out
}

/// What is different about an entry, if anything is.
fn differs(expected: &Value, got: &Value) -> Option<String> {
    let fields = expected.as_object().unwrap().iter();
    let wrong = fields.filter(|(field, value)| got[field.as_str()] != **value);
    let wrong = wrong.map(|(field, value)| format!("{field}: {value} is {}", got[field.as_str()]));
    let wrong: Vec<_> = wrong.collect();
    (!wrong.is_empty()).then(|| wrong.join(", "))
}

struct World {
    ground: Arc<Ground>,
    model: Model,
    seats: Vec<Seat>,
    dice: Dice,
    words: u64,
    /// A board everybody can read. What is said here says that everything before
    /// it was heard.
    pulse: Id,
    ears: Vec<Ear>,
    log: Vec<String>,
    wrong: Vec<String>,
}

/// What one seat knows and hears.
#[derive(Default)]
struct Ear {
    events: Option<Box<dyn Events>>,
    /// What it hears first happened before it listened.
    late: bool,
    /// Every word it was ever allowed to know.
    known: BTreeSet<String>,
    // Since it was last asked what it heard:
    /// What it could see at some moment.
    saw: BTreeSet<Id>,
    /// What it could open all the time.
    kept: BTreeSet<Id>,
    /// Whether it was gone at some moment.
    gone: bool,
    /// What was changed that it should have heard of.
    due: BTreeSet<Id>,
    /// Whether something changed that it saw before or sees now.
    news: bool,
}

fn bare(parent: Option<&str>, name: &str, what: What) -> Node {
    Node {
        parent: parent.map(str::to_owned),
        name: name.to_owned(),
        what,
        limited: false,
        shares: BTreeMap::new(),
        link: None,
        bytes: 0,
        words: BTreeSet::new(),
        drafts: BTreeMap::new(),
    }
}

const FOR_GOOD: Share = Share {
    level: Level::Admin,
    only_here: false,
    until: None,
};

/// How many bytes a record with one field takes.
fn size_of(field: &str, text: &str) -> u64 {
    json!({ field: text }).to_string().len() as u64
}

impl World {
    async fn new(seed: u64) -> Self {
        let ground = Arc::new(Ground::new().await);
        let me = ground.ok(&ground.dana, "me", json!({})).await;
        let top = me["top"]["ref"].as_str().unwrap().to_owned();
        let users = me["users"].as_str().unwrap().to_owned();
        let id = |user: &nbk_core::UserId| format!("node:{user}");
        let (sam, lee) = (ground.person("Sam").await, ground.person("Lee").await);
        let (dana, sams, lees) = (id(&ground.dana.user), id(&sam.user), id(&lee.user));
        ground.avatar("Claude").await;
        let claude = json!({ "text": "claude" });
        let claude = ground.ok(&ground.dana, "users", claude).await;
        let claude = format!("node:{}", claude["items"][0]["id"].as_str().unwrap());

        let mut nodes = BTreeMap::new();
        let mut first = bare(None, "Tidewater", What::Folder);
        first.shares.insert(dana.clone(), FOR_GOOD);
        nodes.insert(top.clone(), first);
        nodes.insert(users.clone(), bare(Some(&top), "users", What::Folder));
        for (user, name, what) in [
            (&dana, "dana", What::Person),
            (&sams, "sam", What::Person),
            (&lees, "lee", What::Person),
            (&claude, "claude", What::Avatar),
        ] {
            let mut node = bare(Some(&users), name, what);
            if what == What::Avatar {
                node.shares.insert(dana.clone(), FOR_GOOD);
            }
            nodes.insert(user.clone(), node);
        }
        let pulse = ground.make("/", "pulse", "board").await;
        let mut heart = bare(Some(&top), "pulse", What::Board);
        for user in [&dana, &sams, &lees, &claude] {
            let level = match user == &dana {
                true => Level::Admin,
                false => Level::Read,
            };
            let give = json!({ "ref": pulse, "user": user[5..], "level": level });
            ground.ok(&ground.dana, "share", give).await;
            heart
                .shares
                .insert(user.clone(), Share { level, ..FOR_GOOD });
        }
        nodes.insert(pulse.clone(), heart);

        let seat = |name, caller: &nbk_core::Caller| Seat {
            name,
            caller: caller.clone(),
            user: id(&caller.user),
            ai: false,
            most: Level::Admin,
            only: None,
            connection: None,
            really: None,
        };
        let mut world = Self {
            model: Model {
                now: ground.now(),
                top: top.clone(),
                nodes,
                off: BTreeSet::new(),
                cut: BTreeSet::new(),
            },
            seats: vec![
                seat("Dana", &ground.dana),
                seat("Sam", &sam),
                seat("Lee", &lee),
            ],
            dice: Dice(seed),
            words: 0,
            ears: vec![],
            pulse,
            log: vec![],
            wrong: vec![],
            ground: ground.clone(),
        };
        world.ears.resize_with(3, Ear::default);

        // Something to start with.
        let mut made = Vec::new();
        for (seat, at) in [(0, &top), (0, &top), (1, &sams), (1, &sams), (2, &lees)] {
            world.create(seat, at, What::Folder).await;
            let all = world.model.children(at);
            let new = all
                .into_iter()
                .find(|id| !made.contains(id) && !words_in(&world.model.nodes[id].name).is_empty());
            made.push(new.unwrap());
        }
        let connections = [
            ("Claude", 0, Some(&claude), "ai", Level::Admin, None),
            ("Sam's AI", 1, None, "ai", Level::Admin, None),
            ("Sam's small AI", 1, None, "ai", Level::Read, Some(2)),
            ("Lee's script", 2, None, "key", Level::Write, None),
            ("Dana's script", 0, None, "key", Level::Admin, Some(0)),
        ];
        for (name, by, user, kind, most, only) in connections {
            let only = only.map(|n: usize| vec![made[n].clone(), world.pulse.clone()]);
            let new = json!({
                "user": user.map(|user| &user[5..]), "name": name, "kind": kind, "level": most,
                "only": only,
            });
            let made = ground.ok(&world.seats[by].caller, "connect", new).await;
            let key = made["key"].as_str().unwrap();
            let caller = ground.tree.enter(key, None).await.unwrap();
            world.seats.push(Seat {
                ai: kind == "ai",
                most,
                only: only.map(BTreeSet::from_iter),
                connection: made["connection"]["id"].as_str().map(str::to_owned),
                ..seat(name, &caller)
            });
        }
        let (_, key) = ground
            .tree
            .admit(&ground.dana.user, browser())
            .await
            .unwrap();
        let as_sam = ground.tree.enter(&key, Some("sam")).await.unwrap();
        world.seats.push(Seat {
            really: Some(dana),
            ..seat("Dana as Sam", &as_sam)
        });
        let all = world.seats.len();
        world.ears.resize_with(all, Ear::default);
        world.start_over();
        world.listen().await;
        world
    }

    fn word(&mut self) -> String {
        self.words += 1;
        format!("u{}u", self.words)
    }

    /// Looks for words in an answer that this seat never could know, apart from
    /// what they said themselves.
    fn scan(&mut self, seat: usize, asked: &str, told: &str) {
        let (told, said) = (words_in(told), words_in(asked));
        let known = &self.ears[seat].known;
        let leaks = told.difference(known).filter(|word| !said.contains(*word));
        let leaks: Vec<_> = leaks.map(|word| self.about(word)).collect();
        if !leaks.is_empty() {
            let who = self.seats[seat].name;
            self.wrong
                .push(format!("LEAK {who} heard {leaks:?}: {asked}"));
        }
    }

    /// What a word is, for whoever reads that something is wrong.
    fn about(&self, word: &str) -> String {
        for (id, node) in &self.model.nodes {
            let place = self.model.path(id);
            if words_in(&node.name).contains(word) {
                return format!("the name of {place}");
            }
            if node.words.contains(word) {
                return format!("a text in {place}");
            }
            if node.drafts.values().any(|words| words.contains(word)) {
                return format!("a draft in {place}");
            }
        }
        format!("{word}, which something was called once")
    }

    // Doing things.

    /// Does something while others look, and compares how it went. If it worked,
    /// the model does it as well, also when it should not have worked.
    async fn act(
        &mut self,
        seat: usize,
        id: &str,
        input: Value,
        say: Say,
        about: &str,
        only_for: Option<Id>,
        then: impl FnOnce(&mut Model, &Value),
    ) {
        let asked = format!("{id} {input}");
        let before = self.model.clone();
        let mut looks = Vec::new();
        for _ in 0..4 {
            let who = self.dice.below(self.seats.len());
            let at = self.any_node();
            let (ground, caller) = (self.ground.clone(), self.seats[who].caller.clone());
            let get = json!({ "ref": at });
            let look = async move { ground.run(&caller, "get", get).await };
            looks.push((who, at, tokio::spawn(look)));
        }
        let who = self.seats[seat].clone();
        let answer = self.ground.run(&who.caller, id, input).await;
        let went = how(&answer);
        self.log.push(format!("{}: {asked} -> {went:?}", who.name));
        if went != say {
            let got: String = format!("{answer:?}").chars().take(200).collect();
            let place = self.model.path(about);
            self.wrong.push(format!(
                "ACT {} at {place}: {asked}: expected {say:?}, got {got}",
                who.name
            ));
        }
        if let Ok(answer) = &answer {
            then(&mut self.model, answer);
            self.after_a_change(&before, about, only_for);
        }
        let told = answer.map_or_else(|e| format!("{e:?}"), |it| it.to_string());
        self.scan(seat, &asked, &told);
        // They see how it was or how it is.
        for (who, at, look) in looks {
            let look = look.await.unwrap();
            let seat = &self.seats[who];
            let seen = look.as_ref().map(|it| it["level"].clone()).ok();
            let fits = |model: &Model| {
                let level = model.level(seat, &at).map(|level| json!(level));
                how(&look) == has(model, seat, &at, Level::Read)
                    && (seen.is_none() || seen == level)
            };
            if !fits(&before) && !fits(&self.model) {
                let place = before.path(&at);
                self.wrong.push(format!(
                    "DURING {asked}: {} at {place} got {:?} {seen:?}",
                    seat.name,
                    how(&look)
                ));
            }
        }
    }

    /// Notes what everybody may know and hear about now.
    fn after_a_change(&mut self, before: &Model, about: &str, only_for: Option<Id>) {
        let model = &self.model;
        let mut changed: Vec<_> = model.nodes.iter().collect();
        changed.retain(|(id, node)| before.nodes.get(*id) != Some(node));
        let changed: BTreeSet<_> = changed.into_iter().map(|(id, _)| id).collect();
        for (seat, ear) in self.seats.iter().zip(&mut self.ears) {
            if !model.works(seat) {
                ear.gone = true;
                continue;
            }
            ear.known.extend(model.words(seat));
            let mine = only_for.as_ref().is_none_or(|user| *user == seat.user);
            let mut near = false;
            for id in model.nodes.keys() {
                let opens = model.opens(seat, id);
                if model.sees(seat, id) {
                    ear.saw.insert(id.clone());
                    near |= id == about || changed.contains(id);
                }
                if !opens {
                    ear.kept.remove(id);
                } else if !before.nodes.contains_key(id) {
                    ear.kept.insert(id.clone());
                }
                if opens && mine && changed.contains(id) {
                    ear.due.insert(id.clone());
                }
            }
            let was = before.nodes.contains_key(about) && before.sees(seat, about);
            let all = |model: &Model| -> Vec<_> {
                let nodes = before.nodes.keys();
                nodes.map(|id| model.level(seat, id)).collect()
            };
            ear.news |= near || was || all(before) != all(model);
        }
    }

    /// From now on, only what happens from now on.
    fn start_over(&mut self) {
        let model = &self.model;
        for (seat, ear) in self.seats.iter().zip(&mut self.ears) {
            let nodes = || model.nodes.keys().cloned();
            ear.saw = nodes().filter(|id| model.sees(seat, id)).collect();
            ear.kept = nodes().filter(|id| model.opens(seat, id)).collect();
            ear.gone = !model.works(seat);
            ear.due.clear();
            ear.news = false;
            if !ear.gone {
                ear.known.extend(model.words(seat));
            }
        }
    }

    /// Starts listening for everybody who does not and can.
    async fn listen(&mut self) {
        for n in 0..self.seats.len() {
            if self.ears[n].events.is_some() || !self.model.works(&self.seats[n]) {
                continue;
            }
            // Sometimes like a device that comes back after a while.
            let late = self.dice.one_in(3);
            let after = late.then(|| self.dice.below(60) as i64);
            let watch = op::Watch { on: vec![], after };
            let caller = &self.seats[n].caller;
            let events = self.ground.tree.watch(caller, watch).await.unwrap();
            self.ears[n].events = Some(events);
            self.ears[n].late = late;
        }
    }

    /// Asks everybody what they heard since the last time.
    async fn hear(&mut self) {
        let word = self.word();
        let add = json!({ "ref": self.pulse, "action": "add", "input": { "title": word } });
        let said = self.ground.ok(&self.seats[0].caller, "call", add).await;
        let number = said["change"].as_i64();
        let heart = self.model.nodes.get_mut(&self.pulse).unwrap();
        heart.bytes += size_of("title", &word);
        heart.words.insert(word);
        for ear in &mut self.ears {
            ear.known.extend(heart.words.iter().cloned());
        }
        for n in 0..self.seats.len() {
            let Some(mut events) = self.ears[n].events.take() else {
                continue;
            };
            let name = self.seats[n].name;
            let mut heard = BTreeSet::new();
            let mut ended = false;
            loop {
                let next = tokio::time::timeout(Duration::from_secs(60), events.next());
                let Ok(next) = next.await else {
                    self.wrong
                        .push(format!("EARS {name} heard nothing for a minute"));
                    ended = true;
                    break;
                };
                let Some(event) = next else {
                    if !self.ears[n].gone {
                        self.wrong.push(format!("EARS {name} was cut off"));
                    }
                    ended = true;
                    break;
                };
                self.scan(n, "watch", &format!("{event:?}"));
                match event {
                    Event::Changed { it, .. } if it.change == number => break,
                    Event::Changed { it, parent } => {
                        let at = it.r#ref.to_string();
                        let parent = parent.map(|parent| format!("node:{parent}"));
                        for id in [Some(&at), parent.as_ref()].into_iter().flatten() {
                            if !self.ears[n].saw.contains(id) && !self.ears[n].late {
                                let place = self.model.path(id);
                                self.wrong
                                    .push(format!("EARS {name} heard of {place}: {it:?}"));
                            }
                        }
                        heard.insert(at);
                    }
                    Event::Access if !self.ears[n].news && !self.ears[n].late => {
                        self.wrong
                            .push(format!("EARS {name} heard Access for nothing"));
                    }
                    Event::Behind => {
                        ended = true;
                        break;
                    }
                    _ => {}
                }
            }
            let ear = &self.ears[n];
            if !ended && !ear.gone {
                let missed = ear.due.iter().filter(|id| ear.kept.contains(*id));
                let missed: Vec<_> = missed.filter(|id| !heard.contains(*id)).collect();
                if !missed.is_empty() {
                    let missed: Vec<_> = missed.iter().map(|id| self.model.path(id)).collect();
                    self.wrong
                        .push(format!("EARS {name} did not hear of {missed:?}"));
                }
            }
            if !ended {
                self.ears[n].events = Some(events);
                self.ears[n].late = false;
            }
        }
        self.start_over();
        self.listen().await;
    }

    fn any_node(&mut self) -> Id {
        let all: Vec<_> = self.model.nodes.keys().cloned().collect();
        self.dice.pick(&all)
    }

    /// A node to do something with. Half the time one where that has a chance.
    fn some_node(&mut self, seat: usize, needs: Level) -> Id {
        let model = &self.model;
        let can = |id: &&Id| model.level(&self.seats[seat], id) >= Some(needs);
        let all: Vec<_> = model.nodes.keys().filter(can).cloned().collect();
        let id = match all.is_empty() || self.dice.one_in(4) {
            true => self.any_node(),
            false => self.dice.pick(&all),
        };
        // Otherwise nobody could say when everything was heard.
        if id == self.pulse {
            return self.model.top.clone();
        }
        id
    }

    /// One way to name a node.
    fn name_it(&mut self, id: &str) -> String {
        if !self.dice.one_in(3) {
            return id.to_owned();
        }
        let path = self.model.path(id);
        match path.is_empty() {
            true => "/".into(),
            false if self.dice.one_in(3) => path.to_uppercase(),
            false => path,
        }
    }

    /// Whether something can get a name in a folder. `me` may have it already.
    fn fits(&self, folder: &str, name: &str, me: Option<&str>) -> Say {
        let users = self.model.nodes[folder].name == "users";
        if !self.model.holds_nodes(folder) || users {
            return Cannot;
        }
        match self.model.child(folder, name) {
            Some(other) if Some(other.as_str()) != me => Cannot,
            _ => Yes,
        }
    }

    /// A new name, or now and then one that is in use.
    fn new_name(&mut self, folder: &str) -> String {
        let there = self.model.children(folder);
        if !there.is_empty() && self.dice.one_in(8) {
            let one = self.dice.pick(&there);
            return self.model.nodes[&one].name.to_uppercase();
        }
        self.word()
    }

    async fn create(&mut self, seat: usize, at: &str, what: What) {
        let asked = self.name_it(at);
        let at = self.model.follow(&self.seats[seat], at);
        let name = self.new_name(&at);
        let mut say = has(&self.model, &self.seats[seat], &at, Level::Write);
        if say == Yes {
            say = self.fits(&at, &name, None);
        }
        let mut new = json!({ "in": asked, "name": name });
        let mut node = bare(Some(&at), &name, what);
        match what {
            What::Text => {
                let text = self.word();
                new["text"] = json!(text);
                node.bytes = text.len() as u64;
                node.words.insert(text);
            }
            What::Board => new["kind"] = json!("board"),
            _ => new["kind"] = json!("folder"),
        }
        let then = |model: &mut Model, made: &Value| {
            let id = made["entry"]["ref"].as_str().unwrap();
            model.nodes.insert(id.to_owned(), node);
        };
        self.act(seat, "create", new, say, &at, None, then).await;
    }

    async fn link(&mut self, seat: usize) {
        let folder = self.some_node(seat, Level::Write);
        let to = self.some_node(seat, Level::Read);
        let who = &self.seats[seat];
        let (at, leads) = (self.model.follow(who, &folder), self.model.follow(who, &to));
        let mut say = has(&self.model, who, &at, Level::Write);
        let name = self.word();
        if say == Yes {
            say = self.fits(&at, &name, None);
        }
        if say == Yes {
            say = has(&self.model, &self.seats[seat], &leads, Level::Read);
        }
        let new = json!({ "in": folder, "to": to, "name": name });
        let mut node = bare(Some(&at), &name, What::Link);
        node.link = Some(leads);
        let then = |model: &mut Model, made: &Value| {
            let id = made["ref"].as_str().unwrap();
            model.nodes.insert(id.to_owned(), node);
        };
        self.act(seat, "link", new, say, &at, None, then).await;
    }

    /// Whether a node may go to another folder. Nobody may get further than they
    /// are now, in anything that goes along, unless an Admin of it says so.
    fn may_go(&self, seat: usize, id: &str, to: &str) -> Say {
        let mut after = self.model.clone();
        after.nodes.get_mut(id).unwrap().parent = Some(to.to_owned());
        let users = self.model.nodes.keys().filter(|id| self.model.is_user(id));
        let users: Vec<_> = users.collect();
        for one in self.model.below(id) {
            let more = |user: &&Id| after.level_of(user, &one) > self.model.level_of(user, &one);
            let decides = self.model.level(&self.seats[seat], &one) == Some(Level::Admin);
            if !decides && users.iter().any(more) {
                return Cannot;
            }
        }
        Yes
    }

    async fn move_it(&mut self, seat: usize) {
        let id = self.some_node(seat, Level::Write);
        let to = (!self.dice.one_in(4)).then(|| self.some_node(seat, Level::Write));
        let who = self.seats[seat].clone();
        let from = self.model.nodes[&id].parent.clone();
        let goes = to.as_ref().map(|to| self.model.follow(&who, to));
        let goes = goes.or(from.clone()).unwrap_or_default();
        let renames = to.is_none() || self.dice.one_in(3);
        let name = match renames && !goes.is_empty() {
            true => self.new_name(&goes),
            false => self.model.nodes[&id].name.clone(),
        };
        let mut say = has(&self.model, &who, &id, Level::Write);
        let fixed = from.is_none() || self.model.is_user(&id) || id == self.users();
        if say == Yes && fixed {
            say = Cannot;
        }
        if say == Yes && to.is_some() {
            say = has(&self.model, &who, &goes, Level::Write);
        }
        if say == Yes && to.is_some() {
            say = self.fits(&goes, "nobody has this name", None);
            if self.model.is_in(&goes, &id) {
                say = Cannot;
            }
        }
        if say == Yes && from.as_deref() != Some(&goes) {
            say = self.may_go(seat, &id, &goes);
        }
        if say == Yes {
            say = self.fits(&goes, &name, Some(&id));
        }
        let asked = self.name_it(&id);
        let new = json!({ "ref": asked, "to": to, "name": renames.then_some(&name) });
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            let node = model.nodes.get_mut(&id).unwrap();
            node.parent = Some(goes);
            node.name = name;
        };
        self.act(seat, "move", new, say, &place, None, then).await;
    }

    fn users(&self) -> Id {
        self.model.child(&self.model.top, "users").unwrap()
    }

    async fn share(&mut self, seat: usize, give: bool) {
        let at = self.some_node(seat, Level::Admin);
        let id = self.model.follow(&self.seats[seat], &at);
        let users: Vec<_> = self.model.nodes.keys().cloned().collect();
        let users: Vec<_> = users
            .into_iter()
            .filter(|id| self.model.is_user(id))
            .collect();
        let user = self.dice.pick(&users);
        if user == self.seats[0].user && (id == self.model.top || self.model.is_user(&id)) {
            // Somebody has to be there for the rest of the test.
            return;
        }
        let end = self.model.now + self.dice.below(4000) as i64 - 500;
        let levels = [Level::Read, Level::Read, Level::Write, Level::Admin];
        let share = Share {
            level: self.dice.pick(&levels),
            only_here: self.dice.one_in(4),
            until: self.dice.one_in(4).then_some(end),
        };
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Admin);
        let steady = give && share.level == Level::Admin && !share.only_here;
        let steady = steady && share.until.is_none();
        let odd = give && share.only_here && !self.model.holds_nodes(&id);
        let over = give && share.until.is_some_and(|end| end <= self.model.now);
        if say == Yes && (odd || over || !steady && self.model.locks_out(&id, &user)) {
            say = Cannot;
        }
        let asked = self.name_it(&at);
        let mut input = json!({ "ref": asked, "user": user[5..] });
        if give {
            input["level"] = json!(share.level);
            input["only_here"] = json!(share.only_here);
            input["until"] = json!(share.until);
        }
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            let shares = &mut model.nodes.get_mut(&id).unwrap().shares;
            match give {
                true => shares.insert(user, share),
                false => shares.remove(&user),
            };
        };
        let op = if give { "share" } else { "unshare" };
        self.act(seat, op, input, say, &place, None, then).await;
    }

    async fn limit(&mut self, seat: usize) {
        let at = self.some_node(seat, Level::Admin);
        let id = self.model.follow(&self.seats[seat], &at);
        let on = !self.model.nodes[&id].limited;
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Admin);
        if say == Yes && (id == self.model.top || self.model.is_user(&id)) {
            say = Cannot;
        }
        let input = json!({ "ref": at, "on": on });
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            model.nodes.get_mut(&id).unwrap().limited = on;
        };
        self.act(seat, "limit", input, say, &place, None, then)
            .await;
    }

    async fn put_in(&mut self, seat: usize) {
        let which = self.dice.pick(&["write", "add", "draft"]);
        let needs = match which {
            "draft" => Level::Read,
            _ => Level::Write,
        };
        let mut at = self.some_node(seat, needs);
        // Most nodes are something else.
        for _ in 0..20 {
            let fits = match self.model.nodes[&at].what {
                What::Text => which == "write",
                What::Board => which != "write",
                _ => false,
            };
            if fits {
                break;
            }
            at = self.some_node(seat, needs);
        }
        let id = self.model.follow(&self.seats[seat], &at);
        let what = self.model.nodes[&id].what;
        let mut say = has(&self.model, &self.seats[seat], &id, needs);
        let (kind, op) = match which {
            "write" => (What::Text, "write"),
            _ => (What::Board, "call"),
        };
        if what != kind {
            // Whether it is closed comes first, and then what it is.
            let level = if op == "write" {
                Level::Write
            } else {
                Level::Read
            };
            say = has(&self.model, &self.seats[seat], &id, level);
            if say == Yes {
                // A folder is a file to this driver, and nobody writes one here.
                return;
            }
        }
        let word = self.word();
        let input = match which {
            "write" => json!({ "ref": at, "text": word }),
            "add" => json!({ "ref": at, "action": "add", "input": { "title": word } }),
            _ => json!({ "ref": at, "action": "draft", "input": { "text": word } }),
        };
        let user = self.seats[seat].user.clone();
        let only_for = (which == "draft").then(|| user.clone());
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            let node = model.nodes.get_mut(&id).unwrap();
            match which {
                "write" => node.bytes = word.len() as u64,
                "add" => node.bytes += size_of("title", &word),
                _ => {
                    node.drafts.entry(user).or_default().insert(word);
                    return;
                }
            }
            node.words.insert(word);
        };
        self.act(seat, op, input, say, &place, only_for, then).await;
    }

    async fn turn(&mut self, seat: usize) {
        let users: Vec<_> = self.seats[1..4]
            .iter()
            .map(|seat| seat.user.clone())
            .collect();
        let user = self.dice.pick(&users);
        let on = self.model.off.contains(&user) || self.dice.one_in(5);
        let who = &self.seats[seat];
        let mut say = has(&self.model, who, &self.users(), Level::Admin);
        if matches!(say, No(_)) && self.model.works(who) {
            say = No(Level::Admin);
        }
        if say == Yes && !on && self.model.locks_out(&self.model.top, &user) {
            say = Cannot;
        }
        let input = json!({ "user": user[5..], "on": on });
        let place = user.clone();
        let then = |model: &mut Model, _: &Value| {
            match on {
                true => model.off.remove(&user),
                false => model.off.insert(user),
            };
        };
        self.act(seat, "turn_user", input, say, &place, None, then)
            .await;
    }

    async fn cut(&mut self, seat: usize) {
        let all = self
            .seats
            .iter()
            .filter(|seat| seat.connection.is_some())
            .cloned();
        let all: Vec<_> = all.collect();
        let other = self.dice.pick(&all);
        let id = other.connection.unwrap();
        let on = self.model.cut.contains(&id);
        let who = &self.seats[seat];
        let model = &self.model;
        let theirs = who.user == other.user || model.nodes[&other.user].what == What::Avatar;
        let free = who.only.is_none() && who.really.is_none();
        let say = if !model.works(who) {
            gone(model, who)
        } else if theirs && free && model.level(who, &other.user) == Some(Level::Admin) {
            Yes
        } else {
            Cannot
        };
        let input = json!({ "id": id, "on": on });
        let then = |model: &mut Model, _: &Value| {
            match on {
                true => model.cut.remove(&id),
                false => model.cut.insert(id),
            };
        };
        self.act(seat, "set_connection", input, say, &other.user, None, then)
            .await;
    }

    fn time_passes(&mut self) {
        let before = self.model.clone();
        let some = self.dice.below(2000) as i64;
        self.ground.wait(some);
        self.model.now += some;
        self.log.push(format!("{some} ms pass"));
        self.after_a_change(&before, "", None);
    }

    /// One thing somebody does.
    async fn step(&mut self) {
        let seat = match self.dice.one_in(3) {
            true => 0,
            false => self.dice.below(self.seats.len()),
        };
        match self.dice.below(100) {
            0..25 => {
                let at = self.some_node(seat, Level::Write);
                let kinds = [What::Folder, What::Folder, What::Text, What::Board];
                let what = self.dice.pick(&kinds);
                self.create(seat, &at, what).await;
            }
            25..31 => self.link(seat).await,
            31..48 => self.move_it(seat).await,
            48..66 => self.share(seat, true).await,
            66..72 => self.share(seat, false).await,
            72..78 => self.limit(seat).await,
            78..88 => self.put_in(seat).await,
            88..92 => self.turn(seat).await,
            92..95 => self.cut(seat).await,
            _ => self.time_passes(),
        }
    }

    // Looking.

    /// Compares everything that says who may see what, for everybody.
    async fn compare_all(&mut self) {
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
            _ => model.follow(seat, id),
        };
        let say = has(model, seat, &at, Level::Read);
        let place = model.path(id);
        let start = format!("LOOK {op} {place} by {}", seat.name);
        let Ok(answer) = &answer else {
            // Only folders are listed by the core.
            let fine = op == "list" && !model.holds_nodes(&at) && say == Yes;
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
                let expected = model.children(&at);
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

    /// Goes to places by path, also through links and to things that are not
    /// there.
    async fn walk(&mut self) {
        for _ in 0..10 {
            let n = self.dice.below(self.seats.len());
            let id = self.any_node();
            let mut path = self.model.path(&id);
            let mut at = id.clone();
            // Through a link, if this is one.
            if let Some(to) = self.model.nodes[&id].link.clone() {
                let inside = self.model.children(&to);
                if !inside.is_empty() {
                    at = self.dice.pick(&inside);
                    path = format!("{path}/{}", self.model.nodes[&at].name);
                }
            }
            let missing = self.model.holds_nodes(&at) && self.dice.one_in(3);
            if missing {
                path += "/nothing";
            }
            if path.is_empty() {
                continue;
            }
            let (model, seat) = (&self.model, &self.seats[n]);
            // The link has to be open too, or it leads nowhere.
            let through = at == id || model.opens(seat, &id);
            let mut say = has(model, seat, &at, Level::Read);
            if say == Yes && !through {
                say = No(Level::Read);
            }
            if say == Yes && missing {
                say = Cannot;
            }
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
    async fn pry(&mut self) {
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
                "search" => json!({ "text": "u", "under": under }),
                "list_trash" | "activity" => json!({ "under": under }),
                "kinds"
                | "shared"
                | "me"
                | "users"
                | "changes"
                | "notices"
                | "get_notice_settings" => json!({}),
                "connections" | "opened_by" => json!({ "user": user }),
                "get_record" => json!({ "ref": format!("{at}#{kind}/mine") }),
                "query" | "tally" => json!({ "ref": at, "query": { "kind": kind } }),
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

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn nobody_is_told_more_than_the_rules_say() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seed = number("ATTACK_SEED").unwrap_or_else(|| now.unwrap().as_nanos() as u64);
    let steps = number("ATTACK_STEPS").unwrap_or(120);
    println!("ATTACK_SEED={seed} ATTACK_STEPS={steps}");
    // While something is being fixed: parts of what to leave out, with | between.
    let skip = std::env::var("ATTACK_SKIP").unwrap_or_default();
    let mut world = World::new(seed).await;
    for step in 1..=steps {
        world.step().await;
        if step % 3 == 0 {
            world.hear().await;
        }
        if step % 5 == 0 {
            world.walk().await;
            world.pry().await;
        }
        if step % 20 == 0 {
            world.compare_all().await;
        }
        let known = |wrong: &String| skip.split('|').any(|one| wrong.contains(one));
        world.wrong.retain(|wrong| skip.is_empty() || !known(wrong));
        if world.wrong.len() > 40 {
            break;
        }
    }
    if !world.wrong.is_empty() {
        let first = world.log.len().saturating_sub(60);
        println!("{}", world.log[first..].join("\n"));
        for (id, node) in &world.model.nodes {
            println!("{id} {} {:?}", world.model.path(id), node.shares);
        }
        panic!(
            "ATTACK_SEED={seed}: {} wrong\n{}",
            world.wrong.len(),
            world.wrong.join("\n")
        );
    }
}
