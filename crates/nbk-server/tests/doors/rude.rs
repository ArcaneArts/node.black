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

/// The start of an upload of `size` bytes, and a connection that is about to send
/// all of it. The server has said that it is listening.
async fn listening(server: &Server, key: &str, name: &str, size: usize) -> (String, TcpStream) {
    let sam = server.program("sam").with("upload-complete", "?0");
    let path = format!("/v1/create?in=/projects&name={name}");
    let at = sam.send("POST", &path, "").await.ok();
    let at = at.header("location").to_owned();
    let ask = format!(
        "PATCH {at} HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer {key}\r\n\
         Content-Type: application/partial-upload\r\nUpload-Offset: 0\r\n\
         Upload-Complete: ?1\r\nExpect: 100-continue\r\nContent-Length: {size}\r\n\r\n"
    );
    let mut stream = say(server, &ask).await;
    let mut go = [0; 25];
    stream.read_exact(&mut go).await.expect("it listens");
    assert_eq!(&go, b"HTTP/1.1 100 Continue\r\n\r\n");
    (at, stream)
}

/// Asks how far it got, sends the rest, and compares every byte.
async fn go_on(server: &Server, at: &str, name: &str, all: &[u8]) -> usize {
    let sam = server.program("sam");
    let state = sam.send("HEAD", at, "").await.ok();
    let kept: usize = state.header("upload-offset").parse().expect("a number");
    let rest = sam
        .with("content-type", "application/partial-upload")
        .with("upload-offset", &kept.to_string())
        .with("upload-complete", "?1");
    rest.send("PATCH", at, all[kept..].to_vec()).await.ok();
    let got = sam
        .get(&format!("/v1/read?ref=/projects/{name}"))
        .await
        .ok();
    assert!(got.body == all, "{} bytes, not the same", got.body.len());
    kept
}

fn film(size: usize) -> Vec<u8> {
    (0..size).map(|n| (n * 7 % 251) as u8).collect()
}

/// Somebody comes back after a break and asks how far their upload is, and the
/// question is faster than the last bytes they had sent. It must not be what
/// throws those away.
#[tokio::test]
async fn a_question_that_overtakes_the_bytes_does_not_lose_them() {
    let server = Server::start().await;
    let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
    let all = film(300_000);
    for round in 0..5 {
        let name = format!("{round}.mp4");
        let (at, mut half) = listening(&server, &key, &name, all.len()).await;
        let sam = server.program("sam");
        let bytes = async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            half.write_all(&all[..100_000]).await.expect("still there");
        };
        let (state, ()) = tokio::join!(sam.send("HEAD", &at, ""), bytes);
        let kept = state.ok().header("upload-offset").to_owned();
        assert_ne!(kept, "0", "round {round}: it threw away what was sent");
        go_on(&server, &at, &name, &all).await;
    }
}

/// One that never pauses has to make room as well, or whoever comes back would
/// wait until it is done.
#[tokio::test]
async fn a_sender_that_never_pauses_makes_room() {
    let server = Server::start().await;
    let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
    let (at, mut half) = listening(&server, &key, "endless.mp4", 1 << 40).await;
    let endless = tokio::spawn(async move {
        let piece = vec![7; 64 << 10];
        while half.write_all(&piece).await.is_ok() {
            // Not a pause. Only so that a test does not fill a disk.
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sam = server.program("sam");
    let state = tokio::time::timeout(Duration::from_secs(15), sam.send("HEAD", &at, ""));
    let state = state.await.expect("it makes room").ok();
    assert_ne!(state.header("upload-offset"), "0");
    let ended = tokio::time::timeout(Duration::from_secs(10), endless).await;
    ended.expect("the other one was cut off").expect("no panic");
}

/// The network is gone in the middle, without a goodbye. Whatever the server had
/// written by then is still there when they come back.
#[tokio::test]
async fn an_upload_goes_on_after_the_connection_was_cut_hard() {
    let server = Server::start().await;
    let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
    let all = film(3_000_000);
    let (at, mut half) = listening(&server, &key, "cut.mp4", all.len()).await;
    half.write_all(&all[..1_000_000]).await.expect("sent");
    let part = at.replace("/uploads/", "") + ".part";
    let part = server.uploads.path().join(part);
    let started = Instant::now();
    let written = loop {
        let written = std::fs::metadata(&part).expect("it is there").len();
        // Sealed, in pieces of 64 KB with 44 bytes more in each.
        let pieces = written as usize / (65_536 + 44);
        if pieces > 0 {
            break pieces * 65_536;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "nothing is written"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    half.set_zero_linger().expect("a socket");
    drop(half);
    let kept = go_on(&server, &at, "cut.mp4", &all).await;
    assert!(kept >= written, "{kept} of {written} that were written");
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

/// Whoever has no access is answered from the head of a request. What comes after
/// it must not be in the way of their next one, which may have the right key.
#[tokio::test]
async fn a_refusal_does_not_cost_the_next_request() {
    let server = Server::start().await;
    let key = server.core.key("sam", nbk_core::ConnectionKind::Key);
    let ask = |key: &str, more: &str| {
        format!(
            "POST /v1/me HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer {key}\r\n\
             Content-Type: application/json\r\n{more}\r\n\r\n"
        )
    };
    let mut line = say(&server, &ask("nbk_wrong", "Content-Length: 2")).await;
    // It arrives a little later, as from every program that sends it by itself.
    tokio::time::sleep(Duration::from_millis(150)).await;
    line.write_all(b"{}").await.expect("still listens");
    let next = ask(&key, "Connection: close\r\nContent-Length: 2") + "{}";
    line.write_all(next.as_bytes()).await.expect("still there");
    let heard = hear(&mut line).await;
    let answers: Vec<_> = heard.matches("HTTP/1.1 ").collect();
    assert_eq!(answers.len(), 2, "{heard}");
    assert!(heard.starts_with("HTTP/1.1 401"), "{heard}");
    assert!(heard.contains("HTTP/1.1 200"), "{heard}");
}

/// One that would take too long is not waited for, and the answer says so.
#[tokio::test]
async fn a_refusal_of_something_large_says_that_the_line_ends() {
    let server = Server::start().await;
    for (more, most) in [
        ("Content-Length: 900000000", 1),
        ("Content-Length: 10\r\nExpect: 100-continue", 1),
        // Never sends the rest.
        ("Content-Length: 10", 10),
    ] {
        let ask = format!(
            "POST /v1/me HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer nbk_wrong\r\n{more}\r\n\r\n"
        );
        let began = Instant::now();
        let heard = hear(&mut say(&server, &ask).await).await;
        assert!(began.elapsed() < Duration::from_secs(most), "{more}");
        assert!(heard.starts_with("HTTP/1.1 401"), "{more}: {heard}");
        let head = heard.to_lowercase();
        assert!(
            head.contains("\r\nconnection: close\r\n"),
            "{more}: {heard}"
        );
    }
}
