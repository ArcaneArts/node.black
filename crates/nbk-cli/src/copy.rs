//! `nbk cp`: copying between the tree and the computers in it. The server does it.

use crate::show::{plain, size};
use crate::there::{There, ask, words};
use clap::Args;
use nbk_core::{Copying, Target, op};
use std::io::{IsTerminal as _, Write as _};
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

/// How often to ask how far it is.
const EVERY: Duration = Duration::from_millis(500);

#[derive(Args)]
pub struct Cp {
    #[command(flatten)]
    there: There,
    /// What to copy, and at the end the folder to copy it to
    #[arg(required = true, num_args = 2..)]
    paths: Vec<String>,
    /// Do not wait until it is done
    #[arg(long)]
    detach: bool,
}

fn target(text: &str) -> Result<Target> {
    text.parse().map_err(words)
}

fn how_far(it: &Copying) -> String {
    let now = it.now.as_deref().map(plain).unwrap_or_default();
    format!("{} files, {}  {now}", it.files, size(it.bytes))
}

impl Cp {
    pub fn run(self) -> Result<()> {
        let remote = self.there.remote()?;
        let (to, from) = self.paths.split_last().ok_or("copy what, and where?")?;
        let from = from.iter().map(|one| target(one)).collect::<Result<_>>()?;
        let copy = op::Copy {
            from,
            to: target(to)?,
        };
        let mut one = ask(&remote, copy).map_err(words)?;
        if self.detach {
            println!("{}", plain(&one.id));
            return Ok(());
        }
        let shows = std::io::stderr().is_terminal();
        while one.busy {
            std::thread::sleep(EVERY);
            let all = ask(&remote, op::Copies {}).map_err(words)?;
            let id = one.id.clone();
            let now = all.into_iter().find(|it| it.id == id);
            one = now.ok_or("the server was started again in the middle of it")?;
            if shows {
                eprint!("\r\x1b[2K{}", how_far(&one));
                let _ = std::io::stderr().flush();
            }
        }
        if shows {
            eprint!("\r\x1b[2K");
        }
        for left in &one.left_out {
            eprintln!("left out {}: {}", plain(&left.path), plain(&left.why));
        }
        if let Some(why) = &one.why {
            return Err(why.clone());
        }
        println!("{} files, {}", one.files, size(one.bytes));
        match one.left_out.is_empty() {
            true => Ok(()),
            false => Err(format!("{} could not be copied", one.left_out.len())),
        }
    }
}
