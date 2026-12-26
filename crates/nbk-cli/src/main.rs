//! `nbk`: node.black in one program. It is the server, and everything a person can
//! do from a terminal.

mod acts;
mod away;
mod backup;
mod copy;
mod demo;
mod drivers;
mod export;
mod import;
mod job;
mod keep;
mod limits;
mod login;
mod look;
mod names;
mod post;
mod programs;
mod reach;
mod said;
mod seal;
mod serve;
mod shell;
mod show;
mod ssh;
mod sync;
mod there;
mod worker;

use clap::{CommandFactory, Parser, Subcommand};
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
    /// Starts the server. The first time, it prints a link, and whoever opens that
    /// makes the organization.
    Serve(Box<serve::Serve>),
    /// Starts a server on Tidewater, a made-up organization to try things on. It
    /// prints who can sign in, and keeps what you do there.
    Demo(demo::Demo),
    /// Signs in to a server, through the browser
    Login(login::LogIn),
    /// Signs out, and forgets the key
    Logout(login::LogOut),
    /// Shows that it is still you, for what asks for it, such as a vault
    Prove(login::Prove),
    /// Lists a folder
    Ls(acts::Ls),
    /// Prints a file
    Cat(acts::Cat),
    /// Copies a file from the server to here
    Get(acts::Get),
    /// Copies a file from here to the server
    Put(acts::Put),
    /// Copies a folder, or everything you can open, as plain files that need no
    /// node.black
    Export(export::Export),
    /// Makes a folder
    Mkdir(acts::Mkdir),
    /// Moves or renames something
    Mv(acts::Mv),
    /// Gives something a color, and an emoji or a picture in front of its name, for
    /// everybody who sees it: nbk look /projects/boats --color teal --emoji ⛵
    Look(look::Look),
    /// Copies files and folders, from a computer into the tree, from the tree to a
    /// computer, or anywhere else: nbk cp /workshop/sam/notes /projects
    Cp(copy::Cp),
    /// Puts something in the trash
    Rm(acts::Rm),
    /// Brings in what another service gave you when you took your things out:
    /// Slack, Trello, Notion or Google. It says what is in it, and nothing is made
    /// twice
    Import(import::Import),
    /// Finds things by their names and what is in them
    Find(acts::Find),
    /// Keeps a folder on this computer in step with one on a server, both ways, for
    /// as long as it runs.
    Sync(sync::Sync),
    /// Lets somebody in, or says who has access
    Share(acts::Share),
    /// Takes that back
    Unshare(acts::Unshare),
    /// Makes a link that shows a file or folder to anybody who has it
    Link(acts::Link),
    /// Uses an action of a node, such as adding an event to a calendar. With only
    /// the node, it says what there is
    Do(acts::Do),
    /// Does any operation there is. Alone, it lists them
    Op(acts::Operate),
    /// Runs something on a computer of the organization, and shows what it prints
    Job(job::Jobs),
    /// A terminal on a computer of the organization. With a command, it runs that and
    /// ends the way it does, also in a pipe: nbk shell /workshop ls -la
    Shell(shell::Shell),
    /// Makes this computer a part of an organization: a terminal, files, the screen
    /// and jobs, for whom you say
    Worker(worker::Work),
    /// Copies of the organization on another disk, in a bucket or on another server,
    /// always encrypted
    Backup(backup::Backups),
    /// Shows the key that opens the files and the backups, or moves it
    Key(backup::ShowKey),
    /// Encrypts the files on disk of an organization from before that was done
    Seal(seal::Seal),
    /// Makes an organization again from a backup and its key
    Restore(backup::Restore),
    /// Prints what makes a shell complete the commands. For zsh:
    /// nbk completion zsh > ~/.zfunc/_nbk
    Completion {
        /// The shell
        shell: clap_complete::Shell,
    },
}

fn main() -> ExitCode {
    // Before anything else: this program starts itself again to read a file from
    // a stranger, and that one must not do anything but read.
    nbk_formats::apart::serve_if_asked();
    // The same for one that keeps a job, so that it ends when we do.
    nbk_worker::jobs::serve_if_asked();
    // And for one that hides the key of this computer before it is a shell.
    nbk_worker::terminal::serve_if_asked();
    // And for one that shows somebody the screen, so that it can only take itself along.
    nbk_worker::desktop::serve_if_asked();
    let done = match Cli::parse().what {
        What::Serve(serve) => serve.run(),
        What::Demo(demo) => demo.run(),
        What::Login(it) => it.run(),
        What::Logout(it) => it.run(),
        What::Prove(it) => it.run(),
        What::Ls(it) => it.run(),
        What::Cat(it) => it.run(),
        What::Get(it) => it.run(),
        What::Put(it) => it.run(),
        What::Export(it) => it.run(),
        What::Mkdir(it) => it.run(),
        What::Mv(it) => it.run(),
        What::Look(it) => it.run(),
        What::Cp(it) => it.run(),
        What::Rm(it) => it.run(),
        What::Import(it) => it.run(),
        What::Find(it) => it.run(),
        What::Sync(it) => it.run(),
        What::Share(it) => it.run(),
        What::Unshare(it) => it.run(),
        What::Link(it) => it.run(),
        What::Do(it) => it.run(),
        What::Op(it) => it.run(),
        What::Job(it) => it.run(),
        What::Shell(it) => it.run(),
        What::Worker(it) => it.run(),
        What::Backup(backup) => backup.run(),
        What::Key(key) => key.run(),
        What::Seal(seal) => seal.run(),
        What::Restore(restore) => restore.run(),
        What::Completion { shell } => {
            let mut out = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "nbk", &mut out);
            let done = std::io::Write::write_all(&mut std::io::stdout(), &out);
            done.map_err(|e| e.to_string())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            // It can name something that somebody else made.
            eprintln!("nbk: {}", show::plain(&why));
            ExitCode::FAILURE
        }
    }
}
