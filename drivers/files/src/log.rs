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
use nbk_driver::*;
use nbk_formats::lines::Search;
use percent_encoding::percent_decode_str;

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
    /// What is asked about a log, wherever it is. `None` for every other path.
    pub(crate) async fn about_log(&self, cx: &Cx, at: &str) -> Result<Option<Value>> {
        let Some((file, ask)) = asked(at) else {
            return Ok(None);
        };
        let way = self.way(cx, file).await?;
        if !way.rest.is_empty() {
            return Err(Error::not_found(at));
        }
        // A `.log.gz` is a log.
        let spot = self.one_in(cx, &way.spot).await?.unwrap_or(way.spot);
        let answer = match ask {
            Ask::About => {
                let (known, packed) = self.known(cx, &spot).await?;
                let packed = packed.then(|| json!({ "read": known.read, "of": known.of }));
                json!({
                    "bytes": known.bytes, "done": known.done,
                    "packed": packed, "wrong": known.wrong,
                })
            }
            Ask::Find(search) => {
                let looks = if spot.is_packed() { UNPACKS } else { LOOKS };
                let to = search.to.min(search.from.saturating_add(looks));
                json!(self.find(cx, &spot, Search { to, ..search }).await?)
            }
        };
        Ok(Some(answer))
    }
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
