//! Files from other services. Nobody may look into one that is closed to them,
//! put anything where they may not write, or hear that somebody else has an
//! import.
//!
//! What stands around the tree here is the real thing, apart from the program
//! that reads files: that one is not there. So looking into a file always ends
//! with "it cannot be read", after everything that has to be asked before. A few
//! imports of several people wait to be started, each with a word in it that
//! nobody else ever hears.

use super::Say::{Cannot, Yes};
use super::{World, gone, has, how};
use crate::model::Seat;
use nbk_core::{Level, Op, Request};
use nbk_driver::{Value, json};
use nbk_formats::Apart;
use nbk_import::Importing;
use std::sync::Arc;

/// An import that waits.
struct Waiting {
    id: String,
    /// Whose it is.
    user: String,
}

pub(super) struct Bringing {
    core: Importing,
    waiting: Vec<Waiting>,
    _folder: tempfile::TempDir,
}

/// Whether a seat sees only a part of what its user has. Imports of the others
/// are none of its business then.
fn limited(seat: &Seat) -> bool {
    seat.ai || seat.most != Level::Admin || seat.only.is_some()
}

/// An import as it is kept between two starts of the server.
fn kept(n: usize, user: &str, word: &str, file: &str, now: i64) -> (String, Value) {
    let id = format!("{n:032x}");
    let part = json!({
        "id": word, "name": word, "kind": "board", "closed": true, "on": false,
        "holds": [{ "what": word, "count": 3 }], "done": 0, "total": 3, "made": null,
    });
    let import = json!({
        "id": id, "file": { "ref": file, "name": word }, "service": "Slack", "state": "ready",
        "why": null, "name": word, "holds": [{ "what": word, "count": 3 }], "parts": [part],
        "left": [{ "what": word, "count": null, "why": word }], "done": 0, "total": 3,
        "to": null, "made": [], "began": now, "ended": null,
    });
    let job = json!({
        "import": import, "user": user, "scope": null, "rev": 1, "without": [],
        "closed": false, "at": {}, "lost": {},
    });
    (id, job)
}

impl World {
    /// Sets it up, once everybody is there.
    async fn start_bringing(&mut self) -> Bringing {
        let folder = tempfile::tempdir().unwrap();
        let mut waiting = Vec::new();
        for n in 0..self.seats.len() {
            let seat = &self.seats[n];
            if limited(seat) || seat.really.is_some() {
                continue;
            }
            // The core knows users without what stands in front of a ref.
            let (user, id) = (seat.caller.user.to_string(), seat.user.clone());
            let word = self.word();
            let (import, job) = kept(n, &user, &word, &id, self.model.now);
            let path = folder.path().join(format!("{import}.json"));
            std::fs::write(path, job.to_string()).unwrap();
            // Whoever is this user, without limits, may know it.
            for (other, ear) in self.seats.iter().zip(&mut self.ears) {
                if other.user == id && !limited(other) {
                    ear.known.insert(word.clone());
                }
            }
            waiting.push(Waiting {
                id: import,
                user: id,
            });
        }
        assert!(waiting.len() > 2, "nobody to keep anything from");
        let clock = self.ground.clock.clone();
        let clock = Arc::new(move || clock.load(std::sync::atomic::Ordering::SeqCst));
        let tree = Arc::new(self.ground.tree.clone());
        let nobody = Apart::program("/there/is/no/such/program");
        let path = folder.path().to_owned();
        Bringing {
            core: Importing::new(tree, &nobody, path, clock).unwrap(),
            waiting,
            _folder: folder,
        }
    }

    /// Asks through imports, and gives how it went and all that was said.
    async fn ask_import(&mut self, seat: usize, op: &str, input: Value) -> super::Say {
        use nbk_core::Core as _;
        let asked = format!("{op} {input}");
        let core = self.bringing.as_ref().unwrap().core.clone();
        let request = Request::from(Op::parse(op, input).unwrap());
        let answer = core.run(&self.seats[seat].caller, request).await;
        let went = how(&answer);
        let told = match answer {
            Ok(answer) => serde_json::to_string(&answer).unwrap(),
            Err(e) => format!("{e:?} {e}"),
        };
        self.scan(seat, &asked, &told);
        went
    }

    pub(super) async fn bring(&mut self) {
        if self.bringing.is_none() {
            self.bringing = Some(self.start_bringing().await);
        }
        for _ in 0..4 {
            let n = self.dice.below(self.seats.len());
            let seat = self.seats[n].clone();
            let works = self.model.works(&seat);

            // Looking into a file, wherever it is.
            let at = self.any_node();
            let expected = has(&self.model, &seat, &at, Level::Read, false);
            let input = json!({ "ref": at });
            let went = self.ask_import(n, "read_export", input).await;
            // Not everything is a file, and that is no secret once it is open.
            if went != expected && !(expected == Yes && went == Cannot) {
                let (place, who) = (self.model.path(&at), seat.name);
                self.wrong.push(format!(
                    "BRING {who} looks into {place}: expected {expected:?}, got {went:?}"
                ));
            }

            // The imports of everybody, also their own.
            let waiting = &self.bringing.as_ref().unwrap().waiting;
            let which = self.dice.below(waiting.len());
            let (id, owner) = (waiting[which].id.clone(), waiting[which].user.clone());
            let theirs = owner == seat.user && !limited(&seat);
            let expected = match (works, theirs) {
                (false, _) => gone(&self.model, &seat),
                (_, true) => Yes,
                (_, false) => Cannot,
            };
            for op in ["imports", "stop_import"] {
                let went = self.ask_import(n, op, json!({ "id": id })).await;
                if went != expected {
                    self.wrong.push(format!(
                        "BRING {op} of {owner} by {}: expected {expected:?}, got {went:?}",
                        seat.name
                    ));
                }
            }
            let all = self.ask_import(n, "imports", json!({})).await;
            if (all == Yes) != works {
                let who = seat.name;
                self.wrong
                    .push(format!("BRING all imports of {who}: {all:?}"));
            }

            // Starting one, in a folder where that must not work. Where it would,
            // it would make something that the model knows nothing of.
            let to = self.any_node();
            if !self.model.holds_nodes(&to) {
                continue;
            }
            let there = has(&self.model, &seat, &to, Level::Write, true);
            if there == Yes && theirs {
                continue;
            }
            let expected = if expected == Yes { there } else { expected };
            let input = json!({ "id": id, "to": to });
            let went = self.ask_import(n, "run_import", input).await;
            if went != expected {
                let (place, who) = (self.model.path(&to), seat.name);
                self.wrong.push(format!(
                    "BRING {who} starts one of {owner} in {place}: expected {expected:?}, got {went:?}"
                ));
            }
        }
    }
}

/// So that a change to how imports are kept does not make all of this empty: then
/// nobody would have any, and nothing could leak.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_an_import_finds_it() {
    let ground = crate::ground::Ground::new().await;
    let folder = tempfile::tempdir().unwrap();
    let user = ground.dana.user.to_string();
    let file = format!("node:{user}");
    let (id, job) = kept(1, &user, "u1u", &file, ground.now());
    std::fs::write(folder.path().join(format!("{id}.json")), job.to_string()).unwrap();
    let now = ground.now();
    let core = Importing::new(
        Arc::new(ground.tree.clone()),
        &Apart::program("/there/is/no/such/program"),
        folder.path().to_owned(),
        Arc::new(move || now),
    )
    .unwrap();
    let all = nbk_core::op::Imports { id: None };
    let all = nbk_core::ask(&core, &ground.dana, all).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].id.as_str(), all[0].name.as_str()),
        (id.as_str(), "u1u")
    );
}
