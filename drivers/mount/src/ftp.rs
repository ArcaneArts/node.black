//! FTP, for whoever has nothing better. With TLS where the server can do it, and
//! only in a private network where it cannot.
//!
//! Each list and each file comes over a second connection. The server says on which
//! port it waits. The address it gives with it is not used, because it could lead
//! anywhere: the second connection goes to the same server as the first.

use crate::Speaks;
use crate::http::Whole;
use crate::settings::{Place, Way};
use crate::words::{digits, join, part_name, split};
use nbk_driver::{
    Body, Cx, Error, FileThere, Listed, Over, Put, Result, Seen, Server, There, Tls, Wire,
    async_trait,
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

pub type Pool = crate::pool::Pool<Talk>;

/// The longest line, and the longest list.
const LINE: usize = 16 * 1024;
const LIST: u64 = 64 << 20;

pub struct Ftp<'a> {
    pub cx: &'a Cx,
    pub place: &'a Place,
    pub pool: &'a Pool,
    /// How long the server may say nothing.
    pub silence: Duration,
}

/// A connection that somebody is signed in on.
pub struct Talk {
    wire: Box<dyn Wire>,
    silence: Duration,
    /// What came after the last line.
    rest: Vec<u8>,
    /// The server lists folders in a way that programs can read.
    lists: bool,
    secure: bool,
    /// Where the server put us.
    home: String,
}

struct Reply {
    code: u16,
    text: String,
}

fn silent() -> Error {
    Error::unavailable("the server")
}

fn no(field: &str, why: &str) -> Error {
    Error::bad_input(field, why)
}

impl Reply {
    fn is_good(&self) -> bool {
        self.code < 400
    }

    fn error(&self) -> Error {
        let text = self.text.to_ascii_lowercase();
        let gone = [
            "no such",
            "not found",
            "cannot find",
            "doesn't exist",
            "does not exist",
        ];
        match self.code {
            421 | 425 | 426 | 450 | 451 => silent(),
            452 | 552 => no("file", "the server is full"),
            530 | 430 => no(
                "password",
                "the server does not know this name and password",
            ),
            502 | 504 | 500 => no("file", "the server cannot do that"),
            550 if gone.iter().any(|words| text.contains(words)) => Error::not_found("it"),
            553 => no("file", "the server does not take this name"),
            _ => no("file", "the server does not allow that"),
        }
    }
}

impl Talk {
    async fn line(&mut self) -> Result<String> {
        loop {
            if let Some(at) = self.rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.rest.drain(..=at).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
            }
            if self.rest.len() > LINE {
                return Err(no("server", "it says something that is not FTP"));
            }
            let mut some = [0; 4096];
            match timeout(self.silence, self.wire.read(&mut some)).await {
                Ok(Ok(read)) if read > 0 => self.rest.extend_from_slice(&some[..read]),
                _ => return Err(silent()),
            }
        }
    }

    /// One answer, which may have several lines.
    async fn hear(&mut self) -> Result<Reply> {
        let odd = || no("server", "it says something that is not FTP");
        let first = self.line().await?;
        let code: u16 = first
            .get(..3)
            .and_then(|c| c.parse().ok())
            .ok_or_else(odd)?;
        let mut text = first.get(4..).unwrap_or_default().to_owned();
        if first.as_bytes().get(3) == Some(&b'-') {
            let end = format!("{code} ");
            for lines in 0.. {
                let line = self.line().await?;
                if lines > 1000 {
                    return Err(odd());
                }
                text.push('\n');
                if let Some(last) = line.strip_prefix(&end) {
                    text.push_str(last);
                    break;
                }
                text.push_str(&line);
            }
        }
        Ok(Reply { code, text })
    }

    async fn say(&mut self, line: &str) -> Result<()> {
        // A name with the end of a line in it would be another command.
        if line.contains(['\r', '\n', '\0']) {
            return Err(no("file", "the server cannot have a name like this"));
        }
        let send = async {
            self.wire
                .write_all(format!("{line}\r\n").as_bytes())
                .await?;
            self.wire.flush().await
        };
        match timeout(self.silence, send).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                Err(no("password", &e.to_string()))
            }
            _ => Err(silent()),
        }
    }

    async fn ask(&mut self, line: &str) -> Result<Reply> {
        self.say(line).await?;
        self.hear().await
    }

    /// Asks for something that has to work.
    async fn done(&mut self, line: &str) -> Result<Reply> {
        let reply = self.ask(line).await?;
        match reply.is_good() {
            true => Ok(reply),
            false => Err(reply.error()),
        }
    }
}

/// What a line of a list says.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: String,
    folder: bool,
    bytes: u64,
    /// When it was written, as the server wrote that down.
    written: String,
    changed: Option<i64>,
}

impl Row {
    fn there(self) -> There {
        There {
            file: (!self.folder).then(|| FileThere {
                bytes: self.bytes,
                changed: self.changed,
                version: format!("{}-{}", self.bytes, self.written),
            }),
            name: self.name,
        }
    }

    /// `type=file;size=12;modify=20261224123000; plan.md`
    fn machine(line: &str) -> Option<Self> {
        let (facts, name) = line.trim_start_matches(' ').split_once(' ')?;
        let fact = |wanted: &str| {
            let mut all = facts.split(';').filter_map(|fact| fact.split_once('='));
            let found = all.find(|(name, _)| name.eq_ignore_ascii_case(wanted));
            found.map(|(_, value)| value)
        };
        let kind = fact("type")?.to_ascii_lowercase();
        if !matches!(&*kind, "file" | "dir") {
            // The folder itself, the one above, and links.
            return None;
        }
        let written = fact("modify").unwrap_or_default();
        Some(Self {
            name: name.to_owned(),
            folder: kind == "dir",
            bytes: fact("size")
                .and_then(|n| n.parse().ok())
                .unwrap_or_default(),
            written: written.to_owned(),
            changed: digits(written),
        })
    }

    /// What `ls -l` prints, or Windows. Not made for programs, and all that an old
    /// server has.
    fn people(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        let first = words.next()?;
        if first.len() >= 10 && first.starts_with(['-', 'd']) {
            // -rw-r--r-- 1 sam staff 12 Dec 24 12:30 plan.md
            let words: Vec<_> = line.split_whitespace().collect();
            let bytes = words.get(4)?.parse().ok()?;
            let written = words.get(5..8)?.join(" ");
            // The name can have spaces in it, so it is what is left of the line.
            let mut rest = line;
            for word in &words[..8] {
                rest = rest.trim_start().strip_prefix(word)?;
            }
            return Some(Self {
                name: rest.strip_prefix(' ')?.to_owned(),
                folder: first.starts_with('d'),
                bytes,
                written,
                changed: None,
            });
        }
        // 12-24-26  12:30PM  <DIR>  Plans
        let is_date = first.len() >= 8 && first.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        let (time, size) = (words.next()?, words.next()?);
        if !is_date || !time.contains(':') {
            return None;
        }
        let at = line.find(size)? + size.len();
        Some(Self {
            name: line[at..].trim_start().to_owned(),
            folder: size == "<DIR>",
            bytes: size.parse().unwrap_or_default(),
            written: format!("{first} {time}"),
            changed: None,
        })
    }
}

/// The port in `Entering Extended Passive Mode (|||50123|)`, or in
/// `Entering Passive Mode (10,0,0,5,195,203)`.
fn port(text: &str) -> Option<u16> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    if let Some(rest) = inside.strip_prefix("|||") {
        return rest.trim_end_matches('|').parse().ok();
    }
    let all: Vec<u16> = inside
        .split(',')
        .map(|n| n.trim().parse().ok())
        .collect::<Option<_>>()?;
    match all[..] {
        [_, _, _, _, high, low] if high < 256 && low < 256 => Some(high * 256 + low),
        _ => None,
    }
}

/// The path in `"/home/sam" is where you are`. A quote in it is there twice.
fn quoted(text: &str) -> Option<String> {
    let (_, rest) = text.split_once('"')?;
    let (inside, _) = rest.rsplit_once('"')?;
    Some(inside.replace("\"\"", "\""))
}

impl Ftp<'_> {
    fn key(&self) -> String {
        format!(
            "{} {} {}",
            self.cx.node.id,
            self.place.user,
            self.place.is()
        )
    }

    async fn talk(&self) -> Result<Talk> {
        while let Some(mut talk) = self.pool.take(&self.key()) {
            if talk.ask("NOOP").await.is_ok_and(|reply| reply.is_good()) {
                return Ok(talk);
            }
        }
        self.sign_in().await
    }

    async fn sign_in(&self) -> Result<Talk> {
        let secure = self.place.way == Way::Ftps;
        let to = Server {
            host: self.place.host.clone(),
            port: self.place.port,
            tls: self.place.tls(),
        };
        let mut talk = Talk {
            wire: self.cx.connect(&to).await?,
            silence: self.silence,
            rest: Vec::new(),
            lists: false,
            secure,
            home: "/".into(),
        };
        let hello = talk.hear().await?;
        if !hello.is_good() {
            return Err(hello.error());
        }
        if to.tls == Tls::Later {
            if !talk.ask("AUTH TLS").await?.is_good() {
                return Err(no(
                    "way",
                    "this server has no encryption. FTP without it only works in a private network",
                ));
            }
            // Whatever came before that could be from somebody on the way.
            talk.rest.clear();
            talk.wire.protect().await?;
        }
        let user = match &*self.place.user {
            "" => "anonymous",
            user => user,
        };
        let mut reply = talk.ask(&format!("USER {user}")).await?;
        if matches!(reply.code, 331 | 332) {
            let password = self.cx.secret("password").await?.unwrap_or_default();
            reply = talk.ask(&format!("PASS {password}")).await?;
        }
        if !reply.is_good() {
            return Err(reply.error());
        }
        if secure {
            talk.done("PBSZ 0").await?;
            talk.done("PROT P").await?;
        }
        let can = talk.ask("FEAT").await?;
        let can = can.text.to_ascii_uppercase();
        talk.lists = can.lines().any(|line| line.trim().starts_with("MLST"));
        if can.contains("UTF8") {
            // Some want to hear it, and the others say no.
            talk.ask("OPTS UTF8 ON").await?;
        }
        talk.done("TYPE I").await?;
        let here = talk.ask("PWD").await?;
        if let Some(home) = quoted(&here.text).filter(|home| home.starts_with('/')) {
            talk.home = home;
        }
        Ok(talk)
    }

    fn give<T>(&self, talk: Talk, how: &Result<T>) {
        let clean = matches!(
            how,
            Ok(_) | Err(Error::NotFound { .. } | Error::Conflict { .. })
        );
        if clean {
            self.pool.give(&self.key(), talk);
        }
    }

    /// Opens the second connection, and asks for what should come or go over it.
    async fn open(&self, talk: &mut Talk, line: &str) -> Result<Box<dyn Wire>> {
        let mut reply = talk.ask("EPSV").await?;
        if !reply.is_good() {
            reply = talk.done("PASV").await?;
        }
        let port =
            port(&reply.text).ok_or_else(|| no("server", "it says something that is not FTP"))?;
        let to = Server {
            host: self.place.host.clone(),
            port,
            // The server only begins with it once it was asked for something.
            tls: if talk.secure { Tls::Later } else { Tls::Never },
        };
        let mut data = self.cx.connect(&to).await?;
        let reply = talk.ask(line).await?;
        if !reply.is_good() {
            return Err(reply.error());
        }
        if talk.secure {
            data.protect().await?;
        }
        Ok(data)
    }

    /// A list, line by line.
    async fn lines(&self, talk: &mut Talk, line: &str) -> Result<Vec<String>> {
        let data = self.open(talk, line).await?;
        let mut bytes = Vec::new();
        let read = async {
            let mut some = data.take(LIST);
            some.read_to_end(&mut bytes).await
        };
        match timeout(self.silence * 4, read).await {
            // Many hang up without saying goodbye in TLS. The server says on the first
            // connection whether that was all.
            Ok(_) => {}
            Err(_) => return Err(silent()),
        }
        let reply = talk.hear().await?;
        if !reply.is_good() {
            return Err(reply.error());
        }
        // vsftpd has `226 Transfer done (but failed to open directory).`, after a list
        // with nothing in it.
        let said = reply.text.to_ascii_lowercase();
        if ["fail", "denied"].iter().any(|word| said.contains(word)) {
            return Err(no("file", "the server cannot open this folder"));
        }
        if bytes.len() as u64 >= LIST {
            // What is missing would look as if it was gone.
            return Err(no(
                "file",
                "there is more in this folder than can be listed",
            ));
        }
        let text = String::from_utf8_lossy(&bytes);
        Ok(text
            .lines()
            .map(|line| line.trim_end_matches('\r').to_owned())
            .collect())
    }

    async fn rows(&self, talk: &mut Talk, at: &str) -> Result<Vec<Row>> {
        let path = self.path(talk, at);
        // Going there first tells a folder from a file, and from nothing.
        let reply = talk.ask(&format!("CWD {path}")).await?;
        if !reply.is_good() {
            return Err(match reply.error() {
                e @ Error::Unavailable { .. } => e,
                _ => Error::not_found("the folder"),
            });
        }
        let rows = match talk.lists {
            true => self
                .lines(talk, "MLSD")
                .await
                .map(|all| all.iter().filter_map(|line| Row::machine(line)).collect()),
            false => self
                .lines(talk, "LIST")
                .await
                .map(|all| all.iter().filter_map(|line| Row::people(line)).collect()),
        };
        let mut rows: Vec<Row> = rows?;
        rows.retain(|row| row.name != "." && row.name != "..");
        Ok(rows)
    }

    /// The whole way to something, from the top of the server. Where a path without a
    /// `/` in front begins changes with every list.
    fn path(&self, talk: &Talk, at: &str) -> String {
        let path = self.place.path(at);
        if path.starts_with('/') {
            return path;
        }
        let home = talk.home.trim_end_matches('/');
        match &*path {
            "." if home.is_empty() => "/".into(),
            "." => home.into(),
            path => format!("{home}/{path}"),
        }
    }

    async fn find(&self, talk: &mut Talk, at: &str) -> Result<Option<Row>> {
        let (folder, name) = split(at);
        let rows = match self.rows(talk, folder).await {
            Err(Error::NotFound { .. }) => return Ok(None),
            rows => rows?,
        };
        Ok(rows.into_iter().find(|row| row.name == name))
    }

    async fn is(&self, talk: &mut Talk, at: &str, what: Seen<'_>) -> Result<bool> {
        let there = self.find(talk, at).await?.map(Row::there);
        Ok(there.is_some_and(|there| match (what, there.file) {
            (Seen::Folder, None) => true,
            (Seen::File(version), Some(file)) => file.version == version,
            _ => false,
        }))
    }

    async fn write_all(&self, talk: &mut Talk, put: &Put) -> Result<There> {
        self.fits(talk, put).await?;
        let (folder, _) = split(&put.at);
        let part = join(folder, &part_name(&put.sha256));
        let have = self.find(talk, &part).await?.map_or(0, |row| row.bytes);
        let have = if have > put.bytes { 0 } else { have };
        let path = self.path(talk, &part);
        let line = match have {
            0 => format!("STOR {path}"),
            _ => format!("APPE {path}"),
        };
        if have < put.bytes || have == 0 {
            let mut data = self.open(talk, &line).await?;
            let mut from = put.from.open(have).await?.from;
            let mut some = vec![0; 128 * 1024];
            loop {
                let read = from.read(&mut some).await;
                let read = read.map_err(|e| Error::broken(e.to_string()))?;
                if read == 0 {
                    break;
                }
                match timeout(self.silence, data.write_all(&some[..read])).await {
                    Ok(Ok(())) => {}
                    _ => return Err(silent()),
                }
            }
            let end = async {
                data.flush().await?;
                data.shutdown().await
            };
            let _ = timeout(self.silence, end).await;
            drop(data);
            let reply = talk.hear().await?;
            if !reply.is_good() {
                return Err(reply.error());
            }
        }
        let there = self.find(talk, &part).await?;
        if there.is_none_or(|there| there.bytes != put.bytes) {
            let _ = talk.ask(&format!("DELE {path}")).await;
            return Err(no("file", "it did not arrive whole. Is the disk full?"));
        }
        // As late as possible, since nothing keeps others from writing meanwhile.
        let over = self.fits(talk, put).await?;
        let to = self.path(talk, &put.at);
        talk.done(&format!("RNFR {path}")).await?;
        if !talk.ask(&format!("RNTO {to}")).await?.is_good() {
            // Some do not write over anything.
            if !over {
                return Err(no("file", "the server does not take this name"));
            }
            talk.done(&format!("DELE {to}")).await?;
            talk.done(&format!("RNFR {path}")).await?;
            talk.done(&format!("RNTO {to}")).await?;
        }
        let there = self.find(talk, &put.at).await?;
        Ok(there.ok_or_else(silent)?.there())
    }

    /// Whether there is something to write over, if that is what may be.
    async fn fits(&self, talk: &mut Talk, put: &Put) -> Result<bool> {
        let now = self.find(talk, &put.at).await?.map(Row::there);
        match (&put.over, now) {
            (Over::Nothing, None) => Ok(false),
            (
                Over::Version(version),
                Some(There {
                    file: Some(file), ..
                }),
            ) if file.version == *version => Ok(true),
            _ => Err(Error::conflict("the file")),
        }
    }
}

#[async_trait]
impl Speaks for Ftp<'_> {
    async fn list(&self, at: &str, _next: Option<&str>) -> Result<Listed> {
        let mut talk = self.talk().await?;
        let rows = self.rows(&mut talk, at).await;
        self.give(talk, &rows);
        Ok(Listed {
            things: rows?.into_iter().map(Row::there).collect(),
            ..Listed::default()
        })
    }

    async fn look(&self, at: &str) -> Result<Option<There>> {
        let mut talk = self.talk().await?;
        let found = match at {
            "" => self
                .rows(&mut talk, "")
                .await
                .map(|_| Some(There::folder(""))),
            at => self
                .find(&mut talk, at)
                .await
                .map(|row| row.map(Row::there)),
        };
        self.give(talk, &found);
        found
    }

    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Body> {
        let mut talk = self.talk().await?;
        let there = self.find(&mut talk, at).await?.map(Row::there);
        let there = there.ok_or_else(|| Error::not_found("the file"))?;
        let file = there.file.filter(|file| file.version == version);
        let file = file.ok_or_else(|| Error::conflict("the file"))?;
        let left = file.bytes.saturating_sub(from);
        if left == 0 {
            self.give(talk, &Ok(()));
            return Ok(Body::empty());
        }
        if from > 0 {
            talk.done(&format!("REST {from}")).await?;
        }
        let line = format!("RETR {}", self.path(&talk, at));
        let data = self.open(&mut talk, &line).await?;
        // When it ends well, the first connection waits for the next question.
        let (pool, key) = (self.pool.clone(), self.key());
        let (mut to, out) = tokio::io::duplex(128 * 1024);
        tokio::spawn(async move {
            let mut data = data;
            let mut some = vec![0; 64 * 1024];
            loop {
                match timeout(talk.silence, data.read(&mut some)).await {
                    Ok(Ok(0)) => break,
                    Ok(Ok(read)) if to.write_all(&some[..read]).await.is_ok() => {}
                    // The server is gone, or whoever read it.
                    _ => return,
                }
            }
            drop(data);
            if talk.hear().await.is_ok_and(|reply| reply.is_good()) {
                pool.give(&key, talk);
            }
        });
        Ok(Body {
            bytes: Some(left),
            from: Box::new(Whole::new(out, left)),
        })
    }

    async fn write(&self, put: Put) -> Result<There> {
        let mut talk = self.talk().await?;
        let written = self.write_all(&mut talk, &put).await;
        self.give(talk, &written);
        written
    }

    async fn make_folder(&self, at: &str) -> Result<()> {
        let mut talk = self.talk().await?;
        let path = self.path(&talk, at);
        let made = async {
            match self.find(&mut talk, at).await? {
                Some(row) if row.folder => Ok(()),
                Some(_) => Err(Error::conflict("the folder")),
                None => talk.done(&format!("MKD {path}")).await.map(|_| ()),
            }
        };
        let made = made.await;
        self.give(talk, &made);
        made
    }

    async fn rename(&self, from: &str, to: &str, what: Seen<'_>) -> Result<()> {
        let mut talk = self.talk().await?;
        let renamed = async {
            if !self.is(&mut talk, from, what).await? {
                return Err(Error::not_found("it"));
            }
            if self.find(&mut talk, to).await?.is_some() {
                return Err(Error::conflict("it"));
            }
            let (from, to) = (self.path(&talk, from), self.path(&talk, to));
            talk.done(&format!("RNFR {from}")).await?;
            talk.done(&format!("RNTO {to}")).await?;
            Ok(())
        };
        let renamed = renamed.await;
        self.give(talk, &renamed);
        renamed
    }

    async fn remove(&self, at: &str, what: Seen<'_>) -> Result<()> {
        let mut talk = self.talk().await?;
        let path = self.path(&talk, at);
        let removed = async {
            if self.find(&mut talk, at).await?.is_none() {
                return Ok(());
            }
            if !self.is(&mut talk, at, what).await? {
                return Err(Error::conflict("it"));
            }
            match what {
                Seen::File(_) => talk.done(&format!("DELE {path}")).await?,
                // Some servers remove a folder with all that is in it.
                Seen::Folder if !self.rows(&mut talk, at).await?.is_empty() => {
                    return Err(Error::conflict("the folder"));
                }
                Seen::Folder => {
                    // Not from inside of it.
                    talk.done("CWD /").await?;
                    talk.done(&format!("RMD {path}")).await?
                }
            };
            Ok(())
        };
        let removed = removed.await;
        self.give(talk, &removed);
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, folder: bool, bytes: u64, written: &str) -> Row {
        Row {
            name: name.into(),
            folder,
            bytes,
            written: written.into(),
            changed: digits(written),
        }
    }

    #[test]
    fn reads_lists_for_programs() {
        assert_eq!(
            Row::machine("type=file;size=12;modify=20261224123000;UNIX.mode=0644; a  b.md"),
            Some(row("a  b.md", false, 12, "20261224123000"))
        );
        assert_eq!(
            Row::machine("Type=dir;Modify=20261224123000.123; Plans"),
            Some(row("Plans", true, 0, "20261224123000.123"))
        );
        for other in [
            "type=cdir; .",
            "type=pdir; ..",
            "type=OS.unix=slink:/etc; x",
            "",
            "x",
        ] {
            assert_eq!(Row::machine(other), None, "{other}");
        }
    }

    #[test]
    fn reads_lists_for_people() {
        let unix = |line: &str| Row::people(line).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(
            unix("-rw-r--r--   1 sam  staff      12 Dec 24 12:30 a  b.md"),
            row("a  b.md", false, 12, "Dec 24 12:30")
        );
        assert_eq!(
            unix("drwxr-xr-x+  3 1000 1000     4096 Jan  1  2025 12"),
            row("12", true, 4096, "Jan 1 2025")
        );
        assert_eq!(
            unix("12-24-26  12:30PM       <DIR>          My Plans"),
            row("My Plans", true, 0, "12-24-26 12:30PM")
        );
        assert_eq!(
            unix("12-24-26  12:30PM                 1234 a.txt"),
            row("a.txt", false, 1234, "12-24-26 12:30PM")
        );
        for other in [
            "total 12",
            "",
            "lrwxrwxrwx 1 a b 3 Dec 24 12:30 x -> y",
            "d",
        ] {
            assert_eq!(Row::people(other), None, "{other}");
        }
    }

    #[test]
    fn finds_the_port_and_not_the_address() {
        assert_eq!(
            port("Entering Extended Passive Mode (|||50123|)"),
            Some(50123)
        );
        assert_eq!(
            port("Entering Passive Mode (10,0,0,5,195,203)."),
            Some(50123)
        );
        assert_eq!(
            quoted("\"/home/s\"\"m\" is here").as_deref(),
            Some("/home/s\"m")
        );
        for other in ["ok", "(1,2,3)", "(10,0,0,5,900,1)", "(|||x|)"] {
            assert_eq!(port(other), None, "{other}");
        }
    }
}
