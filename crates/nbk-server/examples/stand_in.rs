//! The doors on a small made-up organization that keeps nothing, for building
//! a client before the real core is there:
//!
//! `cargo run -p nbk-server --example stand_in`, with another port after `--`
//! if 4747 is taken.
//!
//! Then sign in with an invitation, `invite-sam` or `invite-dana`.

#[path = "../tests/doors/stand_in.rs"]
#[allow(dead_code, missing_docs, reason = "the tests use the rest")]
mod stand_in;

use nbk_server::{Door, Settings, serve};
use std::sync::Arc;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let core = Arc::new(stand_in::StandIn::organization());
    let uploads = tempfile::tempdir()?;
    let settings = Settings {
        uploads: uploads.path().to_owned(),
        uploads_key: None,
        texts: uploads.path().join("texts"),
        ..Settings::default()
    };
    let door = Door::new(core.clone(), core, settings)?;
    let port = std::env::args().nth(1).unwrap_or_else(|| "4747".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    println!("http://localhost:{}", listener.local_addr()?.port());
    println!("Sign in with POST /auth/accept and invite-sam or invite-dana.");
    serve(listener, door, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}
