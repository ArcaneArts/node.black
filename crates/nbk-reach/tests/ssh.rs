//! Signing in over SSH, at a server on this computer.

use nbk_driver::{Error, Server, SignIn, Tls};
use nbk_reach::{Allowed, How, Limits, Nothing, Place, Reach, Secrets, mac_for};
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{
    Auth, ChannelOpenHandle, Config, Handler, Msg, PublicKeyOffer, Response, Session,
    VerifiedPublicKey,
};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// How a server lets people in.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Password,
    /// It asks for the password in words of its own.
    Question,
    Key,
}

#[derive(Clone)]
struct Guard {
    way: Way,
    theirs: Arc<PrivateKey>,
    /// Every password that somebody tried.
    heard: Arc<Mutex<Vec<String>>>,
}

impl Handler for Guard {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.heard.lock().unwrap().push(password.into());
        let fits = self.way == Way::Password && (user, password) == ("sam", "hunter22");
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if self.way != Way::Question {
            return Ok(Auth::reject());
        }
        let Some(mut response) = response else {
            return Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            });
        };
        let said = response.next();
        let fits = user == "sam" && said.is_some_and(|said| said.as_ref() == b"hunter22");
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey_offered(
        &mut self,
        _: &str,
        _: PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(if self.way == Way::Key {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let fits = self.way == Way::Key
            && user == "sam"
            && key.public_key.key_data() == self.theirs.public_key().key_data();
        Ok(if fits { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match name {
            "echo" => session.channel_success(channel),
            _ => session.channel_failure(channel),
        }
    }

    /// Says everything twice.
    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, [data, data].concat())
    }
}

struct Stage {
    port: u16,
    guard: Guard,
    host_key: String,
}

fn new_key() -> PrivateKey {
    PrivateKey::random(&mut rand(), Algorithm::Ed25519).unwrap()
}

fn rand() -> impl russh::keys::ssh_key::rand_core::CryptoRng {
    russh::keys::key::safe_rng()
}

async fn stage(way: Way) -> Stage {
    let host = new_key();
    let host_key = host
        .public_key()
        .fingerprint(Default::default())
        .to_string();
    let guard = Guard {
        way,
        theirs: Arc::new(new_key()),
        heard: Arc::default(),
    };
    let methods = match way {
        Way::Password => MethodKind::Password,
        Way::Question => MethodKind::KeyboardInteractive,
        Way::Key => MethodKind::PublicKey,
    };
    let config = Arc::new(Config {
        methods: MethodSet::from(&[methods][..]),
        auth_rejection_time: Duration::from_millis(1),
        auth_rejection_time_initial: Some(Duration::ZERO),
        keys: vec![host],
        ..Config::default()
    });
    let door = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = door.local_addr().unwrap().port();
    let each = guard.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = door.accept().await {
            let (config, guard) = (config.clone(), each.clone());
            tokio::spawn(async move {
                if let Ok(running) = russh::server::run_stream(config, stream, guard).await {
                    let _ = running.await;
                }
            });
        }
    });
    Stage {
        port,
        guard,
        host_key,
    }
}

/// Secrets that are all for this computer.
struct Pocket(Vec<(&'static str, String)>);

impl Secrets for Pocket {
    fn fill(&self, bytes: &[u8], to: Place<'_>, _: How) -> io::Result<Option<Vec<u8>>> {
        let found = self.0.iter().find(|(name, _)| name.as_bytes() == bytes);
        match found {
            Some(_) if to.host != "127.0.0.1" => Err(io::Error::other("not for this server")),
            found => Ok(found.map(|(_, real)| real.clone().into_bytes())),
        }
    }
    fn address(&self, _: &str) -> Option<String> {
        None
    }
    fn hide(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

impl Stage {
    async fn enter(&self, sign_in: SignIn, secrets: Pocket) -> Result<(String, String), Error> {
        let to = Server {
            host: "127.0.0.1".into(),
            port: self.port,
            tls: Tls::Always,
        };
        let allowed = Allowed::new(["127.0.0.1"]).unwrap();
        let limits = Limits {
            connect: Duration::from_secs(20),
            ..Limits::default()
        };
        let reach = Reach::new().limits(limits);
        let sign_in = SignIn {
            user: "sam".into(),
            subsystem: if sign_in.subsystem.is_empty() {
                "echo".into()
            } else {
                sign_in.subsystem
            },
            ..sign_in
        };
        let open = reach
            .connect_ssh(&to, &sign_in, &allowed, Arc::new(secrets))
            .await;
        let (mut wire, key) = open?;
        wire.write_all(b"ahoy ").await.unwrap();
        wire.flush().await.unwrap();
        let mut heard = [0; 10];
        wire.read_exact(&mut heard).await.unwrap();
        Ok((String::from_utf8_lossy(&heard).into_owned(), key))
    }
}

fn password(real: &str) -> (SignIn, Pocket) {
    let sign_in = SignIn {
        password: Some("fake".into()),
        ..SignIn::default()
    };
    (sign_in, Pocket(vec![("fake", real.into())]))
}

#[tokio::test]
async fn a_password_lets_somebody_in_however_it_is_asked_for() {
    for way in [Way::Password, Way::Question] {
        let stage = stage(way).await;
        let (sign_in, pocket) = password("hunter22");
        let (heard, key) = stage.enter(sign_in, pocket).await.unwrap();
        assert_eq!((&*heard, &key), ("ahoy ahoy ", &stage.host_key));
        let (sign_in, pocket) = password("wrong");
        let no = stage.enter(sign_in, pocket).await.unwrap_err();
        assert!(
            matches!(&no, Error::BadInput { field, .. } if field == "password"),
            "{no}"
        );
        assert!(!no.to_string().contains("wrong"), "{no}");
    }
}

#[tokio::test]
async fn a_key_lets_somebody_in_and_may_be_locked() {
    let stage = stage(Way::Key).await;
    let open = stage.guard.theirs.to_openssh(LineEnding::LF).unwrap();
    let locked = stage.guard.theirs.encrypt(&mut rand(), "anchor").unwrap();
    let locked = locked.to_openssh(LineEnding::LF).unwrap();
    let enter = async |key: &str, phrase: Option<&str>| {
        let sign_in = SignIn {
            key: Some("key".into()),
            phrase: phrase.map(|_| "phrase".into()),
            ..SignIn::default()
        };
        let mut all = vec![("key", key.to_owned())];
        all.extend(phrase.map(|phrase| ("phrase", phrase.to_owned())));
        stage.enter(sign_in, Pocket(all)).await
    };
    assert_eq!(enter(&open, None).await.unwrap().0, "ahoy ahoy ");
    assert_eq!(
        enter(&locked, Some("anchor")).await.unwrap().0,
        "ahoy ahoy "
    );
    // Somebody pasted it where there is only one line.
    for between in ["", " "] {
        let pasted = open.replace('\n', between);
        assert_eq!(enter(&pasted, None).await.unwrap().0, "ahoy ahoy ");
    }
    for (key, phrase) in [
        (&locked[..], None),
        (&locked[..], Some("sail")),
        ("no key", None),
    ] {
        let no = enter(key, phrase).await.unwrap_err();
        assert!(
            matches!(&no, Error::BadInput { field, .. } if field == "key"),
            "{no}"
        );
    }
    let other = new_key().to_openssh(LineEnding::LF).unwrap();
    assert!(enter(&other, None).await.is_err());
}

/// Whoever stands in for the server does not hear the password.
#[tokio::test]
async fn another_server_hears_nothing() {
    let stage = stage(Way::Password).await;
    let enter = async |known: &str| {
        let (sign_in, pocket) = password("hunter22");
        let known = Some(known.to_owned());
        stage.enter(SignIn { known, ..sign_in }, pocket).await
    };
    let other = new_key()
        .public_key()
        .fingerprint(Default::default())
        .to_string();
    let no = enter(&other).await.unwrap_err();
    assert!(
        matches!(&no, Error::BadInput { field, .. } if field == "server_key"),
        "{no}"
    );
    assert!(no.to_string().contains(&stage.host_key), "{no}");
    assert_eq!(stage.guard.heard.lock().unwrap().len(), 0);
    // With or without the word in front.
    let known = stage.host_key.clone();
    assert!(enter(&known).await.is_ok());
    assert!(enter(known.trim_start_matches("SHA256:")).await.is_ok());
}

#[tokio::test]
async fn what_is_not_there_or_not_allowed_says_so() {
    let stage = stage(Way::Password).await;
    let (sign_in, pocket) = password("hunter22");
    let subsystem = "sftp".to_owned();
    let no = stage
        .enter(
            SignIn {
                subsystem,
                ..sign_in.clone()
            },
            pocket,
        )
        .await;
    assert!(no.unwrap_err().to_string().contains("SFTP"));

    let to = |port| Server {
        host: "127.0.0.1".into(),
        port,
        tls: Tls::Always,
    };
    let enter = async |port, allowed: &[&str]| {
        let allowed = Allowed::new(allowed).unwrap();
        let limits = Limits {
            connect: Duration::from_secs(1),
            ..Limits::default()
        };
        let (reach, to) = (Reach::new().limits(limits), to(port));
        let open = reach.connect_ssh(&to, &sign_in, &allowed, Arc::new(Nothing));
        open.await.map(|_| ()).unwrap_err()
    };
    let no = enter(stage.port, &[]).await;
    assert!(no.to_string().contains("private network"), "{no}");
    // It lets everybody in at the door and then says nothing.
    let door = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = door.local_addr().unwrap().port();
    let no = enter(port, &["127.0.0.1"]).await;
    assert!(matches!(no, Error::Unavailable { .. }), "{no}");
    // And nobody there.
    drop(door);
    let no = enter(port, &["127.0.0.1"]).await;
    assert!(matches!(no, Error::Unavailable { .. }), "{no}");
}

#[test]
fn signs_without_showing_the_secret() {
    let pocket = Pocket(vec![(
        "fake",
        "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
    )]);
    // The first step of the example in Amazon's documentation.
    let key = mac_for(&pocket, "fake", "127.0.0.1", "AWS4", b"20150830").unwrap();
    let hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        hex,
        "0138c7a6cbd60aa727b2f653a522567439dfb9f3e72b21f9b25941a42f04a7cd"
    );
    assert!(mac_for(&pocket, "fake", "evil.test", "AWS4", b"x").is_err());
    assert!(mac_for(&pocket, "other", "127.0.0.1", "AWS4", b"x").is_err());
}
