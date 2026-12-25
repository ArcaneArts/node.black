use super::{Error, Result};
use gix_object::bstr::{BStr, BString, ByteSlice};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// The path of a file or folder inside a repository, with `/` between the
/// names. The top folder is empty.
///
/// Git allows any bytes in a name, and old repositories have names that are not
/// Unicode. As text such a name is written the way Git writes it, in quotes:
/// `menu/"caf\351.txt"`. Reading that text back gives the same bytes, so no file
/// is out of reach.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct RepoPath(BString);

impl RepoPath {
    /// The top folder.
    pub fn top() -> Self {
        Self::default()
    }

    /// Whether this is the top folder.
    pub fn is_top(&self) -> bool {
        self.0.is_empty()
    }

    /// The path as Git stores it.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The last name in it.
    pub fn name(&self) -> String {
        Self(self.names().last().unwrap_or_default().into()).to_string()
    }

    /// Something inside this folder.
    pub fn join(&self, name: &str) -> Result<Self> {
        Ok(self.with(name.parse::<Self>()?.as_bytes()))
    }

    pub(super) fn from_git(bytes: &[u8]) -> Self {
        Self(bytes.into())
    }

    pub(super) fn with(&self, name: &[u8]) -> Self {
        let mut path = self.0.clone();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(name);
        Self(path)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &BStr> {
        self.0
            .split_str(b"/")
            .filter(|n| !n.is_empty())
            .map(BStr::new)
    }

    /// The path as an argument for a program.
    #[cfg(unix)]
    pub(super) fn as_arg(&self) -> std::ffi::OsString {
        std::os::unix::ffi::OsStringExt::from_vec(self.0.to_vec())
    }

    /// The path as an argument for a program.
    #[cfg(not(unix))]
    pub(super) fn as_arg(&self) -> std::ffi::OsString {
        self.0.to_str_lossy().into_owned().into()
    }

    /// Reads a path that Git wrote where it quotes the unusual ones.
    pub(super) fn from_quoted(text: &[u8]) -> Self {
        let inside = text.strip_prefix(b"\"").and_then(|t| t.strip_suffix(b"\""));
        Self(inside.and_then(unquote).unwrap_or_else(|| text.into()))
    }
}

fn unquote(text: &[u8]) -> Option<BString> {
    let (mut out, mut bytes) = (BString::default(), text.iter().copied());
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'\\' => match bytes.next()? {
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 11,
                b'f' => 12,
                b'r' => b'\r',
                plain @ (b'"' | b'\\') => plain,
                first @ b'0'..=b'3' => {
                    let mut value = first - b'0';
                    for _ in 0..2 {
                        let digit = bytes.next().filter(|d| matches!(d, b'0'..=b'7'))?;
                        value = (value << 3) | (digit - b'0');
                    }
                    value
                }
                _ => return None,
            },
            b'"' => return None,
            plain => plain,
        });
    }
    Some(out)
}

impl fmt::Display for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (nth, name) in self.names().enumerate() {
            if nth > 0 {
                f.write_str("/")?;
            }
            match name.to_str() {
                // A name that starts with a quote is quoted too, or reading it
                // back could give something else.
                Ok(text) if !text.starts_with('"') => f.write_str(text)?,
                _ => {
                    f.write_str("\"")?;
                    for &byte in name.iter() {
                        match byte {
                            b'"' | b'\\' => write!(f, "\\{}", char::from(byte))?,
                            b' '..=b'~' => write!(f, "{}", char::from(byte))?,
                            _ => write!(f, "\\{byte:03o}")?,
                        }
                    }
                    f.write_str("\"")?;
                }
            }
        }
        Ok(())
    }
}

impl fmt::Debug for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for RepoPath {
    type Err = Error;
    /// Slashes at the start and the end do not matter.
    fn from_str(text: &str) -> Result<Self> {
        let mut path = Self::top();
        let inside = text.trim_matches('/');
        for name in inside.split('/').filter(|_| !inside.is_empty()) {
            let name = Self::from_quoted(name.as_bytes());
            let odd = |name: &[u8]| matches!(name, b"" | b"." | b"..") || name.contains(&0);
            if odd(name.as_bytes()) || name.as_bytes().contains(&b'/') {
                return Err(Error::bad(text, "is not a path in a repository"));
            }
            path = path.with(name.as_bytes());
        }
        Ok(path)
    }
}

impl TryFrom<String> for RepoPath {
    type Error = Error;
    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl From<RepoPath> for String {
    fn from(path: RepoPath) -> Self {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_survives_being_text() {
        let names: [&[u8]; 9] = [
            b"plain.txt",
            b"a folder/with spaces.txt",
            "ünïcode/日本語.md".as_bytes(),
            b"caf\xe9.txt",
            b"\"quoted\"",
            b"\"",
            b"tab\there\nand a line",
            b"back\\slash\xff\x01",
            b"menu/caf\xe9/\"x\"/plain",
        ];
        for name in names {
            let path = RepoPath::from_git(name);
            let back: RepoPath = path.to_string().parse().unwrap();
            assert_eq!(back.as_bytes(), name, "{path}");
        }
        assert_eq!(
            RepoPath::from_git(b"caf\xe9.txt").to_string(),
            "\"caf\\351.txt\""
        );
    }

    #[test]
    fn paths_that_lead_outside_are_refused() {
        for path in [
            "..",
            "a/../b",
            "a//b",
            "./a",
            "a\0b",
            "\"..\"",
            "a/\"\\057\"",
        ] {
            assert!(path.parse::<RepoPath>().is_err(), "{path:?}");
        }
        assert_eq!("/a/b/".parse::<RepoPath>().unwrap().to_string(), "a/b");
        assert!("/".parse::<RepoPath>().unwrap().is_top());
    }
}
