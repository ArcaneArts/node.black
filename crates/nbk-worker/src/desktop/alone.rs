//! One look at the screen, in a program of its own.
//!
//! What macOS has for its keyboard may only be used by the first thread of a program,
//! and ends the program otherwise. With one for each person who looks, that is so, and
//! whatever else goes wrong in a library for screens ends that look, and not the jobs
//! and terminals of everybody else.
//!
//! It is told what is done in lines on its standard input. What it has to say comes
//! back as a line, with the bytes of a picture after it. When its input ends, so does
//! it, whatever became of the one that started it.

use super::{Begin, Gone, Out, Own, Screens, look};
use crate::Result;
use nbk_link::screen::{Said, Tell};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tokio::sync::mpsc;

/// The argument that makes this program show a screen.
const LOOK: &str = "worker-screen";
/// How long it may take to let go of everything once nobody looks any more.
const LETS_GO: Duration = Duration::from_secs(5);

/// A line of what comes back.
#[derive(Serialize, Deserialize)]
enum Line {
    /// Something is said, and so many bytes follow.
    Said(Said, usize),
    /// It is over, and why.
    Over(String),
}

/// Shows the screen, if this program was started for that, and never comes back from
/// it. Call this first of all.
pub fn serve_if_asked() {
    let asked = std::env::args_os().nth(1);
    if asked.is_some_and(|first| first == LOOK) {
        serve();
        std::process::exit(0);
    }
}

fn screens() -> Box<dyn Screens> {
    #[cfg(debug_assertions)]
    if std::env::var_os("NBK_SCREEN_STAND_IN").is_some() {
        return Box::new(super::stand_in::StandIn::default());
    }
    Box::new(Own)
}

fn serve() {
    let mut told = BufReader::new(std::io::stdin());
    let mut first = String::new();
    let begin = told.read_line(&mut first).ok();
    let Some(begin) = begin.and_then(|_| serde_json::from_str::<Begin>(&first).ok()) else {
        eprintln!("this is a part of nbk worker, which starts it by itself");
        return;
    };
    let (to, tells) = channel();
    std::thread::spawn(move || {
        for line in told.lines().map_while(std::result::Result::ok) {
            let tell = serde_json::from_str::<Tell>(&line);
            if tell.is_ok_and(|tell| to.send(tell).is_err()) {
                break;
            }
        }
        drop(to);
        // The system can hold on to somebody who asks for a picture.
        std::thread::sleep(LETS_GO);
        std::process::exit(0);
    });
    let (out, mut from) = mpsc::channel(1);
    let says = std::thread::spawn(move || {
        let mut to = std::io::stdout().lock();
        while let Some(next) = from.blocking_recv() {
            if say(&mut to, next).is_err() {
                return;
            }
        }
    });
    look(&*screens(), begin, &tells, &out);
    drop(out);
    let _ = says.join();
}

fn say(to: &mut impl Write, next: Out) -> std::io::Result<()> {
    let (line, bytes) = match next {
        Out::Note(said) => (Line::Said(said, 0), vec![]),
        Out::Picture(said, bytes) => (Line::Said(said, bytes.len()), bytes),
        Out::Over(why) => (Line::Over(why), vec![]),
    };
    let mut line = serde_json::to_vec(&line)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.write_all(&bytes)?;
    to.flush()
}

fn hear(from: &mut impl BufRead) -> std::io::Result<Out> {
    let mut line = String::new();
    from.read_line(&mut line)?;
    Ok(match serde_json::from_str(&line)? {
        Line::Said(said, 0) => Out::Note(said),
        Line::Said(said, long) => {
            let mut bytes = vec![0; long];
            from.read_exact(&mut bytes)?;
            Out::Picture(said, bytes)
        }
        Line::Over(why) => Out::Over(why),
    })
}

/// The same as [`look`], in a program that is started for it.
pub(super) fn look_alone(
    program: &Path,
    begin: &Begin,
    told: Receiver<Tell>,
    out: &mpsc::Sender<Out>,
) -> Option<String> {
    match start(program, begin, told, out) {
        Ok(why) => why,
        Err(why) => {
            let _ = out.blocking_send(Out::Over(why.clone()));
            Some(why)
        }
    }
}

fn start(
    program: &Path,
    begin: &Begin,
    told: Receiver<Tell>,
    out: &mpsc::Sender<Out>,
) -> Result<Option<String>> {
    let odd = |e: std::io::Error| format!("the program for the screen cannot be started: {e}");
    let mut command = Command::new(program);
    command
        .arg(LOOK)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Ctrl+C is for the worker. This one ends after it, and lets go of every key first.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(odd)?;
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("the program for the screen cannot be reached".into());
    };
    let mut first = serde_json::to_vec(begin).map_err(|e| e.to_string())?;
    first.push(b'\n');
    let _ = to.write_all(&first);
    std::thread::spawn(move || {
        // Its input ends with this, and then it does too.
        while let Ok(tell) = told.recv() {
            let Ok(mut line) = serde_json::to_vec(&tell) else {
                continue;
            };
            line.push(b'\n');
            if to.write_all(&line).is_err() {
                return;
            }
        }
    });
    let mut from = BufReader::new(from);
    let (mut why, mut sees) = (None, Ok(()));
    while let Ok(next) = hear(&mut from) {
        if let Out::Over(over) = &next {
            why = Some(over.clone());
        }
        // Read to the end also if nobody looks any more: whoever sits there may just
        // have ended it.
        if sees.is_ok() {
            sees = out.blocking_send(next).map_err(|_| Gone);
        }
    }
    let _ = child.wait();
    match (&why, sees) {
        (None, Ok(())) if !out.is_closed() => {
            Err("the program that shows the screen ended. Try again".into())
        }
        _ => Ok(why),
    }
}
