//! A log, or any other text, as the screen for logs asks for it. The bytes
//! themselves are read like those of every file, a part at a time.
//!
//! | Below a file | Is |
//! | --- | --- |
//! | `log.json` | How long the text is. What is packed is gone through first, a step each time somebody asks, and this says how far it is. |
//! | `log/find/0/90000/tide` | Where `tide` stands in lines that start in these bytes, in any letter case, and up to where it was looked |
//! | `log/find-exact/…` | The same, only with these very letters |
//! | `log/lines/…`, `log/lines-exact/…` | The same with the text of the lines, and fewer at a time |
//!
//! The words are written as in an address, so `/` is `%2F` and `%` is `%25`.

use crate::Files;
use crate::packs::{Gz, name_in};
use nbk_driver::*;
use nbk_formats::lines::{Finder, Found, Search};
use percent_encoding::percent_decode_str;
use tokio::io::AsyncReadExt;

/// How many lines are found at a time.
const HITS: usize = 5000;
const LINES: usize = 200;
/// How much of each is given.
const TEXT: usize = 2000;
/// How much is looked through for one answer.
const LOOKS: u64 = 256 << 20;
/// The same for what has to be unpacked first.
const UNPACKS: u64 = 64 << 20;

/// What somebody wants to know about a log.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ask {
    About,
    Find(Search),
}

/// The path of the file, and what is asked about it.
fn asked(at: &str) -> Option<(&str, Ask)> {
    if let Some(file) = at.strip_suffix("log.json") {
        let file = match file {
            "" => "",
            file => file.strip_suffix('/')?,
        };
        return Some((file, Ask::About));
    }
    // The first that fits, since the words may look like a path as well.
    let starts = [0]
        .into_iter()
        .chain(at.match_indices('/').map(|(n, _)| n + 1));
    starts.into_iter().find_map(|start| {
        let rest = at[start..].strip_prefix("log/")?;
        let mut parts = rest.splitn(4, '/');
        let (how, from, to) = (parts.next()?, parts.next()?, parts.next()?);
        let (words, from, to) = (parts.next()?, from.parse().ok()?, to.parse().ok()?);
        let (text, exact) = match how {
            "find" => (0, false),
            "find-exact" => (0, true),
            "lines" => (TEXT, false),
            "lines-exact" => (TEXT, true),
            _ => return None,
        };
        let search = Search {
            words: percent_decode_str(words).decode_utf8_lossy().into_owned(),
            exact,
            from,
            to,
            most: if text > 0 { LINES } else { HITS },
            text,
        };
        Some((at[..start].trim_end_matches('/'), Ask::Find(search)))
    })
}

impl Files {
    /// What is asked about a log, or a part of a file that is packed. `None` for
    /// everything else.
    pub(crate) async fn long(&self, cx: &Cx, at: &str, from: u64) -> Result<Option<Body>> {
        if cx.node.kind != "file" {
            return Ok(None);
        }
        if let Some((file, ask)) = asked(at) {
            let answer = match file {
                "" => self.ask_log(cx, ask).await?,
                file => self.ask_within(cx, file, ask).await?,
            };
            let mut body = Body::of(answer.to_string());
            body.skip(from).await?;
            return Ok(Some(body));
        }
        let packed = at.strip_prefix("inside/");
        if packed.is_some_and(|name| name == name_in(&cx.node.name))
            && let Some(gz) = self.gz(cx).await?
        {
            return Ok(Some(self.unpack_from(cx, &gz, from)));
        }
        Ok(None)
    }

    /// The file in a `.gz`, for a list.
    pub(crate) async fn only_one(&self, cx: &Cx) -> Result<Option<Thing>> {
        let Some(gz) = self.gz(cx).await? else {
            return Ok(None);
        };
        let known = gz.reached();
        Ok(Some(Thing {
            path: format!("inside/{}", name_in(&cx.node.name)),
            what: What::File,
            bytes: known.done.then_some(known.bytes),
            changed: None,
            facts: Fields::new(),
        }))
    }

    async fn ask_log(&self, cx: &Cx, ask: Ask) -> Result<Value> {
        let gz = self.gz(cx).await?;
        match (ask, gz) {
            (Ask::About, Some(gz)) => self.about_packed(cx, &gz).await,
            (Ask::About, None) => {
                let blob = cx.contents_from(0).await?.map(|(blob, _)| blob.bytes);
                Ok(about(blob.unwrap_or(0)))
            }
            (Ask::Find(search), Some(gz)) => {
                let to = search.to.min(search.from.saturating_add(UNPACKS));
                let search = Search { to, ..search };
                Ok(json!(self.find_unpacked(cx, &gz, search).await?))
            }
            (Ask::Find(search), None) => Ok(json!(self.find_stored(cx, search).await?)),
        }
    }

    async fn about_packed(&self, cx: &Cx, gz: &Gz) -> Result<Value> {
        let known = self.go_on(cx, gz).await?;
        Ok(json!({
            "bytes": known.bytes, "done": known.done,
            "packed": { "read": known.read, "of": known.of }, "wrong": known.wrong,
        }))
    }

    /// Looks through the contents as they come from the disk.
    async fn find_stored(&self, cx: &Cx, search: Search) -> Result<Found> {
        let to = search.to.min(search.from.saturating_add(LOOKS));
        let search = Search { to, ..search };
        let mut finder = Finder::new(&search)?;
        let _turn = self.packs.turns.acquire().await;
        // With the byte before, which says whether a line starts here.
        let mut at = search.from.saturating_sub(1);
        let Some((_, mut body)) = cx.contents_from(at).await? else {
            return Ok(finder.finish(true));
        };
        let mut piece = vec![0; 256 << 10];
        loop {
            let read = body.from.read(&mut piece).await;
            let read = read.map_err(|e| Error::broken(format!("reading a file: {e}")))?;
            if read == 0 {
                return Ok(finder.finish(true));
            }
            if !finder.feed(at, &piece[..read]) {
                return Ok(finder.finish(false));
            }
            at += read as u64;
        }
    }

    /// The same for a log in an archive or a letter, which is unpacked whole.
    async fn ask_within(&self, cx: &Cx, file: &str, ask: Ask) -> Result<Value> {
        let text = self.within(cx, file).await?;
        let Ask::Find(search) = ask else {
            return Ok(about(text.len() as u64));
        };
        let mut finder = Finder::new(&search)?;
        let start = usize::try_from(search.from.saturating_sub(1)).unwrap_or(usize::MAX);
        let rest = text.get(start..).unwrap_or_default();
        let goes_on = finder.feed(start as u64, rest);
        Ok(json!(finder.finish(goes_on)))
    }
}

fn about(bytes: u64) -> Value {
    json!({ "bytes": bytes, "done": true, "packed": null, "wrong": null })
}

#[cfg(test)]
mod tests {
    use super::{Ask, asked};

    #[test]
    fn what_is_asked_stands_behind_the_file() {
        let find = |at: &str| match asked(at) {
            Some((file, Ask::Find(s))) => Some((file.to_owned(), s.from, s.to, s.words, s.exact)),
            _ => None,
        };
        let got = |file: &str, words: &str, exact| Some((file.into(), 3, 9, words.into(), exact));
        assert_eq!(find("log/find/3/9/a tide"), got("", "a tide", false));
        let twice = "inside/log/a.log/log/find-exact/3/9/GET %2Flog%2Ffind%2F1, 100%";
        let words = "GET /log/find/1, 100%";
        assert_eq!(find(twice), got("inside/log/a.log", words, true));
        assert_eq!(asked("log.json"), Some(("", Ask::About)));
        assert_eq!(asked("inside/a/log.json"), Some(("inside/a", Ask::About)));
        for other in [
            "log",
            "log/find",
            "log/find/a/9/x",
            "log/seek/3/9/x",
            "inside/blog.json",
        ] {
            assert_eq!(asked(other), None, "{other}");
        }
    }
}
