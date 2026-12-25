//! Attempts to get in, or further, through the server. By somebody who did not
//! write it.

#[path = "../doors/client.rs"]
#[allow(dead_code, reason = "the server's own tests use the rest")]
mod client;
#[path = "../doors/stand_in.rs"]
#[allow(dead_code, reason = "the server's own tests use the rest")]
mod stand_in;

use client::{Client, Server, begin_to_come_in, go_on_to_come_in};
use serde_json::json;

/// An invitation works once. If two people use it at the same moment, one of
/// them is told that it does not work. That one must not be left with an app that
/// opens the account of the other.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_too_late_for_an_invitation_has_no_way_in() {
    let mut wrong = Vec::new();
    for round in 0..5 {
        let server = Server::start().await;
        let (one, two) = (server.browser(), server.browser());
        // Both have it open before one of them is through.
        let code = "invite-sam";
        let (first, second) = (
            begin_to_come_in(&one, code).await,
            begin_to_come_in(&two, code).await,
        );
        let ((one, a), (two, b)) = tokio::join!(
            go_on_to_come_in(&one, code, None, &first),
            go_on_to_come_in(&two, code, None, &second)
        );
        let (one, two) = (one.status, two.status);
        assert!(one.is_success() != two.is_success(), "{one} {two}");
        let came = usize::from(two.is_success());
        for (n, mut keeps) in [a, b].into_iter().enumerate() {
            let sign_in = json!({ "user": "sam", "digits": keeps.digits().await });
            let got = server.browser().post("/auth/authenticator", sign_in).await;
            if got.status.is_success() != (n == came) {
                let who = if n == came { "came in" } else { "was refused" };
                let status = got.status;
                wrong.push(format!("round {round}: {status} for the one who {who}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Dana's upload goes on after a break, also when it is one as somebody else.
#[tokio::test]
async fn an_upload_as_somebody_else_can_go_on() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let begin = "/v1/create?in=/projects&name=a.txt&act_as=dana";
    let begun = sam.with("upload-complete", "?0");
    let begun = begun.send("POST", begin, "").await.ok();
    let at = begun.header("location").to_owned();
    let last = sam
        .with("upload-complete", "?1")
        .with("upload-offset", "0")
        .with("content-type", "application/partial-upload");
    let got = last.send("PATCH", &at, "all of it").await;
    assert!(got.status.is_success(), "{got:?}");
}

/// Somebody has Sam's codes on paper and signs in with one after the other. Sam
/// makes new ones and signs out everybody else. After that, nothing they got still
/// works.
#[tokio::test(flavor = "multi_thread")]
async fn new_codes_end_what_the_old_ones_opened() {
    let mut left = Vec::new();
    for round in 0..4 {
        let server = Server::start().await;
        let (sam, keeps) = Client::sam(&server).await;
        let came_in = tokio::sync::Notify::new();
        let thief = async |codes: &[String]| {
            let mut keys = Vec::new();
            for code in codes {
                let sign_in = json!({ "code": code, "app": "x" });
                let got = server.stranger().post("/auth/code", sign_in).await;
                if !got.status.is_success() {
                    return keys;
                }
                keys.push(got.json()["key"].as_str().unwrap().to_owned());
                came_in.notify_one();
            }
            keys
        };
        let change = async {
            came_in.notified().await;
            sam.post("/auth/new_codes", json!({})).await.ok();
            sam.post("/auth/sign_out_others", json!({})).await.ok();
        };
        let (one, two) = keeps.codes.split_at(5);
        let (one, two, ()) = tokio::join!(thief(one), thief(two), change);
        let keys = [one, two].concat();
        assert!(!keys.is_empty(), "nobody signed in at all");
        for key in &keys {
            let app = server.stranger();
            let app = app.with("authorization", &format!("Bearer {key}"));
            if app.get("/v1/me").await.status.is_success() {
                left.push(format!("round {round}: one of {}", keys.len()));
            }
        }
    }
    assert!(left.is_empty(), "still signed in: {}", left.join(", "));
}
