//! One try of one job, from the moment a computer is chosen until it is certain how
//! it ended.
//!
//! The rule that matters: **a job never runs twice at once without anybody
//! knowing.** When the line breaks in the middle, we do not know whether the job
//! still runs. So nobody else gets it until one of these is true:
//!
//! - The computer is back and says that it does not have the job. It only says that
//!   once nothing of it is left.
//! - [Long enough](crate::GRACE) has passed. A computer ends its jobs when it has
//!   not heard of us for a minute, so by then it has.
//!
//! If the computer comes back with the job before that, everything goes on where it
//! was, and nothing it printed is missing.

use crate::engine::{Live, Stop, caller};
use crate::store::{How, Job, State};
use crate::{Inner, Result, hold, wrong};
use nbk_core::op::{Create, Get};
use nbk_core::{Error, Level, Target, Time};
use nbk_dial::{Here, Using};
use nbk_link::words::jobs::{Ask, Ended, Put, Said, is_below};
use nbk_link::words::{Open, Who, tidy, what};
use nbk_link::{Error as Line, Piece, Stream};
use std::fs::{File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// How long a computer may take to say whether it wants a job.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a computer may take to let go of a job that is over. Until then the job
/// still counts as running, so this is short.
const GOODBYE: Duration = Duration::from_secs(5);
/// How long past its limit a job may still be there. The computer ends it, and this
/// is for one that does not.
const LATE: Time = 10 * 60 * 1000;
/// The most that one try may print and give back, in bytes.
const MOST_PRINTED: u64 = 65 << 20;
const MOST_LEFT: u64 = 8 << 30;
/// How many files one try may give back. A computer could otherwise fill the disk
/// with empty ones.
const MOST_LEFT_FILES: usize = 10_000;
/// The most that a job can say about its steps.
const MOST_SAID: u64 = 4 << 20;
/// How much of a file goes at once.
const PIECE: usize = 64 << 10;
/// How long to wait before asking a computer again that is there and did not
/// answer.
const AGAIN: Duration = Duration::from_millis(500);

/// How listening to a computer ended.
enum Heard {
    /// The job is over, and its files are here.
    Over(Ended),
    /// The line broke. Nobody knows whether the job still runs.
    Lost,
    /// The computer does not have the job.
    Gone(String),
    /// Somebody wants it to end, and the computer heard that.
    Stopped(Stop),
}

pub(crate) fn who(job: &Job) -> Who {
    let who = &job.wanted.who;
    Who {
        id: who.user.to_string(),
        handle: who.handle.clone(),
        name: tidy(&who.name),
    }
}

fn open(job: &Job, ask: &Ask) -> Result<Open> {
    Ok(Open {
        what: what::JOBS.into(),
        who: who(job),
        ask: serde_json::to_value(ask).map_err(wrong)?,
    })
}

fn lost(why: impl Into<String>) -> How {
    How {
        ended: Ended {
            why: Some(why.into()),
            ..Ended::default()
        },
        lost: true,
        refused: false,
    }
}

impl Inner {
    fn using(&self, job: &Job, live: &Live) -> Result<Using> {
        let about = format!("{}#job/{}", nbk_core::Ref::from(job.node.clone()), job.id);
        let id = Some(format!("{}-{}", job.id, live.turn));
        let (who, node) = (&job.wanted.who, &live.computer);
        self.dials.using(who, node, what::JOBS, id, Some(about))
    }

    /// Gives a job to a computer, and stays with it until it is over.
    pub async fn attend(self: Arc<Self>, job: Job, live: Arc<Live>, here: Arc<Here>) {
        let began = self.now();
        // The program we give it to. Another that takes this node's place later
        // cannot say whether this one still runs the job.
        let holder = Some(here.link.them());
        let mut using = match self.using(&job, &live) {
            Ok(using) => using,
            Err(e) => return self.ends(&job, &live, never(&e.to_string()), None),
        };
        let how = match self.start(&job, &live, &here).await {
            Ok(stream) => {
                let heard = self.listen(&job, &live, &here, stream, began).await;
                self.until_over(&job, &live, heard, began, holder).await
            }
            // It said no, so nothing of it has happened there.
            Err(Start::Refused(why)) => {
                self.did_not_want(&job.id, &here);
                let mut how = never(&why);
                how.refused = true;
                (how, None)
            }
            Err(Start::Broken(why)) => (never(&why), None),
            // It may have begun.
            Err(Start::Unknown) => {
                self.until_over(&job, &live, Heard::Lost, began, holder)
                    .await
            }
        };
        if let Some(why) = &how.0.ended.why {
            using.because(tidy(why));
        }
        drop(using);
        self.ends(&job, &live, how.0, how.1);
    }

    /// The same for one that a computer had when the server was started again.
    pub async fn attend_again(self: Arc<Self>, job: Job, live: Arc<Live>, began: Time) {
        let using = self.using(&job, &live);
        // After a restart we did not see who holds it. The one bound to the node is
        // asked, as before.
        let (how, stop) = self.until_over(&job, &live, Heard::Lost, began, None).await;
        if let (Ok(mut using), Some(why)) = (using, &how.ended.why) {
            using.because(tidy(why));
        }
        self.ends(&job, &live, how, stop);
    }

    fn ends(&self, job: &Job, live: &Live, how: How, stop: Option<Stop>) {
        if let Err(e) = self.after(job, live.turn, &how, stop) {
            // It stays in the list of what goes on, so nobody else gets it. The next
            // start of the server finds it.
            (self.trouble)(&format!("job {} could not be ended: {e}", job.id));
        }
    }

    /// Goes back to the computer as often as it takes.
    async fn until_over(
        &self,
        job: &Job,
        live: &Live,
        mut heard: Heard,
        began: Time,
        holder: Option<nbk_link::Public>,
    ) -> (How, Option<Stop>) {
        let mut stop = None;
        // When we last knew that it was there.
        let mut seen = self.now();
        loop {
            match heard {
                Heard::Over(ended) => {
                    let how = How {
                        ended,
                        ..How::default()
                    };
                    return (how, stop);
                }
                Heard::Gone(why) => return (lost(why), stop),
                Heard::Stopped(why) => {
                    let how = How {
                        ended: Ended {
                            why: Some(why.why.clone()),
                            ..Ended::default()
                        },
                        ..How::default()
                    };
                    return (how, Some(why));
                }
                Heard::Lost => {}
            }
            heard = loop {
                // Whoever stopped it does not want to wait for a computer that is
                // away. It ends the job by itself, and hears of it when it is back.
                if let Some(why) = live.stop.borrow().clone() {
                    stop.get_or_insert(why);
                }
                if let Some(stop) = &stop {
                    break Heard::Stopped(stop.clone());
                }
                if self.now() - seen > self.grace {
                    break Heard::Gone("the computer went away in the middle of it".into());
                }
                sleep(AGAIN).await;
                let Some(here) = self.dials.here(&live.computer) else {
                    continue;
                };
                // A different program may stand for the node by now. It cannot say
                // whether the one we gave the job to still runs it, which it may for
                // up to a minute. So only the grace timer counts until then.
                if holder.is_some_and(|key| here.link.them() != key) {
                    continue;
                }
                let has = here.hello().jobs;
                if !has
                    .iter()
                    .any(|one| one.job == job.id && one.turn == live.turn)
                {
                    let why = "the computer was started again in the middle of it";
                    break Heard::Gone(why.into());
                }
                match self.go_on(job, live, &here).await {
                    Ok(stream) => {
                        let heard = self.listen(job, live, &here, stream, began).await;
                        seen = self.now();
                        break heard;
                    }
                    Err(Start::Refused(why)) => break Heard::Gone(why),
                    Err(_) => {}
                }
            };
        }
    }

    /// Offers a job to a computer. Comes back once it has said yes and has all of
    /// its files.
    async fn start(&self, job: &Job, live: &Live, here: &Here) -> Result<Stream, Start> {
        let broken = |e: Error| Start::Broken(e.to_string());
        let mut spec = job.wanted.spec.clone();
        spec.secrets = self.unseal(&job.id).await.map_err(broken)?;
        for (name, theirs) in &job.wanted.borrowed {
            let secret = self.tree().secret_of(&job.node, theirs).await;
            let secret = secret.map_err(broken)?;
            let missing = || Start::Broken(format!("there is no secret for {name} any more"));
            let secret = secret.ok_or_else(missing)?;
            spec.secrets
                .insert(name.clone(), secret.reveal().to_owned());
        }
        if job.wanted.door.is_some() {
            spec.door = Some(self.door_key(job, live.turn).await.map_err(broken)?);
        }
        let ask = Ask::Start {
            job: job.id.clone(),
            turn: live.turn,
            spec: Box::new(spec),
        };
        let mut stream = begin(here, &open(job, &ask).map_err(broken)?).await?;
        let put = async {
            for (number, (path, bytes)) in job.wanted.files.iter().enumerate() {
                let file = self.store.file(&job.id, number);
                put_file(&stream.out, &file, path, *bytes).await?;
            }
            stream.out.note(&Put::Go).await
        };
        tokio::select! {
            done = put => match done {
                Ok(()) => {}
                Err(Line::Nonsense(why)) => return Err(Start::Broken(why.into())),
                Err(Line::Stopped(why)) => return Err(Start::Broken(tidy(&why))),
                Err(_) => return Err(Start::Unknown),
            },
            // It cannot go on, such as with a full disk.
            Err(e) = stream.into.over_early() => return Err(match e {
                Line::Stopped(why) => Start::Broken(tidy(&why)),
                _ => Start::Unknown,
            }),
        }
        Ok(stream)
    }

    /// Asks a computer that is back for the rest.
    async fn go_on(&self, job: &Job, live: &Live, here: &Here) -> Result<Stream, Start> {
        let ask = Ask::Attach {
            job: job.id.clone(),
            turn: live.turn,
            have: *live.printed.borrow(),
        };
        let open = open(job, &ask).map_err(|e| Start::Broken(e.to_string()))?;
        begin(here, &open).await
    }

    /// Keeps everything a computer says about a job until it is over.
    async fn listen(
        &self,
        job: &Job,
        live: &Live,
        here: &Here,
        mut stream: Stream,
        began: Time,
    ) -> Heard {
        let mut stop = live.stop.subscribe();
        let late = began + job.wanted.spec.limit as Time + LATE;
        let too_late = async {
            while self.now() < late {
                sleep(Duration::from_secs(1)).await;
            }
        };
        let heard = tokio::select! {
            heard = self.keep(job, live, &mut stream) => heard,
            // Never ends by itself. When this does, whatever goes on there is over.
            () = self.doors(job, live.turn, here), if job.wanted.door.is_some() => {
                Err(Keep::Line(Line::Nonsense("a door that closed")))
            }
            Ok(why) = stop.wait_for(Option::is_some) => {
                let why = why.clone().unwrap_or_else(|| Stop {
                    why: String::new(),
                    state: State::Stopped,
                });
                Ok(Heard::Stopped(why))
            }
            () = too_late => Ok(Heard::Stopped(Stop {
                why: "it took far too long, and the computer did not end it".into(),
                state: State::Failed,
            })),
        };
        match heard {
            Ok(Heard::Stopped(stop)) => {
                stream.stop(stop.why.clone());
                Heard::Stopped(stop)
            }
            Ok(Heard::Over(ended)) => {
                // Only now, because the computer forgets it then.
                let kept = stream.out.note(&Put::Kept).await;
                if kept.is_ok() {
                    let _ = timeout(GOODBYE, stream.into.next()).await;
                }
                Heard::Over(ended)
            }
            Ok(heard) => heard,
            Err(Keep::Line(Line::Stopped(why))) => Heard::Gone(tidy(&why)),
            Err(Keep::Line(_)) => Heard::Lost,
            Err(Keep::Ours(why)) => {
                (self.trouble)(&format!("job {}: {why}", job.id));
                let stop = Stop {
                    why,
                    state: State::Failed,
                };
                stream.stop(stop.why.clone());
                Heard::Stopped(stop)
            }
        }
    }

    async fn keep(&self, job: &Job, live: &Live, stream: &mut Stream) -> Result<Heard, Keep> {
        let place = self.store.printed(&job.id, live.turn);
        let above = place.parent().unwrap_or(&place);
        std::fs::create_dir_all(above).map_err(ours)?;
        let mut printed = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&place)
            .map_err(ours)?;
        let left = self.store.folder(&job.id).join("left");
        // From a time before this one that did not come to its end.
        let _ = std::fs::remove_dir_all(&left);
        let mut long = *live.printed.borrow();
        let report = self.store.report(&job.id, live.turn);
        let (mut over, mut file, mut sum) = (None::<Ended>, None::<(File, u64)>, 0_u64);
        let mut names = Vec::new();
        loop {
            match stream.into.next().await.map_err(Keep::Line)? {
                Piece::Bytes(bytes) => match &mut file {
                    Some((file, wants)) => {
                        let some = bytes.len() as u64;
                        *wants = wants.checked_sub(some).ok_or_else(nonsense)?;
                        file.write_all(&bytes).map_err(ours)?;
                    }
                    None if over.is_none() => {
                        long += bytes.len() as u64;
                        if long > MOST_PRINTED {
                            return Err(nonsense());
                        }
                        printed.write_all(&bytes).map_err(ours)?;
                        live.printed.send_replace(long);
                    }
                    None => return Err(nonsense()),
                },
                Piece::Note(note) => {
                    if file.take().is_some_and(|(_, wants)| wants > 0) {
                        return Err(nonsense());
                    }
                    match serde_json::from_value(note).map_err(|_| nonsense())? {
                        Said::Over(ended) if over.is_none() => over = Some(ended),
                        // Whoever wrote that program can write any path.
                        Said::File { path, bytes } if over.is_some() && is_below(&path) => {
                            sum = sum.saturating_add(bytes);
                            let wanted = |keep: &String| {
                                path == *keep || path.starts_with(&format!("{keep}/"))
                            };
                            if sum > MOST_LEFT
                                || names.len() >= MOST_LEFT_FILES
                                || !job.wanted.spec.keep.iter().any(wanted)
                            {
                                return Err(nonsense());
                            }
                            let place = left.join(&path);
                            let above = place.parent().unwrap_or(&left);
                            std::fs::create_dir_all(above).map_err(ours)?;
                            file = Some((File::create_new(&place).map_err(ours)?, bytes));
                            names.push(path);
                        }
                        Said::Report { bytes } if over.is_some() && bytes <= MOST_SAID => {
                            file = Some((File::create(&report).map_err(ours)?, bytes));
                        }
                        Said::Aside { text } => {
                            let text = format!("[{}]\n", tidy(&text));
                            long += text.len() as u64;
                            if long > MOST_PRINTED {
                                return Err(nonsense());
                            }
                            printed.write_all(text.as_bytes()).map_err(ours)?;
                            // Not counted, because the computer never sent it.
                        }
                        Said::Done => break,
                        _ => return Err(nonsense()),
                    }
                }
                Piece::End => return Err(nonsense()),
            }
        }
        printed.sync_all().map_err(ours)?;
        let mut ended = over.ok_or_else(nonsense)?;
        ended.why = ended.why.map(|why| tidy(&why));
        if !names.is_empty() && ended.code == Some(0) {
            let saved = self.save_left(job, &left, &names).await;
            if let Err(e) = saved {
                // The program worked, and what it was for is not there.
                ended = Ended {
                    why: Some(format!("its files could not be saved: {e}")),
                    ..Ended::default()
                };
            }
        }
        let _ = std::fs::remove_dir_all(&left);
        Ok(Heard::Over(ended))
    }

    /// Puts what a job left in the tree, as whoever started it.
    async fn save_left(&self, job: &Job, left: &Path, names: &[String]) -> Result<()> {
        let Some(into) = &job.wanted.into else {
            return Ok(());
        };
        let caller = caller(&job.wanted.who);
        let target = Target::Ref(into.clone().into());
        let entry = nbk_core::ask(
            &*self.core,
            &caller,
            Get {
                r#ref: target.clone(),
            },
        )
        .await?;
        if entry.level < Some(Level::Write) {
            let needs = Level::Write;
            return Err(Error::NoAccess { needs });
        }
        let new = |r#in: Target, name: String, kind: Option<&str>| Create {
            r#in,
            id: None,
            name,
            kind: kind.map(str::to_owned),
            input: Default::default(),
            text: None,
            blob: None,
            rename: true,
            dated: None,
        };
        let name = folder_name(&job.wanted.title);
        let top = nbk_core::ask(&*self.core, &caller, new(target, name, Some("folder"))).await?;
        let top = Target::Ref(top.entry.r#ref);
        let mut folders = std::collections::BTreeMap::from([(String::new(), top.clone())]);
        for path in names {
            let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
            let mut at = String::new();
            for step in above.split('/').filter(|step| !step.is_empty()) {
                let r#in = folders[&at].clone();
                at = format!("{at}/{step}");
                if !folders.contains_key(&at) {
                    let made = new(r#in, step.to_owned(), Some("folder"));
                    let made = nbk_core::ask(&*self.core, &caller, made).await?;
                    folders.insert(at.clone(), Target::Ref(made.entry.r#ref));
                }
            }
            let file = File::open(left.join(path)).map_err(wrong)?;
            let made = new(folders[&at].clone(), name.to_owned(), None);
            let made: nbk_core::Op = made.into();
            self.core.send(&caller, made.into(), Box::new(file)).await?;
        }
        self.store.left(&job.id, &[top.to_string()])
    }
}

/// A folder for what a job left, called like the job.
fn folder_name(title: &str) -> String {
    let odd = |c: char| if r#"/\:*?"<>|"#.contains(c) { ' ' } else { c };
    let name: String = title.chars().map(odd).take(80).collect();
    let name = name.trim().trim_matches('.').trim();
    match name.is_empty() {
        true => "job".into(),
        false => name.to_owned(),
    }
}

/// How offering a job went, if it did not work.
enum Start {
    /// The computer does not want it.
    Refused(String),
    /// Something is wrong with the job itself.
    Broken(String),
    /// The line broke, and it may have begun.
    Unknown,
}

/// What goes wrong while keeping what a computer says.
enum Keep {
    Line(Line),
    /// Our own disk, or something no right program says.
    Ours(String),
}

fn ours(e: impl std::fmt::Display) -> Keep {
    Keep::Ours(format!("what it printed cannot be kept: {e}"))
}

fn nonsense() -> Keep {
    Keep::Ours("the computer said something nobody understands".into())
}

fn never(why: &str) -> How {
    How {
        ended: Ended {
            why: Some(tidy(why)),
            never_began: true,
            ..Ended::default()
        },
        ..How::default()
    }
}

/// Opens a stream for a job, and waits for the yes.
async fn begin(here: &Here, open: &Open) -> Result<Stream, Start> {
    // Nothing went out if there is no line.
    let gone = |_| Start::Refused("the computer is not there any more".into());
    let mut stream = here.link.open(open).await.map_err(gone)?;
    match timeout(PATIENCE, stream.into.next()).await {
        Ok(Ok(Piece::Note(yes))) => match serde_json::from_value(yes) {
            Ok(Said::Yes) => Ok(stream),
            _ => Err(Start::Refused(
                "the computer gave an answer nobody knows".into(),
            )),
        },
        Ok(Err(Line::Stopped(why))) => Err(Start::Refused(tidy(&why))),
        Ok(Ok(_)) => Err(Start::Refused(
            "the computer gave an answer nobody knows".into(),
        )),
        Ok(Err(_)) => Err(Start::Unknown),
        Err(_) => {
            // It may still say yes. So it has to hear that this is over.
            stream.stop("it took too long to answer");
            Err(Start::Unknown)
        }
    }
}

async fn put_file(out: &nbk_link::Out, file: &Path, path: &str, bytes: u64) -> Result<(), Line> {
    let gone = |_| Line::Nonsense("a file of the job cannot be read");
    let mut file = File::open(file).map_err(gone)?;
    let path = path.to_owned();
    out.note(&Put::File { path, bytes }).await?;
    let mut piece = vec![0; PIECE];
    loop {
        let read = file.read(&mut piece).map_err(gone)?;
        if read == 0 {
            return Ok(());
        }
        out.send(&piece[..read]).await?;
    }
}

/// Everything that goes on. For whoever reads along.
pub(crate) fn live(it: &Inner, job: &str) -> Option<Arc<Live>> {
    hold(&it.live).get(job).cloned()
}
