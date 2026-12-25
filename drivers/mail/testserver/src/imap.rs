//! The IMAP side.

use crate::state::{Folder, Lie, Message, labelled};
use crate::words::{Piece, Word, in_set, short, words};
use crate::{Bytes, Shared, smtp};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jiff::{Timestamp, tz::TimeZone};
use std::collections::BTreeSet;
use std::io::{Error, ErrorKind, Result};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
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
        open: None,
    };
    // A client that hangs up is nothing to talk about.
    let _ = session.run().await;
}

struct Session {
    from: BufReader<OwnedReadHalf>,
    to: OwnedWriteHalf,
    shared: Arc<Shared>,
    who: Option<String>,
    open: Option<Open>,
}

/// The folder that is open, as the client knows it.
struct Open {
    folder: String,
    uids: Vec<u32>,
    modseq: u64,
    look_only: bool,
}

/// What the last line of an answer says.
struct End(&'static str, String);

fn ok(text: impl Into<String>) -> End {
    End("OK", text.into())
}
fn no(text: impl Into<String>) -> End {
    End("NO", text.into())
}
fn bad(text: impl Into<String>) -> End {
    End("BAD", text.into())
}

impl Session {
    async fn run(&mut self) -> Result<()> {
        let greeting = format!("* OK [{}] {}\r\n", self.can(), self.shared.name);
        self.say(&greeting).await?;
        loop {
            let Some((tag, name, rest)) = self.command().await? else {
                continue;
            };
            let slow = self.shared.look().faults.slow;
            tokio::time::sleep(slow).await;
            let End(how, text) = self.answer(&name, rest).await?;
            let cut = |s: &mut crate::state::State| {
                let now = s.faults.cut_after_doing == Some(name.trim_start_matches("UID "));
                now.then(|| s.faults.cut_after_doing.take()).is_some()
            };
            if cut(&mut self.shared.look()) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            self.say(&format!("{tag} {how} {text}\r\n")).await?;
            if name == "LOGOUT" {
                return Ok(());
            }
        }
    }

    async fn say(&mut self, text: &str) -> Result<()> {
        self.send(text.as_bytes()).await
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let left = {
            let mut state = self.shared.look();
            let left = state.faults.cut_after;
            if let Some(left) = &mut state.faults.cut_after {
                *left = left.saturating_sub(bytes.len());
            }
            left
        };
        if let Some(left) = left.filter(|left| *left < bytes.len()) {
            self.to.write_all(&bytes[..left]).await?;
            self.shared.look().faults.cut_after = None;
            return Err(ErrorKind::ConnectionAborted.into());
        }
        self.to.write_all(bytes).await
    }

    async fn line(&mut self) -> Result<Vec<u8>> {
        let mut line = Vec::new();
        let read = self.from.read_until(b'\n', &mut line).await?;
        if read == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        while line.last().is_some_and(|b| matches!(b, b'\r' | b'\n')) {
            line.pop();
        }
        Ok(line)
    }

    /// Reads a whole command: its tag, its name, and the rest.
    async fn command(&mut self) -> Result<Option<(String, String, Vec<Word>)>> {
        let mut pieces = Vec::new();
        loop {
            let mut line = self.line().await?;
            let length = literal(&line);
            if let Some((at, _, _)) = length {
                line.truncate(at);
            }
            pieces.push(Piece::Line(line));
            let Some((_, bytes, waits)) = length else {
                break;
            };
            if waits {
                self.say("+ go ahead\r\n").await?;
            }
            let mut literal = vec![0; bytes];
            self.from.read_exact(&mut literal).await?;
            pieces.push(Piece::Literal(literal));
        }
        let mut all = words(pieces).unwrap_or_default().into_iter();
        let (Some(tag), Some(name)) = (all.next(), all.next()) else {
            self.say("* BAD what?\r\n").await?;
            return Ok(None);
        };
        let mut name = name.upper();
        if name == "UID" {
            name = format!("UID {}", all.next().map(|w| w.upper()).unwrap_or_default());
        }
        let rest: Vec<_> = all.collect();
        let secret = matches!(name.as_str(), "LOGIN" | "AUTHENTICATE");
        let shown = match secret {
            true => name.clone(),
            false => format!("{name} {}", shown(&rest)).trim_end().to_owned(),
        };
        self.shared.look().asked.push(shown);
        Ok(Some((tag.text(), name, rest)))
    }

    fn can(&self) -> String {
        let a = &self.shared.look().abilities;
        let mut all = vec!["CAPABILITY IMAP4rev1"];
        let mut add = |yes: bool, name| yes.then(|| all.push(name));
        add(a.plain, "AUTH=PLAIN SASL-IR");
        add(!a.login, "LOGINDISABLED");
        add(a.idle, "IDLE");
        add(a.moves, "MOVE");
        add(a.uidplus, "UIDPLUS");
        add(a.condstore, "ENABLE CONDSTORE");
        add(a.esearch, "ESEARCH");
        add(a.special_use, "SPECIAL-USE");
        add(a.list_status, "LIST-EXTENDED LIST-STATUS");
        add(a.gmail, "X-GM-EXT-1");
        all.join(" ")
    }

    async fn answer(&mut self, name: &str, rest: Vec<Word>) -> Result<End> {
        let word = |i: usize| rest.get(i).map(Word::text).unwrap_or_default();
        match name {
            "CAPABILITY" => {
                let can = format!("* {}\r\n", self.can());
                self.say(&can).await?;
                return Ok(ok("done"));
            }
            "LOGOUT" => {
                self.say("* BYE\r\n").await?;
                return Ok(ok("bye"));
            }
            "ID" => {
                self.say("* ID NIL\r\n").await?;
                return Ok(ok("done"));
            }
            "NOOP" if self.who.is_none() => return Ok(ok("done")),
            "STARTTLS" => return Ok(ok("go ahead")),
            "LOGIN" => return Ok(self.sign_in(&word(0), &word(1))),
            "AUTHENTICATE" => return self.authenticate(&word(0), word(1)).await,
            _ => {}
        }
        let Some(who) = self.who.clone() else {
            return Ok(bad("sign in first"));
        };
        match name {
            "NOOP" | "CHECK" => {
                self.news().await?;
                Ok(ok("done"))
            }
            "ENABLE" => {
                self.say("* ENABLED CONDSTORE\r\n").await?;
                Ok(ok("done"))
            }
            "NAMESPACE" => {
                self.say("* NAMESPACE ((\"\" \"/\")) NIL NIL\r\n").await?;
                Ok(ok("done"))
            }
            "LIST" => self.list(&who, &rest).await,
            "STATUS" => {
                let Some(line) = self.status(&who, &word(0)) else {
                    return Ok(no("[NONEXISTENT] no such folder"));
                };
                self.say(&line).await?;
                Ok(ok("done"))
            }
            "SELECT" | "EXAMINE" => self.select(&who, &word(0), name == "EXAMINE").await,
            "CLOSE" | "UNSELECT" => {
                self.open = None;
                Ok(ok("done"))
            }
            "SUBSCRIBE" | "UNSUBSCRIBE" => Ok(ok("done")),
            "CREATE" => Ok(self.shared.change(|s| {
                s.validity += 1;
                let folder = Folder::new(None, s.validity);
                let Some(account) = s.accounts.get_mut(&who) else {
                    return no("who?");
                };
                if account.folders.contains_key(&word(0)) {
                    return no("[ALREADYEXISTS] there is one");
                }
                account.folders.insert(word(0), folder);
                ok("done")
            })),
            "DELETE" => Ok(self.shared.change(|s| {
                let account = s.accounts.get_mut(&who);
                match account.and_then(|a| a.folders.remove(&word(0))) {
                    Some(_) => ok("done"),
                    None => no("[NONEXISTENT] no such folder"),
                }
            })),
            "RENAME" => Ok(self.shared.change(|s| {
                let Some(account) = s.accounts.get_mut(&who) else {
                    return no("who?");
                };
                match account.folders.remove(&word(0)) {
                    Some(folder) => {
                        account.folders.insert(word(1), folder);
                        ok("done")
                    }
                    None => no("[NONEXISTENT] no such folder"),
                }
            })),
            "APPEND" => Ok(self.append(&who, &rest)),
            "IDLE" => self.idle().await,
            _ => self.in_folder(&who, name, &rest).await,
        }
    }

    fn sign_in(&mut self, who: &str, password: &str) -> End {
        let who = who.to_lowercase();
        let state = self.shared.look();
        let right = state.accounts.get(&who);
        if right.is_none_or(|a| a.password != password) {
            return no("[AUTHENTICATIONFAILED] wrong password");
        }
        drop(state);
        self.who = Some(who);
        ok(format!("[{}] welcome", self.can()))
    }

    async fn authenticate(&mut self, how: &str, first: String) -> Result<End> {
        let answer = if first.is_empty() {
            self.say("+ \r\n").await?;
            String::from_utf8_lossy(&self.line().await?).into_owned()
        } else {
            first
        };
        let said = STANDARD.decode(answer).unwrap_or_default();
        Ok(match smtp::who(how, &said) {
            Some((who, password)) => self.sign_in(&who, &password),
            None => no("[AUTHENTICATIONFAILED] cannot read that"),
        })
    }

    async fn list(&mut self, who: &str, rest: &[Word]) -> Result<End> {
        let status = rest.iter().any(|w| {
            let mut inside = w.list().iter();
            inside.any(|w| w.upper() == "STATUS")
        });
        let mut out = Vec::new();
        {
            let state = self.shared.look();
            let special = state.abilities.special_use || state.abilities.gmail;
            let account = state.accounts.get(who);
            for (name, folder) in account.into_iter().flat_map(|a| &a.folders) {
                let use_ = folder.special.filter(|_| special).unwrap_or_default();
                let line = format!("* LIST (\\HasNoChildren {use_}) \"/\" {}\r\n", quoted(name));
                out.push((name.clone(), line));
            }
        }
        for (name, line) in out {
            self.say(&line).await?;
            if status && let Some(line) = self.status(who, &name) {
                self.say(&line).await?;
            }
        }
        Ok(ok("done"))
    }

    fn status(&self, who: &str, name: &str) -> Option<String> {
        let state = self.shared.look();
        let folder = state.accounts.get(who)?.folders.get(name)?;
        let more = u32::from(state.faults.lie == Some(Lie::MoreThanThere)) * 1_000_000;
        let unseen = folder.messages.iter();
        let unseen = unseen.filter(|m| !m.flags.contains("\\Seen")).count();
        let mut line = format!(
            "* STATUS {} (MESSAGES {} UIDNEXT {} UIDVALIDITY {} UNSEEN {unseen}",
            quoted(name),
            folder.messages.len() as u32 + more,
            folder.next + more,
            folder.validity
        );
        if state.abilities.condstore {
            line += &format!(" HIGHESTMODSEQ {}", folder.modseq);
        }
        Some(line + ")\r\n")
    }

    async fn select(&mut self, who: &str, name: &str, look_only: bool) -> Result<End> {
        self.open = None;
        let (text, open) = {
            let state = self.shared.look();
            let Some(folder) = state.accounts.get(who).and_then(|a| a.folders.get(name)) else {
                return Ok(no("[NONEXISTENT] no such folder"));
            };
            let more = u32::from(state.faults.lie == Some(Lie::MoreThanThere)) * 1_000_000;
            let own = match state.abilities.keywords {
                true => " \\*",
                false => "",
            };
            let mut text = format!(
                "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                 * OK [PERMANENTFLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft{own})] ok\r\n\
                 * {} EXISTS\r\n* 0 RECENT\r\n\
                 * OK [UIDVALIDITY {}] ok\r\n* OK [UIDNEXT {}] ok\r\n",
                folder.messages.len() as u32 + more,
                folder.validity,
                folder.next + more
            );
            if state.abilities.condstore {
                text += &format!("* OK [HIGHESTMODSEQ {}] ok\r\n", folder.modseq);
            }
            let open = Open {
                folder: name.to_owned(),
                uids: folder.messages.iter().map(|m| m.uid).collect(),
                modseq: folder.modseq,
                look_only,
            };
            (text, open)
        };
        self.say(&text).await?;
        self.open = Some(open);
        Ok(ok(match look_only {
            true => "[READ-ONLY] done",
            false => "[READ-WRITE] done",
        }))
    }

    fn append(&mut self, who: &str, rest: &[Word]) -> End {
        let (Some(name), Some(Word::Text(bytes))) = (rest.first(), rest.last()) else {
            return bad("no message");
        };
        let middle = &rest[1..rest.len() - 1];
        let flags = middle.iter().find_map(|w| match w {
            Word::List(all) => Some(all.iter().map(Word::text).collect::<Vec<_>>()),
            _ => None,
        });
        let flags = flags.unwrap_or_default();
        let at = middle.iter().find_map(|w| match w {
            Word::Text(text) => read_date(&String::from_utf8_lossy(text)),
            _ => None,
        });
        let at = at.unwrap_or_else(|| Timestamp::now().as_second());
        self.shared.change(|s| {
            if s.faults.refuse_append {
                return no("not today");
            }
            let flags: Vec<_> = flags.iter().map(String::as_str).collect();
            let uid = s.put(who, &name.text(), at, &flags, Bytes::from(bytes.clone()));
            let place = match s.abilities.gmail {
                true => labelled(&name.text()).0,
                false => name.text(),
            };
            let validity = s.folder(who, &place).map(|f| f.validity);
            match validity {
                Some(validity) if s.abilities.uidplus => {
                    ok(format!("[APPENDUID {validity} {uid}] done"))
                }
                Some(_) => ok("done"),
                None => no("[TRYCREATE] no such folder"),
            }
        })
    }

    /// Says that there are more messages. Unlike the rest of the news, this may be
    /// said at any time.
    async fn mention(&mut self, who: &str) -> Result<()> {
        let Some(open) = self.open.as_mut() else {
            return Ok(());
        };
        let before = open.uids.len();
        {
            let state = self.shared.look();
            let account = state.accounts.get(who);
            let folder = account.and_then(|a| a.folders.get(&open.folder));
            let all = folder.map(|f| f.messages.as_slice()).unwrap_or_default();
            let known = open.uids.last().copied().unwrap_or_default();
            let new = all.iter().map(|m| m.uid).filter(|uid| *uid > known);
            open.uids.extend(new);
        }
        let now = open.uids.len();
        if now != before {
            self.say(&format!("* {now} EXISTS\r\n")).await?;
        }
        Ok(())
    }

    /// Tells the client what changed in the open folder since it last heard.
    async fn news(&mut self) -> Result<bool> {
        let Some((who, open)) = self.who.clone().zip(self.open.as_mut()) else {
            return Ok(false);
        };
        let mut text = String::new();
        {
            let state = self.shared.look();
            let folder = state
                .accounts
                .get(&who)
                .and_then(|a| a.folders.get(&open.folder));
            let Some(folder) = folder else {
                return Ok(false);
            };
            let there: BTreeSet<u32> = folder.messages.iter().map(|m| m.uid).collect();
            for at in (0..open.uids.len()).rev() {
                if !there.contains(&open.uids[at]) {
                    open.uids.remove(at);
                    text += &format!("* {} EXPUNGE\r\n", at + 1);
                }
            }
            let known = open.uids.last().copied().unwrap_or_default();
            let new = folder.messages.iter().filter(|m| m.uid > known);
            let before = open.uids.len();
            open.uids.extend(new.map(|m| m.uid));
            if open.uids.len() != before {
                text += &format!("* {} EXISTS\r\n", open.uids.len());
            }
            for (at, m) in folder.messages.iter().enumerate() {
                if m.modseq > open.modseq && m.uid <= known {
                    let flags = m.flags.iter().cloned().collect::<Vec<_>>().join(" ");
                    text += &format!("* {} FETCH (UID {} FLAGS ({flags}))\r\n", at + 1, m.uid);
                }
            }
            open.modseq = folder.modseq;
        }
        self.say(&text).await?;
        Ok(!text.is_empty())
    }

    async fn idle(&mut self) -> Result<End> {
        if !self.shared.look().abilities.idle {
            return Ok(bad("what?"));
        }
        self.say("+ waiting\r\n").await?;
        let mut news = self.shared.news();
        loop {
            news.borrow_and_update();
            self.news().await?;
            let mut done = Vec::new();
            tokio::select! {
                read = self.from.read_until(b'\n', &mut done) => {
                    return match read? {
                        0 => Err(ErrorKind::UnexpectedEof.into()),
                        _ => Ok(ok("done")),
                    };
                }
                changed = news.changed() => changed.map_err(Error::other)?,
            }
        }
    }

    /// Everything that needs an open folder.
    async fn in_folder(&mut self, who: &str, name: &str, rest: &[Word]) -> Result<End> {
        let word = |i: usize| rest.get(i).map(Word::text).unwrap_or_default();
        let (by_uid, name) = match name.strip_prefix("UID ") {
            Some(name) => (true, name),
            None => (false, name),
        };
        let Some(open) = &self.open else {
            return Ok(bad("open a folder first"));
        };
        let (folder, look_only) = (open.folder.clone(), open.look_only);
        let changes = matches!(name, "STORE" | "COPY" | "MOVE" | "EXPUNGE");
        if changes && look_only {
            return Ok(no("[READ-ONLY] you may only look"));
        }
        // What it answers about, it has to have mentioned.
        self.mention(who).await?;
        let Some(open) = &self.open else {
            return Ok(bad("open a folder first"));
        };
        // The numbers that a set stands for, of messages that are there.
        let chosen = |set: &str| -> Vec<u32> {
            let last = open.uids.last().copied().unwrap_or_default();
            let count = open.uids.len() as u32;
            let numbered = open.uids.iter().zip(1..);
            let mine = |(uid, n): &(&u32, u32)| match by_uid {
                true => in_set(set, **uid, last),
                false => in_set(set, *n, count),
            };
            numbered.filter(mine).map(|(uid, _)| *uid).collect()
        };
        match name {
            "FETCH" => {
                let mut uids = chosen(&word(0));
                let withheld = self.shared.look().faults.withholds.clone();
                uids.retain(|uid| !withheld.contains(uid));
                self.fetch(who, &folder, uids, &rest[1..], by_uid).await
            }
            "SEARCH" => {
                let text = self.search(who, &folder, rest);
                self.say(&text).await?;
                Ok(ok("done"))
            }
            "STORE" => {
                let uids = chosen(&word(0));
                let (how, values) = (word(1).to_uppercase(), rest.last().cloned());
                let values = values.map(|v| v.list().iter().map(Word::text).collect());
                let values: Vec<String> = values.unwrap_or_default();
                let labels = how.contains("X-GM-LABELS");
                self.shared.change(|s| {
                    let Some(folder) = s.folder(who, &folder) else {
                        return;
                    };
                    for uid in uids {
                        folder.change(uid, |m| {
                            let set = if labels { &mut m.labels } else { &mut m.flags };
                            let before = set.clone();
                            match how.as_bytes().first() {
                                Some(b'+') => set.extend(values.iter().cloned()),
                                Some(b'-') => set.retain(|f| !values.contains(f)),
                                _ => *set = values.iter().cloned().collect(),
                            }
                            before != *set
                        });
                    }
                });
                if !how.ends_with(".SILENT") {
                    self.news().await?;
                }
                Ok(ok("done"))
            }
            "COPY" | "MOVE" if name == "COPY" || self.shared.look().abilities.moves => {
                let (uids, to) = (chosen(&word(0)), word(1));
                let done = self.shared.change(|s| match name {
                    "MOVE" => s.shift(who, &folder, &uids, &to),
                    _ => copy(s.accounts.get_mut(who)?, &folder, &uids, &to),
                });
                let Some((validity, numbers)) = done else {
                    return Ok(no("[TRYCREATE] no such folder"));
                };
                let (old, new): (Vec<_>, Vec<_>) = numbers.into_iter().unzip();
                let code = match self.shared.look().abilities.uidplus && !old.is_empty() {
                    true => format!("[COPYUID {validity} {} {}] ", short(&old), short(&new)),
                    false => String::new(),
                };
                if name == "MOVE" {
                    self.say(&format!("* OK {code}moved\r\n")).await?;
                    self.news().await?;
                    return Ok(ok("done"));
                }
                Ok(ok(format!("{code}done")))
            }
            "EXPUNGE" => {
                if by_uid && !self.shared.look().abilities.uidplus {
                    return Ok(bad("what?"));
                }
                let uids = match by_uid {
                    true => chosen(&word(0)),
                    false => open.uids.clone(),
                };
                self.shared.change(|s| {
                    let Some(folder) = s.folder(who, &folder) else {
                        return;
                    };
                    let marked = folder.messages.iter();
                    let marked =
                        marked.filter(|m| m.flags.contains("\\Deleted") && uids.contains(&m.uid));
                    let marked: Vec<_> = marked.map(|m| m.uid).collect();
                    if !marked.is_empty() {
                        folder.remove(&marked);
                    }
                });
                self.news().await?;
                Ok(ok("done"))
            }
            _ => Ok(bad("what?")),
        }
    }

    fn search(&self, who: &str, folder: &str, rest: &[Word]) -> String {
        let mut rest = rest.iter().peekable();
        let mut brief = None;
        if rest.peek().is_some_and(|w| w.upper() == "RETURN") {
            rest.next();
            brief = rest.next();
        }
        let state = self.shared.look();
        let account = state.accounts.get(who);
        let Some(folder) = account.and_then(|a| a.folders.get(folder)) else {
            return String::new();
        };
        let last = folder.messages.last().map(|m| m.uid).unwrap_or_default();
        let mut tests: Vec<Test> = Vec::new();
        while let Some(word) = rest.next() {
            let mut next = || rest.next().map(Word::text).unwrap_or_default();
            match word.upper().as_str() {
                "UID" => {
                    let set = next();
                    tests.push(Box::new(move |m| in_set(&set, m.uid, last)));
                }
                "HEADER" => {
                    let (name, value) = (next().to_lowercase(), next().to_lowercase());
                    tests.push(Box::new(move |m| {
                        let text = String::from_utf8_lossy(&m.bytes.get()).to_lowercase();
                        let head = text.split("\r\n\r\n").next().unwrap_or_default();
                        let mut lines = head.lines();
                        lines.any(|l| l.starts_with(&format!("{name}:")) && l.contains(&value))
                    }));
                }
                "UNSEEN" => tests.push(Box::new(|m| !m.flags.contains("\\Seen"))),
                "DELETED" => tests.push(Box::new(|m| m.flags.contains("\\Deleted"))),
                _ => {}
            }
        }
        let all = folder.messages.iter();
        let found: Vec<u32> = all
            .filter(|m| tests.iter().all(|t| t(m)))
            .map(|m| m.uid)
            .collect();
        if brief.is_some() && state.abilities.esearch {
            let all = match found.is_empty() {
                true => String::new(),
                false => format!(" ALL {}", short(&found)),
            };
            return format!("* ESEARCH (TAG \"x\") UID COUNT {}{all}\r\n", found.len());
        }
        let found: Vec<_> = found.iter().map(|uid| format!(" {uid}")).collect();
        format!("* SEARCH{}\r\n", found.concat())
    }

    async fn fetch(
        &mut self,
        who: &str,
        folder: &str,
        uids: Vec<u32>,
        rest: &[Word],
        by_uid: bool,
    ) -> Result<End> {
        let items: Vec<String> = rest
            .first()
            .map(|w| w.list().iter().map(Word::text).collect())
            .unwrap_or_default();
        let since = rest.get(1).and_then(|w| match w.list() {
            [how, n] if how.upper() == "CHANGEDSINCE" => n.text().parse::<u64>().ok(),
            _ => None,
        });
        let lie = self.shared.look().faults.lie;
        if let Some(lie) = lie {
            self.lie(lie).await?;
        }
        // A few at a time, so that a large folder does not hold everybody up.
        for uids in uids.chunks(500) {
            let found: Vec<(usize, Message)> = {
                let state = self.shared.look();
                let account = state.accounts.get(who);
                let folder = account.and_then(|a| a.folders.get(folder));
                let all = folder.map(|f| f.messages.as_slice()).unwrap_or_default();
                let find = |uid: &u32| {
                    let at = all.binary_search_by_key(uid, |m| m.uid).ok()?;
                    Some((at + 1, all[at].clone()))
                };
                let changed = |m: &Message| since.is_none_or(|n| m.modseq > n);
                let found = uids.iter().filter_map(find);
                found.filter(|(_, m)| changed(m)).collect()
            };
            for (n, m) in found {
                let mut out = format!("* {n} FETCH (").into_bytes();
                let mut first = true;
                let mut put = |name: &str, value: &[u8]| {
                    if !std::mem::take(&mut first) {
                        out.push(b' ');
                    }
                    out.extend(name.as_bytes());
                    out.push(b' ');
                    out.extend(value);
                };
                if by_uid && !items.iter().any(|i| i.eq_ignore_ascii_case("UID")) {
                    put("UID", m.uid.to_string().as_bytes());
                }
                for item in &items {
                    let plain = |f: &BTreeSet<String>| {
                        let all: Vec<_> = f.iter().cloned().collect();
                        format!("({})", all.join(" "))
                    };
                    match item.to_uppercase().as_str() {
                        "UID" => put("UID", m.uid.to_string().as_bytes()),
                        "FLAGS" => put("FLAGS", plain(&m.flags).as_bytes()),
                        "MODSEQ" => put("MODSEQ", format!("({})", m.modseq).as_bytes()),
                        "INTERNALDATE" => {
                            put("INTERNALDATE", quoted(&write_date(m.at)).as_bytes());
                        }
                        "RFC822.SIZE" => {
                            let size = m.bytes.get().len().to_string();
                            put("RFC822.SIZE", size.as_bytes());
                        }
                        "X-GM-LABELS" => {
                            let all: Vec<_> = m.labels.iter().map(|l| quoted(l)).collect();
                            put("X-GM-LABELS", format!("({})", all.join(" ")).as_bytes());
                        }
                        "X-GM-MSGID" => put("X-GM-MSGID", m.uid.to_string().as_bytes()),
                        upper if upper.starts_with("BODY") => {
                            let name = item.replacen(".PEEK", "", 1).replacen(".peek", "", 1);
                            let bytes = section(&m.bytes.get(), upper);
                            let size = match lie {
                                Some(Lie::HugeMessage) => 4_000_000_000_000_000_000,
                                _ => bytes.len() as u64,
                            };
                            let mut value = format!("{{{size}}}\r\n").into_bytes();
                            value.extend(bytes);
                            put(&name, &value);
                        }
                        _ => {}
                    }
                }
                out.extend(b")\r\n");
                self.send(&out).await?;
            }
        }
        Ok(ok("done"))
    }

    async fn lie(&mut self, lie: Lie) -> Result<()> {
        match lie {
            Lie::HugeMessage | Lie::MoreThanThere => Ok(()),
            Lie::Unasked => {
                self.say("* 0 FETCH (UID 0 FLAGS (\\Seen))\r\n").await?;
                self.say("* 9 FETCH (UID 4294967295 FLAGS (\\Deleted))\r\n")
                    .await?;
                self.say("* 7 EXPUNGE\r\n* 99999999999999 EXISTS\r\n").await
            }
            Lie::Nonsense => {
                self.send(b"* \x00\xff))) ((\r\nwhat\r\n* FETCH\r\n* 1 FETCH (UID\r\n\r\n")
                    .await
            }
            Lie::Nesting => {
                let deep = "(".repeat(1_000_000);
                self.say(&format!("* 1 FETCH {deep}\r\n")).await
            }
            Lie::EmptyLines => {
                let more = b"\r\n".repeat(1 << 16);
                loop {
                    self.to.write_all(&more).await?;
                }
            }
            Lie::EndlessLine => {
                let more = vec![b'a'; 1 << 20];
                for _ in 0..2_000 {
                    self.to.write_all(&more).await?;
                }
                self.say("\r\n").await
            }
        }
    }
}

type Numbers = (u32, Vec<(u32, u32)>);
/// One part of a search.
type Test = Box<dyn Fn(&Message) -> bool>;

fn copy(
    account: &mut crate::state::Account,
    from: &str,
    uids: &[u32],
    to: &str,
) -> Option<Numbers> {
    let all = account.folders.get(from)?.messages.iter();
    let copies: Vec<_> = all.filter(|m| uids.contains(&m.uid)).cloned().collect();
    let target = account.folders.get_mut(to)?;
    let numbers = copies.into_iter().map(|m| (m.uid, target.add(m))).collect();
    Some((target.validity, numbers))
}

/// The part of a message that `BODY[...]` asks for.
fn section(message: &[u8], item: &str) -> Vec<u8> {
    let end = message.windows(4).position(|w| w == b"\r\n\r\n");
    let head = &message[..end.map_or(message.len(), |at| at + 2)];
    let inside = item
        .split_once('[')
        .map(|(_, rest)| rest.trim_end_matches(']'));
    let inside = inside.unwrap_or_default();
    if inside.is_empty() {
        return message.to_vec();
    }
    let mut out = Vec::new();
    if let Some((_, names)) = inside.split_once('(') {
        let names: Vec<_> = names.trim_end_matches(')').split(' ').collect();
        let mut keep = false;
        for line in head.split_inclusive(|b| *b == b'\n') {
            if !line.starts_with(b" ") && !line.starts_with(b"\t") {
                let name = line.split(|b| *b == b':').next().unwrap_or_default();
                let name = String::from_utf8_lossy(name).to_uppercase();
                keep = names.contains(&name.as_str());
            }
            if keep {
                out.extend(line);
            }
        }
    } else if inside == "TEXT" {
        return end.map(|at| message[at + 4..].to_vec()).unwrap_or_default();
    } else {
        out.extend(head);
    }
    out.extend(b"\r\n");
    out
}

/// Where a literal starts at the end of a line, how long it is, and whether the
/// client waits to be asked for it.
fn literal(line: &[u8]) -> Option<(usize, usize, bool)> {
    let inside = line.strip_suffix(b"}")?;
    let at = inside.iter().rposition(|b| *b == b'{')?;
    let size = std::str::from_utf8(&inside[at + 1..]).ok()?;
    let (size, waits) = match size.strip_suffix('+') {
        Some(size) => (size, false),
        None => (size, true),
    };
    let size = size.parse().ok().filter(|n| *n <= 256 << 20)?;
    Some((at, size, waits))
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn shown(words: &[Word]) -> String {
    let one = |w: &Word| match w {
        Word::Atom(text) => text.clone(),
        Word::Text(bytes) if bytes.len() > 200 => format!("<{} bytes>", bytes.len()),
        Word::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        Word::List(all) => format!("({})", shown(all)),
    };
    words.iter().map(one).collect::<Vec<_>>().join(" ")
}

fn write_date(at: i64) -> String {
    let at = Timestamp::from_second(at).unwrap_or(Timestamp::UNIX_EPOCH);
    let at = at.to_zoned_datetime(TimeZone::UTC);
    at.strftime("%d-%b-%Y %H:%M:%S %z").to_string()
}

fn read_date(text: &str) -> Option<i64> {
    let at = jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", text.trim()).ok()?;
    Some(at.to_timestamp().ok()?.as_second())
}
