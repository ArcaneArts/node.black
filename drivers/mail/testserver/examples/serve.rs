//! Runs the mail server on its own, to try things with.
//!
//!   cargo run -p nbk-mail-testserver --example serve -- sam@tidewater.example dana@tidewater.example
//!
//! Every address has the password `one two buckle`. IMAP and SMTP have no
//! encryption, and only this computer can reach them. With a folder, as in
//! `/tmp/post 1143 1587 sam@…`, it keeps its mail there, and with two ports it
//! uses those. A line such as `sam@tidewater.example The jetty` brings that
//! address a letter with that subject. What is sent is told.

use nbk_mail_testserver::{Abilities, Server};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};

const PASSWORD: &str = "one two buckle";

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let is_port = |a: &&String| a.parse::<u16>().is_ok();
    let mut ports = all.iter().filter(is_port).filter_map(|a| a.parse().ok());
    let (imap, smtp) = (ports.next().unwrap_or(0), ports.next().unwrap_or(0));
    let folder = all.iter().find(|a| !a.contains('@') && !is_port(a));
    let able = Abilities::default();
    let server = match folder {
        Some(folder) => {
            let name = "mail.tidewater.example";
            Server::open(Path::new(folder), name, able, imap, smtp).await?
        }
        None => Server::start_on(able, imap, smtp).await?,
    };
    for person in all.iter().filter(|a| a.contains('@') && !server.has(a)) {
        server.add(person, PASSWORD);
    }
    println!("imap {} smtp {}", server.imap, server.smtp);
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    // What was sent before a restart was told then.
    let (mut came, mut told) = (0, server.received().len());
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { return Ok(()) };
                let Some((to, subject)) = line.split_once(' ') else { continue };
                came += 1;
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                let letter = format!(
                    "From: Dana <dana@tidewater.example>\r\nTo: <{to}>\r\nSubject: {subject}\r\n\
                     Message-ID: <{}-{came}@tidewater.example>\r\n\r\n\
                     This is about {subject}.\r\n\r\nDana\r\n",
                    now.as_nanos(),
                );
                server.put(to, "INBOX", now.as_secs() as i64, &[], letter);
            }
            () = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
        for sent in server.received().iter().skip(told) {
            told += 1;
            let subject = sent.text.lines().find_map(|l| l.strip_prefix("Subject: "));
            println!(
                "sent to {}: {}",
                sent.to.join(", "),
                subject.unwrap_or_default()
            );
        }
    }
}
