//! The server that a command talks to, and the key it uses.

use clap::Args;
use nbk_remote::{How, Remote, client};
use std::sync::OnceLock;
use tokio::runtime::Runtime;
use url::Url;

/// Where requests run. For as long as the program does.
static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// Put into a command with `#[command(flatten)]`.
#[derive(Args)]
pub struct There {
    /// The address of the server, such as `https://files.example.org`. Your key
    /// there goes in `NBK_KEY`, and not in an option: everybody on this computer
    /// can read those
    #[arg(long, env = "NBK_SERVER")]
    server: Option<Url>,
}

impl There {
    /// A line to the server. Every call on it waits for the answer, so none may
    /// come from inside a runtime.
    pub fn remote(&self) -> Result<Remote, String> {
        let server = self.server.clone();
        let server = server.ok_or("which server? Say it with --server or NBK_SERVER")?;
        let key = std::env::var("NBK_KEY").ok().filter(|key| !key.is_empty());
        let key = key.ok_or(
            "there is no key. Make one on the page of your account, and put it in NBK_KEY",
        )?;
        let runtime = match RUNTIME.get() {
            Some(runtime) => runtime,
            None => {
                let new = Runtime::new().map_err(|e| format!("it cannot start: {e}"))?;
                RUNTIME.get_or_init(|| new)
            }
        };
        let how = How {
            http: client(),
            runtime: runtime.handle().clone(),
            notes: None,
        };
        Ok(Remote::new(server, key, how))
    }
}
