//! The worker without everything else in `nbk`, which is built in a tenth of the
//! time. For trying it in a container of another system:
//!
//! ```sh
//! cargo build -p nbk-worker --example worker
//! worker <folder> <address> <code>     # or only the folder, once it has joined
//! ```

use nbk_link::words::what;
use nbk_worker::jobs::{Jobs, serve_if_asked};
use nbk_worker::{Home, Say, Worker, desktop, join, terminal};
use std::path::Path;
use std::sync::Arc;

fn main() -> Result<(), String> {
    // This program starts itself again to keep a job, and that comes first.
    serve_if_asked();
    terminal::serve_if_asked();
    desktop::serve_if_asked();
    stay()
}

#[tokio::main]
async fn stay() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let say: Say = Arc::new(|text| println!("{text}"));
    let folder = args.first().ok_or("which folder?")?;
    let home = Home::open(Path::new(folder))?;
    if let [_, address, code] = &*args {
        join(&home, address, code, &say).await?;
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let terminals = terminal::Terminals::open(&home, program.clone())?;
    let jobs = Jobs::open(&home, program.clone(), say.clone()).await?;
    let worker = Worker::open(&home, say)?
        .giving(what::JOBS, Arc::new(jobs))
        .giving(what::TERMINAL, Arc::new(terminals))
        .giving(what::FILES, Arc::new(nbk_worker::files::Files::default()))
        .giving(what::DESKTOP, Arc::new(desktop::Desktop::open(program)));
    worker.run().await
}
