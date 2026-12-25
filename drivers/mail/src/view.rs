//! Looking at messages: what a screen shows of one, and the files in it.
//!
//! Below the inbox there is a folder for each message that has files:
//! `m4k…/2-report.pdf`. Two more things can be read there without being listed:
//! the whole message, `message.eml`, and `page.json` with everything a screen
//! needs. `page-400.json` is the same for a screen 400 pixels wide. The pictures
//! in it are at `picture/2.png` and `outside-400/3.png`.

use crate::Mail;
use crate::address;
use crate::invite;
use crate::message::{self, read_place, there};
use crate::page;
use crate::sync;
use nbk_driver::*;
use nbk_formats::mail::Mail as Letter;
use tokio::io::AsyncReadExt;

/// How wide a page is, if nobody says.
const WIDTH: u32 = 600;
/// The largest picture that is fetched from somewhere else.
const PICTURE: u64 = 10 << 20;

/// The bytes of a message: from here, or from the server if it was not fetched
/// yet.
pub(crate) async fn raw(mail: &Mail, cx: &Cx, message: &Record) -> Result<Vec<u8>> {
    let blob = message.text("raw");
    if !blob.is_empty() {
        return cx.blob(blob).await;
    }
    let missing = || Error::not_found("the text of this message");
    let account = sync::account(cx).await?.ok_or_else(missing)?;
    let all = there(message);
    let place = all
        .keys()
        .find_map(|p| read_place(p).filter(|(_, _, uid)| *uid > 0));
    let (folder, _, uid) = place.ok_or_else(missing)?;
    let folder = cx.record("folder", folder).await?;
    let mut imap = sync::connect(mail, cx, &account)
        .await
        .map_err(sync::as_error)?;
    let path = folder.text("path");
    imap.select(path, false).await.map_err(sync::as_error)?;
    let got = imap.whole(&[uid]).await.map_err(sync::as_error)?;
    imap.close().await;
    let bytes = got.into_iter().find_map(|g| g.bytes).ok_or_else(missing)?;
    // The number may belong to another message by now.
    let read = mail.reader.mail(&bytes).await?.ok_or_else(missing)?;
    let same = message::id_of(&read, bytes.len() as u64) == message.id;
    same.then_some(bytes).ok_or_else(missing)
}

fn name_of(file: &Fields) -> String {
    let index = file
        .get("index")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let name = file.get("name").and_then(Value::as_str).unwrap_or("file");
    format!("{index}-{name}")
}

/// Messages with files, and the files of one message.
pub(crate) async fn list(
    cx: &Cx,
    at: &str,
    after: Option<&str>,
    limit: usize,
) -> Result<Vec<Thing>> {
    if at.is_empty() {
        let mut some = Query::of("message", limit).only("files", Is::There, ());
        some.after = after.map(|id| Place {
            values: Vec::new(),
            id: id.to_owned(),
        });
        let found = cx.records(&some).await?;
        return Ok(found
            .into_iter()
            .map(|m| Thing {
                path: m.id.clone(),
                what: What::Folder,
                bytes: m.number("bytes").and_then(|n| u64::try_from(n).ok()),
                changed: m.number("at"),
                facts: ["subject", "name"]
                    .into_iter()
                    .filter_map(|f| Some((f.to_owned(), m.fields.get(f)?.clone())))
                    .collect(),
            })
            .collect());
    }
    let message = cx.record("message", at).await?;
    let all = message::files(&message).into_iter().map(|file| Thing {
        path: format!("{at}/{}", name_of(&file)),
        what: What::File,
        bytes: file.get("bytes").and_then(Value::as_u64),
        changed: message.number("at"),
        facts: Fields::from_iter(file.get("media").map(|m| ("media".to_owned(), m.clone()))),
    });
    let all = all.skip_while(|t| after.is_some_and(|a| t.path != a));
    let skip = usize::from(after.is_some());
    Ok(all.skip(skip).take(limit).collect())
}

/// Reads something below a message.
pub(crate) async fn read(mail: &Mail, cx: &Cx, at: &str) -> Result<Body> {
    let (id, name) = at.split_once('/').ok_or_else(|| Error::not_found(at))?;
    let message = cx.record("message", id).await?;
    if name == "message.eml" {
        return Ok(Body::of(raw(mail, cx, &message).await?));
    }
    if let Some(width) = between(name, "page", ".json").and_then(wide) {
        let page = shown(mail, cx, &message, width).await?;
        return Ok(Body::of(page.to_string()));
    }
    if let Some(index) = between(name, "picture/", ".png").and_then(|n| n.parse().ok()) {
        let raw = raw(mail, cx, &message).await?;
        return picture(at, mail.reader.part(&raw, index).await?);
    }
    if let Some((width, n)) =
        between(name, "outside", ".png").and_then(|rest| rest.rsplit_once('/'))
        && let (Some(width), Ok(n)) = (wide(width), n.parse())
    {
        return outside(mail, cx, &message, width, n, at).await;
    }
    let files = message::files(&message);
    let file = files.iter().find(|f| name_of(f) == name);
    let index = file.and_then(|f| f.get("index")).and_then(Value::as_u64);
    let index = index.and_then(|i| usize::try_from(i).ok());
    let index = index.ok_or_else(|| Error::not_found(at))?;
    let raw = raw(mail, cx, &message).await?;
    Ok(Body::of(mail.reader.part(&raw, index).await?))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    text.strip_prefix(start)?.strip_suffix(end)
}

/// Reads `-400`, or nothing for the usual width.
fn wide(text: &str) -> Option<u32> {
    if text.is_empty() {
        return Some(WIDTH);
    }
    let width: u32 = text.strip_prefix('-')?.parse().ok()?;
    Some(width.clamp(200, 2000))
}

/// Only gives away what is really a picture, because its name says so. Not one
/// that would take all the memory of whoever looks at it.
fn picture(at: &str, bytes: Vec<u8>) -> Result<Body> {
    match nbk_formats::picture::fits(&bytes) {
        true => Ok(Body::of(bytes)),
        false => Err(Error::not_found(at)),
    }
}

/// Fetches a picture from the server of whoever wrote the message, which tells
/// them that it was opened. So this is only read when a person asks for it. The
/// address comes from the message, so nobody can fetch anything else this way.
async fn outside(
    mail: &Mail,
    cx: &Cx,
    message: &Record,
    width: u32,
    n: usize,
    at: &str,
) -> Result<Body> {
    let raw = raw(mail, cx, message).await?;
    let clean = mail.reader.shown(&raw, width).await?.and_then(|s| s.1);
    let found = clean.and_then(|c| c.outside.into_iter().nth(n));
    let found = found.filter(|p| !p.hidden);
    let ask = Ask {
        method: "GET".into(),
        path: found.ok_or_else(|| Error::not_found(at))?.address,
        query: String::new(),
        headers: vec![("accept".into(), "image/*".into())],
        body: Body::empty(),
    };
    let answer = cx.fetch_public(ask, PICTURE).await?;
    if answer.status != 200 {
        return Err(Error::not_found(at));
    }
    let mut bytes = Vec::new();
    let mut from = answer.body.from.take(PICTURE);
    let read = from.read_to_end(&mut bytes).await;
    read.map_err(|_| Error::Unavailable {
        what: "this picture".into(),
    })?;
    picture(at, bytes)
}

/// Everything a screen shows of a message.
async fn shown(mail: &Mail, cx: &Cx, message: &Record, width: u32) -> Result<Value> {
    let raw = raw(mail, cx, message).await?;
    let Some((letter, clean)) = mail.reader.shown(&raw, width).await? else {
        // Better the plain bytes than nothing.
        let text = String::from_utf8_lossy(&raw[..raw.len().min(1 << 20)]).into_owned();
        return Ok(json!({ "text": text, "broken": true }));
    };
    let mut out = json!({
        "text": letter.text,
        "invite": invite::shown(mail, &letter, &raw).await?,
        "unsubscribe": Unsubscribe::read(&letter).map(|u| u.shown()),
    });
    let mut warnings = warnings(&letter, &cx.all(Query::of("person", 0)).await?);
    if let Some(clean) = clean {
        warnings.extend(page::warnings(&clean));
        // A mail can say one thing in its text and another in its page. Whoever
        // reads the text, such as an AI, gets what a person sees.
        out["text"] = clean.text.as_str().into();
        out["html"] = page::marked(&clean, &letter, width).into();
        out["outside"] = clean.outside.iter().filter(|p| !p.hidden).count().into();
    }
    out["warnings"] = warnings.into();
    Ok(out)
}

/// Things about the sender that somebody should know before they trust it.
/// `known` is everybody who was written to from here.
fn warnings(letter: &Letter, known: &[Record]) -> Vec<Value> {
    let mut out = Vec::new();
    let from = letter.from.first().filter(|f| f.address.contains('@'));
    let Some(from) = from else {
        return vec![json!({ "what": "no_sender" })];
    };
    let address = from.address.to_lowercase();
    if letter.from.len() > 1 {
        // Hardly anybody does this honestly, and a server checks only one.
        let all: Vec<_> = letter.from.iter().take(5).map(address::write).collect();
        out.push(json!({ "what": "several_senders", "who": all }));
    }
    let domain = |a: &str| a.rsplit('@').next().unwrap_or_default().to_lowercase();
    // "service@bank.example" <eve@other.example>
    let name = plain_name(from.name.as_deref().unwrap_or_default());
    let claims = addresses_in(&name);
    let claims = claims.into_iter().find(|c| domain(c) != domain(&address));
    if let Some(claims) = &claims {
        out.push(json!({ "what": "other_name", "claims": claims, "is": address }));
    }
    // The name of a colleague, and not their address.
    let same = |p: &&Record| plain_name(p.text("name")) == name;
    let is = |p: &Record| p.text("email").eq_ignore_ascii_case(&address);
    if claims.is_none()
        && !name.is_empty()
        && !known.iter().any(is)
        && let Some(other) = known.iter().find(same)
    {
        let usual = other.text("email");
        out.push(json!({ "what": "known_name", "usual": usual, "is": address }));
    }
    let answers = letter.reply_to.iter().map(|p| p.address.to_lowercase());
    let bulk = letter.header("List-Id").is_some();
    if let Some(to) = answers.into_iter().find(|a| domain(a) != domain(&address))
        && !bulk
    {
        out.push(json!({ "what": "answers_elsewhere", "to": to }));
    }
    // Only the first of these is from our own server. The sender can write more.
    let checked = letter.header("Authentication-Results").unwrap_or_default();
    let checked = checked.to_lowercase();
    if checked.contains("dmarc=fail") {
        out.push(json!({ "what": "not_from_there", "domain": domain(&address) }));
    }
    out
}

/// A name for comparing: without invisible letters, extra spaces and capitals,
/// and with one kind of @.
fn plain_name(name: &str) -> String {
    let (seen, _) = nbk_formats::text::seen(name);
    let seen = seen.replace(['\u{ff20}', '\u{fe6b}'], "@").to_lowercase();
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every address in a text, whatever stands around it.
fn addresses_in(text: &str) -> Vec<String> {
    let inside = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    let one = |(at, _): (usize, &str)| {
        let (before, after) = (&text[..at], &text[at + 1..]);
        let user = before.rsplit(|c| !inside(c)).next().unwrap_or_default();
        let host = after.split(|c| !inside(c)).next().unwrap_or_default();
        let whole = format!("{user}@{}", host.trim_matches(['.', '-', '_', '+']));
        address::wrong(&whole).is_none().then_some(whole)
    };
    text.match_indices('@').filter_map(one).collect()
}

/// How to stop getting mail from a list.
pub(crate) struct Unsubscribe {
    /// An address that takes a single request.
    pub press: Option<String>,
    /// An address to write to, with the subject it wants.
    pub mail: Option<(String, String)>,
    /// A page to open.
    pub page: Option<String>,
}

impl Unsubscribe {
    pub fn read(letter: &Letter) -> Option<Self> {
        let header = letter.header("List-Unsubscribe")?;
        let one_click = letter.header("List-Unsubscribe-Post");
        let one_click = one_click.is_some_and(|h| h.to_lowercase().contains("one-click"));
        let mut links = header.split('<').skip(1);
        let mut out = Self {
            press: None,
            mail: None,
            page: None,
        };
        for link in links.by_ref().filter_map(|l| l.split('>').next()) {
            let link = link.trim();
            if link.starts_with("https://") {
                match one_click {
                    true => out.press = out.press.or(Some(link.to_owned())),
                    false => out.page = out.page.or(Some(link.to_owned())),
                }
            } else if let Some(to) = link.strip_prefix("mailto:") {
                let (to, more) = to.split_once('?').unwrap_or((to, ""));
                let subject = more.split('&').find_map(|p| p.strip_prefix("subject="));
                let subject = subject
                    .unwrap_or("unsubscribe")
                    .replace("%20", " ")
                    .replace('+', " ");
                if address::wrong(to).is_none() {
                    out.mail = out.mail.or(Some((to.to_owned(), subject)));
                }
            }
        }
        let any = out.press.is_some() || out.mail.is_some() || out.page.is_some();
        any.then_some(out)
    }

    fn shown(&self) -> Value {
        match (&self.press, &self.mail, &self.page) {
            (None, None, Some(page)) => json!({ "how": "page", "page": page }),
            _ => json!({ "how": "here" }),
        }
    }
}
