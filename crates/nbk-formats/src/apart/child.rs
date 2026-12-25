//! The other process: reads one file, answers one question, and ends.

use super::ask::Question;
use super::{ARGUMENT, ASK, Limits, NOT_READY, wire};
use crate::{Error, Result, Source, export};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;

/// What the other process is told.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Job<Q> {
    pub question: Q,
    pub limits: Limits,
}

/// What it can be asked.
#[derive(Debug, Serialize, Deserialize)]
pub(super) enum Asked<Q> {
    /// One of the questions, with an answer that fits into memory.
    Answer(Q),
    /// One file out of a zip, however large it is. See [`wire::pour`].
    Pour { entry: usize, most: u64 },
}

/// Call this first thing in `main` of a program that uses
/// [`Apart::this_program`](super::Apart::this_program). If the program was
/// started to read a file, this reads it and never returns.
pub fn serve_if_asked() {
    if std::env::args_os().nth(1).as_deref() == Some(OsStr::new(ARGUMENT)) {
        std::process::exit(match serve() {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("{why}");
                NOT_READY
            }
        });
    }
}

/// Reads standard input in this process, without any limits, and gives the
/// answer as JSON to read. Bytes such as an attachment come as their number.
/// For trying things by hand.
pub fn answer_by_hand(question: &str) -> Result<String> {
    let question: Question = serde_json::from_str(question).map_err(Error::not_working)?;
    let file = match standard_input()? {
        Some(file) => Source::File(file),
        None => {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut bytes)?;
            Source::Bytes(bytes)
        }
    };
    question.answer(file, &Limits::default())?.show()
}

fn serve() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let job: Job<Asked<Question>> = serde_json::from_str(&std::env::var(ASK)?)?;
    let file = standard_input()?;
    confine(&job.limits)?;
    let file = match file {
        Some(file) => Source::File(file),
        None => {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut bytes)?;
            Source::Bytes(bytes)
        }
    };
    let mut out = std::io::stdout().lock();
    let answer = match job.question {
        Asked::Answer(question) => question.answer(file, &job.limits),
        Asked::Pour { entry, most } => {
            let done = export::pour(file.parts(), entry, most, |piece| {
                wire::pour(piece, &mut out)
            });
            wire::pour(&[], &mut out)?;
            done.and_then(wire::Answer::pack)
        }
    };
    wire::send(answer, job.limits.output, out)?;
    Ok(())
}

/// The file on standard input, if it is a real file and any part of it can be
/// read. Otherwise it is a pipe.
#[cfg(unix)]
fn standard_input() -> std::io::Result<Option<std::fs::File>> {
    use std::io::Seek;
    use std::os::fd::AsFd;
    let mut file = std::fs::File::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    Ok(file.rewind().is_ok().then_some(file))
}

#[cfg(windows)]
fn standard_input() -> std::io::Result<Option<std::fs::File>> {
    use std::io::Seek;
    use std::os::windows::io::AsHandle;
    let mut file = std::fs::File::from(std::io::stdin().as_handle().try_clone_to_owned()?);
    Ok(file.rewind().is_ok().then_some(file))
}

/// Gives up what this process will not need, for good. From here on it cannot
/// open a file, reach the network, start a program or write to a file, and the
/// system ends it if it takes too much.
#[cfg(unix)]
pub(super) fn confine(limits: &Limits) -> Result<()> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    // We may already run under a lower limit, as in a container. It stays.
    let set = |what, most: u64| {
        let most = Some(getrlimit(what).maximum.map_or(most, |hard| most.min(hard)));
        let limit = Rlimit {
            current: most,
            maximum: most,
        };
        setrlimit(what, limit).map_err(Error::not_working)
    };

    // macOS counts every address a program could use, which is hundreds of
    // gigabytes from the start, and refuses a limit below that. So find where
    // we are, and allow this much more.
    let maximum = getrlimit(Resource::As).maximum;
    let (mut low, mut high) = (0, maximum.unwrap_or(1 << 47).min(1 << 47));
    while high - low > 1 << 20 {
        let middle = low + (high - low) / 2;
        let limit = Rlimit {
            current: Some(middle),
            maximum,
        };
        match setrlimit(Resource::As, limit) {
            Ok(()) => high = middle,
            Err(_) => low = middle,
        }
    }
    // Room for the program itself and its threads.
    let own = 256 << 20;
    set(Resource::As, high + own + limits.memory)?;
    #[cfg(target_vendor = "apple")]
    watch_memory(limits.memory + own / 4)?;

    // In whole seconds. The parent only steps in much later. The first of the
    // two limits says why it ends. Without room between them, Linux goes by the
    // second, which only kills.
    let work = limits.time.as_secs().max(1);
    set(Resource::Cpu, work + 1)?;
    let work = Rlimit {
        current: Some(work),
        maximum: getrlimit(Resource::Cpu).maximum,
    };
    setrlimit(Resource::Cpu, work).map_err(Error::not_working)?;
    set(Resource::Core, 0)?;
    set(Resource::Fsize, 0)?;
    set(Resource::Nofile, 0)?;
    // Last, since on Linux a thread counts as well.
    set(Resource::Nproc, 0)
}

/// macOS lets small pieces of memory through whatever the limit says, since
/// they come from addresses set aside earlier. So look at what is really used.
/// Linux needs none of this, and there this number starts at the size of the
/// program that started us, which would be wrong.
#[cfg(target_vendor = "apple")]
fn watch_memory(most: u64) -> Result<()> {
    use nix::sys::resource::{UsageWho, getrusage};
    let watch = move || {
        loop {
            let used = getrusage(UsageWho::RUSAGE_SELF).map_or(0, |u| u.max_rss());
            if u64::try_from(used).unwrap_or_default() > most {
                std::process::exit(super::NO_MEMORY);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let thread = std::thread::Builder::new().spawn(watch);
    thread.map(drop).map_err(Error::not_working)
}

/// Only the parent's limits on time and output hold here.
#[cfg(not(unix))]
pub(super) fn confine(_limits: &Limits) -> Result<()> {
    Ok(())
}
