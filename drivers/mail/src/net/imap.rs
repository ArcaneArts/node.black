//! Reading mail from a server, and changing it there.

use super::talk::Talk;
use super::words::{Piece, Word, numbers, short, words};
use super::{Heard, Limits, Trouble};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jiff::{Timestamp, tz::TimeZone};
use nbk_driver::{Cx, Server, Time, Tls};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// A connection that is signed in.
pub(crate) struct Imap {
    talk: Talk,
    can: BTreeSet<String>,
    tag: u32,
    /// The folder that is open, and whether it may be changed.
    open: Option<(String, bool)>,
}

/// One answer that came before the last line.
#[derive(Debug)]
enum Reply {
    /// `* OK [UIDNEXT 5] hello`: what it says in the brackets.
    Said(String),
    /// `* 3 EXISTS` and everything else.
    Data(Vec<Word>),
}

/// A folder as the server lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    pub path: String,
    /// What separates a folder from the one it is in.
    pub between: String,
    /// Such as `\Trash`.
    pub marks: Vec<String>,
}

/// How a folder is doing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Status {
    pub validity: u32,
    pub next: u32,
    pub count: u64,
    pub modseq: Option<u64>,
}

/// What the server said about one message.
#[derive(Debug, Clone, Default)]
pub(crate) struct Got {
    pub uid: u32,
    pub flags: Option<Vec<String>>,
    pub labels: Option<Vec<String>>,
    pub at: Option<Time>,
    pub size: u64,
    pub bytes: Option<Vec<u8>>,
}

/// Where messages went: the validity of the other folder, and old and new
/// numbers. `None` if the server does not say.
pub(crate) type Went = Option<(u32, Vec<(u32, u32)>)>;

/// The headers a list and a conversation need.
const HEADERS: &str = "DATE FROM SENDER REPLY-TO TO CC BCC SUBJECT MESSAGE-ID IN-REPLY-TO \
    REFERENCES LIST-ID LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED X-NODE-BLACK";

/// What a line counts that makes no sense, so that a few do no harm and an
/// endless number of them does not keep us busy for long.
const ODD: usize = 4096;

/// How to sign in.
pub(crate) struct SignIn<'a> {
    pub user: &'a str,
    /// The stand-in for the password.
    pub password: &'a str,
}

/// A word for a command. Letters outside ASCII go as they are: a server that
/// has them in the name of a folder, against the rules, wants them back that way.
fn quoted(text: &str) -> Heard<String> {
    if text.contains(['\r', '\n', '\0']) {
        return Err(Trouble::Refused(format!("{text:?} cannot be sent")));
    }
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("\"{text}\""))
}

impl Imap {
    /// Connects and signs in.
    pub async fn open(cx: &Cx, to: &Server, who: &SignIn<'_>, limits: Limits) -> Heard<Self> {
        let mut it = Self::greet(cx, to, limits).await?;
        it.sign_in(who).await?;
        Ok(it)
    }

    /// Connects, as far as saying hello and being protected.
    pub async fn greet(cx: &Cx, to: &Server, limits: Limits) -> Heard<Self> {
        let mut it = Self {
            talk: Talk::new(cx.connect(to).await?, limits),
            can: BTreeSet::new(),
            tag: 0,
            open: None,
        };
        let hello = it.talk.line().await?;
        if !hello.starts_with(b"* OK") {
            let said = String::from_utf8_lossy(&hello).into_owned();
            return Err(Trouble::Nonsense(said));
        }
        if to.tls == Tls::Later {
            it.ask("STARTTLS").await?;
            it.talk.protect().await?;
            it.can.clear();
        }
        it.abilities().await?;
        Ok(it)
    }

    async fn abilities(&mut self) -> Heard<()> {
        for reply in self.ask("CAPABILITY").await? {
            if let Reply::Data(words) = reply
                && words.first().is_some_and(|w| w.is("CAPABILITY"))
            {
                let all = words.iter().skip(1).map(|w| w.text().to_uppercase());
                self.can = all.collect();
            }
        }
        Ok(())
    }

    async fn sign_in(&mut self, who: &SignIn<'_>) -> Heard<()> {
        let plain = STANDARD.encode(format!("\0{}\0{}", who.user, who.password));
        let done = if self.can("AUTH=PLAIN") && self.can("SASL-IR") {
            self.ask(&format!("AUTHENTICATE PLAIN {plain}")).await
        } else if self.can("AUTH=PLAIN") {
            self.ask_with("AUTHENTICATE PLAIN", format!("{plain}\r\n").as_bytes())
                .await
        } else {
            let line = format!("LOGIN {} {}", quoted(who.user)?, quoted(who.password)?);
            self.ask(&line).await
        };
        match done {
            Ok(_) => {}
            Err(Trouble::Refused(why)) if why.to_uppercase().contains("UNAVAILABLE") => {
                return Err(Trouble::Gone("The server is busy.".into()));
            }
            Err(Trouble::Refused(why)) => return Err(Trouble::SignIn(why)),
            Err(other) => return Err(other),
        }
        // Many servers can do more once they know who it is.
        self.abilities().await?;
        if self.can("CONDSTORE") && self.can("ENABLE") {
            let _ = self.ask("ENABLE CONDSTORE").await?;
        }
        Ok(())
    }

    /// Whether the server can do something.
    pub fn can(&self, what: &str) -> bool {
        self.can.contains(what)
    }

    /// Whether it has labels in place of folders.
    pub fn is_gmail(&self) -> bool {
        self.can("X-GM-EXT-1")
    }

    async fn ask(&mut self, line: &str) -> Heard<Vec<Reply>> {
        self.ask_with(line, b"").await
    }

    /// Sends a command, and `then` once the server is ready for it.
    async fn ask_with(&mut self, line: &str, then: &[u8]) -> Heard<Vec<Reply>> {
        // Whatever comes after a line break would be a command of its own.
        if line.contains(['\r', '\n', '\0']) {
            return Err(Trouble::Refused("a line break in a command".into()));
        }
        self.tag += 1;
        let tag = format!("n{}", self.tag);
        self.talk.begin();
        self.talk
            .send(format!("{tag} {line}\r\n").as_bytes())
            .await?;
        let mut out = Vec::new();
        let mut then = Some(then).filter(|t| !t.is_empty());
        loop {
            let line = self.talk.line().await?;
            if line.starts_with(b"+") {
                match then.take() {
                    Some(bytes) => self.talk.send(bytes).await?,
                    // It wants something we do not have. An empty line ends it.
                    None => self.talk.send(b"\r\n").await?,
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix(b"* ") {
                if let Some(reply) = self.reply(rest.to_vec()).await? {
                    out.push(reply);
                }
                continue;
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            let Some(rest) = text.strip_prefix(&tag).and_then(|t| t.strip_prefix(' ')) else {
                // Not ours, and not something to stop for. But a server that
                // says nothing else has to come to an end.
                self.talk.count(ODD)?;
                continue;
            };
            let (how, why) = rest.split_once(' ').unwrap_or((rest, ""));
            if how.eq_ignore_ascii_case("OK") {
                if let Some(code) = code(why) {
                    out.push(Reply::Said(code));
                }
                return Ok(out);
            }
            return Err(Trouble::Refused(why.to_owned()));
        }
    }

    /// Reads the rest of an answer, with everything sent by length. `None` if it
    /// makes no sense: one odd line should not stop everything else.
    async fn reply(&mut self, mut line: Vec<u8>) -> Heard<Option<Reply>> {
        let first = line.split(|b| *b == b' ').next().unwrap_or_default();
        let first = String::from_utf8_lossy(first).to_uppercase();
        if matches!(first.as_str(), "OK" | "NO" | "BAD" | "PREAUTH") {
            let text = String::from_utf8_lossy(&line).into_owned();
            let rest = text.split_once(' ').map(|(_, rest)| rest);
            return Ok(rest.and_then(code).map(Reply::Said));
        }
        if first == "BYE" {
            let text = String::from_utf8_lossy(&line).into_owned();
            // Also the polite answer to a logout, which nobody waits for.
            return Err(Trouble::Gone(format!("The server hung up: {text}.")));
        }
        let mut pieces = Vec::new();
        while let Some((at, size)) = literal(&line) {
            line.truncate(at);
            pieces.push(Piece::Line(line));
            pieces.push(Piece::Literal(self.talk.bytes(size).await?));
            line = self.talk.line().await?;
        }
        pieces.push(Piece::Line(line));
        let words = words(pieces).ok();
        // A word of one letter takes up far more here than it did on the way.
        let room = words.iter().flatten().map(Word::room).sum();
        self.talk.count(room)?;
        Ok(words.map(Reply::Data))
    }

    /// Every folder that can hold mail.
    pub async fn list(&mut self) -> Heard<Vec<Listed>> {
        let line = match self.can("SPECIAL-USE") && self.can("LIST-EXTENDED") {
            true => "LIST \"\" \"*\" RETURN (SPECIAL-USE)",
            false => "LIST \"\" \"*\"",
        };
        let mut out = Vec::new();
        for reply in self.ask(line).await? {
            let Reply::Data(all) = reply else { continue };
            let [name, marks, between, path, ..] = all.as_slice() else {
                continue;
            };
            let marks: Vec<_> = marks.list().iter().map(Word::text).collect();
            let has = |m: &str| marks.iter().any(|x| x.eq_ignore_ascii_case(m));
            if !name.is("LIST") || has("\\Noselect") || has("\\NonExistent") {
                continue;
            }
            out.push(Listed {
                path: path.text(),
                between: between.text(),
                marks,
            });
        }
        Ok(out)
    }

    /// How some folders are doing. One that cannot be asked about is left out.
    pub async fn status(&mut self, paths: &[&str]) -> Heard<BTreeMap<String, Status>> {
        let mut out = BTreeMap::new();
        let modseq = match self.can("CONDSTORE") {
            true => " HIGHESTMODSEQ",
            false => "",
        };
        let what = format!("MESSAGES UIDNEXT UIDVALIDITY{modseq}");
        if self.can("LIST-STATUS") && paths.len() > 1 {
            let line = format!("LIST \"\" \"*\" RETURN (STATUS ({what}))");
            let replies = self.ask(&line).await?;
            out.extend(replies.into_iter().filter_map(status));
            out.retain(|path, _| paths.contains(&path.as_str()));
        }
        for path in paths {
            if out.contains_key(*path) {
                continue;
            }
            match self
                .ask(&format!("STATUS {} ({what})", quoted(path)?))
                .await
            {
                Ok(replies) => out.extend(replies.into_iter().filter_map(status)),
                Err(Trouble::Refused(_)) => {}
                Err(other) => return Err(other),
            }
        }
        Ok(out)
    }

    /// Opens a folder, to read or to change. Nothing happens if it is open.
    pub async fn select(&mut self, path: &str, change: bool) -> Heard<()> {
        let open = self.open.as_ref();
        if open.is_some_and(|(p, c)| p == path && (*c || !change)) {
            return Ok(());
        }
        self.open = None;
        let how = if change { "SELECT" } else { "EXAMINE" };
        self.ask(&format!("{how} {}", quoted(path)?)).await?;
        self.open = Some((path.to_owned(), change));
        Ok(())
    }

    /// Leaves the open folder. Some servers do not say how a folder is doing
    /// while it is open.
    pub async fn leave(&mut self) -> Heard<()> {
        if self.open.take().is_some() {
            // An older server only has `CLOSE`, which also cleans up everything
            // that is marked. Opening another folder does not.
            self.ask("EXAMINE INBOX").await?;
        }
        Ok(())
    }

    /// The numbers of messages in the open folder from `from` to `to`.
    pub async fn numbers(&mut self, from: u32, to: u32) -> Heard<Vec<u32>> {
        let set = match to {
            u32::MAX => format!("{from}:*"),
            _ => format!("{from}:{to}"),
        };
        let mut found = self.search(&format!("UID {set}")).await?;
        // `9:*` also gives the last message if there is no 9.
        found.retain(|n| (from..=to).contains(n));
        Ok(found)
    }

    /// The numbers of messages with this ID in the open folder.
    pub async fn by_message_id(&mut self, id: &str) -> Heard<Vec<u32>> {
        let id = quoted(id)?;
        self.search(&format!("HEADER MESSAGE-ID {id}")).await
    }

    async fn search(&mut self, what: &str) -> Heard<Vec<u32>> {
        let short = match self.can("ESEARCH") {
            true => "RETURN (ALL) ",
            false => "",
        };
        // More messages than this are not in one folder of a person.
        const MOST: usize = 5_000_000;
        let mut out = Vec::new();
        for reply in self.ask(&format!("UID SEARCH {short}{what}")).await? {
            let Reply::Data(all) = reply else { continue };
            if all.first().is_some_and(|w| w.is("SEARCH")) {
                let found = all.iter().skip(1).filter_map(Word::number);
                out.extend(found.filter_map(|n| u32::try_from(n).ok()));
            } else if all.first().is_some_and(|w| w.is("ESEARCH")) {
                let at = all.iter().position(|w| w.is("ALL"));
                let set = at.and_then(|at| all.get(at + 1)).map(Word::text);
                out.extend(numbers(&set.unwrap_or_default(), MOST));
            }
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    async fn fetch(&mut self, uids: &[u32], what: &str) -> Heard<Vec<Got>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let line = format!("UID FETCH {} ({what})", short(uids));
        let replies = self.ask(&line).await?;
        // Servers also mention messages nobody asked about.
        let asked: BTreeSet<_> = uids.iter().copied().collect();
        Ok(gather(replies, |uid| asked.contains(&uid)))
    }

    fn labels(&self) -> &'static str {
        match self.is_gmail() {
            true => " X-GM-LABELS",
            false => "",
        }
    }

    /// The headers of some messages, with everything a list shows.
    pub async fn heads(&mut self, uids: &[u32]) -> Heard<Vec<Got>> {
        let labels = self.labels();
        let what = format!(
            "UID FLAGS INTERNALDATE RFC822.SIZE{labels} BODY.PEEK[HEADER.FIELDS ({HEADERS})]"
        );
        self.fetch(uids, &what).await
    }

    /// Some whole messages.
    pub async fn whole(&mut self, uids: &[u32]) -> Heard<Vec<Got>> {
        self.fetch(uids, "UID BODY.PEEK[]").await
    }

    /// The flags of some messages.
    pub async fn flags(&mut self, uids: &[u32]) -> Heard<Vec<Got>> {
        let labels = self.labels();
        self.fetch(uids, &format!("UID FLAGS{labels}")).await
    }

    /// The flags of every message up to `last` that changed since some moment.
    pub async fn changed(&mut self, last: u32, since: u64) -> Heard<Vec<Got>> {
        let labels = self.labels();
        let line = format!("UID FETCH 1:{last} (UID FLAGS{labels}) (CHANGEDSINCE {since})");
        let replies = self.ask(&line).await?;
        Ok(gather(replies, |uid| uid <= last))
    }

    /// Sets or takes away flags, or labels on Gmail.
    pub async fn store(
        &mut self,
        uids: &[u32],
        on: bool,
        labels: bool,
        what: &[String],
    ) -> Heard<()> {
        let sign = if on { '+' } else { '-' };
        let name = if labels { "X-GM-LABELS" } else { "FLAGS" };
        let what = match labels {
            // System labels such as \Inbox go without quotes.
            true => what
                .iter()
                .map(|l| match l.strip_prefix('\\') {
                    Some(own) if own.chars().all(|c| c.is_ascii_alphabetic()) => Ok(l.clone()),
                    _ => quoted(l),
                })
                .collect::<Heard<Vec<_>>>()?
                .join(" "),
            false => what.join(" "),
        };
        for uids in uids.chunks(1000) {
            let line = format!("UID STORE {} {sign}{name}.SILENT ({what})", short(uids));
            self.ask(&line).await?;
        }
        Ok(())
    }

    /// Moves messages to another folder. Without a server that can, that is a
    /// copy, and then marking and removing the original.
    pub async fn shift(&mut self, uids: &[u32], to: &str) -> Heard<Went> {
        if self.can("MOVE") {
            let line = format!("UID MOVE {} {}", short(uids), quoted(to)?);
            let replies = self.ask(&line).await?;
            return Ok(went(&replies));
        }
        let went = self.copy(uids, to).await?;
        self.remove(uids).await?;
        Ok(went)
    }

    /// Copies messages to another folder.
    pub async fn copy(&mut self, uids: &[u32], to: &str) -> Heard<Went> {
        let line = format!("UID COPY {} {}", short(uids), quoted(to)?);
        let replies = self.ask(&line).await?;
        Ok(went(&replies))
    }

    /// Removes messages for good. A server that can only remove everything that
    /// is marked gets the mark and nothing more, because the rest may have been
    /// marked by somebody else.
    pub async fn remove(&mut self, uids: &[u32]) -> Heard<()> {
        self.store(uids, true, false, &["\\Deleted".into()]).await?;
        if self.can("UIDPLUS") {
            self.ask(&format!("UID EXPUNGE {}", short(uids))).await?;
        }
        Ok(())
    }

    /// Puts a message in a folder. Returns the folder's validity and the
    /// message's number, if the server says so.
    pub async fn append(
        &mut self,
        path: &str,
        flags: &[String],
        at: Time,
        message: &[u8],
    ) -> Heard<Option<(u32, u32)>> {
        let at = Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH);
        let at = at
            .to_zoned_datetime(TimeZone::UTC)
            .strftime("%d-%b-%Y %H:%M:%S %z");
        let line = format!(
            "APPEND {} ({}) \"{at}\" {{{}}}",
            quoted(path)?,
            flags.join(" "),
            message.len()
        );
        let mut bytes = message.to_vec();
        bytes.extend(b"\r\n");
        let replies = self.ask_with(&line, &bytes).await?;
        Ok(replies.iter().find_map(|reply| {
            let Reply::Said(code) = reply else {
                return None;
            };
            let rest = code.strip_prefix("APPENDUID ")?;
            let (validity, uid) = rest.split_once(' ')?;
            Some((validity.parse().ok()?, uid.parse().ok()?))
        }))
    }

    /// Makes, renames or removes a folder.
    pub async fn create(&mut self, path: &str) -> Heard<()> {
        self.ask(&format!("CREATE {}", quoted(path)?)).await?;
        // Some programs only show folders that were subscribed to.
        let _ = self.ask(&format!("SUBSCRIBE {}", quoted(path)?)).await;
        Ok(())
    }
    pub async fn rename(&mut self, path: &str, to: &str) -> Heard<()> {
        self.open = None;
        let line = format!("RENAME {} {}", quoted(path)?, quoted(to)?);
        self.ask(&line).await?;
        Ok(())
    }
    pub async fn delete(&mut self, path: &str) -> Heard<()> {
        self.open = None;
        self.ask(&format!("DELETE {}", quoted(path)?)).await?;
        Ok(())
    }

    /// Waits until something happens in the open folder, at most this long.
    /// Returns whether something did.
    pub async fn wait(&mut self, wait: Duration) -> Heard<bool> {
        self.tag += 1;
        let tag = format!("n{}", self.tag);
        self.talk.begin();
        self.talk.send(format!("{tag} IDLE\r\n").as_bytes()).await?;
        let until = Instant::now() + wait;
        let mut news = false;
        let mut waiting = true;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let left = match waiting {
                true => left,
                false => self.talk.limits.silence,
            };
            let line = self.talk.line_within(left).await?;
            match line {
                Some(line) if line.starts_with(b"* ") => {
                    let text = String::from_utf8_lossy(&line).to_uppercase();
                    news |= ["EXISTS", "EXPUNGE", "FETCH", "VANISHED"]
                        .iter()
                        .any(|w| text.contains(w));
                    if text.starts_with("* BYE") {
                        return Err(Trouble::Gone("The server hung up.".into()));
                    }
                }
                Some(line) if line.starts_with(tag.as_bytes()) => return Ok(news),
                Some(_) => {}
                None if !waiting => {
                    return Err(Trouble::Gone("The server stopped answering.".into()));
                }
                None => {}
            }
            let over = Instant::now() >= until;
            if waiting && (news || over) {
                self.talk.send(b"DONE\r\n").await?;
                waiting = false;
            }
        }
    }

    /// Says goodbye. Nobody waits for the answer.
    pub async fn close(mut self) {
        let _ = self.talk.send(b"n0 LOGOUT\r\n").await;
    }
}

/// What a line says in brackets.
fn code(text: &str) -> Option<String> {
    let (code, _) = text.trim_start().strip_prefix('[')?.split_once(']')?;
    Some(code.to_owned())
}

/// Where a length starts at the end of a line, and what it is.
fn literal(line: &[u8]) -> Option<(usize, u64)> {
    let inside = line.strip_suffix(b"}")?;
    let at = inside.iter().rposition(|b| *b == b'{')?;
    let size = std::str::from_utf8(&inside[at + 1..]).ok()?;
    Some((at, size.parse().ok()?))
}

fn status(reply: Reply) -> Option<(String, Status)> {
    let Reply::Data(all) = reply else {
        return None;
    };
    let [name, path, values, ..] = all.as_slice() else {
        return None;
    };
    if !name.is("STATUS") {
        return None;
    }
    let mut out = Status::default();
    for pair in values.list().chunks_exact(2) {
        let value = pair[1].number().unwrap_or_default();
        let small = u32::try_from(value).unwrap_or(u32::MAX);
        match pair[0].text().to_uppercase().as_str() {
            "MESSAGES" => out.count = value,
            "UIDNEXT" => out.next = small,
            "UIDVALIDITY" => out.validity = small,
            "HIGHESTMODSEQ" => out.modseq = Some(value).filter(|n| *n > 0),
            _ => {}
        }
    }
    Some((path.text(), out))
}

/// Puts together what was said about each message. The same message can come
/// more than once, and then what came last counts.
fn gather(replies: Vec<Reply>, wanted: impl Fn(u32) -> bool) -> Vec<Got> {
    let mut out: BTreeMap<u32, Got> = BTreeMap::new();
    for reply in replies {
        let Reply::Data(mut all) = reply else {
            continue;
        };
        if all.len() < 3 || !all[1].is("FETCH") {
            continue;
        }
        let Word::List(values) = all.swap_remove(2) else {
            continue;
        };
        let mut got = Got::default();
        let mut values = values.into_iter();
        while let (Some(name), Some(value)) = (values.next(), values.next()) {
            let texts = |w: &Word| w.list().iter().map(Word::text).collect();
            match name.text().to_uppercase().as_str() {
                "UID" => {
                    let uid = value.number().and_then(|n| u32::try_from(n).ok());
                    got.uid = uid.unwrap_or_default();
                }
                "FLAGS" => got.flags = Some(texts(&value)),
                "X-GM-LABELS" => got.labels = Some(texts(&value)),
                "INTERNALDATE" => got.at = read_date(&value.text()),
                "RFC822.SIZE" => got.size = value.number().unwrap_or_default(),
                name if name.starts_with("BODY[") => got.bytes = Some(value.bytes()),
                _ => {}
            }
        }
        if got.uid == 0 || !wanted(got.uid) {
            continue;
        }
        let old = out.remove(&got.uid).unwrap_or_default();
        let merged = Got {
            uid: got.uid,
            flags: got.flags.or(old.flags),
            labels: got.labels.or(old.labels),
            at: got.at.or(old.at),
            size: got.size.max(old.size),
            bytes: got.bytes.or(old.bytes),
        };
        out.insert(merged.uid, merged);
    }
    out.into_values().collect()
}

fn read_date(text: &str) -> Option<Time> {
    let at = jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", text.trim()).ok()?;
    Some(at.to_timestamp().ok()?.as_millisecond())
}

fn went(replies: &[Reply]) -> Went {
    replies.iter().find_map(|reply| {
        let Reply::Said(code) = reply else {
            return None;
        };
        let mut parts = code.strip_prefix("COPYUID ")?.split(' ');
        let validity = parts.next()?.parse().ok()?;
        let (old, new) = (parts.next()?, parts.next()?);
        let (old, new) = (numbers(old, 1_000_000), numbers(new, 1_000_000));
        let pairs = old.iter().copied().zip(new.iter().copied()).collect();
        (old.len() == new.len()).then_some((validity, pairs))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::talk::tests::open;
    use tokio::io::AsyncWriteExt;

    /// What an answer takes up in memory counts, and not how short it was on
    /// the way.
    #[tokio::test]
    async fn many_short_words_are_a_large_answer() {
        for (word, fine) in [
            ("* a\r\n", 1_000),
            ("* 1 FETCH (UID 1 FLAGS ())\r\n", 1_000),
        ] {
            for (many, works) in [(fine, true), (100_000, false)] {
                let limits = Limits {
                    answer: 1 << 20,
                    ..Limits::default()
                };
                let (talk, mut there) = open(limits);
                tokio::spawn(async move {
                    let all = word.repeat(many) + "n1 OK done\r\n";
                    let _ = there.write_all(all.as_bytes()).await;
                });
                let mut imap = Imap {
                    talk,
                    can: BTreeSet::new(),
                    tag: 0,
                    open: None,
                };
                let got = imap.ask("NOOP").await;
                assert_eq!(got.is_ok(), works, "{many} times {word:?}");
            }
        }
    }

    #[tokio::test]
    async fn one_command_is_one_line() {
        let (talk, _there) = open(Limits::default());
        let mut imap = Imap {
            talk,
            can: BTreeSet::new(),
            tag: 0,
            open: None,
        };
        let label = "\\x)\r\nn9 DELETE INBOX".to_owned();
        for labels in [true, false] {
            let label = std::slice::from_ref(&label);
            let got = imap.store(&[1], true, labels, label).await;
            assert!(matches!(got, Err(Trouble::Refused(_))), "{got:?}");
        }
    }
}
