//! What each import is and how far it got. Kept in a small file for each, so that
//! it can go on after the program was started again.
//!
//! Losing such a file loses nothing that was brought in. And an old one does no
//! harm, because doing a step again makes nothing twice.

use nbk_core::{
    Caller, Crumb, Entry, Error, Import, ImportCount, ImportLeft, ImportPart, ImportState, Ref,
    Result, Rev, Time,
};
use nbk_driver::Value;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long one that is over is remembered.
const REMEMBERED: Time = 90 * 24 * 60 * 60 * 1000;
/// How many somebody can have. The oldest ones that do nothing go first.
const MOST: usize = 50;
/// How often progress is written down. What is lost in between is done again.
const OFTEN: Duration = Duration::from_secs(2);

/// Another file that belongs to an import, as it was when somebody looked into it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct With {
    pub file: Crumb,
    pub rev: Rev,
    pub bytes: u64,
}

/// An import, with what nobody else has to know.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Job {
    pub import: Import,
    user: String,
    /// The connection it belongs to, if that one has limits.
    pub scope: Option<String>,
    /// The revision of the file. It is read again at this one, whatever happens
    /// to the file meanwhile.
    pub rev: Rev,
    /// How large it is.
    #[serde(default)]
    pub bytes: u64,
    /// The other files that belong to it.
    #[serde(default)]
    pub with: Vec<With>,
    /// What was chosen.
    pub without: Vec<String>,
    pub closed: bool,
    /// How far each part is, in the words of whoever does it.
    pub at: BTreeMap<String, Value>,
    /// What turned out on the way to be left out, and how many of it.
    pub lost: BTreeMap<String, u64>,
}

/// A name for a new import that nobody can guess.
fn new_id() -> Result<String> {
    let mut bytes = [0; 16];
    let random = getrandom::fill(&mut bytes);
    random.map_err(|e| Error::broken(format!("the system gave no random numbers: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Job {
    pub fn new(
        caller: &Caller,
        scope: Option<String>,
        file: &Entry,
        rev: Rev,
        now: Time,
    ) -> Result<Self> {
        Ok(Self {
            import: Import {
                id: new_id()?,
                file: Crumb {
                    r#ref: file.r#ref.clone(),
                    name: file.name.clone(),
                },
                with: vec![],
                service: String::new(),
                state: ImportState::Reading,
                why: None,
                name: String::new(),
                holds: vec![],
                parts: vec![],
                left: vec![],
                done: 0,
                total: 0,
                to: None,
                made: vec![],
                began: now,
                ended: None,
            },
            user: caller.user.to_string(),
            scope,
            rev,
            bytes: file.bytes.unwrap_or(0),
            with: vec![],
            without: vec![],
            closed: false,
            at: BTreeMap::new(),
            lost: BTreeMap::new(),
        })
    }

    pub fn seen_by(&self, caller: &Caller, scope: &Option<String>) -> bool {
        self.user == caller.user.as_str() && (scope.is_none() || self.scope == *scope)
    }

    /// Takes in what somebody chose before the start.
    pub fn choose(&mut self, to: Ref, name: Option<&str>, without: &[String], closed: bool) {
        self.import.to = Some(to);
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            self.import.name = name.to_owned();
        }
        self.without = without.to_vec();
        self.closed = closed;
        self.settle();
    }

    /// Works out what comes along, and how much there is to do.
    pub fn settle(&mut self) {
        for part in &mut self.import.parts {
            part.on = !self.without.contains(&part.id) && (self.closed || !part.closed);
        }
        let on = |part: &&ImportPart| part.on;
        let parts = || self.import.parts.iter().filter(on);
        self.import.total = parts().map(|part| part.total).sum();
        self.import.done = parts().map(|part| part.done).sum();
    }

    /// What is left out, with what was found out on the way.
    pub fn leave(&mut self, what: &str, count: u64, why: &str) {
        if count == 0 {
            return;
        }
        let known = self.import.left.iter_mut().find(|left| left.what == what);
        match known {
            Some(left) => left.count = Some(count),
            None => self.import.left.push(ImportLeft {
                what: what.to_owned(),
                count: Some(count),
                why: why.to_owned(),
            }),
        }
    }
}

/// What to call one of them. Everything is counted under its plural.
const ONE: [(&str, &str); 40] = [
    ("accounts", "account"),
    ("albums", "album"),
    ("answers without their thread", "answer without its thread"),
    ("cards", "card"),
    ("cards that are in no list", "card that is in no list"),
    ("channels", "channel"),
    ("checklists", "checklist"),
    ("closed conversations", "closed conversation"),
    ("comments", "comment"),
    ("empty messages", "empty message"),
    ("files", "file"),
    ("lines such as “Kim joined”", "line such as “Kim joined”"),
    (
        "links in tables to things that are not in the file",
        "link in a table to something that is not in the file",
    ),
    ("letters that cannot be read", "letter that cannot be read"),
    ("lists", "list"),
    ("megabytes of mail", "megabyte of mail"),
    ("megabytes, only for you", "megabyte, only for you"),
    ("messages", "message"),
    ("messages from the future", "message from the future"),
    (
        "messages with a date that nobody can read",
        "message with a date that nobody can read",
    ),
    (
        "messages that were there twice",
        "message that was there twice",
    ),
    (
        "notes about changes and deletions",
        "note about a change or deletion",
    ),
    ("calendars", "calendar"),
    ("events that make no sense", "event that makes no sense"),
    ("files that cannot be read", "file that cannot be read"),
    ("notes", "note"),
    ("notes in the trash", "note in the trash"),
    ("pages", "page"),
    ("rows with a page", "row with a page"),
    ("people", "person"),
    ("photos", "photo"),
    ("photos in the trash", "photo in the trash"),
    ("tables", "table"),
    ("tasks", "task"),
    ("things at the top", "thing at the top"),
    ("services", "service"),
    ("tables that stay a CSV file", "table that stays a CSV file"),
    ("things that cannot be read", "thing that cannot be read"),
    ("labels and people beyond 500", "label or person beyond 500"),
    (
        "values that do not fit their column",
        "value that does not fit its column",
    ),
];

/// An import the way people read it.
fn told(mut import: Import) -> Import {
    let one = |what: &mut String, count: Option<u64>| {
        let single = ONE.iter().find(|(many, _)| *many == what);
        if let (Some(1), Some((_, single))) = (count, single) {
            *what = (*single).to_owned();
        }
    };
    let parts = import.parts.iter_mut().flat_map(|part| &mut part.holds);
    for holds in import.holds.iter_mut().chain(parts) {
        one(&mut holds.what, Some(holds.count));
    }
    for left in &mut import.left {
        one(&mut left.what, left.count);
    }
    import
}

/// So many of something.
pub(crate) fn count(what: &str, count: u64) -> ImportCount {
    ImportCount {
        what: what.to_owned(),
        count,
    }
}

struct Kept {
    job: Job,
    stop: bool,
    /// When it was written down last.
    written: Instant,
}

pub(crate) struct Jobs {
    folder: PathBuf,
    all: Mutex<BTreeMap<String, Kept>>,
}

impl Jobs {
    /// Finds what was there before. Whatever was under way was cut off.
    pub fn open(folder: PathBuf, now: Time) -> std::io::Result<Self> {
        std::fs::create_dir_all(&folder)?;
        let mut all = BTreeMap::new();
        for entry in std::fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.extension().is_none_or(|ending| ending != "json") {
                continue;
            }
            // One that is damaged can only be started over.
            let job = std::fs::read(&path).ok();
            let job = job.and_then(|bytes| serde_json::from_slice::<Job>(&bytes).ok());
            let Some(mut job) = job.filter(|job| job.import.began > now - REMEMBERED) else {
                let _ = std::fs::remove_file(&path);
                continue;
            };
            if job.import.state == ImportState::Running {
                job.import.state = ImportState::Stopped;
                job.import.why = Some("The server was started again.".into());
            }
            let kept = Kept {
                job,
                stop: false,
                written: Instant::now(),
            };
            all.insert(kept.job.import.id.clone(), kept);
        }
        // Nothing was made of these, and looking again takes a moment.
        all.retain(|_, kept| kept.job.import.state != ImportState::Reading);
        Ok(Self {
            folder,
            all: Mutex::new(all),
        })
    }

    fn hold(&self) -> MutexGuard<'_, BTreeMap<String, Kept>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self, job: &Job) -> Result<()> {
        let wrong = |e: String| Error::broken(format!("an import could not be written down: {e}"));
        let bytes = serde_json::to_vec(job).map_err(|e| wrong(e.to_string()))?;
        let path = self.folder.join(format!("{}.json", job.import.id));
        let write = || {
            let mut file = tempfile::NamedTempFile::new_in(&self.folder)?;
            file.write_all(&bytes)?;
            file.persist(&path).map_err(|e| e.error)?;
            Ok(())
        };
        write().map_err(|e: std::io::Error| wrong(e.to_string()))
    }

    pub fn add(&self, job: Job) -> Result<()> {
        let mut all = self.hold();
        let mut theirs: Vec<_> = all
            .values()
            .filter(|kept| kept.job.user == job.user)
            .map(|kept| (kept.job.import.began, kept.job.import.id.clone()))
            .collect();
        theirs.sort();
        let idle = |kept: &Kept| {
            let state = kept.job.import.state;
            !matches!(state, ImportState::Running | ImportState::Reading)
        };
        for (_, old) in theirs.iter().take((theirs.len() + 1).saturating_sub(MOST)) {
            if all.get(old).is_some_and(idle) {
                all.remove(old);
                let _ = std::fs::remove_file(self.folder.join(format!("{old}.json")));
            }
        }
        if theirs.len() >= MOST && !theirs.iter().any(|(_, id)| !all.contains_key(id)) {
            return Err(Error::refused("too many files are being read already"));
        }
        let kept = Kept {
            job,
            stop: false,
            written: Instant::now(),
        };
        all.insert(kept.job.import.id.clone(), kept);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<Job> {
        self.hold().get(id).map(|kept| kept.job.clone())
    }

    pub fn import(&self, id: &str) -> Result<Import> {
        let job = self.get(id);
        let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
        Ok(told(job.import))
    }

    /// One of the same file that is not over yet.
    pub fn about(
        &self,
        caller: &Caller,
        scope: &Option<String>,
        file: &Ref,
        rev: Rev,
    ) -> Option<Job> {
        let all = self.hold();
        let over = |job: &Job| matches!(job.import.state, ImportState::Done | ImportState::Failed);
        let mut same = all.values().map(|kept| &kept.job).filter(|job| {
            let main = || job.import.file.r#ref == *file && job.rev == rev;
            let other = |with: &With| with.file.r#ref == *file && with.rev == rev;
            job.seen_by(caller, scope) && (main() || job.with.iter().any(other))
        });
        same.find(|job| !over(job)).cloned()
    }

    /// Everything of somebody, newest first.
    pub fn of(&self, caller: &Caller, scope: &Option<String>) -> Vec<Import> {
        let all = self.hold();
        let theirs = all.values().map(|kept| &kept.job);
        let theirs = theirs.filter(|job| job.seen_by(caller, scope));
        let mut out: Vec<_> = theirs.map(|job| told(job.import.clone())).collect();
        out.sort_by_key(|import| std::cmp::Reverse(import.began));
        out
    }

    /// Changes one and writes it down.
    pub fn change(&self, id: &str, change: impl FnOnce(&mut Job)) -> Result<()> {
        self.edit(id, true, change)
    }

    /// Changes one, and writes it down now and then.
    pub fn progress(&self, id: &str, change: impl FnOnce(&mut Job)) -> Result<()> {
        self.edit(id, false, change)
    }

    fn edit(&self, id: &str, now: bool, change: impl FnOnce(&mut Job)) -> Result<()> {
        let mut all = self.hold();
        let kept = all.get_mut(id);
        let kept = kept.ok_or_else(|| Error::not_found(format!("import {id}")))?;
        change(&mut kept.job);
        if now || kept.written.elapsed() > OFTEN {
            self.write(&kept.job)?;
            kept.written = Instant::now();
        }
        Ok(())
    }

    /// Marks one as under way. `false` if it was already.
    pub fn start(&self, id: &str, now: Time) -> Result<bool> {
        let mut started = false;
        if let Some(kept) = self.hold().get_mut(id) {
            started = kept.job.import.state != ImportState::Running;
            kept.stop = false;
        }
        if started {
            self.change(id, |job| {
                job.import.state = ImportState::Running;
                job.import.why = None;
                job.import.began = now;
            })?;
        }
        Ok(started)
    }

    pub fn stop(&self, id: &str, state: ImportState, why: Option<String>) -> Result<()> {
        self.change(id, |job| {
            job.import.state = state;
            job.import.why = why;
        })
    }

    pub fn ask_to_stop(&self, id: &str) {
        if let Some(kept) = self.hold().get_mut(id) {
            kept.stop = true;
        }
    }

    pub fn is_to_stop(&self, id: &str) -> bool {
        self.hold().get(id).is_none_or(|kept| kept.stop)
    }
}
