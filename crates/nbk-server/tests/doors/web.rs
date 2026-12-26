use crate::client::{Client, Server};
use nbk_server::Web;
use serde_json::json;

fn app() -> Web {
    let script = "let a = 1;\n".repeat(500);
    let files = [
        (
            "index.html",
            "<!doctype html><script src=/assets/app-1a.js></script>".to_owned(),
        ),
        ("assets/app-1a.js", script),
        ("icon.svg", "<svg/>".to_owned()),
        ("frames/applet.html", "<!doctype html><p>app".to_owned()),
    ];
    Web::new(files.map(|(name, text)| (name.to_owned(), text.into())))
}

#[tokio::test]
async fn the_app_comes_from_the_program() {
    let server = Server::with(app(), None).await;
    let anybody = server.stranger();
    // The app draws these addresses by itself.
    for path in ["/", "/projects/launch", "/invite/abc", "/index.html"] {
        let page = anybody.get(path).await.ok();
        assert_eq!(
            page.header("content-type"),
            "text/html; charset=utf-8",
            "{path}"
        );
        assert_eq!(page.header("cache-control"), "no-cache");
        let policy = page.header("content-security-policy");
        assert!(policy.contains("frame-ancestors 'none'"), "{policy}");
        assert!(
            !policy.contains("http"),
            "nothing comes from anywhere else: {policy}"
        );
        let again = anybody
            .with("if-none-match", page.header("etag"))
            .get(path)
            .await;
        assert_eq!(again.status, 304);
    }
    let script = anybody
        .with("accept-encoding", "gzip, br")
        .get("/assets/app-1a.js")
        .await
        .ok();
    assert_eq!(
        script.header("content-type"),
        "text/javascript; charset=utf-8"
    );
    assert!(script.header("cache-control").contains("immutable"));
    assert!(!script.header("content-encoding").is_empty());
    // It was compressed as a whole, once, and not again for each who asks. So
    // its length is known.
    for (takes, gets) in [
        ("gzip, deflate, br", "br"),
        ("gzip", "gzip"),
        ("br;q=0, gzip;q=0.5", "gzip"),
        ("identity", ""),
    ] {
        let ask = anybody.with("accept-encoding", takes);
        let script = ask.get("/assets/app-1a.js").await.ok();
        assert_eq!(script.header("content-encoding"), gets, "{takes}");
        let length = script.body.len().to_string();
        assert_eq!(script.header("content-length"), length, "{takes}");
        assert_eq!(script.header("vary"), "accept-encoding", "{takes}");
        assert_eq!(script.body.len() < 1000, !gets.is_empty(), "{takes}");
    }
    // An old page asks for a script that is gone. A page is not a script.
    assert_eq!(anybody.get("/assets/app-0.js").await.error(), "not_found");
    assert_eq!(anybody.get("/v1").await.status, 200, "only /v1/ is ours");
    assert_eq!(anybody.get("/v1/a/b").await.error(), "not_found");
    assert_eq!(anybody.send("POST", "/", "").await.error(), "not_found");
}

/// Code that somebody else wrote runs in these, and the browser holds it to what
/// this header says. `drivers/applet/web/tools/check.ts` tries to get out.
#[tokio::test]
async fn a_frame_can_do_nothing() {
    let server = Server::with(app(), None).await;
    let page = server.stranger().get("/frames/applet.html").await.ok();
    let policy = page.header("content-security-policy");
    assert!(
        policy.starts_with("sandbox allow-scripts allow-forms; default-src 'none';"),
        "{policy}"
    );
    assert!(policy.contains("form-action 'none'"), "{policy}");
    for open in ["allow-same-origin", "allow-top", "allow-popups"] {
        assert!(!policy.contains(open), "{policy}");
    }
    // The only `'self'` says who may show it. Nothing may be loaded from here.
    assert_eq!(policy.matches("'self'").count(), 1, "{policy}");
    assert!(policy.contains("frame-ancestors 'self'"), "{policy}");
    for wide in ["http", "data:", "*", "connect-src", "img-src", "frame-src"] {
        assert!(!policy.contains(wide), "{wide} in {policy}");
    }
    assert_eq!(page.header("referrer-policy"), "no-referrer");
    assert_eq!(page.header("x-content-type-options"), "nosniff");
    // Not the app, which has another policy.
    let gone = server.stranger().get("/frames/other.html").await;
    assert_eq!(gone.error(), "not_found");
}

#[tokio::test]
async fn a_build_without_the_app_says_so() {
    let server = Server::start().await;
    let page = server.stranger().get("/").await.ok();
    assert!(String::from_utf8_lossy(&page.body).contains("not in this build"));
}

/// The page puts on somebody's colors before it can ask who is there. So it hears that
/// together with itself, and is told as well when they are not there any more.
#[tokio::test]
async fn a_page_says_who_is_signed_in_and_when_nobody_is_any_more() {
    let server = Server::with(app(), None).await;
    let stranger = server.stranger().get("/").await.ok();
    assert!(!stranger.headers.contains_key("set-cookie"));

    let (mut sam, mut keeps) = Client::sam(&server).await;
    let name = format!("nbk_who_{}", server.at.port());
    let script = sam.get("/assets/app-1a.js").await.ok();
    assert!(!script.headers.contains_key("set-cookie"));
    let page = sam.get("/projects").await.ok();
    let told = page.header("set-cookie");
    assert!(!told.contains("HttpOnly"), "a page has to read it: {told}");
    sam.take_cookies(&page);
    let me = sam.get("/v1/me").await.ok().json();
    let who = sam.cookies[&name].replace("%2D", "-");
    assert_eq!(who, me["user"]["id"]);
    // It opens nothing, and is not said again.
    let mut only = server.stranger();
    only.cookies
        .insert(name.clone(), sam.cookies[&name].clone());
    assert_eq!(only.get("/v1/me").await.status, 401);
    let again = sam.get("/projects").await.ok();
    assert!(!again.headers.contains_key("set-cookie"));

    // Cut off from somewhere else, while no page is open.
    let mut other = server.browser();
    let code = json!({"code": keeps.code()});
    let got = other.post("/auth/code", code).await.ok();
    other.take_cookies(&got);
    let id = got.json()["connection"]["id"].clone();
    other.take_cookies(&other.get("/").await.ok());
    assert!(other.cookies.contains_key(&name));
    let off = json!({"id": id, "on": false});
    sam.post("/v1/set_connection", off).await.ok();
    // Also if the browser has the page already.
    let etag = page.header("etag").to_owned();
    let had = other.with("if-none-match", &etag).get("/").await;
    assert_eq!(had.status, 304);
    other.take_cookies(&had);
    assert!(!other.cookies.contains_key(&name));
}
