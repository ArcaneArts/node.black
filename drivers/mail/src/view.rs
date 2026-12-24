//! Looking at messages: what a screen shows of one, and the files in it.
//!
//! Below the inbox there is a folder for each message that has files:
//! `m4k…/2-report.pdf`. Two more things can be read there without being listed:
//! the whole message, `message.eml`, and `page.json` with everything a screen
//! needs.

use crate::Mail;
use crate::address;
use crate::invite;
use crate::message::{self, read_place, there};
use crate::sync;
use nbk_driver::*;
use nbk_formats::mail::Mail as Letter;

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
    if name == "page.json" {
        let page = page(mail, cx, &message).await?;
        return Ok(Body::of(page.to_string()));
    }
    let files = message::files(&message);
    let file = files.iter().find(|f| name_of(f) == name);
    let index = file.and_then(|f| f.get("index")).and_then(Value::as_u64);
    let index = index.and_then(|i| usize::try_from(i).ok());
    let index = index.ok_or_else(|| Error::not_found(at))?;
    let raw = raw(mail, cx, &message).await?;
    Ok(Body::of(mail.reader.part(&raw, index).await?))
}

/// Everything a screen shows of a message.
async fn page(mail: &Mail, cx: &Cx, message: &Record) -> Result<Value> {
    let raw = raw(mail, cx, message).await?;
    let Some(letter) = mail.reader.mail(&raw).await? else {
        // Better the plain bytes than nothing.
        let text = String::from_utf8_lossy(&raw[..raw.len().min(1 << 20)]).into_owned();
        return Ok(json!({ "text": text, "broken": true }));
    };
    Ok(json!({
        "text": letter.text,
        "warnings": warnings(&letter),
        "invite": invite::shown(mail, &letter, &raw).await?,
        "unsubscribe": Unsubscribe::read(&letter).map(|u| u.shown()),
    }))
}

/// Things about the sender that somebody should know before they trust it.
fn warnings(letter: &Letter) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(from) = letter.from.first() else {
        return vec![json!({ "what": "no_sender" })];
    };
    let address = from.address.to_lowercase();
    let domain = |a: &str| a.rsplit('@').next().unwrap_or_default().to_lowercase();
    // "service@bank.example" <eve@other.example>
    let name = from.name.as_deref().unwrap_or_default();
    let mut words = name.split(|c: char| c.is_whitespace() || "<>()\"',;".contains(c));
    let claims = words.find(|w| address::wrong(w).is_none());
    if let Some(claims) = claims.filter(|c| domain(c) != domain(&address)) {
        out.push(json!({ "what": "other_name", "claims": claims, "is": address }));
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
