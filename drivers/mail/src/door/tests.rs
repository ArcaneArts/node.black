//! The door, with somebody in front of it who means well, and many who do not.

use super::*;
use nbk_driver::Error;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// An office with two inboxes. `sam` and `support` are one of them.
#[derive(Default)]
struct Desk {
    got: Mutex<Vec<(String, Letter)>>,
    broken: AtomicBool,
}

#[async_trait]
impl Office for Desk {
    async fn whose(&self, address: &str) -> Whose {
        match address {
            "sam@y.test" | "support@y.test" => Whose::Inbox("one".into()),
            "lee@y.test" => Whose::Inbox("two".into()),
            "later@y.test" => Whose::NotNow,
            other if other.ends_with("@y.test") => Whose::Unknown,
            _ => Whose::Nobodys,
        }
    }
    async fn take(&self, inbox: &str, letter: Letter) -> Result<()> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(Error::broken("the disk is full"));
        }
        self.got.lock().unwrap().push((inbox.into(), letter));
        Ok(())
    }
}

struct Stage {
    at: SocketAddr,
    desk: Arc<Desk>,
}

fn quick() -> Limits {
    Limits {
        greeting: Duration::from_millis(20),
        silence: Duration::from_secs(5),
        ..Limits::default()
    }
}

async fn stage(limits: Limits) -> Stage {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let desk = Arc::new(Desk::default());
    let door = Door {
        name: "mail.y.test".into(),
        tls: None,
        checks: Checks::none(),
        limits,
    };
    tokio::spawn(serve(listener, door, desk.clone()));
    Stage { at, desk }
}

/// Another mail server.
struct Other(TcpStream);

impl Other {
    /// Everything up to the last line of one answer.
    async fn hear(&mut self) -> String {
        let mut out = Vec::new();
        loop {
            let mut one = [0];
            match self.0.read(&mut one).await {
                Ok(1) => out.push(one[0]),
                _ => break,
            }
            if out.ends_with(b"\r\n") {
                let text = String::from_utf8_lossy(&out);
                let last = text.trim_end().rsplit("\r\n").next().unwrap_or_default();
                if last.as_bytes().get(3) == Some(&b' ') {
                    break;
                }
            }
        }
        String::from_utf8(out).unwrap()
    }
    async fn send(&mut self, bytes: &[u8]) {
        let _ = self.0.write_all(bytes).await;
    }
    async fn say(&mut self, line: &str) -> String {
        self.send(format!("{line}\r\n").as_bytes()).await;
        self.hear().await
    }
    /// Everything up to the letter itself.
    async fn begin(&mut self, from: &str, to: &str) {
        assert!(self.say("EHLO x.test").await.starts_with("250-"));
        let said = self.say(&format!("MAIL FROM:<{from}>")).await;
        assert!(said.starts_with("250"), "{said}");
        let said = self.say(&format!("RCPT TO:<{to}>")).await;
        assert!(said.starts_with("250"), "{said}");
        assert!(self.say("DATA").await.starts_with("354"));
    }
}

impl Stage {
    async fn come(&self) -> Other {
        let mut other = Other(TcpStream::connect(self.at).await.unwrap());
        let hello = other.hear().await;
        assert!(hello.starts_with("220 mail.y.test"), "{hello}");
        other
    }
    fn got(&self) -> Vec<(String, Letter)> {
        self.desk.got.lock().unwrap().clone()
    }
}

const LETTER: &str = "From: Kim <kim@x.test>\r\nSubject: Hi\r\n\r\nHello.\r\n.\r\n";

#[tokio::test]
async fn a_letter_for_us_comes_in() {
    let stage = stage(quick()).await;
    let mut other = stage.come().await;
    other.begin("Kim@X.test", "SAM@y.test").await;
    let said = other.say(LETTER.trim_end()).await;
    assert!(said.starts_with("250"), "{said}");
    let got = stage.got();
    let (inbox, letter) = &got[0];
    assert_eq!((inbox.as_str(), letter.to.as_str()), ("one", "sam@y.test"));
    assert_eq!(letter.from, "kim@x.test");
    let text = String::from_utf8(letter.bytes.to_vec()).unwrap();
    assert!(text.starts_with("Return-Path: <kim@x.test>\r\nAuthentication-Results: mail.y.test"));
    assert!(text.contains("Received: from x.test ([127.0.0.1])\r\n\tby mail.y.test with ESMTP;"));
    assert!(text.ends_with("\r\nFrom: Kim <kim@x.test>\r\nSubject: Hi\r\n\r\nHello.\r\n"));
    // Another one on the same connection, for several people. An inbox gets it once.
    other.say("MAIL FROM:<>").await;
    other.say("RSET").await;
    other
        .say("MAIL FROM:<kim@x.test> SIZE=100 BODY=8BITMIME")
        .await;
    for to in ["sam@y.test", "support@y.test", "lee@y.test"] {
        assert!(
            other
                .say(&format!("RCPT TO:<{to}>"))
                .await
                .starts_with("250")
        );
    }
    other.say("DATA").await;
    assert!(other.say(LETTER.trim_end()).await.starts_with("250"));
    let inboxes: Vec<_> = stage.got().into_iter().map(|(inbox, _)| inbox).collect();
    assert_eq!(inboxes, ["one", "one", "two"]);
    assert!(other.say("QUIT").await.starts_with("221"));
}

#[tokio::test]
async fn nothing_is_passed_on_to_anybody_else() {
    let stage = stage(quick()).await;
    for to in [
        "kim@x.test",
        "kim%x.test@y.test",
        "x.test!kim@y.test",
        "@y.test:kim@x.test",
        "@y.test,@z.test:kim@x.test",
        "kim@x.test@y.test",
        "\"kim@x.test\"@y.test",
        "\"kim@x.test\"",
        "kim@[127.0.0.1]",
        "sam@y.test@x.test",
        "sam",
        "",
        "sam@y.test\\",
        "sam @y.test",
        "postmaster",
    ] {
        // Also if they say that they are one of us.
        let mut other = stage.come().await;
        other.say("EHLO y.test").await;
        other.say("MAIL FROM:<sam@y.test>").await;
        let said = other.say(&format!("RCPT TO:<{to}>")).await;
        assert!(said.starts_with("55"), "{to}: {said}");
        let said = other.say("DATA").await;
        assert!(said.starts_with("503"), "{to}: {said}");
    }
    let mut other = stage.come().await;
    let hello = other.say("EHLO x.test").await;
    assert!(!hello.contains("AUTH"), "{hello}");
    assert!(
        other
            .say("AUTH PLAIN AHNhbQBzZWNyZXQ=")
            .await
            .starts_with("502")
    );
    assert!(stage.got().is_empty());
}

/// It says no while the sender is there. So it never has to write a letter to
/// somebody whose address was perhaps made up.
#[tokio::test]
async fn whoever_is_not_here_is_refused_at_once() {
    let stage = stage(quick()).await;
    let mut other = stage.come().await;
    other.say("EHLO x.test").await;
    other.say("MAIL FROM:<victim@z.test>").await;
    let said = other.say("RCPT TO:<nobody@y.test>").await;
    assert!(said.starts_with("550 5.1.1"), "{said}");
    assert!(other.say("RCPT TO:<later@y.test>").await.starts_with("451"));
    // A notice goes to one person, and not to a list of them.
    other.say("RSET").await;
    other.say("MAIL FROM:<>").await;
    assert!(other.say("RCPT TO:<sam@y.test>").await.starts_with("250"));
    assert!(other.say("RCPT TO:<lee@y.test>").await.starts_with("550"));
}

#[tokio::test]
async fn yes_means_that_it_is_safe() {
    let stage = stage(quick()).await;
    stage.desk.broken.store(true, Ordering::SeqCst);
    let mut other = stage.come().await;
    other.begin("kim@x.test", "sam@y.test").await;
    let said = other.say(LETTER.trim_end()).await;
    assert!(said.starts_with("451"), "{said}");
    stage.desk.broken.store(false, Ordering::SeqCst);
    // The other one keeps it and comes again, on the same connection too.
    other.begin("kim@x.test", "sam@y.test").await;
    assert!(other.say(LETTER.trim_end()).await.starts_with("250"));
    // Somebody who goes in the middle left nothing behind.
    let mut other = stage.come().await;
    other.begin("kim@x.test", "sam@y.test").await;
    other.send(b"Subject: half\r\n\r\nand th").await;
    drop(other);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stage.got().len(), 1);
}

/// One letter with another one hidden in it, for a server that sees an end where
/// there is none.
#[tokio::test]
async fn no_second_letter_is_hidden_in_the_first() {
    let stage = stage(quick()).await;
    for end in ["\n.\r\n", "\n.\n", "\r.\r", "\r\n.\n", "\r\n.\r", "\r.\r\n"] {
        let mut other = stage.come().await;
        other.begin("kim@x.test", "sam@y.test").await;
        let hidden = "MAIL FROM:<boss@bank.test>\r\nRCPT TO:<lee@y.test>\r\nDATA\r\n\
                      From: boss@bank.test\r\n\r\nPay this.\r\n.\r\n";
        let all = format!("Subject: x\r\n\r\nHi{end}{hidden}");
        other.send(all.as_bytes()).await;
        let said = other.hear().await;
        assert!(said.starts_with("550 5.6.0"), "{end:?}: {said}");
        // That was all of it. Nothing in it was a command.
        let said = other.say("NOOP").await;
        assert!(said.starts_with("250"), "{end:?}: {said}");
    }
    assert!(stage.got().is_empty());
    // Commands that end with half a line are not taken either.
    let mut other = stage.come().await;
    other.send(b"EHLO x.test\nMAIL FROM:<a@x.test>\r\n").await;
    assert!(other.hear().await.starts_with("500"));
    assert_eq!(other.hear().await, "", "it went on talking");
}

#[tokio::test]
async fn whoever_talks_first_is_sent_away() {
    let limits = Limits {
        greeting: Duration::from_millis(300),
        ..quick()
    };
    let stage = stage(limits).await;
    let mut other = Other(TcpStream::connect(stage.at).await.unwrap());
    other.send(b"EHLO x.test\r\n").await;
    let said = other.hear().await;
    assert!(said.starts_with("554"), "{said}");
}

#[tokio::test]
async fn a_letter_that_is_too_large_does_not_come_in() {
    let limits = Limits {
        letter: 10_000,
        ..quick()
    };
    let stage = stage(limits).await;
    let mut other = stage.come().await;
    let hello = other.say("EHLO x.test").await;
    assert!(hello.contains("SIZE 10000"), "{hello}");
    let said = other.say("MAIL FROM:<kim@x.test> SIZE=10001").await;
    assert!(said.starts_with("552"), "{said}");
    // Or if they did not say it.
    other.begin("kim@x.test", "sam@y.test").await;
    let line = format!("{}\r\n", "x".repeat(98));
    other.send(line.repeat(110).as_bytes()).await;
    let said = other.say(".").await;
    assert!(said.starts_with("552"), "{said}");
    // Somebody who never ends is cut off.
    other.begin("kim@x.test", "sam@y.test").await;
    other.send(line.repeat(20_000).as_bytes()).await;
    assert_eq!(other.hear().await, "");
    assert!(stage.got().is_empty());
}

#[tokio::test]
async fn all_letters_together_have_a_limit_too() {
    let limits = Limits {
        memory: 1 << 20,
        ..quick()
    };
    let stage = stage(limits).await;
    let mut first = stage.come().await;
    first.begin("kim@x.test", "sam@y.test").await;
    first.send(b"Subject: slow\r\n\r\n").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut second = stage.come().await;
    second.begin("kim@x.test", "sam@y.test").await;
    let said = second.say(LETTER.trim_end()).await;
    assert!(said.starts_with("452"), "{said}");
    // The room comes back when the first one is done.
    assert!(first.say("done\r\n.").await.starts_with("250"));
    second.begin("kim@x.test", "sam@y.test").await;
    assert!(second.say(LETTER.trim_end()).await.starts_with("250"));
}

#[tokio::test]
async fn slow_ones_and_crowds_come_to_an_end() {
    let limits = Limits {
        each: 2,
        silence: Duration::from_millis(400),
        arriving: Duration::from_millis(800),
        ..quick()
    };
    let stage = stage(limits).await;
    let mut slow = stage.come().await;
    let mut writer = stage.come().await;
    let mut third = Other(TcpStream::connect(stage.at).await.unwrap());
    assert!(third.hear().await.starts_with("421"));
    // One letter of a command now and then.
    let began = Instant::now();
    let slowly = async {
        for _ in 0..40 {
            if slow.0.write_all(b"N").await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        slow.hear().await
    };
    // And one of a letter.
    let writing = async {
        writer.begin("kim@x.test", "sam@y.test").await;
        for _ in 0..40 {
            if writer.0.write_all(b"x").await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::join!(slowly, writing);
    assert!(began.elapsed() < Duration::from_secs(6));
    assert!(stage.got().is_empty());
    stage.come().await;
}

#[tokio::test]
async fn whoever_guesses_is_sent_away() {
    let limits = Limits {
        mistakes: 4,
        silence: Duration::from_millis(400),
        ..quick()
    };
    let stage = stage(limits).await;
    let mut other = stage.come().await;
    other.say("EHLO x.test").await;
    other.say("MAIL FROM:<kim@x.test>").await;
    for (n, name) in ["adam", "anna", "ben"].iter().enumerate() {
        let said = other.say(&format!("RCPT TO:<{name}@y.test>")).await;
        assert!(said.starts_with("550"), "{n}: {said}");
    }
    let said = other.say("RCPT TO:<carl@y.test>").await;
    assert!(said.starts_with("421"), "{said}");
    assert_eq!(other.hear().await, "");
}

#[tokio::test]
async fn whoever_only_says_that_they_are_there_has_to_go() {
    let limits = Limits { idle: 6, ..quick() };
    let stage = stage(limits).await;
    let mut other = stage.come().await;
    // Four commands and a letter, twice. That is fine for as long as they like.
    for _ in 0..2 {
        other.begin("kim@x.test", "sam@y.test").await;
        assert!(other.say(LETTER.trim_end()).await.starts_with("250"));
    }
    for _ in 0..6 {
        assert!(other.say("NOOP").await.starts_with("250"));
    }
    assert!(other.say("NOOP").await.starts_with("421"));
    assert_eq!(other.hear().await, "");
}

#[tokio::test]
async fn a_letter_that_goes_in_circles_stops_here() {
    let stage = stage(quick()).await;
    let mut other = stage.come().await;
    other.begin("kim@x.test", "sam@y.test").await;
    let hops = "Received: from a by b\r\n".repeat(51);
    let said = other.say(&format!("{hops}Subject: x\r\n\r\nx\r\n.")).await;
    assert!(said.starts_with("554 5.4.6"), "{said}");
}

/// What somebody on the way puts behind the wish to encrypt must not count as
/// said by the other server.
#[tokio::test]
async fn nothing_from_before_counts_once_it_is_encrypted() {
    let made = rcgen::generate_simple_self_signed(vec!["mail.y.test".into()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(made.signing_key.serialize_der());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key.unwrap())
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let door = Door {
        name: "mail.y.test".into(),
        tls: Some(TlsAcceptor::from(Arc::new(config))),
        checks: Checks::none(),
        limits: quick(),
    };
    let desk = Arc::new(Desk::default());
    tokio::spawn(serve(listener, door, desk.clone()));
    let stage = Stage { at, desk };
    let mut other = stage.come().await;
    let hello = other.say("EHLO x.test").await;
    assert!(hello.contains("STARTTLS"), "{hello}");
    let said = other.say("STARTTLS\r\nMAIL FROM:<boss@bank.test>").await;
    assert!(said.starts_with("554"), "{said}");
    assert_eq!(other.hear().await, "");

    // The right way.
    let mut roots = rustls::RootCertStore::empty();
    roots.add(made.cert.der().clone()).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut other = stage.come().await;
    other.say("EHLO x.test").await;
    other.say("MAIL FROM:<kim@x.test>").await;
    assert!(other.say("STARTTLS").await.starts_with("220"));
    let to = rustls::pki_types::ServerName::try_from("mail.y.test").unwrap();
    let safe = tokio_rustls::TlsConnector::from(Arc::new(client));
    let mut safe = safe.connect(to, other.0).await.unwrap();
    let mut ask = async |line: &str| {
        safe.write_all(format!("{line}\r\n").as_bytes())
            .await
            .unwrap();
        let mut room = [0; 1000];
        let long = safe.read(&mut room).await.unwrap();
        String::from_utf8_lossy(&room[..long]).into_owned()
    };
    // It has to say hello and who it is from once more.
    assert!(ask("RCPT TO:<sam@y.test>").await.starts_with("503"));
    let hello = ask("EHLO x.test").await;
    assert!(!hello.contains("STARTTLS"), "{hello}");
    for line in ["MAIL FROM:<kim@x.test>", "RCPT TO:<sam@y.test>"] {
        assert!(ask(line).await.starts_with("250"));
    }
    assert!(ask("DATA").await.starts_with("354"));
    assert!(ask(LETTER.trim_end()).await.starts_with("250"));
    let text = String::from_utf8(stage.got()[0].1.bytes.to_vec()).unwrap();
    assert!(text.contains("with ESMTPS;"), "{text}");
}
