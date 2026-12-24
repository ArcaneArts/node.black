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
