//! Several people, AIs and scripts do whatever comes to mind, while everybody
//! looks and listens. Every answer is compared with [`Model`].
//!
//! Every name, text and draft is a word that is used only once. So whatever
//! somebody is told, by any operation, an error or an event, can be searched for
//! words that they were never allowed to know.
//!
//! `ATTACK_SEED` repeats a run, `ATTACK_STEPS` makes it longer, and `ATTACK_LOG` is
//! how many lines of what happened it shows when something is wrong.

mod bringing;
mod doing;
mod looking;
mod opening;

use crate::ground::{Ground, browser};
use crate::model::{Id, Model, Node, Seat, Share, What, refs_in, words_in};
use nbk_core::{Accounts, Core, Error, Event, Events, Level, op};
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
    /// It must not work, whatever the reason that is given.
    Never,
    SignedOut,
}

use Say::{Cannot, Never, No, SignedOut, Yes};

impl Say {
    fn fits(&self, went: &Say) -> bool {
        match self {
            Never => *went != Yes,
            say => say == went,
        }
    }
}

/// How something about a node was before.
#[derive(Clone, Debug, PartialEq)]
enum Was {
    Place(Id, String),
    Share(Id, Option<Share>),
    Limited(bool),
    Trashed(bool),
}

impl Was {
    /// What it is about. A later change to the same is in the way of an undo.
    fn about(&self) -> String {
        match self {
            Self::Place(..) => "place".into(),
            Self::Share(user, _) => format!("share {user}"),
            Self::Limited(_) => "limited".into(),
            Self::Trashed(_) => "trashed".into(),
        }
    }
}

/// A change that can be taken back by its number.
#[derive(Clone, Debug)]
struct Done {
    number: i64,
    node: Id,
    was: Was,
    /// How often the same was changed by then.
    turn: u64,
    /// Who did it, if nobody acted as them.
    by: Option<Id>,
    /// And through which seat. What has only some folders did not do what others did
    /// as the same avatar.
    seat: &'static str,
    /// How much was done by then.
    at: usize,
}

fn how<T>(answer: &nbk_core::Result<T>) -> Say {
    match answer {
        Ok(_) => Yes,
        Err(Error::NoAccess { needs }) => No(*needs),
        Err(Error::SignedOut) => SignedOut,
        Err(_) => Cannot,
    }
}

/// Whether a seat has a level at a node. If it is closed, that is all there is to
/// say, so it does not matter what else would have been needed. In the trash it is
/// only there for whoever can put it back, and only to look at.
fn has(model: &Model, seat: &Seat, id: &str, needs: Level, changes: bool) -> Say {
    if !model.works(seat) {
        return gone(model, seat);
    }
    let thrown = model.in_trash(id);
    match model.level(seat, id) {
        None => No(Level::Read),
        Some(level) if thrown && (changes || level < Level::Write) => Cannot,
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
            "look": null, "filled": null,
        })
    } else {
        let above = model.up(id).into_iter().skip(1);
        let above = above.take_while(|up| model.opens(seat, up));
        let above = above.map(|up| json!({ "ref": up, "name": model.nodes[&up].name }));
        let mut above: Vec<_> = above.collect();
        above.reverse();
        let mut more = json!({
            "above": above, "limited": node.limited, "link": node.link,
            "total": model.total(seat, id), "filled": model.filled(seat, id),
        });
        // Storage counts drafts as well, see docs/KNOWN.md.
        let drafts = |id: &Id| !model.nodes[id].drafts.is_empty();
        if model.below(id).iter().any(drafts) && !more["total"].is_null() {
            more.as_object_mut().unwrap().remove("total");
        }
        more
    };
    let more = more.as_object().unwrap().clone();
    out.as_object_mut().unwrap().extend(more);
    out
}

/// Where a path leads for somebody, one name after the other.
fn resolve(model: &Model, seat: &Seat, path: &str) -> std::result::Result<Id, Say> {
    if !model.works(seat) {
        return Err(gone(model, seat));
    }
    let mut at = model.top.clone();
    for name in path.split('/').skip(1) {
        at = model.follow(seat, &at).ok_or(Cannot)?;
        let missing = match model.opens(seat, &at) {
            true => Cannot,
            false => No(Level::Read),
        };
        let child = model.child(&at, name);
        at = child.filter(|_| model.holds_nodes(&at)).ok_or(missing)?;
    }
    Ok(at)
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
    /// What can be taken back.
    done: Vec<Done>,
    /// Who did something last, if nobody acted as them.
    last: Option<Id>,
    last_seat: &'static str,
    /// How often each thing about a node was changed.
    turns: BTreeMap<(Id, String), u64>,
    /// Links that show something to anybody.
    openings: Vec<opening::Opening>,
    log: Vec<String>,
    wrong: Vec<String>,
    /// Files from other services, from the first time somebody has one.
    bringing: Option<bringing::Bringing>,
}

/// What one seat knows and hears.
#[derive(Default)]
struct Ear {
    events: Option<Box<dyn Events>>,
    /// What it hears first happened before it listened.
    late: bool,
    /// Every word it was ever allowed to know.
    known: BTreeSet<String>,
    /// And every ref.
    refs: BTreeSet<Id>,
    /// What something was called when its avatar was given it. A key with some folders
    /// hears that once it can see where that is.
    given: BTreeMap<Id, BTreeSet<String>>,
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

impl Ear {
    /// Adds what a seat may know now to what it ever knew.
    fn learn(&mut self, model: &Model, seat: &Seat, openings: &[opening::Opening]) {
        self.known.extend(model.words(seat));
        let told = openings.iter().filter(|one| one.is_told_to(model, seat));
        self.known.extend(told.flat_map(|one| words_in(&one.name)));
        for (id, node) in &model.nodes {
            if model.is_user(id) || *id == model.top || node.name == "avatars" {
                self.refs.insert(id.clone());
            }
            if model.sees(seat, id) {
                self.refs.insert(id.clone());
                self.known
                    .extend(self.given.get(id).into_iter().flatten().cloned());
                // A link says where it leads.
                let to = node.link.clone().filter(|_| model.opens(seat, id));
                self.refs.extend(to);
                if model.opens(seat, id) {
                    self.refs.extend(model.above(seat, id));
                }
            }
        }
    }
}

fn bare(parent: Option<&str>, name: &str, what: What) -> Node {
    let born = name.trim_matches(|c: char| !c.is_ascii_digit());
    Node {
        born: born.parse().unwrap_or_default(),
        parent: parent.map(str::to_owned),
        name: name.to_owned(),
        what,
        limited: false,
        trashed: false,
        shares: BTreeMap::new(),
        link: None,
        bytes: 0,
        words: BTreeSet::new(),
        past: vec![],
        from: vec![],
        drafts: BTreeMap::new(),
        says: vec![],
        drafting: BTreeMap::new(),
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
        let ground = Arc::new(Ground::new().await.with_search().await);
        let me = ground.ok(&ground.dana, "me", json!({})).await;
        let top = me["top"]["ref"].as_str().unwrap().to_owned();
        let users = me["users"].as_str().unwrap().to_owned();
        let id = |user: &nbk_core::UserId| format!("node:{user}");
        let (sam, lee) = (ground.person("Sam").await, ground.person("Lee").await);
        let (dana, sams, lees) = (id(&ground.dana.user), id(&sam.user), id(&lee.user));
        ground.avatar("Claude").await;
        let claude = json!({ "text": "claude" });
        let claude = ground.ok(&ground.dana, "avatars", claude).await;
        let claude = format!("node:{}", claude["items"][0]["id"].as_str().unwrap());

        let mut nodes = BTreeMap::new();
        let mut first = bare(None, "Tidewater", What::Folder);
        first.shares.insert(dana.clone(), FOR_GOOD);
        nodes.insert(top.clone(), first);
        nodes.insert(users.clone(), bare(Some(&top), "avatars", What::Folder));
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
            done: vec![],
            last: None,
            last_seat: "",
            turns: BTreeMap::new(),
            pulse,
            openings: vec![],
            log: vec![],
            wrong: vec![],
            bringing: None,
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
            ("Claude", 0, Some(&claude), "mcp", Level::Admin, None),
            ("Sam's AI", 1, None, "mcp", Level::Admin, None),
            ("Sam's small key", 1, None, "key", Level::Read, Some(2)),
            ("Lee's script", 2, None, "key", Level::Write, None),
            ("Dana's script", 0, None, "key", Level::Admin, Some(0)),
        ];
        for (name, by, user, kind, most, only) in connections {
            let only = only.map(|n: usize| vec![made[n].clone(), world.pulse.clone()]);
            let new = json!({
                "user": user.map(|user| &user[5..]), "name": name, "kind": kind, "only": only,
                "level": (kind == "key").then_some(most),
            });
            let made = ground.ok(&world.seats[by].caller, "connect", new).await;
            let key = made["key"].as_str().unwrap();
            let caller = ground.tree.enter(key, None).await.unwrap();
            world.seats.push(Seat {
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
        let ear = &self.ears[seat];
        let (words, said) = (words_in(told), words_in(asked));
        let leaks = words.difference(&ear.known);
        let leaks = leaks.filter(|word| !said.contains(*word));
        let mut leaks: Vec<_> = leaks.map(|word| self.about(word)).collect();
        let (refs, said) = (refs_in(told), refs_in(asked));
        // Whoever was away hears by its ref what is gone or closed by now, also if
        // it was before their time. That opens nothing, and says no name.
        let late = asked.starts_with("changes ") || asked == "watch" && ear.late;
        let refs = refs.difference(&ear.refs);
        let refs = refs.filter(|id| !late && !said.contains(*id));
        leaks.extend(refs.map(|id| match self.model.nodes.contains_key(id) {
            true => format!("the ref of {}", self.model.path(id)),
            false => format!("the ref of something that is gone, {id}"),
        }));
        if !leaks.is_empty() {
            let who = self.seats[seat].name;
            let start = words.difference(&ear.known).next();
            let start = start.and_then(|word| told.to_lowercase().find(word.as_str()));
            let near = told.chars().skip(start.unwrap_or(0).saturating_sub(250));
            let near: String = near.take(500).collect();
            self.wrong
                .push(format!("LEAK {who} heard {leaks:?}: {asked}: {near}"));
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
    #[allow(clippy::too_many_arguments, reason = "each is another thing to expect")]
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
        self.last = who.really.is_none().then(|| who.user.clone());
        self.last_seat = who.name;
        let answer = self.ground.run(&who.caller, id, input).await;
        let went = how(&answer);
        self.log.push(format!("{}: {asked} -> {went:?}", who.name));
        if !say.fits(&went) {
            let got: String = format!("{answer:?}").chars().take(200).collect();
            let place = before.path(about);
            self.wrong.push(format!(
                "ACT {} at {place}: {asked}: expected {say:?}, got {got}",
                who.name
            ));
        }
        if let Ok(answer) = &answer {
            then(&mut self.model, answer);
            for (id, was) in &before.nodes {
                if let Some(node) = self.model.nodes.get_mut(id)
                    && node.name != was.name
                {
                    let there = was.parent.clone().unwrap_or_default();
                    node.past.push((there, words_in(&was.name)));
                }
                if let Some(node) = self.model.nodes.get_mut(id)
                    && node.parent != was.parent
                {
                    node.from
                        .extend(was.parent.clone().map(|from| (from, self.log.len())));
                }
            }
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
                how(&look) == has(model, seat, &at, Level::Read, false)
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
            // Who is given something is told what it is called, also if they are
            // out at the moment and it is over when they come back.
            let given = |model: &Model| {
                let node = model.nodes.get(about)?;
                let share = node.shares.get(&seat.user).copied()?;
                Some((node.name.clone(), share))
            };
            if let Some((name, _)) = given(model).filter(|now| Some(now) != given(before).as_ref())
            {
                let words = words_in(&name);
                match seat.only {
                    None => {
                        ear.known.extend(words);
                        ear.refs.insert(about.to_owned());
                    }
                    Some(_) => ear.given.entry(about.to_owned()).or_default().extend(words),
                }
            }
            if !model.works(seat) {
                ear.gone = true;
                continue;
            }
            ear.learn(model, seat, &self.openings);
            let mine = only_for.as_ref().is_none_or(|user| *user == seat.user);
            let mut near = false;
            for id in model.nodes.keys() {
                let opens = model.opens(seat, id);
                if model.sees(seat, id) {
                    ear.saw.insert(id.clone());
                    near |= id == about || changed.contains(id);
                }
                let thrown = model.in_trash(id);
                if !opens || thrown {
                    ear.kept.remove(id);
                } else if !before.nodes.contains_key(id) {
                    ear.kept.insert(id.clone());
                }
                if opens && !thrown && mine && changed.contains(id) {
                    ear.due.insert(id.clone());
                }
            }
            // What their user has at a node may matter to them.
            let own = |model: &Model| Some(*model.nodes.get(about)?.shares.get(&seat.user)?);
            near |= own(before) != own(model);
            let was = before.nodes.contains_key(about) && before.sees(seat, about);
            let all = |model: &Model| -> Vec<_> {
                let nodes = before.nodes.keys();
                nodes
                    .filter(|id| model.nodes.contains_key(*id))
                    .map(|id| {
                        // In the trash it is in fewer lists.
                        let level = model.level(seat, id);
                        let thrown = level.is_some() && model.in_trash(id);
                        (id.clone(), level, thrown)
                    })
                    .collect()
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
            let opens = |id: &Id| model.opens(seat, id) && !model.in_trash(id);
            ear.kept = nodes().filter(opens).collect();
            ear.gone = !model.works(seat);
            ear.due.clear();
            ear.news = false;
            if !ear.gone {
                ear.learn(model, seat, &self.openings);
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
            let after = late.then(|| self.dice.below(self.log.len() / 2 + 10) as i64);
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
        heart.says.push(word.clone());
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
                self.scan(n, "watch", &json!(event).to_string());
                match event {
                    Event::Changed { it, .. } if it.change == number => break,
                    Event::Changed { it, parent, from } => {
                        let at = it.r#ref.to_string();
                        let folder =
                            |id: Option<nbk_core::NodeId>| id.map(|id| format!("node:{id}"));
                        let (parent, from) = (folder(parent), folder(from));
                        let told = [Some(&at), parent.as_ref(), from.as_ref()];
                        for id in told.into_iter().flatten() {
                            if !self.ears[n].saw.contains(id) && !self.ears[n].late {
                                self.wrong
                                    .push(format!("EARS {name} heard of {id}: {it:?}"));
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
                let nodes = &self.model.nodes;
                let there = |id: &&Id| ear.kept.contains(*id) && nodes.contains_key(*id);
                let missed = ear.due.iter().filter(there);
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
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn nobody_is_told_more_than_the_rules_say() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seed = number("ATTACK_SEED").unwrap_or_else(|| now.unwrap().as_nanos() as u64);
    let steps = number("ATTACK_STEPS").unwrap_or(120);
    // How much may go wrong before it stops.
    let most = number("ATTACK_MOST").unwrap_or(0);
    println!("ATTACK_SEED={seed} ATTACK_STEPS={steps}");
    // While something is being fixed: parts of what to leave out, with | between.
    let skip = std::env::var("ATTACK_SKIP").unwrap_or_default();
    let mut world = World::new(seed).await;
    for step in 1..=steps {
        world.step().await;
        world.try_links(step % 20 == 0).await;
        if step % 3 == 0 {
            world.hear().await;
        }
        if step % 5 == 0 {
            world.walk().await;
            world.pry().await;
            world.bring().await;
        }
        if step % 20 == 0 {
            world.compare_all().await;
            world.compare_lists().await;
            world.compare_searches().await;
        }
        let known = |wrong: &String| skip.split('|').any(|one| wrong.contains(one));
        world.wrong.retain(|wrong| skip.is_empty() || !known(wrong));
        if world.wrong.len() as u64 > most {
            break;
        }
    }
    if !world.wrong.is_empty() {
        let lines = number("ATTACK_LOG").unwrap_or(60) as usize;
        let first = world.log.len().saturating_sub(lines);
        println!("{}", world.log[first..].join("\n"));
        for (id, node) in &world.model.nodes {
            let (path, thrown) = (world.model.path(id), node.trashed);
            println!("{id} {path} {thrown} {:?}", node.shares);
        }
        // An undo only says a number.
        for done in &world.done {
            println!("{done:?}");
        }
        panic!(
            "ATTACK_SEED={seed}: {} wrong\n{}",
            world.wrong.len(),
            world.wrong.join("\n")
        );
    }
}
