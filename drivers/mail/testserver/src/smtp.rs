//! The SMTP side. Only somebody who signed in can send, and only to addresses
//! this server has.

use crate::Shared;
use crate::state::Received;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jiff::{Timestamp, tz::TimeZone};
use std::io::{ErrorKind, Result};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

pub(crate) async fn serve(client: TcpStream, shared: Arc<Shared>) {
    let _ = client.set_nodelay(true);
    let (from, to) = client.into_split();
    let mut session = Session {
        from: BufReader::new(from),
        to,
        shared,
        who: None,
        sender: None,
        recipients: Vec::new(),
    };
    let _ = session.run().await;
}

struct Session {
    from: BufReader<OwnedReadHalf>,
    to: OwnedWriteHalf,
    shared: Arc<Shared>,
    who: Option<String>,
    sender: Option<String>,
    recipients: Vec<String>,
}

/// Reads who somebody says they are, from what they sent to sign in.
pub(crate) fn who(how: &str, said: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(said).ok()?;
    match how.to_uppercase().as_str() {
        "PLAIN" => {
            let mut parts = text.split('\0').skip(1);
            Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
        }
        "XOAUTH2" => {
            let mut parts = text.split('\u{1}');
            let user = parts.next()?.strip_prefix("user=")?;
            let key = parts.next()?.strip_prefix("auth=Bearer ")?;
            Some((user.to_owned(), key.to_owned()))
        }
        _ => None,
    }
}

fn address(rest: &str) -> String {
    let inside = rest.split_once('<').and_then(|(_, r)| r.split_once('>'));
    inside.map(|(a, _)| a.to_lowercase()).unwrap_or_default()
}

impl Session {
    async fn say(&mut self, text: &str) -> Result<()> {
        self.to.write_all(text.as_bytes()).await?;
        self.to.write_all(b"\r\n").await
    }

    async fn line(&mut self) -> Result<Vec<u8>> {
        let mut line = Vec::new();
        if self.from.read_until(b'\n', &mut line).await? == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(line)
    }

    async fn text(&mut self) -> Result<String> {
        let line = self.line().await?;
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    }

    async fn run(&mut self) -> Result<()> {
        let name = self.shared.name.clone();
        self.say(&format!("220 {name}")).await?;
        loop {
            let line = self.text().await?;
            let slow = self.shared.look().faults.slow;
            tokio::time::sleep(slow).await;
            let (verb, rest) = line.split_once(' ').unwrap_or((&line, ""));
            match verb.to_uppercase().as_str() {
                "EHLO" => {
                    let auth = match self.shared.look().abilities.plain {
                        true => "PLAIN LOGIN XOAUTH2",
                        false => "LOGIN",
                    };
                    self.say(&format!("250-{name}")).await?;
                    self.say("250-SIZE 52428800").await?;
                    self.say("250-8BITMIME").await?;
                    self.say("250-STARTTLS").await?;
                    self.say(&format!("250 AUTH {auth}")).await?;
                }
                "HELO" | "NOOP" => self.say("250 ok").await?,
                "STARTTLS" => self.say("220 go ahead").await?,
                "RSET" => {
                    (self.sender, self.recipients) = (None, Vec::new());
                    self.say("250 ok").await?;
                }
                "QUIT" => return self.say("221 bye").await,
                "AUTH" => self.sign_in(rest).await?,
                _ if self.who.is_none() => self.say("530 5.7.0 sign in first").await?,
                "MAIL" => {
                    self.sender = Some(address(rest));
                    self.recipients.clear();
                    self.say("250 ok").await?;
                }
                "RCPT" => {
                    let to = address(rest);
                    let answer = self.recipient(&to);
                    if answer.starts_with("250") {
                        self.recipients.push(to);
                    }
                    self.say(&answer).await?;
                }
                "DATA" if self.recipients.is_empty() => self.say("503 5.5.1 to whom?").await?,
                "DATA" => self.data().await?,
                _ => self.say("500 5.5.1 what?").await?,
            }
        }
    }

    async fn sign_in(&mut self, rest: &str) -> Result<()> {
        let (how, first) = rest.split_once(' ').unwrap_or((rest, ""));
        let decode = |text: &str| STANDARD.decode(text.trim()).unwrap_or_default();
        let said = if how.eq_ignore_ascii_case("LOGIN") {
            self.say("334 VXNlcm5hbWU6").await?;
            let user = decode(&self.text().await?);
            self.say("334 UGFzc3dvcmQ6").await?;
            let password = decode(&self.text().await?);
            let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
            Some((text(user), text(password)))
        } else {
            let first = if first.is_empty() {
                self.say("334 ").await?;
                self.text().await?
            } else {
                first.to_owned()
            };
            who(how, &decode(&first))
        };
        let right = said.filter(|(user, password)| {
            let state = self.shared.look();
            let account = state.accounts.get(&user.to_lowercase());
            account.is_some_and(|a| a.password == *password)
        });
        match right {
            Some((user, _)) => {
                self.who = Some(user.to_lowercase());
                self.say("235 2.7.0 welcome").await
            }
            None => self.say("535 5.7.8 wrong password").await,
        }
    }

    fn recipient(&self, to: &str) -> String {
        let state = self.shared.look();
        if let Some(answer) = state.faults.refuse_recipient {
            return answer.to_owned();
        }
        let to = state.aliases.get(to).map_or(to, String::as_str);
        match state.accounts.contains_key(to) {
            true => "250 ok".to_owned(),
            // Never pass anything on to somebody else's server.
            false => "550 5.1.1 there is nobody here with that address".to_owned(),
        }
    }

    async fn data(&mut self) -> Result<()> {
        self.say("354 go ahead").await?;
        let mut message = Vec::new();
        loop {
            let line = self.line().await?;
            if line == b".\r\n" || line == b".\n" {
                break;
            }
            message.extend(line.strip_prefix(b".").unwrap_or(&line));
            if std::mem::take(&mut self.shared.look().faults.hang_up_in_message) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
        }
        let refuse = self.shared.look().faults.refuse_message;
        if let Some(answer) = refuse {
            return self.say(answer).await;
        }
        let (by, from) = (
            self.who.clone().unwrap_or_default(),
            self.sender.take().unwrap_or_default(),
        );
        let to = std::mem::take(&mut self.recipients);
        let now = Timestamp::now();
        let name = &self.shared.name;
        let hang_up = self.shared.change(|s| {
            let stamp = now.to_zoned_datetime(TimeZone::UTC);
            let stamp = stamp.strftime("%a, %d %b %Y %H:%M:%S %z");
            let mut arrived =
                format!("Return-Path: <{from}>\r\nReceived: by {name}; {stamp}\r\n").into_bytes();
            arrived.extend(&message);
            for one in &to {
                let one = s.aliases.get(one).unwrap_or(one).clone();
                s.put(&one, "INBOX", now.as_second(), &[], arrived.clone().into());
            }
            if s.abilities.files_sent {
                let sent = match s.abilities.gmail {
                    true => "[Gmail]/Sent Mail",
                    false => "Sent",
                };
                let copy = message.clone().into();
                s.put(&by, sent, now.as_second(), &["\\Seen"], copy);
            }
            s.received.push(Received {
                by,
                from,
                to,
                text: String::from_utf8_lossy(&message).into_owned(),
            });
            std::mem::take(&mut s.faults.take_and_hang_up)
        });
        if hang_up {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        let slow = self.shared.look().faults.slow_to_say_taken;
        tokio::time::sleep(slow).await;
        self.say("250 2.0.0 taken").await
    }
}
