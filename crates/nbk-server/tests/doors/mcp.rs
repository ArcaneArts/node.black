//! The protocol that AIs use, spoken by hand: how it is now, how it was, and
//! wrong. `crates/nbk-cli/tests/mcp.rs` does it with a real client.

use crate::client::{Client, Got, Server};
use nbk_core::ConnectionKind;
use serde_json::{Value, json};

const NEWEST: &str = "2026-07-28";

fn ai<'a>(server: &'a Server, handle: &str) -> Client<'a> {
    let key = server.core.key(handle, ConnectionKind::Mcp);
    let client = server.stranger();
    client.with("authorization", &format!("Bearer {key}"))
}

/// A message as it has to be now.
fn message(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": NEWEST,
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
}

/// Sends it with the headers that belong to it.
async fn ask(client: &Client<'_>, path: &str, method: &str, params: Value) -> Got {
    let name = params["name"].as_str().unwrap_or_default().to_owned();
    let client = client.with("mcp-protocol-version", NEWEST);
    let mut client = client.with("mcp-method", method);
    if method == "tools/call" {
        client = client.with("mcp-name", &name);
    }
    client.post(path, message(method, params)).await
}

async fn tool(client: &Client<'_>, path: &str, name: &str, input: Value) -> Value {
    let params = json!({"name": name, "arguments": input});
    let got = ask(client, path, "tools/call", params).await.ok().json();
    assert_eq!(
        (&got["id"], &got["result"]["resultType"]),
        (&json!(7), &json!("complete"))
    );
    got["result"].clone()
}

#[tokio::test]
async fn every_message_stands_alone() {
    let server = Server::start().await;
    let sam = ai(&server, "sam");
    let got = ask(&sam, "/mcp", "server/discover", json!({}))
        .await
        .ok()
        .json();
    let result = &got["result"];
    assert_eq!(result["supportedVersions"], json!([NEWEST]));
    assert_eq!(result["capabilities"], json!({"tools": {}}));
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "node.black"
    );
    let got = ask(&sam, "/mcp", "tools/list", json!({})).await.ok().json();
    let tools = got["result"]["tools"].as_array().expect("a list");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names.len(), 10, "{names:?}");
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        assert!(
            tool["description"].as_str().is_some_and(|it| it.len() > 20),
            "{tool}"
        );
    }

    let read = tool(
        &sam,
        "/mcp",
        "node_read",
        json!({"ref": "/projects/README.md"}),
    )
    .await;
    assert_eq!(read["content"][1]["text"], "# Launch\n");
    let list = tool(&sam, "/mcp", "node_list", json!({"ref": "/projects"})).await;
    let list = list["content"][0]["text"]
        .as_str()
        .expect("text")
        .to_owned();
    assert!(list.contains(r#""path":"/projects/README.md""#), "{list}");
    // Nothing that only a program could use.
    assert!(!list.contains("hash") && !list.contains("null"), "{list}");
}

#[tokio::test]
async fn an_ai_hears_what_to_do_about_a_mistake() {
    let server = Server::start().await;
    let sam = ai(&server, "sam");
    let readme = "/projects/README.md";
    for (name, input, hint) in [
        (
            "node_read",
            json!({"ref": "/projects/nothing"}),
            "node_list",
        ),
        ("node_read", json!({}), "ref"),
        (
            "node_read",
            json!({"ref": readme, "colour": "red"}),
            "colour",
        ),
        (
            "node_edit",
            json!({"ref": readme, "old": "Lunch", "new": ""}),
            "Read it again",
        ),
        (
            "node_edit",
            json!({"ref": readme, "old": "n", "new": "", "x": 1}),
            "x",
        ),
        (
            "node_create",
            json!({"in": "/projects", "name": "README.md"}),
            "`rename`",
        ),
        ("node_do", json!({"operation": "fly"}), "fly"),
        (
            "node_do",
            json!({"operation": "move", "input": {"ref": readme, "up": 1}}),
            "`input`: {",
        ),
        (
            "node_search",
            json!({"text": "a", "from": "yesterday"}),
            "2026-12-24T09:00:00+01:00",
        ),
    ] {
        let got = tool(&sam, "/mcp", name, input.clone()).await;
        assert_eq!(got["isError"], true, "{name} {input}: {got}");
        let text = got["content"][0]["text"].as_str().expect("text");
        assert!(text.contains(hint), "{name} {input}: {text}");
    }
    let twice = json!({"ref": readme, "old": "\n", "new": "\n\n"});
    tool(&sam, "/mcp", "node_edit", twice.clone()).await;
    let got = tool(&sam, "/mcp", "node_edit", twice).await;
    assert!(got.to_string().contains("2 times"), "{got}");
    // A tool that does not exist is a mistake of the program.
    let got = ask(&sam, "/mcp", "tools/call", json!({"name": "rm"})).await;
    assert_eq!(
        (got.status.as_u16(), &got.json()["error"]["code"]),
        (400, &json!(-32602))
    );
}

#[tokio::test]
async fn the_key_says_who_it_is_and_there_is_one_address() {
    let server = Server::start().await;
    let (sam, claude) = (ai(&server, "sam"), ai(&server, "claude"));
    let mut browser = server.browser();
    let (got, _) = crate::client::come_in(&browser, "invite-sam", None).await;
    browser.take_cookies(&got);
    let device = server.core.key("sam", ConnectionKind::Device);
    let device = server
        .stranger()
        .with("authorization", &format!("Bearer {device}"));
    let script = server.core.key("sam", ConnectionKind::Key);
    let script = server
        .stranger()
        .with("authorization", &format!("Bearer {script}"));
    let evil = sam.with("origin", "https://evil.example");
    for (who, client, path, status) in [
        ("Sam's AI", &sam, "/mcp", 200),
        ("Claude", &claude, "/mcp", 200),
        ("the address from before", &claude, "/mcp/claude", 404),
        ("another one from before", &sam, "/mcp/claude", 404),
        (
            "nobody at one from before",
            &server.stranger(),
            "/mcp/sam",
            404,
        ),
        ("a key for a script", &script, "/mcp", 401),
        ("nobody", &server.stranger(), "/mcp", 401),
        ("a browser with a cookie", &browser, "/mcp", 401),
        ("an app of ours", &device, "/mcp", 401),
        ("a page of another site", &evil, "/mcp", 403),
    ] {
        let got = ask(client, path, "server/discover", json!({})).await;
        assert_eq!(got.status.as_u16(), status, "{who}");
        if status == 401 {
            assert!(
                got.header("www-authenticate").starts_with("Bearer"),
                "{who}"
            );
        }
    }
}

#[tokio::test]
async fn what_does_not_fit_together_is_refused() {
    let server = Server::start().await;
    let sam = ai(&server, "sam");
    let now = sam.with("mcp-protocol-version", NEWEST);
    let list = now.with("mcp-method", "tools/list");
    let call = now.with("mcp-method", "tools/call");
    let read = json!({"name": "node_read", "arguments": {"ref": "/"}});
    let mut other = message("tools/list", json!({}));
    other["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2031-01-01");
    let future = list.with("mcp-protocol-version", "2031-01-01");
    let mut bare = message("tools/list", json!({}));
    bare["params"]["_meta"] = json!({"io.modelcontextprotocol/protocolVersion": NEWEST});
    // `node_read`, in the way for names that do not fit in a header.
    let packed = call.with("mcp-name", "=?base64?bm9kZV9yZWFk?=");
    for (what, client, body, status, code) in [
        (
            "no header with the version",
            &sam,
            message("tools/list", json!({})),
            400,
            -32020,
        ),
        (
            "no header with the method",
            &now,
            message("tools/list", json!({})),
            400,
            -32020,
        ),
        (
            "another method",
            &call,
            message("tools/list", json!({})),
            400,
            -32020,
        ),
        (
            "no header with the name",
            &call,
            message("tools/call", read.clone()),
            400,
            -32020,
        ),
        (
            "another name",
            &call.with("mcp-name", "node_list"),
            message("tools/call", read.clone()),
            400,
            -32020,
        ),
        ("two versions", &list, other.clone(), 400, -32020),
        ("a version from the future", &future, other, 400, -32022),
        ("nothing about the client", &list, bare, 400, -32602),
        (
            "no metadata",
            &list,
            json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}),
            400,
            -32602,
        ),
        (
            "a method nobody knows",
            &now.with("mcp-method", "x"),
            message("x", json!({})),
            404,
            -32601,
        ),
        (
            "several at once",
            &list,
            json!([message("tools/list", json!({}))]),
            400,
            -32600,
        ),
        (
            "no method",
            &list,
            json!({"jsonrpc": "2.0", "id": 7}),
            400,
            -32600,
        ),
    ] {
        let got = client.post("/mcp", body).await;
        let error = &got.json()["error"];
        assert_eq!(
            (got.status.as_u16(), &error["code"]),
            (status, &json!(code)),
            "{what}: {error}"
        );
        if code == -32022 {
            assert_eq!(error["data"]["supported"][0], NEWEST);
        }
    }
    let got = packed
        .post("/mcp", message("tools/call", read))
        .await
        .ok()
        .json();
    assert_eq!(got["result"]["isError"], true, "a folder has no text");
    let got = list.send("POST", "/mcp", "{").await;
    assert_eq!(got.json()["error"]["code"], -32700);
    for method in ["GET", "DELETE"] {
        assert_eq!(
            sam.send(method, "/mcp", "").await.status.as_u16(),
            405,
            "{method}"
        );
    }
    // Something it only wanted to say.
    let mut told = message("notifications/x", json!({}));
    told.as_object_mut().expect("a message").remove("id");
    let got = now
        .with("mcp-method", "notifications/x")
        .post("/mcp", told)
        .await;
    assert_eq!((got.status.as_u16(), got.body.len()), (202, 0));
}

#[tokio::test]
async fn programs_from_before_are_answered_too() {
    let server = Server::start().await;
    let sam = ai(&server, "sam");
    let send = async |client: &Client<'_>, id: Value, method: &str, params: Value| {
        let mut body = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if !id.is_null() {
            body["id"] = id;
        }
        client.post("/mcp", body).await
    };
    for (asked, given) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let hello = json!({"protocolVersion": asked, "capabilities": {}, "clientInfo": {"name": "a", "version": "1"}});
        let got = send(&sam, json!("a"), "initialize", hello).await.ok();
        assert_eq!(got.header("mcp-session-id"), "", "nothing to remember");
        let got = got.json();
        assert_eq!(
            (&got["id"], &got["result"]["protocolVersion"]),
            (&json!("a"), &json!(given))
        );
        assert!(got["result"].get("resultType").is_none());
    }
    let old = sam.with("mcp-protocol-version", "2025-06-18");
    let got = send(&old, Value::Null, "notifications/initialized", json!({})).await;
    assert_eq!(got.status.as_u16(), 202);
    let got = send(&old, json!(1), "tools/list", json!({}))
        .await
        .ok()
        .json();
    assert_eq!(got["result"]["tools"].as_array().map(Vec::len), Some(10));
    let read = json!({"name": "node_read", "arguments": {"ref": "/projects/README.md"}});
    let got = send(&old, json!(2), "tools/call", read).await.ok().json();
    assert_eq!(got["result"]["content"][1]["text"], "# Launch\n");
    assert_eq!(
        send(&old, json!(3), "ping", json!({})).await.ok().json()["result"],
        json!({})
    );
    let got = send(&old, json!(4), "resources/list", json!({}))
        .await
        .ok()
        .json();
    assert_eq!(got["error"]["code"], -32601);
}

/// A message with millions of tiny values is refused before it is read, the
/// same cap the operation path uses. An AI still has to be let in first.
#[tokio::test]
async fn a_value_bomb_is_refused_before_it_is_read() {
    let server = Server::start().await;
    let ai = ai(&server, "claude");
    // Under the 16 MB size cap, but far past the value limit.
    let bomb = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"node_list","x":[{}0]}}}}"#,
        "0,".repeat(300_000)
    );
    let got = ai.send("POST", "/mcp", bomb).await;
    assert_eq!(got.status.as_u16(), 400, "{got:?}");
    let message = got.json()["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(message.contains("values"), "{message}");
    // A stranger with no key is still turned away before any of this.
    let no_key = server.stranger();
    let huge = format!(r#"{{"x":[{}0]}}"#, "0,".repeat(300_000));
    assert_eq!(no_key.send("POST", "/mcp", huge).await.status.as_u16(), 401);
}
