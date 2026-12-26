//! Brings in what other services give people when they take their things out.
//!
//! [`Importing`] stands around the tree. It is a [`Core`] like the tree itself,
//! does the four operations about imports, and hands on everything else. What an
//! import makes, it makes with the operations everybody has, as the person who
//! started it. It has no way around access, quota or history, and drivers do not
//! know it is there.
//!
//! - The file is read by `nbk-formats`, in a process that can reach nothing.
//! - Each step has an ID that is the same every time. So an import that was cut
//!   off goes on, and does the last steps again without making anything twice.
//! - All of it goes into one new node. Putting that in the trash takes it back.
//! - What was closed to others goes into a closed folder of whoever imports, and
//!   only if they ask for it.
//!
//! No service is ever asked anything.

mod archives;
mod google;
mod hand;
mod jobs;
mod notion;
mod plant;
mod slack;
mod trello;
mod work;

use jobs::{Job, Jobs};
use nbk_core::op::{self, Read, Write};
use nbk_core::{
    Answer, Bytes, Caller, ConnectionKind, Contents, Core, Entry, Error, Events, Import,
    ImportState, Limits, Op, Request, Result, Target, Time,
};
use nbk_driver::async_trait;
use nbk_formats::Apart;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// How many files are read or brought in at once. The others wait.
const AT_ONCE: usize = 2;
/// How long somebody waits for the answer about a small file, before they are told
/// that it is still being read.
const MOMENT: Duration = Duration::from_millis(1500);

/// The tree, with imports.
#[derive(Clone)]
pub struct Importing(Arc<Inner>);

pub(crate) struct Inner {
    core: Arc<dyn Core>,
    formats: Apart,
    folder: PathBuf,
    clock: Arc<dyn Fn() -> Time + Send + Sync>,
    jobs: Jobs,
    turns: Semaphore,
}

impl Importing {
    /// Stands around `core`. `folder` belongs to imports alone: it remembers how
    /// far each one is.
    pub fn new(
        core: Arc<dyn Core>,
        formats: &Apart,
        folder: PathBuf,
        clock: Arc<dyn Fn() -> Time + Send + Sync>,
    ) -> std::io::Result<Self> {
        let limits = nbk_formats::apart::Limits {
            time: Duration::from_secs(120),
            memory: 1 << 30,
            input: 512 << 20,
            output: 256 << 20,
        };
        Ok(Self(Arc::new(Inner {
            core,
            formats: formats.with(limits),
            jobs: Jobs::open(folder.clone(), clock())?,
            folder,
            clock,
            turns: Semaphore::new(AT_ONCE),
        })))
    }
}

/// Which connection an import belongs to, if that one sees less than its owner.
/// What an AI looked into is its own, and it does not hear of the others.
async fn scope(core: &dyn Core, caller: &Caller) -> Result<Option<String>> {
    let me = nbk_core::ask(core, caller, op::GetMe {}).await?;
    let limited =
        |c: &nbk_core::Connection| c.kind == ConnectionKind::Ai || c.limits != Limits::NONE;
    Ok(me.through.filter(limited).map(|c| c.id))
}

impl Inner {
    fn now(&self) -> Time {
        (self.clock)()
    }

    /// One of theirs, and nobody else's.
    async fn find(&self, caller: &Caller, id: &str) -> Result<(Job, Option<String>)> {
        let scope = scope(&*self.core, caller).await?;
        let job = self.jobs.get(id).filter(|job| job.seen_by(caller, &scope));
        let job = job.ok_or_else(|| Error::not_found(format!("import {id}")))?;
        Ok((job, scope))
    }

    async fn read_export(self: &Arc<Self>, caller: &Caller, file: Target) -> Result<Import> {
        let scope = scope(&*self.core, caller).await?;
        let get = op::Get { r#ref: file };
        let entry = nbk_core::ask(&*self.core, caller, get).await?;
        let (Some(rev), Some(_), None) = (entry.rev, entry.bytes, &entry.r#ref.part) else {
            return Err(Error::bad_input("ref", "is not a file"));
        };
        // Somebody who comes back to the page of a file finds what they left.
        if let Some(job) = self.jobs.about(caller, &scope, &entry.r#ref, rev)
            && !self.is_out_of_date(caller, &job).await?
        {
            return self.jobs.import(&job.import.id);
        }
        let job = Job::new(caller, scope, &entry, rev, self.now())?;
        let id = job.import.id.clone();
        self.jobs.add(job)?;
        let (it, caller, of) = (self.clone(), caller.clone(), id.clone());
        let reading = tokio::spawn(async move { it.look_into(&of, caller).await });
        let _ = tokio::time::timeout(MOMENT, reading).await;
        self.jobs.import(&id)
    }

    /// Whether somebody put another part of a Takeout beside the others since they
    /// looked into it, or took one away. Nothing was made of it yet then.
    async fn is_out_of_date(&self, caller: &Caller, job: &Job) -> Result<bool> {
        if job.import.state != ImportState::Ready || job.import.service != google::NAME {
            return Ok(false);
        }
        let hand = hand::Hand::new(self.core.clone(), caller.clone(), &job.import.id);
        let now = google::beside(&hand, &job.import.file).await;
        let now = match now {
            Ok(now) => now,
            Err(work::End::Core(e)) => return Err(e),
            Err(_) => return Ok(true),
        };
        let same = |a: &jobs::With, b: &jobs::With| a.file.r#ref == b.file.r#ref && a.rev == b.rev;
        let all = now.iter().zip(&job.with).all(|(a, b)| same(a, b));
        Ok(now.len() != job.with.len() || !all)
    }

    async fn imports(&self, caller: &Caller, id: Option<String>) -> Result<Vec<Import>> {
        if let Some(id) = id {
            self.find(caller, &id).await?;
            return Ok(vec![self.jobs.import(&id)?]);
        }
        let scope = scope(&*self.core, caller).await?;
        Ok(self.jobs.of(caller, &scope))
    }

    async fn run_import(self: &Arc<Self>, caller: &Caller, ask: op::RunImport) -> Result<Import> {
        let (job, scope) = self.find(caller, &ask.id).await?;
        let refuse = |why: &str| Err(Error::refused(why));
        match job.import.state {
            ImportState::Running => return self.jobs.import(&ask.id),
            ImportState::Reading => return refuse("the file is still being read"),
            ImportState::Failed => return refuse("this file cannot be read"),
            ImportState::Done => return refuse("all of it is here already"),
            ImportState::Ready | ImportState::Stopped => {}
        }
        // The steps of a connection with limits are its own. Through another one
        // they would all be done again.
        if job.scope != scope {
            return refuse("it has to go on through the connection that started it");
        }
        let id = ask.id.clone();
        let hand = hand::Hand::new(self.core.clone(), caller.clone(), &id);
        if job.import.made.is_empty() {
            let to = match (ask.to, &job.import.to) {
                (Some(to), _) => to,
                (None, Some(to)) => to.clone().into(),
                (None, None) => return Err(Error::bad_input("to", "is required")),
            };
            let folder = hand.look(op::Get { r#ref: to }).await?;
            if !folder.holds_nodes {
                return Err(Error::bad_input("to", "is not a folder"));
            }
            let name = ask.name.as_deref().map(str::trim);
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                nbk_core::check_name(name)?;
            }
            self.jobs.change(&id, |job| {
                job.choose(folder.r#ref, name, &ask.without, ask.closed);
            })?;
        } else {
            still_there(&hand, &job.import).await?;
        }
        if !self.jobs.start(&id, self.now())? {
            return self.jobs.import(&id);
        }
        // The first step right away, so that whoever may not do this hears it now.
        if let Err(e) = work::begin(self, &hand, &id).await {
            self.jobs.stop(&id, job.import.state, None)?;
            return Err(e);
        }
        let (it, of) = (self.clone(), id.clone());
        tokio::spawn(async move { it.bring(&of, hand).await });
        self.jobs.import(&id)
    }

    async fn stop_import(&self, caller: &Caller, id: &str) -> Result<Import> {
        let (job, _) = self.find(caller, id).await?;
        if job.import.state == ImportState::Running {
            self.jobs.ask_to_stop(id);
            // It ends with the step it is at.
            for _ in 0..200 {
                if self.jobs.import(id)?.state != ImportState::Running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        self.jobs.import(id)
    }
}

/// Whoever threw away what an import made does not want more of it.
async fn still_there(hand: &hand::Hand, import: &Import) -> Result<()> {
    for made in &import.made {
        let get = op::Get {
            r#ref: made.r#ref.clone().into(),
        };
        let gone = match hand.look(get).await {
            Ok(entry) => entry.trashed.is_some(),
            Err(Error::NotFound { .. }) => true,
            Err(e) => return Err(e),
        };
        if gone {
            let why = format!(
                "{} is in the trash. Take it out again, or look into the file once more to start over",
                made.name
            );
            return Err(Error::refused(why));
        }
    }
    Ok(())
}

#[async_trait]
impl Core for Importing {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let it = &self.0;
        Ok(match request.op {
            Op::ReadExport(ask) => Answer::ReadExport(it.read_export(caller, ask.r#ref).await?),
            Op::Imports(ask) => Answer::Imports(it.imports(caller, ask.id).await?),
            Op::RunImport(ask) => Answer::RunImport(it.run_import(caller, ask).await?),
            Op::StopImport(ask) => Answer::StopImport(it.stop_import(caller, &ask.id).await?),
            _ => return it.core.run(caller, request).await,
        })
    }

    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer> {
        self.0.core.send(caller, request, bytes).await
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        self.0.core.write_late(caller, write, id, bytes).await
    }

    async fn open(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)> {
        self.0.core.open(caller, read).await
    }

    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        self.0.core.answer(caller, node, ask).await
    }

    async fn watch(&self, caller: &Caller, watch: op::Watch) -> Result<Box<dyn Events>> {
        self.0.core.watch(caller, watch).await
    }
}
