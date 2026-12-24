//! How things are pointed at. A ref is for machines and survives renaming and
//! moving. A path is for people and does not.

use crate::{Error, Result};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{Deserialize, Deserializer, Error as _};
use serde::ser::{Serialize, Serializer};
use std::borrow::Cow;
use std::fmt::{self, Display, Formatter, Write as _};
use std::str::FromStr;

/// What every ref starts with.
const SCHEME: &str = "node:";

/// The permanent ID of a node: up to 64 lowercase letters, digits, dashes and
/// underscores.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(String);

/// A user is a node, so this is the ID of the node that is their account and
/// their folder.
pub type UserId = NodeId;

impl NodeId {
    /// The ID as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn in_id(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9' | '-' | '_')
}

impl FromStr for NodeId {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > 64 || !text.chars().all(in_id) {
            return Err(Error::bad_input("ref", format!("{text:?} is not an ID")));
        }
        Ok(Self(text.to_owned()))
    }
}

impl Display for NodeId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A stable pointer to a node, or to something in it. Everything that is saved
/// and points somewhere uses one.
///
/// Written as `node:k29x`, `node:k29x/src/main.rs` or `node:k29x#event/ev1`.
/// Characters that could end a link or a word are written the way web addresses
/// do it, as `%20`, so a ref can be found in the middle of a text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ref {
    /// The node.
    pub node: NodeId,
    /// What in it, or `None` for the node itself.
    pub part: Option<Part>,
}

/// Something in a node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// Something its driver lists and does not store, by its path in the node.
    /// Has no `/` at either end.
    Path(String),
    /// A record.
    Record {
        /// The type of record.
        kind: String,
        /// Its ID.
        id: String,
    },
}

impl From<NodeId> for Ref {
    fn from(node: NodeId) -> Self {
        Self { node, part: None }
    }
}

impl Ref {
    /// Something a driver lists below a node.
    pub fn path(node: NodeId, path: impl Into<String>) -> Self {
        let part = Some(Part::Path(path.into()));
        Self { node, part }
    }

    /// A record in a node.
    pub fn record(node: NodeId, kind: impl Into<String>, id: impl Into<String>) -> Self {
        let (kind, id) = (kind.into(), id.into());
        let part = Some(Part::Record { kind, id });
        Self { node, part }
    }

    /// Every ref in a text, in order. This is how text that mentions a node is
    /// found again from that node.
    pub fn all_in(text: &str) -> Vec<Self> {
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(at) = text[from..].find(SCHEME).map(|at| from + at) {
            from = at + SCHEME.len();
            // `mynode:x` is something else.
            let before = text[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric()) {
                continue;
            }
            let rest = &text[from..];
            let end = rest.find(|c| !in_ref(c)).unwrap_or(rest.len());
            // The dot at the end of a sentence is not a part of it.
            let found = rest[..end].trim_end_matches(['.', ',', ':', '/', '#', '_', '-']);
            if let Ok(found) = format!("{SCHEME}{found}").parse() {
                out.push(found);
                from += end;
            }
        }
        out
    }
}

/// Characters that are written as they are.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~' | '/' | '@' | '+' | '=' | ',')
}

fn in_ref(c: char) -> bool {
    plain(c) || matches!(c, '%' | '#' | ':')
}

fn escape(text: &str, f: &mut Formatter<'_>) -> fmt::Result {
    let mut bytes = [0; 4];
    for c in text.chars() {
        if plain(c) {
            f.write_char(c)?;
        } else {
            for byte in c.encode_utf8(&mut bytes).bytes() {
                write!(f, "%{byte:02X}")?;
            }
        }
    }
    Ok(())
}

fn unescape(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'%' => {
                let mut digit = || char::from(bytes.next()?).to_digit(16);
                u8::try_from(digit()? * 16 + digit()?).ok()?
            }
            byte => byte,
        });
    }
    String::from_utf8(out).ok()
}

/// Whether a path stays inside the thing it is a path in.
fn stays_inside(path: &str) -> bool {
    let fine = |part: &str| !matches!(part, "" | "." | "..") && !part.contains('\0');
    path.split('/').all(fine)
}

impl Display for Ref {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}", self.node)?;
        match &self.part {
            None => Ok(()),
            Some(Part::Path(path)) => {
                f.write_char('/')?;
                escape(path, f)
            }
            Some(Part::Record { kind, id }) => {
                write!(f, "#{kind}/")?;
                escape(id, f)
            }
        }
    }
}

impl FromStr for Ref {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        let wrong = || {
            let why = format!("{text:?} is not a ref. One looks like node:k29x");
            Error::bad_input("ref", why)
        };
        let rest = text.strip_prefix(SCHEME).ok_or_else(wrong)?;
        let end = rest.find(['/', '#']).unwrap_or(rest.len());
        let (node, part) = rest.split_at(end);
        let node = node.parse().map_err(|_| wrong())?;
        let part = if let Some(path) = part.strip_prefix('/') {
            let path = unescape(path).filter(|path| stays_inside(path));
            Some(Part::Path(path.ok_or_else(wrong)?))
        } else if let Some(record) = part.strip_prefix('#') {
            let (kind, id) = record.split_once('/').ok_or_else(wrong)?;
            let named = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            if kind.is_empty() || !kind.chars().all(named) {
                return Err(wrong());
            }
            let id = unescape(id).filter(|id| !id.is_empty()).ok_or_else(wrong)?;
            let kind = kind.to_owned();
            Some(Part::Record { kind, id })
        } else {
            None
        };
        Ok(Self { node, part })
    }
}

/// A place in the tree, for people: `/projects/api/README.md`. It may go on into
/// something a driver lists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TreePath(Vec<String>);

impl TreePath {
    /// The names on the way down. None for the top of the tree.
    pub fn names(&self) -> &[String] {
        &self.0
    }
}

impl Display for TreePath {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "/{}", self.0.join("/"))
    }
}

impl FromStr for TreePath {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        let wrong = |why: &str| Err(Error::bad_input("ref", format!("{text:?} {why}")));
        let Some(rest) = text.strip_prefix('/') else {
            return wrong("is not a path. One starts with a slash");
        };
        if rest.is_empty() {
            return Ok(Self::default());
        }
        // People leave a slash at the end, and so do shells.
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        if !stays_inside(rest) {
            return wrong("is not a path. It cannot have empty parts or go up");
        }
        Ok(Self(rest.split('/').map(str::to_owned).collect()))
    }
}

/// What an operation is about, as a ref or as a path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// `node:k29x`
    Ref(Ref),
    /// `/projects/api`
    Path(TreePath),
}

impl From<Ref> for Target {
    fn from(it: Ref) -> Self {
        Self::Ref(it)
    }
}

impl From<NodeId> for Target {
    fn from(it: NodeId) -> Self {
        Self::Ref(it.into())
    }
}

impl From<TreePath> for Target {
    fn from(it: TreePath) -> Self {
        Self::Path(it)
    }
}

impl Display for Target {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ref(it) => it.fmt(f),
            Self::Path(it) => it.fmt(f),
        }
    }
}

impl FromStr for Target {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        if text.starts_with('/') {
            text.parse().map(Self::Path)
        } else if text.starts_with(SCHEME) {
            text.parse().map(Self::Ref)
        } else {
            let why = format!(
                "{text:?} is neither a path nor a ref. A path starts with a slash, as in /projects, and a ref with {SCHEME}"
            );
            Err(Error::bad_input("ref", why))
        }
    }
}

/// Sent as text, and described as text.
macro_rules! as_text {
    ($($type:ident: $about:literal, $example:literal;)*) => {$(
        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, to: S) -> std::result::Result<S::Ok, S::Error> {
                to.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D: Deserializer<'de>>(from: D) -> std::result::Result<Self, D::Error> {
                let text = String::deserialize(from)?;
                text.parse().map_err(|e| D::Error::custom(match e {
                    Error::BadInput { why, .. } => why,
                    e => e.to_string(),
                }))
            }
        }
        impl JsonSchema for $type {
            fn schema_name() -> Cow<'static, str> {
                stringify!($type).into()
            }
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "type": "string",
                    "description": $about,
                    "examples": [$example],
                })
            }
        }
    )*};
}

as_text! {
    NodeId: "The permanent ID of a node or a user.", "k29x";
    Ref: "A stable pointer to a node, or to something in it. Survives renaming and moving.", "node:k29x";
    TreePath: "A place in the tree.", "/projects/api";
    Target: "A ref, such as node:k29x, or a path, such as /projects/api.", "/projects/api";
}
