//! What happens at Tidewater, as a list of steps: who does what, and when.
//!
//! A part of the demo writes its steps here in any order. They are done in the
//! order of their times, each through the same operations a door uses, as the
//! person who does it. So history, undo and access are real.

use crate::when::{MOST_AGO, When, replace};
use crate::{Clock, Error, Result, Size};
use nbk_core::{
    Accounts, Admit, Ask, Caller, ConnectionKind, Core, Level, Limits, Op, Request, Time, WayIn, op,
};
use nbk_driver::{Arrival, Value, json};
use nbk_tree::{Tree, Whose};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

/// Everything that will happen.
pub struct Script {
    /// Turns "three working days ago" into a time.
    pub when: When,
    /// How much of everything to make.
    pub size: Size,
    steps: Vec<Step>,
    /// What each text says after the last step that changed it.
    texts: BTreeMap<String, (Time, String)>,
    /// The kinds of node there are.
    kinds: BTreeSet<String>,
}

struct Step {
    at: Time,
    who: String,
    what: What,
    /// Parts of the answer that later steps use, by name.
    keep: Vec<(String, &'static str)>,
}

/// An AI that connects over MCP.
pub(crate) struct Ai {
    /// The avatar it acts as. Left out, the one of whoever connects it.
    pub user: Option<&'static str>,
    pub name: &'static str,
}

enum What {
    /// Adds somebody, who then signs in with a browser.
    Join {
        by: String,
        name: String,
        browser: String,
    },
    /// Connects an AI, which can act from here on.
    Connect { by: String, ai: Ai },
    /// Makes a link for anybody, which somebody without an account uses from here
    /// on.
    Open {
        by: String,
        path: String,
        name: String,
    },
    /// An operation, with its input as a door gets it.
    Do { op: &'static str, input: Value },
    /// The same with contents.
    Send {
        op: &'static str,
        input: Value,
        bytes: Arc<[u8]>,
    },
    /// Something comes in from outside, for an address that is kept here.
    Arrive {
        arrival: Arrival,
        bytes: Arc<Vec<u8>>,
    },
}

/// The folder and the name in a path.
fn split(path: &str) -> (&str, &str) {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    (if folder.is_empty() { "/" } else { folder }, name)
}

impl Script {
    pub(crate) fn new(when: When, size: Size, kinds: BTreeSet<String>) -> Self {
        Self {
            when,
            size,
            steps: Vec::new(),
            texts: BTreeMap::new(),
            kinds,
        }
    }

    /// Whether some driver brings this kind of node.
    pub fn has(&self, kind: &str) -> bool {
        self.kinds.contains(kind)
    }

    /// A time on a working day, such as three days ago at 9:40.
    pub fn at(&self, days: i32, hour: i8, minute: i8) -> Time {
        self.when.at(days, hour, minute)
    }

    /// Some minutes ago. With more than a few hours it would come before the
    /// end of the last working day.
    pub fn ago(&self, minutes: i64) -> Time {
        assert!(
            minutes <= MOST_AGO,
            "{minutes} minutes ago is not today any more"
        );
        self.when.ago(minutes)
    }

    fn step(&mut self, at: Time, who: &str, what: What) -> &mut Self {
        self.steps.push(Step {
            at,
            who: who.into(),
            what,
            keep: vec![],
        });
        self
    }

    /// Remembers a part of the answer to the last step. A later step gets it as
    /// `{{got name}}`.
    pub fn keep(&mut self, name: &str, part: &'static str) -> &mut Self {
        if let Some(step) = self.steps.last_mut() {
            step.keep.push((name.into(), part));
        }
        self
    }

    pub(crate) fn join(&mut self, at: Time, by: &str, name: &str, browser: &str) -> &mut Self {
        let what = What::Join {
            by: by.into(),
            name: name.into(),
            browser: browser.into(),
        };
        self.step(at, &name.to_lowercase(), what)
    }

    /// Connects an AI, which is called `who` in later steps.
    pub(crate) fn connect(&mut self, at: Time, by: &str, who: &str, ai: Ai) -> &mut Self {
        let by = by.into();
        self.step(at, who, What::Connect { by, ai })
    }

    /// Makes a link to something for anybody. Whoever has it is called `who` in later
    /// steps.
    pub fn open(&mut self, at: Time, by: &str, path: &str, name: &str, who: &str) -> &mut Self {
        let (by, path, name) = (by.into(), path.into(), name.into());
        self.step(at, who, What::Open { by, path, name })
    }

    /// Any operation. In every text, `{{ref /launch/plan.md}}` becomes a ref to
    /// what was made there, and dates are filled in as [`When::fill`] says.
    pub fn run(&mut self, at: Time, who: &str, op: &'static str, input: Value) -> &mut Self {
        self.step(at, who, What::Do { op, input })
    }

    /// Something comes in from outside, the way everything from strangers does.
    pub(crate) fn arrive(&mut self, at: Time, arrival: Arrival, bytes: Vec<u8>) -> &mut Self {
        let bytes = Arc::new(bytes);
        self.step(at, "nobody", What::Arrive { arrival, bytes })
    }

    /// The dates of this story.
    pub(crate) fn when(&self) -> &When {
        &self.when
    }

    /// Makes a folder.
    pub fn folder(&mut self, at: Time, who: &str, path: &str) -> &mut Self {
        self.make(at, who, path, "folder", json!({}))
    }

    /// Makes a node of some kind.
    pub fn make(&mut self, at: Time, who: &str, path: &str, kind: &str, input: Value) -> &mut Self {
        let (folder, name) = split(path);
        let input = json!({ "in": folder, "name": name, "kind": kind, "input": input });
        self.run(at, who, "create", input)
    }

    /// Makes a file with a text in it, which [`edit`](Self::edit) can change.
    pub fn text(&mut self, at: Time, who: &str, path: &str, text: &str) -> &mut Self {
        self.texts.insert(path.into(), (at, text.into()));
        let (folder, name) = split(path);
        let input = json!({ "in": folder, "name": name, "text": text });
        self.run(at, who, "create", input)
    }

    /// Makes a file.
    pub fn file(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        bytes: impl Into<Arc<[u8]>>,
    ) -> &mut Self {
        let (folder, name) = split(path);
        let input = json!({ "in": folder, "name": name });
        let bytes = bytes.into();
        let op = "create";
        self.step(at, who, What::Send { op, input, bytes })
    }

    /// Gives something a small picture in front of its name.
    pub fn picture(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        bytes: impl Into<Arc<[u8]>>,
    ) -> &mut Self {
        let (op, input, bytes) = ("upload", json!({ "label": "picture" }), bytes.into());
        let name = format!("picture of {path}");
        self.step(at, who, What::Send { op, input, bytes })
            .keep(&name, "/id");
        let input = json!({ "ref": path, "picture": format!("{{{{got {name}}}}}") });
        self.run(at, who, "customize", input)
    }

    /// Replaces a file.
    pub fn replace(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        bytes: impl Into<Arc<[u8]>>,
    ) -> &mut Self {
        let (op, input, bytes) = ("write", json!({ "ref": path }), bytes.into());
        self.step(at, who, What::Send { op, input, bytes })
    }

    /// Changes one passage in a text. Edits of one text are written in the order
    /// they happen.
    ///
    /// # Panics
    ///
    /// If the passage is not in there exactly once, or the times are out of
    /// order. Both are mistakes in the script, which its test finds.
    pub fn edit(&mut self, at: Time, who: &str, path: &str, from: &str, to: &str) -> &mut Self {
        let (last, text) = self.texts.get_mut(path).expect("a text that was made");
        assert!(*last <= at, "an edit of {path} comes before the last one");
        let found = text.matches(from).count();
        assert_eq!(found, 1, "{path} has {from:?} {found} times");
        *text = text.replacen(from, to, 1);
        *last = at;
        let input = json!({ "ref": path, "text": text.clone() });
        self.run(at, who, "write", input)
    }

    /// An edit that somebody takes back later, so nothing after it builds on it.
    /// Its number is kept under a name, for `undo`.
    pub fn wrong_edit(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        from: &str,
        to: &str,
        name: &str,
    ) -> &mut Self {
        let before = self.texts.get(path).cloned();
        self.edit(at, who, path, from, to);
        if let (Some((_, text)), Some(now)) = (before, self.texts.get_mut(path)) {
            now.1 = text;
        }
        let last = json!({ "ref": path, "limit": 1 });
        self.run(at, who, "history", last);
        self.keep(name, "/items/0/change")
    }

    /// Adds something to the end of a text.
    pub fn append(&mut self, at: Time, who: &str, path: &str, more: &str) -> &mut Self {
        let (last, text) = self.texts.get_mut(path).expect("a text that was made");
        assert!(*last <= at, "an edit of {path} comes before the last one");
        text.push_str(more);
        *last = at;
        let input = json!({ "ref": path, "text": text.clone() });
        self.run(at, who, "write", input)
    }

    /// Gives somebody access.
    pub fn share(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        user: &str,
        level: Level,
    ) -> &mut Self {
        let input = json!({ "ref": path, "user": user, "level": level });
        self.run(at, who, "share", input)
    }

    /// Gives somebody access until a moment.
    pub fn share_until(
        &mut self,
        at: Time,
        who: &str,
        path: &str,
        user: &str,
        level: Level,
        until: Time,
    ) -> &mut Self {
        let input = json!({ "ref": path, "user": user, "level": level, "until": until });
        self.run(at, who, "share", input)
    }

    /// Puts something in the trash.
    pub fn trash(&mut self, at: Time, who: &str, path: &str) -> &mut Self {
        self.run(at, who, "trash", json!({ "ref": path }))
    }

    /// Does everything, in the order it happened.
    pub(crate) async fn play(mut self, stage: &mut Stage, clock: &Clock) -> Result<()> {
        // Steps at the same time stay in the order they were written.
        self.steps.sort_by_key(|step| step.at);
        for step in self.steps {
            clock.set(step.at);
            let what = step.what.name();
            let done = stage.play(&step.who, step.what).await;
            let answer = done.map_err(|why| Error::Step {
                who: step.who.clone(),
                what: what.clone(),
                why,
            })?;
            for (name, part) in step.keep {
                let missing = || Error::Script(format!("{what} gave no {part}"));
                let found = answer.pointer(part).ok_or_else(missing)?;
                stage.got.insert(name, found.clone());
            }
        }
        Ok(())
    }
}

impl What {
    /// Says which step it is, for an error.
    fn name(&self) -> String {
        match self {
            Self::Join { name, .. } => format!("join {name}"),
            Self::Connect { ai, .. } => format!("connect {}", ai.name),
            Self::Open { path, .. } => format!("make a link to {path}"),
            Self::Arrive { arrival, .. } => format!("bring something to {}", arrival.to),
            Self::Do { op, input } | Self::Send { op, input, .. } => {
                let field = |name: &str| input[name].as_str().unwrap_or_default().to_owned();
                format!(
                    "{op} {}{} {} {}",
                    field("ref"),
                    field("in"),
                    field("name"),
                    field("action")
                )
            }
        }
    }
}

/// Tidewater while things happen in it: who can act, and what was made so far.
pub(crate) struct Stage {
    pub tree: Tree,
    when: When,
    /// What the doors keep of a code.
    hash: crate::HashOf,
    /// The codes of the people, by the names of their folders.
    pub codes: BTreeMap<String, String>,
    callers: BTreeMap<String, Caller>,
    /// The keys of the AIs.
    pub keys: BTreeMap<String, String>,
    /// What was made, by the path it had then.
    refs: BTreeMap<String, String>,
    /// Parts of answers that a step wanted to keep.
    got: BTreeMap<String, Value>,
}

type Did<T> = nbk_core::Result<T>;

/// A code for somebody in the demo: `dana-k7qf93`. Short, because people type it
/// on a phone.
fn own_code(who: &str) -> Did<String> {
    let mut random = [0; 6];
    getrandom::fill(&mut random).map_err(|e| broken(e.to_string()))?;
    let letters = b"23456789abcdefghjkmnpqrstuvwxyz";
    let letter = |b: &u8| char::from(letters[usize::from(*b) % letters.len()]);
    Ok(format!(
        "{who}-{}",
        random.iter().map(letter).collect::<String>()
    ))
}

fn broken(why: impl Into<String>) -> nbk_core::Error {
    nbk_core::Error::broken(why)
}

impl Stage {
    /// Founds the organization, with its first person signed in.
    pub async fn found(
        tree: &Tree,
        when: When,
        hash: crate::HashOf,
        organization: &str,
        first: &str,
    ) -> Did<Self> {
        let mut stage = Self {
            tree: tree.clone(),
            when,
            hash,
            codes: BTreeMap::new(),
            callers: BTreeMap::new(),
            keys: BTreeMap::new(),
            refs: BTreeMap::new(),
            got: BTreeMap::new(),
        };
        let invitation = tree.found(organization, first).await?;
        let who = first.to_lowercase();
        stage
            .enter(&who, &invitation.code, "Safari on a Mac")
            .await?;
        Ok(stage)
    }

    /// Every kind of node there is.
    pub async fn kinds(&self, who: &str) -> Did<BTreeSet<String>> {
        let all = self.ask(who, op::Kinds {}).await?;
        let kinds = all.into_iter().flat_map(|manifest| manifest.kinds);
        Ok(kinds.map(|kind| kind.id).collect())
    }

    pub fn caller(&self, who: &str) -> Did<&Caller> {
        let found = self.callers.get(who);
        found.ok_or_else(|| broken(format!("{who} is not here yet")))
    }

    /// What was kept, if a text is nothing but its name.
    fn kept(&self, text: &str) -> Option<&Value> {
        let name = text.strip_prefix("{{got ")?.strip_suffix("}}")?;
        self.got.get(name)
    }

    /// Fills in refs, dates and what was kept, in every text of an input.
    fn fill(&self, value: &mut Value) -> Did<()> {
        match value {
            // On its own, a kept number stays a number.
            Value::String(text) if self.kept(text).is_some() => {
                *value = self.kept(text).cloned().unwrap_or_default();
                Ok(())
            }
            Value::String(text) if text.contains("{{") => {
                *text = self.fill_text(text)?;
                Ok(())
            }
            Value::Array(all) => all.iter_mut().try_for_each(|one| self.fill(one)),
            Value::Object(all) => all.values_mut().try_for_each(|one| self.fill(one)),
            _ => Ok(()),
        }
    }

    fn fill_text(&self, text: &str) -> Did<String> {
        let text = replace(&self.when.fill(text), |inside| {
            let (what, name) = inside.split_once(' ')?;
            match what {
                "ref" => self.refs.get(name).cloned(),
                "user" => {
                    let found = self.refs.get(&format!("/avatars/{name}"))?;
                    found.strip_prefix("node:").map(str::to_owned)
                }
                "got" => {
                    let found = self.got.get(name)?;
                    let text = found.as_str().map(str::to_owned);
                    Some(text.unwrap_or_else(|| found.to_string()))
                }
                _ => None,
            }
        });
        // Something of ours that nobody knew would be there for everyone to
        // read. Other things in double braces are none of our business.
        for ours in ["{{ref ", "{{user ", "{{got ", "{{date ", "{{day "] {
            if let Some(at) = text.find(ours) {
                let rest: String = text[at..].chars().take(80).collect();
                return Err(broken(format!("nothing to fill in for {rest}")));
            }
        }
        Ok(text)
    }

    /// One record in a node, by the path the node was made at.
    pub async fn record(&self, who: &str, path: &str, kind: &str, id: &str) -> Did<Value> {
        let none = || broken(format!("nothing was made at {path}"));
        let node = self.refs.get(path).ok_or_else(none)?;
        let one = json!({ "ref": format!("{node}#{kind}/{id}") });
        let request = Request::from(Op::parse("get_record", one)?);
        let answer = self.tree.run(self.caller(who)?, request).await?;
        let answer = serde_json::to_value(answer).map_err(|e| broken(e.to_string()))?;
        Ok(answer["record"].clone())
    }

    async fn ask<A: Ask + Send>(&self, who: &str, ask: A) -> Did<A::Answer> {
        nbk_core::ask(&self.tree, self.caller(who)?, ask).await
    }

    /// Adds somebody right away, outside of any script.
    pub async fn welcome(&mut self, by: &str, name: &str) -> Did<()> {
        let join = What::Join {
            by: by.into(),
            name: name.into(),
            browser: "A browser at work".into(),
        };
        self.play(&name.to_lowercase(), join).await.map(drop)
    }

    async fn play(&mut self, who: &str, what: What) -> Did<Value> {
        let answer = match what {
            What::Join { by, name, browser } => {
                let new = op::AddAvatar { name, handle: None };
                let user = self.ask(&by, new).await?;
                let invite = op::Invite {
                    user: user.handle,
                    days: None,
                };
                let invitation = self.ask(&by, invite).await?;
                self.enter(who, &invitation.code, &browser).await?;
                Value::Null
            }
            What::Open { by, path, name } => {
                let new = op::MakeLink {
                    r#ref: path.parse()?,
                    name: Some(name),
                    until: None,
                };
                let made = self.ask(&by, new).await?;
                let anybody = self.tree.open_link(&made.key).await?;
                self.callers.insert(who.into(), anybody);
                Value::Null
            }
            What::Connect { by, ai } => {
                let connect = op::Connect {
                    user: ai.user.map(str::to_owned),
                    name: ai.name.into(),
                    kind: ConnectionKind::Mcp,
                    level: None,
                    only: None,
                    until: None,
                };
                let connected = self.ask(&by, connect).await?;
                let caller = self.tree.enter(&connected.key, None).await?;
                self.callers.insert(who.into(), caller);
                self.keys.insert(who.into(), connected.key);
                Value::Null
            }
            What::Do { op, mut input } => {
                self.fill(&mut input)?;
                let request = Request::from(Op::parse(op, input.clone())?);
                let answer = self.tree.run(self.caller(who)?, request).await?;
                self.made(&input, answer)?
            }
            What::Send {
                op,
                mut input,
                bytes,
            } => {
                self.fill(&mut input)?;
                let request = Request::from(Op::parse(op, input.clone())?);
                let bytes = Box::new(Cursor::new(bytes));
                let answer = self.tree.send(self.caller(who)?, request, bytes).await?;
                self.made(&input, answer)?
            }
            What::Arrive { arrival, bytes } => {
                let Whose::Node(node) = self.tree.whose(&arrival.to).await? else {
                    return Err(broken(format!("nobody has {}", arrival.to)));
                };
                self.tree.leave(&node, arrival, bytes).await?;
                Value::Null
            }
        };
        Ok(answer)
    }

    /// Remembers what was made, by its path.
    fn made(&mut self, input: &Value, answer: nbk_core::Answer) -> Did<Value> {
        let answer = serde_json::to_value(answer).map_err(|e| broken(e.to_string()))?;
        if let Some(folder) = input["in"].as_str() {
            let entry = answer.get("entry").unwrap_or(&answer);
            if let (Some(name), Some(at)) = (entry["name"].as_str(), entry["ref"].as_str()) {
                let folder = folder.trim_end_matches('/');
                self.refs.insert(format!("{folder}/{name}"), at.to_owned());
            }
        }
        // An avatar is made in one step, without signing in.
        if let (Some(handle), Some(id)) = (answer["handle"].as_str(), answer["id"].as_str()) {
            self.refs
                .insert(format!("/avatars/{handle}"), format!("node:{id}"));
        }
        Ok(answer)
    }

    /// Uses an invitation, in a browser that stays signed in. Whoever tries the demo
    /// comes in with the code that this makes for them.
    async fn enter(&mut self, who: &str, code: &str, browser: &str) -> Did<()> {
        let own = own_code(who)?;
        let way = WayIn::with_codes(vec![(self.hash)(&own)]);
        let user = self.tree.accept(code, way).await?;
        self.codes.insert(user.handle.clone(), own);
        let browser = Admit {
            name: browser.into(),
            kind: ConnectionKind::Browser,
            limits: Limits::NONE,
            until: None,
        };
        let (_, key) = self.tree.admit(&user.id, browser).await?;
        // They are there all day, so whatever asks for them gets an answer, such as a
        // vault.
        let caller = Caller {
            proved: Some(Duration::ZERO),
            ..self.tree.enter(&key, None).await?
        };
        self.callers.insert(who.into(), caller);
        self.refs.insert(
            format!("/avatars/{}", user.handle),
            format!("node:{}", user.id),
        );
        Ok(())
    }
}
