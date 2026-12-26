use crate::client::{Client, Got, Server};
use serde_json::json;
use std::path::PathBuf;

const PART: &str = "application/partial-upload";

async fn begin(client: &Client<'_>, path: &str, length: usize) -> String {
    let asks = client
        .with("upload-complete", "?0")
        .with("upload-length", &length.to_string());
    let got = asks.send("POST", path, "").await;
    assert_eq!(got.status, 201, "{got:?}");
    assert_eq!(got.header("upload-offset"), "0");
    got.header("location").to_owned()
}

async fn part(client: &Client<'_>, at: &str, offset: usize, bytes: &[u8], last: bool) -> Got {
    let client = client
        .with("content-type", PART)
        .with("upload-offset", &offset.to_string())
        .with("upload-complete", if last { "?1" } else { "?0" });
    client.send("PATCH", at, bytes.to_vec()).await
}

fn files(server: &Server) -> Vec<PathBuf> {
    let all = std::fs::read_dir(server.uploads.path()).expect("the folder");
    all.map(|file| file.expect("a file").path()).collect()
}

#[tokio::test]
async fn a_large_upload_goes_on_after_a_break() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let film: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 253) as u8).collect();
    let at = begin(&sam, "/v1/create?in=/projects&name=a.mp4", film.len()).await;
    let got = part(&sam, &at, 0, &film[..1_000_000], false).await;
    assert_eq!(
        (got.status.as_u16(), got.header("upload-offset")),
        (204, "1000000")
    );
    // Nobody who finds the disk can tell what it is.
    let kept = files(&server).into_iter();
    let kept = kept.filter(|file| file.extension().is_some_and(|end| end == "part"));
    let kept = std::fs::read(kept.collect::<Vec<_>>().remove(0)).expect("read");
    assert!(kept.len() > 1_000_000);
    assert!(!kept.windows(16).any(|some| some == &film[..16]));

    let state = sam.send("HEAD", &at, "").await.ok();
    assert_eq!(state.header("upload-offset"), "1000000");
    assert_eq!(state.header("upload-complete"), "?0");
    assert_eq!(state.header("upload-length"), "3000000");

    // Whoever is wrong about how far it got is told.
    let wrong = part(&sam, &at, 5, b"x", false).await;
    assert_eq!(
        (wrong.status.as_u16(), wrong.header("upload-offset")),
        (409, "1000000")
    );
    assert_eq!(server.core.count("a.mp4"), 0, "not before it is complete");

    let done = part(&sam, &at, 1_000_000, &film[1_000_000..], true)
        .await
        .ok();
    assert_eq!(done.header("upload-complete"), "?1");
    assert_eq!(done.json()["entry"]["name"], "a.mp4");
    assert_eq!(sam.get("/v1/read?ref=/projects/a.mp4").await.body, film);

    // If the answer got lost, asking again gives it again and does nothing.
    let state = sam.send("HEAD", &at, "").await.ok();
    assert_eq!(state.header("upload-complete"), "?1");
    let again = part(&sam, &at, film.len(), b"", true).await.ok();
    assert_eq!(again.json(), done.json());
    assert_eq!(server.core.count("a.mp4"), 1);
    // Only the note is left.
    assert_eq!(files(&server).len(), 1);
}

#[tokio::test]
async fn all_at_once_works_too() {
    let server = Server::start().await;
    let sam = server.program("sam").with("upload-complete", "?1");
    let got = sam
        .send("POST", "/v1/upload?label=films", "bytes")
        .await
        .ok();
    assert_eq!(got.json()["bytes"], 5);
    // One that fails leaves nothing, because nobody knows where it is.
    let before = files(&server).len();
    let got = sam
        .send("POST", "/v1/create?in=/projects&name=README.md", "x")
        .await;
    assert_eq!(got.error(), "taken");
    assert_eq!(files(&server).len(), before);
}

/// An upload has no input that it needs, so whatever is sent is the contents,
/// also if it happens to be JSON.
#[tokio::test]
async fn an_upload_needs_nothing_in_its_address() {
    let server = Server::start().await;
    let sam = server
        .program("sam")
        .with("content-type", "application/json");
    for body in ["", "bytes", r#"{"label": "x"}"#] {
        let got = sam.send("POST", "/v1/upload", body).await.ok();
        assert_eq!(got.json()["bytes"], body.len());
    }
}

#[tokio::test]
async fn an_upload_belongs_to_whoever_started_it() {
    let server = Server::start().await;
    let (sam, dana) = (server.program("sam"), server.program("dana"));
    let at = begin(&sam, "/v1/upload", 10).await;
    for got in [
        dana.send("HEAD", &at, "").await,
        part(&dana, &at, 0, b"x", false).await,
        dana.send("DELETE", &at, "").await,
        sam.send("HEAD", "/uploads/..%2F..%2Fetc", "").await,
        sam.send("HEAD", "/uploads/00000000000000000000000000000000", "")
            .await,
    ] {
        assert_eq!(got.status, 404);
    }
    assert_eq!(server.stranger().send("HEAD", &at, "").await.status, 401);
    assert_eq!(sam.send("DELETE", &at, "").await.status, 204);
    assert_eq!(sam.send("HEAD", &at, "").await.status, 404);
    assert!(files(&server).is_empty());
}

#[tokio::test]
async fn what_is_wrong_is_said_before_an_hour_of_sending() {
    let server = Server::start().await;
    let sam = server.program("sam").with("upload-complete", "?0");
    let got = sam.send("POST", "/v1/create?in=/projects&nme=a", "").await;
    assert_eq!(
        (got.error(), &got.json()["field"]),
        ("bad_input".into(), &json!("nme"))
    );
    assert!(files(&server).is_empty());

    let sam = server.program("sam");
    let at = begin(&sam, "/v1/upload", 4).await;
    assert_eq!(
        part(&sam, &at, 0, b"12345", false).await.error(),
        "bad_input"
    );
    assert_eq!(part(&sam, &at, 0, b"123", true).await.error(), "bad_input");
    // Three of them were fine, and are still there.
    assert_eq!(sam.send("HEAD", &at, "").await.header("upload-offset"), "3");
    part(&sam, &at, 3, b"4", true).await.ok();
    let plain = sam.with("upload-offset", "4").with("upload-complete", "?1");
    assert_eq!(plain.send("PATCH", &at, "").await.status, 415);
}

#[tokio::test]
async fn nobody_fills_the_disk_with_beginnings() {
    let server = Server::start().await;
    let (sam, dana) = (server.program("sam"), server.program("dana"));
    let path = |n: usize| format!("/v1/create?in=/projects&name={n}.bin");
    // What is finished does not count, however much it is.
    for n in 0..3 {
        let at = begin(&sam, &path(n), 1).await;
        part(&sam, &at, 0, b"x", true).await.ok();
    }
    let mut open = Vec::new();
    for n in 3..53 {
        open.push(begin(&sam, &path(n), 1).await);
    }
    let one_more = sam.with("upload-complete", "?0");
    let got = one_more.send("POST", &path(53), "").await;
    assert_eq!(got.error(), "refused");
    // Somebody else is not held up by that, and neither is Sam after giving one
    // up or finishing one.
    begin(&dana, &path(54), 1).await;
    sam.send("DELETE", &open[0], "").await.ok();
    begin(&sam, &path(55), 1).await;
    assert_eq!(
        one_more.send("POST", &path(56), "").await.error(),
        "refused"
    );
    part(&sam, &open[1], 0, b"x", true).await.ok();
    begin(&sam, &path(57), 1).await;
}
