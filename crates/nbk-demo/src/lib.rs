//! Tidewater, a made-up organization to try node.black on.
//!
//! Six people build small rowing boats and are three weeks from opening
//! orders for a new one. [`fill`] plays the last three months of their work
//! into an empty tree, through the same operations every door uses, as the
//! people who would have done it. The result is a normal organization: history
//! says who did what, undo works, and access is real.
//!
//! - [`Demo`] is the folder it is kept in, which it can clear and start over.
//! - [`Clock`] is what makes three months pass in a few seconds.
//! - `parts` has one file for each kind of thing. A new kind is one more.

mod clock;
pub mod exports;
mod folder;
mod large;
mod make;
mod parts;
mod script;
mod when;

pub use clock::Clock;
pub use folder::Demo;
pub use large::{Large, Much};

use jiff::tz::TimeZone;
use nbk_tree::Tree;
use script::{Script, Stage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use when::When;

/// What went wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Something in the folder could not be read or written.
    #[error("{}: {why}", at.display())]
    Io {
        /// The file or folder.
        at: PathBuf,
        /// What the system says.
        why: std::io::Error,
    },
    /// There is something in the folder that the demo did not put there.
    #[error("{} has something in it that the demo did not make. Choose a folder that is empty or does not exist", at.display())]
    NotOurs {
        /// The folder.
        at: PathBuf,
    },
    /// It is running.
    #[error("the demo in {} is running. Stop it first", at.display())]
    Running {
        /// The folder.
        at: PathBuf,
    },
    /// The organization said no to a step.
    #[error("filling the demo stopped where {who} wanted to {what}: {why}")]
    Step {
        /// Who did it.
        who: String,
        /// What they did.
        what: String,
        /// What the core said.
        why: nbk_core::Error,
    },
    /// The core said no to something else.
    #[error("filling the demo stopped: {0}")]
    Core(#[from] nbk_core::Error),
    /// A mistake in the demo itself.
    #[error("the demo does not know what to do: {0}")]
    Script(String),
}

/// What comes of making the demo.
pub type Result<T> = std::result::Result<T, Error>;

/// How much of everything there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    /// The people and a few things of each kind, for tests.
    Tiny,
    /// What a small company has after three months.
    #[default]
    Normal,
}

/// Somebody at Tidewater, for whoever wants to sign in as them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    /// What they sign in with.
    pub handle: &'static str,
    /// What people call them.
    pub name: &'static str,
    /// What they do, and what makes them worth trying.
    pub about: &'static str,
}

/// Everybody who can sign in, most powerful first.
pub const PEOPLE: &[Person] = parts::people::PEOPLE;

/// The password of all of them.
pub const PASSWORD: &str = "low tide at six";

/// What is needed to use what was made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
    /// The key that connects an AI to the avatar.
    pub claude: String,
}

/// Waits until the search index has read everything, so that the first search
/// finds what is there. If the index has a problem it catches up later, and that
/// is no reason to stop here.
pub async fn read_for_search(tree: &Tree) {
    while let Ok(Some(index)) = tree.indexed().await
        && index.waiting > 0
    {}
}

/// Fills an empty organization, and adds much of something if that is asked for.
/// `clock` has to be the clock of that tree, and `password` what the doors keep
/// for [`PASSWORD`].
///
/// If this ends in an error, there is half an organization. Throw it away.
pub async fn fill(
    tree: &Tree,
    clock: &Clock,
    size: Size,
    large: &[Large],
    password: &str,
) -> Result<Filled> {
    let when = When::new(clock.now(), TimeZone::system());
    // The real time comes back when this ends, whether it worked or not.
    let _borrowed = clock.borrow();
    clock.set(when.at(parts::people::FOUNDED, 9, 5));
    let mut stage = Stage::found(tree, when.clone(), password, "Tidewater", "Dana").await?;
    let mut script = Script::new(when.clone(), size, stage.kinds("dana").await?);
    parts::write(&mut script);
    script.play(&mut stage, clock).await?;
    clock.set(when.start());
    large::add(&mut stage, large, clock, when.start()).await?;
    Ok(Filled {
        claude: stage.keys.get("claude").cloned().unwrap_or_default(),
    })
}
