//! A copy of the branches and tags at another Git host, such as one that runs
//! checks.

use super::door::{Arriving, leaving};
use super::kind::MIRROR;
use super::{open, wait};
use crate::git::{self, Id, Mirrored, Request};
use nbk_driver::*;
use std::collections::BTreeMap;
use std::io::Read;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

/// How long to wait after the other host did not answer.
const AGAIN: Time = 10 * 60 * 1000;
/// The most that is read of an answer. It is a list of names.
const ANSWER: u64 = 64 * 1024 * 1024;

type Asked = (Request, oneshot::Sender<Result<(u16, Stream)>>);

pub async fn act(cx: &Cx, call: &Call) -> Result<Outcome> {
    let known = cx.find(MIRROR, MIRROR).await?;
    if call.action == "remove_mirror" {
        let known = known.ok_or_else(|| Error::not_found("a mirror"))?;
        return Ok(Outcome::default().say("unmirrored", &known).remove(&known));
    }
    let text = |field| {
        call.input
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    };
    let address = text("address");
    if !address.starts_with("https://") && !address.starts_with("http://") {
        return Err(Error::bad_input("address", "has to start with https://"));
    }
    if address.contains('@') || address.contains(['?', '#']) {
        let why = "is only the address. The name and the password have their own fields";
        return Err(Error::bad_input("address", why));
    }
    let mirror = Record::new(MIRROR, MIRROR)
        .with("address", address.trim_end_matches('/'))
        .with("user", text("user"));
    attempt(cx, &mirror).await?;
    Ok(Outcome::default()
        .say("mirrored", &mirror)
        .put(mirror)
        .wake(MIRROR, cx.now))
}

/// Asks the other host whether we may push there, before anything is saved. The
/// password goes to the servers it was tried with here, and to no others.
async fn attempt(cx: &Cx, mirror: &Record) -> Result<()> {
    let ask = Ask {
        method: "GET".into(),
        path: format!(
            "{}/info/refs?service=git-receive-pack",
            mirror.text("address")
        ),
        query: String::new(),
        headers: headers(&login(cx, mirror).await?),
        body: Body::empty(),
    };
    let wrong = |field, why: String| Err(Error::bad_input(field, why));
    match cx.fetch(ask).await?.status {
        200 => Ok(()),
        401 | 403 => wrong("password", "was refused over there".into()),
        404 => wrong("address", "has no repository we may push to".into()),
        status => wrong("address", format!("answered with {status}")),
    }
}

/// The name and the password over there, as a header. `None` if there are none.
async fn login(cx: &Cx, mirror: &Record) -> Result<Option<String>> {
    let secret = cx.secret("password").await?.unwrap_or_default();
    let user = mirror.text("user");
    let some = !user.is_empty() || !secret.is_empty();
    Ok(some.then(|| format!("Basic {}", base64(format!("{user}:{secret}").as_bytes()))))
}

fn headers(login: &Option<String>) -> Vec<(String, String)> {
    let mut all = vec![("user-agent".to_owned(), "git/node.black".to_owned())];
    all.extend(
        login
            .iter()
            .map(|login| ("authorization".to_owned(), login.clone())),
    );
    all
}

/// What the record remembers of the last time.
fn sent(mirror: &Record) -> BTreeMap<String, Id> {
    let sent = mirror.fields.get("sent").cloned().unwrap_or_default();
    serde_json::from_value(sent).unwrap_or_default()
}

/// Brings the other host in step. Runs after every change, and nearly always
/// finds nothing to do.
pub async fn run(cx: &Cx) -> Result<Outcome> {
    let Some(mirror) = cx.find(MIRROR, MIRROR).await? else {
        return Ok(Outcome::default());
    };
    let (repo, before) = (open(cx).await?, sent(&mirror));
    let used = repo.clone();
    let ours = wait(move || used.refs()).await?;
    let waiting = mirror.number("again").is_some_and(|again| again > cx.now);
    if waiting || (mirror.text("state") == "fine" && ours == before) {
        return Ok(Outcome::default());
    }

    let login = login(cx, &mirror).await?;
    let address = mirror.text("address").to_owned();
    // The work is done by a thread that waits, and only we can open connections.
    let (asks, mut asked) = mpsc::channel::<Asked>(1);
    let handle = Handle::current();
    let work = tokio::task::spawn_blocking(move || {
        let mut carry = |request: Request| {
            let gone = || git::Error::Connection {
                why: "it was stopped".into(),
            };
            let (tell, hear) = oneshot::channel();
            asks.blocking_send((request, tell)).map_err(|_| gone())?;
            let answer = hear.blocking_recv().map_err(|_| gone())?;
            let (status, from) =
                answer.map_err(|e| git::Error::Connection { why: e.to_string() })?;
            let from = Arriving {
                handle: handle.clone(),
                from,
                stop: None,
            };
            let from: Box<dyn Read + Send> = Box::new(from.take(ANSWER));
            Ok((status, from))
        };
        repo.mirror(&address, &before, &mut carry)
    });
    while let Some((request, tell)) = asked.recv().await {
        let mut headers = headers(&login);
        let (method, body) = match request.body {
            None => ("GET", Body::empty()),
            Some((kind, bytes)) => {
                headers.push(("content-type".into(), kind));
                ("POST", leaving(bytes, None))
            }
        };
        let ask = Ask {
            method: method.into(),
            path: request.address,
            query: String::new(),
            headers,
            body,
        };
        let answer = cx.fetch(ask).await.map(|a| (a.status, a.body.from));
        let _ = tell.send(answer);
    }
    let done = work.await.map_err(|e| Error::broken(e.to_string()))?;
    Ok(said(cx, mirror, done))
}

fn said(cx: &Cx, mirror: Record, done: git::Result<Mirrored>) -> Outcome {
    let was = mirror.text("state").to_owned();
    let mut after = mirror.with("at", cx.now);
    for field in ["why", "again"] {
        after.fields.remove(field);
    }
    let mut out = Outcome::default();
    match done {
        Ok(done) => {
            after = after.with("sent", json!(done.there));
            let names: Vec<_> = done
                .apart
                .iter()
                .map(|(name, why)| format!("{}: {why}", super::tips::short(name)))
                .collect();
            let state = if names.is_empty() { "fine" } else { "apart" };
            after = after.with("state", state);
            if !names.is_empty() {
                after = after.with("why", names[..names.len().min(20)].join("\n"));
                // Only somebody can solve this. Looking again does no harm.
                after = after.with("again", cx.now + 6 * AGAIN);
                out = out.wake(MIRROR, cx.now + 6 * AGAIN);
            }
        }
        Err(e) => {
            after = after.with("state", "stuck").with("why", e.to_string());
            after = after.with("again", cx.now + AGAIN);
            out = out.wake(MIRROR, cx.now + AGAIN);
        }
    }
    // Said once, and not every ten minutes.
    let state = after.text("state").to_owned();
    if state != was && state != "fine" {
        out = out
            .say("mirror_stuck", &after)
            .tell(To::Admins, "mirror_stuck", &after);
    } else {
        out = out.say("mirror_done", &after);
    }
    out.put(after)
}

/// What is wrong with the mirror, if something is.
pub async fn trouble(cx: &Cx) -> Result<Option<String>> {
    let mirror = cx.find(MIRROR, MIRROR).await?;
    let trouble = mirror.filter(|m| matches!(m.text("state"), "stuck" | "apart"));
    Ok(trouble.map(|m| {
        format!(
            "The copy at {} is not in step. {}",
            m.text("address"),
            m.text("why")
        )
    }))
}

/// The one encoding that a name and a password travel in.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let all = part.iter().chain([&0, &0]).take(3);
        let all = all.fold(0_u32, |all, byte| (all << 8) | u32::from(*byte));
        for nth in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * nth)) as usize & 63];
            out.push(if nth <= part.len() {
                char::from(letter)
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        for (text, wanted) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("sam:p\u{e4}ss?", "c2FtOnDDpHNzPw=="),
        ] {
            assert_eq!(super::base64(text.as_bytes()), wanted);
        }
    }
}
