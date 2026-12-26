//! A command without a terminal: what it reads and prints, as it is. And the way to
//! the SSH server of this computer. Both end with their stream.

use super::family::Family;
use super::start::Start;
use crate::Result;
use nbk_link::terminal::Said;
use nbk_link::{In, Out, Piece, link};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::timeout;

/// How long to listen to what a command prints once it is over. Something it left
/// running could keep that open for ever.
const LAST_WORDS: Duration = Duration::from_secs(1);

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const OPEN: Said = Said::Open { id: None, quiet: 0 };

/// Ends everything it started, however this is left.
struct Ends(Arc<Family>);

impl Drop for Ends {
    fn drop(&mut self) {
        let family = self.0.clone();
        // It takes a moment, and whoever drops this may not wait.
        std::thread::spawn(move || family.end());
    }
}

/// Hands on what comes until it ends. Stops taking it in if nobody reads.
async fn feed(into: &mut In, mut to: impl AsyncWrite + Unpin) -> Result<()> {
    let mut open = true;
    loop {
        match into.next().await.map_err(words)? {
            Piece::Bytes(bytes) if open => {
                // A program may close its side long before it is done.
                open = to.write_all(&bytes).await.is_ok() && to.flush().await.is_ok();
            }
            Piece::Bytes(_) | Piece::Note(_) => {}
            Piece::End => break,
        }
    }
    let _ = to.shutdown().await;
    drop(to);
    // The command goes on until they leave or are cut off.
    Err(words(into.stopped().await))
}

/// Sends what a command prints. `last` is which of the two sent last, so that the
/// other side knows what is what.
async fn prints(
    out: &Out,
    mut from: impl AsyncRead + Unpin,
    errors: bool,
    last: &Mutex<bool>,
) -> Result<()> {
    let mut piece = vec![0; link::PIECE];
    loop {
        let long = from.read(&mut piece).await.map_err(words)?;
        if long == 0 {
            return Ok(());
        }
        let mut last = last.lock().await;
        if *last != errors {
            out.note(&Said::Errors(errors)).await.map_err(words)?;
            *last = errors;
        }
        out.send(&piece[..long]).await.map_err(words)?;
    }
}

/// Runs a command until it is over.
pub(super) async fn run(out: &Out, into: &mut In, start: Start, mark: &str) -> Result<()> {
    let mut command = Command::new(&start.args[0]);
    command.args(&start.args[1..]).env_clear().envs(start.env);
    command.current_dir(start.folder).kill_on_drop(true);
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Its own, so that nothing that is meant for this program reaches it.
    #[cfg(unix)]
    command.process_group(0);
    let child = command.spawn();
    let mut child = child.map_err(|e| format!("the shell cannot be started: {e}"))?;
    let family = Arc::new(Family::new(child.id().unwrap_or(0), mark));
    let _ends = Ends(family.clone());
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("a command without a way to talk to it".into());
    };
    out.note(&OPEN).await.map_err(words)?;
    let last = Mutex::new(false);
    let work = async {
        let printing = async {
            tokio::try_join!(
                prints(out, stdout, false, &last),
                prints(out, stderr, true, &last),
            )
        };
        tokio::pin!(printing);
        let status = tokio::select! {
            done = &mut printing => {
                done?;
                child.wait().await
            }
            status = child.wait() => {
                if let Ok(done) = timeout(LAST_WORDS, &mut printing).await {
                    done?;
                }
                status
            }
        };
        let status = status.map_err(words)?;
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        #[cfg(not(unix))]
        let signal: Option<i32> = None;
        let over = Said::Over {
            code: status.code().or(signal.map(|signal| 128 + signal)),
            why: signal.map(|signal| format!("it was ended by signal {signal}")),
        };
        out.note(&over).await.map_err(words)?;
        out.end().await.map_err(words)
    };
    tokio::select! {
        done = work => done,
        gone = feed(into, stdin) => gone,
    }
}

/// Leads to the SSH server of this computer, and nowhere else.
pub(super) async fn ssh(out: &Out, into: &mut In, port: u16) -> Result<()> {
    let line = match TcpStream::connect(("127.0.0.1", port)).await {
        Ok(line) => line,
        Err(_) => TcpStream::connect(("::1", port)).await.map_err(|_| {
            format!("no SSH server answers on this computer at port {port}. It may be off")
        })?,
    };
    let _ = line.set_nodelay(true);
    out.note(&OPEN).await.map_err(words)?;
    let (from, to) = line.into_split();
    let last = Mutex::new(false);
    let back = async {
        prints(out, from, false, &last).await?;
        out.end().await.map_err(words)
    };
    tokio::select! {
        done = back => done,
        gone = feed(into, to) => gone,
    }
}
