//! What is said in the stream of a terminal.
//!
//! Bytes are what is typed on the way there and what is printed on the way back.
//! Whatever a terminal printed has a place, counted in bytes from its beginning. So
//! somebody whose connection broke says how much they have, and gets the rest.

use serde::{Deserialize, Serialize};

/// The most that may be on its way to somebody who has not said that they saw it.
/// Small, so that a key they press to stop something is not behind a lot of it.
pub const AHEAD: u64 = 64 << 10;

/// How large a terminal is, in letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    /// How many lines.
    pub rows: u16,
    /// How many letters in one.
    pub cols: u16,
}

impl Size {
    /// The same, or the nearest one that a program can live with.
    pub fn sane(self) -> Self {
        Self {
            rows: self.rows.clamp(1, 500),
            cols: self.cols.clamp(2, 1000),
        }
    }
}

/// What somebody wants, in [`Open::ask`](crate::words::Open::ask).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// A shell in a terminal. It stays when the connection breaks.
    Shell {
        /// How large.
        size: Size,
        /// Something to run in it in place of the shell itself.
        #[serde(default)]
        run: Option<String>,
    },
    /// One that is there already.
    Again {
        /// Which.
        id: String,
        /// How large it is where they look now.
        size: Size,
        /// How much of it they have. Left out, they start with nothing.
        #[serde(default)]
        have: Option<u64>,
        /// Nobody looks yet. Only a server says this, to go on holding one after the
        /// line was gone. It never takes one away from somebody.
        #[serde(default)]
        away: bool,
    },
    /// A command without a terminal, with what it reads and what it prints as they
    /// are. It ends with the stream.
    Run {
        /// For the shell.
        run: String,
    },
    /// The SSH server of that computer.
    Ssh {},
}

/// What is told to a terminal in between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tell {
    /// It is this large now.
    Size(Size),
    /// Everything before this place was seen.
    Seen(u64),
    /// Nobody looks at it any more. It goes on.
    Away {},
    /// They know that the program is over, and how it ended. Until they say so it is
    /// kept, because a line can break with the last words still on it.
    Known {},
    /// End it, with everything it started.
    End {},
    /// Say the same back, so that they know that all of the way works.
    Echo(u64),
}

/// What a terminal tells in between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// The first thing.
    Open {
        /// What it is called, for coming back to it. Only one that stays has a name.
        id: Option<String>,
        /// Everything before this place was shown to somebody. Whatever asks a
        /// question in there was answered, so it must not be answered again.
        quiet: u64,
    },
    /// Forget what was shown. What comes next begins at this place.
    Jump {
        /// The place.
        from: u64,
        /// What to print first, so that it looks as if everything before had been
        /// printed too.
        first: String,
    },
    /// What the program calls itself, for the top of a window.
    Title(String),
    /// Whether the bytes that follow are complaints. Only without a terminal.
    Errors(bool),
    /// What they said to say back.
    Echo(u64),
    /// They look from another device now, and here it is over.
    Taken {},
    /// The program is over.
    Over {
        /// What the program gave back, 0 to 255.
        code: Option<i32>,
        /// What there is to say about it, such as a signal.
        why: Option<String>,
    },
}
