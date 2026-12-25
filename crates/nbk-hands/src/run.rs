//! A command on a computer, and what it printed, in one answer.

use crate::{Hands, hold};
use nbk_core::op::RunCommand;
use nbk_core::{Caller, Error, Ran, Result, Time, UserId};
use nbk_driver::json;
use nbk_link::Piece;
use nbk_link::terminal::{Ask, Said};
use nbk_link::words::what;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::timeout;

/// How many seconds a command may take, if nobody says, and at most.
const USUAL: u32 = 60;
const LONGEST: u32 = 600;
/// How much of what it prints is kept of the beginning, and as much of the end.
const HALF: usize = 64 << 10;
/// The most it can read.
const INPUT: usize = 4 << 20;
/// How long an answer is kept for somebody who asks a second time.
const KEPT: Time = 10 * 60 * 1000;

type Answer = watch::Receiver<Option<Result<Ran>>>;

/// Commands that were asked for with an ID, so that none runs twice.
#[derive(Default)]
pub(crate) struct Runs(Mutex<HashMap<(UserId, String), (Time, Answer)>>);

/// The beginning and the end of something long.
#[derive(Default)]
struct Kept {
    first: Vec<u8>,
    last: VecDeque<u8>,
    missing: usize,
}

impl Kept {
    fn push(&mut self, bytes: &[u8]) {
        let fits = (HALF - self.first.len()).min(bytes.len());
        self.first.extend(&bytes[..fits]);
        self.last.extend(&bytes[fits..]);
        let over = self.last.len().saturating_sub(HALF);
        self.last.drain(..over);
        self.missing += over;
    }

    fn text(mut self) -> String {
        if self.missing > 0 {
            let gap = format!("\n[{} bytes are left out here]\n", self.missing);
            self.first.extend(gap.as_bytes());
        }
        self.first.extend(self.last);
        String::from_utf8_lossy(&self.first).into_owned()
    }
}

impl Hands {
    /// Runs it, and waits until it is over. Asked twice with the same ID, it runs
    /// once.
    pub(crate) async fn run_command(
        &self,
        caller: &Caller,
        ask: RunCommand,
        request: Option<String>,
    ) -> Result<Ran> {
        // Also for an answer that is there already.
        let passed = self.0.dials.tree().may_use(caller, &ask.r#ref).await?;
        let Some(request) = request else {
            return self.run_now(caller, ask).await;
        };
        let now = self.0.now();
        let mut answer = {
            let mut runs = hold(&self.0.runs.0);
            runs.retain(|_, (at, answer)| *at + KEPT > now || answer.borrow().is_none());
            let new = || {
                let (done, answer) = watch::channel(None);
                let (it, caller) = (self.clone(), caller.clone());
                // Goes on if they hang up, because they will ask again.
                tokio::spawn(async move {
                    let ran = it.run_now(&caller, ask).await;
                    done.send_replace(Some(ran));
                });
                (now, answer)
            };
            let one = runs.entry((passed.who.user, request)).or_insert_with(new);
            one.1.clone()
        };
        let ran = answer.wait_for(Option::is_some).await;
        let ran = ran.map_err(|_| Error::broken("the command was lost"))?;
        ran.clone()
            .unwrap_or_else(|| Err(Error::broken("no answer")))
    }

    async fn run_now(&self, caller: &Caller, ask: RunCommand) -> Result<Ran> {
        let RunCommand {
            r#ref,
            run,
            input,
            seconds,
        } = ask;
        if run.trim().is_empty() {
            return Err(Error::bad_input("run", "must have something to run"));
        }
        let input = input.unwrap_or_default();
        if input.len() > INPUT {
            return Err(Error::bad_input("input", "is longer than 4 MB"));
        }
        let seconds = seconds.unwrap_or(USUAL).clamp(1, LONGEST);
        let wants = json!(Ask::Run { run });
        let dials = &self.0.dials;
        let session = dials.open_to(caller, &r#ref, what::TERMINAL, wants).await?;
        let (to, mut from) = (session.to, session.from);
        let (mut out, mut errors) = (Kept::default(), Kept::default());
        let feeding = async {
            let _ = to.send(Piece::Bytes(input.into_bytes().into())).await;
            let _ = to.send(Piece::End).await;
            // The stream lasts as long as we have this.
            std::future::pending::<Result<_>>().await
        };
        let reading = async {
            let mut is_error = false;
            loop {
                match from.recv().await {
                    Some(Ok(Piece::Bytes(bytes))) if is_error => errors.push(&bytes),
                    Some(Ok(Piece::Bytes(bytes))) => out.push(&bytes),
                    Some(Ok(Piece::Note(note))) => match serde_json::from_value(note) {
                        Ok(Said::Errors(now)) => is_error = now,
                        Ok(Said::Over { code, why }) => return Ok((code, why)),
                        _ => {}
                    },
                    Some(Ok(Piece::End)) | None => return Ok((None, None)),
                    // Cut off in the middle. What it printed so far is no longer
                    // theirs to see.
                    Some(Err(why)) => return Err(Error::refused(why)),
                }
            }
        };
        let ran = timeout(Duration::from_secs(seconds.into()), async {
            tokio::select! {
                ran = feeding => ran,
                ran = reading => ran,
            }
        });
        let late = || format!("it took longer than {seconds} seconds, and was ended");
        let (code, why) = match ran.await {
            Ok(ran) => ran?,
            Err(_) => (None, Some(late())),
        };
        Ok(Ran {
            code,
            why: why.map(|why| nbk_link::words::tidy(&why)),
            cut: out.missing > 0 || errors.missing > 0,
            out: out.text(),
            errors: errors.text(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beginning_and_the_end_of_something_long_are_kept() {
        let mut kept = Kept::default();
        kept.push(b"begin ");
        assert_eq!(kept.missing, 0);
        for _ in 0..100 {
            kept.push(&[b'.'; 5000]);
        }
        kept.push(b" end");
        let missing = kept.missing;
        assert_eq!(missing, 500_010 - 2 * HALF);
        let text = kept.text();
        assert!(text.starts_with("begin .") && text.ends_with(". end"));
        assert!(text.contains(&format!("[{missing} bytes are left out here]")));
    }
}
