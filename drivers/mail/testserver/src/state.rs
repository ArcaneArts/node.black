//! Accounts, folders and messages, in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

/// What the server says it can do. The default is a good modern server.
#[derive(Debug, Clone)]
pub struct Abilities {
    /// Tells a waiting client about new mail (`IDLE`).
    pub idle: bool,
    /// Moves messages in one step (`MOVE`).
    pub moves: bool,
    /// Says which number a message got (`UIDPLUS`).
    pub uidplus: bool,
    /// Says what changed since last time (`CONDSTORE`).
    pub condstore: bool,
    /// Gives search results in short (`ESEARCH`).
    pub esearch: bool,
    /// Says which folder is the trash and so on (`SPECIAL-USE`).
    pub special_use: bool,
    /// Lists folders with their numbers in one go (`LIST-STATUS`).
    pub list_status: bool,
    /// Keeps labels that people make up.
    pub keywords: bool,
    /// Has one folder with everything, and labels in place of folders, as Gmail
    /// does.
    pub gmail: bool,
    /// Files a copy of what was sent by itself, as Gmail does.
    pub files_sent: bool,
    /// Takes `AUTHENTICATE PLAIN`.
    pub plain: bool,
    /// Takes `LOGIN`.
    pub login: bool,
}

impl Default for Abilities {
    fn default() -> Self {
        Self {
            idle: true,
            moves: true,
            uidplus: true,
            condstore: true,
            esearch: true,
            special_use: true,
            list_status: true,
            keywords: true,
            gmail: false,
            files_sent: false,
            plain: true,
            login: true,
        }
    }
}

impl Abilities {
    /// A server from long ago, with nothing but the basics.
    pub fn old() -> Self {
        Self {
            idle: false,
            moves: false,
            uidplus: false,
            condstore: false,
            esearch: false,
            special_use: false,
            list_status: false,
            keywords: false,
            gmail: false,
            files_sent: false,
            plain: false,
            login: true,
        }
    }
    /// One that works like Gmail.
    pub fn gmail() -> Self {
        Self {
            gmail: true,
            files_sent: true,
            ..Self::default()
        }
    }
}

/// How the server misbehaves. The default is not at all.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// Hangs up on everybody who calls, without a word.
    pub closed: bool,
    /// Waits this long before each answer.
    pub slow: Duration,
    /// Hangs up after this many more bytes of answers over IMAP.
    pub cut_after: Option<usize>,
    /// Hangs up instead of answering this IMAP command, such as `MOVE`, but
    /// does it first. Once.
    pub cut_after_doing: Option<&'static str>,
    /// Says something untrue.
    pub lie: Option<Lie>,
    /// Lists the messages with these numbers like any other, and leaves them out
    /// when somebody asks for them.
    pub withholds: BTreeSet<u32>,
    /// Answers each `RCPT` with this.
    pub refuse_recipient: Option<&'static str>,
    /// Answers the end of a message with this, and does not take it.
    pub refuse_message: Option<&'static str>,
    /// Takes a message, and hangs up without saying so. Once.
    pub take_and_hang_up: bool,
    /// Takes a message, and says so only after this long.
    pub slow_to_say_taken: Duration,
    /// Hangs up in the middle of a message, without taking it. Once.
    pub hang_up_in_message: bool,
    /// Does not file what was sent, although it can.
    pub refuse_append: bool,
}

/// Something untrue that a server says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lie {
    /// That a message is four billion gigabytes.
    HugeMessage,
    /// That there are far more messages than there are.
    MoreThanThere,
    /// Answers about messages nobody asked for, with a number of 0.
    Unasked,
    /// Lines that are not IMAP at all.
    Nonsense,
    /// One line that never ends.
    EndlessLine,
    /// Parentheses in parentheses in parentheses.
    Nesting,
    /// Empty lines, for as long as anybody listens.
    EmptyLines,
}

/// The bytes of a message.
#[derive(Clone)]
pub enum Bytes {
    /// As they are.
    Here(Arc<[u8]>),
    /// Made when somebody asks, so that a large inbox does not take up memory.
    Made(fn(u32) -> Vec<u8>, u32),
}

impl Bytes {
    pub(crate) fn get(&self) -> Arc<[u8]> {
        match self {
            Self::Here(bytes) => bytes.clone(),
            Self::Made(make, n) => make(*n).into(),
        }
    }
}
impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Here(bytes.into())
    }
}
impl From<String> for Bytes {
    fn from(text: String) -> Self {
        Self::Here(text.into_bytes().into())
    }
}
impl From<&str> for Bytes {
    fn from(text: &str) -> Self {
        Self::Here(text.as_bytes().into())
    }
}

/// A message in a folder, as tests look at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// Its number.
    pub uid: u32,
    /// Its flags, sorted.
    pub flags: Vec<String>,
    /// Its labels, sorted. Only like Gmail.
    pub labels: Vec<String>,
    /// All of it.
    pub text: String,
}

/// A message that was sent through the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// Who signed in to send it.
    pub by: String,
    /// The sender's address.
    pub from: String,
    /// Who it goes to.
    pub to: Vec<String>,
    /// All of it.
    pub text: String,
}

pub(crate) struct State {
    pub abilities: Abilities,
    pub faults: Faults,
    pub accounts: BTreeMap<String, Account>,
    pub aliases: BTreeMap<String, String>,
    pub received: Vec<Received>,
    pub asked: Vec<String>,
    pub connections: usize,
    pub validity: u32,
}

pub(crate) struct Account {
    pub password: String,
    pub folders: BTreeMap<String, Folder>,
}

pub(crate) struct Folder {
    /// Such as `\Trash`.
    pub special: Option<&'static str>,
    pub validity: u32,
    pub next: u32,
    pub modseq: u64,
    pub messages: Vec<Message>,
}

#[derive(Clone)]
pub(crate) struct Message {
    pub uid: u32,
    pub flags: BTreeSet<String>,
    pub labels: BTreeSet<String>,
    pub at: i64,
    pub modseq: u64,
    pub bytes: Bytes,
    /// The name it is kept under, once it is.
    pub kept: Option<Arc<str>>,
}

impl Message {
    pub fn seen(&self) -> Seen {
        Seen {
            uid: self.uid,
            flags: self.flags.iter().cloned().collect(),
            labels: self.labels.iter().cloned().collect(),
            text: String::from_utf8_lossy(&self.bytes.get()).into_owned(),
        }
    }
}

/// Where Gmail keeps everything.
pub(crate) const ALL: &str = "[Gmail]/All Mail";

impl Account {
    pub fn new(password: &str, gmail: bool, validity: &mut u32) -> Self {
        let names: &[(&str, Option<&'static str>)] = if gmail {
            &[
                ("INBOX", None),
                (ALL, Some("\\All")),
                ("[Gmail]/Drafts", Some("\\Drafts")),
                ("[Gmail]/Sent Mail", Some("\\Sent")),
                ("[Gmail]/Spam", Some("\\Junk")),
                ("[Gmail]/Trash", Some("\\Trash")),
            ]
        } else {
            &[
                ("INBOX", None),
                ("Archive", Some("\\Archive")),
                ("Drafts", Some("\\Drafts")),
                ("Junk", Some("\\Junk")),
                ("Sent", Some("\\Sent")),
                ("Trash", Some("\\Trash")),
            ]
        };
        let folder = |(name, special): &(&str, Option<&'static str>)| {
            *validity += 1;
            ((*name).to_owned(), Folder::new(*special, *validity))
        };
        Self {
            password: password.into(),
            folders: names.iter().map(folder).collect(),
        }
    }
}

impl Folder {
    pub fn new(special: Option<&'static str>, validity: u32) -> Self {
        Self {
            special,
            validity,
            next: 1,
            modseq: 1,
            messages: Vec::new(),
        }
    }

    pub fn add(&mut self, mut message: Message) -> u32 {
        self.modseq += 1;
        message.uid = self.next;
        message.modseq = self.modseq;
        self.next += 1;
        self.messages.push(message);
        self.next - 1
    }

    pub fn find(&mut self, uid: u32) -> Option<&mut Message> {
        let at = self.messages.binary_search_by_key(&uid, |m| m.uid).ok()?;
        self.messages.get_mut(at)
    }

    pub fn flag(&mut self, uid: u32, flag: &str, on: bool) {
        self.change(uid, |m| match on {
            true => m.flags.insert(flag.into()),
            false => m.flags.remove(flag),
        });
    }

    /// Changes a message. The closure says whether anything is different now.
    pub fn change(&mut self, uid: u32, how: impl FnOnce(&mut Message) -> bool) {
        let modseq = self.modseq + 1;
        let Some(message) = self.find(uid) else {
            return;
        };
        if how(message) {
            message.modseq = modseq;
            self.modseq = modseq;
        }
    }

    pub fn remove(&mut self, uids: &[u32]) -> Vec<Message> {
        self.modseq += 1;
        let gone = |m: &mut Message| uids.contains(&m.uid);
        self.messages.extract_if(.., gone).collect()
    }

    pub fn renumber(&mut self, validity: u32) {
        self.validity = validity;
        self.next = 1;
        for mut message in std::mem::take(&mut self.messages) {
            message.uid = 0;
            self.add(message);
        }
    }
}

impl State {
    pub fn new(abilities: Abilities) -> Self {
        Self {
            abilities,
            faults: Faults::default(),
            accounts: BTreeMap::new(),
            aliases: BTreeMap::new(),
            received: Vec::new(),
            asked: Vec::new(),
            connections: 0,
            validity: 1000,
        }
    }

    pub fn folder(&mut self, address: &str, folder: &str) -> Option<&mut Folder> {
        self.accounts.get_mut(address)?.folders.get_mut(folder)
    }

    pub fn put(
        &mut self,
        address: &str,
        folder: &str,
        at: i64,
        flags: &[&str],
        bytes: Bytes,
    ) -> u32 {
        // Like Gmail, everything is in one folder and the rest are labels.
        let (folder, label) = match self.abilities.gmail {
            true => labelled(folder),
            false => (folder.to_owned(), None),
        };
        let message = Message {
            uid: 0,
            flags: flags.iter().map(|f| (*f).to_owned()).collect(),
            labels: label.into_iter().collect(),
            at,
            modseq: 0,
            bytes,
            kept: None,
        };
        match self.folder(address, &folder) {
            Some(folder) => folder.add(message),
            None => 0,
        }
    }

    /// Moves messages. Returns the validity of the target, and the old and new
    /// numbers.
    pub fn shift(
        &mut self,
        address: &str,
        from: &str,
        uids: &[u32],
        to: &str,
    ) -> Option<(u32, Vec<(u32, u32)>)> {
        let account = self.accounts.get_mut(address)?;
        if !account.folders.contains_key(to) {
            return None;
        }
        let gone = account.folders.get_mut(from)?.remove(uids);
        let target = account.folders.get_mut(to)?;
        let one = |m: Message| (m.uid, target.add(m));
        let numbers = gone.into_iter().map(one).collect();
        Some((target.validity, numbers))
    }
}

/// Which folder something is really in, and the label that stands for the
/// folder it seems to be in.
pub(crate) fn labelled(folder: &str) -> (String, Option<String>) {
    match folder {
        "INBOX" => (ALL.into(), Some("\\Inbox".into())),
        "[Gmail]/Sent Mail" => (ALL.into(), Some("\\Sent".into())),
        "[Gmail]/Drafts" => (ALL.into(), Some("\\Draft".into())),
        ALL | "[Gmail]/Trash" | "[Gmail]/Spam" => (folder.into(), None),
        other => (ALL.into(), Some(other.into())),
    }
}
