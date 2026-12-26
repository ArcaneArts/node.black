//! SSH, for kinds of node with a protocol of their own, such as repositories.
//!
//! Whoever has the private half of a key that is on an account gets in as that
//! account, with the limits of that connection. A command is the name of a
//! protocol and the path of a node, such as `git-upload-pack '/team/code'`.
//! Which protocols there are is up to the drivers. There is no shell, there are
//! no files, and nothing is forwarded.
//!
//! It is one more door to the same rooms. Who may open what, and what somebody
//! hears who may not, is the same as over HTTP, in [`protocols`](crate::protocols).
//! Whoever is connected counts in the same crowd.
//!
//! Whoever has not signed in can make a server compute, because both sides agree on
//! a key first. So this door has threads of its own, and strangers may only send
//! what it takes to sign in.

use crate::crowd::{Seat, Seated};
use crate::door::Door;
use crate::guard::{Network, Who};
use crate::protocols::{ask_git, node_at, nothing};
use nbk_core::{Caller, Error, OverSsh, Result, Target};
use nbk_driver::{Ask, Body};
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey};
use russh::server::{
    self, Auth, ChannelOpenHandle, Config, Handler, Msg, PublicKeyOffer, Session, VerifiedPublicKey,
};
use russh::{
    Channel, ChannelId, ChannelOpenFailure, ChannelWriteHalf, Disconnect, MethodKind, MethodSet,
    Preferred, Pty, SshId, compression, kex, mac,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{self, Write};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf, copy};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

/// How long somebody may take to sign in.
const ASKING: Duration = Duration::from_secs(30);
/// How long commands that are running get when the program ends.
const ENDING: Duration = Duration::from_secs(10);
/// How many may be signing in at once, and how many of them from one network.
/// One more is sent away.
const STRANGERS: usize = 200;
const FROM_ONE: usize = 10;
/// How much somebody may send before they are in. Twenty long keys with a signature
/// each are less than half of it. The library agrees on new keys as often as a
/// stranger likes, which this ends as well.
const EARLY: usize = 64 * 1024;
/// How many threads this door has.
const THREADS: usize = 2;
/// How many keys somebody may try. People have a handful, and there is nothing
/// to guess.
const KEYS: usize = 20;
/// How many commands may run at once over one connection.
const AT_ONCE: usize = 16;
/// How often to ask whether the other side is still there, and how often it may
/// not answer. Git can be silent for long while it works.
const STILL_THERE: Duration = Duration::from_secs(30);
const SILENT: usize = 4;
/// How long somebody may stay who runs nothing.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How much is under way from the client to the driver.
const PART: usize = 64 * 1024;

/// The key that tells people that this is the same server as last time.
pub struct HostKey(PrivateKey);

impl HostKey {
    /// Reads the one in this folder, or makes it the first time.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let file = folder.join("host_key");
        let wrong =
            |e: &dyn std::fmt::Display| io::Error::other(format!("{}: {e}", file.display()));
        match std::fs::read_to_string(&file) {
            Ok(text) => return Ok(Self(PrivateKey::from_openssh(text).map_err(|e| wrong(&e))?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(wrong(&e)),
        }
        std::fs::create_dir_all(folder)?;
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(|e| wrong(&e))?;
        let pair = russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&seed);
        let key = PrivateKey::from(pair);
        let text = key.to_openssh(LineEnding::LF).map_err(|e| wrong(&e))?;
        // Written next to it first, so that half a key is never taken for one.
        // Nobody else on this computer may read it.
        let mut new = tempfile::Builder::new().prefix("new").tempfile_in(folder)?;
        new.write_all(text.as_bytes())?;
        new.as_file().sync_all()?;
        new.persist_noclobber(&file).map_err(|e| e.error)?;
        Ok(Self(key))
    }

    /// What `ssh` shows when somebody connects for the first time.
    pub fn fingerprint(&self) -> String {
        self.0.fingerprint(HashAlg::Sha256).to_string()
    }

    /// What people are told about this door, at this port.
    pub fn told(&self, port: u16) -> OverSsh {
        OverSsh {
            port,
            fingerprint: self.fingerprint(),
            key: self.0.public_key().to_openssh().unwrap_or_default(),
        }
    }
}

/// Named one by one. What the library takes by itself depends on what other parts
/// of the program ask of it, and some of that is old or slow.
const AGREEING: &[kex::Name] = &[
    kex::MLKEM768X25519_SHA256,
    kex::CURVE25519,
    kex::CURVE25519_PRE_RFC_8731,
    kex::EXTENSION_SUPPORT_AS_SERVER,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
];
const CHECKING: &[mac::Name] = &[mac::HMAC_SHA512_ETM, mac::HMAC_SHA256_ETM];

fn config(key: HostKey) -> Config {
    // RSA only with a hash that is still good.
    let old = |algorithm: &Algorithm| matches!(algorithm, Algorithm::Rsa { hash: None });
    let keys = Preferred::DEFAULT
        .key
        .iter()
        .filter(|key| !old(key))
        .cloned();
    Config {
        server_id: SshId::Standard(Cow::Borrowed("SSH-2.0-node.black")),
        methods: MethodSet::from(&[MethodKind::PublicKey][..]),
        // Somebody with ten keys would otherwise wait ten seconds, and there is
        // nothing to guess in a public key.
        auth_rejection_time: Duration::from_millis(50),
        auth_rejection_time_initial: Some(Duration::ZERO),
        max_auth_attempts: KEYS,
        inactivity_timeout: None,
        keepalive_interval: Some(STILL_THERE),
        keepalive_max: SILENT,
        nodelay: true,
        keys: vec![key.0],
        preferred: Preferred {
            kex: Cow::Borrowed(AGREEING),
            mac: Cow::Borrowed(CHECKING),
            key: keys.collect(),
            // Git compresses by itself.
            compression: Cow::Borrowed(&[compression::NONE]),
            ..Preferred::DEFAULT
        },
        ..Config::default()
    }
}

/// Answers whoever connects, until `end` is done. Then it finishes what is
/// running.
pub async fn ssh(
    listener: TcpListener,
    door: Arc<Door>,
    key: HostKey,
    end: impl Future<Output = ()>,
) {
    let own = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(THREADS)
        .thread_name("ssh")
        .enable_all()
        .build();
    let own = match own {
        Ok(own) => own,
        // Everything else goes on.
        Err(e) => return eprintln!("nbk: there is no SSH, because it has no threads: {e}"),
    };
    let config = Arc::new(config(key));
    let strangers = Arc::new(Strangers::default());
    let (ending, ended) = watch::channel(false);
    let mut visits = JoinSet::new();
    let mut end = std::pin::pin!(end);
    loop {
        let (stream, from) = tokio::select! {
            () = &mut end => break,
            Some(_) = visits.join_next() => continue,
            met = listener.accept() => match met {
                Ok((stream, from)) => (stream, Network::from(from.ip())),
                // Such as too many open files. It passes.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        let Some(place) = strangers.let_in(from) else {
            continue;
        };
        // Full, and everybody in it belongs here.
        let (Some(seat), Ok(stream)) = (door.crowd.enter(), stream.into_std()) else {
            continue;
        };
        let (door, config, ended) = (door.clone(), config.clone(), ended.clone());
        let visit = async move {
            // From here on the other threads look after it.
            if let Ok(stream) = TcpStream::from_std(stream) {
                tokio::select! {
                    () = visit(stream, door, config, place, seat.clone(), ended) => {}
                    () = seat.has_to_leave() => {}
                }
            }
        };
        visits.spawn_on(visit, own.handle());
    }
    drop(listener);
    ending.send_replace(true);
    let all = async { while visits.join_next().await.is_some() {} };
    // Whoever is not done by then is cut off, as `visits` is dropped.
    let _ = tokio::time::timeout(ENDING, all).await;
    drop(visits);
    own.shutdown_background();
}

/// A connection of somebody who may not send much until they are in.
struct Early {
    stream: Seated,
    left: usize,
    known: Arc<AtomicBool>,
}

impl AsyncRead for Early {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let strange = !self.known.load(Ordering::Acquire);
        if strange && self.left == 0 {
            return Poll::Ready(Err(io::Error::other("too much before signing in")));
        }
        let before = into.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(cx, into))?;
        if strange {
            self.left = self.left.saturating_sub(into.filled().len() - before);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Early {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// Those who are signing in, by the network they come from. Nobody can take
/// every place and keep the others out.
#[derive(Default)]
struct Strangers(Mutex<HashMap<Network, usize>>);

/// A place for somebody who is signing in, until this is dropped.
struct Place(Arc<Strangers>, Network);

impl Strangers {
    fn all(&self) -> MutexGuard<'_, HashMap<Network, usize>> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn let_in(self: &Arc<Self>, from: Network) -> Option<Place> {
        let mut all = self.all();
        if all.values().sum::<usize>() >= STRANGERS {
            return None;
        }
        let theirs = all.entry(from).or_default();
        if *theirs >= FROM_ONE {
            return None;
        }
        *theirs += 1;
        Some(Place(self.clone(), from))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Entry::Occupied(mut theirs) = self.0.all().entry(self.1) {
            *theirs.get_mut() -= 1;
            if *theirs.get() == 0 {
                theirs.remove();
            }
        }
    }
}

/// One connection, from the first byte to the last.
async fn visit(
    stream: TcpStream,
    door: Arc<Door>,
    config: Arc<Config>,
    place: Place,
    seat: Seat,
    mut ending: watch::Receiver<bool>,
) {
    let turns = Arc::new(Semaphore::new(AT_ONCE));
    let (known, mut is_known) = watch::channel(false);
    let early = Arc::new(AtomicBool::new(false));
    let stream = Early {
        stream: Seated::new(stream, seat.clone()),
        left: EARLY,
        known: early.clone(),
    };
    let guest = Guest {
        door,
        from: place.1,
        wrong: false,
        known,
        early,
        seat,
        turns: turns.clone(),
        who: None,
        protocol: None,
        open: HashMap::new(),
    };
    let started = tokio::time::timeout(ASKING, server::start_stream(config, stream, guest));
    let Ok(Ok((handle, session))) = started.await else {
        return;
    };
    // Dropping this ends the connection.
    let mut session = std::pin::pin!(session);
    tokio::select! {
        _ = &mut session => return,
        () = tokio::time::sleep(ASKING) => return,
        _ = is_known.wait_for(|known| *known) => {}
    }
    drop(place);
    tokio::select! {
        _ = &mut session => return,
        () = async {
            let _ = ending.wait_for(|ending| *ending).await;
            // Once nothing is running anymore.
            let _ = turns.acquire_many(AT_ONCE as u32).await;
        } => {}
        () = idle(&turns) => {}
    }
    let bye = "nothing is running, or the server is ending".into();
    let _ = handle
        .disconnect(Disconnect::ByApplication, bye, "en".into())
        .await;
    let _ = session.await;
}

/// Waits until nothing has been running for too long.
async fn idle(turns: &Semaphore) {
    const LOOKS: u32 = 20;
    let mut quiet = 0;
    while quiet < LOOKS {
        tokio::time::sleep(IDLE / LOOKS).await;
        quiet = match turns.available_permits() {
            AT_ONCE => quiet + 1,
            _ => 0,
        };
    }
}

/// Whoever is at the other end.
struct Guest {
    door: Arc<Door>,
    from: Network,
    /// Whether they offered a key that nobody here has. Counted once for each
    /// connection and not for each key, because people have several.
    wrong: bool,
    /// Once they have shown that a key is theirs.
    who: Option<Caller>,
    known: watch::Sender<bool>,
    early: Arc<AtomicBool>,
    seat: Seat,
    /// Which version of Git's protocol they want to speak.
    protocol: Option<String>,
    /// Channels where nothing runs yet.
    open: HashMap<ChannelId, Channel<Msg>>,
    turns: Arc<Semaphore>,
}

impl Guest {
    async fn enter(&self, key: &PublicKey, proven: bool) -> Result<Caller> {
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        self.door.accounts.enter_by_ssh_key(&print, proven).await
    }
}

impl Handler for Guest {
    type Error = russh::Error;

    /// They ask whether it is worth signing something with this key.
    async fn auth_publickey_offered(
        &mut self,
        _user: &str,
        offer: PublicKeyOffer<'_>,
    ) -> std::result::Result<Auth, Self::Error> {
        if self.enter(offer.public_key, false).await.is_ok() {
            return Ok(Auth::Accept);
        }
        // Nobody can guess a key. But keys are public, and somebody could find
        // out who has an account here by trying those of everybody.
        let first = !std::mem::replace(&mut self.wrong, true);
        let theirs = [Who::From(self.from)];
        if first && self.door.guard.may_try(&theirs, Instant::now()).is_err() {
            return Err(russh::Error::Disconnect);
        }
        Ok(Auth::reject())
    }

    /// They did sign it, and it was checked. The name they gave does not matter,
    /// because the key says who they are.
    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> std::result::Result<Auth, Self::Error> {
        let Ok(who) = self.enter(key.public_key, true).await else {
            return Ok(Auth::reject());
        };
        if self.wrong {
            self.door.guard.was_right(&[Who::From(self.from)]);
        }
        self.who = Some(who);
        self.early.store(true, Ordering::Release);
        self.seat.belongs();
        self.known.send_replace(true);
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if self.open.len() >= AT_ONCE {
            reply.reject(ChannelOpenFailure::ResourceShortage).await;
            return Ok(());
        }
        self.open.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        self.open.remove(&channel);
        Ok(())
    }

    async fn env_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        value: &str,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if name != "GIT_PROTOCOL" || value.len() > 200 {
            return session.channel_failure(channel);
        }
        self.protocol = Some(value.to_owned());
        session.channel_success(channel)
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        let command = String::from_utf8_lossy(command).into_owned();
        self.start(id, Some(command), session)
    }

    // The library leaves what it has no answer for open, and the client would
    // wait for one forever.

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _columns: u32,
        _rows: u32,
        _width: u32,
        _height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        session.channel_failure(channel)
    }

    async fn x11_request(
        &mut self,
        channel: ChannelId,
        _once: bool,
        _protocol: &str,
        _cookie: &str,
        _screen: u32,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        session.channel_failure(channel)
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        _name: &str,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        session.channel_failure(channel)
    }

    /// They only typed `ssh` and the name of the server.
    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        self.start(id, None, session)
    }
}

impl Guest {
    fn start(
        &mut self,
        id: ChannelId,
        command: Option<String>,
        session: &mut Session,
    ) -> std::result::Result<(), russh::Error> {
        let turn = self.turns.clone().try_acquire_owned();
        let (Some(who), Ok(turn)) = (self.who.clone(), turn) else {
            return session.channel_failure(id);
        };
        let Some(channel) = self.open.remove(&id) else {
            return session.channel_failure(id);
        };
        session.channel_success(id)?;
        let (door, protocol) = (self.door.clone(), self.protocol.clone());
        tokio::spawn(async move {
            let _turn = turn;
            run(door, who, command, protocol, channel).await;
        });
        Ok(())
    }
}

/// Runs one command and says how it went. Errors go where people see them, next
/// to what the protocol itself says.
async fn run(
    door: Arc<Door>,
    who: Caller,
    command: Option<String>,
    protocol: Option<String>,
    channel: Channel<Msg>,
) {
    let (mut hear, say) = channel.split();
    let (mut to, from) = tokio::io::duplex(PART);
    // Never waited for. The other side can keep this open for as long as it
    // likes, and `from` is dropped when the answer is over.
    let hearing = tokio::spawn(async move {
        let _ = copy(&mut hear.make_reader(), &mut to).await;
        let _ = to.shutdown().await;
        // Hears about the end of the connection, also if nobody reads.
        while hear.wait().await.is_some() {}
    });
    let status = match answer(&door, &who, command, protocol, from, &say).await {
        Ok(()) => 0,
        Err(why) => {
            let _ = say
                .extended_data_bytes(1, format!("node.black: {why}\n"))
                .await;
            1
        }
    };
    let _ = say.eof().await;
    let _ = say.exit_status(status).await;
    let _ = say.close().await;
    hearing.abort();
}

async fn answer(
    door: &Door,
    who: &Caller,
    command: Option<String>,
    protocol: Option<String>,
    from: DuplexStream,
    say: &ChannelWriteHalf<Msg>,
) -> std::result::Result<(), String> {
    let Some(command) = command else {
        // Whose it is, so that people notice if theirs is on the account of somebody
        // else.
        let user = door.accounts.account(who.user.as_str()).await;
        let name = user.map_err(|e| e.to_string())?.name;
        return Err(format!(
            "this key works, for {name}. There is no shell here, only repositories."
        ));
    };
    let (name, path) = parse(&command).ok_or("there is no such command here")?;
    let at = place(&path).ok_or_else(|| explain(&nothing(), &path))?;
    let ask = Ask {
        method: "SSH".into(),
        path: name,
        query: String::new(),
        headers: Vec::from_iter(protocol.map(|version| ("git-protocol".into(), version))),
        body: Body {
            bytes: None,
            from: Box::new(from),
        },
    };
    let answer = ask_git(door, who, &at, ask).await;
    let mut answer = answer.map_err(|e| explain(&e, &path))?;
    let mut to = say.make_writer();
    let sent = copy(&mut answer.body.from, &mut to).await;
    sent.map_err(|e| format!("the connection broke off: {e}"))?;
    to.flush().await.map_err(|e| e.to_string())
}

/// What went wrong, for whoever reads it in a terminal. Something that is not
/// there and something they cannot open sound the same.
fn explain(e: &Error, path: &str) -> String {
    match e {
        Error::NotFound { .. } => {
            format!("there is no repository at {path}, or you cannot open it")
        }
        Error::NoAccess { .. } => format!("you can read {path}, but not change it"),
        Error::SignedOut | Error::CutOff => "this key does not work anymore".into(),
        e => e.to_string(),
    }
}

/// Takes `git-upload-pack '/team/code'` apart, and the older way with a space
/// after `git`. The path comes the way Git writes it for a shell.
fn parse(command: &str) -> Option<(String, String)> {
    let (mut name, mut rest) = command.trim().split_once(' ')?;
    let joined;
    if name == "git" {
        let (second, further) = rest.trim_start().split_once(' ')?;
        joined = format!("git-{second}");
        (name, rest) = (&joined, further);
    }
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if name.is_empty() || !name.chars().all(fine) {
        return None;
    }
    let mut path = String::new();
    let (mut quoted, mut letters) = (false, rest.trim().chars());
    while let Some(letter) = letters.next() {
        match letter {
            '\'' => quoted = !quoted,
            '\\' if !quoted => path.push(letters.next()?),
            // More than one word.
            c if c.is_whitespace() && !quoted => return None,
            c => path.push(c),
        }
    }
    (!quoted).then(|| (name.to_owned(), path))
}

/// Where a path leads, with or without the first slash, as in
/// `git@example.org:team/code`. People are used to writing `.git` at the end.
fn place(path: &str) -> Option<Target> {
    let path = path.trim_matches('/');
    node_at(path.strip_suffix(".git").unwrap_or(path))
}

#[cfg(test)]
mod tests {
    use super::{FROM_ONE, Network, STRANGERS, Strangers, parse, place};
    use std::net::IpAddr;
    use std::sync::Arc;

    #[test]
    fn commands() {
        let both = |command| {
            let (name, path) = parse(command)?;
            Some(format!("{name} {path}"))
        };
        for (command, expected) in [
            ("git-upload-pack '/team/code'", "git-upload-pack /team/code"),
            ("git-receive-pack 'code.git'", "git-receive-pack code.git"),
            ("git upload-pack '/a b'", "git-upload-pack /a b"),
            (r"git-upload-pack '/it'\''s'", "git-upload-pack /it's"),
            (r"git-upload-pack '/wow'\!''", "git-upload-pack /wow!"),
            ("git-upload-pack /plain", "git-upload-pack /plain"),
        ] {
            assert_eq!(both(command).as_deref(), Some(expected), "{command}");
        }
        for command in [
            "",
            "git",
            "git-upload-pack",
            "git-upload-pack 'open",
            "git-upload-pack '/a' '/b'",
            "git-upload-pack /a; rm -rf /",
            "/bin/sh -c 'x'",
            "scp -t /",
        ] {
            assert_eq!(both(command), None, "{command}");
        }
    }

    #[test]
    fn nobody_takes_every_place() {
        let strangers = Arc::new(Strangers::default());
        let from = |text: &str| Network::from(text.parse::<IpAddr>().unwrap());
        let mut one: Vec<_> = (0..FROM_ONE as u32)
            .map(|n| strangers.let_in(from(&format!("2001:db8::{n:x}"))))
            .collect();
        assert!(one.iter().all(Option::is_some));
        assert!(strangers.let_in(from("2001:db8::ffff")).is_none());
        let other = strangers.let_in(from("192.0.2.1"));
        assert!(other.is_some());
        one.pop();
        assert!(strangers.let_in(from("2001:db8::ffff")).is_some());
        let rest: Vec<_> = (0..STRANGERS as u32)
            .filter_map(|n| strangers.let_in(from(&format!("10.0.{}.{}", n / 250, n % 250))))
            .collect();
        assert_eq!(one.len() + 1 + rest.len(), STRANGERS);
        drop((one, other, rest));
        assert!(strangers.all().is_empty());
    }

    #[test]
    fn paths() {
        let same = [
            ("/team/code", "/team/code"),
            ("team/code.git", "/team/code"),
            ("/team/code.git/", "/team/code"),
            ("/node:k29x", "node:k29x"),
            ("node:k29x.git", "node:k29x"),
        ];
        for (path, expected) in same {
            assert_eq!(place(path), expected.parse().ok(), "{path}");
        }
        assert_eq!(place("/team/../code"), None);
    }
}
