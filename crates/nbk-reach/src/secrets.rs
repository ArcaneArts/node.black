//! How secrets get in on the way out, without this crate knowing any.

use std::io;

/// Where bytes are going.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place<'a> {
    /// The server, as it was asked for.
    pub host: &'a str,
    /// Nobody on the way can read along: it is encrypted, or it stays in a
    /// private network where somebody allowed that.
    pub safe: bool,
}

/// How a secret has to be written where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// As it is.
    Plain,
    /// In the middle of a web address, where some letters mean something.
    Address,
}

/// Knows the secrets that belong to whoever is talking, and which server each
/// one is for. The texts a driver writes only have stand-ins in them.
pub trait Secrets: Send + Sync {
    /// Puts secrets in the place of their stand-ins. `None` if there are none in
    /// it. An error, without the secret in it, if one must not go there.
    fn fill(&self, bytes: &[u8], to: Place<'_>, how: How) -> io::Result<Option<Vec<u8>>>;

    /// If a text starts with a stand-in, and the secret is a web address itself,
    /// gives the whole address. Such a secret says by itself where it belongs.
    fn address(&self, text: &str) -> Option<String>;

    /// Hides secrets that a server repeats. Not with their stand-ins, because
    /// people may read what comes of it. `None` if there are none in it.
    fn hide(&self, bytes: &[u8]) -> Option<Vec<u8>>;
}

/// For whoever has no secrets.
pub struct Nothing;

impl Secrets for Nothing {
    fn fill(&self, _: &[u8], _: Place<'_>, _: How) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn address(&self, _: &str) -> Option<String> {
        None
    }
    fn hide(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}
