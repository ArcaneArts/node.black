//! Attacks on the door for SSH, by somebody who has not shown who they are. What
//! people do with a key is tested with the real `git`, next to `nbk`.

use crate::client::Server;
use crate::stand_in::StandIn;
use nbk_server::{Door, HostKey, Settings, ssh};
use russh::client::{self, AuthResult, Handle};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate, ssh_key};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

struct Anybody;

impl client::Handler for Anybody {
    type Error = russh::Error;

    async fn check_server_key(&mut self, _: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// Opens both doors of one organization. `most` is how many can be connected.
async fn open(most: Option<usize>) -> (SocketAddr, SocketAddr, tempfile::TempDir) {
    let core = Arc::new(StandIn::organization());
    let folder = tempfile::tempdir().expect("a folder");
    let settings = Settings {
        uploads: folder.path().join("uploads"),
        uploads_key: None,
        texts: folder.path().join("texts"),
        connections: most,
        ..Settings::default()
    };
    let door = Door::new(core.clone(), core, settings).expect("doors");
    let key = HostKey::open(&folder.path().join("ssh")).expect("a key");
    let web = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let git = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let at = (web.local_addr().unwrap(), git.local_addr().unwrap());
    tokio::spawn(nbk_server::serve(web, door.clone(), std::future::pending()));
    tokio::spawn(ssh(git, door, key, std::future::pending()));
    (at.0, at.1, folder)
}

async fn connect(at: SocketAddr) -> Handle<Anybody> {
    let config = Arc::new(client::Config::default());
    let connected = client::connect(config, at, Anybody).await;
    connected.expect("it answers")
}

/// Whether the other side hangs up soon.
async fn hangs_up(stream: &mut TcpStream) -> bool {
    let mut rest = Vec::new();
    timeout(Duration::from_secs(10), stream.read_to_end(&mut rest))
        .await
        .is_ok()
}

/// Agreeing on new keys costs the server more than whoever asks for it. The library
/// does it as often as a stranger likes (GHSA-h769-3ghw-f874).
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_cannot_make_it_compute_for_ever() {
    let (_, at, _folder) = open(None).await;
    let stranger = connect(at).await;
    let mut asked = 0;
    let ended = timeout(Duration::from_secs(20), async {
        while !stranger.is_closed() {
            asked += 1;
            let _ = stranger.rekey_soon().await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    assert!(ended.await.is_ok(), "it still agrees after {asked} times");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_cannot_send_for_ever() {
    let (_, at, _folder) = open(None).await;
    let mut stream = TcpStream::connect(at).await.unwrap();
    stream.write_all(b"SSH-2.0-stranger\r\n").await.unwrap();
    // "Ignore this", with 1,000 bytes in it, before anything is encrypted.
    let mut packet = vec![0, 0, 3, 244, 6, 2, 0, 0, 3, 232];
    packet.resize(4 + 1012, 0);
    let mut sent = 0;
    let ended = timeout(Duration::from_secs(20), async {
        while stream.write_all(&packet).await.is_ok() {
            sent += packet.len();
            assert!(sent < 50_000_000, "it takes everything");
        }
    });
    assert!(ended.await.is_ok(), "it stopped taking and does not say so");
}

/// The lists of what a server can do, from its first packet.
async fn offers(at: SocketAddr) -> Vec<Vec<String>> {
    let mut stream = TcpStream::connect(at).await.unwrap();
    stream.write_all(b"SSH-2.0-stranger\r\n").await.unwrap();
    while stream.read_u8().await.unwrap() != b'\n' {}
    let mut packet = vec![0; stream.read_u32().await.unwrap() as usize];
    stream.read_exact(&mut packet).await.unwrap();
    // The padding, what it is, and 16 random bytes.
    assert_eq!(packet[1], 20);
    let mut rest = &packet[18..];
    let mut lists = Vec::new();
    for _ in 0..8 {
        let (length, after) = rest.split_first_chunk::<4>().unwrap();
        let (list, after) = after.split_at(u32::from_be_bytes(*length) as usize);
        let list = std::str::from_utf8(list).unwrap();
        lists.push(list.split(',').map(str::to_owned).collect());
        rest = after;
    }
    lists
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_old_is_offered() {
    let (_, at, _folder) = open(None).await;
    let lists = offers(at).await;
    let [kex, key, cipher, _, mac, _, compression, _] = &lists[..] else {
        panic!("{lists:?}");
    };
    // The last one is what keeps packets from being dropped unseen (Terrapin).
    let expected = [
        "mlkem768x25519-sha256",
        "curve25519-sha256",
        "curve25519-sha256@libssh.org",
        "ext-info-s",
        "kex-strict-s-v00@openssh.com",
    ];
    assert_eq!(kex, &expected);
    assert_eq!(key, &["ssh-ed25519"]);
    assert_eq!(compression, &["none"]);
    for cipher in cipher {
        let fine = ["chacha20-poly1305@", "aes256-gcm@", "aes"];
        assert!(fine.iter().any(|it| cipher.starts_with(it)), "{cipher}");
        assert!(!cipher.contains("cbc"), "{cipher}");
    }
    assert!(mac.iter().all(|mac| mac.ends_with("-etm@openssh.com")));
    assert!(!mac.iter().any(|mac| mac.contains("sha1")), "{mac:?}");
}

/// Whoever has no key hears the same, whatever name they say.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_key_gets_anybody_in_and_no_name_says_anything() {
    let (_, at, _folder) = open(None).await;
    let mut said = Vec::new();
    for name in ["sam", "git", "nobody-is-called-this", ""] {
        let mut stranger = connect(at).await;
        let none = stranger.authenticate_none(name).await.unwrap();
        let password = stranger.authenticate_password(name, "tides").await.unwrap();
        let pair = ssh_key::private::Ed25519Keypair::from_seed(&[7; 32]);
        let key = PrivateKeyWithHashAlg::new(Arc::new(PrivateKey::from(pair)), None);
        // Without asking first whether it is worth it.
        let key = stranger.authenticate_publickey_direct(name, key).await;
        let all = [none, password, key.unwrap()];
        assert!(!all.iter().any(AuthResult::success), "{name}: {all:?}");
        assert!(stranger.channel_open_session().await.is_err(), "{name}");
        said.push(format!("{all:?}"));
    }
    said.dedup();
    assert_eq!(said.len(), 1, "{said:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_network_does_not_take_every_place() {
    let (_, at, _folder) = open(None).await;
    let mut all = Vec::new();
    for _ in 0..10 {
        let mut stream = TcpStream::connect(at).await.unwrap();
        // It greets everybody it lets in.
        assert_eq!(stream.read_u8().await.unwrap(), b'S');
        all.push(stream);
    }
    let mut late = TcpStream::connect(at).await.unwrap();
    assert!(hangs_up(&mut late).await);
    all.pop();
    // Once it has noticed that one left.
    let again = timeout(Duration::from_secs(10), async {
        while TcpStream::connect(at)
            .await
            .unwrap()
            .read_u8()
            .await
            .is_err()
        {}
    });
    assert!(again.await.is_ok());
}

/// Every connection takes an open file, whichever door it came through.
#[tokio::test(flavor = "multi_thread")]
async fn strangers_at_this_door_make_room_for_people_at_the_other() {
    let (web, at, _folder) = open(Some(3)).await;
    let mut all = Vec::new();
    for _ in 0..3 {
        let mut stream = TcpStream::connect(at).await.unwrap();
        assert_eq!(stream.read_u8().await.unwrap(), b'S');
        all.push(stream);
    }
    let mut page = TcpStream::connect(web).await.unwrap();
    let ask = b"GET /auth/about HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n";
    page.write_all(ask).await.unwrap();
    let mut answer = String::new();
    page.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(hangs_up(&mut all[0]).await, "the first one made room");
}

/// It is only told to somebody who is in, where they trust what they read.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_ssh_says_so() {
    let server = Server::start().await;
    let me = server.program("sam").get("/v1/me").await.ok();
    assert_eq!(me.json()["ssh"], serde_json::Value::Null);
}
