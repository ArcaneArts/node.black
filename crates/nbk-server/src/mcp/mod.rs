//! An AI's way in, over the [Model Context Protocol][mcp]: `/mcp` for an AI on
//! somebody's account, and `/mcp/claude` for one that has an account of its own,
//! an avatar.
//!
//! This is the protocol. Every request stands alone, so there are no sessions and
//! nothing to remember. Programs that still begin with `initialize` are answered
//! too. What an AI can do is in [`tools`], and how it is told in [`words`].
//!
//! [mcp]: https://modelcontextprotocol.io/specification/2026-07-28

mod tools;
mod words;

use crate::arriving::{Arriving, LARGEST_INPUT};
use crate::connect;
use crate::door::Door;
use crate::origin;
use crate::reply::{Fail, is_out, json};
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use nbk_core::op::GetMe;
use nbk_core::{Caller, ConnectionKind, Error, Me};
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// The version this was written for.
const NEWEST: &str = "2026-07-28";
/// Those that begin with `initialize`, newest first. What they need of us is the
/// same in all of them.
const OLDER: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// The first part of the names that belong to the protocol.
const OURS: &str = "io.modelcontextprotocol/";
/// How long a program may keep the list of tools. It only changes with the
/// server.
const KEEP: u64 = 3_600_000;

/// Something that is wrong with the message, and not with what an AI asked for.
#[derive(Debug)]
struct Refusal {
    status: StatusCode,
    code: i32,
    why: String,
    more: Option<Value>,
}

impl Refusal {
    fn new(status: StatusCode, code: i32, why: impl Into<String>) -> Self {
        Self {
            status,
            code,
            why: why.into(),
            more: None,
        }
    }

    fn bad(code: i32, why: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, why)
    }

    /// The headers and the message say different things.
    fn mismatch(why: impl Into<String>) -> Self {
        Self::bad(-32020, why)
    }

    fn version(asked: &str) -> Self {
        let mut supported = vec![NEWEST];
        supported.extend(OLDER);
        Self {
            more: Some(json!({ "supported": supported, "requested": asked })),
            ..Self::bad(-32022, "Unsupported protocol version")
        }
    }

    fn signed_out(why: &str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, -32001, why)
    }

    fn send(self, id: Option<Value>) -> Response {
        let mut error = json!({ "code": self.code, "message": self.why });
        if let Some(more) = self.more {
            error["data"] = more;
        }
        let mut body = json!({ "jsonrpc": "2.0", "error": error });
        if let Some(id) = id {
            body["id"] = id;
        }
        let mut out = json(self.status, &body);
        if self.status == StatusCode::UNAUTHORIZED {
            let how = HeaderValue::from_static("Bearer");
            out.headers_mut().insert(header::WWW_AUTHENTICATE, how);
        }
        out
    }
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        match e {
            e if is_out(&e) => Self::signed_out("This key does not work, or not any more."),
            e => Self::new(StatusCode::INTERNAL_SERVER_ERROR, -32603, e.to_string()),
        }
    }
}

/// `/mcp`
pub(crate) async fn on_an_account(State(door): State<Arc<Door>>, request: Request) -> Response {
    answer(&door, None, request).await
}

/// `/mcp/claude`
pub(crate) async fn as_an_avatar(
    State(door): State<Arc<Door>>,
    Path(avatar): Path<String>,
    request: Request,
) -> Response {
    answer(&door, Some(&avatar), request).await
}

async fn answer(door: &Door, avatar: Option<&str>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if parts.method != Method::POST {
        let only = [(header::ALLOW, "POST")];
        return (StatusCode::METHOD_NOT_ALLOWED, only).into_response();
    }
    // A page of another site has no business here, whatever key it has.
    if parts.headers.contains_key(header::ORIGIN)
        && !origin::from_us(&parts.headers, door.address())
    {
        let why = "This came from a page of another site.";
        return Refusal::new(StatusCode::FORBIDDEN, -32600, why).send(None);
    }
    // Before anything is read, so that strangers cannot make us read a lot.
    let (caller, me) = match enter(door, avatar, &parts).await {
        Ok(found) => found,
        Err(no) => {
            let mut out = no.send(None);
            if out.status() == StatusCode::UNAUTHORIZED {
                let how = connect::how_to_get_in(door, &parts, avatar);
                out.headers_mut().insert(header::WWW_AUTHENTICATE, how);
            }
            return out;
        }
    };
    let bytes = match Arriving(body).small(LARGEST_INPUT).await {
        Ok(bytes) => bytes,
        Err(fail) => return fail.into_response(),
    };
    // Two letters of JSON can become a hundred times as much in memory, so a
    // bomb is refused before it is read, the same as over HTTP.
    if crate::operations::values(&bytes) > crate::operations::MOST_VALUES {
        return Refusal::bad(-32600, "This message has too many values.").send(None);
    }
    let message = match serde_json::from_slice(&bytes) {
        Ok(Value::Object(message)) => message,
        Ok(_) => return Refusal::bad(-32600, "Send one message at a time.").send(None),
        Err(e) => return Refusal::bad(-32700, format!("This is not JSON: {e}")).send(None),
    };
    let id = message.get("id").filter(|id| !id.is_null()).cloned();
    match (Message::read(message, &parts.headers), &id) {
        (Ok(message), Some(_)) => match message.answer(door, &caller, &me).await {
            Ok(result) => {
                let id = id.unwrap_or_default();
                let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                json(StatusCode::OK, &body)
            }
            Err(no) => no.send(id),
        },
        // It only wanted to tell us something, and there is nothing we need.
        (Ok(_), None) => StatusCode::ACCEPTED.into_response(),
        (Err(no), _) => no.send(id),
    }
}

/// Finds out who is calling. A browser's cookie never counts here, and a key only
/// works at its own address.
async fn enter(door: &Door, avatar: Option<&str>, parts: &Parts) -> Result<(Caller, Me), Refusal> {
    // The door looks at what was sent first, and at a cookie only without it.
    if !parts.headers.contains_key(header::AUTHORIZATION) {
        return Err(Refusal::signed_out("Connect with a key first."));
    }
    let caller = door.enter(parts, None).await.map_err(Fail::into_error)?;
    let me = nbk_core::ask(&*door.core, &caller, GetMe {}).await?;
    let kind = me.through.as_ref().map(|through| through.kind);
    if !matches!(kind, Some(ConnectionKind::Ai | ConnectionKind::Key)) {
        let why =
            "This key belongs to a browser or an app. Connect an AI on the page of your account.";
        return Err(Refusal::signed_out(why));
    }
    let user = &me.user;
    let here = match avatar {
        None => !user.avatar,
        Some(name) => {
            let named = name.eq_ignore_ascii_case(&user.handle) || name == user.id.as_str();
            user.avatar && named
        }
    };
    if !here {
        let place = match user.avatar {
            true => format!("/mcp/{}", user.handle),
            false => "/mcp".into(),
        };
        let why = format!("This key belongs to {}, and works at {place}.", user.name);
        return Err(Refusal::signed_out(&why));
    }
    Ok((caller, me))
}

/// What a program asks for.
struct Message {
    method: String,
    params: Map<String, Value>,
    /// Whether it carries everything along, as programs do since 2026-07-28.
    modern: bool,
}

impl Message {
    fn read(mut message: Map<String, Value>, headers: &HeaderMap) -> Result<Self, Refusal> {
        let Some(Value::String(method)) = message.remove("method") else {
            return Err(Refusal::bad(-32600, "The message has no method."));
        };
        let params = match message.remove("params") {
            Some(Value::Object(params)) => params,
            None => Map::new(),
            Some(_) => return Err(Refusal::bad(-32602, "`params` must be an object.")),
        };
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let beside = params.get("_meta");
        let beside = |name: &str| beside?.get(format!("{OURS}{name}"));
        let said = beside("protocolVersion").and_then(Value::as_str);
        let version = header("mcp-protocol-version");
        let modern = said.is_some() || version.is_some_and(|version| !OLDER.contains(&version));
        if modern {
            let Some(version) = version else {
                return Err(Refusal::mismatch(
                    "The header MCP-Protocol-Version is missing.",
                ));
            };
            let missing =
                |name: &str| Refusal::bad(-32602, format!("`_meta` has no {OURS}{name}."));
            if said.is_some_and(|said| said != version) {
                let why =
                    "The header MCP-Protocol-Version and the message name different versions.";
                return Err(Refusal::mismatch(why));
            }
            if version != NEWEST {
                return Err(Refusal::version(version));
            }
            said.ok_or_else(|| missing("protocolVersion"))?;
            if !beside("clientCapabilities").is_some_and(Value::is_object) {
                return Err(missing("clientCapabilities"));
            }
            same("Mcp-Method", header("mcp-method"), &method)?;
            if let ("tools/call", Some(Value::String(name))) = (&*method, params.get("name")) {
                same("Mcp-Name", header("mcp-name"), name)?;
            }
        }
        Ok(Self {
            method,
            params,
            modern,
        })
    }

    async fn answer(self, door: &Door, caller: &Caller, me: &Me) -> Result<Value, Refusal> {
        let mut result = match (&*self.method, self.modern) {
            ("server/discover", true) => json!({
                "supportedVersions": [NEWEST],
                "capabilities": { "tools": {} },
                "instructions": words::instructions(me),
                "ttlMs": KEEP,
                "cacheScope": "private",
            }),
            ("initialize", false) => {
                let asked = self.params.get("protocolVersion").and_then(Value::as_str);
                let known = OLDER.into_iter().find(|version| Some(*version) == asked);
                json!({
                    "protocolVersion": known.unwrap_or(OLDER[0]),
                    "capabilities": { "tools": {} },
                    "serverInfo": server(),
                    "instructions": words::instructions(me),
                })
            }
            ("ping", false) => json!({}),
            ("tools/list", true) => json!({
                "tools": tools::list(),
                "ttlMs": KEEP,
                "cacheScope": "public",
            }),
            ("tools/list", false) => json!({ "tools": tools::list() }),
            ("tools/call", _) => self.call(door, caller, me).await?,
            (method, modern) => {
                // Programs from before know no other status for this.
                let status = match modern {
                    true => StatusCode::NOT_FOUND,
                    false => StatusCode::OK,
                };
                let why = format!("Method not found: {method}");
                return Err(Refusal::new(status, -32601, why));
            }
        };
        if self.modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({ format!("{OURS}serverInfo"): server() });
        }
        Ok(result)
    }

    async fn call(&self, door: &Door, caller: &Caller, me: &Me) -> Result<Value, Refusal> {
        let name = self.params.get("name").and_then(Value::as_str);
        let tool = name.and_then(tools::find).ok_or_else(|| {
            let why = format!("Unknown tool: {}", name.unwrap_or("without a name"));
            Refusal::bad(-32602, why)
        })?;
        let input = match self.params.get("arguments") {
            Some(Value::Object(input)) => input.clone(),
            None | Some(Value::Null) => Map::new(),
            Some(_) => return Err(Refusal::bad(-32602, "`arguments` must be an object.")),
        };
        match tool.call(door, caller, me, input).await {
            Ok(content) => Ok(json!({ "content": content })),
            Err(tools::Wrong { error, .. }) if is_out(&error) => Err(error.into()),
            // Anything else is for the AI. It can do something about it.
            Err(wrong) => {
                let text = words::what_now(&wrong, me);
                let content = [json!({ "type": "text", "text": text })];
                Ok(json!({ "content": content, "isError": true }))
            }
        }
    }
}

/// What this server calls itself.
fn server() -> Value {
    json!({
        "name": "node.black",
        "title": "node.black",
        "version": env!("CARGO_PKG_VERSION"),
    })
}

/// Whether a header says the same as the message. Something between us and the
/// program may have decided by the header.
fn same(name: &str, header: Option<&str>, value: &str) -> Result<(), Refusal> {
    let Some(header) = header else {
        return Err(Refusal::mismatch(format!("The header {name} is missing.")));
    };
    let packed = header.strip_prefix("=?base64?");
    let packed = packed.and_then(|packed| packed.strip_suffix("?="));
    let same = match packed {
        Some(packed) => base64::engine::general_purpose::STANDARD
            .decode(packed)
            .is_ok_and(|header| header == value.as_bytes()),
        None => header == value,
    };
    match same {
        true => Ok(()),
        false => Err(Refusal::mismatch(format!(
            "The header {name} says something else than the message."
        ))),
    }
}
