//! Talks to the server by hand, the way any mail program would.

use nbk_mail_testserver::{Abilities, Server};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

struct Client(BufReader<TcpStream>);

impl Client {
    async fn to(port: u16) -> Self {
        let mut it = Self(BufReader::new(
            TcpStream::connect(("127.0.0.1", port)).await.unwrap(),
        ));
        it.line().await;
        it
    }
    async fn line(&mut self) -> String {
        let mut line = String::new();
        self.0.read_line(&mut line).await.unwrap();
        line.trim_end().to_owned()
    }
    async fn say(&mut self, text: &str) {
        let text = format!("{text}\r\n");
        self.0.get_mut().write_all(text.as_bytes()).await.unwrap();
    }
    /// Says something over IMAP, and reads until the answer is complete.
    async fn ask(&mut self, text: &str) -> Vec<String> {
        self.say(&format!("a {text}")).await;
        let mut all = Vec::new();
        loop {
            all.push(self.line().await);
            if all.last().unwrap().starts_with("a ") {
                return all;
            }
        }
    }
    /// Says something over SMTP.
    async fn tell(&mut self, text: &str) -> String {
        self.say(text).await;
        loop {
            let line = self.line().await;
            if line.as_bytes().get(3) != Some(&b'-') {
                return line;
            }
        }
    }
}

async fn two_people() -> Server {
    let server = Server::start(Abilities::default()).await.unwrap();
    server.add("sam@example.test", "one");
    server.add("dana@example.test", "two");
    server
}

#[tokio::test]
async fn people_write_to_each_other_and_to_nobody_else() {
    let server = two_people().await;
    let mut reader = Client::to(server.imap).await;
    let refused = reader.ask("LOGIN dana@example.test wrong").await;
    assert!(refused[0].starts_with("a NO"));
    reader.ask("LOGIN dana@example.test two").await;
    reader.ask("SELECT INBOX").await;
    reader.say("a IDLE").await;
    assert_eq!(reader.line().await, "+ waiting");

    let mut sender = Client::to(server.smtp).await;
    let refused = sender.tell("MAIL FROM:<sam@example.test>").await;
    assert!(refused.starts_with("530"));
    // Base64 of "\0sam@example.test\0one".
    let sign_in = "AUTH PLAIN AHNhbUBleGFtcGxlLnRlc3QAb25l";
    assert!(sender.tell(sign_in).await.starts_with("235"));
    sender.tell("MAIL FROM:<sam@example.test>").await;
    let elsewhere = sender.tell("RCPT TO:<someone@example.com>").await;
    assert!(elsewhere.starts_with("550"));
    sender.tell("RCPT TO:<dana@example.test>").await;
    sender.tell("DATA").await;
    let done = sender.tell("Subject: Lunch\r\n\r\n..dots\r\n.").await;
    assert!(done.starts_with("250"));

    assert_eq!(reader.line().await, "* 1 EXISTS");
    reader.say("DONE").await;
    reader.line().await;
    let got = reader
        .ask("UID FETCH 1:* (FLAGS BODY.PEEK[HEADER.FIELDS (SUBJECT)] BODY.PEEK[])")
        .await;
    assert!(got[0].starts_with("* 1 FETCH (UID 1 FLAGS () BODY[HEADER.FIELDS (SUBJECT)] {18}"));
    assert!(got.contains(&".dots".to_owned()));
    let received = server.received();
    assert_eq!(received[0].to, ["dana@example.test"]);
    assert_eq!(received[0].text, "Subject: Lunch\r\n\r\n.dots\r\n");
}

#[tokio::test]
async fn moves_flags_and_renumbers() {
    let server = two_people().await;
    for n in 0..5 {
        let text = format!("Message-ID: <{n}@x>\r\nSubject: {n}\r\n\r\nhi");
        server.put("sam@example.test", "INBOX", 1_798_000_000 + n, &[], text);
    }
    let mut c = Client::to(server.imap).await;
    c.ask("LOGIN sam@example.test one").await;
    let open = c.ask("SELECT INBOX").await;
    assert!(open.contains(&"* 5 EXISTS".to_owned()));
    let moved = c.ask("UID MOVE 2,4 Archive").await;
    assert!(moved[0].contains("COPYUID") && moved[0].contains(" 2,4 1:2]"));
    assert_eq!(moved[1..3], ["* 4 EXPUNGE", "* 2 EXPUNGE"]);
    c.ask("UID STORE 1 +FLAGS.SILENT (\\Seen)").await;
    server.flag("sam@example.test", "INBOX", 3, "\\Flagged", true);
    let news = c.ask("NOOP").await;
    assert!(news.contains(&"* 2 FETCH (UID 3 FLAGS (\\Flagged))".to_owned()));
    let found = c.ask("UID SEARCH HEADER Message-ID <4@x>").await;
    assert_eq!(found[0], "* SEARCH 5");
    let found = c.ask("UID SEARCH RETURN (ALL) ALL").await;
    assert!(found[0].ends_with("COUNT 3 ALL 1,3,5"));
    let append = "APPEND Sent (\\Seen) \"24-Dec-2026 10:00:00 +0100\" {4+}\r\na: b";
    assert!(c.ask(append).await[0].contains("APPENDUID"));

    let before = c.ask("STATUS INBOX (UIDVALIDITY)").await;
    server.renumber("sam@example.test", "INBOX");
    assert_ne!(c.ask("STATUS INBOX (UIDVALIDITY)").await, before);
    let uids: Vec<_> = server.folder("sam@example.test", "INBOX");
    assert_eq!(uids.iter().map(|m| m.uid).collect::<Vec<_>>(), [1, 2, 3]);
}

/// Everything a client can see of a server, to compare it with itself later.
async fn seen(server: &Server) -> Vec<String> {
    let mut client = Client::to(server.imap).await;
    client.ask("LOGIN sam@example.test one").await;
    let mut all = client.ask("LIST \"\" *").await;
    for folder in ["INBOX", "Trash", "\"Boats & oars/2026\""] {
        let status = "(MESSAGES UIDNEXT UIDVALIDITY HIGHESTMODSEQ)";
        all.extend(client.ask(&format!("STATUS {folder} {status}")).await);
        client.ask(&format!("SELECT {folder}")).await;
        let what = "UID FETCH 1:* (UID FLAGS INTERNALDATE MODSEQ BODY.PEEK[])";
        client.say(&format!("a {what}")).await;
        loop {
            let line = client.line().await;
            let last = line.starts_with("a ");
            all.push(line);
            if last {
                break;
            }
        }
    }
    all
}

#[tokio::test]
async fn a_server_with_a_folder_is_the_same_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let open = || {
        Server::open(
            folder.path(),
            "mail.example.test",
            Abilities::default(),
            0,
            0,
        )
    };
    let server = open().await.unwrap();
    assert!(!server.has("sam@example.test"));
    server.add("Sam@example.test", "one");
    server.add("dana@example.test", "two");
    server.alias("team@example.test", "sam@example.test");
    server.add_folder("sam@example.test", "Boats & oars/2026");
    server.add_folder("sam@example.test", "Soon gone");
    let letter = "Subject: Oars\r\n\r\nTwo pairs, \u{e9} and all.\r\n";
    for (at, flags) in [
        (100, vec!["\\Seen"]),
        (200, vec![]),
        (300, vec!["\\Flagged"]),
    ] {
        server.put("sam@example.test", "INBOX", at, &flags, letter);
    }
    server.shift("sam@example.test", "INBOX", 1, "Boats & oars/2026");
    server.remove("sam@example.test", "INBOX", 2);
    server.flag("sam@example.test", "INBOX", 3, "\\Seen", true);
    // Over the wire as well: a folder goes, a letter comes.
    let mut client = Client::to(server.imap).await;
    client.ask("LOGIN sam@example.test one").await;
    client.ask("DELETE \"Soon gone\"").await;
    let mut sender = Client::to(server.smtp).await;
    sender.tell("AUTH PLAIN AHNhbUBleGFtcGxlLnRlc3QAb25l").await;
    sender.tell("MAIL FROM:<sam@example.test>").await;
    sender.tell("RCPT TO:<team@example.test>").await;
    sender.tell("DATA").await;
    let done = sender.tell("Subject: Me again\r\n\r\nHello\r\n.").await;
    assert!(done.starts_with("250"));

    let before = seen(&server).await;
    assert!(
        before.iter().any(|line| line == "Subject: Me again"),
        "{before:?}"
    );
    assert!(before.iter().all(|line| !line.contains("Soon gone")));
    // Stopped without a chance to tidy up.
    drop(server);
    let server = open().await.unwrap();
    assert!(server.has("SAM@example.test"));
    assert_eq!(seen(&server).await, before);
    // Numbers go on where they were.
    let next = server.put(
        "sam@example.test",
        "INBOX",
        400,
        &[],
        "Subject: Next\r\n\r\n",
    );
    assert_eq!(next, 5);
    // Three of the letters were the same, and are kept once.
    let letters = std::fs::read_dir(folder.path().join("letters")).unwrap();
    assert_eq!(letters.count(), 3);
}

#[tokio::test]
async fn a_server_that_lost_mail_does_not_start() {
    let folder = tempfile::tempdir().unwrap();
    let open = || {
        Server::open(
            folder.path(),
            "mail.example.test",
            Abilities::default(),
            0,
            0,
        )
    };
    let server = open().await.unwrap();
    server.add("sam@example.test", "one");
    server.put(
        "sam@example.test",
        "INBOX",
        100,
        &[],
        "Subject: Oars\r\n\r\n",
    );
    drop(server);
    let one = |inside: &str| {
        let mut all = std::fs::read_dir(folder.path().join(inside)).unwrap();
        all.next().unwrap().unwrap().path()
    };
    for file in [
        one("letters"),
        one("folders"),
        folder.path().join("server.json"),
    ] {
        let aside = folder.path().join("aside");
        std::fs::rename(&file, &aside).unwrap();
        assert!(
            open().await.is_err(),
            "it started without {}",
            file.display()
        );
        std::fs::rename(&aside, &file).unwrap();
    }
    assert!(open().await.is_ok());
}
