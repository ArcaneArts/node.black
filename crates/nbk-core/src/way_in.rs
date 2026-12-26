//! How a person signs in to an avatar.

use crate::{ChangeWayIn, Error, Hidden, Result, Time};
use nbk_driver::Value;
use serde::{Deserialize, Serialize};

/// Everything that lets a person in to one avatar. Doors fill it in and check
/// it, and the core keeps it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WayIn {
    /// What a passkey remembers, and not whose avatar it is. 32 letters and
    /// digits, empty as long as there is nothing else in here. Whoever has it is the
    /// same person as before, on this avatar or on another.
    pub id: String,
    /// One for each browser or device that keeps its own.
    pub passkeys: Vec<Passkey>,
    /// The app that shows a new code every half a minute. There can be one.
    pub authenticator: Option<Authenticator>,
    /// The hashes of the codes somebody keeps for the day they lose everything
    /// else. Each works once, and is gone from here after that.
    pub codes: Vec<String>,
}

/// A passkey, as a door keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passkey {
    /// Its ID, as text.
    pub id: String,
    /// What its owner calls it.
    pub name: String,
    /// When it was added.
    pub made: Time,
    /// The public half, in the way of the library that checks it.
    pub key: Value,
}

/// An authenticator app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Authenticator {
    /// What the app and the server both know, in Base32.
    pub secret: Hidden,
    /// When it was added.
    pub made: Time,
    /// The number of the half minute whose code was used last. That code and the
    /// ones before it do not work any more.
    pub used: i64,
    /// How many wrong codes there were since the last right one.
    pub wrong: u32,
}

/// A code as we compare it, however somebody typed it: `k7qf-93md` is the same as
/// `K7QF 93MD`, and so are letters and digits that look alike.
pub fn plain_code(typed: &str) -> String {
    let letters = typed.chars().filter(char::is_ascii_alphanumeric);
    let same = letters.map(|c| match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    });
    same.collect()
}

impl WayIn {
    /// Whether somebody can sign in with it.
    pub fn opens(&self) -> bool {
        self.lasts() || !self.codes.is_empty()
    }

    /// The same, more than a few times. Codes run out.
    pub fn lasts(&self) -> bool {
        !self.passkeys.is_empty() || self.authenticator.is_some()
    }

    /// A change that sets the codes somebody keeps, by their hashes, and nothing
    /// else. Enough to come in, for the people of a demo.
    pub fn with_codes(hashes: Vec<String>) -> ChangeWayIn {
        Box::new(move |way| {
            way.codes = hashes;
            Ok(())
        })
    }

    /// Uses one of the codes up.
    pub fn use_code(&mut self, hash: &str) -> Result<()> {
        let at = self.codes.iter().position(|code| code == hash);
        let at = at.ok_or_else(|| Error::refused("this code was used already"))?;
        self.codes.remove(at);
        Ok(())
    }
}
