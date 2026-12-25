use crate::client::Server;
use nbk_server::Web;

fn app() -> Web {
    let script = "let a = 1;\n".repeat(500);
    let files = [
        (
            "index.html",
            "<!doctype html><script src=/assets/app-1a.js></script>".to_owned(),
        ),
        ("assets/app-1a.js", script),
        ("icon.svg", "<svg/>".to_owned()),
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

#[tokio::test]
async fn a_build_without_the_app_says_so() {
    let server = Server::start().await;
    let page = server.stranger().get("/").await.ok();
    assert!(String::from_utf8_lossy(&page.body).contains("not in this build"));
}
