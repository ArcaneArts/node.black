//! Every operation over HTTP, from the one list: `POST /v1/list` with the input
//! as JSON, or `GET /v1/list?ref=/projects` for one that only looks. The answer
//! is always the one from the list, apart from `GET /v1/read`, which gives the
//! contents themselves.
//!
//! Where contents go along, the input is in the address and the body is the
//! contents: `POST /v1/write?ref=/notes.md`. If something it cannot do without
//! is not there, the body is the input, as everywhere else.

use crate::arriving::{Arriving, Held, LARGEST_INPUT};
use crate::contents;
use crate::door::Door;
use crate::input;
use crate::reply::{Fail, Reply, ok};
use crate::strangers::LARGEST;
use crate::{serve, uploads};
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use http_body_util::Limited;
use nbk_core::{Answer, Body, Caller, Does, Error, Level, Op, Operation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;
use std::time::Instant;

/// What someone asked for, before the core has looked at it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Asked {
    /// The operation.
    pub(crate) op: String,
    /// Its input.
    pub(crate) input: Map<String, Value>,
    /// The ID to recognize the request by.
    pub(crate) request: Option<String>,
    /// Somebody to act as.
    pub(crate) act_as: Option<String>,
    /// Whether contents are to be saved and not shown.
    #[serde(default)]
    pub(crate) download: bool,
}

impl Asked {
    /// Takes out what is meant for the door. Everything else is input.
    pub(crate) fn new(op: &str, mut input: Map<String, Value>) -> Result<Self, Error> {
        let mut text = |field: &str| match input.remove(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(Error::bad_input(field, "must be text")),
        };
        let (request, act_as) = (text("request")?, text("act_as")?);
        let download = text("download")?.is_some_and(|text| text != "false");
        Ok(Self {
            op: op.to_owned(),
            input,
            request,
            act_as,
            download,
        })
    }

    /// For the core.
    pub(crate) fn request(self) -> Result<nbk_core::Request, Error> {
        let op = Op::parse(&self.op, Value::Object(self.input))?;
        Ok(nbk_core::Request {
            op,
            id: self.request,
        })
    }
}

/// `/v1/{operation}`
pub(crate) async fn operation(
    State(door): State<Arc<Door>>,
    Path(id): Path<String>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    answer(&door, None, &id, parts, body).await
}

/// The same for somebody who only has a link. The core does what a link may, and
/// refuses the rest.
pub(crate) async fn for_link(
    door: &Arc<Door>,
    caller: &Caller,
    id: &str,
    parts: Parts,
    body: axum::body::Body,
) -> Reply {
    answer(door, Some(caller), id, parts, body).await
}

async fn answer(
    door: &Arc<Door>,
    link: Option<&Caller>,
    id: &str,
    parts: Parts,
    body: axum::body::Body,
) -> Reply {
    let op = Operation::find(id).ok_or_else(|| Error::not_found(format!("operation {id}")))?;
    if let Some(refused) = wrong_method(op, &parts.method) {
        return Ok(refused);
    }
    // First of all, so that a stranger cannot make us read anything.
    let mut caller = match link {
        // Only a file for a form is ever taken in through a link. Nothing else is
        // read, and this one no further than it may be long.
        Some(_) if op.body == Body::BytesIn && op.id != "upload" => {
            let needs = Level::Read;
            return Err(Error::NoAccess { needs }.into());
        }
        Some(link) => link.clone(),
        None => door.enter(&parts, None).await?,
    };
    let query = parts.uri.query().unwrap_or_default();
    let get = matches!(parts.method, Method::GET | Method::HEAD);
    let beside = op.body == Body::BytesIn
        && (!query.is_empty() || !input::needs_some(op) || uploads::wanted(&parts.headers));
    // An address ends up in logs and in the history of a browser.
    if !get && !beside && !query.is_empty() {
        let why = "send the input in the body, and not in the address";
        return Err(Error::bad_input("address", why).into());
    }

    // Counted before anything is taken in, and by where it comes from.
    let from = link.map(|_| serve::from(&parts.extensions, &parts.headers).into());
    let mut body = Some(Arriving(match from {
        Some(from) if op.body == Body::BytesIn => {
            let size = parts.headers.get(header::CONTENT_LENGTH);
            let size = size.and_then(|size| size.to_str().ok()?.parse().ok());
            let sent = door.strangers.may_send(from, size, Instant::now());
            sent.map_err(|no| no.fail())?;
            axum::body::Body::new(Limited::new(body, LARGEST))
        }
        _ => body,
    }));
    let input = if get || beside {
        input::from_query(op, query)?
    } else {
        match body.take() {
            Some(body) => read_json(&body.small(LARGEST_INPUT).await?)?,
            None => Map::new(),
        }
    };
    let asked = Asked::new(op.id, input)?;
    if asked.act_as.is_some() {
        if link.is_some() {
            return Err(Error::bad_input("act_as", "does not go with a link").into());
        }
        caller = door.enter(&parts, asked.act_as.as_deref()).await?;
    }
    if let (Some(from), "call") = (from, op.id) {
        // What only looks costs nothing, and that is known once it is done.
        let now = Instant::now();
        door.strangers.may_answer(from, now).map_err(Fail::wait)?;
        let done = door.run(&caller, asked.request()?).await;
        let sent = matches!(&done, Ok(Answer::Call(did)) if did.change.is_some());
        if !sent {
            door.strangers.was_nothing(from);
        }
        return Ok(ok(&done?));
    }
    match op.body {
        Body::None => run(door, &caller, asked).await,
        // The contents are what an address is for. Anything else gets the answer
        // from the list, with the text in it if that is short.
        Body::BytesOut if !get => run(door, &caller, asked).await,
        Body::BytesOut => {
            let download = asked.download;
            match asked.request()?.op {
                Op::Read(read) => {
                    contents::send(door, &caller, read, download, &parts.headers).await
                }
                other => {
                    let id = other.about().id;
                    Err(Error::broken(format!("nobody knows how to send what {id} gives")).into())
                }
            }
        }
        Body::BytesIn => match body {
            Some(body) if link.is_none() && uploads::wanted(&parts.headers) => {
                uploads::begin(door, &caller, asked, body, &parts.headers).await
            }
            Some(body) => {
                let held = body
                    .hold(door.uploads.folder(), door.uploads.seal())
                    .await?;
                Ok(ok(&finish(door, &caller, asked, held).await?))
            }
            None => run(door, &caller, asked).await,
        },
        Body::Events => Err(Error::unsupported(format!("{id} over plain HTTP")).into()),
    }
}

/// Anything that changes something has to be a POST. Browsers follow links, and
/// other sites can make them.
fn wrong_method(op: &Operation, method: &Method) -> Option<Response> {
    let allow = match (op.does, method) {
        (_, &Method::POST) | (Does::Looks, &Method::GET | &Method::HEAD) => return None,
        (Does::Looks, _) => "GET, HEAD, POST",
        (Does::Changes, _) => "POST",
    };
    let error = Error::unsupported(format!("{method} for {}. Use {allow}", op.id));
    let mut out = Fail::with(error, StatusCode::METHOD_NOT_ALLOWED).into_response();
    let headers = out.headers_mut();
    headers.insert(header::ALLOW, HeaderValue::from_static(allow));
    Some(out)
}

/// How many values the input of an operation may have. Each takes far more room
/// in memory than the two letters it can be sent as. Shared with MCP, which
/// reads JSON from outside too.
pub(crate) const MOST_VALUES: usize = 200_000;

/// About how many values some JSON has, without reading any. Each comes after a
/// comma or opens a list or an object, and what is in quotes does not count.
pub(crate) fn values(json: &[u8]) -> usize {
    let (mut count, mut quoted, mut skip) = (0, false, false);
    for byte in json {
        match byte {
            _ if skip => skip = false,
            b'\\' if quoted => skip = true,
            b'"' => quoted = !quoted,
            b',' | b'[' | b'{' if !quoted => count += 1,
            _ => {}
        }
    }
    count
}

/// Named values. Nothing at all counts as none.
pub(crate) fn read_json(bytes: &[u8]) -> Reply<Map<String, Value>> {
    if bytes.is_empty() {
        return Ok(Map::new());
    }
    if values(bytes) > MOST_VALUES {
        let why = format!("has more than {MOST_VALUES} values. Send it in parts");
        return Err(Error::bad_input("body", why).into());
    }
    match serde_json::from_slice(bytes) {
        Ok(Value::Object(all)) => Ok(all),
        Ok(_) => {
            Err(Error::bad_input("body", "must be an object, with a name for each value").into())
        }
        Err(e) => Err(Error::bad_input("body", format!("is not JSON: {e}")).into()),
    }
}

async fn run(door: &Door, caller: &Caller, asked: Asked) -> Reply {
    let answer = door.run(caller, asked.request()?).await?;
    Ok(ok(&answer))
}

/// Does an operation once its contents are here.
pub(crate) async fn finish(
    door: &Door,
    caller: &Caller,
    asked: Asked,
    held: Held,
) -> Result<Answer, Error> {
    // A new node may come without contents, and a folder has to.
    if held.is_empty() && asked.op == "create" {
        return door.run(caller, asked.request()?).await;
    }
    door.send(caller, asked.request()?, held.read()).await
}
