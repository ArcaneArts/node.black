//! What the desktop app does besides showing pages. It decides what the tray says, which notices
//! appear, where a link leads and which folder goes where on the disk.
//!
//! There is no window and no Tauri in here, so all of it can be tested in seconds. The shell, in
//! `apps/shell/src/desktop`, draws it and asks the system.
//!
//! It reaches the sync engine through one trait, [`Engine`]. [`StandIn`] is one without a server,
//! for tests and for looking at the tray.

mod awake;
mod computer;
mod engine;
mod icon;
mod keep;
mod link;
mod notice;
mod places;
mod real;
mod say;
mod spot;
mod stand_in;
mod tray;
mod watch;

pub use computer::{computer, free};
pub use engine::*;
pub use icon::{FRAMES, Ink, draw};
pub use keep::{Kept, Pause};
pub use link::{Link, read_link};
pub use notice::{Clock, Notices, Opens, Show, is_quiet};
pub use places::{Chosen, Step, arrange, let_go, plan};
pub use real::Real;
pub use spot::{Area, Screen, spot};
pub use stand_in::{Scene, StandIn};
pub use tray::{Button, Does, FolderRow, Glance, Happened, MovingRow, Need, Tray, tray};
