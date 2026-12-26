//! Kills a real process and looks at what it left behind.
//!
//! The child is this same test program, started again to run one scenario. It
//! writes down each change before trying it, and again once it was confirmed.
//! Those lines go straight to the operating system, which keeps them when the
//! child dies. The parent then opens the files and compares.

use super::faults;
use serde_json::Value;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const SCENARIO: &str = "NBK_SCENARIO";
const FOLDER: &str = "NBK_FOLDER";

/// What a child did, in its own words.
pub struct Journal(Mutex<std::fs::File>);

impl Journal {
    pub fn open(path: &Path) -> Self {
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(path);
        Self(Mutex::new(file.unwrap()))
    }
    fn line(&self, what: &str, change: &Value) {
        let line = format!("{what} {change}\n");
        self.0.lock().unwrap().write_all(line.as_bytes()).unwrap();
    }
    /// This is about to be tried.
    pub fn trying(&self, change: &Value) {
        self.line("trying", change);
    }
    /// This was confirmed, so it may never be lost.
    pub fn confirmed(&self, change: &Value) {
        self.line("confirmed", change);
    }
}

/// What a journal says: everything that was tried, in order, and whether it was
/// confirmed. A change that was tried twice counts once.
pub fn journal(path: &Path) -> Vec<(Value, bool)> {
    let mut all: Vec<(Value, bool)> = Vec::new();
    let Ok(file) = std::fs::File::open(path) else {
        return all;
    };
    for line in std::io::BufReader::new(file).lines() {
        let line = line.unwrap();
        // The last line may have been cut short by the end of the child.
        let Some((what, change)) = line.split_once(' ') else {
            continue;
        };
        let Ok(change) = serde_json::from_str::<Value>(change) else {
            continue;
        };
        match all.iter_mut().rev().find(|(c, _)| *c == change) {
            Some(known) => known.1 |= what == "confirmed",
            None => all.push((change, what == "confirmed")),
        }
    }
    all
}

/// Some scenarios go on until the parent ends them. If somebody stops the parent
/// first, nobody would, and the child would write to the disk for ever.
#[cfg(unix)]
fn end_with_the_parent() {
    let parent = rustix::process::getppid();
    std::thread::spawn(move || {
        while rustix::process::getppid() == parent {
            std::thread::sleep(Duration::from_millis(500));
        }
        std::process::exit(1);
    });
}

#[cfg(not(unix))]
fn end_with_the_parent() {}

/// Runs in the child.
#[test]
#[ignore = "the kill test starts this"]
fn child() {
    let Ok(scenario) = std::env::var(SCENARIO) else {
        return;
    };
    let folder = PathBuf::from(std::env::var(FOLDER).unwrap());
    end_with_the_parent();
    match scenario.as_str() {
        "blobs" => super::blobs::scenario(&folder),
        "blobs: seal" => super::sealed::scenario(&folder),
        "blobs many" => super::blobs::many_uploads(&folder),
        "db" => super::db::scenario(&folder),
        "db many" => super::db::many_writers(&folder),
        "store" => super::steps::scenario(&folder),
        "store: check" => super::steps::check(&folder),
        "store: seal" => super::sealing::scenario(&folder),
        "store: fill" => super::fill::scenario(&folder),
        "store: crowd" => super::crowd::scenario(&folder),
        "store: full" => super::steps::scenario_on_a_full_disk(&folder),
        "store: many files" => super::many::scenario(&folder),
        "store: open" => super::steps::just_open(&folder),
        #[cfg(target_os = "macos")]
        "store: gone" => super::gone::gone(&folder),
        #[cfg(target_os = "macos")]
        "store: used elsewhere" => super::gone::used_elsewhere(&folder),
        #[cfg(target_os = "macos")]
        "store: elsewhere" => super::gone::elsewhere(&folder),
        "store: no files left" => super::attack::no_files_left(&folder),
        "store: random" => super::random::scenario(&folder),
        other => panic!("there is no scenario {other}"),
    }
}

/// Starts a child.
pub fn start(scenario: &str, folder: &Path, extra: &[(&str, &str)]) -> Child {
    let command = Command::new(std::env::current_exe().unwrap());
    start_with(command, scenario, folder, extra)
}

/// Starts a child in some special way.
pub fn start_with(
    mut command: Command,
    scenario: &str,
    folder: &Path,
    extra: &[(&str, &str)],
) -> Child {
    command
        .args(["tests::kill::child", "--exact", "--ignored", "--nocapture"])
        .env(SCENARIO, scenario)
        .env(FOLDER, folder)
        .envs(extra.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command.spawn().unwrap()
}

/// Runs a child to its end, which must be a good one.
pub fn finish(child: Child) {
    let done = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{}: {said}", done.status);
}

/// Starts a child and runs it to its end. Returns what it said if that was not
/// a good one.
pub fn run(scenario: &str, folder: &Path, extra: &[(&str, &str)]) -> Result<(), String> {
    let done = start(scenario, folder, extra).wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    match done.status.success() {
        true => Ok(()),
        false => Err(format!("{}: {said}", done.status)),
    }
}

/// Every place a scenario passes, in order.
pub fn places(scenario: &str, folder: &Path, extra: &[(&str, &str)]) -> Vec<String> {
    let trace = folder.with_extension("trace");
    let mut extra = extra.to_vec();
    extra.push((faults::TRACE, trace.to_str().unwrap()));
    finish(start(scenario, folder, &extra));
    let text = std::fs::read_to_string(trace).unwrap();
    text.lines().map(str::to_owned).collect()
}

/// Runs a child that has to die at this place.
pub fn die_at(place: &str, scenario: &str, folder: &Path, extra: &[(&str, &str)]) {
    let mut extra = extra.to_vec();
    extra.push((faults::DIE_AT, place));
    let done = start(scenario, folder, &extra).wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(faults::was_killed(done.status), "at {place}: {said}");
}

/// The same for a place that it does not come past every time, such as one more folder
/// than two files with names nobody chose needed. Then it comes to its end.
pub fn die_at_or_end(place: &str, scenario: &str, folder: &Path) {
    let extra = [faults::QUICK, (faults::DIE_AT, place)];
    let done = start(scenario, folder, &extra);
    let done = done.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    let fine = faults::was_killed(done.status) || done.status.success();
    assert!(fine, "at {place}: {said}");
}

/// Kills the child at a moment nobody chose, once it has got something done.
pub fn kill_after_a_while(mut child: Child, journal: &Path) {
    let lines = || std::fs::read(journal).map_or(0, |j| j.iter().filter(|b| **b == b'\n').count());
    // Two lines for each change, and the last ones may still be on their way.
    let enough = lines() + 20 + chance(60);
    while lines() < enough && child.try_wait().unwrap().is_none() {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_micros(chance(9_000) as u64));
    child.kill().unwrap();
    let done = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(
        faults::was_killed(done.status),
        "it ended by itself: {said}"
    );
}

/// A number below `below` that is different every time.
pub fn chance(below: usize) -> usize {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(below) as usize % below
}

/// Does something for each item, a few at a time.
pub fn side_by_side<T: Sync>(items: &[T], work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    work(item);
                }
            });
        }
    });
}
