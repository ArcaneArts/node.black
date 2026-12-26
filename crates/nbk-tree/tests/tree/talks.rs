//! Comments: who may write and read them, who hears of them, and where the words
//! are that they are about.

use crate::stage::{Result, Stage};
use nbk_core::{Accounts, Caller, Core, Error, Level, Op, Request};
use nbk_driver::{Value, json};

async fn office() -> Stage {
    let stage = Stage::new().await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "plan.txt", "text").await;
    let text = "Harbor plan\n\nWe open at six.\nBring a coat and a map.\n";
    write(&stage, "/work/plan.txt", text).await;
    stage
}

async fn write(stage: &Stage, at: &str, text: &str) {
    stage.wait(1);
    let write = json!({ "ref": at, "text": text });
    stage.ok(&stage.dana, "write", write).await;
}

/// Says something, and gives the conversation.
async fn say(stage: &Stage, who: &Caller, at: &str, text: &str) -> Value {
    stage.wait(1);
    stage
        .ok(who, "comment", json!({ "ref": at, "text": text }))
        .await
}

/// Everything that is written in the conversations about something.
async fn said(stage: &Stage, who: &Caller, at: &str) -> Vec<Vec<String>> {
    let page = stage.ok(who, "comments", json!({ "ref": at })).await;
    let threads = page["items"].as_array().unwrap().iter();
    let remarks = |thread: &Value| {
        let all = thread["remarks"].as_array().unwrap().iter();
        all.map(|one| {
            let who = one["who"]["user"]["name"].as_str().unwrap();
            format!("{who}: {}", one["text"].as_str().unwrap())
        })
        .collect()
    };
    threads.map(remarks).collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn is_refused(answer: &Result<Value>) -> bool {
    matches!(answer, Err(Error::Refused { .. }))
}

fn no(needs: Level) -> Result<Value> {
    Err(Error::NoAccess { needs })
}

/// What somebody was told, as `sentence: text`.
async fn told(stage: &Stage, who: &Caller) -> Vec<String> {
    let page = stage.ok(who, "notices", json!({})).await;
    let all = page["items"].as_array().unwrap().iter();
    let words = |one: &Value| {
        let said = one["said"]["values"]["text"].as_str().unwrap_or("-");
        format!("{}: {said}", one["said"]["text"].as_str().unwrap())
    };
    let ours = all.filter(|one| matches!(&*text(&one["what"]), "mentioned" | "commented"));
    ours.map(words).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn people_talk_about_a_file() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let at = "/work/plan.txt";
    let first = say(&stage, &stage.dana, at, "Is six right?").await;
    let thread = text(&first["id"]);
    stage.wait(1);
    let reply = json!({ "ref": at, "text": "Seven!", "thread": thread });
    let both = stage.ok(&sam, "comment", reply).await;
    assert_eq!(both["remarks"].as_array().unwrap().len(), 2);
    say(&stage, &sam, at, "Where is the map?").await;
    assert_eq!(
        said(&stage, &sam, at).await,
        [
            vec!["Dana: Is six right?", "Sam: Seven!"],
            vec!["Sam: Where is the map?"]
        ]
    );
    // The file is what it was, and can still be read and written.
    let read = stage.ok(&sam, "read", json!({ "ref": at })).await;
    assert!(text(&read["text"]).starts_with("Harbor plan"));

    // Done, and open again with the next word.
    let done = json!({ "ref": at, "thread": thread, "on": true });
    let after = stage.ok(&sam, "resolve", done).await;
    assert_eq!(after["resolved"]["who"]["user"]["name"], "Sam");
    assert_eq!(said(&stage, &sam, at).await.len(), 1);
    let all = json!({ "ref": at, "resolved": true });
    let all = stage.ok(&sam, "comments", all).await;
    assert_eq!(all["items"].as_array().unwrap().len(), 2);
    let one = format!("{}#_talk/{thread}", text(&both["ref"]));
    let more = say(&stage, &sam, &one, "Or eight?").await;
    assert_eq!(more["id"], thread.as_str());
    assert_eq!(more["resolved"], json!(null));
    assert_eq!(said(&stage, &sam, &one).await[0].len(), 3);

    // Only what somebody wrote themselves can be changed, and only by them.
    let ids = more["remarks"].as_array().unwrap().iter();
    let ids: Vec<_> = ids.map(|one| text(&one["id"])).collect();
    let change = |id: &str, to: Value| json!({ "ref": at, "id": id, "text": to });
    let theirs = stage.run(&stage.dana, "set_comment", change(&ids[1], json!("Six!")));
    assert!(is_refused(&theirs.await));
    let mine = change(&ids[1], json!("Seven, I think"));
    stage.ok(&sam, "set_comment", mine).await;
    let gone = stage.run(&sam, "set_comment", change(&ids[0], json!(null)));
    assert_eq!(gone.await, no(Level::Admin));
    // An Admin can remove what others wrote.
    stage
        .ok(&stage.dana, "set_comment", change(&ids[2], json!(null)))
        .await;
    assert_eq!(
        said(&stage, &sam, &one).await,
        [["Dana: Is six right?", "Sam: Seven, I think"]]
    );
    // A conversation is gone with its last remark.
    stage
        .ok(&stage.dana, "set_comment", change(&ids[0], json!(null)))
        .await;
    stage
        .ok(&sam, "set_comment", change(&ids[1], json!(null)))
        .await;
    assert_eq!(said(&stage, &sam, at).await, [["Sam: Where is the map?"]]);
    let gone = stage.run(&sam, "comments", json!({ "ref": one })).await;
    assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
}

/// A program can say a lot in one millisecond, and a clock can be put back.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_said_first_stays_first() {
    let stage = office().await;
    let at = "/work/plan.txt";
    let first = say(&stage, &stage.dana, at, "0").await;
    for n in 1..12 {
        if n == 6 {
            stage.wait(-60_000);
        }
        let ask = json!({ "ref": at, "text": n.to_string(), "thread": first["id"] });
        stage.ok(&stage.dana, "comment", ask).await;
    }
    let expected: Vec<_> = (0..12).map(|n| format!("Dana: {n}")).collect();
    assert_eq!(said(&stage, &stage.dana, at).await, [expected]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_emoji_counts_once_for_everybody() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let at = "/work/plan.txt";
    let first = say(&stage, &stage.dana, at, "Six it is").await;
    let id = text(&first["remarks"][0]["id"]);
    let react = |emoji: &str, on| json!({ "ref": at, "id": id, "emoji": emoji, "on": on });
    for (who, emoji) in [
        (&sam, "🎉"),
        (&stage.dana, "🎉"),
        (&sam, "🎉"),
        (&sam, "👍"),
    ] {
        stage.wait(1);
        stage.ok(who, "react", react(emoji, true)).await;
    }
    let now = stage.ok(&sam, "react", react("👍", true)).await;
    let shown = |thread: &Value| {
        let all = thread["remarks"][0]["reactions"].as_array().unwrap().iter();
        all.map(|one| {
            let who = one["who"].as_array().unwrap().iter();
            let who: Vec<_> = who.map(|who| text(&who["name"])).collect();
            format!("{} {}", one["emoji"].as_str().unwrap(), who.join(" "))
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(shown(&now), ["🎉 Sam Dana", "👍 Sam"]);
    let now = stage.ok(&sam, "react", react("🎉", false)).await;
    assert_eq!(shown(&now), ["🎉 Dana", "👍 Sam"]);
    for odd in ["", "lol", " ", "🎉 🎉"] {
        let answer = stage.run(&sam, "react", react(odd, true)).await;
        assert!(matches!(answer, Err(Error::BadInput { .. })), "{odd:?}");
    }
}

/// Whoever may read a node may read what is said about it, and writing needs
/// Write. In every special case there is.
#[tokio::test(flavor = "multi_thread")]
async fn comments_go_by_the_access_of_what_they_are_about() {
    let stage = office().await;
    stage.make("/work", "legal", "folder").await;
    stage.make("/work/legal", "deal.txt", "text").await;
    let bot = stage.avatar("Bot").await;
    let sam = stage.person("Sam").await;
    let deep = "/work/legal/deal.txt";
    say(&stage, &stage.dana, "/work/plan.txt", "about the plan").await;
    say(&stage, &stage.dana, "/work", "about the folder").await;
    say(&stage, &stage.dana, deep, "about the deal").await;
    let diary = json!({ "in": "/avatars/sam", "name": "diary.txt" });
    stage.ok(&sam, "create", diary).await;
    say(&stage, &sam, "/avatars/sam/diary.txt", "about me").await;

    // `r` for reading, `w` for writing as well, on four things.
    let places = ["/work", "/work/plan.txt", deep, "/avatars/sam/diary.txt"];
    let may = async |who: &Caller| {
        let mut out = String::new();
        for at in places {
            let read = stage.run(who, "comments", json!({ "ref": at })).await;
            let hello = json!({ "ref": at, "text": "hello" });
            let write = stage.run(who, "comment", hello).await;
            out.push(match (&read, &write) {
                (Ok(_), Ok(_)) => 'w',
                (Ok(_), write) if *write == no(Level::Write) => 'r',
                (Err(Error::NoAccess { .. }), Err(Error::NoAccess { .. })) => '-',
                other => panic!("{at}: {other:?}"),
            });
        }
        out
    };
    assert_eq!(may(&bot).await, "----");
    stage.share("/work", "bot", "read").await;
    assert_eq!(may(&bot).await, "rrr-");
    stage.share("/work", "bot", "write").await;
    assert_eq!(may(&bot).await, "www-");
    // A key has no more than was chosen for it.
    let limited = stage
        .key(&stage.dana, "write", Some(&["/work/legal"]))
        .await;
    assert_eq!(may(&limited).await, "--w-");
    let reads = stage.key(&stage.dana, "read", None).await;
    assert_eq!(may(&reads).await, "rrr-");

    let limit = json!({ "ref": "/work/legal", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    assert_eq!(may(&bot).await, "ww--");
    assert_eq!(may(&stage.dana.clone()).await, "www-");
    let limit = json!({ "ref": "/work/legal", "on": false });
    stage.ok(&stage.dana, "limit", limit).await;

    let only = json!({ "ref": "/work", "user": "bot", "level": "write", "only_here": true });
    stage.ok(&stage.dana, "share", only).await;
    assert_eq!(may(&bot).await, "ww--");
    let end = stage.now() + 1000;
    let until = json!({ "ref": "/work", "user": "bot", "level": "write", "until": end });
    stage.ok(&stage.dana, "share", until).await;
    assert_eq!(may(&bot).await, "www-");
    stage.wait(2000);
    assert_eq!(may(&bot).await, "----");
    assert_eq!(may(&sam).await, "---w");

    // What is said about something in a folder is not said about the folder.
    let about = said(&stage, &stage.dana, "/work").await;
    assert_eq!(about[0], ["Dana: about the folder"]);
    let mut all = about.iter().flatten();
    assert!(!all.any(|it| it.contains("deal") || it.contains("plan")));

    // Something from another node is not found here, and nothing tells where it
    // is.
    let other = say(&stage, &sam, "/avatars/sam/diary.txt", "secret").await;
    let id = text(&other["remarks"][0]["id"]);
    for (op, input) in [
        (
            "set_comment",
            json!({ "ref": "/work", "id": id, "text": null }),
        ),
        (
            "react",
            json!({ "ref": "/work", "id": id, "emoji": "👍", "on": true }),
        ),
        (
            "resolve",
            json!({ "ref": "/work", "thread": other["id"], "on": true }),
        ),
        (
            "comment",
            json!({ "ref": "/work", "thread": other["id"], "text": "hi" }),
        ),
        ("comments", json!({ "ref": format!("node:top#_talk/{id}") })),
    ] {
        let answer = stage.run(&stage.dana, op, input).await;
        assert!(
            matches!(answer, Err(Error::NotFound { .. })),
            "{op}: {answer:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_mentioned_hears_of_it_if_they_can_look() {
    let stage = office().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let ada = stage.person("Ada").await;
    stage.share("/work", "sam", "write").await;
    stage.share("/work", "ada", "read").await;
    let id = async |name: &str| {
        let found = stage
            .ok(&stage.dana, "avatars", json!({ "text": name }))
            .await;
        text(&found["items"][0]["id"])
    };
    let mention = format!(
        "[@Sam](node:{}) and [@Lee](node:{}), see node:nobody.",
        id("sam").await,
        id("lee").await,
    );
    let at = "/work/plan.txt";
    let first = say(&stage, &stage.dana, at, &mention).await;
    // Lee cannot open it. Whoever wrote it is told, and Lee is not.
    let outside = first["remarks"][0]["cannot_open"].as_array().unwrap();
    assert_eq!(outside.len(), 1);
    assert_eq!(outside[0]["name"], "Lee");
    assert_eq!(told(&stage, &lee).await, [""; 0]);
    assert_eq!(
        told(&stage, &sam).await,
        [format!("mentioned you: {mention}")]
    );
    assert_eq!(told(&stage, &stage.dana).await, [""; 0]);
    let notices = stage.ok(&sam, "notices", json!({})).await;
    let leads = text(&notices["items"][0]["ref"]);
    assert_eq!(
        leads,
        format!("{}#_talk/{}", text(&first["ref"]), text(&first["id"]))
    );

    // Ten answers are one notice, for everybody who said something.
    for n in 0..3 {
        let reply = json!({ "ref": at, "text": format!("answer {n}"), "thread": first["id"] });
        stage.wait(1);
        stage.ok(&sam, "comment", reply).await;
    }
    let heard = told(&stage, &stage.dana).await;
    assert_eq!(heard, ["wrote in a conversation you are in: answer 2"]);
    // Dana made the file, so a new conversation about it is news.
    say(&stage, &sam, at, "Another thing").await;
    assert_eq!(
        told(&stage, &stage.dana).await[0],
        "commented: Another thing"
    );

    // What was said is not in a notice any more once it is removed, or once the
    // file is closed.
    let remark =
        json!({ "ref": at, "id": first["remarks"][0]["id"], "text": "Hello [@Ada](node:x)" });
    let ada_id = id("ada").await;
    let with_ada = remark
        .to_string()
        .replace("node:x", &format!("node:{ada_id}"));
    let with_ada = serde_json::from_str(&with_ada).unwrap();
    stage.ok(&stage.dana, "set_comment", with_ada).await;
    assert!(told(&stage, &sam).await[0].starts_with("mentioned you: Hello"));
    assert_eq!(told(&stage, &ada).await.len(), 1, "a new mention is news");
    let take = json!({ "ref": "/work", "user": "sam" });
    stage.ok(&stage.dana, "unshare", take).await;
    assert_eq!(told(&stage, &sam).await, ["mentioned you: -"]);
    let shown = stage.ok(&sam, "notices", json!({})).await.to_string();
    assert!(
        !shown.contains("Hello") && !shown.contains("plan.txt"),
        "{shown}"
    );
    let remove = json!({ "ref": at, "id": first["remarks"][0]["id"], "text": null });
    stage.ok(&stage.dana, "set_comment", remove).await;
    assert_eq!(told(&stage, &ada).await, ["mentioned you: -"]);

    // Somebody who wants to hear nothing about a folder does not.
    let quiet = json!({ "ref": "/work", "tell": "nothing" });
    stage.ok(&ada, "silence", quiet).await;
    say(&stage, &stage.dana, at, &format!("node:{ada_id}")).await;
    assert_eq!(told(&stage, &ada).await.len(), 1);
}

/// What an AI writes as you is what you wrote, so nobody tells you about it.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_that_is_you_mentions_nobody() {
    let stage = office().await;
    let ai = stage.ai(&stage.dana, None).await;
    let mention = format!("Look, node:{}", stage.dana.user);
    let thread = say(&stage, &ai, "/work/plan.txt", &mention).await;
    let who = &thread["remarks"][0]["who"];
    assert_eq!(
        (&who["user"]["name"], &who["through"]),
        (&json!("Dana"), &Value::Null)
    );
    assert_eq!(told(&stage, &stage.dana).await.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comment_stays_with_its_words() {
    let stage = office().await;
    let at = "/work/plan.txt";
    let on = async |place: Value| {
        stage.wait(1);
        let new = json!({ "ref": at, "text": "hm", "place": place });
        stage.ok(&stage.dana, "comment", new).await
    };
    let six = on(json!({ "quote": "open at six" })).await;
    assert_eq!(
        six["passage"]["at"],
        json!({ "from": 16, "to": 27, "line": 3, "to_line": 3, "changed": false })
    );
    let coat = on(json!({ "line": 4 })).await;
    assert_eq!(coat["passage"]["quote"], "Bring a coat and a map.");
    // A point in a picture means nothing to the core.
    let point = on(json!({ "x": 0.5 })).await;
    assert_eq!(point["passage"], json!(null));
    assert_eq!(point["place"], json!({ "x": 0.5 }));
    let missing = json!({ "ref": at, "text": "hm", "place": { "quote": "a submarine" } });
    let missing = stage.run(&stage.dana, "comment", missing).await;
    assert!(matches!(missing, Err(Error::BadInput { ref field, .. }) if field == "place"));

    let passages = async || {
        let page = stage
            .ok(&stage.dana, "comments", json!({ "ref": at }))
            .await;
        let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
        let whole = text(&read["text"]).replace("\r\n", "\n");
        let all = page["items"].as_array().unwrap().iter();
        let words = |thread: &Value| {
            let at = &thread["passage"]["at"];
            assert_eq!(
                thread["passage"]["rev"].is_null(),
                thread["passage"].is_null()
            );
            let from = at["from"].as_u64()? as usize;
            let to = at["to"].as_u64()? as usize;
            let line = whole[..from].matches('\n').count() + 1;
            assert_eq!(at["line"], line);
            Some(format!(
                "{}{}",
                &whole[from..to],
                if at["changed"] == true { "*" } else { "" }
            ))
        };
        let words: Vec<_> = all.map(words).take(2).collect();
        words
            .into_iter()
            .map(|it| it.unwrap_or("gone".into()))
            .collect::<Vec<_>>()
    };
    let all = "Bring a coat and a map.";
    write(
        &stage,
        at,
        "Harbor plan\n\nHello!\nWe open at six.\nBring a coat and a map.\n",
    )
    .await;
    assert_eq!(passages().await, ["open at six", all]);
    write(
        &stage,
        at,
        "New harbor plan\r\nWe will open at seven.\r\nBring a coat and a big map.\r\n",
    )
    .await;
    assert_eq!(
        passages().await,
        ["open at seven*", "Bring a coat and a big map.*"]
    );
    write(&stage, at, "New harbor plan\nBring a coat and a big map.\n").await;
    assert_eq!(passages().await, ["gone", "Bring a coat and a big map.*"]);
    // Asked again, the answer is the one it remembers.
    assert_eq!(passages().await[0], "gone");

    // Whoever takes that back brings the words back.
    let history = stage.ok(&stage.dana, "history", json!({ "ref": at })).await;
    let last = history["items"][0]["change"].clone();
    stage.wait(1);
    stage
        .ok(&stage.dana, "undo", json!({ "changes": [last] }))
        .await;
    assert_eq!(passages().await[0], "open at seven*");
    // Somebody who still has the old text open says so.
    let first = stage
        .ok(&stage.dana, "comments", json!({ "ref": at }))
        .await;
    let old = first["items"][0]["rev"].clone();
    let late = json!({ "ref": at, "text": "late", "rev": old,
                       "place": { "from": 28, "to": 40 } });
    let late = stage.ok(&stage.dana, "comment", late).await;
    assert_eq!(late["passage"]["quote"], "\nBring a coa");
}

/// Something that a driver lists has no versions here. What was around the words
/// is enough.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_on_something_listed_keeps_its_line() {
    let stage = office().await;
    let list = stage.make("/work", "list", "list").await;
    let code = |more: &str| format!("fn main() {{\n    {more}let boat = 1;\n    sail(boat);\n}}\n");
    let add = json!({ "ref": list, "action": "add", "input": { "title": code("") } });
    let made = stage.ok(&stage.dana, "call", add).await;
    let id = text(&made["reply"]);
    let file = format!("{list}/{id}");
    let new = json!({ "ref": file, "text": "why?", "place": { "line": 3 } });
    let thread = stage.ok(&stage.dana, "comment", new).await;
    assert_eq!(thread["ref"], file.as_str());
    assert_eq!(thread["passage"]["quote"], "    sail(boat);");
    // About the record itself, which is something else.
    say(
        &stage,
        &stage.dana,
        &format!("{list}#thing/{id}"),
        "a thing",
    )
    .await;

    let edit = |title: String| {
        json!({ "ref": list, "base": 9, "changes": [
            { "patch": { "kind": "thing", "id": id, "fields": { "title": title } } }
        ] })
    };
    stage
        .ok(&stage.dana, "merge", edit(code("// One\n    // Two\n    ")))
        .await;
    let now = stage
        .ok(&stage.dana, "comments", json!({ "ref": file }))
        .await;
    let now = now["items"].as_array().unwrap();
    assert_eq!(now.len(), 1);
    assert_eq!(now[0]["passage"]["at"]["line"], 5);
    stage
        .ok(&stage.dana, "merge", edit("fn main() {\n}\n".into()))
        .await;
    let now = stage
        .ok(&stage.dana, "comments", json!({ "ref": file }))
        .await;
    assert_eq!(now["items"][0]["passage"]["at"], json!(null));
    // Everything in the node, whatever it is about.
    let all = stage
        .ok(&stage.dana, "comments", json!({ "ref": list }))
        .await;
    assert_eq!(all["items"].as_array().unwrap().len(), 2);

    for nothing in [format!("{list}/nothing"), format!("{list}#thing/nothing")] {
        let new = json!({ "ref": nothing, "text": "hello" });
        let answer = stage.run(&stage.dana, "comment", new).await;
        assert!(matches!(answer, Err(Error::NotFound { .. })), "{answer:?}");
    }
    // Nobody else could ever see an answer to this.
    let mark = json!({ "ref": list, "action": "read_to", "input": { "at": 3 } });
    stage.ok(&stage.dana, "call", mark).await;
    let own = json!({ "ref": format!("{list}#mark/here"), "text": "hello" });
    assert!(is_refused(&stage.run(&stage.dana, "comment", own).await));
}

#[tokio::test(flavor = "multi_thread")]
async fn taking_back_a_comment_leaves_what_others_said() {
    let stage = office().await;
    let (sam, ada) = (stage.person("Sam").await, stage.person("Ada").await);
    for name in ["sam", "ada"] {
        stage.share("/work", name, "write").await;
    }
    let at = "/work/plan.txt";
    let last = async || {
        let history = stage.ok(&stage.dana, "history", json!({ "ref": at })).await;
        history["items"][0]["change"].clone()
    };
    let undo = async |who: &Caller, change: &Value| {
        stage.wait(1);
        stage.ok(who, "undo", json!({ "changes": [change] })).await
    };
    let first = say(&stage, &sam, at, "One").await;
    let said_it = last().await;
    // Write is enough to change a file, and not to take away what Sam said.
    let refused = undo(&ada, &said_it).await;
    assert_eq!(refused["skipped"][0]["why"]["why"], "no_access");
    stage.wait(1);
    let reply = json!({ "ref": at, "text": "Two", "thread": first["id"] });
    stage.ok(&ada, "comment", reply).await;
    let answered = last().await;
    let kept = undo(&sam, &said_it).await;
    assert_eq!(kept["skipped"][0]["why"]["who"]["user"]["name"], "Ada");
    assert_eq!(said(&stage, &sam, at).await, [["Sam: One", "Ada: Two"]]);

    undo(&ada, &answered).await;
    assert_eq!(said(&stage, &sam, at).await, [["Sam: One"]]);
    undo(&sam, &said_it).await;
    assert!(said(&stage, &sam, at).await.is_empty());
    // An Admin decides about everything, and undoing an undo puts it back.
    undo(&stage.dana, &last().await).await;
    assert_eq!(said(&stage, &sam, at).await, [["Sam: One"]]);
    let gone = json!({ "ref": at, "id": first["remarks"][0]["id"], "text": null });
    stage.ok(&sam, "set_comment", gone).await;
    undo(&sam, &last().await).await;
    assert_eq!(said(&stage, &sam, at).await, [["Sam: One"]]);
}

/// Comments are saved next to what a driver keeps, and it must never see or
/// change them. Neither may anybody by another way than these operations.
#[tokio::test(flavor = "multi_thread")]
async fn there_is_no_other_way_to_a_comment() {
    let stage = office().await;
    let list = stage.make("/work", "list", "list").await;
    let first = say(&stage, &stage.dana, &list, "One").await;
    let remark = text(&first["remarks"][0]["id"]);
    let record = format!("{list}#_remark/{remark}");
    let fake = json!({ "kind": "_remark", "id": remark, "fields": { "text": "Never said" } });
    for (op, input) in [
        (
            "query",
            json!({ "ref": list, "query": { "kind": "_remark" } }),
        ),
        (
            "tally",
            json!({ "ref": list, "query": { "kind": "_remark" } }),
        ),
        ("get_record", json!({ "ref": record })),
        ("read", json!({ "ref": record })),
        ("write", json!({ "ref": record, "text": "Never said" })),
        (
            "comment",
            json!({ "ref": record, "text": "about a remark" }),
        ),
        (
            "merge",
            json!({ "ref": list, "base": 0, "changes": [{ "patch": fake }] }),
        ),
    ] {
        let answer = stage.run(&stage.dana, op, input).await;
        assert!(answer.is_err(), "{op}: {answer:?}");
    }
    assert_eq!(said(&stage, &stage.dana, &list).await, [["Dana: One"]]);
    // The driver of the list removes everything it can find.
    let clear = json!({ "ref": list, "action": "clear" });
    stage.ok(&stage.dana, "call", clear).await;
    assert_eq!(said(&stage, &stage.dana, &list).await, [["Dana: One"]]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comment_that_is_sent_twice_is_there_once() {
    let stage = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let new = json!({ "ref": "/work/plan.txt", "text": "Once" });
    let request = || Request {
        op: Op::parse("comment", new.clone()).unwrap(),
        id: Some("r1".into()),
    };
    let one = stage.tree.run(&sam, request()).await.unwrap();
    let two = stage.tree.run(&sam, request()).await.unwrap();
    assert_eq!(one, two);
    // Many at the same moment, and none is lost.
    stage.wait(1);
    let all = (0..12).map(|n| {
        let reply = json!({ "ref": "/work/plan.txt", "text": format!("{n}") });
        stage.run(&sam, "comment", reply)
    });
    for answer in futures(all).await {
        answer.unwrap();
    }
    assert_eq!(said(&stage, &sam, "/work/plan.txt").await.len(), 13);

    // They are there after a start, and somebody who left is still named.
    let stage = stage.again();
    let off = json!({ "user": "sam", "on": false });
    stage.ok(&stage.dana, "turn_avatar", off).await;
    let all = said(&stage, &stage.dana, "/work/plan.txt").await;
    assert_eq!(all[0], ["Sam: Once"]);
    assert!(stage.tree.account("sam").await.is_ok());
}

/// Waits for several things at once.
async fn futures<T>(all: impl Iterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut all: Vec<_> = all.map(|one| (Box::pin(one), None)).collect();
    std::future::poll_fn(|cx| {
        let mut waiting = false;
        for (one, done) in all.iter_mut().filter(|(_, done)| done.is_none()) {
            match one.as_mut().poll(cx) {
                std::task::Poll::Ready(it) => *done = Some(it),
                std::task::Poll::Pending => waiting = true,
            }
        }
        match waiting {
            true => std::task::Poll::Pending,
            false => std::task::Poll::Ready(()),
        }
    })
    .await;
    all.into_iter().filter_map(|(_, done)| done).collect()
}

/// A long list comes in pages, and what is done does not count.
#[tokio::test(flavor = "multi_thread")]
async fn conversations_come_in_pages() {
    let stage = office().await;
    let at = "/work";
    for n in 0..7 {
        let thread = say(&stage, &stage.dana, at, &format!("{n}")).await;
        if n % 3 == 0 {
            let done = json!({ "ref": at, "thread": thread["id"], "on": true });
            stage.ok(&stage.dana, "resolve", done).await;
        }
    }
    let (mut after, mut all) = (json!(null), Vec::new());
    loop {
        let ask = json!({ "ref": at, "limit": 2, "after": after });
        let page = stage.ok(&stage.dana, "comments", ask).await;
        for thread in page["items"].as_array().unwrap() {
            all.push(text(&thread["remarks"][0]["text"]));
        }
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
    }
    assert_eq!(all, ["1", "2", "4", "5"]);
}
