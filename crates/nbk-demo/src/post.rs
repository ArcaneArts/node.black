//! The mail server of Tidewater, on this computer. It has everybody's account
//! and everybody they write with, so a letter arrives and an answer to Greta
//! goes somewhere. It has no way to reach anybody else.

use crate::letter::{self, Letter, address};
use crate::parts::mail::{HELLO, LETTERS, PAGES, enclosed};
use crate::when::When;
use crate::{Error, MAIL_PASSWORD, Result};
use nbk_mail_testserver::{Abilities, Server};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

/// Where it listens, if nobody else does: the ports after the one of the demo.
const PORTS: (u16, u16) = (4749, 4750);

/// It runs until this is dropped.
pub(crate) struct Post {
    server: Server,
}

impl Post {
    /// Starts it, with the mail that is in this folder. An inbox remembers the
    /// ports, so once there are any they have to stay the same.
    pub async fn open(folder: &Path, ports: Option<(u16, u16)>) -> Result<Self> {
        let open = async |(imap, smtp)| {
            let name = "mail.tidewater.example";
            Server::open(folder, name, Abilities::default(), imap, smtp).await
        };
        let mut server = open(ports.unwrap_or(PORTS)).await;
        let taken = |e: &std::io::Error| e.kind() == ErrorKind::AddrInUse;
        if ports.is_none() && server.as_ref().is_err_and(taken) {
            server = open((0, 0)).await;
        }
        let server = server.map_err(|why| Error::Io {
            at: folder.to_owned(),
            why,
        })?;
        Ok(Self { server })
    }

    /// The ports for reading and for sending.
    pub fn ports(&self) -> (u16, u16) {
        (self.server.imap, self.server.smtp)
    }

    /// Puts three weeks of mail in it, unless that was done before.
    pub fn deliver(&self, when: &When) {
        if self.server.has("support@tidewater.example") {
            return;
        }
        let page = |name: &str| {
            let found = PAGES.iter().find(|(known, _)| *known == name);
            found.map(|(_, page)| when.fill(page)).unwrap_or_default()
        };
        let mut letters: Vec<Letter> = LETTERS
            .iter()
            .flat_map(|text| letter::read(when, text))
            .collect();
        letters.sort_by_key(|letter| letter.at);
        for letter in &mut letters {
            letter.files = enclosed(letter, when);
        }
        // Everybody who is named anywhere has an account, or mail to them would
        // be refused.
        let people: BTreeSet<_> = letters.iter().flat_map(Letter::everybody).collect();
        for person in &people {
            self.server.add(person, MAIL_PASSWORD);
        }
        // And whoever wrote to the new boat, so that an answer goes somewhere. What
        // comes to the boat itself never passes here.
        for letter in letter::read(when, HELLO) {
            self.server.add(address(&letter.from), MAIL_PASSWORD);
        }
        for (other, person) in [("press", "dana"), ("rows", "support")] {
            let at = |name: &str| format!("{name}@tidewater.example");
            self.server.alias(&at(other), &at(person));
        }
        for letter in &letters {
            let (raw, at) = (letter.raw(page), letter.at / 1000);
            let from = address(&letter.from);
            self.server.put(from, "Sent", at, &["\\Seen"], raw.clone());
            let mut flags = Vec::new();
            if !letter.is("new") {
                flags.push("\\Seen");
            }
            if letter.is("star") {
                flags.push("\\Flagged");
            }
            let folder = if letter.is("spam") { "Junk" } else { "INBOX" };
            for person in letter.everybody().filter(|person| person != from) {
                self.server.put(&person, folder, at, &flags, raw.clone());
            }
        }
    }
}
