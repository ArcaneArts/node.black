//! `nbk shell`: a terminal on a computer of the organization, as with `ssh`.
//!
//! With a terminal here it is one there, and it is still the same after the
//! connection was gone. With a command it runs that, with what comes in and goes
//! out as it is, and ends the way the command does.

use crate::show::plain;
use crate::there::{There, ask, runtime, words};
use clap::Args;
use crossterm::terminal;
use nbk_core::{Error, Target, op};
use nbk_driver::Value;
use nbk_link::terminal::{Ask, Said, Size, Tell};
use nbk_link::words::what;
use nbk_remote::{Heard, Program, Remote, Says};
use std::io::{self, IsTerminal as _, Read as _, Write as _};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

type Result<T> = std::result::Result<T, String>;

/// How this ends if the connection or the computer is the reason, as `ssh` does.
const OURS: i32 = 255;
/// How often to look whether the other end is still there.
const BEAT: Duration = Duration::from_secs(5);
/// After this long without an answer, the connection is dead.
const DEAD: Duration = Duration::from_secs(15);
/// How long to wait before trying again, at first and at most.
const SOON: Duration = Duration::from_millis(300);
const LATER: Duration = Duration::from_secs(5);
/// How long to be quiet about a connection that is gone.
const QUIET: Duration = Duration::from_secs(2);
/// Puts a terminal back into a state that somebody can type in, after a program in it
/// could not do that itself.
const CLEAN: &str = "\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\
                     \x1b[?7h\x1b[?25h\x1b[0m";

#[derive(Args)]
pub struct Shell {
    #[command(flatten)]
    there: There,
    /// The computer
    at: String,
    /// What to run there, in place of a shell to type in
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "COMMAND"
    )]
    run: Vec<String>,
    /// Gives the command a terminal, for one that fills the screen
    #[arg(short = 't', long)]
    terminal: bool,
    /// Goes back to a terminal that is still open, by its ID
    #[arg(long, value_name = "ID", conflicts_with_all = ["run", "terminal"])]
    again: Option<String>,
    /// Lists the terminals you have open there
    #[arg(long, conflicts_with_all = ["run", "terminal", "again"])]
    list: bool,
    /// Leads to the SSH server of that computer, for ssh, scp and git:
    /// ssh -o ProxyCommand='nbk shell --ssh /workshop' sam@workshop
    #[arg(long, conflicts_with_all = ["run", "terminal", "again", "list"])]
    ssh: bool,
}

/// The terminal here, while every key goes there as it is.
struct Raw;

impl Raw {
    fn new() -> Result<Self> {
        terminal::enable_raw_mode().map_err(|e| format!("this terminal: {e}"))?;
        Ok(Self)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

fn size() -> Size {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    Size { rows, cols }
}

fn note(it: &impl serde::Serialize) -> Value {
    serde_json::to_value(it).unwrap_or_default()
}

/// Prints something as it is. Nobody reads any more if it does not work.
fn print(bytes: &[u8]) -> bool {
    let mut out = io::stdout().lock();
    out.write_all(bytes).and_then(|()| out.flush()).is_ok()
}

/// Everything that is typed or comes through a pipe. The end is an empty piece.
fn typed() -> mpsc::Receiver<Vec<u8>> {
    let (to, from) = mpsc::channel(4);
    std::thread::spawn(move || {
        let mut piece = vec![0; 32 << 10];
        loop {
            let long = io::stdin().read(&mut piece).unwrap_or(0);
            if to.blocking_send(piece[..long].to_vec()).is_err() || long == 0 {
                return;
            }
        }
    });
    from
}

impl Shell {
    pub fn run(self) -> Result<()> {
        let remote = self.there.remote()?;
        let node: Target = self.at.parse().map_err(words)?;
        if self.list {
            return list(&remote, node);
        }
        let here = io::stdin().is_terminal() && io::stdout().is_terminal();
        let run = self.run.join(" ");
        let run = Some(run).filter(|run| !run.trim().is_empty());
        let start = match (self.again, run) {
            _ if self.ssh => Start::Plain(Ask::Ssh {}),
            (Some(id), _) => Start::Again(id),
            (None, run) if self.terminal || (run.is_none() && here) => Start::Shell(run),
            (None, run) => Start::Plain(Ask::Run {
                run: run.unwrap_or_else(|| "exec \"$SHELL\"".into()),
            }),
        };
        let ended = runtime()?.block_on(async {
            match start {
                Start::Plain(ask) => through(&remote, &node, ask).await,
                start => stay(&remote, &node, start).await,
            }
        });
        let code = match ended {
            Ok(code) => code,
            Err(why) => {
                eprintln!("nbk: {}", plain(&why));
                OURS
            }
        };
        // Something still waits for a key, and would keep us here.
        std::process::exit(code)
    }
}

enum Start {
    Shell(Option<String>),
    Again(String),
    Plain(Ask),
}

fn list(remote: &Remote, node: Target) -> Result<()> {
    let open = ask(remote, op::Terminals { r#ref: node }).map_err(words)?;
    for one in &open {
        let looking = if one.looking { "in use" } else { "" };
        println!("{}  {looking:6}  {}", plain(&one.id), plain(&one.title));
    }
    if open.is_empty() {
        println!("You have no terminal open there");
    }
    Ok(())
}

fn code_of(code: Option<i32>, why: Option<String>) -> Result<i32> {
    match (code, why) {
        (Some(code), _) => Ok(code),
        (None, why) => Err(why.unwrap_or_else(|| "it was ended".into())),
    }
}

/// Passes on what comes in and what goes out, until it is over.
async fn through(remote: &Remote, node: &Target, ask: Ask) -> Result<i32> {
    let ssh = matches!(ask, Ask::Ssh {});
    let opened = remote.program(node, what::TERMINAL, note(&ask)).await;
    let (mut says, mut from) = opened.map_err(words)?;
    let mut typed = typed();
    let feeding = async {
        while let Some(piece) = typed.recv().await {
            let sent = match piece.is_empty() {
                true => says.end().await,
                false => says.bytes(piece).await,
            };
            if sent.is_err() {
                break;
            }
        }
        // The other direction says how it ends.
        std::future::pending::<Result<i32>>().await
    };
    let reading = async {
        let mut errors = false;
        loop {
            match from.next().await.map_err(words)? {
                Heard::Bytes(bytes) if errors => {
                    let _ = io::stderr().write_all(&bytes);
                }
                Heard::Bytes(bytes) => {
                    if !print(&bytes) {
                        // As when a pipe breaks with any other program.
                        return Ok(141);
                    }
                }
                Heard::Note(said) => match serde_json::from_value(said) {
                    Ok(Said::Errors(now)) => errors = now,
                    Ok(Said::Over { code, why }) => return code_of(code, why),
                    _ => {}
                },
                Heard::End if ssh => return Ok(0),
                Heard::End => {}
                Heard::Over(why) => return Err(why),
            }
        }
    };
    tokio::select! {
        ended = feeding => ended,
        ended = reading => ended,
    }
}

/// How one connection to a terminal ended.
enum Left {
    Code(i32),
    /// Somebody here wants to go. It stays open there.
    Away,
    /// Another device has it.
    Taken,
    /// The other side ended it, or lost it, and says why.
    Over(String),
    /// Nobody answers any more.
    Gone,
}

/// A terminal here for one there.
struct Terminal {
    /// Whether keys come from a terminal. Otherwise they can be over long before the
    /// program is.
    here: bool,
    typed: mpsc::Receiver<Vec<u8>>,
    id: String,
    /// How much of it was printed here.
    have: u64,
    keys: Keys,
}

/// Finds what somebody types to get out, as with `ssh`: a new line, `~` and `.`
#[derive(Default)]
struct Keys {
    /// How many of these three were typed. A terminal begins with a new line.
    seen: usize,
    begun: bool,
}

impl Keys {
    /// What of it goes to the other side, and whether they want out.
    fn read(&mut self, typed: &[u8]) -> (Vec<u8>, bool) {
        if !std::mem::replace(&mut self.begun, true) {
            self.seen = 1;
        }
        let mut out = Vec::with_capacity(typed.len());
        for key in typed {
            self.seen = match (self.seen, key) {
                (1, b'~') => {
                    // It waits for what comes next.
                    self.seen = 2;
                    continue;
                }
                (2, b'.') => return (out, true),
                (2, b'~') => {
                    out.push(b'~');
                    0
                }
                (seen, key) => {
                    if seen == 2 {
                        out.push(b'~');
                    }
                    out.push(*key);
                    usize::from(matches!(key, b'\r' | b'\n'))
                }
            };
        }
        (out, false)
    }
}

async fn stay(remote: &Remote, node: &Target, start: Start) -> Result<i32> {
    let ask = match start {
        Start::Shell(run) => Ask::Shell { size: size(), run },
        Start::Again(id) => Ask::Again {
            id,
            size: size(),
            have: None,
            away: false,
        },
        Start::Plain(_) => return Err("that is no terminal".into()),
    };
    let opened = remote.program(node, what::TERMINAL, note(&ask)).await;
    let (says, from) = opened.map_err(words)?;
    let id = match serde_json::from_value(from.ready.clone()) {
        Ok(Said::Open { id: Some(id), .. }) => id,
        _ => return Err("the computer gave an answer nobody knows".into()),
    };
    let here = io::stdin().is_terminal();
    let raw = here.then(Raw::new).transpose()?;
    let mut it = Terminal {
        here,
        typed: typed(),
        id,
        have: 0,
        keys: Keys::default(),
    };
    let ended = it.stay(remote, node, says, from).await;
    let clean = !matches!(ended, Ok((_, true)));
    if clean {
        print(CLEAN.as_bytes());
    }
    drop(raw);
    if clean {
        println!();
    }
    match ended? {
        (Some(code), _) => Ok(code),
        (None, _) => {
            let (id, server) = (&it.id, plain(&node.to_string()));
            eprintln!("It is still open. Go back with: nbk shell {server} --again {id}");
            Ok(0)
        }
    }
}

impl Terminal {
    /// Stays with it, also when the connection is gone for a while. Gives how it
    /// ended, if it did, and whether the program in it ended by itself.
    async fn stay(
        &mut self,
        remote: &Remote,
        node: &Target,
        mut says: Says,
        mut from: Program,
    ) -> Result<(Option<i32>, bool)> {
        loop {
            let why = match self.look(&mut says, &mut from).await {
                Left::Code(code) => return Ok((Some(code), true)),
                Left::Away => return Ok((None, false)),
                Left::Taken => return Err("it is open on another device now".into()),
                Left::Over(why) => Some(why),
                Left::Gone => None,
            };
            let Some(new) = self.again(remote, node, why).await? else {
                return Ok((None, false));
            };
            (says, from) = new;
        }
    }

    /// Goes back to it. `None` if somebody here does not want to wait. If the other
    /// side does not have it any more, `why` was the reason.
    async fn again(
        &mut self,
        remote: &Remote,
        node: &Target,
        mut why: Option<String>,
    ) -> Result<Option<(Says, Program)>> {
        let (since, mut pause, mut told) = (Instant::now(), SOON, false);
        loop {
            let ask = note(&Ask::Again {
                id: self.id.clone(),
                size: size(),
                have: Some(self.have),
                away: false,
            });
            match remote.program(node, what::TERMINAL, ask).await {
                Ok(new) => {
                    if told {
                        print(b"\x1b7\x1b[1;1H\x1b[2K\x1b8");
                    }
                    return Ok(Some(new));
                }
                Err(Error::Unavailable { .. }) => {}
                Err(e) => return Err(why.take().unwrap_or_else(|| words(e))),
            }
            if !told && since.elapsed() > QUIET {
                told = true;
                print(
                    b"\x1b7\x1b[1;1H\x1b[7m The connection is gone. Trying again. \
                      Ctrl+C gives up. \x1b[0m\x1b8",
                );
            }
            let waiting = async {
                // What is typed now would arrive much later, when nobody expects it.
                while let Some(typed) = self.typed.recv().await {
                    if (typed.is_empty() && self.here) || typed.contains(&3) {
                        return;
                    }
                }
                std::future::pending().await
            };
            if timeout(pause, waiting).await.is_ok() {
                return Ok(None);
            }
            pause = (pause * 2).min(LATER);
        }
    }

    /// Passes on what both sides say, for as long as this connection lasts.
    async fn look(&mut self, says: &mut Says, from: &mut Program) -> Left {
        let mut now = size();
        let mut look = interval(Duration::from_millis(250));
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let (mut asked, mut answered) = (Instant::now(), Instant::now());
        // A new size makes a program draw everything again.
        let first = note(&Tell::Size(now));
        if says.note(first).await.is_err() {
            return Left::Gone;
        }
        let mut ends = std::pin::pin!(ends());
        // Once nothing can be sent, what they said before that still arrives: often
        // the last words of a program, and how it ended.
        let mut deaf = false;
        loop {
            let sent = tokio::select! {
                heard = from.next() => {
                    answered = Instant::now();
                    match heard {
                        Ok(Heard::Bytes(bytes)) => {
                            if !print(&bytes) {
                                let _ = says.note(note(&Tell::End {})).await;
                                return Left::Code(OURS);
                            }
                            self.have += bytes.len() as u64;
                            says.note(note(&Tell::Seen(self.have))).await
                        }
                        Ok(Heard::Note(said)) => {
                            match serde_json::from_value(said) {
                                Ok(Said::Jump { from, first }) => {
                                    self.have = from;
                                    print(format!("{CLEAN}\x1b[2J\x1b[H{first}").as_bytes());
                                }
                                Ok(Said::Taken {}) => return Left::Taken,
                                Ok(Said::Over { code: Some(code), .. }) => {
                                    let _ = says.note(note(&Tell::Known {})).await;
                                    return Left::Code(code);
                                }
                                Ok(Said::Over { why, .. }) => {
                                    let _ = says.note(note(&Tell::Known {})).await;
                                    let why = why.unwrap_or_else(|| "it was ended".into());
                                    return Left::Over(why);
                                }
                                // Titles are in what is printed as well.
                                _ => {}
                            }
                            Ok(())
                        }
                        Ok(Heard::End) => Ok(()),
                        Ok(Heard::Over(why)) => return Left::Over(why),
                        Err(_) => return Left::Gone,
                    }
                }
                Some(typed) = self.typed.recv(), if !deaf => {
                    let (out, away) = match self.here {
                        true => self.keys.read(&typed),
                        false => (typed.clone(), false),
                    };
                    if away || (typed.is_empty() && self.here) {
                        return Left::Away;
                    }
                    match out.is_empty() {
                        true => Ok(()),
                        false => says.bytes(out).await,
                    }
                }
                _ = look.tick() => {
                    let new = size();
                    if new != now {
                        now = new;
                        let _ = says.note(note(&Tell::Size(now))).await;
                    }
                    if answered.elapsed() > DEAD {
                        return Left::Gone;
                    }
                    if asked.elapsed() > BEAT && !deaf {
                        asked = Instant::now();
                        says.note(note(&Tell::Echo(0))).await
                    } else {
                        Ok(())
                    }
                }
                () = &mut ends => {
                    // The window here was closed, and nobody would come back.
                    let _ = says.note(note(&Tell::End {})).await;
                    sleep(Duration::from_millis(100)).await;
                    return Left::Code(OURS);
                }
            };
            deaf |= sent.is_err();
        }
    }
}

/// Waits until somebody ends this program. Keys do not, they go to the other side.
async fn ends() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (hup, term) = (
            signal(SignalKind::hangup()),
            signal(SignalKind::terminate()),
        );
        if let (Ok(mut hup), Ok(mut term)) = (hup, term) {
            tokio::select! {
                _ = hup.recv() => return,
                _ = term.recv() => return,
            }
        }
    }
    std::future::pending().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    #[test]
    fn a_new_line_a_tilde_and_a_dot_lead_out() {
        let read = |all: &[&str]| {
            let mut keys = Keys::default();
            let mut out = String::new();
            for typed in all {
                let (more, away) = keys.read(typed.as_bytes());
                out += &String::from_utf8(more).unwrap();
                if away {
                    return out + "<out>";
                }
            }
            out
        };
        assert_eq!(read(&["~."]), "<out>");
        assert_eq!(read(&["ls\r", "~", "."]), "ls\r<out>");
        assert_eq!(read(&["cd ~.\r"]), "cd ~.\r");
        assert_eq!(read(&["\r~~.\r~x"]), "\r~.\r~x");
        // Held back until the next key says what it was.
        assert_eq!(read(&["\r~"]), "\r");
        assert_eq!(read(&["\r~", "/bin\r"]), "\r~/bin\r");
    }

    #[test]
    fn it_ends_as_what_it_ran() {
        assert_eq!(code_of(Some(3), None), Ok(3));
        assert!(code_of(None, Some("access was taken away".into())).is_err());
    }

    #[test]
    fn what_is_asked_for_is_what_the_other_side_reads() {
        assert_eq!(note(&Ask::Ssh {}), json!({ "ssh": {} }));
        assert_eq!(note(&Tell::Seen(3)), json!({ "seen": 3 }));
    }
}
