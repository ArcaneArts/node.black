//! Folders, and files that no other driver knows better.
//!
//! A file is only its bytes. What else it can be stands below it, and is worked
//! out when somebody looks:
//!
//! | Below a file | Is |
//! | --- | --- |
//! | `text.md` | Its text as Markdown, for an AI or for reading along |
//! | `about.json` | What it is, by its contents |
//! | `inside/…` | The files in an archive |

mod below;
mod reader;

use nbk_driver::*;
use nbk_formats::kind::Group;
use nbk_formats::{Apart, Error as Unread};
use reader::Reader;
use tokio::io::AsyncReadExt;

/// Adds the `folder` and `file` kinds.
#[derive(Debug, Clone, Default)]
pub struct Files {
    reader: Reader,
}

/// How much of a plain text search gets to see. Nobody looks for a word in the
/// middle of a long log by typing it there.
const SEEN: u64 = 1 << 20;
/// The largest file that is taken apart to get at its text.
const LARGEST: u64 = 64 << 20;

impl Files {
    /// Takes files apart in a process of their own. Without this it happens
    /// right here, which is only for phones and tests.
    pub fn apart(mut self, apart: Apart) -> Self {
        self.reader = Reader::Apart(apart);
        self
    }
}

#[async_trait]
impl Driver for Files {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "files".into(),
            version: "0.2.0".into(),
            contract: CONTRACT,
            kinds: vec![
                Kind {
                    holds_nodes: true,
                    ..Kind::file("folder", "Folder")
                },
                Kind::file("file", "File"),
            ],
        }
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let mut piece = Piece {
            title: cx.node.name.clone(),
            ..Piece::default()
        };
        let Some((start, all)) = open(cx, LARGEST).await? else {
            return Ok(vec![piece]);
        };
        let kind = self.reader.kind(&start, &cx.node.name).await?;
        let word = serde_json::to_value(kind.group).unwrap_or_default();
        piece.facts.insert("type".into(), word);
        let plain = matches!(
            kind.group,
            Group::Text | Group::Markdown | Group::Code | Group::Data | Group::Log | Group::Diff
        );
        let found = match all {
            _ if plain => {
                // The beginning is enough, however long the file is.
                let end = start.len().min(SEEN as usize);
                piece.text = nbk_formats::text::decode(&start[..end]).text;
                return Ok(vec![piece]);
            }
            true => self.reader.found(start, &cx.node.name).await,
            // Too large to take apart. It can still be found by its name.
            false => return Ok(vec![piece]),
        };
        match found {
            Ok(found) => {
                // The title inside is worth finding, and people know a file by
                // its name.
                let title = found.title.filter(|t| *t != piece.title);
                piece.text = title
                    .into_iter()
                    .chain([found.text])
                    .collect::<Vec<_>>()
                    .join("\n");
                piece.when = found.when;
                if !found.links.is_empty() {
                    piece.facts.insert("has".into(), json!(["link"]));
                    piece.facts.insert("links".into(), found.links.into());
                }
            }
            // Later it may work.
            Err(e @ Unread::NotWorking { .. }) => return Err(e.into()),
            // A damaged or locked file has nothing to say. That is no reason to
            // stop looking at the others.
            Err(_) => {}
        }
        Ok(vec![piece])
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        self.below(cx, at, after, limit).await
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        self.read_below(cx, at).await
    }
}

/// The contents, up to `most` bytes, and whether that is all of them. `None` if
/// there is nothing in it.
async fn open(cx: &Cx, most: u64) -> Result<Option<(Vec<u8>, bool)>> {
    let Some(body) = cx.open_contents().await? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    let read = body.from.take(most + 1).read_to_end(&mut bytes).await;
    read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
    let all = bytes.len() as u64 <= most;
    bytes.truncate(most as usize);
    Ok((!bytes.is_empty()).then_some((bytes, all)))
}
