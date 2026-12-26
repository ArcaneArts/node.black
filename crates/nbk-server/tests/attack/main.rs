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

/// Somebody without an account lets programs ask, as fast as they can. What somebody
/// elsewhere was sent to say yes to is still there.
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_pushes_out_no_program_of_others() {
    let server = Server::start().await;
    let (mut sam, _) = Client::sam(&server).await;
    sam.set("x-forwarded-for", "203.0.113.7");
    let ask = |name: &str| {
        let challenge = "a".repeat(43);
        format!("/auth/app?app={name}&back=nbk%3A%2F%2Fsigned-in&challenge={challenge}")
    };
    let sent = sam.get(&ask("Mail")).await;
    let request = sent.header("location").strip_prefix("/connect?request=");
    let request = json!({ "id": request.unwrap() });

    let eve = server.stranger().with("x-forwarded-for", "198.51.100.9");
    let again = ask("Eve");
    for _ in 0..260 {
        let one = || eve.get(&again);
        let all = tokio::join!(one(), one(), one(), one());
        assert_eq!(all.0.status.as_u16(), 303);
    }
    let got = sam.post("/auth/connect_request", request).await;
    assert!(got.status.is_success(), "{got:?}");
}

/// Sam signs out everybody else, while whoever sits at Sam's other computer lets an app
/// in there.
#[tokio::test(flavor = "multi_thread")]
async fn no_app_comes_in_past_signing_everybody_out() {
    let mut left = Vec::new();
    for round in 0..40_u64 {
        let server = Server::start().await;
        let (sam, mut keeps) = Client::sam(&server).await;
        let mut other = server.browser();
        let code = json!({ "code": keeps.code() });
        let got = other.post("/auth/code", code).await.ok();
        other.take_cookies(&got);
        let verifier = "v".repeat(50);
        let challenge = {
            use base64::Engine;
            use sha2::{Digest, Sha256};
            let hash = Sha256::digest(&verifier);
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash)
        };
        let mut ids = Vec::new();
        for _ in 0..4 {
            let at = format!("/auth/app?app=X&back=nbk%3A%2F%2Fsigned-in&challenge={challenge}");
            let sent = other.get(&at).await;
            let at = sent.header("location").to_owned();
            ids.push(at.strip_prefix("/connect?request=").unwrap().to_owned());
        }
        let yes = async {
            let one = |id: &str| {
                let yes = json!({ "id": id, "yes": true });
                let (other, server, verifier) = (&other, &server, &verifier);
                async move {
                    let got = other.post("/auth/connect_answer", yes).await;
                    if !got.status.is_success() {
                        return None;
                    }
                    let go = url::Url::parse(got.json()["go"].as_str().unwrap()).unwrap();
                    let code = go.query_pairs().find(|(name, _)| name == "code");
                    let code = code.unwrap().1.into_owned();
                    let key = json!({ "code": code, "verifier": verifier });
                    let got = server.stranger().post("/auth/app_key", key).await;
                    let key = got.status.is_success().then(|| got.json()["key"].clone())?;
                    Some(key.as_str().unwrap().to_owned())
                }
            };
            let all = tokio::join!(one(&ids[0]), one(&ids[1]), one(&ids[2]), one(&ids[3]));
            [all.0, all.1, all.2, all.3]
        };
        let out = async {
            // All the moments in the first milliseconds, one after the other.
            let wait = std::time::Duration::from_micros(round * 25);
            let until = std::time::Instant::now() + wait;
            while std::time::Instant::now() < until {
                tokio::task::yield_now().await;
            }
            sam.post("/auth/sign_out_others", json!({})).await.ok();
        };
        let (keys, ()) = tokio::join!(yes, out);
        for key in keys.into_iter().flatten() {
            let app = server.stranger();
            let app = app.with("authorization", &format!("Bearer {key}"));
            if app.get("/v1/me").await.status.is_success() {
                left.push(round);
            }
        }
    }
    assert!(left.is_empty(), "apps are still in, in rounds {left:?}");
}
