//! Connections to other servers, on the real tree: which ones a node may reach,
//! and where its secrets go. How the connections themselves work is tested in
//! `nbk-reach`.

use crate::attack::send;
use crate::stage::Stage;
use nbk_core::{Core, Error, Level, Op, Request};
use nbk_driver::{
    ActionDef, Ask, Body, CONTRACT, Call, Cx, Driver, FieldDef, Fields, Holds, Kind, Manifest,
    Outcome, Record, RecordDef, Result, Server, Tls, Value, async_trait, json,
};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// Knows one server, and a password for it.
pub struct Phones;

fn text(input: &Fields, field: &str) -> String {
    let text = input.get(field).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

/// Says the password, and gives what the server says to it.
async fn sign_in(cx: &Cx, host: &str, port: u16) -> Result<String> {
    let to = Server {
        host: host.into(),
        port,
        tls: Tls::Never,
    };
    let wrong = |e: std::io::Error| nbk_driver::Error::bad_input("host", e.to_string());
    let password = cx.secret("password").await?.unwrap_or_default();
    let mut wire = cx.connect(&to).await?;
    let line = format!("LOGIN sam {password}\r\n");
    wire.write_all(line.as_bytes()).await.map_err(wrong)?;
    wire.flush().await.map_err(wrong)?;
    let mut said = String::new();
    let mut lines = BufReader::new(wire);
    lines.read_line(&mut said).await.map_err(wrong)?;
    Ok(said.trim().to_owned())
}

#[async_trait]
impl Driver for Phones {
    fn manifest(&self) -> Manifest {
        let field = |name: &str, holds| FieldDef::new(name, name, holds);
        let place = || vec![field("host", Holds::Text), field("port", Holds::Number)];
        let password = field("password", Holds::Secret);
        Manifest {
            id: "phones".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![RecordDef::new("line", vec![field("text", Holds::Text)])],
                actions: vec![
                    ActionDef::new("connect", "Connect")
                        .needs(Level::Admin)
                        .input([place(), vec![password.clone()]].concat()),
                    ActionDef::new("type", "Type")
                        .needs(Level::Admin)
                        .input(vec![password]),
                    ActionDef::new("again", "Sign in again").input(place()),
                    ActionDef::new("get", "Get").input(vec![
                        field("address", Holds::Text),
                        field("public", Holds::Bool),
                    ]),
                    ActionDef::new("changed", "What changed").input(vec![]),
                ],
                settings: vec![field("password", Holds::Secret), field("ring", Holds::Text)],
                ..Kind::records("phone", "Phone")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let input = &call.input;
        let port = input
            .get("port")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let port = u16::try_from(port).unwrap_or_default();
        let reply = match call.action.as_str() {
            "connect" | "again" => json!(sign_in(cx, &text(input, "host"), port).await?),
            "get" => {
                let path = match text(input, "address").as_str() {
                    "" => cx.secret("password").await?.unwrap_or_default(),
                    address => address.to_owned(),
                };
                let ask = Ask {
                    method: "GET".into(),
                    path,
                    query: String::new(),
                    headers: vec![],
                    body: Body::empty(),
                };
                let mut answer = match input.get("public") == Some(&json!(true)) {
                    true => cx.fetch_public(ask, 1000).await?,
                    false => cx.fetch(ask).await?,
                };
                let mut text = String::new();
                let read = answer.body.from.read_to_string(&mut text).await;
                read.map_err(|e| nbk_driver::Error::broken(e.to_string()))?;
                json!([answer.status, text])
            }
            "changed" => {
                let moved = cx.changed("line", 0, 10).await?;
                json!(moved.iter().map(|m| m.id.clone()).collect::<Vec<_>>())
            }
            _ => Value::Null,
        };
        let line = Record::new("line", cx.new_id()).with("text", reply.to_string());
        Ok(Outcome::default().put(line).reply(reply))
    }
}

type Heard = Arc<Mutex<Vec<String>>>;

/// Repeats the first line of everybody who connects, as a line and as a web page.
async fn server() -> (u16, Heard) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = Heard::default();
    let all = heard.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let all = all.clone();
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let line = line.trim().to_owned();
                all.lock().unwrap().push(line.clone());
                let answer = match line.starts_with("GET ") {
                    true => format!("HTTP/1.1 200 OK\r\n\r\nyou asked {line}"),
                    false => format!("you said {line}\r\n"),
                };
                let _ = stream.write_all(answer.as_bytes()).await;
            });
        }
    });
    (port, heard)
}

fn call(at: &str, action: &str, input: Value) -> Value {
    json!({ "ref": at, "action": action, "input": input })
}

async fn allow(stage: &Stage, servers: Value) {
    let ask = json!({ "servers": servers });
    let settings = stage.ok(&stage.dana, "allow_servers", ask).await;
    assert_eq!(settings["servers"], servers);
}

const PASSWORD: &str = "hunter22 of course";

#[tokio::test(flavor = "multi_thread")]
async fn a_private_server_takes_an_admin_of_everything() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let claude = stage.avatar("Claude").await;
    let (port, heard) = server().await;
    // Sam is Admin of a phone, and still cannot look around in the network.
    let new = json!({ "in": "/avatars/sam", "name": "phone", "kind": "phone" });
    let phone = stage.ok(&sam, "create", new).await["entry"]["ref"].clone();
    let phone = phone.as_str().unwrap();
    let to = |host: &str| {
        let input = json!({ "host": host, "port": port, "password": PASSWORD });
        call(phone, "connect", input)
    };
    for host in ["127.0.0.1", "localhost", "::1"] {
        let e = stage.run(&sam, "call", to(host)).await.unwrap_err();
        assert!(e.to_string().contains("private network"), "{e}");
    }
    let one = json!({ "servers": [format!("127.0.0.1:{port}")] });
    for who in [&sam, &claude] {
        let e = stage.run(who, "allow_servers", one.clone()).await;
        assert!(matches!(e, Err(Error::NoAccess { .. })), "{e:?}");
    }
    let odd = json!({ "servers": ["http://x"] });
    assert!(stage.run(&stage.dana, "allow_servers", odd).await.is_err());
    // What runs everything and is no person who is there right now does not open it.
    let ai = stage.ai(&stage.dana, None).await;
    let script = stage.key(&stage.dana, "admin", None).await;
    for who in [&ai, &script] {
        let e = stage.run(who, "allow_servers", one.clone()).await;
        assert_eq!(e, Err(Error::Prove));
    }
    allow(&stage, json!(["10.9.9.9", format!("127.0.0.1:{port}")])).await;
    stage.ok(&sam, "call", to("127.0.0.1")).await;
    assert_eq!(heard.lock().unwrap().len(), 1);
    // Others do not hear what is on the list.
    stage.share("/", "sam", "write").await;
    let settings = json!({ "ref": "/" });
    let seen = stage.ok(&sam, "get_settings", settings.clone()).await;
    assert_eq!(seen["servers"], json!([]));
    let seen = stage.ok(&stage.dana, "get_settings", settings).await;
    assert_eq!(seen["servers"].as_array().unwrap().len(), 2);
    // A stranger's address never leads there, whatever was allowed.
    let input = json!({ "address": format!("http://127.0.0.1:{port}/"), "public": true });
    let e = stage.run(&sam, "call", call(phone, "get", input)).await;
    assert!(e.unwrap_err().to_string().contains("private network"));
    allow(&stage, json!([])).await;
    assert!(stage.run(&sam, "call", to("127.0.0.1")).await.is_err());
    assert_eq!(heard.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_password_only_goes_where_it_was_given_for() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let phone = stage.make("/", "phone", "phone").await;
    stage.share(&phone, "sam", "write").await;
    let (port, heard) = server().await;
    allow(&stage, json!(["127.0.0.1", "localhost"])).await;
    let to = |action: &str, host: &str, more: Value| {
        let mut input = json!({ "host": host, "port": port });
        if let Some(password) = more.as_str() {
            input["password"] = password.into();
        }
        call(&phone, action, input)
    };
    let last = || heard.lock().unwrap().last().cloned().unwrap_or_default();
    let count = || heard.lock().unwrap().len();
    let said = stage
        .ok(
            &stage.dana,
            "call",
            to("connect", "127.0.0.1", PASSWORD.into()),
        )
        .await;
    assert_eq!(last(), format!("LOGIN sam {PASSWORD}"));
    // The server repeated it. Nobody hears it from us, nor its stand-in, which
    // somebody could write in something that goes to that server.
    assert_eq!(said["reply"], "you said LOGIN sam (hidden)");

    // Somebody with Write can use it, and cannot send it to a server of theirs.
    stage
        .ok(&sam, "call", to("again", "127.0.0.1", Value::Null))
        .await;
    assert_eq!((count(), last()), (2, format!("LOGIN sam {PASSWORD}")));
    let e = stage
        .run(&sam, "call", to("again", "localhost", Value::Null))
        .await;
    let e = e.unwrap_err().to_string();
    assert!(
        e.contains("given for 127.0.0.1, and not for localhost"),
        "{e}"
    );
    assert_eq!(count(), 2, "nothing went out");

    // It is remembered over a restart.
    let stage = stage.again();
    assert!(
        stage
            .run(&sam, "call", to("again", "localhost", Value::Null))
            .await
            .is_err()
    );
    stage
        .ok(&sam, "call", to("again", "127.0.0.1", Value::Null))
        .await;

    // A new password for the same server.
    let new = json!({ "ref": phone, "name": "password", "secret": "correct horse" });
    stage.ok(&stage.dana, "set_secret", new).await;
    stage
        .ok(&sam, "call", to("again", "127.0.0.1", Value::Null))
        .await;
    assert_eq!(last(), "LOGIN sam correct horse");
    assert!(
        stage
            .run(&sam, "call", to("again", "localhost", Value::Null))
            .await
            .is_err()
    );

    // Typed again for another one, it is for that.
    stage
        .ok(
            &stage.dana,
            "call",
            to("connect", "localhost", PASSWORD.into()),
        )
        .await;
    stage
        .ok(&sam, "call", to("again", "localhost", Value::Null))
        .await;
    assert!(
        stage
            .run(&sam, "call", to("again", "127.0.0.1", Value::Null))
            .await
            .is_err()
    );

    // One that was typed without being used belongs to the first server.
    let typed = call(&phone, "type", json!({ "password": "three words more" }));
    stage.ok(&stage.dana, "call", typed).await;
    stage
        .ok(&stage.dana, "call", to("again", "127.0.0.1", Value::Null))
        .await;
    assert_eq!(last(), "LOGIN sam three words more");
    // That counts from the very moment it goes out.
    let other = to("again", "localhost", Value::Null);
    assert!(stage.run(&sam, "call", other).await.is_err());

    // Also if two connections want to be the first.
    for n in 0..5 {
        let password = format!("number {n} of many");
        let typed = call(&phone, "type", json!({ "password": password }));
        stage.ok(&stage.dana, "call", typed).await;
        let (one, two) = tokio::join!(
            stage.run(&sam, "call", to("again", "127.0.0.1", Value::Null)),
            stage.run(&sam, "call", to("again", "localhost", Value::Null)),
        );
        assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
        let went = heard
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains(&password))
            .count();
        assert_eq!(went, 1);
    }

    // Nothing anybody can ask for has a password in it.
    for (op, input) in [
        (
            "query",
            json!({ "ref": phone, "query": { "kind": "line" } }),
        ),
        ("activity", json!({})),
        ("history", json!({ "ref": phone })),
        ("get_settings", json!({ "ref": phone })),
    ] {
        let all = stage.ok(&stage.dana, op, input).await.to_string();
        for word in ["hunter22", "correct horse", "three words", "nbk-secret"] {
            assert!(!all.contains(word), "{op}: {all}");
        }
    }
    assert_eq!(*stage.trouble.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_who_is_no_admin_brings_a_server_back_with_undo() {
    let stage = Stage::new().await;
    let claude = stage.avatar("Claude").await;
    stage.share("/", "claude", "write").await;
    allow(&stage, json!(["10.9.9.9"])).await;
    allow(&stage, json!([])).await;
    let lines = stage
        .ok(&stage.dana, "history", json!({ "ref": "/" }))
        .await;
    let undo = json!({ "changes": [lines["items"][0]["change"]] });
    let settings = json!({ "ref": "/" });
    let undone = stage.ok(&claude, "undo", undo.clone()).await;
    assert_eq!(undone["changes"], json!([]), "{undone}");
    let now = stage
        .ok(&stage.dana, "get_settings", settings.clone())
        .await;
    assert_eq!(now["servers"], json!([]));
    // An AI that runs everything does not either. It could close it.
    let ai = stage.ai(&stage.dana, None).await;
    let undone = stage.ok(&ai, "undo", undo.clone()).await;
    assert_eq!(undone["changes"], json!([]), "{undone}");
    // A person who runs everything can.
    stage.ok(&stage.dana, "undo", undo).await;
    let now = stage.ok(&stage.dana, "get_settings", settings).await;
    assert_eq!(now["servers"], json!(["10.9.9.9"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_can_be_the_secret() {
    let stage = Stage::new().await;
    let phone = stage.make("/", "phone", "phone").await;
    let (port, heard) = server().await;
    allow(&stage, json!(["127.0.0.1"])).await;
    let secret = format!("http://127.0.0.1:{port}/private-a1b2c3/basic.ics");
    let typed = call(&phone, "type", json!({ "password": secret }));
    stage.ok(&stage.dana, "call", typed).await;
    let got = stage
        .ok(&stage.dana, "call", call(&phone, "get", json!({})))
        .await;
    assert_eq!(got["reply"][0], 200);
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard, ["GET /private-a1b2c3/basic.ics HTTP/1.1"]);
    // An address somebody wrote with something to look up in it stays as it is.
    let input = json!({ "address": "nbk-secret-password-x-nbk" });
    let e = stage
        .run(&stage.dana, "call", call(&phone, "get", input))
        .await;
    assert!(e.unwrap_err().to_string().contains("not a web address"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_in_the_settings_is_not_shown_in_them() {
    let stage = Stage::new().await;
    let phone = stage.make("/", "phone", "phone").await;
    let (port, heard) = server().await;
    allow(&stage, json!(["127.0.0.1"])).await;
    let own = json!({ "password": PASSWORD, "ring": "loud" });
    let set = json!({ "ref": phone, "own": own });
    let said = stage.ok(&stage.dana, "set_settings", set).await;
    assert_eq!(said["own"], json!({ "ring": "loud" }));
    let got = stage.ok(&stage.dana, "get_settings", json!({ "ref": phone }));
    assert_eq!(got.await["own"], json!({ "ring": "loud" }));
    let again = json!({ "host": "127.0.0.1", "port": port });
    stage
        .ok(&stage.dana, "call", call(&phone, "again", again))
        .await;
    assert_eq!(heard.lock().unwrap()[0], format!("LOGIN sam {PASSWORD}"));
}

/// The answer got lost, and by the time it is asked for again, they are not an
/// Admin any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_answer_shows_no_more_than_a_new_one() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/", "sam", "admin").await;
    let allowed = json!(["10.9.9.9"]);
    let allow = json!({ "servers": allowed });
    let own = json!({ "ref": "/", "own": {} });
    let first = send(&stage, &sam, "one", "allow_servers", allow.clone()).await;
    assert_eq!(first["servers"], allowed);
    assert_eq!(
        send(&stage, &sam, "one", "allow_servers", allow.clone()).await,
        first
    );
    let set = send(&stage, &sam, "two", "set_settings", own.clone()).await;
    assert_eq!(set["servers"], allowed);

    stage.share("/", "sam", "write").await;
    let again = send(&stage, &sam, "two", "set_settings", own).await;
    assert_eq!(
        (&again["rev"], &again["servers"]),
        (&set["rev"], &json!([]))
    );
    let op = Op::parse("allow_servers", allow).unwrap();
    let id = Some("one".to_owned());
    let e = stage.tree.run(&sam, Request { op, id }).await;
    assert!(matches!(e, Err(Error::NoAccess { .. })), "{e:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_hears_which_records_changed() {
    let stage = Stage::new().await;
    let phone = stage.make("/", "phone", "phone").await;
    let ask = || call(&phone, "changed", json!({}));
    for before in 0..3 {
        let got = stage.ok(&stage.dana, "call", ask()).await;
        assert_eq!(got["reply"].as_array().unwrap().len(), before);
    }
}
