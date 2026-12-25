//! Attempts to get in, or further, through the server. By somebody who did not
//! write it.

#[path = "../doors/client.rs"]
#[allow(dead_code, reason = "the server's own tests use the rest")]
mod client;
#[path = "../doors/stand_in.rs"]
#[allow(dead_code, reason = "the server's own tests use the rest")]
mod stand_in;

use client::Server;
use serde_json::json;

/// An invitation works once. If two people use it at the same moment, one of
/// them is told that it does not work. That one must not be left with a password
/// that opens the account of the other.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_too_late_for_an_invitation_has_no_way_in() {
    let mut wrong = Vec::new();
    for round in 0..5 {
        let server = Server::start().await;
        let use_it = async |password: &str| {
            let accept = json!({ "code": "invite-sam", "password": password });
            server.browser().post("/auth/accept", accept).await.status
        };
        let passwords = ["the words of Sam", "the words of Eve"];
        let (one, two) = tokio::join!(use_it(passwords[0]), use_it(passwords[1]));
        assert!(one.is_success() != two.is_success(), "{one} {two}");
        let came = usize::from(two.is_success());
        for (n, password) in passwords.iter().enumerate() {
            let sign_in = json!({ "user": "sam", "password": password });
            let got = server.browser().post("/auth/password", sign_in).await;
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
