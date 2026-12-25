//! What is behind `step!`, `passed!` and `broken!` while testing.
//!
//! All of it is controlled by variables that only a child of the kill test is
//! given, so the other tests, which share a process, never notice.

use crate::{Error, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

/// Where to die: a name, `#`, and which time it is reached, from 1.
pub const DIE_AT: &str = "NBK_DIE_AT";
/// The same as a plain number: how many places to pass, whatever they are.
pub const DIE_AFTER: &str = "NBK_DIE_AFTER";
/// A file to list every place in, as it is reached.
pub const TRACE: &str = "NBK_TRACE";
/// Where the disk is full from: like [`DIE_AT`], for steps only. Every step after
/// it fails as well, until [`make_room`].
pub const FULL_AT: &str = "NBK_FULL_AT";
/// A file to list every step in that can fail.
pub const STEPS: &str = "NBK_STEPS";
/// What to do wrong. Several things are separated by commas.
pub const BROKEN: &str = "NBK_BROKEN";
/// Not wrong for a program that is only killed: the system keeps running and
/// finishes its writes. Full flushes would take nine tenths of the time.
pub const QUICK: (&str, &str) = (BROKEN, "flushes only the ordinary way");

type Act = Box<dyn FnOnce()>;

thread_local! {
    /// What this thread does when it next comes to a place, and which steps
    /// fail. Other tests in the same process are on other threads.
    static NEXT: RefCell<Vec<(&'static str, u32, Act)>> = RefCell::default();
    static FAILS: RefCell<Vec<(&'static str, u32, u32)>> = RefCell::default();
}

/// Does something when this thread comes to a place for the `nth` time from now,
/// counted from 1. Once.
pub fn when(place: &'static str, nth: u32, act: impl FnOnce() + 'static) {
    NEXT.with_borrow_mut(|next| next.push((place, nth, Box::new(act))));
}

/// Lets a step fail when this thread comes to it for the `nth` time from now,
/// and every time after that, until [`works_again`].
pub fn fails_from(place: &'static str, nth: u32) {
    FAILS.with_borrow_mut(|fails| fails.push((place, nth, u32::MAX)));
}

/// The same, only that one time.
pub fn fails_once(place: &'static str, nth: u32) {
    FAILS.with_borrow_mut(|fails| fails.push((place, nth, 1)));
}

pub fn works_again() {
    FAILS.with_borrow_mut(Vec::clear);
}

/// Whether a step fails for this thread.
fn fails(name: &'static str) -> bool {
    FAILS.with_borrow_mut(|fails| {
        let mut failed = false;
        for (_, nth, times) in fails.iter_mut().filter(|(place, ..)| *place == name) {
            if *nth > 1 {
                *nth -= 1;
            } else if *times > 0 {
                *times -= 1;
                failed = true;
            }
        }
        failed
    })
}

/// What this thread wanted to do here, if this is the time.
fn wanted(name: &'static str) -> Option<Act> {
    NEXT.with_borrow_mut(|next| {
        let mut now = None;
        for (i, (_, nth, _)) in next.iter_mut().enumerate().filter(|(_, n)| n.0 == name) {
            *nth -= 1;
            if *nth == 0 {
                now = Some(i);
            }
        }
        now.map(|i| next.remove(i).2)
    })
}

struct Plan {
    full_at: Option<String>,
    full: AtomicBool,
    steps: Option<Mutex<std::fs::File>>,
    die_at: Option<String>,
    die_after: Option<u32>,
    passed: AtomicU32,
    trace: Option<Mutex<std::fs::File>>,
    broken: Option<String>,
    reached: Mutex<HashMap<&'static str, u32>>,
}

fn plan() -> &'static Plan {
    static PLAN: OnceLock<Plan> = OnceLock::new();
    let list = |name| {
        let path = std::env::var(name).ok()?;
        Some(Mutex::new(std::fs::File::create(path).unwrap()))
    };
    PLAN.get_or_init(|| Plan {
        full_at: std::env::var(FULL_AT).ok(),
        full: AtomicBool::new(false),
        steps: list(STEPS),
        die_at: std::env::var(DIE_AT).ok(),
        die_after: std::env::var(DIE_AFTER).ok().map(|n| n.parse().unwrap()),
        passed: AtomicU32::new(0),
        trace: list(TRACE),
        broken: std::env::var(BROKEN).ok(),
        reached: Mutex::default(),
    })
}

pub fn step(name: &'static str) -> Result<()> {
    let here = reached(name);
    if fails(name) {
        let file = format!("the disk, at {name}");
        return Err(Error::Full { file });
    }
    let plan = plan();
    if let (Some(steps), Some(here)) = (&plan.steps, &here) {
        writeln!(steps.lock().unwrap(), "{here}").unwrap();
    }
    if plan.full_at.is_some() && plan.full_at == here {
        plan.full.store(true, Ordering::SeqCst);
    }
    if plan.full.load(Ordering::SeqCst) {
        let file = format!("the disk, at {name}");
        return Err(Error::Full { file });
    }
    Ok(())
}

/// Somebody deleted something else, so there is room again. Returns whether it
/// was needed.
pub fn make_room() -> bool {
    plan().full.swap(false, Ordering::SeqCst)
}

pub fn passed(name: &'static str) {
    reached(name);
}

/// Notes that this place was reached, and dies if that is the plan. Returns the
/// place with how many times it was reached.
fn reached(name: &'static str) -> Option<String> {
    if let Some(act) = wanted(name) {
        act();
    }
    let plan = plan();
    if let Some(after) = plan.die_after
        && plan.passed.fetch_add(1, Ordering::SeqCst) + 1 == after
    {
        die();
    }
    if [&plan.die_at, &plan.full_at].iter().all(|p| p.is_none())
        && [&plan.trace, &plan.steps].iter().all(|p| p.is_none())
    {
        return None;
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
    Some(here)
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
