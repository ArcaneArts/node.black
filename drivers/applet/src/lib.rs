//! Small apps. Each is one file with the ending `.applet`, written by an AI or a
//! person from our own components. The file is all there is, so history, undo,
//! sharing and comments are those of any file.
//!
//! An app never runs in here as part of the server. In a browser it runs in a
//! locked frame, see `web/`. When an AI tries one, [`look`] runs it in the
//! process that reads files from strangers, which can open nothing and reach
//! nothing, and says what it looks like in words.

mod look;

use nbk_driver::*;
use nbk_formats::Apart;

/// How to write an app. An AI reads this before its first one.
pub const GUIDE: &str = include_str!("guide.md");

/// Adds the `applet` kind.
#[derive(Debug, Clone, Default)]
pub struct Applets {
    /// Where apps are tried. Without it they cannot be, such as on a phone.
    apart: Option<Apart>,
}

impl Applets {
    /// Tries apps in a process of their own.
    pub fn apart(mut self, apart: Apart) -> Self {
        self.apart = Some(apart);
        self
    }
}

/// How much of an app search gets to see.
const SEEN: usize = 256 << 10;

#[async_trait]
impl Driver for Applets {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "applet".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                extensions: vec!["applet".into()],
                actions: vec![
                    ActionDef::new("guide", "How to write an app. Read this before you write one")
                        .needs(Level::Read)
                        .now(),
                    ActionDef::new("try", "See if it runs, and what it shows, in words")
                        .needs(Level::Read)
                        .now()
                        .looks_around()
                        .input(vec![FieldDef::new(
                            "steps",
                            "What to do in it first, such as [{\"press\": \"Add\"}, {\"fill\": {\"Name\": \"Plover\"}}]. Nothing is really changed",
                            Holds::Any,
                        )]),
                ],
                ..Kind::file("applet", "App")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match call.action.as_str() {
            "guide" => Ok(Outcome::default().reply(json!({ "guide": GUIDE }))),
            "try" => {
                let missing = || Error::unsupported("trying an app here");
                let apart = self.apart.as_ref().ok_or_else(missing)?;
                let steps = call.input.get("steps").cloned().unwrap_or_default();
                look::look(cx, apart, steps).await
            }
            other => Err(Error::not_found(format!("action {other}"))),
        }
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let text = cx.contents().await?.unwrap_or_default();
        let text = String::from_utf8_lossy(&text[..text.len().min(SEEN)]).into_owned();
        let title = cx.node.name.strip_suffix(".applet");
        Ok(vec![Piece {
            title: title.unwrap_or(&cx.node.name).to_owned(),
            text,
            ..Piece::default()
        }])
    }
}
