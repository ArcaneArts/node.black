//! The files of a computer, with the operations that everything in the tree has.

use crate::Hands;
use crate::lines::{Line, Not};
use nbk_core::op::{Create, List, Move, Read, Write};
use nbk_core::{
    Bytes, Caller, Contents, Entry, Error, Made, NodeId, Page, Result, Target, check_name,
    free_name, name_key,
};
use nbk_driver::{Blob, Fields, What};
use nbk_link::files::{self, Do, Said, Thing};
use nbk_link::{Piece, link};
use nbk_tree::Inside;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

/// How many are on a page when nobody says, and at most.
const PAGE: usize = 200;
const LONGEST_PAGE: usize = 1000;
/// The longest text that an answer has in it.
const LONGEST_TEXT: u64 = 1 << 20;
/// How long to wait for a computer that went away in the middle of a file.
const BACK: Duration = Duration::from_secs(300);
/// How many pieces wait for whoever reads.
const WAITING: usize = 4;
/// How many names to try for something whose name is taken.
const NAMES: usize = 50;

/// How something on a computer is told to the tree.
fn as_thing(thing: Thing) -> nbk_driver::Thing {
    let mut facts = Fields::new();
    // They would be kept with the computer, where people read them who may not know
    // that there is such a file.
    facts.insert("no_comments".into(), true.into());
    if thing.link {
        facts.insert("link".into(), true.into());
    }
    if !thing.change {
        facts.insert("only_look".into(), true.into());
    }
    nbk_driver::Thing {
        path: thing.path,
        what: match thing.what {
            files::What::Folder => What::Folder,
            files::What::File => What::File,
            files::What::Other => What::Other("other".into()),
        },
        bytes: thing.bytes,
        changed: thing.changed,
        facts,
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn below(folder: &str, name: &str) -> String {
    format!("{folder}/{name}")
}

/// Whether something has a name that the tree could give it. `/` would lead further.
fn check(name: &str) -> Result<()> {
    check_name(name)?;
    match name.contains('/') {
        true => Err(Error::bad_input("name", "cannot have a / in it")),
        false => Ok(()),
    }
}

/// An ID for an upload that is the same whenever the same request comes.
pub(crate) fn id_of(request: Option<&str>) -> Result<String> {
    if let Some(request) = request {
        // Somebody chose this, and it becomes a part of a name over there.
        let fine = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        if (8..=60).contains(&request.len()) && request.bytes().all(fine) {
            return Ok(request.to_owned());
        }
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|e| Error::broken(e.to_string()))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Contents that are on this disk, on their way to a computer.
struct Spooled {
    file: std::fs::File,
    bytes: u64,
}

/// Contents that arrive from a computer. Nothing is asked for before somebody reads.
struct Arriving {
    from: mpsc::Receiver<io::Result<bytes::Bytes>>,
    begin: Arc<Notify>,
    now: bytes::Bytes,
}

impl io::Read for Arriving {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.now.is_empty() {
            self.begin.notify_one();
            match self.from.blocking_recv() {
                Some(next) => self.now = next?,
                None => return Ok(0),
            }
        }
        let long = into.len().min(self.now.len());
        into[..long].copy_from_slice(&self.now.split_to(long));
        Ok(long)
    }
}

impl Hands {
    /// Whether something is on a computer that they may use, or in a place that only
    /// looks like it.
    pub(crate) async fn on_computer(&self, caller: &Caller, at: &Target) -> Result<Option<Inside>> {
        let inside = self.0.dials.tree().inside(caller, at).await?;
        Ok(inside.filter(|it| !it.path.is_empty()))
    }

    /// One question, and its one answer.
    async fn quick(&self, caller: &Caller, node: &NodeId, what: Do, at: &str) -> Result<Said> {
        let mut line = self.line(caller, node, false).await?;
        let said = async {
            line.ask(&what).await?;
            line.said().await
        };
        match said.await {
            Ok(said) => {
                line.done();
                Ok(said)
            }
            Err(no) => {
                if matches!(no, Not::No(..)) {
                    line.done();
                }
                Err(no.told(at))
            }
        }
    }

    async fn entry(&self, caller: &Caller, node: &NodeId, said: Said) -> Result<Entry> {
        let Said::One(thing) = said else {
            return Err(Error::refused("the computer gave an answer nobody knows"));
        };
        let tree = self.0.dials.tree();
        let shown = tree
            .show_things(caller, node, vec![as_thing(thing)])
            .await?;
        let mut shown = shown.into_iter();
        shown.next().ok_or_else(|| Error::broken("nothing to show"))
    }

    pub(crate) async fn get_file(&self, caller: &Caller, it: &Inside) -> Result<Entry> {
        let get = Do::Get {
            at: it.path.clone(),
        };
        let said = self.quick(caller, &it.node, get, &it.path).await?;
        self.entry(caller, &it.node, said).await
    }

    pub(crate) async fn list_files(
        &self,
        caller: &Caller,
        it: &Inside,
        ask: List,
    ) -> Result<Page<Entry>> {
        let limit = ask.limit.unwrap_or(PAGE).clamp(1, LONGEST_PAGE);
        let mut line = self.line(caller, &it.node, false).await?;
        let list = Do::List {
            at: it.path.clone(),
            after: ask.after,
            limit,
        };
        let found = async {
            line.ask(&list).await?;
            let mut all = Vec::new();
            loop {
                match line.said().await? {
                    Said::Things(some) if all.len() + some.len() <= limit => all.extend(some),
                    Said::Done {} => return Ok(all),
                    _ => return Err(Not::Over("the computer gave an odd answer".into())),
                }
            }
        };
        let all = match found.await {
            Ok(all) => all,
            Err(no) => return Err(no.told(&it.path)),
        };
        line.done();
        // Whatever they say, only what is in this folder is shown in it.
        let inside = |one: &Thing| match one.path.rsplit_once('/') {
            Some((folder, name)) => folder == it.path && !name.is_empty(),
            None => it.path.is_empty() && !one.path.is_empty(),
        };
        let next = all.last().filter(|_| all.len() == limit);
        let next = next.map(|last| name_of(&last.path).to_owned());
        let things = all.into_iter().filter(inside).map(as_thing).collect();
        let tree = self.0.dials.tree();
        let items = tree.show_things(caller, &it.node, things).await?;
        Ok(Page { items, next })
    }

    /// Opens a file, or a part of it. If the computer goes away in the middle, this
    /// waits for it, and goes on if the file is still the same.
    pub(crate) async fn open_file(
        &self,
        caller: &Caller,
        it: &Inside,
        ask: &Read,
    ) -> Result<(Contents, Bytes)> {
        if ask.rev.is_some() || ask.blob.is_some() {
            return Err(Error::unsupported(
                "earlier versions of files on a computer",
            ));
        }
        let name = name_of(&it.path).to_owned();
        if let Some(form) = &ask.r#as {
            let ending = name.rsplit_once('.').map(|(_, ending)| ending);
            if !ending.is_some_and(|ending| ending.eq_ignore_ascii_case(form)) {
                let what = "another form of a file on a computer. Copy it here first";
                return Err(Error::unsupported(what));
            }
        }
        let from = ask.from.unwrap_or(0);
        if ask.to.is_some_and(|to| to < from) {
            return Err(Error::bad_input("to", "is before the start"));
        }
        // Nothing of it yet. It only says what is there.
        let head = Do::Read {
            at: it.path.clone(),
            from: 0,
            to: Some(0),
            same: None,
        };
        let mut line = self.line(caller, &it.node, false).await?;
        let thing = async {
            line.ask(&head).await?;
            let Said::Head(thing) = line.said().await? else {
                return Err(Not::Over("the computer gave an odd answer".into()));
            };
            line.said().await?;
            Ok(thing)
        };
        let thing = thing.await;
        if matches!(thing, Ok(_) | Err(Not::No(..))) {
            line.done();
        }
        let thing = thing.map_err(|no| no.told(&it.path))?;
        let all = thing.bytes.unwrap_or_default();
        let to = ask.to.unwrap_or(all).min(all);
        let contents = Contents {
            name,
            rev: None,
            // No hash, and still something that is another one once it changed. It is
            // how a browser goes on with a download.
            blob: Some(Blob {
                id: format!("mark-{}", thing.mark),
                bytes: all,
            }),
            bytes: Some(to.saturating_sub(from)),
            text: None,
        };
        let (send, receive) = mpsc::channel(WAITING);
        let begin = Arc::new(Notify::new());
        let fetching = Fetching {
            hands: self.clone(),
            caller: caller.clone(),
            node: it.node.clone(),
            at: it.path.clone(),
            mark: thing.mark,
            from,
            to,
            send,
        };
        let waits = begin.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = waits.notified() => fetching.run().await,
                // Somebody only wanted to know how large it is.
                () = fetching.send.closed() => {}
            }
        });
        let bytes = Arriving {
            from: receive,
            begin,
            now: bytes::Bytes::new(),
        };
        Ok((contents, Box::new(bytes)))
    }

    /// The same for something short, as text.
    pub(crate) async fn read_file(
        &self,
        caller: &Caller,
        it: &Inside,
        ask: &Read,
    ) -> Result<Contents> {
        let (mut contents, bytes) = self.open_file(caller, it, ask).await?;
        if contents.bytes.is_some_and(|long| long <= LONGEST_TEXT) {
            let read = tokio::task::spawn_blocking(move || {
                let mut all = Vec::new();
                bytes.take(LONGEST_TEXT + 1).read_to_end(&mut all)?;
                Ok::<_, io::Error>(all)
            });
            let read = read.await.map_err(|e| Error::broken(e.to_string()))?;
            let read = read.map_err(|e| Error::refused(e.to_string()))?;
            contents.text = String::from_utf8(read).ok();
        }
        Ok(contents)
    }

    /// Puts what somebody sends on this disk first. It says how much it is, and can be
    /// read again from anywhere if the computer goes away in the middle.
    async fn spool(&self, mut bytes: Bytes) -> Result<Spooled> {
        let folder = self.0.folder.clone();
        let spooled = tokio::task::spawn_blocking(move || {
            let mut file = tempfile::tempfile_in(folder)?;
            let bytes = io::copy(&mut bytes, &mut file)?;
            Ok::<_, io::Error>(Spooled { file, bytes })
        });
        let spooled = spooled.await.map_err(|e| Error::broken(e.to_string()))?;
        spooled.map_err(|e| match e.kind() {
            io::ErrorKind::StorageFull => Error::Full {
                what: "the server".into(),
            },
            _ => Error::bad_input("contents", e.to_string()),
        })
    }

    /// Writes a file on a computer, and waits for it if it goes away in the middle.
    async fn put(
        &self,
        caller: &Caller,
        node: &NodeId,
        at: &str,
        (what, id): (&Spooled, &str),
        over: bool,
    ) -> Result<Said> {
        let until = Instant::now() + BACK;
        let mut began = false;
        loop {
            let link = self.0.link_of(node);
            let mut line = match self.line(caller, node, true).await {
                Ok(line) => line,
                // One that is not there at all says so at once.
                Err(e) if link.is_none() && !began => return Err(e),
                Err(e) => match broke(&e) {
                    Some(why) if self.0.is_back(node, link.as_deref(), &why, until).await => {
                        continue;
                    }
                    _ => return Err(e),
                },
            };
            began = true;
            let put = Do::Put {
                at: at.to_owned(),
                id: id.to_owned(),
                bytes: what.bytes,
                over,
                same: None,
            };
            let done = async {
                line.ask(&put).await?;
                let Said::Have(have) = line.said().await? else {
                    return Err(Not::Over("the computer gave an odd answer".into()));
                };
                let mut file = what.file.try_clone().map_err(here)?;
                file.seek(SeekFrom::Start(have)).map_err(here)?;
                let mut left = what.bytes.saturating_sub(have);
                while left > 0 {
                    let piece;
                    (file, piece) = read_piece(file).await.map_err(here)?;
                    if piece.is_empty() {
                        return Err(Not::Over("the contents are not here any more".into()));
                    }
                    left = left.saturating_sub(piece.len() as u64);
                    line.send(Piece::Bytes(piece)).await?;
                }
                line.said().await
            };
            match done.await {
                Ok(said) => {
                    line.done();
                    return Ok(said);
                }
                Err(Not::Over(why)) => {
                    drop(line);
                    if !self.0.is_back(node, link.as_deref(), &why, until).await {
                        return Err(Not::Over(why).told(at));
                    }
                }
                Err(no) => {
                    if matches!(no, Not::No(..)) {
                        line.done();
                    }
                    return Err(no.told(at));
                }
            }
        }
    }

    pub(crate) async fn write_file(
        &self,
        caller: &Caller,
        it: &Inside,
        ask: Write,
        bytes: Option<Bytes>,
        request: Option<&str>,
    ) -> Result<Entry> {
        if ask.blob.is_some() || ask.base.is_some() {
            return Err(Error::unsupported("versions of files on a computer"));
        }
        let text = ask.text.unwrap_or_default().into_bytes();
        let bytes = bytes.unwrap_or_else(|| Box::new(io::Cursor::new(text)));
        let (what, id) = (self.spool(bytes).await?, id_of(request)?);
        let said = self.put(caller, &it.node, &it.path, (&what, &id), true);
        let said = said.await?;
        self.entry(caller, &it.node, said).await
    }

    pub(crate) async fn create_file(
        &self,
        caller: &Caller,
        folder: &Inside,
        ask: Create,
        bytes: Option<Bytes>,
        request: Option<&str>,
    ) -> Result<Made> {
        check(&ask.name)?;
        let is_folder = match ask.kind.as_deref() {
            Some("folder") => true,
            None | Some("file") => false,
            Some(kind) => {
                let why = format!("a {kind} cannot be on a computer. Only files and folders can");
                return Err(Error::refused(why));
            }
        };
        if ask.blob.is_some() || ask.id.is_some() || !ask.input.is_empty() {
            return Err(Error::unsupported("that on a computer"));
        }
        let spooled = match is_folder {
            true => None,
            false => {
                let text = ask.text.unwrap_or_default().into_bytes();
                let bytes = bytes.unwrap_or_else(|| Box::new(io::Cursor::new(text)));
                Some(self.spool(bytes).await?)
            }
        };
        let id = id_of(request)?;
        let mut taken: Vec<String> = Vec::new();
        loop {
            let name = free_name(&ask.name, |key| taken.iter().any(|one| one == key));
            let at = below(&folder.path, &name);
            let made = match &spooled {
                None => {
                    let make = Do::Folder { at: at.clone() };
                    self.quick(caller, &folder.node, make, &at).await
                }
                Some(what) => {
                    self.put(caller, &folder.node, &at, (what, &id), false)
                        .await
                }
            };
            match made {
                Err(Error::Taken { .. }) if ask.rename && taken.len() < NAMES => {
                    taken.push(name_key(&name));
                }
                made => {
                    return Ok(Made {
                        entry: self.entry(caller, &folder.node, made?).await?,
                        reply: nbk_driver::Value::Null,
                    });
                }
            }
        }
    }

    pub(crate) async fn move_file(
        &self,
        caller: &Caller,
        it: &Inside,
        to: Option<Inside>,
        ask: &Move,
    ) -> Result<Entry> {
        let to = to.map(|to| match to.node == it.node {
            true => Ok(to.path),
            false => Err(elsewhere()),
        });
        let above = it.path.rsplit_once('/').map(|(above, _)| above.to_owned());
        let folder = match (to.transpose()?, above) {
            (Some(to), _) => to,
            (None, Some(above)) => above,
            (None, None) => {
                return Err(Error::refused("it is called what it is on the computer"));
            }
        };
        if let Some(name) = &ask.name {
            check(name)?;
        }
        let name = ask.name.as_deref().unwrap_or_else(|| name_of(&it.path));
        let mut taken: Vec<String> = Vec::new();
        loop {
            let name = free_name(name, |key| taken.iter().any(|one| one == key));
            let to = below(&folder, &name);
            let go = Do::Move {
                at: it.path.clone(),
                to: to.clone(),
            };
            match self.quick(caller, &it.node, go, &to).await {
                Err(Error::Taken { .. }) if ask.rename && taken.len() < NAMES => {
                    taken.push(name_key(&name));
                }
                moved => return self.entry(caller, &it.node, moved?).await,
            }
        }
    }

    pub(crate) async fn trash_file(&self, caller: &Caller, it: &Inside) -> Result<()> {
        let trash = Do::Trash {
            at: it.path.clone(),
        };
        self.quick(caller, &it.node, trash, &it.path)
            .await
            .map(drop)
    }
}

/// What is on a computer and what is in the tree are never moved into each other: the
/// one would be gone before the other is certain.
pub(crate) fn elsewhere() -> Error {
    Error::refused("it can only be moved on the same computer. Copy it, and then remove it")
}

fn here(e: io::Error) -> Not {
    Not::Over(format!("the contents cannot be read: {e}"))
}

/// Reads the next piece without holding up anybody else.
async fn read_piece(mut file: std::fs::File) -> io::Result<(std::fs::File, bytes::Bytes)> {
    let read = tokio::task::spawn_blocking(move || {
        let mut piece = vec![0; link::ROOM / 4];
        let long = file.read(&mut piece)?;
        piece.truncate(long);
        Ok::<_, io::Error>((file, piece.into()))
    });
    read.await.map_err(io::Error::other)?
}

/// Fetches a file, or a part of one.
struct Fetching {
    hands: Hands,
    caller: Caller,
    node: NodeId,
    at: String,
    mark: String,
    from: u64,
    to: u64,
    send: mpsc::Sender<io::Result<bytes::Bytes>>,
}

impl Fetching {
    async fn run(mut self) {
        let mut until = Instant::now() + BACK;
        while self.from < self.to {
            let before = self.from;
            let link = self.hands.0.link_of(&self.node);
            let no = match self.once().await {
                Ok(()) => return,
                Err(Some(no)) => no,
                // Nobody reads any more.
                Err(None) => return,
            };
            if self.from > before {
                until = Instant::now() + BACK;
            }
            let why = match &no {
                Fail::Not(Not::Over(why)) => Some(why.clone()),
                Fail::Not(Not::No(..)) => None,
                Fail::Error(e) => broke(e),
            };
            let (it, link) = (&self.hands.0, link.as_deref());
            let goes_on = match why {
                Some(why) => it.is_back(&self.node, link, &why, until).await,
                None => false,
            };
            if !goes_on {
                let e = match no {
                    Fail::Not(no) => no.told(&self.at),
                    Fail::Error(e) => e,
                };
                let _ = self.send.send(Err(io::Error::other(e.to_string()))).await;
                return;
            }
        }
    }

    async fn once(&mut self) -> std::result::Result<(), Option<Fail>> {
        let line = self.hands.line(&self.caller, &self.node, true).await;
        let mut line: Line = line.map_err(|e| Some(Fail::Error(e)))?;
        let fail = |no| Some(Fail::Not(no));
        let read = Do::Read {
            at: self.at.clone(),
            from: self.from,
            to: Some(self.to),
            same: Some(self.mark.clone()),
        };
        line.ask(&read).await.map_err(fail)?;
        let Said::Head(_) = line.said().await.map_err(fail)? else {
            return Err(fail(Not::Over("the computer gave an odd answer".into())));
        };
        loop {
            match line.next().await.map_err(fail)? {
                Piece::Bytes(bytes) => {
                    let long = bytes.len() as u64;
                    if long > self.to - self.from {
                        let why = "the computer sent more than there is";
                        return Err(fail(Not::Over(why.into())));
                    }
                    self.from += long;
                    self.send.send(Ok(bytes)).await.map_err(|_| None)?;
                }
                Piece::Note(note) => {
                    let said = serde_json::from_value(note);
                    match said {
                        Ok(Said::Done {}) if self.from == self.to => {
                            line.done();
                            return Ok(());
                        }
                        Ok(Said::No { why, text }) => {
                            line.done();
                            return Err(fail(Not::No(why, nbk_link::words::tidy(&text))));
                        }
                        _ => {
                            let why = "the computer gave an odd answer";
                            return Err(fail(Not::Over(why.into())));
                        }
                    }
                }
                Piece::End => return Err(fail(Not::Over(String::new()))),
            }
        }
    }
}

/// What was said at the end of a line that was not there any more, if that is why
/// something could not begin.
fn broke(e: &Error) -> Option<String> {
    match e {
        Error::Unavailable { .. } => Some(String::new()),
        Error::Refused { why } => Some(why.clone()),
        _ => None,
    }
}

enum Fail {
    Not(Not),
    Error(Error),
}
