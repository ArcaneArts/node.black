//! Clients that do not play by the rules.

use crate::client::Server;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn say(server: &Server, text: &str) -> TcpStream {
    let mut stream = TcpStream::connect(server.at).await.expect("connects");
    stream.write_all(text.as_bytes()).await.expect("sent");
    stream
}

async fn hear(stream: &mut TcpStream) -> String {
    let mut out = Vec::new();
    let all = stream.read_to_end(&mut out);
    // One that was cut off may say so with an error, and that is fine.
    let _ = tokio::time::timeout(Duration::from_secs(20), all).await;
    String::from_utf8_lossy(&out).into_owned()
}

#[tokio::test]
async fn an_upload_that_breaks_off_changes_nothing() {
    let server = Server::start().await;
    let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
    let ask = |name: &str, more: &str| {
        format!(
            "POST /v1/create?in=/projects&name={name} HTTP/1.1\r\nHost: a\r\n\
             Authorization: Bearer {key}\r\n{more}Content-Length: 3000000\r\n\r\n"
        )
    };
    let mut half = say(&server, &ask("half.mp4", "")).await;
    half.write_all(&vec![7; 2_000_000]).await.unwrap();
    drop(half);

    // One that can go on keeps what it got.
    let sam = server.program("sam");
    let start = sam.with("upload-complete", "?0");
    let got = start
        .send("POST", "/v1/create?in=/projects&name=on.mp4", "")
        .await
        .ok();
    let at = got.header("location").to_owned();
    let mut half = say(
        &server,
        &format!(
            "PATCH {at} HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer {key}\r\n\
             Content-Type: application/partial-upload\r\nUpload-Offset: 0\r\n\
             Upload-Complete: ?1\r\nContent-Length: 3000000\r\n\r\n"
        ),
    )
    .await;
    half.write_all(&vec![7; 2_000_000]).await.unwrap();
    // Still connected as far as the server knows, when the client comes back.
    let started = Instant::now();
    let state = loop {
        let state = sam.send("HEAD", &at, "").await.ok();
        if state.header("upload-offset") != "0" {
            break state;
        }
        if started.elapsed() > Duration::from_secs(10) {
            half.shutdown().await.ok();
            let said = hear(&mut half).await;
            panic!("nothing of it was kept: {state:?}. The upload itself was told {said:?}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let kept: usize = state.header("upload-offset").parse().unwrap();
    assert!((1..=2_000_000).contains(&kept), "{kept}");
    drop(half);
    let rest = sam
        .with("content-type", "application/partial-upload")
        .with("upload-offset", &kept.to_string())
        .with("upload-complete", "?1");
    rest.send("PATCH", &at, vec![7; 3_000_000 - kept])
        .await
        .ok();
    let got = sam.get("/v1/read?ref=/projects/on.mp4").await.ok();
    assert!(got.body.len() == 3_000_000 && got.body.iter().all(|b| *b == 7));
    assert_eq!(server.core.count("half.mp4"), 0);
}

#[tokio::test]
async fn too_much_is_refused_and_not_read() {
    let server = Server::start().await;
    let sam = server.program("sam");
    let got = sam
        .send("POST", "/v1/list", vec![b' '; (16 << 20) + 10])
        .await;
    assert_eq!(
        (got.status.as_u16(), got.error()),
        (413, "bad_input".into())
    );

    // A stranger is told before anything they send is read.
    let mut stranger = say(
        &server,
        "POST /v1/upload HTTP/1.1\r\nHost: a\r\nContent-Length: 99999999999\r\n\r\n",
    )
    .await;
    let mut start = [0; 12];
    stranger.read_exact(&mut start).await.unwrap();
    assert_eq!(&start, b"HTTP/1.1 401");

    let header = format!(
        "GET / HTTP/1.1\r\nHost: a\r\nX: {}\r\n\r\n",
        "a".repeat(1_000_000)
    );
    let mut stream = TcpStream::connect(server.at).await.unwrap();
    let _ = stream.write_all(header.as_bytes()).await;
    let got = hear(&mut stream).await;
    assert!(got.is_empty() || got.starts_with("HTTP/1.1 431"), "{got}");
}

#[tokio::test]
async fn someone_who_never_says_what_they_want_is_let_go() {
    let server = Server::start().await;
    let mut slow = say(&server, "GET / HTTP/1.1\r\nHost:").await;
    let started = Instant::now();
    hear(&mut slow).await;
    assert!(
        started.elapsed() < Duration::from_secs(19),
        "still connected"
    );
}

/// The server gets four threads that may wait for the disk, and three times as
/// many downloads that nobody reads. If one of those kept a thread, nothing
/// else could be read.
#[test]
fn slow_readers_hold_up_nobody() {
    let few = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .enable_all()
        .build()
        .expect("a runtime");
    few.block_on(async {
        let server = Server::start().await;
        let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
        // Far more than the system keeps for a connection by itself.
        server
            .core
            .file("projects", "large.mp4", &vec![1; 32 << 20]);
        let ask = format!(
            "GET /v1/read?ref=/projects/large.mp4 HTTP/1.1\r\nHost: a\r\n\
             Authorization: Bearer {key}\r\n\r\n"
        );
        let mut slow = Vec::new();
        for _ in 0..12 {
            let mut one = say(&server, &ask).await;
            // It has begun to answer, and is stuck soon after.
            let mut start = [0; 15];
            one.read_exact(&mut start).await.expect("an answer");
            assert_eq!(&start, b"HTTP/1.1 200 OK");
            slow.push(one);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let sam = server.program("sam");
        let quick = sam.get("/v1/read?ref=/projects/README.md");
        let got = tokio::time::timeout(Duration::from_secs(10), quick).await;
        got.expect("nobody waits for them").ok();
    });
}

#[tokio::test]
async fn nonsense_does_not_hurt() {
    let server = Server::start().await;
    for text in [
        "\0\0\0\0\r\n\r\n",
        "GET\r\n\r\n",
        "GET http://[ HTTP/1.1\r\n\r\n",
        "POST /v1/list HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        "GET /%ff%fe HTTP/1.1\r\nHost: \u{ff}\r\nConnection: close\r\n\r\n",
        "GET /v1/%2e%2e%2fread HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    ] {
        let mut stream = say(&server, text).await;
        stream.shutdown().await.ok();
        hear(&mut stream).await;
    }
    server.stranger().get("/").await.ok();
}
