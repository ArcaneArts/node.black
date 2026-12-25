//! Talking to mail servers. Everything they say is somebody else's text: it has
//! limits on size, depth and time, and nothing in it is believed without a look.

pub(crate) mod find;
pub(crate) mod imap;
pub(crate) mod smtp;
mod talk;
pub(crate) mod utf7;
mod words;

pub(crate) use talk::Limits;

use nbk_driver::Error;

/// Why talking to a server did not work.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Trouble {
    /// It said no to one thing, in its own words.
    Refused(String),
    /// It does not take the password.
    SignIn(String),
    /// It cannot be reached, hung up, or stopped answering.
    Gone(String),
    /// What it says makes no sense.
    Nonsense(String),
    /// Not the server's fault, such as an error of the core.
    Ours(Error),
}

pub(crate) type Heard<T> = Result<T, Trouble>;

impl Trouble {
    /// In words, for the person whose account it is.
    pub fn words(&self) -> String {
        match self {
            Self::Refused(why) => format!("The server said no: {}", tidy(why)),
            Self::SignIn(why) if why.is_empty() => "The password was not accepted.".into(),
            Self::SignIn(why) => format!("The password was not accepted: {}", tidy(why)),
            Self::Gone(what) => what.clone(),
            Self::Nonsense(what) => format!("The server said something odd: {}", tidy(what)),
            Self::Ours(e) => e.to_string(),
        }
    }
}

/// A server's words, short enough to show and with nothing invisible in them.
pub(crate) fn tidy(text: &str) -> String {
    let plain = text.chars().filter(|c| !c.is_control());
    let mut out: String = plain.take(200).collect();
    out.truncate(out.trim_end().len());
    out
}

impl From<Error> for Trouble {
    fn from(e: Error) -> Self {
        match e {
            Error::Unavailable { what } => Self::Gone(format!("{what} is not answering.")),
            other => Self::Ours(other),
        }
    }
}
