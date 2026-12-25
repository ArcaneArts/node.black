//! A small mail server, with IMAP to read and SMTP to send, for tests and for
//! the demo.
//!
//! It listens on this computer only. Mail to an address it does not have is
//! refused, so nothing sent through it can ever reach a real person.
//!
//! It can also play servers that are hard to live with: slow ones, ones that
//! hang up halfway, that lack what others have, that renumber everything, or
//! that say things that are not true. See [`Abilities`] and [`Faults`].
//!
//! Usually everything is in memory and gone when it stops. [`Server::open`]
//! keeps it in a folder.

mod imap;
mod keep;
mod smtp;
mod state;
mod words;

pub use state::{Abilities, Bytes, Faults, Lie, Received, Seen};

use keep::Keep;
use state::{Account, Folder, State};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// A running server. It stops when this is dropped.
pub struct Server {
    /// The port that IMAP listens on.
    pub imap: u16,
    /// The port that SMTP listens on.
    pub smtp: u16,
    shared: Arc<Shared>,
    doors: Vec<JoinHandle<()>>,
}

pub(crate) struct Shared {
    state: Mutex<State>,
    /// Where it is kept, if it is. Always taken after the state.
    keep: Option<Mutex<Keep>>,
    /// What it calls itself.
    name: String,
    /// Goes up with every change, so that waiting clients look again.
    news: watch::Sender<u64>,
}

impl Shared {
    pub(crate) fn look(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Changes something, and tells everybody who is waiting.
    pub(crate) fn change<T>(&self, how: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.look();
        let out = how(&mut state);
        if let Some(keep) = &self.keep {
            let mut keep = keep.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = keep.save(&mut state) {
                // It goes on with what is in memory, and tries again with the
                // next change.
                eprintln!("{} could not write down its mail: {e}", self.name);
            }
        }
        drop(state);
        self.news.send_modify(|n| *n += 1);
        out
    }
    pub(crate) fn news(&self) -> watch::Receiver<u64> {
        self.news.subscribe()
    }
}

impl Server {
    /// Starts one on free ports.
    pub async fn start(abilities: Abilities) -> std::io::Result<Self> {
        Self::start_on(abilities, 0, 0).await
    }

    /// Starts one on these ports.
    pub async fn start_on(abilities: Abilities, imap: u16, smtp: u16) -> std::io::Result<Self> {
        let state = State::new(abilities);
        Self::run("Test server", state, None, imap, smtp).await
    }

    /// Starts one that keeps its accounts and their mail in a folder, and has
    /// what was there before. `name` is what it calls itself, such as
    /// `mail.tidewater.example`.
    ///
    /// It is an error if something in the folder cannot be read. A server that
    /// comes back without its mail tells everybody that it was deleted.
    pub async fn open(
        folder: &Path,
        name: &str,
        abilities: Abilities,
        imap: u16,
        smtp: u16,
    ) -> std::io::Result<Self> {
        let mut state = State::new(abilities);
        let keep = Keep::open(folder, &mut state)?;
        Self::run(name, state, Some(keep), imap, smtp).await
    }

    /// Whether somebody has this address.
    pub fn has(&self, address: &str) -> bool {
        let address = address.to_lowercase();
        self.shared.look().accounts.contains_key(&address)
    }

    async fn run(
        name: &str,
        state: State,
        keep: Option<Keep>,
        imap: u16,
        smtp: u16,
    ) -> std::io::Result<Self> {
        let reading = TcpListener::bind(("127.0.0.1", imap)).await?;
        let sending = TcpListener::bind(("127.0.0.1", smtp)).await?;
        let (imap, smtp) = (reading.local_addr()?.port(), sending.local_addr()?.port());
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            keep: keep.map(Mutex::new),
            name: name.to_owned(),
            news: watch::Sender::new(0),
        });
        let (a, b) = (shared.clone(), shared.clone());
        let doors = vec![
            tokio::spawn(async move {
                while let Ok((client, _)) = reading.accept().await {
                    let shared = a.clone();
                    a.change(|s| s.connections += 1);
                    if a.look().faults.closed {
                        continue;
                    }
                    tokio::spawn(async move { imap::serve(client, shared).await });
                }
            }),
            tokio::spawn(async move {
                while let Ok((client, _)) = sending.accept().await {
                    let shared = b.clone();
                    if b.look().faults.closed {
                        continue;
                    }
                    tokio::spawn(async move { smtp::serve(client, shared).await });
                }
            }),
        ];
        Ok(Self {
            imap,
            smtp,
            shared,
            doors,
        })
    }

    /// Adds somebody, with the usual folders.
    pub fn add(&self, address: &str, password: &str) {
        self.shared.change(|s| {
            let account = Account::new(password, s.abilities.gmail, &mut s.validity);
            s.accounts.insert(address.to_lowercase(), account);
        });
    }

    /// Makes mail to one address arrive at another.
    pub fn alias(&self, from: &str, to: &str) {
        let (from, to) = (from.to_lowercase(), to.to_lowercase());
        self.shared.change(|s| s.aliases.insert(from, to));
    }

    /// Adds a folder.
    pub fn add_folder(&self, address: &str, name: &str) {
        self.shared.change(|s| {
            s.validity += 1;
            let folder = Folder::new(None, s.validity);
            if let Some(account) = s.accounts.get_mut(address) {
                account.folders.insert(name.into(), folder);
            }
        });
    }

    /// Puts a message in a folder, with flags such as `\Seen`. `at` is when it
    /// arrived, in seconds since 1970. Returns its number.
    pub fn put(
        &self,
        address: &str,
        folder: &str,
        at: i64,
        flags: &[&str],
        message: impl Into<Bytes>,
    ) -> u32 {
        let message = message.into();
        self.shared
            .change(|s| s.put(address, folder, at, flags, message))
    }

    /// Puts many in at once.
    pub fn put_many(
        &self,
        address: &str,
        folder: &str,
        messages: impl IntoIterator<Item = (i64, Vec<&'static str>, Bytes)>,
    ) {
        self.shared.change(|s| {
            for (at, flags, message) in messages {
                s.put(address, folder, at, &flags, message);
            }
        });
    }

    /// Everything in a folder.
    pub fn folder(&self, address: &str, folder: &str) -> Vec<Seen> {
        let state = self.shared.look();
        let found = state.accounts.get(address);
        let found = found.and_then(|a| a.folders.get(folder));
        let all = found.into_iter().flat_map(|f| &f.messages);
        all.map(|m| m.seen()).collect()
    }

    /// The names of somebody's folders.
    pub fn folders(&self, address: &str) -> Vec<String> {
        let state = self.shared.look();
        let found = state.accounts.get(address).into_iter();
        found.flat_map(|a| a.folders.keys().cloned()).collect()
    }

    /// Sets or takes away a flag, as another program would.
    pub fn flag(&self, address: &str, folder: &str, uid: u32, flag: &str, on: bool) {
        self.shared.change(|s| {
            if let Some(folder) = s.folder(address, folder) {
                folder.flag(uid, flag, on);
            }
        });
    }

    /// Moves a message, as another program would.
    pub fn shift(&self, address: &str, from: &str, uid: u32, to: &str) {
        self.shared.change(|s| s.shift(address, from, &[uid], to));
    }

    /// Removes a message for good.
    pub fn remove(&self, address: &str, folder: &str, uid: u32) {
        self.shared.change(|s| {
            if let Some(folder) = s.folder(address, folder) {
                folder.remove(&[uid]);
            }
        });
    }

    /// Gives every message in a folder another number and says so, as a server
    /// does after it was restored from a backup.
    pub fn renumber(&self, address: &str, folder: &str) {
        self.shared.change(|s| {
            s.validity += 1;
            let validity = s.validity;
            if let Some(folder) = s.folder(address, folder) {
                folder.renumber(validity);
            }
        });
    }

    /// Changes a password.
    pub fn password(&self, address: &str, password: &str) {
        self.shared.change(|s| {
            if let Some(account) = s.accounts.get_mut(address) {
                account.password = password.into();
            }
        });
    }

    /// Everything that was accepted for sending, in order.
    pub fn received(&self) -> Vec<Received> {
        self.shared.look().received.clone()
    }

    /// Every IMAP command it was given, without passwords.
    pub fn asked(&self) -> Vec<String> {
        self.shared.look().asked.clone()
    }

    /// How often somebody connected over IMAP.
    pub fn connections(&self) -> usize {
        self.shared.look().connections
    }

    /// Makes it misbehave from now on.
    pub fn fault(&self, how: impl FnOnce(&mut Faults)) {
        self.shared.change(|s| how(&mut s.faults));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        for door in &self.doors {
            door.abort();
        }
    }
}
