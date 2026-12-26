//! What is said in the stream of a screen.
//!
//! A picture is told as what is different from the one before, in [`Part`]s: some of
//! it moved, and some is new. What is new comes as bytes after the note, one part
//! after the other. Nothing is told before the last one but one was drawn, so
//! somebody with a slow line sees fewer pictures and never old ones.

use serde::{Deserialize, Serialize};

/// How many pictures may be on their way to somebody who has not drawn them yet.
pub const AHEAD: u64 = 2;
/// The longest text that goes from one clipboard to the other, in bytes. A note has
/// to hold it, whatever is in it.
pub const LONGEST_COPY: usize = 8 << 10;
/// The most parts that one picture has.
pub const PARTS: usize = 400;

/// What somebody wants, in [`Open::ask`](crate::words::Open::ask).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ask {
    /// Which screen to begin with, by its number.
    pub monitor: usize,
    /// Only one picture at a time, when it is asked for with [`Tell::Again`], and in
    /// one piece.
    pub still: bool,
}

/// How many dots of a screen are one of a [`Said::Still`], in each direction. A large
/// screen is made smaller for it. Both sides know this, so places fit.
pub fn shrinks(width: u32) -> u32 {
    width.div_ceil(2000).max(1)
}

/// One screen of a computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    /// What it is called.
    pub name: String,
    /// How wide, in dots.
    pub width: u32,
    /// How high.
    pub height: u32,
}

/// A button of a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    /// The usual one.
    Left,
    /// The wheel.
    Middle,
    /// The one for a menu.
    Right,
}

/// What is told to a computer. Places are dots of the screen that is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tell {
    /// Show another screen.
    Monitor(usize),
    /// The picture with this number is drawn, and all before it.
    Seen(u64),
    /// The mouse is here.
    Move {
        /// From the left.
        x: i32,
        /// From the top.
        y: i32,
    },
    /// A button goes down or up.
    Button {
        /// Which.
        button: Button,
        /// Whether it goes down.
        down: bool,
    },
    /// The wheel turns so many steps, down and to the right.
    Wheel {
        /// To the right.
        x: i32,
        /// Down.
        y: i32,
    },
    /// A key goes down or up. The name is what a browser calls it: `a`, `A`, `Enter`,
    /// `ArrowUp`, `Shift`.
    Key {
        /// The name.
        key: String,
        /// Whether it goes down.
        down: bool,
    },
    /// Something is typed that is no single key, such as a word on a phone.
    Text(String),
    /// This is in their clipboard now, and goes into that of the computer.
    Copied(String),
    /// Every key and button goes up, such as when they look at another window.
    Release {},
    /// Send all of the picture once more.
    Again {},
}

/// How a part of a picture is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// The same as what was at this place in the picture before.
    From {
        /// From the left.
        x: u32,
        /// From the top.
        y: u32,
    },
    /// One color, as `0xRRGGBB`.
    Fill(u32),
    /// So many bytes of a PNG.
    Png(u32),
    /// So many bytes of a JPEG. It is sent again, sharp, once it stops changing.
    Jpeg(u32),
}

/// A part of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// From the left.
    pub x: u32,
    /// From the top.
    pub y: u32,
    /// How wide.
    pub w: u32,
    /// How high.
    pub h: u32,
    /// How it is new.
    pub how: How,
}

/// What a pointer looks like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    /// How wide.
    pub w: u32,
    /// How high.
    pub h: u32,
    /// Where in it the tip is.
    pub x: u32,
    /// The same from the top.
    pub y: u32,
    /// A PNG, in Base64.
    pub png: String,
}

/// What a computer tells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// The first thing, and again whenever a screen is plugged in or taken away.
    Open {
        /// Every screen.
        monitors: Vec<Monitor>,
        /// Which one is shown.
        monitor: usize,
        /// Whether they may use the mouse and the keyboard.
        control: bool,
        /// Whether what is copied goes both ways.
        clipboard: bool,
        /// `linux`, `macos` or `windows`, because their keys are not the same.
        system: String,
        /// What is missing over there, such as something that macOS does not allow yet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lacks: Option<String>,
    },
    /// The next picture.
    Picture {
        /// Its number.
        number: u64,
        /// How wide all of it is.
        width: u32,
        /// How high.
        height: u32,
        /// What is different.
        parts: Vec<Part>,
    },
    /// All of the screen in one picture, as so many bytes of a PNG.
    Still(u32),
    /// The pointer is here.
    Pointer {
        /// From the left.
        x: i32,
        /// From the top.
        y: i32,
    },
    /// The pointer looks like this. `None` if there is none to be seen.
    Shape(Option<Shape>),
    /// Somebody copied this on the computer.
    Copied(String),
}
