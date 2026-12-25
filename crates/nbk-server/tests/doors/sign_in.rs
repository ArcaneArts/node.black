use crate::client::{Client, Server};
use nbk_server::Web;
use serde_json::json;

const PASSWORD: &str = "a long sentence";

/// Sam, in a browser, signed in with a new password.
async fn sam(server: &Server) -> Client<'_> {
    let mut sam = server.browser();
    let accept = json!({"code": "invite-sam", "password": PASSWORD});
    let got = sam.post("/auth/accept", accept).await.ok();
    assert_eq!(got.json()["user"]["state"], "on");
    assert_eq!(got.json()["connection"]["kind"], "browser");
    assert!(got.json().get("key").is_none(), "a page never sees its key");
    sam.take_cookies(&got);
    sam
}

fn password(user: &str, password: &str) -> serde_json::Value {
    json!({"user": user, "password": password})
}

#[tokio::test]
async fn an_invitation_works_once() {
    let server = Server::start().await;
    let new = server.browser();
    let who = new
        .post("/auth/invitation", json!({"code": "invite-sam"}))
        .await
        .ok();
    assert_eq!(who.json()["user"]["name"], "Sam");
    let short = json!({"code": "invite-sam", "password": "short"});
    assert_eq!(new.post("/auth/accept", short).await.error(), "bad_input");
    let sam = sam(&server).await;
    assert_eq!(sam.get("/v1/me").await.ok().json()["user"]["handle"], "sam");
    for path in ["/auth/invitation", "/auth/accept"] {
        let mut body = json!({"code": "invite-sam"});
        if path == "/auth/accept" {
            body["password"] = PASSWORD.into();
        }
        assert_eq!(new.post(path, body).await.error(), "not_found");
    }
}

#[tokio::test]
async fn cookies_cannot_be_read_by_pages_or_sent_by_others() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let accept = json!({"code": "invite-sam", "password": PASSWORD});
    let got = browser.post("/auth/accept", accept).await.ok();
    let all: Vec<_> = got.headers.get_all("set-cookie").iter().collect();
    assert_eq!(all.len(), 2);
    for cookie in all {
        let cookie = cookie.to_str().unwrap();
        assert!(cookie.contains("; HttpOnly; SameSite=Lax"), "{cookie}");
    }
    browser.take_cookies(&got);

    // Another site gets the browser to send its cookie along.
    let evil = browser.with("origin", "https://evil.example");
    let port = server.at.port();
    let near = browser.with("origin", &format!("http://localhost:{}", port ^ 1));
    let nowhere = browser.with("origin", "null");
    for from in [evil, near, nowhere] {
        for path in [
            "/v1/create?in=/projects&name=evil.md",
            "/v1/me",
            "/auth/sign_out",
        ] {
            let got = from.send("POST", path, "").await;
            assert_eq!(
                (got.status.as_u16(), got.error()),
                (403, "refused".into()),
                "{path}"
            );
        }
    }
    let mut silent = server.stranger();
    silent.cookies = browser.cookies.clone();
    let make = "/v1/create?in=/projects&name=evil.md";
    assert_eq!(silent.send("POST", make, "x").await.status, 403);
    let same = silent.with("sec-fetch-site", "same-site");
    assert_eq!(same.send("POST", make, "x").await.status, 403);
    assert_eq!(server.core.count("evil.md"), 0);
    // Pictures and links need no origin, and other sites cannot read them.
    silent.get("/v1/read?ref=/projects/README.md").await.ok();
    browser.send("POST", make, "x").await.ok();
}

#[tokio::test]
async fn nobody_can_be_signed_in_by_another_site() {
    let server = Server::start().await;
    sam(&server).await;
    let evil = server.browser().with("origin", "https://evil.example");
    let got = evil.post("/auth/password", password("sam", PASSWORD)).await;
    assert_eq!(
        (got.status.as_u16(), got.headers.contains_key("set-cookie")),
        (403, false)
    );
}

#[tokio::test]
async fn behind_a_protected_address() {
    let server = Server::with(Default::default(), Some("https://files.example.org")).await;
    let mut browser = server.browser().with("origin", "https://files.example.org");
    let accept = json!({"code": "invite-sam", "password": PASSWORD});
    let got = browser.post("/auth/accept", accept).await.ok();
    browser.take_cookies(&got);
    assert!(
        browser.cookies.contains_key("__Host-nbk"),
        "{:?}",
        browser.cookies
    );
    let first = got.header("set-cookie");
    assert!(first.contains("; Secure"), "{first}");
    browser.post("/v1/me", json!({})).await.ok();
    // A neighbour on the same domain can plant one without the prefix.
    let key = browser.cookies.remove("__Host-nbk").unwrap();
    browser.cookies.insert("nbk".into(), key);
    assert_eq!(browser.get("/v1/me").await.status, 401);
}

#[tokio::test]
async fn whoever_guesses_learns_nothing() {
    let server = Server::start().await;
    sam(&server).await;
    let stranger = server.browser();
    let mut answers = Vec::new();
    // A wrong password, nobody, an avatar, somebody without a password, not a
    // name at all.
    for name in ["sam", "nobody", "claude", "dana", "/ä ?"] {
        let got = stranger
            .post("/auth/password", password(name, "wrong wrong"))
            .await;
        assert_eq!(got.status, 401, "{name}");
        answers.push(got.body);
    }
    assert!(answers.iter().all(|one| *one == answers[0]));
}

#[tokio::test]
async fn guessing_gets_slow_and_the_owner_does_not_notice() {
    let server = Server::start().await;
    let mut sam = sam(&server).await;
    let stranger = server.browser().with("x-forwarded-for", "203.0.113.9");
    let mut last = 0;
    for _ in 0..8 {
        let got = stranger
            .post("/auth/password", password("sam", "wrong wrong"))
            .await;
        last = got.status.as_u16();
        if last == 429 {
            assert!(got.header("retry-after").parse::<u32>().unwrap() >= 1);
        }
    }
    assert_eq!(last, 429);
    // The right password does not help a stranger who has to wait.
    let got = stranger
        .post("/auth/password", password("sam", PASSWORD))
        .await;
    assert_eq!((got.status.as_u16(), got.error()), (429, "refused".into()));

    // Same network, known browser: signed out, and in again at once.
    let left = sam.with("x-forwarded-for", "203.0.113.9");
    let got = left.post("/auth/sign_out", json!({})).await.ok();
    sam.take_cookies(&got);
    assert_eq!(sam.get("/v1/me").await.error(), "signed_out");
    let left = sam.with("x-forwarded-for", "203.0.113.9");
    left.post("/auth/password", password("sam", PASSWORD))
        .await
        .ok();
    // Another network, another count.
    let phone = server.browser().with("x-forwarded-for", "198.51.100.4");
    phone
        .post("/auth/password", password("sam", PASSWORD))
        .await
        .ok();
}

#[tokio::test]
async fn an_app_gets_a_key_and_no_cookie() {
    let server = Server::start().await;
    sam(&server).await;
    let phone = server.stranger();
    let mut asks = password("sam", PASSWORD);
    let got = phone.post("/auth/password", asks.clone()).await;
    assert_eq!(
        (got.error(), &got.json()["field"]),
        ("bad_input".into(), &json!("app"))
    );
    asks["app"] = "Notes on a phone".into();
    let got = phone.post("/auth/password", asks).await.ok();
    assert!(!got.headers.contains_key("set-cookie"));
    let got = got.json();
    assert_eq!(got["connection"]["name"], "Notes on a phone");
    let key = format!("Bearer {}", got["key"].as_str().unwrap());
    phone.with("authorization", &key).get("/v1/me").await.ok();
}

#[tokio::test]
async fn cutting_a_session_off_works_at_once() {
    let server = Server::start().await;
    let one = sam(&server).await;
    let mut two = server.browser();
    let got = two
        .post("/auth/password", password("sam", PASSWORD))
        .await
        .ok();
    two.take_cookies(&got);
    two.get("/v1/me").await.ok();
    let id = got.json()["connection"]["id"].clone();
    let all = one.get("/v1/connections").await.ok().json();
    assert_eq!(all.as_array().unwrap().len(), 2);
    one.post("/v1/set_connection", json!({"id": id, "on": false}))
        .await
        .ok();
    let got = two.get("/v1/me").await;
    assert_eq!((got.status.as_u16(), got.error()), (401, "cut_off".into()));
    // Signing out still cleans up behind it.
    let got = two.post("/auth/sign_out", json!({})).await.ok();
    two.take_cookies(&got);
    assert!(
        !two.cookies
            .keys()
            .any(|name| name.starts_with("nbk_") && !name.contains("known"))
    );
    one.get("/v1/me").await.ok();
}

#[tokio::test]
async fn a_new_password_can_sign_out_everybody_else() {
    let server = Server::start().await;
    let one = sam(&server).await;
    let mut two = server.browser();
    let got = two
        .post("/auth/password", password("sam", PASSWORD))
        .await
        .ok();
    two.take_cookies(&got);
    let new = json!({"password": "another sentence", "sign_out_others": true});
    one.post("/auth/set_password", new).await.ok();
    assert_eq!(two.get("/v1/me").await.status, 401);
    one.get("/v1/me").await.ok();
    let old = two.post("/auth/password", password("sam", PASSWORD)).await;
    assert_eq!(old.status, 401);
    two.post("/auth/password", password("sam", "another sentence"))
        .await
        .ok();
}

/// Sam and somebody with Sam's password change it at the same moment, and both
/// sign out everybody else. One of them is first, and that ends it for the other,
/// whose change must not go through after all.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_cut_off_cannot_finish_changing_the_password() {
    for _ in 0..4 {
        let server = Server::start().await;
        let one = sam(&server).await;
        let mut two = server.browser();
        let got = two
            .post("/auth/password", password("sam", PASSWORD))
            .await
            .ok();
        two.take_cookies(&got);
        let news = ["the first new one", "the second new one"];
        let set = async |who: &Client<'_>, new: &str| {
            let new = json!({"password": new, "sign_out_others": true});
            who.post("/auth/set_password", new).await.status
        };
        let (a, b) = tokio::join!(set(&one, news[0]), set(&two, news[1]));
        assert!(a.is_success() != b.is_success(), "{a} {b}");
        for (new, came) in news.iter().zip([a, b]) {
            let browser = server.browser();
            let got = browser.post("/auth/password", password("sam", new)).await;
            assert_eq!(got.status.is_success(), came.is_success());
        }
    }
}

#[tokio::test]
async fn a_key_cannot_change_how_its_owner_signs_in() {
    let server = Server::start().await;
    let sam = sam(&server).await;
    let new = json!({"password": "taken over now"});
    let script = server.program("sam");
    assert_eq!(
        script.post("/auth/set_password", new.clone()).await.status,
        403
    );
    // Neither can someone who has not shown who they are for a while. A key
    // that never did stands in for that.
    let device = server.core.key("sam", nbk_core::ConnectionKind::Device);
    let device = server
        .stranger()
        .with("authorization", &format!("Bearer {device}"));
    let got = device.post("/auth/set_password", new.clone()).await;
    let said = got.json();
    assert_eq!(
        (got.status.as_u16(), &said["error"], &said["prove"]),
        (403, &json!("prove"), &json!(true))
    );
    device
        .post("/auth/prove", json!({"password": PASSWORD}))
        .await
        .ok();
    device.post("/auth/set_password", new).await.ok();
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    assert_eq!(ways, json!({"password": true, "passkeys": []}));
}

/// Anybody may ask, so what is not in the answer matters as much as what is.
#[tokio::test]
async fn before_signing_in_a_server_says_what_it_speaks_and_not_whose_it_is() {
    let server = Server::start().await;
    let answer = |ways: &[&str]| {
        let speaks = json!({ "speaks": nbk_core::SPEAKS, "since": nbk_core::SINCE });
        json!({ "node_black": speaks, "ways": ways })
    };
    let mut anybody = server.stranger();
    let got = anybody.get("/auth/about").await.ok();
    assert_eq!(got.json(), answer(&["password", "passkey"]));
    assert_eq!(got.headers["cache-control"], "no-store");
    // A passkey belongs to a name, and a number is none.
    for number in ["127.0.0.1:4747", "[::1]:4747"] {
        anybody.set("host", number);
        let got = anybody.get("/auth/about").await.ok();
        assert_eq!(got.json(), answer(&["password"]), "{number}");
    }

    // A server that knows its own name is asked by whatever stands in front of it.
    let known = Server::with(Web::default(), Some("https://files.example.org")).await;
    let mut proxy = known.stranger();
    proxy.set("host", "10.0.0.5:4747");
    let got = proxy.get("/auth/about").await.ok();
    assert_eq!(got.json(), answer(&["password", "passkey"]));
}

/// A letter with an accent can be one character or two. Both are the same name,
/// so the two spellings must share one count of wrong tries. Otherwise someone
/// who alternates them buys twice the guesses, and the server tells, by whether
/// the second spelling is fresh, whether the two are one account.
#[tokio::test]
async fn two_spellings_of_a_name_share_one_count() {
    let server = Server::start().await;
    let guess = server.browser().with("x-forwarded-for", "10.1.1.1");
    let nfc = password("caf\u{e9}", "wrong wrong");
    let nfd = password("cafe\u{301}", "wrong wrong");
    // One spelling, until it is told to wait.
    let mut tried = 0;
    loop {
        let got = guess.post("/auth/password", nfc.clone()).await;
        if got.status == 429 {
            break;
        }
        assert_eq!(got.status, 401, "a wrong password");
        tried += 1;
        assert!(tried < 30, "never slowed down");
    }
    // The other spelling of the same name is in the same count: also waiting.
    let other = guess.post("/auth/password", nfd).await;
    assert_eq!(other.status, 429, "a second spelling got fresh guesses");
}

/// Strangers from many networks guess at once. Each guess takes a while, and
/// whoever was here before must not stand behind all of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_crowd_of_strangers_does_not_keep_anybody_out() {
    let server = Server::start().await;
    let sam = sam(&server).await;
    let done = std::sync::atomic::AtomicUsize::new(0);
    let strangers = (0..60).map(|n| {
        let guess = server
            .browser()
            .with("x-forwarded-for", &format!("10.3.{n}.1"));
        let done = &done;
        async move {
            let ask = password(&format!("nobody{n}"), "wrong wrong");
            let got = guess.post("/auth/password", ask).await;
            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            got.status.as_u16()
        }
    });
    let known = async {
        // After all of them have asked.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let got = sam.post("/auth/password", password("sam", PASSWORD)).await;
        got.ok();
        done.load(std::sync::atomic::Ordering::Relaxed)
    };
    let (statuses, before) = tokio::join!(futures_util::future::join_all(strangers), known);
    assert!(statuses.iter().all(|status| *status == 401), "{statuses:?}");
    assert!(before < 40, "{before} of 60 strangers came first");
}

/// What strangers send is kept in memory until all of it is here.
#[tokio::test]
async fn strangers_cannot_send_much() {
    let server = Server::start().await;
    let much = format!(
        r#"{{"user": "sam", "password": "{}"}}"#,
        "x".repeat(100_000)
    );
    let got = server.browser().send("POST", "/auth/password", much).await;
    assert_eq!(got.status, 413, "{got:?}");
}

/// A page on another port, or beside us on the same domain, counts as the same
/// site for a browser, which sends our cookie along. It cannot read an answer,
/// but it could see whether there was one.
#[tokio::test]
async fn a_page_nearby_cannot_find_out_what_is_here() {
    let server = Server::start().await;
    let mut sam = server.browser();
    let accept = json!({"code": "invite-sam", "password": PASSWORD});
    let got = sam.post("/auth/accept", accept).await.ok();
    let mut near = server.stranger().with("sec-fetch-site", "same-site");
    near.take_cookies(&got);
    sam.take_cookies(&got);
    for dest in ["object", "iframe", "image"] {
        let part = near.with("sec-fetch-dest", dest);
        let there = part.get("/v1/get?ref=/projects").await;
        let missing = part.get("/v1/get?ref=/nothing").await;
        assert_eq!((there.status, &there.body), (missing.status, &missing.body));
        assert_eq!(there.status, 403, "{dest}");
    }
    // Following a link is fine, and so is a picture in a page of ours.
    let link = near.with("sec-fetch-dest", "document");
    link.get("/v1/read?ref=/projects/README.md").await.ok();
    let own = sam.with("sec-fetch-site", "same-origin");
    let got = own.with("sec-fetch-dest", "image");
    got.get("/v1/read?ref=/projects/README.md").await.ok();
    // Browsers over plain HTTP do not say where they come from.
    let got = sam.get("/v1/get?ref=/projects").await.ok();
    assert!(
        got.header("content-security-policy")
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(got.header("cross-origin-resource-policy"), "same-origin");
}
