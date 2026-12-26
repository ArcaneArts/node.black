//! An inbox against mail servers that run in this test.

mod bringing;
mod contract;
mod life;
mod own;
mod screens;
mod sending;
mod sorting;
mod strangers;
mod syncing;
mod writing;

use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_mail::{Mail, Reader};
use nbk_mail_testserver::{Abilities, Server};
use std::sync::Arc;
use std::time::Duration;

const SAM: &str = "sam@example.test";
const DANA: &str = "dana@example.test";

fn driver() -> Mail {
    let short = Duration::from_millis(400);
    Mail::new(Reader::Here).hurried(short, Duration::from_secs(2), Duration::from_secs(20))
}

/// A server with two people, and an inbox for Sam that is not connected yet.
struct Case {
    server: Server,
    rig: Rig,
}

impl Case {
    async fn new(abilities: Abilities) -> Self {
        let server = Server::start(abilities).await.unwrap();
        server.add(SAM, "one");
        server.add(DANA, "two");
        let rig = Rig::create(Arc::new(driver()), "inbox", Value::Null).await;
        let rig = rig.unwrap();
        rig.give("sam", Some(Level::Admin));
        Self { server, rig }
    }

    /// Connected, and everything there is was fetched.
    async fn connected(abilities: Abilities) -> Self {
        let it = Self::new(abilities).await;
        it.connect().await.unwrap();
        it.sync().await;
        it
    }

    fn sign_in(&self, password: &str) -> Value {
        json!({
            "address": SAM, "password": password, "name": "Sam",
            "imap_host": "127.0.0.1", "imap_port": self.server.imap, "imap_tls": "never",
            "smtp_host": "127.0.0.1", "smtp_port": self.server.smtp, "smtp_tls": "later",
        })
    }

    async fn connect(&self) -> Result<Value> {
        let input = self.sign_in("one");
        self.rig.act(Level::Admin, "connect", None, input).await
    }

    /// Lets the sync run until it has nothing more to do.
    async fn sync(&self) {
        for _ in 0..50 {
            self.rig.run("sync").await.unwrap();
            if self
                .rig
                .wakes()
                .get("sync")
                .is_none_or(|at| *at > self.rig.now())
            {
                return;
            }
        }
        panic!("the sync never ends");
    }

    /// Puts a message in Sam's account, as if it had just come in.
    fn comes(&self, folder: &str, message: &str) -> u32 {
        let before: usize = self
            .server
            .folders(SAM)
            .iter()
            .map(|f| self.server.folder(SAM, f).len())
            .sum();
        let at = self.rig.now() / 1000 - 60 + before as i64;
        self.server.put(SAM, folder, at, &[], message)
    }

    async fn act(&self, action: &str, on: &str, input: Value) -> Value {
        let on = Some(on).filter(|o| !o.is_empty());
        let done = self.rig.act(Level::Write, action, on, input).await;
        done.unwrap_or_else(|e| panic!("{action}: {e}"))
    }

    /// The conversation with this subject.
    fn thread(&self, subject: &str) -> Record {
        let all = self.rig.records("thread");
        let found: Vec<_> = all
            .iter()
            .filter(|t| t.text("subject") == subject)
            .collect();
        assert_eq!(found.len(), 1, "{subject}: {all:#?}");
        found[0].clone()
    }

    fn message(&self, start: &str) -> Record {
        let all = self.rig.records("message");
        let found = all.iter().find(|m| m.text("start").starts_with(start));
        found
            .unwrap_or_else(|| panic!("no {start}: {all:#?}"))
            .clone()
    }

    fn subjects(&self, folder: &str) -> Vec<String> {
        let all = self.server.folder(SAM, folder);
        let subject = |text: &str| {
            let line = text.lines().find_map(|l| l.strip_prefix("Subject: "));
            line.unwrap_or_default().to_owned()
        };
        all.iter().map(|m| subject(&m.text)).collect()
    }

    /// Nothing may be different between here and the server.
    fn in_step(&self) {
        let messages = self.rig.records("message");
        for folder in self.server.folders(SAM) {
            for there in self.server.folder(SAM, &folder) {
                let id = there
                    .text
                    .lines()
                    .find_map(|l| l.strip_prefix("Message-ID: <"));
                let id = id.unwrap().trim_end_matches('>');
                let here = messages.iter().find(|m| m.text("mid") == id);
                let here = here.unwrap_or_else(|| panic!("{id} is not here"));
                let seen = there.flags.contains(&"\\Seen".to_owned());
                assert_eq!(here.yes("unread"), !seen, "{folder} {id}");
                let star = there.flags.contains(&"\\Flagged".to_owned());
                assert_eq!(here.yes("starred"), star, "{folder} {id}");
                let folders = here.texts("folders");
                let name = match folder.as_str() {
                    "INBOX" => "inbox".to_owned(),
                    "Junk" => "spam".to_owned(),
                    other => other.to_lowercase(),
                };
                let records = self.rig.records("folder");
                let known = records.iter().find(|f| f.text("path") == folder);
                let known = known.map_or(name, |f| f.id.clone());
                assert!(
                    folders.contains(&known.as_str()),
                    "{folder} {id}: {folders:?}"
                );
            }
        }
        for here in &messages {
            let count = here.texts("folders").len();
            let mid = here.text("mid");
            let folders = self.server.folders(SAM);
            let there = folders.iter().map(|f| {
                let all = self.server.folder(SAM, f);
                let has = |m: &&nbk_mail_testserver::Seen| {
                    m.text.contains(&format!("Message-ID: <{mid}>\r\n"))
                };
                all.iter().filter(has).count()
            });
            assert_eq!(there.sum::<usize>(), count, "{mid}: {here:#?}");
        }
    }
}

/// A plain message. `answers` is the ID of the one before it.
fn mail(id: &str, from: &str, subject: &str, answers: &str, text: &str) -> String {
    let answers = match answers {
        "" => String::new(),
        id => format!("In-Reply-To: <{id}>\r\nReferences: <{id}>\r\n"),
    };
    format!(
        "{answers}From: {from}\r\nTo: {SAM}\r\nDate: Thu, 24 Dec 2026 10:00:00 +0000\r\n\
         Message-ID: <{id}>\r\nSubject: {subject}\r\n\r\n{text}\r\n"
    )
}
