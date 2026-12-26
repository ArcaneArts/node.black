//! Everything that a terminal started, so that all of it can be ended.
//!
//! A program can leave the terminal it was started in, as a daemon does. So this
//! looks again and again while a terminal is open, and remembers who came from
//! whom. On Linux, everything that was started also carries a mark in its
//! environment. A Mac does not show the environment of its own programs.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// The variable with the mark.
pub(super) const MARK: &str = "NBK_TERMINAL";
/// How long something may take to end by itself once it was asked to.
const GENTLY: Duration = Duration::from_secs(2);
/// How often to look whether it has.
const LOOK: Duration = Duration::from_millis(50);
/// How often to look for something that was started while everything was ended.
const ROUNDS: usize = 10;

/// Every process there is right now.
pub(super) struct Everybody(System);

impl Everybody {
    pub(super) fn now() -> Self {
        let mut all = System::new();
        let about = match cfg!(target_os = "linux") {
            true => ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
            false => ProcessRefreshKind::nothing(),
        };
        all.refresh_processes_specifics(ProcessesToUpdate::All, true, about);
        Self(all)
    }
}

/// The processes of one terminal.
#[derive(Debug)]
pub(super) struct Family {
    /// The first one, which the others come from.
    first: u32,
    mark: String,
    /// Each with when it began. A number is given to somebody else later.
    known: Mutex<BTreeMap<u32, u64>>,
}

impl Family {
    pub(super) fn new(first: u32, mark: &str) -> Self {
        Self {
            first,
            mark: format!("{MARK}={mark}"),
            known: Mutex::default(),
        }
    }

    /// Looks who belongs to it by now. Says how many there are.
    pub(super) fn look(&self, all: &Everybody) -> usize {
        let all = all.0.processes();
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let began = |pid: u32| all.get(&Pid::from_u32(pid)).map(|it| it.start_time());
        known.retain(|pid, since| began(*pid) == Some(*since));
        if known.is_empty()
            && let Some(since) = began(self.first)
        {
            known.insert(self.first, since);
        }
        let own = std::process::id();
        loop {
            let before = known.len();
            for (pid, it) in all {
                let pid = pid.as_u32();
                if pid == own || known.contains_key(&pid) {
                    continue;
                }
                let from = |of: Option<Pid>| of.is_some_and(|of| known.contains_key(&of.as_u32()));
                let same = |of: Option<Pid>| of.is_some_and(|of| of.as_u32() == self.first);
                let marked = || it.environ().iter().any(|one| *one == *self.mark);
                if from(it.parent()) || same(it.session_id()) || marked() {
                    known.insert(pid, it.start_time());
                }
            }
            if known.len() == before {
                return before;
            }
        }
    }

    fn signal(&self, gently: bool) {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(unix)]
        for pid in known.keys() {
            use rustix::process::{Pid, Signal, kill_process};
            let signal = if gently { Signal::HUP } else { Signal::KILL };
            if let Some(pid) = Pid::from_raw(*pid as i32) {
                let _ = kill_process(pid, signal);
                // One that is held still does not hear that it should end.
                let _ = kill_process(pid, Signal::CONT);
            }
        }
        #[cfg(not(unix))]
        for pid in known.keys().filter(|_| !gently) {
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &pid.to_string()]);
            kill.stdout(std::process::Stdio::null());
            let _ = kill.stderr(std::process::Stdio::null()).status();
        }
    }

    /// Ends all of them, and comes back once nobody is left. Asks first. Only what
    /// runs as somebody else, such as after `sudo`, can stay.
    pub(super) fn end(&self) {
        if self.look(&Everybody::now()) == 0 {
            return;
        }
        self.signal(true);
        let asked = Instant::now();
        while asked.elapsed() < GENTLY {
            std::thread::sleep(LOOK);
            if self.look(&Everybody::now()) == 0 {
                return;
            }
        }
        // Whoever starts another one in the meantime is found in the next round.
        for _ in 0..ROUNDS {
            self.signal(false);
            std::thread::sleep(LOOK);
            if self.look(&Everybody::now()) == 0 {
                return;
            }
        }
    }
}
