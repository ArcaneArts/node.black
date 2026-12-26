//! `nbk worker`: this computer as a part of an organization. What it does is in
//! `nbk-worker`, and `docs/COMPUTERS.md` says how all of it works.

use crate::{serve, show};
use clap::{Args, Subcommand};
use nbk_link::words::what;
use nbk_worker::{Home, Rules, Worker};
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub struct Work {
    /// Where its key and its settings are. Left out, a folder for programs in your
    /// home. Each organization needs one of its own
    #[arg(long, env = "NBK_WORKER", global = true)]
    folder: Option<PathBuf>,
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Lets this computer in, with a code from its page, and stays connected
    Join {
        /// The address of the server
        server: String,
        /// The code. With -, it is read from what comes in, so that nobody sees it
        /// in the list of programs
        code: String,
        /// Only join. Start it later with nbk worker run
        #[arg(long)]
        only: bool,
    },
    /// Connects, and stays connected
    Run,
    /// Says where this computer has joined, and what it gives to whom
    Show,
    /// Forgets the organization. The settings stay
    Leave,
}

impl Work {
    pub fn run(self) -> Result<()> {
        let folder = match self.folder {
            Some(folder) => folder,
            None => serve::home()?.join("worker"),
        };
        let home = Home::open(&folder)?;
        let runtime = tokio::runtime::Runtime::new();
        let runtime = runtime.map_err(|e| format!("it cannot start: {e}"))?;
        let say: nbk_worker::Say = Arc::new(|text| println!("{}", show::plain(text)));
        match self.what {
            What::Join { server, code, only } => {
                let code = match code.as_str() {
                    "-" => {
                        let mut code = String::new();
                        let read = std::io::stdin().take(100).read_to_string(&mut code);
                        read.map_err(|e| e.to_string())?;
                        code
                    }
                    _ => code,
                };
                runtime.block_on(nbk_worker::join(&home, &server, &code, &say))?;
                match only {
                    true => Ok(()),
                    false => runtime.block_on(stay(&home, say)),
                }
            }
            What::Run => runtime.block_on(stay(&home, say)),
            What::Show => runtime.block_on(about(&home)),
            What::Leave => home.leave(),
        }
    }
}

/// The screens of this computer. A build for trying things can be told to make some up,
/// so that nobody's real one is needed.
/// Everybody who looks sees the same ones then, or with `alone` each their own, in the
/// program that real ones are shown by.
fn desktop(program: PathBuf) -> nbk_worker::desktop::Desktop {
    #[cfg(debug_assertions)]
    if std::env::var_os("NBK_SCREEN_STAND_IN").is_some_and(|how| how != "alone") {
        let made_up = nbk_worker::desktop::stand_in::StandIn::default();
        return nbk_worker::desktop::Desktop::with(Arc::new(made_up));
    }
    nbk_worker::desktop::Desktop::open(program)
}

/// Stays connected until the program has to end.
async fn stay(home: &Home, say: nbk_worker::Say) -> Result<()> {
    let worker = Worker::open(home, say.clone())?;
    let program = std::env::current_exe().map_err(|e| format!("this program: {e}"))?;
    let terminals = nbk_worker::terminal::Terminals::open(home, program.clone())?;
    let jobs = nbk_worker::jobs::Jobs::open(home, program.clone(), say).await?;
    let worker = worker
        .giving(what::JOBS, Arc::new(jobs))
        .giving(what::TERMINAL, Arc::new(terminals))
        .giving(what::FILES, Arc::new(nbk_worker::files::Files::default()))
        .giving(what::DESKTOP, Arc::new(desktop(program)));
    tokio::select! {
        done = worker.run() => done,
        () = serve::end() => Ok(()),
    }
}

async fn about(home: &Home) -> Result<()> {
    match home.joined()? {
        Some(joined) => println!(
            "It joined {}. Its key is {}, the server's is {}.",
            show::plain(&joined.server),
            joined.me.public().short(),
            joined.key.short()
        ),
        None => println!("It has not joined anywhere."),
    }
    println!("Its settings are in {}", home.settings().display());
    let gives = Rules::open(home)?.gives(&nbk_worker::facts().await);
    for (what, to) in &gives.to {
        let to = to.iter().map(|one| match one.as_str() {
            "*" => "everybody with Write".to_owned(),
            one => show::plain(one),
        });
        println!("  {what}: {}", to.collect::<Vec<_>>().join(", "));
    }
    if gives.to.is_empty() {
        println!("  It gives nothing to anybody.");
    }
    Ok(())
}
