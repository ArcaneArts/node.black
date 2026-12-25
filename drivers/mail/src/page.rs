//! A page that a stranger wrote, made ready for a screen: where its pictures
//! can be read, and what about it is not honest.
//!
//! What is dangerous in it is gone already. See
//! [`nbk_formats::html::clean`](nbk_formats::html::clean).

use nbk_driver::{Value, json};
use nbk_formats::html::{Clean, Link};
use nbk_formats::mail::Mail as Letter;

/// More hidden text than this is not the line that a mailbox shows before a
/// mail is opened.
const PREVIEW: usize = 250;
/// How many lying links are listed. One is enough to be careful.
const LIES: usize = 3;

/// Puts in where each picture can be read, below the message. A screen turns
/// these marks into addresses.
///
/// | Mark | |
/// | --- | --- |
/// | `data-picture="picture/2.png"` | Came with the mail |
/// | `data-outside="outside-600/3.png"` | On somebody's server, so only if a person asks for it |
/// | `data-outside-background="…"` | The same, behind something |
///
/// Pictures that only count readers get no mark, so they are never fetched.
pub(crate) fn marked(clean: &Clean, letter: &Letter, width: u32) -> String {
    let marks = [
        "data-outside-background",
        "data-outside",
        "data-cid",
        "data-link",
    ];
    let mut out = String::with_capacity(clean.html.len());
    let mut rest = clean.html.as_str();
    while let Some(at) = rest.find("data-") {
        out += &rest[..at];
        rest = &rest[at..];
        // Quotes in text are always escaped, so this only finds real marks.
        let found = marks.iter().find_map(|name| {
            let value = rest.strip_prefix(name)?.strip_prefix("=\"")?;
            let (value, after) = value.split_once('"')?;
            Some((*name, value, after))
        });
        let Some((name, value, after)) = found else {
            out += "data-";
            rest = &rest["data-".len()..];
            continue;
        };
        rest = after;
        if name == "data-cid" {
            let parts = letter.parts.iter();
            let mut named = parts.filter_map(|p| Some((p.index, p.content_id.as_deref()?)));
            if let Some((index, _)) = named.find(|(_, id)| escaped(id) == value) {
                out += &format!("data-picture=\"picture/{index}.png\"");
            }
        } else if name != "data-link" {
            let picture = value.parse().ok().and_then(|n: usize| clean.outside.get(n));
            if picture.is_some_and(|p| !p.hidden) {
                out += &format!("{name}=\"outside-{width}/{value}.png\"");
            }
        }
    }
    out + rest
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What somebody should know before they trust the page.
pub(crate) fn warnings(clean: &Clean) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (says, goes) in clean.links.iter().filter_map(lie) {
        let warning = json!({ "what": "link", "says": says, "goes": goes });
        if out.len() < LIES && !out.contains(&warning) {
            out.push(warning);
        }
    }
    let hidden = clean.hidden.chars().filter(|c| c.is_alphanumeric());
    if hidden.take(PREVIEW).count() == PREVIEW {
        out.push(json!({ "what": "hidden_text" }));
    }
    out
}

/// What a link says and where it goes, if it says that it goes somewhere else.
fn lie(link: &Link) -> Option<(String, String)> {
    let text = link.text.trim().to_lowercase();
    let address = link.address.to_lowercase();
    if let Some(to) = address.strip_prefix("mailto:") {
        let to = to.split('?').next().unwrap_or_default();
        let says = crate::address::wrong(&text).is_none().then_some(text)?;
        return (says != to).then(|| (says, to.to_owned()));
    }
    let (says, goes) = (host(&text)?, host(&address)?);
    let inside = |a: &str, b: &str| a.strip_suffix(b).is_some_and(|s| s.ends_with('.'));
    let same = says == goes || inside(says, goes) || inside(goes, says);
    (!same).then(|| (says.to_owned(), goes.to_owned()))
}

/// The server that an address is about. `None` if this is not an address.
fn host(text: &str) -> Option<&str> {
    // `report.pdf` is no server.
    const FILES: &[&str] = &[
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "jpg", "jpeg", "png", "gif",
        "txt", "csv", "html", "ics", "js", "md",
    ];
    let bare = text.strip_prefix("https://");
    let bare = bare.or_else(|| text.strip_prefix("http://"));
    let whole = bare.is_some();
    let end = |c: char| "/?#:".contains(c);
    let host = bare.unwrap_or(text).split(end).next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let (_, last) = host.rsplit_once('.')?;
    let letters = |c: char| c.is_alphanumeric() || c == '-' || c == '.';
    let fits = host.chars().all(letters)
        && last.chars().count() >= 2
        && !last.starts_with(|c: char| c.is_ascii_digit())
        && (whole || !FILES.contains(&last));
    fits.then_some(host)
}

/// Whether these are the bytes of a picture that nothing can run in. An SVG is
/// not one of them.
pub(crate) fn is_picture(bytes: &[u8]) -> bool {
    let starts = |with: &[u8]| bytes.starts_with(with);
    let inside = |from: usize, what: &[u8]| bytes.get(from..from + what.len()) == Some(what);
    starts(b"\x89PNG\r\n\x1a\n")
        || starts(b"\xff\xd8\xff")
        || starts(b"GIF87a")
        || starts(b"GIF89a")
        || starts(b"BM")
        || (starts(b"RIFF") && inside(8, b"WEBP"))
        || (inside(4, b"ftypavif") || inside(4, b"ftypavis"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(text: &str, address: &str) -> Option<(String, String)> {
        lie(&Link {
            text: text.into(),
            address: address.into(),
        })
    }

    #[test]
    fn a_link_that_says_another_address_is_a_lie() {
        let lies = [
            ("https://bank.example", "https://eve.test/x"),
            ("bank.example/login", "http://bank.example.eve.test/"),
            ("www.bank.example", "https://notbank.example"),
            ("help@bank.example", "mailto:eve@bank.example"),
            ("b\u{430}nk.example", "https://bank.example"),
        ];
        for (text, address) in lies {
            assert!(link(text, address).is_some(), "{text} to {address}");
        }
        let honest = [
            ("https://bank.example", "https://www.bank.example/x?y=1"),
            ("bank.example", "https://login.bank.example"),
            ("Click here", "https://eve.test"),
            ("report.pdf", "https://files.test/1"),
            ("Version 2.10", "https://files.test"),
            ("e.g.", "https://files.test"),
            ("Help@bank.example", "mailto:help@bank.example?subject=Hi"),
        ];
        for (text, address) in honest {
            assert_eq!(link(text, address), None, "{text} to {address}");
        }
    }

    #[test]
    fn marks_become_paths_and_everything_else_stays() {
        let html = r#"<p>data-outside=&quot;0&quot; data-</p><img data-outside="0" alt="a"><img data-outside="1"><td data-outside-background="2"><img data-cid="a&amp;b"><img data-cid="gone"><a data-link="0" href="x">x</a><img data-outside="9">"#;
        let mut clean = Clean {
            html: html.into(),
            ..Clean::default()
        };
        clean.outside = vec![Default::default(); 3];
        clean.outside[1].hidden = true;
        let mut letter = Letter::default();
        letter.parts.push(nbk_formats::mail::Part {
            index: 4,
            inside: None,
            media: "image/png".into(),
            name: None,
            content_id: Some("a&b".into()),
            role: nbk_formats::mail::Role::Inline,
            bytes: 1,
        });
        let expected = r#"<p>data-outside=&quot;0&quot; data-</p><img data-outside="outside-600/0.png" alt="a"><img ><td data-outside-background="outside-600/2.png"><img data-picture="picture/4.png"><img ><a  href="x">x</a><img >"#;
        assert_eq!(marked(&clean, &letter, 600), expected);
    }
}
