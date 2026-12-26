//! Numbers, dates, names and trees at their limits. Somebody who may use the
//! tree must not be able to break it for others.

use crate::ground::Ground;
use nbk_core::{Error, OPERATIONS, Op};
use nbk_driver::{Value, json};

/// Sends extreme values in every field of every operation. Whatever comes back is
/// an answer or an error for whoever asked, and never "something is broken".
#[tokio::test(flavor = "multi_thread")]
async fn no_value_breaks_an_operation() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    let file = ground.text("/work", "plan.txt", "some text").await;
    let board = ground.make("/work", "board", "board").await;
    let add = json!({ "ref": board, "action": "add", "input": { "title": "a" } });
    let id = ground.ok(&ground.dana, "call", add).await["reply"].clone();
    let note = format!("{board}#note/{}", id.as_str().unwrap());
    ground.share("/work", "sam", "admin").await;

    let long = "ä".repeat(70_000);
    let odd = [
        json!(0),
        json!(-1),
        json!(1),
        json!(i64::MAX),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(u32::MAX),
        json!(1.5),
        json!(1e308),
        json!(true),
        json!(null),
        json!([]),
        json!({}),
        json!(""),
        json!("0/"),
        json!("/"),
        json!("//"),
        json!(format!("{}/{}", i64::MAX, i64::MIN)),
        json!("9999999999999999999999"),
        json!("node:"),
        json!("node:users"),
        json!("node:top#x/y"),
        json!(format!("{board}#note/%00")),
        json!(format!("{board}/..%2f..")),
        json!("\u{0}"),
        json!("a\u{0}b"),
        json!("' OR 1=1 --"),
        json!("%\"$.\\"),
        json!(long),
        json!([board, file]),
        json!({ "kind": "note", "limit": u64::MAX }),
        json!({ "kind": "note", "sort": [{ "field": "title" }],
            "after": { "values": [], "id": "" } }),
        json!({ "kind": "note", "only": [{ "field": "title", "is": "has", "value": {} }] }),
        json!({ "kind": "note", "only": [{ "field": "title", "is": "one_of", "value": 5 }] }),
        json!([{ "put": { "kind": "note", "id": "", "fields": {} } }]),
        json!([{ "put": { "kind": "note", "id": "\u{0}", "fields": { "title": "\u{0}" } } }]),
        json!([{ "contents": { "id": "x", "bytes": 1 } }]),
        json!([{ "remove": { "kind": "", "id": "" } }]),
    ];
    let base = |op: &str| match op {
        "get_record" => json!({ "ref": note }),
        "query" | "tally" => json!({ "ref": board, "query": { "kind": "note" } }),
        "call" => json!({ "ref": board, "action": "add", "input": { "title": "x" } }),
        "merge" => json!({ "ref": board, "base": 0, "changes": [] }),
        "create" => json!({ "in": "/work", "name": "new", "text": "x", "rename": true }),
        "link" => json!({ "in": "/work", "to": file, "rename": true }),
        "move" => json!({ "ref": file, "name": "plan.txt" }),
        "set_settings" => json!({ "ref": board, "own": {} }),
        "set_quota" => json!({ "ref": "/work", "bytes": 1_000_000_000 }),
        "set_secret" => json!({ "ref": board, "name": "x", "secret": "x" }),
        "write" => json!({ "ref": file, "text": "x" }),
        "share" => json!({ "ref": board, "user": "sam", "level": "read" }),
        "unshare" | "refuse_access" => json!({ "ref": board, "user": "sam" }),
        "limit" => json!({ "ref": board, "on": false }),
        "add_avatar" => json!({ "name": "Kim", "handle": null }),
        "invite" => json!({ "user": "sam", "days": 1 }),
        "connect" => json!({ "name": "x", "kind": "key", "level": "read" }),
        "set_connection" => json!({ "id": "x" }),
        "undo_since" => json!({ "since": i64::MAX, "preview": true }),
        "undo" => json!({ "preview": true }),
        "comment" | "set_comment" => json!({ "ref": board, "text": "x", "id": "x" }),
        "resolve" => json!({ "ref": board, "thread": "x", "on": true }),
        "arrive" | "leave" => json!({ "ref": board, "screen": "1" }),
        "signal" => json!({ "ref": board, "message": "typing" }),
        "join_call" => json!({ "ref": board, "screen": "1" }),
        "signal_call" => json!({ "ref": board, "screen": "1", "to": "1" }),
        "search" => json!({ "text": "x" }),
        "read_notice" => json!({ "id": "1" }),
        _ => json!({ "ref": board }),
    };
    let mut broken = Vec::new();
    for op in OPERATIONS {
        // These would take away what the rest needs.
        if [
            "watch",
            "trash",
            "delete",
            "restore",
            "remove_avatar",
            "turn_avatar",
        ]
        .contains(&op.id)
        {
            continue;
        }
        let schema = op.input_schema();
        let fields = schema["properties"].as_object().cloned();
        let fields = fields.unwrap_or_default();
        let mut start = base(op.id);
        let known = start.as_object_mut().unwrap();
        known.retain(|field, _| fields.contains_key(field));
        for field in fields.keys() {
            for value in &odd {
                let mut input = start.clone();
                input[field] = value.clone();
                // What does not even have the right shape never gets that far.
                let Ok(op) = Op::parse(op.id, input.clone()) else {
                    continue;
                };
                let id = op.about().id;
                for who in [&ground.dana, &sam] {
                    let answer = ground.run(who, id, input.clone()).await;
                    if let Err(Error::Broken { why }) = answer {
                        let sent: String = input.to_string().chars().take(160).collect();
                        broken.push(format!("{id} {sent}: {why}"));
                        break;
                    }
                }
            }
        }
    }
    broken.dedup();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    // And everything is as usual.
    let still = ground.ok(&sam, "list", json!({ "ref": "/work" })).await;
    assert!(still["items"].as_array().unwrap().len() >= 2);
}

/// Sam makes folders in folders in their own folder, thousands of them. That may
/// be refused at some point. It must not take the server down with it, for
/// everybody.
#[tokio::test(flavor = "multi_thread")]
async fn a_very_deep_folder_does_not_end_the_program() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let depth = std::env::var("ATTACK_DEPTH").map_or(300, |text| text.parse().unwrap());
    let mut at = "/avatars/sam".to_owned();
    for n in 0..depth {
        let new = json!({ "in": at, "name": "a", "kind": "folder" });
        match ground.run(&sam, "create", new).await {
            Ok(made) => at = made["entry"]["ref"].as_str().unwrap().to_owned(),
            Err(Error::Refused { .. }) => break,
            Err(e) => panic!("at {n}: {e}"),
        }
    }
    // Forgets everything that was kept, so the whole way is worked out again.
    ground.share("/", "sam", "read").await;
    ground.ok(&sam, "get", json!({ "ref": at })).await;
    let path = format!("/avatars/sam{}", "/a".repeat(depth));
    let _: nbk_core::Result<Value> = ground.run(&sam, "get", json!({ "ref": path })).await;
}

/// Two folders cannot have names that a Mac takes for one. The names here were
/// tried on a Mac's own disk.
#[tokio::test(flavor = "multi_thread")]
async fn names_that_are_one_file_on_a_mac_are_one_name() {
    let ground = Ground::new().await;
    let mut both = Vec::new();
    for (one, two) in [
        ("stra\u{df}e", "STRASSE"),
        ("\u{17f}un", "sun"),
        ("\u{fb01}le", "file"),
        ("\u{3b1}\u{345}", "\u{3b1}\u{3b9}"),
        ("\u{1e9e}", "\u{df}"),
        ("\u{130}", "i\u{307}"),
        ("\u{390}", "\u{1fd3}"),
        ("\u{3c2}", "\u{3a3}"),
        ("\u{2126}", "\u{3c9}"),
        ("e\u{301}", "\u{c9}"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(one), "1").unwrap();
        let same_here = folder.path().join(two).exists();
        let new = |name: &str| json!({ "in": "/", "name": name, "text": "x" });
        ground.ok(&ground.dana, "create", new(one)).await;
        let second = ground.run(&ground.dana, "create", new(two)).await;
        if cfg!(target_os = "macos") && same_here && second.is_ok() {
            both.push(format!("{one:?} and {two:?}"));
        }
        for name in [one, two] {
            let away = json!({ "ref": format!("/{name}") });
            let _ = ground.run(&ground.dana, "trash", away).await;
        }
    }
    assert!(
        both.is_empty(),
        "one file on this disk: {}",
        both.join(", ")
    );
}
