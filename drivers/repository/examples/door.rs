//! What an SSH server has to do for a repository. It is started with the
//! command someone's Git asked for, and talks through its own input and output.
//!
//! Try it with a repository made by `git init --bare`:
//!
//! ```text
//! GIT_SSH_COMMAND=target/debug/examples/door git clone anyone:/path/to/code.git
//! ```
//!
//! Pushing to a branch called `main` is refused, to have something to refuse.

use nbk_repository::git::{Door, Git, RefChange, Repo, Service, Style};
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let command = std::env::args().next_back().unwrap_or_default();
    match serve(&command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn serve(command: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (service, path) = Service::from_command(command).ok_or("only Git, please")?;
    let repo = Arc::new(Git::default().open(Path::new(&path))?);
    let door = Door {
        protocol: std::env::var("GIT_PROTOCOL").ok(),
        ..Door::new(Style::Talk)
    };
    let may = |_: &Repo, change: &RefChange| match change.branch_name() {
        Some("main") => Err("main changes through a pull request".to_owned()),
        _ => Ok(()),
    };
    let session = match service {
        Service::Fetch => repo.fetch(&door)?,
        Service::Push => repo.push(&door, may)?,
    };
    let (mut input, mut output) = session.split();
    // Never waited for: the other side keeps this open until we hang up.
    std::thread::spawn(move || {
        let (mut from, mut part) = (std::io::stdin().lock(), [0; 16 * 1024]);
        while let Ok(read @ 1..) = from.read(&mut part) {
            if input
                .write_all(&part[..read])
                .and_then(|()| input.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let (mut to, mut part) = (std::io::stdout().lock(), [0; 16 * 1024]);
    while let read @ 1.. = output.read(&mut part)? {
        to.write_all(&part[..read])?;
        to.flush()?;
    }
    for change in output.finish()? {
        eprintln!("{} changed", change.name);
    }
    Ok(())
}
