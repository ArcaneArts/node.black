//! What is behind `step!`, `passed!` and `broken!` while testing.
//!
//! All of it is controlled by variables that only a child of the kill test is
//! given, so the other tests, which share a process, never notice.

use crate::{Error, Result};
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// Where to die: a name, `#`, and which time it is reached, from 1.
pub const DIE_AT: &str = "NBK_DIE_AT";
/// A file to list every place in, as it is reached.
pub const TRACE: &str = "NBK_TRACE";
/// What to do wrong. Several things are separated by commas.
pub const BROKEN: &str = "NBK_BROKEN";
/// Not wrong for a program that is only killed: the system keeps running and
/// finishes its writes. Full flushes would take nine tenths of the time.
pub const QUICK: (&str, &str) = (BROKEN, "flushes only the ordinary way");

struct Plan {
    die_at: Option<String>,
    trace: Option<Mutex<std::fs::File>>,
    broken: Option<String>,
    reached: Mutex<HashMap<&'static str, u32>>,
}

fn plan() -> &'static Plan {
    static PLAN: OnceLock<Plan> = OnceLock::new();
    PLAN.get_or_init(|| Plan {
        die_at: std::env::var(DIE_AT).ok(),
        trace: std::env::var(TRACE)
            .ok()
            .map(|path| Mutex::new(std::fs::File::create(path).unwrap())),
        broken: std::env::var(BROKEN).ok(),
        reached: Mutex::default(),
    })
}

pub fn step(name: &'static str) -> Result<()> {
    passed(name);
    Ok::<(), Error>(())
}

pub fn passed(name: &'static str) {
    let plan = plan();
    if plan.die_at.is_none() && plan.trace.is_none() {
        return;
    }
    let mut reached = plan.reached.lock().unwrap();
    let times = reached.entry(name).or_default();
    *times += 1;
    let here = format!("{name}#{times}");
    if let Some(trace) = &plan.trace {
        writeln!(trace.lock().unwrap(), "{here}").unwrap();
    }
    if plan.die_at.as_ref() == Some(&here) {
        die();
    }
}

pub fn broken(how: &'static str) -> bool {
    let broken = plan().broken.as_deref().unwrap_or_default();
    broken.split(',').any(|one| one == how)
}

/// The same end as `kill -9`: nothing gets to clean up.
#[cfg(unix)]
fn die() -> ! {
    use rustix::process::{Signal, getpid, kill_process};
    kill_process(getpid(), Signal::KILL).unwrap();
    // On a busy computer it can take a moment, and another thread may be the
    // one that gets the signal. This one must not do anything more, least of all
    // panic, because that would clean up.
    loop {
        std::thread::park();
    }
}

#[cfg(unix)]
pub fn was_killed(status: std::process::ExitStatus) -> bool {
    std::os::unix::process::ExitStatusExt::signal(&status) == Some(9)
}

#[cfg(not(unix))]
fn die() -> ! {
    std::process::abort()
}

#[cfg(not(unix))]
pub fn was_killed(status: std::process::ExitStatus) -> bool {
    !status.success()
}
