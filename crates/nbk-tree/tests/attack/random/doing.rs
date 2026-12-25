//! What people do.

use super::Say::{Cannot, Never, No, Yes};
use super::{Done, Say, Was, World, bare, gone, has, size_of};
use crate::model::{Id, Model, Share, What};
use nbk_core::{Level, free_name, name_key};
use nbk_driver::{Value, json};

impl World {
    pub(super) fn any_node(&mut self) -> Id {
        let all = self.model.all();
        self.dice.pick(&all)
    }

    /// A node to do something with. Half the time one where that has a chance.
    pub(super) fn some_node(&mut self, seat: usize, needs: Level) -> Id {
        let model = &self.model;
        let mut all = model.all();
        all.retain(|id| model.level(&self.seats[seat], id) >= Some(needs));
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
        if self.model.in_trash(id) {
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
        let users = self.model.nodes[folder].name == "avatars";
        if !self.model.holds_nodes(folder) || users || self.model.in_trash(folder) {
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
        // Not while the first few folders are made, which have to work.
        if !there.is_empty() && self.log.len() > 5 && self.dice.one_in(8) {
            let one = self.dice.pick(&there);
            return self.model.nodes[&one].name.to_uppercase();
        }
        self.word()
    }

    pub(super) async fn create(&mut self, seat: usize, at: &str, what: What) {
        let asked = self.name_it(at);
        let Some(at) = self.model.follow(&self.seats[seat], at) else {
            return;
        };
        let name = self.new_name(&at);
        let mut say = has(&self.model, &self.seats[seat], &at, Level::Write, true);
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
                node.says = vec![text.clone()];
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
        let (Some(at), Some(leads)) = (at, leads) else {
            return;
        };
        let mut say = has(&self.model, who, &at, Level::Write, true);
        let name = self.word();
        if say == Yes {
            say = self.fits(&at, &name, None);
        }
        if say == Yes {
            say = has(&self.model, &self.seats[seat], &leads, Level::Read, false);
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

    /// Whether somebody may take a node to another folder. Nobody gets more by
    /// moving, in anything that goes along or is made in it later, now or after
    /// something they have has ended. An Admin of all of it has everything
    /// already. What is limited opens to the Admins of the new folder, so that
    /// always takes an Admin. `back` is for whoever takes back their own move:
    /// they had this, as long as nothing in it was closed to them since.
    fn may_go(&self, seat: usize, id: &str, to: &str, back: bool) -> Say {
        let who = &self.seats[seat];
        let mut before = self.model.clone();
        let there = before.below(id);
        if back && !there.iter().all(|one| before.opens(who, one)) {
            return Never;
        }
        if before.holds_nodes(id) {
            let later = bare(Some(id), "made later", What::Folder);
            before.nodes.insert("node:later".into(), later);
        }
        let mut after = before.clone();
        after.nodes.get_mut(id).unwrap().parent = Some(to.to_owned());
        let below = before.below(id);
        let is_admin = |one: &Id| before.level(who, one) == Some(Level::Admin);
        let limited = |one: &&Id| before.nodes[*one].limited;
        if !below.iter().filter(limited).all(is_admin) {
            return Never;
        }
        if back || below.iter().all(is_admin) {
            return Yes;
        }
        let shares = self
            .model
            .nodes
            .values()
            .flat_map(|node| node.shares.values());
        let mut moments: Vec<_> = shares.filter_map(|share| share.until).collect();
        moments.retain(|end| *end > self.model.now);
        moments.push(self.model.now);
        for moment in moments {
            (before.now, after.now) = (moment, moment);
            let user = &who.user;
            let more = |one: &Id| after.level_of(user, one) > before.level_of(user, one);
            if below.iter().any(more) {
                return Never;
            }
        }
        Yes
    }

    async fn move_it(&mut self, seat: usize) {
        let id = self.some_node(seat, Level::Write);
        let to = (!self.dice.one_in(4)).then(|| self.some_node(seat, Level::Write));
        let who = self.seats[seat].clone();
        let from = self.model.nodes[&id].parent.clone();
        let goes = match &to {
            Some(to) => self.model.follow(&who, to),
            None => Some(from.clone().unwrap_or_default()),
        };
        let Some(goes) = goes else {
            return;
        };
        let renames = to.is_none() || self.dice.one_in(3);
        let name = match renames && !goes.is_empty() {
            true => self.new_name(&goes),
            false => self.model.nodes[&id].name.clone(),
        };
        let mut say = has(&self.model, &who, &id, Level::Write, true);
        let fixed = from.is_none() || self.model.is_user(&id) || id == self.users();
        if say == Yes && fixed {
            say = Cannot;
        }
        if say == Yes && to.is_some() {
            say = has(&self.model, &who, &goes, Level::Write, false);
        }
        if say == Yes && to.is_some() {
            say = self.fits(&goes, "nobody has this name", None);
            if self.model.is_in(&goes, &id) {
                say = Cannot;
            }
        }
        if say == Yes && from.as_deref() != Some(&goes) {
            say = self.may_go(seat, &id, &goes, false);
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
        let was = &self.model.nodes[&place];
        let was = Was::Place(was.parent.clone().unwrap_or_default(), was.name.clone());
        self.act(seat, "move", new, say, &place, None, then).await;
        self.remember(&place, was).await;
    }

    /// Notes how something about a node was before the last thing that somebody
    /// did, if it is different now.
    async fn remember(&mut self, node: &str, was: Was) {
        let now = &self.model.nodes[node];
        let same = match &was {
            Was::Place(parent, name) => {
                now.parent.as_deref().unwrap_or_default() == parent && now.name == *name
            }
            Was::Share(user, was) => now.shares.get(user) == was.as_ref(),
            Was::Limited(was) => now.limited == *was,
            Was::Trashed(was) => now.trashed == *was,
        };
        if same {
            return;
        }
        let turn = self.turns.entry((node.to_owned(), was.about()));
        let turn = turn.or_default();
        *turn += 1;
        let turn = *turn;
        // Nobody else does anything now, so the last change of all is this one.
        let dana = &self.seats[0].caller;
        let last = self.ground.ok(dana, "changes", json!({})).await;
        let number = last["last"].as_i64().unwrap();
        let node = node.to_owned();
        self.done.push(Done {
            number,
            node,
            was,
            turn,
            by: self.last.clone(),
            seat: self.last_seat,
            at: self.log.len(),
        });
    }

    async fn trash(&mut self, seat: usize) {
        let id = self.some_node(seat, Level::Write);
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Write, false);
        let fixed = id == self.model.top || self.model.is_user(&id) || id == self.users();
        if say == Yes && fixed {
            say = Cannot;
        }
        let input = json!({ "ref": self.name_it(&id) });
        let was = Was::Trashed(self.model.nodes[&id].trashed);
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            model.nodes.get_mut(&id).unwrap().trashed = true;
        };
        self.act(seat, "trash", input, say, &place, None, then)
            .await;
        self.remember(&place, was).await;
    }

    /// Something in the trash, or now and then something that is not.
    fn some_trash(&mut self, seat: usize) -> Id {
        let mut all = self.model.all();
        all.retain(|id| self.model.nodes[id].trashed);
        match all.is_empty() || self.dice.one_in(10) {
            true => self.some_node(seat, Level::Write),
            false => self.dice.pick(&all),
        }
    }

    async fn restore(&mut self, seat: usize) {
        let id = self.some_trash(seat);
        let to = self
            .dice
            .one_in(2)
            .then(|| self.some_node(seat, Level::Write));
        let who = self.seats[seat].clone();
        let from = self.model.nodes[&id].parent.clone().unwrap_or_default();
        let goes = match &to {
            Some(to) => self.model.follow(&who, to),
            None => Some(from.clone()),
        };
        let Some(goes) = goes else {
            return;
        };
        let mut say = has(&self.model, &who, &id, Level::Write, false);
        if say == Yes && !self.model.nodes[&id].trashed {
            say = Cannot;
        }
        if say == Yes && to.is_some() {
            say = has(&self.model, &who, &goes, Level::Write, false);
        }
        if say == Yes {
            say = self.fits(&goes, "nobody has this name", None);
            if self.model.is_in(&goes, &id) {
                say = Cannot;
            }
        }
        if say == Yes && goes != from {
            say = self.may_go(seat, &id, &goes, false);
        }
        let input = json!({ "ref": id, "to": to });
        let place = id.clone();
        let then = |model: &mut Model, entry: &Value| {
            let node = model.nodes.get_mut(&id).unwrap();
            node.trashed = false;
            node.parent = Some(goes);
            // It gets another one if somebody took its name.
            node.name = entry["name"].as_str().unwrap().to_owned();
        };
        let was = self.model.nodes[&place].clone();
        self.act(seat, "restore", input, say, &place, None, then)
            .await;
        let now = &self.model.nodes[&place];
        // Back into the folder it was in is no move.
        let moved = (&now.parent, &now.name) != (&was.parent, &was.name);
        let back = now.trashed != was.trashed;
        if moved {
            let was_at = Was::Place(was.parent.unwrap_or_default(), was.name);
            self.count(&place, &was_at);
        }
        if back {
            self.count(&place, &Was::Trashed(was.trashed));
        }
    }

    /// Something else changed the same, without a number that is known.
    fn count(&mut self, node: &str, was: &Was) {
        let turn = self.turns.entry((node.to_owned(), was.about()));
        *turn.or_default() += 1;
    }

    async fn delete(&mut self, seat: usize) {
        let id = self.some_trash(seat);
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Admin, false);
        if say == Yes && !self.model.nodes[&id].trashed {
            say = Cannot;
        }
        let below = self.model.below(&id);
        let admin = |id: &Id| self.model.level(&self.seats[seat], id) == Some(Level::Admin);
        if say == Yes && !below.iter().all(admin) {
            say = Never;
        }
        let input = json!({ "ref": id });
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            model.nodes.retain(|id, _| !below.contains(id));
        };
        self.act(seat, "delete", input, say, &place, None, then)
            .await;
    }

    /// Whether somebody can take a change back.
    fn can_undo(&self, seat: usize, done: &Done) -> bool {
        let (model, who) = (&self.model, &self.seats[seat]);
        let Some(node) = model.nodes.get(&done.node) else {
            return false;
        };
        let level = model.level(who, &done.node);
        let turn = self.turns[&(done.node.clone(), done.was.about())];
        if turn != done.turn {
            return false;
        }
        let mine = done.by.as_ref() == Some(&who.user);
        let mine = mine && (who.only.is_none() || done.seat == who.name);
        if !mine && model.before_their_time(who, &done.node, done.at) {
            return false;
        }
        match &done.was {
            Was::Place(parent, _) => {
                let there = model.nodes.contains_key(parent);
                level >= Some(Level::Write)
                    && there
                    && model.level(who, parent) >= Some(Level::Write)
                    && !model.in_trash(parent)
                    && !model.is_in(parent, &done.node)
                    && (node.parent.as_ref() == Some(parent)
                        || self.may_go(seat, &done.node, parent, mine) == Yes)
            }
            Was::Share(user, was) => {
                let steady = was.is_some_and(|was| {
                    was.level == Level::Admin && !was.only_here && was.until.is_none()
                });
                level == Some(Level::Admin) && (steady || !model.locks_out(&done.node, user))
            }
            Was::Limited(_) => level == Some(Level::Admin),
            Was::Trashed(_) => level >= Some(Level::Write),
        }
    }

    async fn undo(&mut self, seat: usize) {
        let first = self.done.len().saturating_sub(25);
        let lately: Vec<_> = self.done[first..].to_vec();
        if lately.is_empty() {
            return;
        }
        let done = self.dice.pick(&lately);
        let can = self.model.works(&self.seats[seat]) && self.can_undo(seat, &done);
        let Some(node) = self.model.nodes.get(&done.node) else {
            return;
        };
        // Undoing a move back into a folder that is in the trash is refused. Whether
        // the core already sees a destination that another seat trashed a moment ago
        // as trashed depends on the timing of that trash, so the two can disagree for
        // an instant. The deterministic undo tests cover this rule, so the random run
        // does not race on it.
        if let Was::Place(parent, _) = &done.was
            && self.model.nodes.contains_key(parent)
            && self.model.in_trash(parent)
        {
            return;
        }
        // What it is called then, if somebody took its name.
        let mut name = String::new();
        if let Was::Place(parent, old) = &done.was
            && self.model.nodes.contains_key(parent)
        {
            let there = self.model.children(parent);
            let there = there.iter().filter(|id| **id != done.node);
            let keys: Vec<_> = there
                .map(|id| name_key(&self.model.nodes[id].name))
                .collect();
            name = free_name(old, |key| keys.iter().any(|one| one == key));
        }
        let (was_now, id) = (done.was.clone(), done.node.clone());
        let now = match &was_now {
            Was::Place(..) => {
                Was::Place(node.parent.clone().unwrap_or_default(), node.name.clone())
            }
            Was::Share(user, _) => Was::Share(user.clone(), node.shares.get(user).copied()),
            Was::Limited(_) => Was::Limited(node.limited),
            Was::Trashed(_) => Was::Trashed(node.trashed),
        };
        if was_now == Was::Trashed(false) && self.name_is_used(&id) {
            // There is no saying yet what happens then.
            return;
        }
        let mut say = has(
            &self.model,
            &self.seats[seat],
            &self.model.top,
            Level::Read,
            false,
        );
        let looks = self.seats[seat].most < Level::Write;
        if self.model.works(&self.seats[seat]) {
            say = if looks { No(Level::Write) } else { Yes };
        }
        let can = can && !looks;
        let input = json!({ "changes": [done.number] });
        let place = id.clone();
        let mut did = false;
        let then = |model: &mut Model, answer: &Value| {
            did = answer["changes"] != json!([]);
            let node = model.nodes.get_mut(&id).unwrap();
            if did {
                match was_now {
                    Was::Place(parent, _) => {
                        (node.parent, node.name) = (Some(parent), name);
                    }
                    Was::Share(user, Some(was)) => drop(node.shares.insert(user, was)),
                    Was::Share(user, None) => drop(node.shares.remove(&user)),
                    Was::Limited(was) => node.limited = was,
                    Was::Trashed(was) => node.trashed = was,
                }
            }
        };
        self.act(seat, "undo", input, say, &place, None, then).await;
        if did != can {
            let who = self.seats[seat].name;
            self.wrong.push(format!(
                "UNDO by {who} of {done:?}: expected {can}, got {did}"
            ));
        }
        self.remember(&place, now).await;
    }

    /// Whether something else has the name of a node by now.
    fn name_is_used(&self, id: &str) -> bool {
        let node = &self.model.nodes[id];
        let there = self
            .model
            .children(node.parent.as_deref().unwrap_or_default());
        let mut others = there.iter().filter(|one| *one != id);
        others.any(|one| name_key(&self.model.nodes[one].name) == name_key(&node.name))
    }

    fn users(&self) -> Id {
        self.model.child(&self.model.top, "avatars").unwrap()
    }

    async fn share(&mut self, seat: usize, give: bool) {
        let at = self.some_node(seat, Level::Admin);
        let Some(id) = self.model.follow(&self.seats[seat], &at) else {
            return;
        };
        let mut users = self.model.all();
        users.retain(|id| self.model.is_user(id));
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
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Admin, true);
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
        let was = self.model.nodes[&id].shares.get(&user).copied();
        let was = Was::Share(user.clone(), was);
        let then = |model: &mut Model, _: &Value| {
            let shares = &mut model.nodes.get_mut(&id).unwrap().shares;
            match give {
                true => shares.insert(user, share),
                false => shares.remove(&user),
            };
        };
        let op = if give { "share" } else { "unshare" };
        self.act(seat, op, input, say, &place, None, then).await;
        self.remember(&place, was).await;
    }

    async fn limit(&mut self, seat: usize) {
        let at = self.some_node(seat, Level::Admin);
        let Some(id) = self.model.follow(&self.seats[seat], &at) else {
            return;
        };
        let on = !self.model.nodes[&id].limited;
        let mut say = has(&self.model, &self.seats[seat], &id, Level::Admin, true);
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
        self.remember(&place, Was::Limited(!on)).await;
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
        let Some(id) = self.model.follow(&self.seats[seat], &at) else {
            return;
        };
        let what = self.model.nodes[&id].what;
        let mut say = has(&self.model, &self.seats[seat], &id, needs, true);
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
            say = has(&self.model, &self.seats[seat], &id, level, true);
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
        // What was only given Read changes nothing, also not what is its owner's.
        if say == Yes && self.seats[seat].most < Level::Write {
            say = No(Level::Write);
        }
        let user = self.seats[seat].user.clone();
        let only_for = (which == "draft").then(|| user.clone());
        let place = id.clone();
        let then = |model: &mut Model, _: &Value| {
            let node = model.nodes.get_mut(&id).unwrap();
            match which {
                "write" => {
                    node.bytes = word.len() as u64;
                    node.says = vec![word.clone()];
                }
                "add" => {
                    node.bytes += size_of("title", &word);
                    node.says.push(word.clone());
                }
                _ => {
                    node.drafting.insert(user.clone(), word.clone());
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
        let mut say = has(&self.model, who, &self.users(), Level::Admin, true);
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
        self.act(seat, "turn_avatar", input, say, &place, None, then)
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
        // Cutting off is easy. Letting back in takes somebody who showed who they are.
        let free = who.only.is_none() && who.really.is_none();
        let free = free && (!on || who.connection.is_none());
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
    pub(super) async fn step(&mut self) {
        let seat = match self.dice.one_in(3) {
            true => 0,
            false => self.dice.below(self.seats.len()),
        };
        match self.dice.below(100) {
            0..6 => self.open_up(seat).await,
            6..22 => {
                let at = self.some_node(seat, Level::Write);
                let kinds = [What::Folder, What::Folder, What::Text, What::Board];
                let what = self.dice.pick(&kinds);
                self.create(seat, &at, what).await;
            }
            22..27 => self.link(seat).await,
            27..40 => self.move_it(seat).await,
            40..54 => self.share(seat, true).await,
            54..60 => self.share(seat, false).await,
            60..65 => self.limit(seat).await,
            65..73 => self.put_in(seat).await,
            73..79 => self.trash(seat).await,
            79..83 => self.restore(seat).await,
            83..85 => self.delete(seat).await,
            85..91 => self.undo(seat).await,
            91..94 => self.turn(seat).await,
            94..96 => self.cut(seat).await,
            _ => self.time_passes(),
        }
    }
}
