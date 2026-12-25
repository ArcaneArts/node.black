use crate::client::{Client, Got, Server};
use serde_json::json;

async fn read(client: &Client<'_>, name: &str) -> Got {
    client
        .get(&format!("/v1/read?ref=/projects/{name}"))
        .await
        .ok()
}

/// Pages, pictures with code in them, scripts and style sheets from a stranger.
#[tokio::test]
async fn a_file_cannot_act_as_the_app() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let evil = b"<script>fetch('/v1/me')</script>";
    for name in [
        "a.html",
        "a.HTM",
        "a.svg",
        "a.xhtml",
        "a.xml",
        "a.js",
        "a.css",
        "a.unknown",
        "a",
    ] {
        server.core.file("projects", name, evil);
        for path in ["", "&download=true", "&download=false"] {
            let got = read(&sam, &format!("{name}{path}")).await;
            assert_eq!(got.header("x-content-type-options"), "nosniff", "{name}");
            assert_eq!(got.header("cross-origin-resource-policy"), "same-origin");
            let (mime, policy) = (
                got.header("content-type"),
                got.header("content-security-policy"),
            );
            assert!(policy.contains("default-src 'none'"), "{name}: {policy}");
            assert!(
                !policy.contains("script-src") && !policy.contains("allow-"),
                "{name}"
            );
            for runs in ["javascript", "css", "xml;", "/xml"] {
                assert!(!mime.contains(runs), "{name} is sent as {mime}");
            }
            if mime.contains("html") || mime.contains("svg") {
                assert!(policy.starts_with("sandbox;"), "{name}: {policy}");
            }
        }
    }
}

#[tokio::test]
async fn names_and_types() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let at = server.core.file("projects", "Größe \"1\".png", b"png");
    let got = sam.get(&format!("/v1/read?ref=node:{at}")).await.ok();
    assert_eq!(got.header("content-type"), "image/png");
    let named = got.header("content-disposition");
    let want = "inline; filename=\"Gr__e _1_.png\"; filename*=UTF-8''Gr%C3%B6%C3%9Fe%20%221%22.png";
    assert_eq!(named, want);
    let got = sam
        .get(&format!("/v1/read?ref=node:{at}&download=true"))
        .await
        .ok();
    assert!(got.header("content-disposition").starts_with("attachment;"));
    server.core.file("projects", "a.docx", b"zip");
    let got = read(&sam, "a.docx").await;
    assert!(got.header("content-disposition").starts_with("attachment;"));
}

#[tokio::test]
async fn a_film_can_be_read_in_parts() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let film: Vec<u8> = (0..1_000_000_u32).map(|n| (n % 251) as u8).collect();
    server.core.file("projects", "a.mp4", &film);
    let path = "/v1/read?ref=/projects/a.mp4";
    let all = sam.get(path).await.ok();
    assert_eq!(all.body, film);
    assert_eq!(all.header("accept-ranges"), "bytes");
    assert_eq!(all.header("content-length"), "1000000");
    let tag = all.header("etag").to_owned();

    for (range, from, to) in [
        ("bytes=0-1", 0, 2),
        ("bytes=600000-", 600_000, 1_000_000),
        ("bytes=-10", 999_990, 1_000_000),
        ("bytes=999999-2000000", 999_999, 1_000_000),
    ] {
        let got = sam.with("range", range).get(path).await;
        assert_eq!(got.status, 206, "{range}");
        assert_eq!(got.body, film[from..to], "{range}");
        assert_eq!(
            got.header("content-range"),
            format!("bytes {from}-{}/1000000", to - 1)
        );
        assert_eq!(got.header("content-length"), (to - from).to_string());
    }
    let got = sam.with("range", "bytes=1000000-").get(path).await;
    assert_eq!(
        (got.status.as_u16(), got.header("content-range")),
        (416, "bytes */1000000")
    );

    // The rest of a file only fits if it is still the same file.
    let rest = sam.with("range", "bytes=5-");
    assert_eq!(rest.with("if-range", &tag).get(path).await.status, 206);
    let other = rest.with("if-range", "\"other\"").get(path).await;
    assert_eq!((other.status.as_u16(), other.body.len()), (200, film.len()));

    let head = sam.send("HEAD", path, "").await.ok();
    assert_eq!(
        (head.header("content-length"), head.body.len()),
        ("1000000", 0)
    );
}

#[tokio::test]
async fn what_somebody_has_already_is_not_sent_again() {
    let server = Server::start().await;
    let sam = server.program("sam");
    server
        .core
        .file("projects", "a.txt", "words ".repeat(1000).as_bytes());
    let path = "/v1/read?ref=/projects/a.txt";
    let first = sam.get(path).await.ok();
    assert_eq!(first.header("cache-control"), "private, no-cache");
    let same = sam
        .with("if-none-match", first.header("etag"))
        .get(path)
        .await;
    assert_eq!((same.status.as_u16(), same.body.len()), (304, 0));

    // Compressed, it is the same text and other bytes, and says so.
    let small = sam.with("accept-encoding", "br").get(path).await.ok();
    assert_eq!(small.header("content-encoding"), "br");
    assert!(small.body.len() < 500);
    assert!(small.header("etag").starts_with("W/\""), "{small:?}");
    let same = sam
        .with("if-none-match", small.header("etag"))
        .get(path)
        .await;
    assert_eq!(same.status, 304);

    sam.send("POST", "/v1/write?ref=/projects/a.txt", "new")
        .await
        .ok();
    let changed = sam
        .with("if-none-match", first.header("etag"))
        .get(path)
        .await
        .ok();
    assert_eq!(&changed.body[..], b"new");
    // And it is not sent to whoever lost access, whatever they have.
    let stranger = server
        .stranger()
        .with("if-none-match", first.header("etag"));
    assert_eq!(stranger.get(path).await.status, 401);
}

#[tokio::test]
async fn other_formats_are_asked_for_by_type() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let path = "/v1/read?ref=/projects/README.md";
    sam.with("accept", "text/markdown").get(path).await.ok();
    sam.with("accept", "text/html,*/*;q=0.8")
        .get(path)
        .await
        .ok();
    // The stand-in has no other formats, so it was asked.
    let got = sam.with("accept", "text/html").get(path).await;
    assert_eq!(got.status, 406);
    assert_eq!(
        got.json(),
        json!({
            "error": "unsupported",
            "what": "README.md as html",
            "message": "not supported: README.md as html",
        })
    );
}
