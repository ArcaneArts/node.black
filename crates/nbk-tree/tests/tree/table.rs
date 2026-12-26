//! Every operation, tried by somebody with every level. An operation without a
//! row here fails the test.

use crate::stage::{Result, Stage};
use nbk_core::{Caller, Error, Level, OPERATIONS};
use nbk_driver::{Value, json};

/// The lowest level that may do it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lowest {
    /// Anybody who is signed in. What they get depends on what they may see.
    Anybody,
    Read,
    Write,
    Admin,
    /// Admin of the folder above, which none of the four are.
    Above,
    /// Whoever manages users.
    Manager,
    /// Admin of everything.
    Top,
}

/// The input for each operation on a list, `list`, that has a thing in it, or on
/// the folder it is in, or on the page beside it. The numbers keep names apart.
fn rows(folder: &str, list: &str, thing: &str, n: usize) -> Vec<(&'static str, Lowest, Value)> {
    use Lowest::*;
    let at = json!({ "ref": list });
    let page = format!("{folder}/page.txt");
    vec![
        ("get", Read, at.clone()),
        ("describe", Read, at.clone()),
        ("list", Read, json!({ "ref": folder })),
        ("find", Anybody, json!({})),
        ("search", Anybody, json!({ "text": "x" })),
        ("suggest", Anybody, json!({ "text": "x" })),
        ("backlinks", Read, at.clone()),
        ("kinds", Anybody, json!({})),
        (
            "create",
            Write,
            json!({ "in": folder, "name": format!("new {n}"), "kind": "file" }),
        ),
        (
            "link",
            Write,
            json!({ "in": folder, "to": list, "name": format!("link {n}") }),
        ),
        (
            "move",
            Write,
            json!({ "ref": list, "name": format!("list {n}") }),
        ),
        (
            "customize",
            Write,
            json!({ "ref": list, "color": { "hue": n % 360, "saturation": 50 } }),
        ),
        ("trash", Write, at.clone()),
        ("list_trash", Anybody, json!({})),
        ("restore", Write, at.clone()),
        ("delete", Admin, at.clone()),
        ("get_settings", Read, at.clone()),
        (
            "set_settings",
            Admin,
            json!({ "ref": list, "own": { "n": n } }),
        ),
        ("set_quota", Above, json!({ "ref": folder, "bytes": 1000 })),
        (
            "allow_servers",
            Top,
            json!({ "servers": ["mail.home.arpa"] }),
        ),
        ("get_backups", Top, json!({})),
        (
            "add_backup",
            Top,
            json!({ "way": "folder", "folder": "/tmp/copies" }),
        ),
        ("remove_backup", Top, json!({ "path": "/tmp/copies" })),
        ("backup_now", Top, json!({})),
        (
            "set_secret",
            Admin,
            json!({ "ref": list, "name": "password", "secret": "x" }),
        ),
        ("read", Read, json!({ "ref": page })),
        (
            "write",
            Write,
            json!({ "ref": page, "text": format!("{n}") }),
        ),
        ("upload", Anybody, json!({})),
        (
            "upload_part",
            Anybody,
            json!({ "hash": "0".repeat(64), "bytes": 1 }),
        ),
        ("get_record", Read, json!({ "ref": thing })),
        (
            "query",
            Read,
            json!({ "ref": list, "query": { "kind": "thing" } }),
        ),
        ("record_changes", Read, json!({ "ref": list, "after": 0 })),
        (
            "tally",
            Read,
            json!({ "ref": list, "query": { "kind": "thing" } }),
        ),
        (
            "call",
            Write,
            json!({ "ref": list, "action": "add", "input": { "title": "a" } }),
        ),
        (
            "call_all",
            Write,
            json!({ "ref": list, "calls": [{ "action": "add", "input": { "title": "a" } }] }),
        ),
        (
            "merge",
            Write,
            json!({ "ref": list, "base": 0, "changes": [
            { "put": { "kind": "thing", "id": format!("m{n}"), "fields": { "title": "m" } } }
        ] }),
        ),
        ("get_status", Read, at.clone()),
        ("read_export", Read, at.clone()),
        ("imports", Anybody, json!({})),
        ("run_import", Anybody, json!({ "id": "x" })),
        ("stop_import", Anybody, json!({ "id": "x" })),
        ("get_access", Read, at.clone()),
        (
            "share",
            Admin,
            json!({ "ref": list, "user": "lee", "level": "read" }),
        ),
        ("unshare", Admin, json!({ "ref": list, "user": "lee" })),
        ("limit", Admin, json!({ "ref": list, "on": false })),
        ("make_link", Admin, at.clone()),
        ("end_link", Admin, json!({ "ref": list, "id": "none" })),
        ("ask_access", Anybody, at.clone()),
        (
            "refuse_access",
            Admin,
            json!({ "ref": list, "user": "lee" }),
        ),
        ("shared", Anybody, json!({})),
        ("given", Anybody, json!({})),
        ("me", Anybody, json!({})),
        ("avatars", Anybody, json!({})),
        (
            "add_avatar",
            Anybody,
            json!({ "name": format!("Nobody {n}") }),
        ),
        (
            "set_avatar",
            Manager,
            json!({ "user": "lee", "name": "Lee" }),
        ),
        ("set_status", Anybody, json!({ "text": "here" })),
        ("invite", Manager, json!({ "user": "newcomer" })),
        (
            "turn_avatar",
            Manager,
            json!({ "user": "newcomer", "on": true }),
        ),
        (
            "remove_avatar",
            Top,
            json!({ "user": "newcomer", "to": "lee" }),
        ),
        ("connections", Manager, json!({ "user": "lee" })),
        // Dana made it, and nobody signs in to it. Running everything is not enough.
        (
            "connect",
            Top,
            json!({ "user": "helper", "name": "x", "kind": "mcp" }),
        ),
        (
            "take_way_in",
            Top,
            json!({ "user": "helper", "way": "mcp" }),
        ),
        (
            "add_ssh_key",
            Top,
            json!({
                "user": "helper", "level": "read",
                "public_key": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ",
            }),
        ),
        (
            "set_connection",
            Anybody,
            json!({ "id": "c0", "on": false }),
        ),
        ("history", Read, at.clone()),
        ("undo", Anybody, json!({ "changes": [] })),
        ("undo_since", Anybody, json!({ "since": 0 })),
        ("activity", Anybody, json!({})),
        ("opened", Admin, at.clone()),
        ("opened_by", Manager, json!({ "user": "lee" })),
        ("opened_in", Manager, json!({ "user": "lee" })),
        ("get_usage", Admin, at.clone()),
        ("changes", Anybody, json!({})),
        ("comments", Read, at.clone()),
        ("comment", Write, json!({ "ref": list, "text": "hello" })),
        (
            "set_comment",
            Write,
            json!({ "ref": list, "id": "1", "text": "hello" }),
        ),
        (
            "react",
            Write,
            json!({ "ref": list, "id": "1", "emoji": "👍", "on": true }),
        ),
        (
            "resolve",
            Write,
            json!({ "ref": list, "thread": "1", "on": true }),
        ),
        ("notices", Anybody, json!({})),
        ("see_notices", Anybody, json!({})),
        ("read_notice", Anybody, json!({ "id": "1" })),
        ("get_notice_settings", Anybody, json!({})),
        ("set_quiet", Anybody, json!({})),
        ("silence", Read, json!({ "ref": list, "tell": "nothing" })),
        ("get_choices", Anybody, json!({})),
        ("set_choices", Anybody, json!({ "values": {} })),
        ("set_defaults", Top, json!({ "values": {} })),
        ("here", Read, at.clone()),
        ("arrive", Read, json!({ "ref": list, "screen": "1" })),
        ("leave", Anybody, json!({ "ref": list, "screen": "1" })),
        ("visit", Read, at.clone()),
        ("signal", Write, json!({ "ref": list, "message": "typing" })),
        ("calls", Anybody, json!({})),
        // Starting one needs more. That has a test of its own.
        (
            "join_call",
            Read,
            json!({ "ref": list, "screen": "1", "id": "gone" }),
        ),
        ("leave_call", Anybody, json!({ "ref": list })),
        (
            "signal_call",
            Read,
            json!({ "ref": list, "screen": "1", "to": "2" }),
        ),
        ("meet", Anybody, json!({ "key": "0".repeat(64), "at": [] })),
        ("near", Read, json!({ "ref": page, "hash": "0".repeat(64) })),
        (
            "piece_hashes",
            Read,
            json!({ "ref": page, "hash": "0".repeat(64) }),
        ),
        ("may_give", Anybody, json!({ "permits": [] })),
        ("join_code", Write, at.clone()),
        ("programs", Anybody, json!({})),
        ("cut_off", Write, at.clone()),
        ("uses", Write, at.clone()),
        ("end_use", Write, json!({ "ref": list, "id": "1" })),
        ("start_job", Write, json!({ "ref": list, "image": "x" })),
        ("jobs", Anybody, json!({})),
        ("get_job", Anybody, json!({ "id": "1" })),
        ("job_output", Anybody, json!({ "id": "1" })),
        ("stop_job", Anybody, json!({ "id": "1" })),
        ("run_job_again", Anybody, json!({ "id": "1" })),
        ("run_command", Write, json!({ "ref": list, "run": "true" })),
        ("terminals", Write, at.clone()),
        ("see_screen", Write, at.clone()),
        ("use_screen", Write, json!({ "ref": list, "acts": [] })),
        ("copy", Anybody, json!({ "from": [list], "to": list })),
        ("copies", Anybody, json!({})),
        ("stop_copy", Anybody, json!({ "id": "1" })),
        ("watch", Anybody, json!({})),
    ]
}

/// A folder with a page and a list in it. Returns the refs of the list and of a
/// thing in it.
async fn fill(stage: &Stage, who: &Caller, above: &str, name: &str) -> (String, String) {
    let make = async |folder: &str, name: &str, kind: &str| {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = stage.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    };
    make(above, name, "folder").await;
    let folder = format!("{above}/{name}");
    make(&folder, "page.txt", "text").await;
    let list = make(&folder, "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "first" } });
    let first = stage.ok(who, "call", add).await;
    let thing = format!("{list}#thing/{}", first["reply"].as_str().unwrap());
    (list, thing)
}

/// Whether somebody was let through. Whatever happens after that is for other
/// tests, and some of it is not built yet.
fn let_through(answer: &Result<Value>) -> bool {
    !matches!(answer, Err(Error::NoAccess { .. }))
}

#[tokio::test(flavor = "multi_thread")]
async fn every_operation_asks_for_its_level() {
    let stage = Stage::new().await;
    stage.make("/", "shared", "folder").await;
    let (list, thing) = fill(&stage, &stage.dana, "/shared", "inner").await;
    stage.person("Lee").await;
    for name in ["Newcomer", "Helper"] {
        let new = json!({ "name": name });
        stage.ok(&stage.dana, "add_avatar", new).await;
    }
    stage.make("/", "other", "folder").await;

    let mut people: Vec<(&str, Option<Level>, Caller)> = Vec::new();
    for (name, level) in [
        ("Nora", None),
        ("Rita", Some(Level::Read)),
        ("Wim", Some(Level::Write)),
        ("Ada", Some(Level::Admin)),
        ("Max", None),
    ] {
        let caller = stage.person(name).await;
        if let Some(level) = level {
            let level = serde_json::to_value(level).unwrap();
            let user = name.to_lowercase();
            stage
                .share("/shared/inner", &user, level.as_str().unwrap())
                .await;
        }
        people.push((name, level, caller));
    }
    // Max looks after the accounts and nothing else.
    stage.share("/avatars", "max", "admin").await;
    people.push(("Dana", Some(Level::Admin), stage.dana.clone()));

    let rows_for = |n| rows("/shared/inner", &list, &thing, n);
    let covered: Vec<_> = rows_for(0).iter().map(|(id, ..)| *id).collect();
    let all: Vec<_> = OPERATIONS.iter().map(|op| op.id).collect();
    assert_eq!(
        covered, all,
        "every operation needs a row, in the order of the list"
    );

    let mut wrong = Vec::new();
    for (n, (name, level, caller)) in people.iter().enumerate() {
        for (id, from, input) in rows_for(n) {
            let expected = match from {
                Lowest::Anybody => true,
                Lowest::Read => *level >= Some(Level::Read),
                Lowest::Write => *level >= Some(Level::Write),
                Lowest::Admin => *level >= Some(Level::Admin),
                Lowest::Manager => matches!(*name, "Max" | "Dana"),
                Lowest::Above | Lowest::Top => *name == "Dana",
            };
            let answer = stage.run(caller, id, input).await;
            if let_through(&answer) != expected {
                wrong.push(format!("{name} {id}: expected {expected}, got {answer:?}"));
            }
            if matches!(&answer, Err(Error::Broken { .. })) {
                wrong.push(format!("{name} {id}: {answer:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Nobody gets an answer who is not signed in any more.
#[tokio::test(flavor = "multi_thread")]
async fn no_operation_works_for_somebody_who_was_turned_off() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    stage.share("/", "lee", "admin").await;
    let off = json!({ "user": "lee", "on": false });
    stage.ok(&stage.dana, "turn_avatar", off).await;
    for (id, _, input) in rows("/x", "/", "/", 0) {
        let answer = stage.run(&lee, id, input).await;
        assert_eq!(answer, Err(Error::SignedOut), "{id}");
    }
}

/// Three folders with the same in them: an ordinary one, one that is closed to
/// whoever can open what is above it, and one of somebody's own.
const PLACES: [&str; 3] = ["/shared/inner", "/shared/closed", "/avatars/sam/mine"];

/// Everybody who came to a level, or to none, in one way, and tries everything
/// in the three places.
struct Ways {
    stage: Stage,
    sam: Caller,
    /// The list and the thing in each of the places.
    there: Vec<(String, String)>,
    tried: usize,
    wrong: Vec<String>,
}

impl Ways {
    async fn new() -> Self {
        let stage = Stage::new().await;
        let sam = stage.person("Sam").await;
        stage.person("Lee").await;
        stage.make("/", "shared", "folder").await;
        stage.make("/", "other", "folder").await;
        let mut there = Vec::new();
        for (who, above, name) in [
            (&stage.dana, "/shared", "inner"),
            (&stage.dana, "/shared", "closed"),
            (&sam, "/avatars/sam", "mine"),
        ] {
            there.push(fill(&stage, who, above, name).await);
        }
        let limit = json!({ "ref": "/shared/closed", "on": true });
        stage.ok(&stage.dana, "limit", limit).await;
        Self {
            stage,
            sam,
            there,
            tried: 0,
            wrong: Vec::new(),
        }
    }

    /// Somebody new, with shares: where, the level, and what else there is to say
    /// about it. Whoever can gives it to them.
    async fn person(&mut self, shares: &[(&str, Level, Value)]) -> Caller {
        self.tried += 1;
        let name = format!("Person{}", self.tried);
        let who = self.stage.person(&name).await;
        for (at, level, more) in shares {
            let mut share = json!({ "ref": at, "user": who.user, "level": level });
            for (field, value) in more.as_object().into_iter().flatten() {
                share[field] = value.clone();
            }
            let theirs = at.starts_with("/avatars/sam");
            let giver = if theirs { &self.sam } else { &self.stage.dana };
            self.stage.ok(giver, "share", share).await;
        }
        who
    }

    /// Tries every operation that asks for a level there, in each place.
    async fn expect(&mut self, way: &str, who: &Caller, levels: [Option<Level>; 3]) {
        for ((place, (list, thing)), level) in PLACES.iter().zip(&self.there).zip(levels) {
            self.tried += 1;
            for (id, from, input) in rows(place, list, thing, self.tried) {
                let needs = match from {
                    // It changes what its owner hears, and a key with Read changes
                    // nothing at all.
                    Lowest::Read
                        if ["silence", "join_call", "signal_call"].contains(&id)
                            && ["a key", "a key for this folder"].contains(&way) =>
                    {
                        Level::Write
                    }
                    Lowest::Read => Level::Read,
                    Lowest::Write => Level::Write,
                    Lowest::Admin => Level::Admin,
                    _ => continue,
                };
                let answer = self.stage.run(who, id, input).await;
                if let_through(&answer) != (level >= Some(needs)) {
                    let wrong = format!("{way}: {id} in {place} with {level:?} says {answer:?}");
                    self.wrong.push(wrong);
                }
                if matches!(&answer, Err(Error::Broken { .. })) {
                    self.wrong
                        .push(format!("{way}: {id} in {place}: {answer:?}"));
                }
            }
        }
    }
}

/// Every operation at every level again, for each way to come to one: sharing
/// at different depths, for a time, for one folder only, in what is closed, in a
/// folder of one's own, with a key, and as an AI.
#[tokio::test(flavor = "multi_thread")]
async fn a_level_is_the_same_however_somebody_came_to_it() {
    use Level::{Admin, Read, Write};
    let mut ways = Ways::new().await;
    let plain = || json!({});
    let only_here = || json!({ "only_here": true });
    let until = |stage: &Stage, more: i64| json!({ "until": stage.now() + more });

    for level in [Read, Write, Admin] {
        let some = Some(level);
        // What is closed lets in an Admin from above, and nobody else from there.
        let closed = some.filter(|level| *level == Admin);
        for (way, shares, levels) in [
            (
                "at the top",
                vec![("/", level, plain())],
                [some, closed, None],
            ),
            (
                "one folder up",
                vec![("/shared", level, plain())],
                [some, closed, None],
            ),
            (
                "at the folder",
                vec![(PLACES[0], level, plain())],
                [some, None, None],
            ),
            (
                "in what is closed",
                vec![(PLACES[1], level, plain())],
                [None, some, None],
            ),
            (
                "by somebody, in their own folder",
                vec![(PLACES[2], level, plain())],
                [None, None, some],
            ),
            (
                "only this folder",
                vec![(PLACES[0], level, only_here())],
                [some, None, None],
            ),
            (
                "only the folder above",
                vec![("/shared", level, only_here())],
                [None; 3],
            ),
            (
                "more below than above",
                vec![("/", Read, plain()), (PLACES[0], level, plain())],
                [some, None, None],
            ),
            (
                "less below than above",
                vec![("/shared", level, plain()), (PLACES[0], Read, plain())],
                [some, closed, None],
            ),
            (
                "everywhere",
                PLACES.map(|place| (place, level, plain())).to_vec(),
                [some; 3],
            ),
            (
                "to look after accounts",
                vec![("/avatars", level, plain())],
                [None; 3],
            ),
        ] {
            let who = ways.person(&shares).await;
            ways.expect(way, &who, levels).await;
        }

        // For an hour, and an hour later.
        let hour = 3_600_000;
        let soon = until(&ways.stage, hour);
        let who = ways.person(&[(PLACES[0], level, soon)]).await;
        ways.expect("for an hour", &who, [some, None, None]).await;
        ways.stage.wait(hour);
        ways.expect("after that hour", &who, [None; 3]).await;

        // A key has no more than was chosen for it, and no more than whoever it is
        // for.
        let text = serde_json::to_value(level).unwrap();
        let text = text.as_str().unwrap();
        let boss = ways.person(&[("/shared", Admin, plain())]).await;
        let key = ways.stage.key(&boss, text, None).await;
        ways.expect("a key", &key, [some, some, None]).await;
        let there = Some(&[PLACES[0]][..]);
        let key = ways.stage.key(&boss, text, there).await;
        ways.expect("a key for this folder", &key, [some, None, None])
            .await;
        let small = ways.person(&[("/shared", level, plain())]).await;
        let key = ways.stage.key(&small, "admin", None).await;
        ways.expect("a key of somebody", &key, [some, closed, None])
            .await;
        // What comes over MCP has exactly what they have.
        let ai = ways.stage.ai(&small, None).await;
        ways.expect("an AI", &ai, [some, closed, None]).await;
        let both = [("/shared", Admin, plain()), ("/other", Admin, plain())];
        let boss = ways.person(&both).await;
        let there = Some(&["/other"][..]);
        let key = ways.stage.key(&boss, text, there).await;
        ways.expect("a key for another folder", &key, [None; 3])
            .await;
    }
    let (sam, dana) = (ways.sam.clone(), ways.stage.dana.clone());
    ways.expect("their own folder", &sam, [None, None, Some(Admin)])
        .await;
    let all = [Some(Admin), Some(Admin), None];
    ways.expect("whoever runs everything", &dana, all).await;
    assert!(ways.wrong.is_empty(), "{}", ways.wrong.join("\n"));
}
