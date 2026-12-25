//! A day of work, over the real server: something somebody says becomes a task,
//! the task a pull request from an AI, that a change after a review and a merge,
//! then an event, and the decision a note that is shared with somebody from
//! outside. `docs/DEMO.md` has the whole day.
//!
//! Every step is looked at from the outside, by whoever should see it and by
//! whoever must not.

use crate::Demo;
use crate::git::Copy;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

/// A word that is in everything that happens today and nowhere else, so that
/// one search shows how much of the day somebody gets to see.
const WORD: &str = "pennant";

/// Everybody who takes part, signed in.
struct Day {
    demo: Demo,
    dana: String,
    sam: String,
    mika: String,
    jo: String,
    /// From outside. Has the folder with the photographs and nothing else.
    noor: String,
    claude: String,
}

/// The ref in an answer.
fn at(answer: &Value) -> String {
    let entry = answer.get("entry").unwrap_or(answer);
    entry["ref"].as_str().expect("a ref").to_owned()
}

impl Day {
    fn call(&self, who: &str, at: &str, action: &str, input: Value) -> Value {
        let call = json!({ "ref": at, "action": action, "input": input });
        self.demo.ok("/v1/call", who, call)["reply"].clone()
    }

    /// The status that somebody gets for looking at something.
    fn status(&self, who: &str, at: &str) -> u16 {
        self.demo.post("/v1/get", who, &json!({ "ref": at })).0
    }

    /// The notices somebody has not seen, in words. They count as seen after
    /// this, so each step only gets what is new.
    fn news(&self, who: &str) -> Vec<Value> {
        let unseen = json!({ "unseen": true, "limit": 100 });
        let all = self.demo.ok("/v1/notices", who, unseen)["items"].clone();
        self.demo.ok("/v1/see_notices", who, json!({}));
        all.as_array().expect("notices").clone()
    }

    /// The kinds of node in which somebody finds the word of the day.
    fn finds(&self, who: &str) -> BTreeSet<String> {
        let ask = json!({ "text": WORD, "limit": 100 });
        let found = self.demo.ok("/v1/search", who, ask);
        let hits = found["items"].as_array().expect("hits").iter();
        hits.map(|hit| hit["entry"]["kind"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Waits until somebody finds it in all of these. The index follows within
    /// moments of a change.
    #[track_caller]
    fn finds_all(&self, who: &str, kinds: &[&str]) {
        let kinds: BTreeSet<_> = kinds.iter().map(|kind| (*kind).to_owned()).collect();
        let mut found = BTreeSet::new();
        for _ in 0..300 {
            found = self.finds(who);
            if found == kinds {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("found in {found:?}, and not in {kinds:?}");
    }

    /// Everything that Noor could learn of the day by any way in.
    #[track_caller]
    fn noor_knows_nothing_of(&self, refs: &[&str]) {
        for at in refs {
            assert_eq!(self.status(&self.noor, at), 403, "Noor opens {at}");
        }
        for (list, input) in [
            ("/v1/activity", json!({ "limit": 1000 })),
            ("/v1/changes", json!({ "after": 0, "limit": 1000 })),
            ("/v1/shared", json!({})),
            ("/v1/notices", json!({ "limit": 100 })),
        ] {
            let got = self.demo.ok(list, &self.noor, input).to_string();
            for at in refs {
                let node = at.split(['#', '/']).next().unwrap();
                assert!(!got.contains(node), "{list} tells Noor of {at}");
            }
            assert!(!got.to_lowercase().contains(WORD), "{list} tells Noor");
        }
        let ask = json!({ "text": WORD });
        let found = self.demo.ok("/v1/search", &self.noor, ask);
        assert_eq!(found["items"], json!([]), "Noor finds something");
    }
}

/// Claude changes the code, and it reaches the main branch once somebody looked
/// at it. Returns the ref of the pull request.
fn a_pull_request(day: &Day, talk: &str, task: &str) -> String {
    let repo = json!({ "ref": "/booking/boathouse" });
    let repo = at(&day.demo.ok("/v1/get", &day.sam, repo));
    let on = |who: &str, pull: &str, action: &str, input: Value| {
        let id = pull.rsplit('/').next();
        let call = json!({ "ref": repo, "action": action, "on": id, "input": input });
        day.demo.post("/v1/call", who, &call)
    };
    // Nothing reaches the main branch that nobody has looked at.
    let rule = json!({ "branches": "main", "through_pull": true, "approvals": 1 });
    day.call(&day.sam, &repo, "add_rule", rule);

    // Claude clones it, pushes a branch, and says which task it is for.
    let flags =
        |red: u8| format!("//! Which boat flies which {WORD}.\n\npub const RED: u8 = {red};\n");
    let folder = tempfile::tempdir().unwrap();
    let clone = |who: &str, key: &str| {
        let host = day
            .demo
            .address
            .strip_prefix("http://")
            .expect("an address");
        let from = format!("http://{who}:{key}@{host}/git/booking/boathouse.git");
        Copy::clone(&from, &folder.path().join(who), who)
    };
    let code = clone("claude", &day.claude).expect("Claude clones it");
    code.ok(&["checkout", "--quiet", "-b", "flags"]);
    let commit = code.commit("src/flags.rs", &flags(7), "Say who flies what");
    code.ok(&["push", "--quiet", "origin", "flags"]);
    let why = clone("noor", &day.noor).err().expect("Noor has no access");
    assert!(why.contains("that you can open was not found"), "{why}");
    let open = json!({
        "title": format!("A {WORD} for each boat"), "from": "flags", "into": "main",
        "text": format!("For [this task]({task})."), "reviewers": [day.demo.ok("/v1/me", &day.sam, json!({}))["user"]["id"]],
    });
    let pull = day.call(&day.claude, &repo, "open_pull", open)["id"].clone();
    let pull = format!("{repo}#pull/{}", pull.as_str().unwrap());
    let has = |who: &str, field: &str| {
        let one = json!({ "ref": pull });
        day.demo.ok("/v1/get_record", who, one)["record"]["fields"][field].clone()
    };
    assert_eq!(has(&day.sam, "author"), has(&day.claude, "author"));
    let news = day.news(&day.sam);
    assert!(news.iter().any(|n| n["ref"] == json!(pull)), "{news:?}");

    // It cannot get around the review: not by merging, and not by writing to
    // the main branch itself.
    let (status, why) = on(&day.claude, &pull, "merge_pull", json!({ "how": "merge" }));
    assert_ne!(status, 200, "Claude merged by itself: {why}");
    let why = code.no(&["push", "origin", "flags:main"]);
    assert!(why.contains("main changes through a pull request"), "{why}");
    // It cannot take the rule away either, or approve its own work.
    let rules = json!({ "ref": repo, "query": { "kind": "rule", "limit": 9 } });
    let rules = day.demo.ok("/v1/query", &day.claude, rules);
    let rule = &rules["items"][0]["id"];
    let gone = json!({ "ref": repo, "action": "remove_rule", "on": rule, "input": {} });
    assert_eq!(day.demo.post("/v1/call", &day.claude, &gone).0, 403);
    on(&day.claude, &pull, "review", json!({ "says": "approved" }));
    let (status, why) = on(&day.claude, &pull, "merge_pull", json!({ "how": "merge" }));
    assert_ne!(status, 200, "Claude approved itself: {why}");
    assert_eq!(has(&day.sam, "state"), "open");

    // Sam asks for a look in the chat. Mika finds a mistake in one line.
    let ask = format!("Who has a minute? [A {WORD} for each boat]({pull})");
    day.call(&day.sam, talk, "send", json!({ "text": ask }));
    day.noor_knows_nothing_of(&[talk, &repo, &pull]);
    day.news(&day.claude);
    let line = json!({ "path": "src/flags.rs", "commit": commit, "line": 3, "count": 1 });
    let comment = json!({ "ref": pull, "text": "Red is hull 6.", "place": line });
    day.demo.ok("/v1/comment", &day.mika, comment);
    let changes = json!({ "says": "changes", "text": "The other way around, please." });
    assert_eq!(on(&day.mika, &pull, "review", changes).0, 200);
    let news = day.news(&day.claude);
    assert!(
        news.iter().any(|n| n["who"]["user"]["name"] == "Mika"),
        "{news:?}"
    );

    // Claude puts it right, Sam approves and merges.
    code.commit("src/flags.rs", &flags(6), "Red is hull 6");
    code.ok(&["push", "--quiet", "origin", "flags"]);
    for who in [&day.mika, &day.sam] {
        let yes = json!({ "says": "approved", "text": "Good." });
        assert_eq!(on(who, &pull, "review", yes).0, 200);
    }
    let (status, merged) = on(&day.sam, &pull, "merge_pull", json!({ "how": "squash" }));
    assert_eq!(status, 200, "{merged}");
    assert_eq!(has(&day.claude, "state"), "merged");
    let file = format!("{repo}/main/src/flags.rs");
    let now = day.demo.read(&day.jo, &file).expect("Jo reads the code");
    assert_eq!(String::from_utf8(now).unwrap(), flags(6));
    // Claude has it too, with the next pull.
    code.ok(&["checkout", "--quiet", "main"]);
    code.ok(&["pull", "--quiet", "--ff-only", "origin", "main"]);
    assert_eq!(code.read("src/flags.rs"), flags(6));
    day.noor_knows_nothing_of(&[talk, &repo, &pull]);
    pull
}

#[test]
fn a_day_of_work() {
    let folder = tempfile::tempdir().unwrap();
    let demo = Demo::start(&folder.path().join("demo"), &[]);
    let [dana, sam, mika, jo, noor] =
        ["dana", "sam", "mika", "jo", "noor"].map(|name| demo.sign_in(name));
    let claude = demo.key.clone();
    let day = Day {
        demo,
        dana,
        sam,
        mika,
        jo,
        noor,
        claude,
    };
    for who in [
        &day.dana,
        &day.sam,
        &day.mika,
        &day.jo,
        &day.noor,
        &day.claude,
    ] {
        day.news(who);
    }

    // Jo says something in a channel of the booking folder. Whoever works
    // there sees it.
    let talk = json!({ "in": "/booking", "name": "talk", "kind": "channel" });
    let talk = at(&day.demo.ok("/v1/create", &day.sam, talk));
    let write = json!({ "ref": talk, "user": "jo", "level": "write" });
    day.demo.ok("/v1/share", &day.sam, write);
    let said = format!("People ask which boat is theirs. Could each fly a {WORD}?");
    let sent = day.call(&day.jo, &talk, "send", json!({ "text": said }));
    let message = format!("{talk}#message/{}", sent["id"].as_str().unwrap());
    for who in [&day.sam, &day.claude, &day.dana] {
        let one = json!({ "ref": message });
        let found = day.demo.ok("/v1/get_record", who, one);
        assert_eq!(found["record"]["fields"]["text"], said);
    }
    day.noor_knows_nothing_of(&[&talk, &message]);

    // Sam makes a task out of it, for Claude, with a link to what was said.
    let tasks = "/launch/tasks";
    let me = |who: &str| day.demo.ok("/v1/me", who, json!({}))["user"]["id"].clone();
    let task = json!({
        "title": format!("A {WORD} for each boat"),
        "who": [me(&day.claude)],
        "links": [message],
    });
    let task = day.call(&day.sam, tasks, "add", task)["id"].clone();
    let table = at(&day.demo.ok("/v1/get", &day.sam, json!({ "ref": tasks })));
    let task = format!("{table}#row/{}", task.as_str().unwrap());
    let row = day
        .demo
        .ok("/v1/get_record", &day.claude, json!({ "ref": task }));
    assert_eq!(row["record"]["fields"]["links"], json!([message]));
    // Claude hears of it once, and goes from the task to what was said.
    let news = day.news(&day.claude);
    let yours: Vec<_> = news.iter().filter(|n| n["ref"] == json!(task)).collect();
    assert_eq!(yours.len(), 1, "{news:?}");
    day.noor_knows_nothing_of(&[&talk, &message, &table, &task]);

    let pull = a_pull_request(&day, &talk, &task);

    // The task is done, and Claude says so where it was asked.
    let done =
        json!({ "ref": tasks, "action": "done", "on": task.rsplit('/').next(), "input": {} });
    day.demo.ok("/v1/call", &day.claude, done);
    let answer = json!({ "text": format!("Red for hull 6, white for hull 7. Each {WORD} is 20 cm."), "answers": sent["id"] });
    day.call(&day.claude, &talk, "send", answer);
    let news = day.news(&day.jo);
    assert!(
        news.iter().any(|n| n["who"]["user"]["name"] == "Claude"),
        "{news:?}"
    );
    // An avatar stays where it was let in.
    assert_eq!(day.status(&day.claude, "/legal"), 403);
    assert_eq!(day.status(&day.claude, "/money"), 403);

    // Sam puts the day they go up in the calendar, with Jo and Noor as guests.
    let dates = at(&day
        .demo
        .ok("/v1/get", &day.sam, json!({ "ref": "/launch/dates" })));
    let event = json!({
        "title": "Flags go up", "start": "2027-06-01T09:00", "end": "PT30M", "zone": "UTC",
        "notes": format!("One {WORD} for each boat"), "guests": ["jo", "noor"],
    });
    let event = day.call(&day.sam, &dates, "add", event)["id"].clone();
    let event = format!("{dates}#event/{}", event.as_str().unwrap());
    let on = event.rsplit('/').next();
    let yes = json!({ "ref": dates, "action": "answer", "on": on, "input": { "answer": "yes" } });
    day.demo.ok("/v1/call", &day.jo, yes);
    // Noor is told of this one event, and still cannot look into the calendar.
    let news = day.news(&day.noor);
    assert_eq!(news.len(), 1, "{news:?}");
    assert!(news[0].to_string().contains("Flags go up"), "{news:?}");
    assert_eq!(day.status(&day.noor, &dates), 403);
    assert_eq!(day.status(&day.noor, &event), 403);

    // Dana writes down what was decided, with links to all of it.
    let text = format!(
        "# Flags\n\nEach boat flies a {WORD}. It began with [what Jo said]({message}), \
         became [a task]({task}) and [some code]({pull}), and they go up on \
         [this day]({event}).\n"
    );
    let note = json!({ "in": "/launch", "name": "flags.md", "text": text });
    let note = at(&day.demo.ok("/v1/create", &day.dana, note));
    assert_eq!(day.status(&day.noor, &note), 403);

    // Mika runs that folder, and lets Noor read the note.
    let read = json!({ "ref": note, "user": "noor", "level": "read" });
    day.demo.ok("/v1/share", &day.mika, read);
    let seen = day
        .demo
        .read(&day.noor, &note)
        .expect("Noor reads the note");
    assert_eq!(String::from_utf8(seen).unwrap(), text);
    // Reading is all. The links in it stay closed, and the way to it is not
    // told either.
    let more = json!({ "ref": note, "text": "Mine" });
    assert_eq!(day.demo.post("/v1/write", &day.noor, &more).0, 403);
    for closed in [&talk, &message, &table, &task, &pull, &dates, &event] {
        let (status, why) = day
            .demo
            .post("/v1/get", &day.noor, &json!({ "ref": closed }));
        assert_eq!(status, 403, "{closed}: {why}");
        let why = why.to_string();
        for name in ["talk", "tasks", "dates", "Flags", "boathouse"] {
            assert!(!why.contains(name), "{closed} tells its name: {why}");
        }
    }
    let entry = day.demo.ok("/v1/get", &day.noor, json!({ "ref": note }));
    assert_eq!(entry["above"], json!([]));

    // Everybody finds what they can open. Noor comes last, when all of it is in
    // the index, and finds the one note.
    for who in [&day.dana, &day.sam, &day.jo, &day.claude] {
        day.finds_all(who, &["calendar", "channel", "note", "repository", "table"]);
    }
    assert_eq!(day.finds(&day.noor), BTreeSet::from(["note".to_owned()]));

    // Dana takes back what Claude did today. What others wrote stays.
    let since = json!({ "since": 0, "user": "claude", "under": tasks });
    let undone = day.demo.ok("/v1/undo_since", &day.dana, since);
    assert!(
        !undone["changes"].as_array().unwrap().is_empty(),
        "{undone}"
    );
    let row = day
        .demo
        .ok("/v1/get_record", &day.dana, json!({ "ref": task }));
    let fields = &row["record"]["fields"];
    assert_ne!(fields["done"], true, "{row}");
    assert_eq!(fields["links"], json!([message]));
    assert_eq!(day.demo.read(&day.dana, &note), Ok(text.into_bytes()));
}
