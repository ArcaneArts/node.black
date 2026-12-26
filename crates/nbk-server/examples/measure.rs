//! How many requests a second the doors do, on the stand-in core. So this is
//! the cost of HTTP, of finding out who calls, and of reading and writing JSON,
//! and not of the store.
//!
//! `cargo run --release -p nbk-server --example measure`

#[path = "../tests/doors/stand_in.rs"]
#[allow(dead_code, missing_docs, reason = "the tests use the rest")]
mod stand_in;

use axum::body::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::Request;
use hyper_util::rt::TokioIo;
use nbk_core::ConnectionKind;
use nbk_server::{Door, Settings, serve};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};

const CLIENTS: usize = 64;
const LASTS: Duration = Duration::from_secs(4);

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let core = Arc::new(stand_in::StandIn::organization());
    for n in 0..50 {
        core.file("projects", &format!("{n}.md"), b"# A short note\n");
    }
    core.file("legal", "film.mp4", &vec![7; 8 << 20]);
    let key = core.key("sam", ConnectionKind::Key);
    let uploads = tempfile::tempdir()?;
    let settings = Settings {
        uploads: uploads.path().to_owned(),
        uploads_key: None,
        texts: uploads.path().join("texts"),
        ..Settings::default()
    };
    let door = Door::new(core.clone(), core, settings)?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let at = listener.local_addr()?;
    tokio::spawn(serve(listener, door, std::future::pending()));

    println!("{CLIENTS} connections, {} seconds each", LASTS.as_secs());
    for (what, path) in [
        ("One node", "/v1/get?ref=/projects"),
        ("A folder of 51", "/v1/list?ref=/projects"),
        ("A short file", "/v1/read?ref=/projects/1.md"),
        ("A film of 8 MB", "/v1/read?ref=/legal/film.mp4"),
    ] {
        let started = Instant::now();
        let all: Vec<_> = (0..CLIENTS)
            .map(|_| tokio::spawn(ask(at, path, format!("Bearer {key}"), started + LASTS)))
            .collect();
        let (mut times, mut bytes) = (Vec::new(), 0);
        for one in all {
            let (took, got) = one.await.expect("a client");
            times.extend(took);
            bytes += got;
        }
        let seconds = started.elapsed().as_secs_f64();
        times.sort_unstable();
        let at = |part: usize| times[(times.len() - 1) * part / 100].as_secs_f64() * 1000.0;
        println!(
            "{what:16} {:>9.0} a second  {:>8.1} MB/s  typical {:.2} ms, slowest 1% {:.2} ms",
            times.len() as f64 / seconds,
            bytes as f64 / seconds / 1e6,
            at(50),
            at(99),
        );
    }
    quiet(at, &key).await;
    let load = std::process::Command::new("uptime").output()?;
    print!("{}", String::from_utf8_lossy(&load.stdout));
    Ok(())
}

async fn ask(
    at: std::net::SocketAddr,
    path: &'static str,
    key: String,
    end: Instant,
) -> (Vec<Duration>, usize) {
    let stream = TcpStream::connect(at).await.expect("connects");
    let (mut to, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .expect("speaks HTTP");
    tokio::spawn(connection);
    let (mut took, mut bytes) = (Vec::new(), 0);
    while Instant::now() < end {
        let started = Instant::now();
        let request = Request::builder().uri(path).header("host", "a");
        let request = request.header("authorization", &key);
        let request = request.body(Empty::<Bytes>::new()).expect("a request");
        let got = to.send_request(request).await.expect("an answer");
        assert!(got.status().is_success(), "{got:?}");
        bytes += got
            .into_body()
            .collect()
            .await
            .expect("all of it")
            .to_bytes()
            .len();
        took.push(started.elapsed());
    }
    (took, bytes)
}

/// What this process takes up, in KB. Both ends of every connection are in it.
fn memory() -> u64 {
    let me = std::process::id().to_string();
    let ps = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &me])
        .output();
    let ps = ps.expect("ps runs").stdout;
    String::from_utf8_lossy(&ps)
        .trim()
        .parse()
        .expect("a number")
}

/// Connections that watch and hear nothing.
async fn quiet(at: std::net::SocketAddr, key: &str) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const QUIET: u64 = 2000;
    let before = memory();
    let mut all = Vec::new();
    for _ in 0..QUIET {
        let mut one = TcpStream::connect(at).await.expect("connects");
        let ask = format!(
            "GET /v1/live HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer {key}\r\n\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        );
        one.write_all(ask.as_bytes()).await.expect("sent");
        // One text frame, masked with nothing: `{"id":1,"op":"watch"}`.
        let watch = br#"{"id":1,"op":"watch"}"#;
        let mut frame = vec![0x81, 0x80 | watch.len() as u8, 0, 0, 0, 0];
        frame.extend(watch);
        one.write_all(&frame).await.expect("sent");
        let (mut got, mut piece) = (Vec::new(), [0; 512]);
        while !got.ends_with(br#"{"id":1,"ok":{}}"#) {
            let n = one.read(&mut piece).await.expect("an answer");
            assert!(n > 0, "{}", String::from_utf8_lossy(&got));
            got.extend(&piece[..n]);
        }
        all.push(one);
    }
    let each = memory().saturating_sub(before) / QUIET;
    println!("{QUIET} quiet connections take {each} KB each, both ends together");
}
