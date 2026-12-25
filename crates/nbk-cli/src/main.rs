//! `nbk`: node.black in one program. It is the server and, soon, everything a
//! person can do from a terminal.

mod backup;
mod demo;
mod drivers;
mod keep;
mod limits;
mod serve;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// node.black, your files and everything around them.
#[derive(Parser)]
#[command(name = "nbk", version, arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Starts the server. The first time, it makes an organization and prints a
    /// link that lets you in.
    Serve(serve::Serve),
    /// Starts a server on Tidewater, a made-up organization to try things on. It
    /// prints who can sign in, and keeps what you do there.
    Demo(demo::Demo),
    /// Copies of the organization on another disk, always encrypted.
    Backup(backup::Backups),
    /// Shows the key that opens the backups.
    Key(backup::ShowKey),
    /// Makes an organization again from a backup and its key.
    Restore(backup::Restore),
}

fn main() -> ExitCode {
    // Before anything else: this program starts itself again to read a file from
    // a stranger, and that one must not do anything but read.
    nbk_formats::apart::serve_if_asked();
    let done = match Cli::parse().what {
        What::Serve(serve) => serve.run(),
        What::Demo(demo) => demo.run(),
        What::Backup(backup) => backup.run(),
        What::Key(key) => key.run(),
        What::Restore(restore) => restore.run(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("nbk: {why}");
            ExitCode::FAILURE
        }
    }
}
