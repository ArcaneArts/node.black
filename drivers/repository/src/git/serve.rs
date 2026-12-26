//! Clone, fetch and push, for people's own Git.
//!
//! The work is done by Git's own server commands. This part connects them to
//! whoever is asking, and decides about pushes.
//!
//! # How a push is decided
//!
//! Git can hand the decision about every branch in a push to a hook called
//! `proc-receive`. Ours is a few lines of shell that connect Git to this
//! process, where the function the caller gave answers for each branch. Two
//! things made this the right hook:
//!
//! - It is asked once everything has arrived, so the answer can depend on the
//!   commits themselves, for example on whether history would be lost.
//! - If it cannot run, for whatever reason, Git refuses the push. The better
//!   known `update` hook is skipped in that case, and the push goes through.
//!
//! # When a push is confirmed
//!
//! Git flushes files and not the folders they are in. So the last four bytes of
//! the answer are held back until we have done that. Without them, the other
//! side reports a failure.

use super::run::{Run, stop, stop_push, wait, word};
use super::{Error, Id, RefChange, Repo, Result, disk, run};
use gix_object::bstr::ByteSlice;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Connects Git to this process. The order matters: once we have been asked
/// something, the way back is open.
const DECIDE: &str = r#"#!/bin/sh
exec 3<"$NBK_PUSH/answers" 4<&0
cat <&4 3<&- >"$NBK_PUSH/questions" &
exec cat <&3 4<&-
"#;

/// Notes down what really changed.
const DONE: &str = r#"#!/bin/sh
exec cat >"$NBK_PUSH/done"
"#;

/// Whoever sends more slowly than this many bytes a second uses up the time that
/// is meant for work. Slower than a bad connection on a train.
const SLOWEST: u64 = 10 * 1024;
/// How a pack begins. Before that, the other side can be silent for minutes while
/// it puts a large one together.
const PACK: &[u8] = b"PACK\0\0\0";

/// Nothing Git writes in one piece is longer.
const PIECE: usize = 65520;

/// What the other side wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// To clone or fetch. Needs Read.
    Fetch,
    /// To push. Needs Write.
    Push,
}

impl Service {
    /// The name in addresses and commands.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fetch => "git-upload-pack",
            Self::Push => "git-receive-pack",
        }
    }

    /// From the name in an HTTP request.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Fetch, Self::Push]
            .into_iter()
            .find(|s| s.name() == name)
    }

    /// From a command over SSH, such as `git-upload-pack '/projects/api/code'`.
    /// Also gives the path in it. Anything else is not for us.
    pub fn from_command(command: &str) -> Option<(Self, String)> {
        let command = command.trim();
        let (name, rest) = match command.strip_prefix("git ") {
            Some(rest) => rest.trim_start().split_once(' ')?,
            None => command.strip_prefix("git-")?.split_once(' ')?,
        };
        let service = Self::from_name(&format!("git-{name}"))?;
        // Quoted the way a shell wants it.
        let (mut path, mut quoted, mut letters) = (String::new(), false, rest.trim().chars());
        while let Some(letter) = letters.next() {
            match letter {
                '\'' => quoted = !quoted,
                '\\' if !quoted => path.push(letters.next()?),
                ' ' | '"' | '$' | '`' | ';' | '&' | '|' | '<' | '>' if !quoted => return None,
                plain => path.push(plain),
            }
        }
        (!quoted && !path.is_empty()).then_some((service, path))
    }

    /// The type of the answer to `GET …/info/refs?service=…`.
    pub fn greeting_type(self) -> String {
        format!("application/x-{}-advertisement", self.name())
    }

    /// The type of what is sent to `POST …/git-upload-pack` or
    /// `…/git-receive-pack`.
    pub fn question_type(self) -> String {
        format!("application/x-{}-request", self.name())
    }

    /// The type of the answer to it.
    pub fn answer_type(self) -> String {
        format!("application/x-{}-result", self.name())
    }
}

/// How the other side is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// One conversation, both ways, as over SSH.
    Talk,
    /// One question and one answer, as over HTTP.
    Ask,
}

/// How to serve someone.
#[derive(Debug, Clone)]
pub struct Door {
    /// How they are connected.
    pub style: Style,
    /// What they sent as `Git-Protocol` over HTTP, or as `GIT_PROTOCOL` over
    /// SSH.
    pub protocol: Option<String>,
    /// Refs that start like this do not exist for them.
    ///
    /// This hides names. Someone who knows the ID of a commit can still ask for
    /// it, so whatever nobody may see has to be in a repository of its own.
    pub hidden: Vec<String>,
    /// The most bytes a push may have.
    pub limit: Option<u64>,
    /// How long Git may work on what is in a push, on top of the time it takes
    /// to arrive. A few bytes can be made to mean hours of work.
    pub patience: Duration,
}

impl Door {
    /// With nothing special about it.
    pub fn new(style: Style) -> Self {
        Self {
            style,
            protocol: None,
            hidden: Vec::new(),
            limit: None,
            patience: Duration::from_secs(10 * 60),
        }
    }
}

/// Decides about one branch or tag in a push. Everything that was pushed can be
/// read by then. The text of a refusal is shown to whoever is pushing.
type May = Box<dyn FnMut(&Repo, &RefChange) -> std::result::Result<(), String> + Send>;
/// Asked once more when all of them are decided, right before anything moves.
type Last = Box<dyn FnMut() -> std::result::Result<(), String> + Send>;

struct Decide {
    may: May,
    last: Last,
}

impl Repo {
    /// The body of the answer to `GET …/info/refs?service=…`, which is where
    /// every conversation over HTTP starts.
    pub fn greet(&self, service: Service, door: &Door) -> Result<Vec<u8>> {
        let mut greeting = Vec::new();
        let new = door
            .protocol
            .as_deref()
            .is_some_and(|p| p.split(':').any(|p| p == "version=2"));
        if !new {
            let line = format!("# service={}\n", service.name());
            greeting.extend(packet(line.as_bytes()));
            greeting.extend(b"0000");
        }
        let run = self
            .server(service, door)
            .args(["--stateless-rpc", "--advertise-refs", "."]);
        greeting.extend(run.output()?);
        Ok(greeting)
    }

    /// Serves a clone or a fetch.
    pub fn fetch(&self, door: &Door) -> Result<Session> {
        self.connect(Service::Fetch, door, None)
    }

    /// Serves a push. `may` is asked about every branch and tag in it. If it
    /// panics, the push is refused.
    pub fn push(
        &self,
        door: &Door,
        may: impl FnMut(&Self, &RefChange) -> std::result::Result<(), String> + Send + 'static,
    ) -> Result<Session> {
        self.push_and_look_again(door, may, || Ok(()))
    }

    /// The same, for whoever may push now and perhaps not in a moment. Looking at
    /// thousands of branches takes a while. So `last` is asked when that is done,
    /// right before the first of them moves, and can still refuse all of it.
    pub fn push_and_look_again(
        &self,
        door: &Door,
        may: impl FnMut(&Self, &RefChange) -> std::result::Result<(), String> + Send + 'static,
        last: impl FnMut() -> std::result::Result<(), String> + Send + 'static,
    ) -> Result<Session> {
        let desk = Desk::open()?;
        let decide = Decide {
            may: Box::new(may),
            last: Box::new(last),
        };
        self.connect(Service::Push, door, Some((desk, decide)))
    }

    fn server(&self, service: Service, door: &Door) -> Run {
        let name = service.name().trim_start_matches("git-");
        // It finds the repository by itself, from the folder it is given.
        let mut run = self.run(name).without_env("GIT_DIR");
        let fine = |p: &&String| p.len() < 200 && !p.contains(|c: char| c.is_control());
        if let Some(protocol) = door.protocol.as_ref().filter(fine) {
            run = run.env("GIT_PROTOCOL", protocol);
        }
        for prefix in &door.hidden {
            run = run.set("transfer.hideRefs", prefix.trim_end_matches('/'));
        }
        if let Some(limit) = door.limit {
            run = run.set("receive.maxInputSize", &limit.to_string());
        }
        run
    }

    fn connect(
        &self,
        service: Service,
        door: &Door,
        desk: Option<(Desk, Decide)>,
    ) -> Result<Session> {
        let mut run = self.server(service, door);
        if door.style == Style::Ask {
            run = run.arg("--stateless-rpc");
        }
        run = run.arg(".");
        if let Some((desk, _)) = &desk {
            let hooks = desk.folder.path().display().to_string();
            run = run
                .set("core.hooksPath", &hooks)
                .set("receive.procReceiveRefs", "refs");
            run = run.env("NBK_PUSH", desk.folder.path());
            // Others want to use this computer too.
            let half = std::thread::available_parallelism().map_or(1, |all| all.get().div_ceil(2));
            run = run.set("pack.threads", &half.to_string());
        }
        let said = tempfile::tempfile().map_err(|e| Error::disk(&std::env::temp_dir(), &e))?;
        let copy = said
            .try_clone()
            .map_err(|e| Error::disk(&std::env::temp_dir(), &e))?;
        run.command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(copy);
        let mut child = run.start()?;
        let input = child.stdin.take().expect("asked for above");
        let out = child.stdout.take().expect("asked for above");
        let repo = self.clone();
        let child = Arc::new(Mutex::new(child));
        let clock = desk.is_some().then(|| Clock::start(&child, door.patience));
        let push = desk
            .zip(clock.clone())
            .map(|((desk, decide), clock)| desk.answer(self.clone(), decide, clock))
            .transpose()?;
        Ok(Session {
            input: Input {
                to: input,
                clock: clock.clone(),
            },
            output: Output {
                repo,
                service,
                out: Some(out),
                child,
                clock,
                said,
                greeting: service == Service::Push && door.style == Style::Talk,
                held: Vec::new(),
                ready: Vec::new(),
                push,
                result: None,
            },
        })
    }
}

/// Someone who is connected.
pub struct Session {
    input: Input,
    output: Output,
}

impl Session {
    /// Both directions, to be used by two threads. Dropping the input says that
    /// nothing more will come. Read the output to its end, then call
    /// [`finish`](Output::finish).
    pub fn split(self) -> (Input, Output) {
        (self.input, self.output)
    }

    /// Answers one question, as over HTTP: `question` is the body of the
    /// request and has an end. Gives what was pushed.
    ///
    /// If whoever asked goes away, a push that has arrived is still finished,
    /// because it may have changed something already.
    pub fn answer(
        self,
        question: impl Read + Send,
        answer: &mut dyn Write,
    ) -> Result<Vec<RefChange>> {
        let (mut input, mut output) = self.split();
        std::thread::scope(|threads| {
            let mut question = question;
            let sent = threads.spawn(move || io::copy(&mut question, &mut input).map(drop));
            let told = io::copy(&mut output, answer);
            let pushed = output.finish();
            match sent.join() {
                // Git stops reading when it has seen enough.
                Ok(Err(e)) if e.kind() != io::ErrorKind::BrokenPipe && pushed.is_err() => {
                    return Err(Error::Connection { why: e.to_string() });
                }
                _ => {}
            }
            let pushed = pushed?;
            match told {
                Err(e) if pushed.is_empty() => Err(Error::Connection { why: e.to_string() }),
                _ => Ok(pushed),
            }
        })
    }
}

/// What the other side says goes in here.
pub struct Input {
    to: ChildStdin,
    clock: Option<Arc<Clock>>,
}

impl Write for Input {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        let written = self.to.write(from)?;
        if let Some(clock) = &self.clock {
            clock.arrived(&from[..written]);
        }
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// How long Git works on what is in a push.
struct Clock {
    state: Mutex<Working>,
}

enum Working {
    /// No pack yet. These are the last bytes, because its first word can arrive
    /// in two parts.
    Before(Vec<u8>),
    /// Since when, and how many bytes have arrived since.
    On { since: Instant, bytes: u64 },
    /// It is done with it and asks about the branches. From here on it must not
    /// be stopped, or only some of them would move.
    Done,
    /// It was stopped.
    Late,
}

impl Clock {
    /// Stops Git if it takes too long, or does nothing if the push is over
    /// before.
    fn start(child: &Arc<Mutex<Child>>, patience: Duration) -> Arc<Self> {
        let state = Mutex::new(Working::Before(Vec::new()));
        let clock = Arc::new(Self { state });
        let (child, ours) = (Arc::downgrade(child), Arc::downgrade(&clock));
        let pause = (patience / 10).clamp(Duration::from_millis(50), Duration::from_secs(5));
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(pause);
                // Whoever serves the push has let go of it.
                let (Some(child), Some(clock)) = (child.upgrade(), ours.upgrade()) else {
                    return;
                };
                match clock.is_late(patience) {
                    Some(false) => {}
                    Some(true) => return stop_push(&child),
                    None => return,
                }
            }
        });
        clock
    }

    fn state(&self) -> MutexGuard<'_, Working> {
        self.state
            .lock()
            .unwrap_or_else(|broken| broken.into_inner())
    }

    fn arrived(&self, part: &[u8]) {
        let mut state = self.state();
        match &mut *state {
            Working::Before(last) => {
                last.extend_from_slice(part);
                if let Some(at) = last.find(PACK) {
                    let bytes = (last.len() - at) as u64;
                    let since = Instant::now();
                    *state = Working::On { since, bytes };
                } else {
                    last.drain(..last.len().saturating_sub(PACK.len() - 1));
                }
            }
            Working::On { bytes, .. } => *bytes += part.len() as u64,
            Working::Done | Working::Late => {}
        }
    }

    /// Whether its time is up, or `None` if nobody has to look any more.
    fn is_late(&self, patience: Duration) -> Option<bool> {
        let mut state = self.state();
        match *state {
            Working::Before(_) => Some(false),
            Working::On { since, bytes } => {
                let late = since.elapsed() > patience + Duration::from_secs(bytes / SLOWEST);
                if late {
                    *state = Working::Late;
                }
                Some(late)
            }
            Working::Done | Working::Late => None,
        }
    }

    /// The work is done. `false` if it was stopped just before.
    fn done(&self) -> bool {
        let mut state = self.state();
        let in_time = !matches!(*state, Working::Late);
        if in_time {
            *state = Working::Done;
        }
        in_time
    }

    fn was_late(&self) -> bool {
        matches!(*self.state(), Working::Late)
    }
}

/// What the other side should get comes out of here.
///
/// Dropping it before the end stops everything. A push that was being saved at
/// that moment may or may not have happened.
pub struct Output {
    repo: Repo,
    service: Service,
    out: Option<ChildStdout>,
    child: Arc<Mutex<Child>>,
    clock: Option<Arc<Clock>>,
    said: File,
    /// Whether this is still the list of branches that comes before a push.
    greeting: bool,
    /// The last bytes so far, kept back until all is safe.
    held: Vec<u8>,
    ready: Vec<u8>,
    push: Option<Answering>,
    result: Option<Result<Vec<RefChange>>>,
}

impl Read for Output {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.ready.is_empty() && self.result.is_none() && !into.is_empty() {
            if self.push.is_none() {
                let read = self.out.as_mut().map_or(Ok(0), |out| out.read(into))?;
                if read == 0 {
                    self.result = Some(self.end());
                }
                return Ok(read);
            }
            self.advance()?;
        }
        let part = self.ready.len().min(into.len());
        into[..part].copy_from_slice(&self.ready[..part]);
        self.ready.drain(..part);
        Ok(part)
    }
}

impl Output {
    /// Gives what was pushed: nothing after a fetch, and nothing after a push
    /// that was refused.
    ///
    /// If the answer was not read to its end, a fetch stops here. A push goes
    /// on until Git is done, because it may have changed something already.
    pub fn finish(mut self) -> Result<Vec<RefChange>> {
        let mut rest = [0; 16 * 1024];
        while self.result.is_none() {
            if self.push.is_none() {
                return Ok(Vec::new());
            }
            // Nobody is listening any more, but Git has to be able to go on.
            if let Err(e) = self.read(&mut rest) {
                return Err(Error::Connection { why: e.to_string() });
            }
            self.ready.clear();
        }
        self.result.take().unwrap_or_else(|| Ok(Vec::new()))
    }

    /// Reads a little of the answer to a push.
    fn advance(&mut self) -> io::Result<()> {
        let Some(out) = &mut self.out else {
            return Ok(());
        };
        if self.greeting {
            // Piece by piece, because the other side says nothing before it has
            // all of this.
            let mut head = [0; 4];
            if let Err(e) = out.read_exact(&mut head) {
                self.greeting = false;
                return if e.kind() == io::ErrorKind::UnexpectedEof {
                    Ok(())
                } else {
                    Err(e)
                };
            }
            let length = length(&head).unwrap_or(4);
            self.ready.extend(head);
            let mut rest = vec![0; length.saturating_sub(4)];
            out.read_exact(&mut rest)?;
            self.ready.extend(rest);
            self.greeting = length != 0;
            return Ok(());
        }
        let mut part = vec![0; 16 * 1024];
        let read = out.read(&mut part)?;
        self.held.extend_from_slice(&part[..read]);
        if read == 0 {
            self.result = Some(self.end());
            // Without its last bytes, the other side knows that it failed.
            match &self.result {
                Some(Ok(_)) => self.ready.append(&mut self.held),
                Some(Err(Error::TookTooLong { .. })) => {
                    // On the third channel, which Git shows and gives up.
                    let why = b"\x03this push is more work than the server is willing to do\n";
                    self.ready.append(&mut self.held);
                    self.ready.extend(packet(why));
                }
                _ => {}
            }
        } else {
            let safe = self.held.len().saturating_sub(4);
            self.ready.extend(self.held.drain(..safe));
        }
        Ok(())
    }

    fn end(&mut self) -> Result<Vec<RefChange>> {
        self.out = None;
        let status = wait(&self.child).map_err(|e| Error::disk(Path::new("git"), &e))?;
        if self.clock.as_ref().is_some_and(|clock| clock.was_late()) {
            return Err(Error::TookTooLong {
                what: "this push".into(),
            });
        }
        let pushed = self
            .push
            .take()
            .map_or_else(|| Ok(Vec::new()), Answering::finish)?;
        if !pushed.is_empty() {
            let pack = self.repo.folder.join("objects/pack/x");
            disk::flush_names(&self.repo.folder, std::iter::once(pack))?;
            self.repo.flush_refs(&pushed)?;
            self.repo.choose_main(&pushed)?;
        }
        // It also ends like this when someone hangs up in the middle, which
        // they may.
        if !status.success() && pushed.is_empty() {
            let mut said = Vec::new();
            let _ = self.said.rewind();
            let _ = (&mut self.said).take(64 * 1024).read_to_end(&mut said);
            let name = self.service.name();
            return Err(run::excuse(
                &self.repo.git,
                name,
                None,
                &said,
                &status.to_string(),
            ));
        }
        Ok(pushed)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.result.is_none() {
            self.out = None;
            match self.push {
                Some(_) => stop_push(&self.child),
                None => stop(&self.child),
            }
        }
        if let Some(push) = self.push.take() {
            push.over();
        }
    }
}

impl Repo {
    /// People start on a branch that exists. In a new repository that is the
    /// first one that is pushed.
    fn choose_main(&self, pushed: &[RefChange]) -> Result<()> {
        if self.branch(&self.default_branch()?)?.is_some() {
            return Ok(());
        }
        let made = |c: &&RefChange| c.new.is_some();
        let mut new = pushed
            .iter()
            .filter(made)
            .filter_map(RefChange::branch_name);
        let first = new
            .clone()
            .find(|n| ["main", "master"].contains(n))
            .or_else(|| new.next());
        first.map_or(Ok(()), |name| self.set_default_branch(name))
    }
}

/// The folder where the hooks of one push find us.
struct Desk {
    folder: TempDir,
    questions: File,
    answers: File,
}

/// Reads what Git asks. The pipe never ends by itself, because we keep it open
/// from both sides, so this looks up now and then whether Git is still there.
#[cfg(unix)]
struct Questions {
    from: File,
    over: Arc<AtomicBool>,
}

#[cfg(unix)]
impl Read for Questions {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let pause = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        loop {
            // Asked before looking, so that the last words are not missed.
            let over = self.over.load(Ordering::SeqCst);
            match poll(&mut [PollFd::new(&self.from, PollFlags::IN)], Some(&pause)) {
                Ok(0) if over => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(0) | Err(rustix::io::Errno::INTR) => {}
                Ok(_) => return self.from.read(into),
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Desk {
    #[cfg(unix)]
    fn open() -> Result<Self> {
        use rustix::fs::{CWD, Mode, mkfifoat};
        let about = |e: io::Error| Error::disk(&std::env::temp_dir(), &e);
        let folder = tempfile::tempdir().map_err(about)?;
        let pipe = |name: &str| {
            let path = folder.path().join(name);
            mkfifoat(CWD, &path, Mode::RUSR | Mode::WUSR)?;
            // Open for both, so that neither opening it nor writing the last
            // word waits for the other side.
            File::options().read(true).write(true).open(path)
        };
        let (questions, answers) = (
            pipe("questions").map_err(about)?,
            pipe("answers").map_err(about)?,
        );
        // Written by another program. If this one did it, a third one started
        // at the same moment could keep the file open for writing, and then it
        // cannot be run.
        let write = r#"umask 077; cd "$1" && printf %s "$2" >proc-receive && printf %s "$3" >post-receive && chmod 700 proc-receive post-receive"#;
        let mut shell = std::process::Command::new("/bin/sh");
        shell
            .args(["-c", write, "sh"])
            .arg(folder.path())
            .args([DECIDE, DONE]);
        let written = shell
            .status()
            .map_err(|e| Error::disk(Path::new("/bin/sh"), &e))?;
        if !written.success() {
            return Err(about(io::Error::other("the hooks could not be written")));
        }
        Ok(Self {
            folder,
            questions,
            answers,
        })
    }

    #[cfg(not(unix))]
    fn open() -> Result<Self> {
        Err(Error::bad("pushing", "does not work on Windows yet"))
    }

    /// Starts answering, in a thread of its own.
    #[cfg(unix)]
    fn answer(self, repo: Repo, mut how: Decide, clock: Arc<Clock>) -> Result<Answering> {
        let over = Arc::new(AtomicBool::new(false));
        let mut questions = Questions {
            from: self.questions,
            over: Arc::clone(&over),
        };
        let path = self.folder.path().join("answers");
        let both = self.answers;
        let thread = std::thread::spawn(move || {
            // Whatever goes wrong in here, the way back is closed at the end.
            // Then the hook ends without an answer, and Git refuses the push.
            let hello = packets(&mut questions)?;
            if !clock.done() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // The hook is listening by now. From here on we only write, so that
            // writing fails if it goes away, and does not wait for ever.
            let mut answers = File::options().write(true).open(path)?;
            drop(both);
            decide(&repo, &hello, &mut questions, &mut answers, &mut how)
        });
        Ok(Answering {
            folder: self.folder,
            over,
            thread,
        })
    }

    #[cfg(not(unix))]
    fn answer(self, _: Repo, _: Decide, _: Arc<Clock>) -> Result<Answering> {
        Err(Error::bad("pushing", "does not work on Windows yet"))
    }
}

/// A push that is being decided.
struct Answering {
    folder: TempDir,
    over: Arc<AtomicBool>,
    thread: JoinHandle<io::Result<()>>,
}

impl Answering {
    /// Nobody will ask anything any more.
    fn over(&self) {
        self.over.store(true, Ordering::SeqCst);
    }

    /// Git is done. Gives what it changed.
    fn finish(self) -> Result<Vec<RefChange>> {
        self.over();
        match self.thread.join() {
            Ok(_) => {}
            Err(panic) => std::panic::resume_unwind(panic),
        }
        let done = match std::fs::read(self.folder.path().join("done")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            done => done.map_err(|e| Error::disk(self.folder.path(), &e))?,
        };
        done.lines()
            .map(|line| parse(line).ok_or_else(|| Error::damaged("the list of what was pushed")))
            .collect()
    }
}

/// Reads `old new name`.
fn parse(line: &[u8]) -> Option<RefChange> {
    let mut words = line.trim_end().splitn_str(3, b" ");
    let mut id = || Id::from_git(words.next()?).ok();
    let (old, new) = (id()?, id()?);
    let name = words.next()?.to_str().ok()?.to_owned();
    Some(RefChange { name, old, new })
}

fn decide(
    repo: &Repo,
    hello: &[Vec<u8>],
    questions: &mut impl Read,
    answers: &mut impl Write,
    how: &mut Decide,
) -> io::Result<()> {
    let hello = hello.first().map(Vec::as_slice).unwrap_or_default();
    let abilities = hello.trim_end().split_str(b"\0").nth(1).unwrap_or_default();
    let atomic = abilities.split_str(b" ").any(|word| word == b"atomic");
    let same = if atomic {
        "version=1\0atomic"
    } else {
        "version=1"
    };
    answers.write_all(&packet(same.as_bytes()))?;
    answers.write_all(b"0000")?;

    let mut known = repo.known().map_err(io::Error::other)?;
    let mut decided = Vec::new();
    for line in packets(questions)? {
        let name = line
            .trim_end()
            .splitn_str(3, b" ")
            .last()
            .unwrap_or_default()
            .to_vec();
        let answer = match parse(&line) {
            Some(change) => match known.alike(&change.name) {
                Some(by) => Err(format!("{by} has almost the same name")),
                None => {
                    known.add(&change.name);
                    (how.may)(repo, &change)
                }
            },
            None => Err("names have to be Unicode".into()),
        };
        decided.push((name, answer));
    }
    if let Err(why) = (how.last)() {
        let all = decided.iter_mut().map(|(_, answer)| answer);
        all.filter(|answer| answer.is_ok())
            .for_each(|answer| *answer = Err(why.clone()));
    }
    // With `--atomic` it is all or nothing.
    let refused = decided.iter().any(|(_, answer)| answer.is_err());
    let mut out = Vec::new();
    for (name, answer) in decided {
        let answer = match answer {
            Ok(()) if atomic && refused => Err("another part of this push was refused".to_owned()),
            answer => answer,
        };
        match answer {
            Ok(()) => {
                out.extend(packet(&[b"ok ", &name[..]].concat()));
                // Git does the rest itself, with all of its own checks.
                out.extend(packet(b"option fall-through"));
            }
            Err(why) => {
                let why = why.replace(char::is_control, " ");
                let why: String = why.chars().take(500).collect();
                out.extend(packet(&[b"ng ", &name[..], b" ", why.as_bytes()].concat()));
            }
        }
    }
    out.extend(b"0000");
    answers.write_all(&out)
}

/// Git sends everything in pieces that start with their own length.
pub(super) fn packet(text: &[u8]) -> Vec<u8> {
    let mut packet = format!("{:04x}", text.len() + 4).into_bytes();
    packet.extend_from_slice(text);
    packet
}

fn length(head: &[u8; 4]) -> io::Result<usize> {
    let length = usize::from_str_radix(word(head), 16).ok();
    let fine = length.filter(|l| *l == 0 || (4..=PIECE).contains(l));
    fine.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a piece of Git's protocol"))
}

/// Everything up to the next pause.
pub(super) fn packets(from: &mut impl Read) -> io::Result<Vec<Vec<u8>>> {
    let mut all = Vec::new();
    loop {
        let mut head = [0; 4];
        from.read_exact(&mut head)?;
        let length = length(&head)?;
        if length == 0 {
            return Ok(all);
        }
        let mut text = vec![0; length - 4];
        from.read_exact(&mut text)?;
        all.push(text);
    }
}

/// Git compresses longer questions over HTTP and says so with
/// `Content-Encoding: gzip`. This undoes it.
pub fn gunzip(question: impl Read) -> impl Read {
    flate2::read::GzDecoder::new(question)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_over_ssh() {
        let read = |command| Service::from_command(command);
        let fetch = |path: &str| Some((Service::Fetch, path.to_owned()));
        assert_eq!(
            read("git-upload-pack '/projects/api/code'"),
            fetch("/projects/api/code")
        );
        assert_eq!(
            read("git upload-pack '/it'\\''s here'"),
            fetch("/it's here")
        );
        assert_eq!(read("git-upload-pack code.git"), fetch("code.git"));
        assert_eq!(
            read("git-receive-pack '/a b'"),
            Some((Service::Push, "/a b".into()))
        );
        for odd in [
            "ls",
            "git-upload-pack",
            "git-upload-pack ''",
            "git-upload-pack '/a'; rm -rf /",
            "git-upload-pack $(id)",
            "git-upload-pack 'open",
            "git-upload-archive '/a'",
            "git-shell '/a'",
        ] {
            assert_eq!(read(odd), None, "{odd}");
        }
    }

    /// A push of one new branch to a commit that is there already, so the pack
    /// that comes with it is empty.
    fn question(to: Id) -> Vec<u8> {
        let line = format!("{} {to} refs/heads/new\0 report-status", "0".repeat(40));
        let mut all = packet(line.as_bytes());
        all.extend(b"0000PACK\0\0\0\x02\0\0\0\0");
        all.extend(
            b"\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e",
        );
        all
    }

    #[cfg(unix)]
    #[test]
    fn if_nobody_can_be_asked_the_answer_is_no() {
        use crate::git::{Content, Edit, Git, NewCommit, Person};
        use std::os::unix::fs::PermissionsExt;
        type Break = fn(&Path);
        let ways: [(&str, Break, bool); 5] = [
            ("nothing is wrong", |_| {}, true),
            (
                "the hook is gone",
                |hook| std::fs::remove_file(hook).unwrap(),
                false,
            ),
            (
                "it cannot be run",
                |hook| std::fs::set_permissions(hook, PermissionsExt::from_mode(0o600)).unwrap(),
                false,
            ),
            (
                "it fails",
                |hook| std::fs::write(hook, "#!/bin/sh\nexit 1\n").unwrap(),
                false,
            ),
            (
                "it says nothing",
                |hook| std::fs::write(hook, "#!/bin/sh\n").unwrap(),
                false,
            ),
        ];
        let lab = tempfile::tempdir().unwrap();
        let repo = Git::default()
            .make(&lab.path().join("code"), "main")
            .unwrap();
        let by = Person::default();
        let edits = [Edit {
            path: "a".parse().unwrap(),
            to: Content::Bytes(b"a".to_vec()),
        }];
        let commit = repo.commit_files(&NewCommit {
            branch: "main",
            seen: None,
            author: &by,
            committer: &by,
            message: "one",
            edits: &edits,
        });
        let commit = commit.unwrap();
        for (what, damage, goes) in ways {
            let desk = Desk::open().unwrap();
            damage(&desk.folder.path().join("proc-receive"));
            let how = Decide {
                may: Box::new(|_, _| Ok(())),
                last: Box::new(|| Ok(())),
            };
            let session = repo.connect(Service::Push, &Door::new(Style::Ask), Some((desk, how)));
            let mut answer = Vec::new();
            let pushed = session.unwrap().answer(&question(commit)[..], &mut answer);
            assert_eq!(pushed.is_ok_and(|p| p.len() == 1), goes, "{what}");
            assert_eq!(repo.branch("new").unwrap().is_some(), goes, "{what}");
            if goes {
                let change = RefChange::branch("new", Some(commit), None);
                repo.change(&[change], "again").unwrap();
            }
        }
    }
}
