//! `nbk`: node.black in one program. It is the server and, soon, everything a
//! person can do from a terminal.

mod demo;
mod drivers;
mod import;
mod keep;
mod limits;
mod serve;
mod there;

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
    /// Brings in what another service gave you when you took your things out:
    /// Slack, Trello, Notion or Google. It says what is in it, and nothing is made twice.
    Import(import::Import),
}

fn main() -> ExitCode {
    // Before anything else: this program starts itself again to read a file from
    // a stranger, and that one must not do anything but read.
    nbk_formats::apart::serve_if_asked();
    let done = match Cli::parse().what {
        What::Serve(serve) => serve.run(),
        What::Demo(demo) => demo.run(),
        What::Import(import) => import.run(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("nbk: {why}");
            ExitCode::FAILURE
        }
    }
}
