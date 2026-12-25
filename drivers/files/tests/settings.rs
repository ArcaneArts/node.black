//! Changing one value in a file with settings, through the driver.

use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_files::Files;
use std::sync::Arc;

async fn file(bytes: &[u8]) -> Rig {
    let rig = Rig::create(Arc::new(Files::default()), "file", Value::Null).await;
    let rig = rig.unwrap();
    let cx = rig.cx("sam", Level::Write);
    let blob = cx.put_blob("", bytes.to_vec()).await.unwrap();
    let wrote = Outcome::default().change(Change::Contents(blob));
    rig.save_for_test(&cx, wrote).await.unwrap();
    rig
}

/// What the file is after it, and what the driver answered.
async fn after(before: &[u8], input: Value) -> Result<(Vec<u8>, Outcome)> {
    let rig = file(before).await;
    let cx = rig.cx("sam", Level::Write);
    let call = Call {
        action: "set_value".into(),
        input: input.as_object().unwrap().clone(),
        ..Call::default()
    };
    let outcome = Files::default().act(&cx, &call).await?;
    rig.save_for_test(&cx, outcome.clone()).await?;
    let now = rig.cx("sam", Level::Read).contents().await?;
    Ok((now.unwrap_or_default(), outcome))
}

#[tokio::test]
async fn one_value_changes_and_nothing_else() {
    let before = b"\xef\xbb\xbf# note\r\nserver:\r\n  port: 8080  # why\r\n  tags: [a, 'b']\n  text: |\r\n    one\r\n    two";
    let change = |from: &str, to: &str| {
        let text = String::from_utf8(before.to_vec()).unwrap();
        assert!(text.contains(from));
        text.replace(from, to).into_bytes()
    };
    for (input, wanted, at, line) in [
        (
            json!({ "at": "/server/port", "value": 9090 }),
            change("8080", "9090"),
            "/server/port",
            3,
        ),
        (
            json!({ "at": "/server/port", "written": "0x1F90" }),
            change("8080", "0x1F90"),
            "/server/port",
            3,
        ),
        (
            json!({ "at": "/server/port", "value": "8080" }),
            change("8080", "'8080'"),
            "/server/port",
            3,
        ),
        (
            json!({ "at": "/server/port", "value": true }),
            change("8080", "true"),
            "/server/port",
            3,
        ),
        (
            json!({ "at": "/server/tags/1", "value": "no" }),
            change("'b'", "'no'"),
            "/server/tags/1",
            4,
        ),
        (
            json!({ "at": "/server/tags", "value": "c", "does": "add" }),
            change("'b'", "'b', 'c'"),
            "/server/tags/2",
            4,
        ),
        (
            json!({ "at": "/server/tags/0", "does": "take" }),
            change("a, ", ""),
            "/server/tags",
            4,
        ),
        (
            json!({ "at": "/server/text", "value": "one\nand\ntwo\n" }),
            change("two", "and\r\n    two"),
            "/server/text",
            5,
        ),
    ] {
        let mut input = input;
        input["as"] = "yaml".into();
        let (now, outcome) = after(before, input.clone()).await.unwrap();
        assert_eq!(String::from_utf8(now), String::from_utf8(wanted), "{input}");
        assert_eq!(outcome.reply, json!({ "at": at, "line": line }), "{input}");
        // The place is said, and the value is not.
        let said = serde_json::to_string(&outcome.activity).unwrap();
        assert!(said.contains(at) && outcome.activity.len() == 1, "{said}");
        for value in ["9090", "0x1F90", "\"no\"", "\"c\"", "and"] {
            assert!(!said.contains(value), "{said}");
        }
    }
}

#[tokio::test]
async fn encodings_stay() {
    let wide = |text: &str| -> Vec<u8> {
        [0xfeff]
            .into_iter()
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    let input = |value: &str| json!({ "at": "/main/name", "value": value, "as": "ini" });
    let (now, _) = after(&wide("[main]\r\nname=é\r\n"), input("ü😀"))
        .await
        .unwrap();
    assert_eq!(now, wide("[main]\r\nname=ü😀\r\n"));
    let old = b"; caf\xe9\n[main]\nname=x\n";
    let (now, _) = after(old, input("ü")).await.unwrap();
    assert_eq!(now, b"; caf\xe9\n[main]\nname=\xfc\n");
    // Another encoding would change the first line as well.
    let refused = after(old, input("Ж")).await.unwrap_err();
    assert!(refused.to_string().contains("no such letter"), "{refused}");
}

#[tokio::test]
async fn what_cannot_be_done_says_why() {
    let yaml = b"a: *x\nb: {c: 1}\nsecret: hunter2\n";
    let json = b"{\"a\": [1, {}], \"secret\": \"hunter2\"}";
    for (before, format, input, field, words) in [
        (
            &yaml[..],
            "yaml",
            json!({ "at": "/b", "value": 1 }),
            "ref",
            "line 1 cannot be read",
        ),
        (
            json,
            "json",
            json!({ "at": "/a", "value": 1 }),
            "at",
            "has values in it",
        ),
        (
            json,
            "json",
            json!({ "at": "/a", "value": 1, "does": "add" }),
            "at",
            "single values",
        ),
        (
            json,
            "json",
            json!({ "at": "/nope", "value": 1 }),
            "at",
            "It has a, secret.",
        ),
        (
            json,
            "json",
            json!({ "at": "/a/0" }),
            "value",
            "say what it should be",
        ),
        (
            json,
            "json",
            json!({ "at": "/a/0", "value": [1] }),
            "value",
            "one text, number",
        ),
        (
            json,
            "json",
            json!({ "at": "/a/0", "written": "01" }),
            "value",
            "has to be a number",
        ),
        (
            json,
            "toml",
            json!({ "at": "/a/0", "value": 1 }),
            "ref",
            "line 1 cannot be read",
        ),
    ] {
        let mut input = input;
        input["as"] = format.into();
        let Err(Error::BadInput { field: found, why }) = after(before, input.clone()).await else {
            panic!("{input}");
        };
        assert!(
            found == field && why.contains(words),
            "{input}: {found}: {why}"
        );
        assert!(!why.contains("hunter2"), "{why}");
    }
    let unsure = after(json, json!({ "at": "/a/0", "value": 1 }))
        .await
        .unwrap_err();
    assert!(
        unsure.to_string().contains("its name does not say"),
        "{unsure}"
    );
}
