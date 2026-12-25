//! Reading a file in a process of its own.
//!
//! A file from somebody else can be made to crash a reader, keep it busy
//! forever or fill the memory. Here that ends a process that was started for
//! this one file, and gives an [`Error`].
//!
//! | Limit | Kept by |
//! | --- | --- |
//! | Time | The system, which counts how long the child worked. The parent ends it if it takes far longer than that to answer. |
//! | Memory | The system. On macOS also a thread in the child, since the system does not count everything. Not on Windows yet. |
//! | Output | The child, and the parent stops reading |
//! | Files, network, other programs | The system: the child may not open anything any more. Not on Windows yet. |
//!
//! Starting a process takes one or two milliseconds, so each file gets a new
//! one and nothing carries over from one file to the next.

mod ask;
mod child;
#[cfg(test)]
mod tests;
mod wire;

pub use ask::Bytes;
pub use child::{answer_by_hand, serve_if_asked};

use crate::{Error, Limit, Result, Source};
use ask::Question;
use child::{Asked, Job};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::Semaphore;

/// The argument that tells a program it was started to read a file.
const ARGUMENT: &str = "formats";
/// Holds the question. Not an argument, since those are visible to everybody
/// on the computer.
const ASK: &str = "NBK_FORMATS_ASK";
/// How the child ends when it took too much memory.
const NO_MEMORY: i32 = 77;
/// How the child ends when it could not even start on the file.
const NOT_READY: i32 = 78;
/// How much to remember of what the child says while it dies.
const LAST_WORDS: u64 = 4096;

/// How much one file may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// How long it may work on it. Waiting for a busy computer does not count,
    /// up to [`PATIENCE`] times this long. A good file must not look like a bad
    /// one because everybody else is busy.
    pub time: Duration,
    /// What the reader may use on top of the program itself.
    pub memory: u64,
    /// The largest file that is read into memory whole. Readers that take only
    /// parts of a file, such as a mailbox, can handle much larger ones.
    pub input: u64,
    /// The largest answer.
    pub output: u64,
}

/// How many times longer than its work an answer may take to come. On Windows
/// this is the only limit there is.
pub const PATIENCE: u32 = 6;

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(10),
            memory: 512 << 20,
            input: 128 << 20,
            output: 64 << 20,
        }
    }
}

/// Reads files, each in a process of its own. Cheap to copy, and copies share
/// the number of files read at once.
#[derive(Debug, Clone)]
pub struct Apart {
    program: PathBuf,
    arguments: Vec<OsString>,
    limits: Limits,
    turns: Arc<Semaphore>,
}

impl Apart {
    /// With the running program as the reader. Its `main` has to call
    /// [`serve_if_asked`] first.
    pub fn this_program() -> Result<Self> {
        Ok(Self::program(
            std::env::current_exe().map_err(Error::not_working)?,
        ))
    }

    /// With another program whose `main` calls [`serve_if_asked`].
    pub fn program(program: impl Into<PathBuf>) -> Self {
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        Self {
            program: program.into(),
            arguments: vec![ARGUMENT.into()],
            limits: Limits::default(),
            turns: Arc::new(Semaphore::new((cores / 2).max(2))),
        }
    }

    /// The same, with other limits.
    pub fn with(&self, limits: Limits) -> Self {
        Self {
            limits,
            ..self.clone()
        }
    }

    /// The limits in use.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Unpacks one file of a zip into `to`, in one go from front to back, and gives
    /// how long it is. The number is its place in [`export::files`](crate::export::files).
    /// It never is in memory, so it can be as large as `most`. The time of the
    /// [`Limits`] is for all of it. Whoever stops waiting for this ends it.
    ///
    /// If this gives an error, `to` holds the first part of the file.
    pub async fn unpack(
        &self,
        file: std::fs::File,
        entry: usize,
        most: u64,
        to: std::fs::File,
    ) -> Result<u64> {
        let _turn = self.turns.acquire().await.map_err(Error::not_working)?;
        let asked = Asked::<&Question>::Pour { entry, most };
        let mut child = self.start(asked, Stdio::from(file))?;
        let patience = self.limits.time * PATIENCE;
        let poured = tokio::time::timeout(patience, pour(&mut child, most, to)).await;
        let Ok(poured) = poured else {
            let _ = child.kill().await;
            return Err(Error::too_much(Limit::Time));
        };
        let poured = match poured {
            Ok(poured) => poured,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };
        match poured.said.status {
            Some(status) if status.success() => {
                let long: u64 = wire::Answer::unpack(wire::receive(poured.said.answer)?)?;
                match long == poured.long {
                    true => Ok(long),
                    false => Err(Error::not_working("its answer was cut short")),
                }
            }
            Some(status) => Err(why_it_died(status, &poured.said.last_words)),
            None => Err(Error::not_working("it did not end")),
        }
    }

    async fn ask(&self, question: &Question, file: Source) -> Result<wire::Packed> {
        if let Source::Bytes(bytes) = &file
            && bytes.len() as u64 > self.limits.input
        {
            return Err(Error::too_much(Limit::Input));
        }
        let _turn = self.turns.acquire().await.map_err(Error::not_working)?;
        let (input, bytes) = match file {
            Source::File(file) => (Stdio::from(file), Vec::new()),
            Source::Bytes(bytes) => (Stdio::piped(), bytes),
        };
        let mut child = self.start(Asked::Answer(question), input)?;
        let patience = self.limits.time * PATIENCE;
        let talk = tokio::time::timeout(patience, talk(&mut child, bytes, self.limits));
        let Ok(said) = talk.await else {
            let _ = child.kill().await;
            return Err(Error::too_much(Limit::Time));
        };
        let said = said.map_err(Error::not_working)?;
        if said.answer.len() as u64 > most_answer(self.limits) {
            let _ = child.kill().await;
            return Err(Error::too_much(Limit::Output));
        }
        match said.status {
            Some(status) if status.success() => wire::receive(said.answer),
            Some(status) => Err(why_it_died(status, &said.last_words)),
            None => Err(Error::not_working("it did not end")),
        }
    }

    fn start(&self, question: Asked<&Question>, input: Stdio) -> Result<Child> {
        let job = Job {
            question,
            limits: self.limits,
        };
        let job = serde_json::to_string(&job).map_err(Error::not_working)?;
        let mut command = Command::new(&self.program);
        command
            .args(&self.arguments)
            .env_clear()
            .env(ASK, job)
            .stdin(input)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Also when whoever asked no longer wants to know.
            .kill_on_drop(true);
        // Windows finds its own libraries through this one.
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command.spawn().map_err(Error::not_working)
    }
}

/// What came out of [`pour`].
struct Poured {
    /// How much was written.
    long: u64,
    said: Said,
}

/// Writes what the child pours to a file, and then takes its answer. Nothing it
/// says is trusted: not how long a piece is, and not how many there are.
async fn pour(child: &mut Child, most: u64, to: std::fs::File) -> Result<Poured> {
    let (output, errors) = (child.stdout.take(), child.stderr.take());
    let (Some(output), Some(mut errors)) = (output, errors) else {
        return Err(Error::not_working("it says nothing"));
    };
    let take = async {
        let mut output = tokio::io::BufReader::with_capacity(wire::PIECE, output);
        let mut to = tokio::fs::File::from_std(to);
        let (mut long, mut piece) = (0, Vec::new());
        // If there is nothing more to read, it died, and how it ended says why.
        while let Ok(next) = output.read_u32_le().await {
            let next = next as usize;
            if next == 0 {
                break;
            }
            long += next as u64;
            if next > wire::PIECE || long > most {
                return Err(Error::too_much(Limit::Output));
            }
            piece.resize(next, 0);
            if output.read_exact(&mut piece).await.is_err() {
                break;
            }
            to.write_all(&piece).await.map_err(Error::not_working)?;
        }
        to.flush().await.map_err(Error::not_working)?;
        let mut answer = Vec::new();
        let rest = output.take(LAST_WORDS * 16).read_to_end(&mut answer).await;
        rest.map_err(Error::not_working)?;
        Ok((long, answer))
    };
    let mut last_words = Vec::new();
    let listen = async {
        let _ = (&mut errors)
            .take(LAST_WORDS)
            .read_to_end(&mut last_words)
            .await;
        let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
        Ok(())
    };
    // The first error ends both, and then whoever asked ends the child.
    let ((long, answer), ()) = tokio::try_join!(take, listen)?;
    let status = child.wait().await.map_err(Error::not_working)?;
    Ok(Poured {
        long,
        said: Said {
            answer,
            last_words,
            status: Some(status),
        },
    })
}

struct Said {
    answer: Vec<u8>,
    last_words: Vec<u8>,
    /// `None` if it was still talking when we stopped listening.
    status: Option<ExitStatus>,
}

fn most_answer(limits: Limits) -> u64 {
    limits.output.saturating_add(wire::START as u64)
}

/// Writes the file and reads the answer at the same time, since either side may
/// wait for the other.
async fn talk(child: &mut Child, file: Vec<u8>, limits: Limits) -> std::io::Result<Said> {
    let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let write = async {
        if let Some(mut input) = input {
            // A child that died does not take the rest. How it ended says why.
            let _ = input.write_all(&file).await;
            let _ = input.shutdown().await;
        }
    };
    let (mut answer, mut last_words) = (Vec::new(), Vec::new());
    let read = async {
        match output {
            Some(output) => {
                let most = most_answer(limits).saturating_add(1);
                output.take(most).read_to_end(&mut answer).await
            }
            None => Ok(0),
        }
    };
    let listen = async {
        if let Some(mut errors) = errors {
            let _ = (&mut errors)
                .take(LAST_WORDS)
                .read_to_end(&mut last_words)
                .await;
            let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
        }
    };
    let all = async {
        let ((), read) = tokio::join!(write, read);
        read
    };
    // A child that says too much is stopped, not listened to.
    let status = {
        tokio::pin!(all, listen);
        let mut heard = false;
        loop {
            tokio::select! {
                read = &mut all => {
                    let read = read? as u64;
                    if read > most_answer(limits) {
                        break None;
                    }
                    if !heard {
                        listen.await;
                    }
                    break Some(child.wait().await?);
                }
                () = &mut listen, if !heard => heard = true,
            }
        }
    };
    Ok(Said {
        answer,
        last_words,
        status,
    })
}

fn why_it_died(status: ExitStatus, last_words: &[u8]) -> Error {
    let how = String::from_utf8_lossy(last_words).trim().to_owned();
    if status.code() == Some(NOT_READY) {
        return Error::not_working(how);
    }
    let no_room = how.contains("memory allocation of");
    if status.code() == Some(NO_MEMORY) || no_room {
        return Error::too_much(Limit::Memory);
    }
    #[cfg(unix)]
    if std::os::unix::process::ExitStatusExt::signal(&status)
        == Some(rustix::process::Signal::XCPU.as_raw())
    {
        return Error::too_much(Limit::Time);
    }
    Error::Crashed {
        how: format!("{status}: {how}"),
    }
}
