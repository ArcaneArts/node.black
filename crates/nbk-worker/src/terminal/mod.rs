//! A terminal on this computer, for whoever its settings give one.
//!
//! A shell outlives the stream it came through. While nobody looks, the server goes
//! on holding the stream, and looks whether they still have access. When the line
//! breaks, nobody does that. Then it stays for [`ALONE`], and whoever comes back
//! finds it as it was.
//!
//! Somebody who is cut off loses everything they started here. Somebody who types
//! `exit` may leave something running on purpose, as with SSH.

mod family;
mod past;
mod plain;
mod shell;
mod start;

pub use start::serve_if_asked;

use crate::{Asked, Gives, Home, Result, Rules};
use async_trait::async_trait;
use family::{Everybody, Family};
use nbk_link::Stream;
use nbk_link::terminal::{Ask, Said, Size};
use nbk_link::words::Open;
use shell::{Left, Shell};
use start::Start;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long a shell stays after the line to the server broke.
pub const ALONE: Duration = Duration::from_secs(10 * 60);
/// How long it stays while the server holds it and nobody looks.
pub const FORGOTTEN: Duration = Duration::from_secs(24 * 60 * 60);
/// How many there can be at once.
const MOST: usize = 32;

/// Gives terminals.
pub struct Terminals(Arc<Here>);

struct Here {
    home: Home,
    /// This program, which hides a folder before it becomes a shell.
    program: PathBuf,
    /// To look again at whoever has a shell that no stream belongs to.
    rules: Rules,
    shells: Mutex<HashMap<String, Arc<Shell>>>,
    /// What people left running after their shell was over, by who they are.
    left: Mutex<HashMap<String, Vec<Arc<Family>>>>,
    looking: AtomicBool,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A name that nobody can guess.
fn new_id() -> Result<String> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Does something that takes a while. It is done also if nobody waits for it any
/// more.
async fn slowly(work: impl FnOnce() + Send + 'static) {
    let _ = tokio::task::spawn_blocking(work).await;
}

impl Terminals {
    /// Gets ready. `program` is this one, for starting it again.
    pub fn open(home: &Home, program: PathBuf) -> Result<Self> {
        Ok(Self(Arc::new(Here {
            home: home.clone(),
            program,
            rules: Rules::open(home)?,
            shells: Mutex::default(),
            left: Mutex::default(),
            looking: AtomicBool::new(false),
        })))
    }
}

impl Here {
    fn start(&self, asked: &Asked, run: Option<&str>, mark: &str, tty: bool) -> Result<Start> {
        let settings = &asked.allowed.settings.terminal;
        let ours = (&self.home, &*self.program);
        Start::new(settings, run, asked.allowed.full, ours, mark, tty)
    }

    fn shell(&self, asked: &Asked, size: Size, run: Option<&str>) -> Result<Arc<Shell>> {
        let id = new_id()?;
        let start = self.start(asked, run, &id, true)?;
        let mut shells = hold(&self.shells);
        if shells.values().filter(|one| !one.is_over()).count() >= MOST {
            return Err(format!("{MOST} terminals are open here, and no more fit"));
        }
        let open = asked.open.clone();
        let shell = Shell::start(id.clone(), open, asked.allowed.full, start, size)?;
        shells.insert(id, shell.clone());
        Ok(shell)
    }

    /// One that is there already. Somebody else's is not there, as far as we say.
    fn again(&self, asked: &Asked, id: &str) -> Result<Arc<Shell>> {
        let shell = hold(&self.shells).get(id).cloned();
        // Whoever signs in to that avatar later is somebody else.
        let who = |open: &Open| (open.who.id.clone(), open.who.person.clone());
        let theirs = shell.filter(|one| who(&one.open) == who(&asked.open));
        let same = theirs.filter(|one| one.full == asked.allowed.full);
        same.ok_or_else(|| "this terminal is not there any more".into())
    }

    /// Their shell is over because they ended it. What they left running stays.
    fn over(&self, shell: &Shell) {
        hold(&self.shells).remove(&shell.id);
        if shell.family.look(&Everybody::now()) > 0 {
            let who = shell.open.who.id.clone();
            let mut left = hold(&self.left);
            left.entry(who).or_default().push(shell.family.clone());
        }
    }

    /// Ends one terminal, with everything it started. The person's other terminals,
    /// and what they left running in ones that are over, are not touched.
    fn end_one(&self, shell: &Shell) {
        hold(&self.shells).remove(&shell.id);
        shell.end("they ended it");
    }

    /// Ends all that somebody has here, also what they left running earlier.
    fn cut_off(&self, who: &str, why: &str) {
        // Off the list first, so that nobody comes back to one that is ending.
        let theirs = |_: &String, one: &mut Arc<Shell>| one.open.who.id == *who;
        let shells: Vec<_> = hold(&self.shells).extract_if(theirs).collect();
        shells.iter().for_each(|(_, shell)| shell.end(why));
        let left = hold(&self.left).remove(who).unwrap_or_default();
        left.iter().for_each(|one| one.end());
    }

    /// Looks who belongs to whom, and ends what nobody wants any more.
    fn tidy(&self) {
        let shells: Vec<_> = hold(&self.shells).values().cloned().collect();
        let mut left = hold(&self.left);
        if shells.is_empty() && left.is_empty() {
            return;
        }
        let all = Everybody::now();
        left.retain(|_, all_left| {
            all_left.retain(|one| one.look(&all) > 0);
            !all_left.is_empty()
        });
        drop(left);
        self.rules.read_again();
        for shell in shells {
            shell.family.look(&all);
            let Some((since, held)) = shell.away() else {
                continue;
            };
            let may = self.rules.may(&shell.open);
            if !held && !may.is_ok_and(|may| may.full == shell.full) {
                // With a stream, whoever holds that hears of it.
                self.cut_off(&shell.open.who.id, "the settings of this computer changed");
                continue;
            }
            let most = if held { FORGOTTEN } else { ALONE };
            if since.elapsed() <= most {
                continue;
            }
            if shell.is_over() {
                self.over(&shell);
            } else {
                hold(&self.shells).remove(&shell.id);
                shell.end("nobody came back to it");
            }
        }
    }

    async fn show(
        self: &Arc<Self>,
        shell: Arc<Shell>,
        stream: &mut Stream,
        size: Size,
        have: Option<u64>,
        away: bool,
    ) -> Result<()> {
        let Stream { out, into } = stream;
        let left = shell.show(out, into, size, have, away).await?;
        let here = self.clone();
        match left {
            Left::Over => slowly(move || here.over(&shell)).await,
            Left::Done => {
                // Only this one terminal, and what it started. Their others, and what
                // they left running before, stay.
                slowly(move || here.end_one(&shell)).await;
            }
            Left::Ended(why) => {
                // Cut off. What they left running before goes with it.
                slowly(move || here.cut_off(&shell.open.who.id, &why)).await;
            }
            Left::Taken => {
                let _ = out.note(&Said::Taken {}).await;
                let _ = out.end().await;
            }
            Left::Gone | Left::OverUnseen => {}
        }
        Ok(())
    }
}

#[async_trait]
impl Gives for Terminals {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()> {
        let here = &self.0;
        let ask = serde_json::from_value(asked.open.ask.clone());
        let ask: Ask = ask.map_err(|_| "this program does not understand what you want")?;
        match ask {
            Ask::Shell { size, run } => {
                let shell = here.shell(&asked, size, run.as_deref())?;
                here.show(shell, stream, size, None, false).await
            }
            Ask::Again {
                id,
                size,
                have,
                away,
            } => {
                let shell = here.again(&asked, &id)?;
                here.show(shell, stream, size, have, away).await
            }
            Ask::Run { run } => {
                let mark = new_id()?;
                let start = here.start(&asked, Some(&run), &mark, false)?;
                plain::run(&stream.out, &mut stream.into, start, &mark).await
            }
            Ask::Ssh {} => {
                let port = asked.allowed.settings.terminal.ssh;
                plain::ssh(&stream.out, &mut stream.into, port).await
            }
        }
    }

    fn look(&self) {
        let here = self.0.clone();
        if !here.looking.swap(true, Ordering::AcqRel) {
            tokio::task::spawn_blocking(move || {
                here.tidy();
                here.looking.store(false, Ordering::Release);
            });
        }
    }

    async fn closed(&self, open: &Open, why: &str) {
        let (here, who, why) = (self.0.clone(), open.who.id.clone(), why.to_owned());
        slowly(move || here.cut_off(&who, &why)).await;
    }
}
