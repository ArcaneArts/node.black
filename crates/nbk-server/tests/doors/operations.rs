use crate::client::Server;
use nbk_core::{Body, Does, OPERATIONS};
use serde_json::json;

#[tokio::test]
async fn every_operation_is_there() {
    let server = Server::start().await;
    let sam = server.program("sam");
    for op in OPERATIONS {
        let path = format!("/v1/{}", op.id);
        let got = if op.body == Body::BytesIn {
            // The body would be the contents.
            sam.send("POST", &format!("{path}?nonsense=1"), "").await
        } else {
            sam.post(&path, json!({"nonsense": 1})).await
        };
        // The input is wrong, so the operation was found and looked at it.
        // Watching needs a connection that stays open.
        let want = if op.body == Body::Events {
            "unsupported"
        } else {
            "bad_input"
        };
        assert_eq!(got.error(), want, "{}: {got:?}", op.id);
        if op.does == Does::Changes {
            let got = sam.get(&format!("/v1/{}", op.id)).await;
            assert_eq!(got.status, 405, "{}", op.id);
            assert_eq!(got.header("allow"), "POST");
        }
    }
    assert_eq!(sam.post("/v1/fly", json!({})).await.error(), "not_found");
    assert_eq!(sam.get("/v1/").await.error(), "not_found");
}

#[tokio::test]
async fn make_list_read_and_write_a_file() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let made = sam
        .send("POST", "/v1/create?in=/projects&name=plan.md", "# Plan")
        .await
        .ok();
    let at = made.json()["entry"]["ref"].as_str().unwrap().to_owned();
    let list = sam.get("/v1/list?ref=/projects&limit=10").await.ok().json();
    let names: Vec<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["name"])
        .collect();
    assert!(names.contains(&&json!("plan.md")), "{names:?}");

    let read = format!("/v1/read?ref={at}");
    let got = sam.get(&read).await.ok();
    assert_eq!(
        (&got.body[..], got.header("nbk-rev")),
        (&b"# Plan"[..], "1")
    );
    let wrote = sam
        .send("POST", &format!("/v1/write?ref={at}&base=1"), "# Better")
        .await
        .ok();
    assert_eq!(wrote.json()["rev"], 2);
    let stale = sam
        .send("POST", &format!("/v1/write?ref={at}&base=1"), "# Late")
        .await;
    assert_eq!(
        (stale.status.as_u16(), stale.error()),
        (409, "conflict".into())
    );
    assert_eq!(stale.json()["current"], 2);
    assert_eq!(&sam.get(&read).await.body[..], b"# Better");
    assert_eq!(&sam.get(&format!("{read}&rev=1")).await.body[..], b"# Plan");

    // The same without anything in the address.
    sam.post("/v1/write", json!({"ref": at, "text": "short"}))
        .await
        .ok();
    let answer = sam.post("/v1/read", json!({"ref": at})).await.ok().json();
    assert_eq!(
        (&answer["text"], &answer["rev"]),
        (&json!("short"), &json!(3))
    );
    // Nothing is something, for a file that is there.
    sam.send("POST", &format!("/v1/write?ref={at}"), "")
        .await
        .ok();
    assert_eq!(sam.get(&read).await.ok().body.len(), 0);
    // And a folder comes without contents.
    sam.send("POST", "/v1/create?in=/&name=new&kind=folder", "")
        .await
        .ok();
}

#[tokio::test]
async fn the_same_request_twice_is_done_once() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let make = json!({"in": "/projects", "name": "once.md", "text": "a", "request": "r1"});
    let first = sam.post("/v1/create", make.clone()).await.ok().json();
    let again = sam.post("/v1/create", make).await.ok().json();
    assert_eq!(first, again);
    let path = "/v1/create?in=/projects&name=twice.md&request=r2";
    sam.send("POST", path, "a").await.ok();
    sam.send("POST", path, "a").await.ok();
    assert_eq!(
        (server.core.count("once.md"), server.core.count("twice.md")),
        (1, 1)
    );
}

#[tokio::test]
async fn everybody_gets_what_the_core_says_they_may() {
    let server = Server::start().await;
    let claude = server.program("claude");
    claude.get("/v1/read?ref=/projects/README.md").await.ok();
    for (path, body) in [
        ("/v1/write?ref=/projects/README.md", "mine"),
        ("/v1/create?in=/projects&name=x.md", "mine"),
    ] {
        let got = claude.send("POST", path, body).await;
        assert_eq!(
            (got.status.as_u16(), got.error()),
            (403, "no_access".into())
        );
        assert_eq!(got.json()["needs"], "write");
    }
    // Next door, whether or not there is something.
    for path in [
        "/legal",
        "/legal/contract.md",
        "/legal/nothing.md",
        "node:contract",
    ] {
        for op in ["get", "list", "read"] {
            let got = claude.get(&format!("/v1/{op}?ref={path}")).await;
            assert_eq!(got.error(), "no_access", "{op} {path}");
            assert!(!String::from_utf8_lossy(&got.body).contains("secret"));
        }
    }
}

#[tokio::test]
async fn acting_as_someone_else_is_up_to_the_core() {
    let server = Server::start().await;
    let (sam, dana) = (server.program("sam"), server.program("dana"));
    let me = sam.get("/v1/me?act_as=dana").await.ok().json();
    assert_eq!(
        (&me["user"]["handle"], &me["really"]["name"]),
        (&json!("dana"), &json!("Sam"))
    );
    let me = sam
        .post("/v1/me", json!({"act_as": "dana"}))
        .await
        .ok()
        .json();
    assert_eq!(me["user"]["handle"], "dana");
    assert_eq!(dana.get("/v1/me?act_as=sam").await.error(), "no_access");
}

#[tokio::test]
async fn wrong_input_says_what_is_wrong() {
    let server = Server::start().await;
    let sam = server.program("sam");
    for (path, body, field) in [
        ("/v1/list", r#"{"ref": "/", "limt": 5}"#, "limt"),
        ("/v1/list", "{}", "ref"),
        ("/v1/list", "[1]", "body"),
        ("/v1/list", "{", "body"),
        (
            "/v1/share",
            r#"{"ref": "/", "user": "dana", "level": "owner"}"#,
            "level",
        ),
        // An address ends up in logs, and this one could hold a password.
        ("/v1/share?ref=/&user=dana&level=read", "", "address"),
    ] {
        let got = sam.send("POST", path, body).await;
        assert_eq!(got.error(), "bad_input", "{path} {body}");
        assert_eq!(got.json()["field"], field, "{path} {body}: {got:?}");
    }
}

#[tokio::test]
async fn answers_are_not_kept_and_get_smaller() {
    let server = Server::start().await;
    let sam = server.program("sam").with("accept-encoding", "gzip");
    for n in 0..40 {
        server.core.file("projects", &format!("{n}.md"), b"x");
    }
    let got = sam.get("/v1/list?ref=/projects").await.ok();
    assert_eq!(got.header("content-encoding"), "gzip");
    assert_eq!(got.header("cache-control"), "no-store");
    let got = sam.get("/v1/get?ref=/projects").await.ok();
    assert_eq!(
        got.header("content-encoding"),
        "",
        "too small to be worth it"
    );
}

/// Each call can say where the device is. The core decides what that is worth, so
/// the door passes on whatever could be one.
#[tokio::test]
async fn a_call_says_the_time_zone_of_its_device() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let zone = async |client: &crate::client::Client<'_>| {
        client.post("/v1/me", json!({})).await.ok().json()["zone"].clone()
    };
    assert_eq!(zone(&sam).await, "UTC");
    let far = sam.with("nbk-zone", "Pacific/Kiritimati");
    assert_eq!(zone(&far).await, "Pacific/Kiritimati");
    let odd = sam.with("nbk-zone", "Mars/Base");
    assert_eq!(
        zone(&odd).await,
        "Mars/Base",
        "the stand-in shows what it heard"
    );
    for useless in ["", "  ", &"x".repeat(500)] {
        assert_eq!(zone(&sam.with("nbk-zone", useless)).await, "UTC");
    }
}
