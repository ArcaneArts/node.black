//! Passing files straight to other computers in the same network, see `nbk-direct`: whether this
//! person wants it, and where this computer listens for it.
//!
//! There is one engine at a time, and so one of these.

use super::driven;
use nbk_direct::{Direct, Place, Setup};
use nbk_sync::Server;
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use tokio::runtime::Handle;

static WANTED: AtomicBool = AtomicBool::new(true);
static NOW: Mutex<Option<Arc<Direct>>> = Mutex::new(None);
/// Hears that something about it is different.
static TELL: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How it is doing, for the window of the tray.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub(super) struct Nearby {
    /// Whether this person wants it. By itself it is on.
    on: bool,
    /// Whether an Admin turned it off for everybody.
    off_for_all: bool,
    /// Where this computer listens right now, as addresses with a port.
    listens: Vec<String>,
}

fn now() -> MutexGuard<'static, Option<Arc<Direct>>> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Before any engine: what this person chose, and who wants to know.
pub(super) fn begin(on: bool, tell: impl Fn() + Send + Sync + 'static) {
    WANTED.store(on, Ordering::Relaxed);
    let _ = TELL.set(Box::new(tell));
}

/// Stands in front of the server for a new engine.
pub(crate) fn around(server: Arc<dyn Server>, runtime: Handle) -> Result<Arc<dyn Server>, String> {
    // A script that tries the app stays on this computer.
    let alone = driven::is() || cfg!(test);
    let direct = Direct::new(Setup {
        server,
        runtime,
        on: WANTED.load(Ordering::Relaxed),
        networks: Arc::new(move || match alone {
            true => vec![Place::loopback()],
            false => nbk_direct::here(),
        }),
        least: nbk_direct::LEAST,
        port: nbk_direct::PORT,
        often: nbk_direct::OFTEN,
        tell: Arc::new(|_| {
            if let Some(tell) = TELL.get() {
                tell();
            }
        }),
    });
    let direct = Arc::new(direct.map_err(|e| e.to_string())?);
    *now() = Some(direct.clone());
    Ok(direct)
}

/// Nobody is signed in any more.
pub(crate) fn over() {
    *now() = None;
}

/// Turns it on or off, from now on.
pub(super) fn turn(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    let direct = now().clone();
    if let Some(direct) = direct {
        direct.turn(on);
    }
}

pub(super) fn state() -> Nearby {
    let state = now().as_ref().map(|direct| direct.state());
    let state = state.unwrap_or_default();
    Nearby {
        on: WANTED.load(Ordering::Relaxed),
        off_for_all: state.off_for_all,
        listens: state.listens.iter().map(ToString::to_string).collect(),
    }
}
