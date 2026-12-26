//! An AI program that has no key gets one through the browser, and whoever wants
//! to get in between does not.

use crate::client::{Client, Got, Server};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

const BACK: &str = "https://ai.example/back";
const VERIFIER: &str = "a-long-secret-that-only-the-program-knows-0123456789";

/// A program that wants in, and says no more than it has to.
struct Program {
    id: String,
    back: String,
}

fn challenge() -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER))
}

fn form(values: &[(&str, &str)]) -> String {
    let mut out = url::form_urlencoded::Serializer::new(String::new());
    out.extend_pairs(values);
    out.finish()
}

impl Program {
    async fn register(server: &Server, back: &[&str]) -> Self {
        let said = json!({"client_name": "Claude", "redirect_uris": back});
        let got = server.stranger().post("/auth/register", said).await;
        assert_eq!(got.status.as_u16(), 201);
        let id = got.json()["client_id"].as_str().expect("an ID").to_owned();
        let back = back[0].to_owned();
        Self { id, back }
    }

    /// Where it sends the person, with something changed.
    fn ask(&self, change: &[(&str, &str)]) -> String {
        let challenge = challenge();
        let mut values = vec![
            ("response_type", "code"),
            ("client_id", self.id.as_str()),
            ("redirect_uri", self.back.as_str()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", "a b&c"),
        ];
        for (name, value) in change {
            values.retain(|(known, _)| known != name);
            if !value.is_empty() {
                values.push((name, value));
            }
        }
        format!("/auth/authorize?{}", form(&values))
    }

    /// Trades a code for a key, with something changed.
    async fn trade(&self, server: &Server, code: &str, change: &[(&str, &str)]) -> Got {
        let mut values = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", self.id.as_str()),
            ("redirect_uri", self.back.as_str()),
            ("code_verifier", VERIFIER),
        ];
        for (name, value) in change {
            values.retain(|(known, _)| known != name);
            values.push((name, value));
        }
        let form = form(&values);
        server.stranger().send("POST", "/auth/token", form).await
    }
}

/// Sam in a browser, signed in a moment ago.
async fn sam(server: &Server) -> Client<'_> {
    let mut browser = server.browser();
    let (got, _) = crate::client::come_in(&browser, "invite-sam", None).await;
    browser.take_cookies(&got);
    browser
}

/// The request that a page is opened with.
async fn request(client: &Client<'_>, ask: &str) -> String {
    let got = client.get(ask).await;
    assert_eq!(got.status.as_u16(), 303, "{got:?}");
    let to = got.header("location").to_owned();
    to.strip_prefix("/connect?request=").expect(&to).to_owned()
}

/// Says yes, and gives where the browser goes then.
async fn yes(browser: &Client<'_>, id: &str) -> Url {
    let answer = json!({"id": id, "yes": true});
    let got = browser.post("/auth/connect_answer", answer).await.ok();
    Url::parse(got.json()["go"].as_str().expect("an address")).expect("an address")
}

fn value(url: &Url, name: &str) -> Option<String> {
    let mut all = url.query_pairs();
    all.find(|(known, _)| known == name)
        .map(|(_, value)| value.into_owned())
}

#[tokio::test]
async fn a_program_finds_its_own_way_in() {
    let server = Server::start().await;
    let here = server.origin();
    // It only knows the address, and is told where to go from there.
    let got = server.stranger().post("/mcp", json!({})).await;
    assert_eq!(got.status.as_u16(), 401);
    let how = got.header("www-authenticate");
    let page =
        format!(r#"Bearer resource_metadata="{here}/.well-known/oauth-protected-resource/mcp""#);
    assert_eq!(how, page);
    let about = "/.well-known/oauth-protected-resource/mcp";
    let about = server.stranger().get(about).await.ok().json();
    assert_eq!(about["resource"], format!("{here}/mcp"));
    assert_eq!(about["authorization_servers"], json!([here]));
    let about = "/.well-known/oauth-authorization-server";
    let about = server.stranger().get(about).await.ok().json();
    assert_eq!(about["issuer"], here);
    assert_eq!(about["code_challenge_methods_supported"], json!(["S256"]));

    let program = Program::register(&server, &[BACK]).await;
    let sam = sam(&server).await;
    let id = request(&sam, &program.ask(&[("resource", &format!("{here}/mcp"))])).await;
    let ask = json!({"id": id});
    // Somebody who is not signed in learns nothing, not even whether it is there.
    let got = server
        .browser()
        .post("/auth/connect_request", ask.clone())
        .await;
    assert_eq!(got.error(), "signed_out");
    let got = sam.post("/auth/connect_request", ask).await.ok().json();
    let want = json!({"kind": "mcp", "app": "Claude", "goes_to": "ai.example"});
    assert_eq!(got, want);

    let go = yes(&sam, &id).await;
    assert!(go.as_str().starts_with(BACK), "{go}");
    assert_eq!(value(&go, "state").as_deref(), Some("a b&c"));
    assert_eq!(value(&go, "iss"), Some(here));
    let code = value(&go, "code").expect("a code");
    let got = program.trade(&server, &code, &[]).await.ok();
    assert_eq!(got.header("cache-control"), "no-store");
    let got = got.json();
    assert_eq!(got["token_type"], "Bearer");
    let key = got["access_token"].as_str().expect("a key");

    let ai = server
        .stranger()
        .with("authorization", &format!("Bearer {key}"));
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let got = ai.post("/mcp", hello).await.ok().json();
    assert!(got["result"]["instructions"].to_string().contains("Sam"));
    // It is on the list of what is connected, and can be cut off there.
    let all = sam.post("/v1/connections", json!({})).await.ok().json();
    let all = all.as_array().expect("a list").iter();
    let own: Vec<&Value> = all.filter(|one| one["kind"] == "mcp").collect();
    assert_eq!((own.len(), &own[0]["name"]), (1, &json!("Claude")));

    // A code works once, and so does the question.
    let again = program.trade(&server, &code, &[]).await;
    assert_eq!(again.json()["error"], "invalid_grant");
    let answer = json!({"id": id, "yes": true});
    let got = sam.post("/auth/connect_answer", answer).await;
    assert_eq!(got.error(), "refused");
}

/// Whoever says yes picks the avatar that the program becomes. It has to be one
/// they look after, and a program cannot ask for less, or for another.
#[tokio::test]
async fn a_person_picks_the_avatar() {
    let server = Server::start().await;
    let program = Program::register(&server, &[BACK]).await;
    let sam = sam(&server).await;
    // Dana signs in to theirs, so that one answers to nobody else.
    crate::client::come_in(&server.browser(), "invite-dana", None).await;
    let id = request(&sam, &program.ask(&[])).await;
    for (what, answer, error) in [
        (
            "Dana's",
            json!({"id": id, "yes": true, "avatar": "dana"}),
            "no_access",
        ),
        (
            "nobody's",
            json!({"id": id, "yes": true, "avatar": "nobody"}),
            "not_found",
        ),
        (
            "with a limit",
            json!({"id": id, "yes": true, "level": "read"}),
            "bad_input",
        ),
    ] {
        let got = sam.post("/auth/connect_answer", answer).await;
        assert_eq!(got.error(), error, "{what}");
    }
    // After a wrong pick they can pick again.
    let answer = json!({"id": id, "yes": true, "avatar": "claude", "name": "The one at work"});
    let got = sam.post("/auth/connect_answer", answer).await.ok().json();
    let go = Url::parse(got["go"].as_str().expect("an address")).expect("an address");
    let code = value(&go, "code").expect("a code");
    let got = program.trade(&server, &code, &[]).await.ok().json();
    let key = format!("Bearer {}", got["access_token"].as_str().expect("a key"));
    let ai = server.stranger().with("authorization", &key);
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let got = ai.post("/mcp", hello).await.ok().json();
    let about = got["result"]["instructions"].to_string();
    assert!(
        about.contains("Claude") && !about.contains("Sam"),
        "{about}"
    );
}

#[tokio::test]
async fn no_is_an_answer() {
    let server = Server::start().await;
    let program = Program::register(&server, &[BACK]).await;
    let sam = sam(&server).await;
    let id = request(&sam, &program.ask(&[])).await;
    let answer = json!({"id": id, "yes": false});
    let got = sam.post("/auth/connect_answer", answer).await.ok().json();
    let go = Url::parse(got["go"].as_str().expect("an address")).expect("an address");
    assert_eq!(value(&go, "error").as_deref(), Some("access_denied"));
    assert_eq!(value(&go, "code"), None);
    let all = sam.post("/v1/connections", json!({})).await.ok().json();
    assert!(!all.to_string().contains(r#""kind":"mcp""#));
}

#[tokio::test]
async fn whoever_is_in_between_gets_no_key() {
    let server = Server::start().await;
    let program = Program::register(&server, &[BACK]).await;
    let other = Program::register(&server, &["https://evil.example/back"]).await;
    let sam = sam(&server).await;
    for (what, change) in [
        (
            "somebody who only has the code",
            vec![("code_verifier", "a guess")],
        ),
        ("another program", vec![("client_id", other.id.as_str())]),
        ("another place", vec![("redirect_uri", other.back.as_str())]),
        (
            "for another address",
            vec![("resource", "https://evil.example/mcp")],
        ),
    ] {
        let id = request(&sam, &program.ask(&[])).await;
        let code = value(&yes(&sam, &id).await, "code").expect("a code");
        let got = program.trade(&server, &code, &change).await;
        assert_eq!(got.status.as_u16(), 400, "{what}");
        assert_eq!(got.json()["error"], "invalid_grant", "{what}");
        // And it is gone for everybody then.
        let got = program.trade(&server, &code, &[]).await;
        assert_eq!(got.json()["error"], "invalid_grant", "{what}");
    }

    // It says one name and one place, and sends people to another.
    let id = request(&sam, &program.ask(&[("redirect_uri", &other.back)])).await;
    let ask = json!({"id": id});
    assert_eq!(
        sam.post("/auth/connect_request", ask).await.error(),
        "refused"
    );
    let answer = json!({"id": id, "yes": true});
    assert_eq!(
        sam.post("/auth/connect_answer", answer).await.error(),
        "refused"
    );

    // A page of another site cannot say yes for Sam, and neither can an AI.
    let id = request(&sam, &program.ask(&[])).await;
    let answer = json!({"id": id, "yes": true});
    let evil = sam.with("origin", "https://evil.example");
    let got = evil.post("/auth/connect_answer", answer.clone()).await;
    assert_eq!(got.status.as_u16(), 403);
    let got = server
        .program("sam")
        .post("/auth/connect_answer", answer.clone())
        .await;
    assert_eq!(got.status.as_u16(), 403);
    assert_eq!(
        server
            .browser()
            .post("/auth/connect_answer", answer)
            .await
            .error(),
        "signed_out"
    );
}

#[tokio::test]
async fn a_request_that_makes_no_sense_goes_nowhere() {
    let server = Server::start().await;
    let program = Program::register(&server, &[BACK]).await;
    let stranger = server.stranger();
    for (what, change) in [
        ("no proof", vec![("code_challenge", "")]),
        (
            "a proof that can be read",
            vec![("code_challenge_method", "plain")],
        ),
        ("a key at once", vec![("response_type", "token")]),
        ("nobody", vec![("client_id", "")]),
        ("no place", vec![("redirect_uri", "")]),
        (
            "a script",
            vec![("redirect_uri", "javascript://x/%0aalert(1)")],
        ),
        (
            "a place anybody can listen",
            vec![("redirect_uri", "http://ai.example/back")],
        ),
        (
            "another server",
            vec![("resource", "https://evil.example/mcp")],
        ),
        (
            "an address from before, for one avatar",
            vec![("resource", "http://127.0.0.1/mcp/claude")],
        ),
        (
            "no way in for an AI",
            vec![("resource", "http://127.0.0.1/v1/list")],
        ),
    ] {
        let got = stranger.get(&program.ask(&change)).await;
        assert_eq!(got.status.as_u16(), 400, "{what}");
        assert!(
            got.header("content-type").starts_with("text/plain"),
            "{what}"
        );
        assert_eq!(got.header("location"), "", "{what}");
    }
    for back in [
        "javascript:alert(1)",
        "http://ai.example/",
        "data:text/html,x",
        "file:///etc",
    ] {
        let said = json!({"client_name": "x", "redirect_uris": [back]});
        let got = stranger.post("/auth/register", said).await;
        assert_eq!(got.json()["error"], "invalid_client_metadata", "{back}");
    }
    let got = stranger
        .post("/auth/token", json!({"grant_type": "password"}))
        .await;
    assert_eq!(got.json()["error"], "unsupported_grant_type");
}

#[tokio::test]
async fn a_program_on_this_computer_may_use_any_port() {
    let server = Server::start().await;
    let known = [
        "http://127.0.0.1/back",
        "http://localhost:3000/back",
        "cursor://app.editor/oauth",
    ];
    let program = Program::register(&server, &known).await;
    let sam = sam(&server).await;
    for (back, fine) in [
        ("http://127.0.0.1:51234/back", true),
        ("http://localhost:9/back", true),
        ("cursor://app.editor/oauth", true),
        ("http://127.0.0.1:51234/other", false),
        ("cursor://app.evil/oauth", false),
    ] {
        let id = request(&sam, &program.ask(&[("redirect_uri", back)])).await;
        let got = sam.post("/auth/connect_request", json!({"id": id})).await;
        assert_eq!(got.status.is_success(), fine, "{back}");
        if fine {
            // The page says that it stays on this computer.
            assert_eq!(got.json()["goes_to"], Value::Null, "{back}");
        }
    }
}

#[tokio::test]
async fn an_app_of_ours_signs_somebody_in() {
    let server = Server::start().await;
    let sam = sam(&server).await;
    let ask = |back: &str| {
        let challenge = challenge();
        let values = [
            ("app", "Sam's phone"),
            ("back", back),
            ("challenge", &challenge),
            ("state", "7"),
        ];
        format!("/auth/app?{}", form(&values))
    };
    let yes = async |id: &str| {
        let answer = json!({"id": id, "yes": true});
        let got = sam.post("/auth/connect_answer", answer).await.ok();
        Url::parse(got.json()["go"].as_str().expect("an address")).expect("an address")
    };
    let trade = async |url: &Url, verifier: &str| {
        let code = value(url, "code").expect("a code");
        let trade = json!({"code": code, "verifier": verifier});
        server.stranger().post("/auth/app_key", trade).await
    };
    for back in ["nbk://signed-in", "http://127.0.0.1:50123/done"] {
        let id = request(&sam, &ask(back)).await;
        let got = sam.post("/auth/connect_request", json!({"id": id})).await;
        let got = got.ok().json();
        let want = json!({"kind": "device", "app": "Sam's phone", "goes_to": null});
        assert_eq!(got, want);
        let go = yes(&id).await;
        assert!(go.as_str().starts_with(&format!("{back}?code=")), "{go}");
        assert_eq!(value(&go, "state").as_deref(), Some("7"));
        let got = trade(&go, VERIFIER).await.ok().json();
        assert_eq!(got["user"]["name"], "Sam");
        let key = got["key"].as_str().expect("a key");
        let app = server
            .stranger()
            .with("authorization", &format!("Bearer {key}"));
        let me = app.get("/v1/me").await.ok().json();
        assert_eq!(me["through"]["kind"], "device");
        assert_eq!(trade(&go, VERIFIER).await.error(), "refused");
    }
    // Somebody who only saw the code gets nothing, and an AI cannot use this way
    // to get more than an AI may have.
    let id = request(&sam, &ask("nbk://signed-in")).await;
    assert_eq!(trade(&yes(&id).await, "a guess").await.error(), "refused");
    let program = Program::register(&server, &[BACK]).await;
    let id = request(&sam, &program.ask(&[])).await;
    assert_eq!(trade(&yes(&id).await, VERIFIER).await.error(), "refused");

    for back in [
        "https://evil.example/signed-in",
        "evil://signed-in",
        "nbk://elsewhere",
        "nbk://signed-in/further",
        "http://192.168.1.5:80/",
        "http://127.0.0.1.evil.example:81/",
    ] {
        let got = server.stranger().get(&ask(back)).await;
        assert_eq!(got.status.as_u16(), 400, "{back}");
    }
}
