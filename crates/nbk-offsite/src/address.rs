//! The address of a place, in one line that somebody can write down beside the key.
//!
//! ```text
//! s3://s3.eu-central-1.amazonaws.com/harbor/backup    a bucket, and a folder in it
//! s3+http://192.168.1.10:9000/harbor                  without encryption, at home
//! sftp://sam@nas.home:2222/srv/backup                 from the top of that server
//! sftp://sam@nas.home/~/backup                        in the folder of sam
//! ```

use nbk_safe::{Error, Result, Way};
use std::collections::BTreeMap;

/// What is never shown, by the names that the clients have for it: the password or the
/// secret key, a private key, and the password of that.
pub const SECRETS: [&str; 3] = ["password", "key", "phrase"];

/// What somebody typed in place of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address(BTreeMap<String, String>);

fn wrong(why: &str) -> Error {
    Error::Input {
        field: "server".into(),
        why: why.into(),
    }
}

impl Address {
    /// Whether this is an address and not a folder. `C:\backup` is a folder.
    pub fn is_one(text: &str) -> bool {
        text.contains("://")
    }

    /// Reads an address. It never has a password in it, because it would end up in the
    /// history of a shell and in every list of processes.
    pub fn read(text: &str) -> Result<Self> {
        let (scheme, rest) = text.split_once("://").ok_or_else(|| wrong("is none"))?;
        let (server, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, server) = match server.rsplit_once('@') {
            Some((user, server)) => (Some(user), server),
            None => (None, server),
        };
        if user.is_some_and(|user| user.contains(':')) {
            let why = "has a password in it. Leave it out, and you are asked for it";
            return Err(wrong(why));
        }
        let (way, server, folder) = match scheme {
            "s3" => ("s3", format!("https://{server}"), path.to_owned()),
            "s3+http" => ("s3", format!("http://{server}"), path.to_owned()),
            "sftp" => {
                let folder = match path.strip_prefix('~') {
                    Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                        rest.trim_start_matches('/').to_owned()
                    }
                    _ => format!("/{path}"),
                };
                ("sftp", server.to_owned(), folder)
            }
            _ => {
                let why = "starts with something else than s3://, s3+http:// or sftp://";
                return Err(wrong(why));
            }
        };
        let mut all = BTreeMap::from([
            ("way".to_owned(), way.to_owned()),
            ("server".into(), server),
            ("folder".into(), folder),
        ]);
        all.extend(user.map(|user| ("user".to_owned(), user.to_owned())));
        Ok(Self(all))
    }

    /// Adds something that is not in the address, such as the access key.
    #[must_use]
    pub fn and(mut self, name: &str, value: Option<String>) -> Self {
        self.0
            .extend(value.map(|value| (name.to_owned(), value)));
        self
    }

    /// What is known by that name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// How to get there, still without anything secret.
    pub fn way(self) -> Way {
        Way {
            settings: self.0,
            ..Way::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_wrote() {
        let is = |text: &str| {
            let way = Address::read(text).unwrap().way();
            crate::place::flat(&way).unwrap().is()
        };
        for text in [
            "s3://s3.eu-central-1.amazonaws.com/harbor/backup",
            "s3+http://192.168.1.10:9000/harbor",
            "s3://[fd12::1]:9000/harbor",
            "sftp://sam@nas.home:2222/srv/backup",
            "sftp://sam@nas.home/~/backup",
            "sftp://sam@nas.home/~",
        ] {
            assert_eq!(is(text), text);
        }
        // Whoever signs in makes no difference for a bucket.
        assert_eq!(is("s3://KEY@s3.example.org/a/"), "s3://s3.example.org/a");
    }

    #[test]
    fn says_what_is_wrong() {
        for text in [
            "ftp://nas/x",
            "s3://KEY:secret@s3.example.org/a",
            "http://nas",
        ] {
            let e = Address::read(text).unwrap_err();
            assert!(!e.to_string().contains("secret@"), "{e}");
        }
        assert!(!Address::is_one("/Volumes/copies") && !Address::is_one("C:\\copies"));
    }
}
