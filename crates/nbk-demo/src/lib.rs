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
mod letter;
mod make;
mod nas;
mod parts;
mod post;
mod script;
mod when;

pub use clock::Clock;
pub use folder::Demo;
pub use large::{Large, Much};

use jiff::tz::TimeZone;
use nas::Nas;
use nbk_driver::json;
use nbk_tree::Tree;
use post::Post;
use script::{Script, Stage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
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
    /// It was made when people still had passwords, or users were not avatars yet.
    #[error("the demo in {} was made by an older version, and does not work with this one. Make it again: nbk demo --reset", at.display())]
    Old {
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
    /// The new organization could not be put on disk.
    #[error("filling the demo stopped: {0}")]
    Store(#[from] nbk_store::Error),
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

/// What their mail server knows them by. It never leaves this computer.
pub(crate) const MAIL_PASSWORD: &str = "low tide at six";

/// What is needed to use what was made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filled {
    /// The key that connects an AI to the avatar.
    pub claude: String,
    /// The code of each person, by the name they sign in with. In a demo it works
    /// as often as somebody likes.
    #[serde(default)]
    pub codes: BTreeMap<String, String>,
}

/// What the doors keep of a code, which is `nbk_server::code_hash`.
pub type HashOf = fn(&str) -> String;

/// Waits until the search index has read everything, so that the first search
/// finds what is there. If the index has a problem it catches up later, and that
/// is no reason to stop here.
pub async fn read_for_search(tree: &Tree) {
    while let Ok(Some(index)) = tree.indexed().await
        && index.waiting > 0
    {}
}

/// Fills an empty organization, and adds much of something if that is asked for.
/// `clock` has to be the clock of that tree. For one with mail in it, use
/// [`Demo`].
///
/// If this ends in an error, there is half an organization. Throw it away.
pub async fn fill(
    tree: &Tree,
    clock: &Clock,
    size: Size,
    large: &[Large],
    hash: HashOf,
) -> Result<Filled> {
    fill_with(tree, clock, size, large, &Servers::default(), hash).await
}

/// What runs beside the demo.
#[derive(Default)]
pub(crate) struct Servers {
    /// With everybody's mail.
    pub post: Option<Post>,
    /// The disk in the boathouse.
    pub nas: Option<Nas>,
}

/// The same, with inboxes if there is a mail server, and a connected folder if there
/// is a disk.
pub(crate) async fn fill_with(
    tree: &Tree,
    clock: &Clock,
    size: Size,
    large: &[Large],
    servers: &Servers,
    hash: HashOf,
) -> Result<Filled> {
    let when = When::new(clock.now(), TimeZone::system());
    // The real time comes back when this ends, whether it worked or not.
    let _borrowed = clock.borrow();
    clock.set(when.at(parts::people::FOUNDED, 9, 5));
    let mut stage = Stage::found(tree, when.clone(), hash, "Tidewater", "Dana").await?;
    let kinds = stage.kinds("dana").await?;
    let post = servers.post.as_ref().filter(|_| kinds.contains("inbox"));
    let nas = servers.nas.as_ref().filter(|_| kinds.contains("mount"));
    let mut script = Script::new(when.clone(), size, kinds.clone());
    parts::write(&mut script);
    // A server that is not on the internet has to be allowed by an Admin.
    let ports = post
        .into_iter()
        .flat_map(|post| <[u16; 2]>::from(post.ports()));
    let ports = ports.chain(nas.map(Nas::port));
    let allow: Vec<_> = ports.map(|port| format!("127.0.0.1:{port}")).collect();
    if !allow.is_empty() {
        let allow = json!({ "servers": allow });
        script.run(when.at(-57, 9, 0), "dana", "allow_servers", allow);
    }
    if let Some(nas) = nas {
        parts::nas::write(&mut script, nas.settings());
    }
    if let Some(post) = post {
        post.deliver(&when);
        parts::mail::write(&mut script, post.ports());
    }
    script.play(&mut stage, clock).await?;
    clock.set(when.start());
    large::add(&mut stage, large, clock, when.start()).await?;
    if post.is_some() {
        // Fetching mail takes real time, so from here on it is the real time.
        clock.set_real();
        let tended = tree.clone();
        let tending = tokio::spawn(async move { tended.tend().await });
        let here = mail_is_here(&stage).await;
        // Without the letters there is nothing to sort. They come later then.
        let sorted = match here {
            true => {
                let when = When::new(clock.now(), TimeZone::system());
                let mut script = Script::new(when, size, kinds);
                parts::mail::sort(&mut script);
                script.play(&mut stage, clock).await
            }
            false => Ok(()),
        };
        tending.abort();
        let _ = tending.await;
        sorted?;
    }
    Ok(Filled {
        claude: stage.keys.get("claude").cloned().unwrap_or_default(),
        codes: stage.codes,
    })
}

/// Waits until every inbox has fetched its mail, for a minute at most.
async fn mail_is_here(stage: &Stage) -> bool {
    let fetched = async |who: &str, path: &str| {
        let account = stage.record(who, path, "account", "account").await;
        account.is_ok_and(|account| account["fields"]["state"] == "fine")
    };
    for _ in 0..600 {
        let mut all = true;
        for (who, path) in parts::mail::inboxes() {
            all = all && fetched(who, path).await;
        }
        if all {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}
