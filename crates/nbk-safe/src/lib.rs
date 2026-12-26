//! Backups of an organization, and making it whole again from one.
//!
//! A backup is a place, such as a folder on another disk or a bucket, with states of
//! the organization in it. A state is everything at one moment. Only what is new
//! since the last one is copied, so a state every hour costs little.
//!
//! Everything in it is sealed with the [key](nbk_store::Key) of the organization.
//! The key itself is never in it. Whoever finds the place can see how much there
//! is and when it was made, and nothing else.
//!
//! ```text
//! backup.json          which backup this is, and whether a key fits
//! states/<when>-<id>   a state: which pieces its files are made of
//! packs/ab/<name>      pieces, many in one file, named by the SHA-256 of the file
//! ```
//!
//! A piece is named by what is in it, so the same piece is there once however many
//! states have it. A state is written last, when everything it needs is safely
//! there. So a program that dies leaves pieces that nobody needs, and never half
//! a state.

mod backup;
mod cache;
mod check;
mod clean;
mod error;
mod far;
mod keeper;
mod make;
mod packs;
mod restore;
mod sealed;
mod state;
mod stream;
mod target;

pub use backup::{Backup, Found};
pub use check::Checked;
pub use clean::{Cleaned, kept};
pub use error::{Error, Result};
pub use keeper::{Away, Doors, Keeper, News, Place, Places, Status, Way, Wishes};
pub use make::{Made, NoFolders, StillFolders};
pub use restore::{Missing, Restored, missing, restore};
pub use target::{Folder, Listed, Target};
