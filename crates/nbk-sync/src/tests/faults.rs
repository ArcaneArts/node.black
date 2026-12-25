//! What is behind `passed!` and `broken!` while testing.
//!
//! Everything here is for one thread, so tests that run side by side never
//! notice each other.

use std::cell::{Cell, RefCell};

thread_local! {
    static BROKEN: Cell<Option<&'static str>> = const { Cell::new(None) };
    /// How many more places to pass before the device dies.
    static DIES_IN: Cell<Option<u32>> = const { Cell::new(None) };
    /// What somebody else does while the device is in the middle of something.
    static MEANWHILE: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
    static PLAIN: Cell<bool> = const { Cell::new(false) };
    static IDS: Cell<Option<u64>> = const { Cell::new(None) };
}

/// What a device is ended with. Nothing is cleaned up on the way out that a
/// killed program would not have cleaned up either.
pub struct Killed;

pub fn passed(_name: &'static str) {
    let meanwhile = MEANWHILE.take();
    if let Some(mut meanwhile) = meanwhile {
        meanwhile();
        MEANWHILE.set(Some(meanwhile));
    }
    match DIES_IN.get() {
        Some(0) => {
            DIES_IN.set(None);
            std::panic::resume_unwind(Box::new(Killed));
        }
        Some(left) => DIES_IN.set(Some(left - 1)),
        None => {}
    }
}

/// Lets somebody do something at every place that is passed.
pub fn meanwhile(what: Option<Box<dyn FnMut()>>) {
    MEANWHILE.set(what);
}

/// Ends the device after so many places, or not at all.
pub fn die_in(places: Option<u32>) {
    DIES_IN.set(places);
}

pub fn broken(how: &'static str) -> bool {
    // To watch a whole play with one flaw, from the outside.
    static ALWAYS: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let always = ALWAYS.get_or_init(|| std::env::var("NBK_FLAW").ok());
    BROKEN.get() == Some(how) || always.as_deref() == Some(how)
}

/// Does something with one flaw.
pub fn with_flaw<T>(how: Option<&'static str>, work: impl FnOnce() -> T) -> T {
    BROKEN.set(how);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    BROKEN.set(None);
    done.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// Does something on a disk where every copy takes room, whatever this one can do.
pub fn on_a_plain_disk(work: impl FnOnce()) {
    PLAIN.set(true);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    PLAIN.set(false);
    done.unwrap_or_else(|e| std::panic::resume_unwind(e));
}

pub fn is_plain() -> bool {
    PLAIN.get()
}

/// From here on, IDs are made in a fixed order, so that a run can be repeated.
pub fn plan_ids(from: Option<u64>) {
    IDS.set(from);
}

pub fn planned_id() -> Option<String> {
    let next = IDS.get()?;
    IDS.set(Some(next + 1));
    Some(format!("made-{next}"))
}

thread_local! {
    pub static WHO: Cell<&'static str> = const { Cell::new("") };
}

/// Says what a device does, for whoever watches a play again with `NBK_TRACE`.
pub fn trace(job: &dyn std::fmt::Debug, done: &dyn std::fmt::Debug) {
    if std::env::var("NBK_TRACE").is_ok() {
        eprintln!("    {} {job:?}: {done:?}", WHO.get());
    }
}
