//! Reading something in another format, such as the one that is best for an AI.
//!
//! The driver lists other formats of a file as things below it. `md` is `text.md`.
//! So no door and no driver needs code for this, and whoever can list the formats
//! can also open them by their path.

use crate::Inner;
use crate::contents::Slowly;
use crate::drivers::{Known, Work};
use crate::find::Found;
use crate::people::Me;
use nbk_core::*;
use nbk_driver::Body;
use std::io::{Cursor, Read};
use tokio::runtime::Handle;

/// The most of an export that is put in a block of code.
const LONGEST: u64 = 4 * 1024 * 1024;

/// The ending of a format that somebody asks for. Doors know the types that go with
/// endings, and nothing here does.
pub(crate) fn ending(asked: &str) -> Result<String> {
    let ending = asked.trim().trim_start_matches('.').to_ascii_lowercase();
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if ending.is_empty() || ending.len() > 10 || !ending.chars().all(fine) {
        return Err(Error::bad_input(
            "as",
            "is the ending of a file, such as md",
        ));
    }
    Ok(ending)
}

/// Whether a name has this ending already.
pub(crate) fn is_in(name: &str, format: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case(format))
}

fn renamed(name: &str, format: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem = if stem.is_empty() { name } else { stem };
    format!("{stem}.{format}")
}

/// A block of code for an `md` file that shows a text as it is, whatever is in it.
fn as_code(text: &str, ending: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    let end = if text.ends_with('\n') { "" } else { "\n" };
    format!("{fence}{ending}\n{text}{end}{fence}\n")
}

impl Inner {
    /// Something in another format, or an error if there is none.
    pub fn read_as(
        &self,
        me: &Me,
        at: &Found,
        format: &str,
        ask: &op::Read,
        work: &Work,
    ) -> Result<(Contents, Bytes)> {
        let known = self.drivers.get(&at.entry.kind)?;
        let none = || Error::unsupported(format!("{} as {format}", known.kind.name));
        if ask.blob.is_some() || ask.rev.is_some_and(|rev| rev < at.entry.rev) {
            // The driver knows only what is there now.
            return Err(Error::unsupported(
                "another format of a blob or an earlier version",
            ));
        }
        let (name, below) = match &at.part {
            None => (at.entry.name.clone(), String::new()),
            Some(Part::Path(path)) => {
                let name = path.rsplit('/').next().unwrap_or_default();
                (name.to_owned(), format!("{path}/"))
            }
            Some(Part::Record { kind, id }) => (id.clone(), format!("{kind}/{id}/")),
        };
        let cx = self.cx(me, at)?;
        let path = format!("{below}text.{format}");
        let read = known.driver.read(&cx, &path);
        let body = match work.ask(self.patience, &known.kind.name, read) {
            Ok(body) => body,
            Err(Error::NotFound { .. } | Error::Unsupported { .. } | Error::BadInput { .. }) => {
                match &at.part {
                    Some(Part::Record { kind, id }) if format == "md" => {
                        let (name, text) = self.exported(me, at, known, (kind, id), work)?;
                        let body = Body::of(text.ok_or_else(none)?);
                        return Ok(self.sent(renamed(&name, format), body));
                    }
                    _ => return Err(none()),
                }
            }
            Err(e) => return Err(e),
        };
        Ok(self.sent(renamed(&name, format), body))
    }

    fn sent(&self, name: String, body: Body) -> (Contents, Bytes) {
        let contents = Contents {
            name,
            rev: None,
            blob: None,
            bytes: body.bytes,
            text: None,
        };
        let bytes = Slowly {
            from: body.from,
            patience: self.patience,
            runtime: Handle::current(),
        };
        (contents, Box::new(bytes))
    }

    /// The file a record would be on disk, as `md`. `None` for one that is not text.
    fn exported(
        &self,
        me: &Me,
        at: &Found,
        known: &Known,
        (kind, id): (&str, &str),
        work: &Work,
    ) -> Result<(String, Option<String>)> {
        let missing = || Error::not_found(format!("{kind} {id}"));
        let eyes = self.eyes(me, at)?;
        let record = eyes.one(kind, id)?.1.ok_or_else(missing)?;
        let cx = self.cx_with(me, at, eyes);
        let export = known.driver.export(&cx, &record);
        let file = work.ask(self.patience, &known.kind.name, export)?;
        let mut text = String::new();
        let read = Cursor::new(&file.bytes)
            .take(LONGEST)
            .read_to_string(&mut text);
        if read.is_err() || file.bytes.len() as u64 > LONGEST {
            return Ok((file.name, None));
        }
        if !is_in(&file.name, "md") {
            let ending = file.name.rsplit_once('.').map_or("", |(_, ending)| ending);
            text = as_code(&text, ending);
        }
        Ok((file.name, Some(text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_is_asked_for_by_its_ending() {
        for asked in ["md", ".md", "MD", " md "] {
            assert_eq!(ending(asked).as_deref(), Ok("md"), "{asked}");
        }
        for wrong in ["", "../x", "text/md", "text.md", "averylongending"] {
            assert!(ending(wrong).is_err(), "{wrong}");
        }
        assert!(is_in("README.MD", "md") && !is_in("md", "md"));
        assert_eq!(renamed("Report.final.docx", "md"), "Report.final.md");
        assert_eq!(renamed("Makefile", "md"), "Makefile.md");
        assert_eq!(renamed(".env", "md"), ".env.md");
    }

    #[test]
    fn code_cannot_get_out_of_its_fence() {
        assert_eq!(as_code("a", "ics"), "```ics\na\n```\n");
        assert_eq!(as_code("````\n", ""), "`````\n````\n`````\n");
    }
}
