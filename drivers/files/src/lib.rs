//! Folders, and files that no other driver knows better.

use nbk_driver::*;
use tokio::io::AsyncReadExt;

/// Adds the `folder` and `file` kinds.
pub struct Files;

/// How much of a file search gets to see. Nobody looks for a word in the middle
/// of a long log by typing it there.
const SEEN: u64 = 1 << 20;

#[async_trait]
impl Driver for Files {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "files".into(),
            version: "0.1.0".into(),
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
        let mut start = Vec::new();
        if let Some(body) = cx.open_contents().await? {
            let read = body.from.take(SEEN).read_to_end(&mut start).await;
            read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
        }
        Ok(vec![Piece {
            title: cx.node.name.clone(),
            text: text(start),
            ..Piece::default()
        }])
    }
}

/// The text in the start of a file, or nothing if it is something else. A letter
/// that is cut in half at the end is left out.
fn text(start: Vec<u8>) -> String {
    if start.contains(&0) {
        return String::new();
    }
    match String::from_utf8(start) {
        Ok(text) => text,
        Err(e) if e.utf8_error().error_len().is_none() => {
            let good = e.utf8_error().valid_up_to();
            let mut start = e.into_bytes();
            start.truncate(good);
            String::from_utf8(start).unwrap_or_default()
        }
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::text;

    #[test]
    fn only_text_is_text() {
        assert_eq!(text(b"# Plan".to_vec()), "# Plan");
        assert_eq!(
            text("na\u{ef}ve \u{1f600}".as_bytes()[..9].to_vec()),
            "na\u{ef}ve "
        );
        assert_eq!(text(vec![0x89, b'P', b'N', b'G', 0, 1]), "");
        assert_eq!(text(vec![b'a', 0xff, b'b']), "");
    }
}
