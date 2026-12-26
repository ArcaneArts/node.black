use crate::client::{Client, Got, Keeps, Server, come_in};
use nbk_core::Accounts as _;
use nbk_server::Web;
use serde_json::{Value, json};

fn with_app(user: &str, digits: &str) -> Value {
    json!({"user": user, "digits": digits})
}

/// Somebody at a program or a phone, with a key.
fn holds<'a>(server: &'a Server, key: &str) -> Client<'a> {
    let client = server.stranger();
    client.with("authorization", &format!("Bearer {key}"))
}

/// Comes in with a code on paper, in a new browser.
async fn another<'a>(server: &'a Server, keeps: &mut Keeps) -> (Client<'a>, Got) {
    let mut browser = server.browser();
    let code = json!({"code": keeps.code()});
    let got = browser.post("/auth/code", code).await.ok();
    browser.take_cookies(&got);
    (browser, got)
}

#[tokio::test]
async fn an_invitation_works_once() {
    let server = Server::start().await;
    let new = server.browser();
    let code = json!({"code": "invite-sam"});
    let who = new.post("/auth/invitation", code.clone()).await.ok().json();
    assert_eq!(who["user"]["name"], "Sam");
    let (sam, keeps) = Client::sam(&server).await;
    assert_eq!(sam.get("/v1/me").await.ok().json()["user"]["handle"], "sam");
    assert_eq!(keeps.codes.len(), 10);
    for path in [
        "/auth/invitation",
        "/auth/new_authenticator",
        "/auth/new_passkey",
    ] {
        let got = new.post(path, code.clone()).await;
        assert_eq!(got.error(), "not_found", "{path}");
    }
}

#[tokio::test]
async fn nothing_about_signing_in_is_called_a_password() {
    let server = Server::start().await;
    let (sam, _) = Client::sam(&server).await;
    for step in ["password", "accept", "set_password"] {
        let body = json!({"user": "sam", "password": "a long sentence"});
        let got = sam.post(&format!("/auth/{step}"), body).await;
        assert_eq!(got.error(), "not_found", "{step}");
    }
}

/// Whoever opens a new server first has not won it. It takes the code that only
/// the terminal showed.
#[tokio::test]
async fn a_new_organization_belongs_to_whoever_has_the_code() {
    let server = Server::start().await;
    let about = server.stranger().get("/auth/about").await.ok().json();
    assert_eq!(about["new"], true);
    let names = |code: &str| json!({"code": code, "organization": "Harbor", "name": "Eve"});
    let eve = server.browser();
    for code in ["", "invite", "INVITE-SAM-"] {
        let got = eve.post("/auth/begin", names(code)).await;
        assert_eq!(got.error(), "not_found", "{code}");
    }
    let mut mine = names("invite-sam");
    mine["name"] = "Samira".into();
    let begun = server.browser().post("/auth/begin", mine.clone()).await;
    assert_eq!(begun.ok().json()["user"]["name"], "Samira");
    // They can still change their mind, until they are in.
    server
        .browser()
        .post("/auth/begin", mine.clone())
        .await
        .ok();
    let (sam, _) = Client::sam(&server).await;
    let top = sam.get("/v1/get?ref=/").await.ok().json();
    assert_eq!(top["name"], "Harbor");
    // Then it is over, also with another invitation.
    for code in ["invite-sam", "invite-dana"] {
        let got = eve.post("/auth/begin", names(code)).await;
        assert!(!got.status.is_success(), "{got:?}");
    }
    let about = server.stranger().get("/auth/about").await.ok().json();
    assert!(about.get("new").is_none(), "{about}");
}

#[tokio::test]
async fn cookies_cannot_be_read_by_pages_or_sent_by_others() {
    let server = Server::start().await;
    let mut browser = server.browser();
    let (got, _) = come_in(&browser, "invite-sam", None).await;
    assert_eq!(got.json()["connection"]["kind"], "browser");
    assert!(got.json().get("key").is_none(), "a page never sees its key");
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
    let (_, mut keeps) = Client::sam(&server).await;
    let evil = server.browser().with("origin", "https://evil.example");
    let digits = with_app("sam", &keeps.digits().await);
    let code = json!({"code": keeps.code()});
    for (path, body) in [
        ("/auth/authenticator", digits),
        ("/auth/code", code.clone()),
    ] {
        let got = evil.post(path, body).await;
        assert_eq!(
            (got.status.as_u16(), got.headers.contains_key("set-cookie")),
            (403, false)
        );
    }
    // That did not use it up either.
    server.browser().post("/auth/code", code).await.ok();
}

#[tokio::test]
async fn behind_a_protected_address() {
    let server = Server::with(Default::default(), Some("https://files.example.org")).await;
    let mut browser = server.browser().with("origin", "https://files.example.org");
    let (got, _) = come_in(&browser, "invite-sam", None).await;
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
    let (_, keeps) = Client::sam(&server).await;
    let stranger = server.browser();
    let mut answers = Vec::new();
    // A wrong code, nobody, an avatar, somebody who never came, not a name at all,
    // and one that was used already.
    let used = keeps.shows(0);
    for (name, digits) in [
        ("sam", "000000"),
        ("nobody", "000000"),
        ("claude", "000000"),
        ("dana", "000000"),
        ("/ä ?", "000000"),
        ("sam", "no digits"),
        ("sam", &used),
    ] {
        let began = std::time::Instant::now();
        let got = stranger
            .post("/auth/authenticator", with_app(name, digits))
            .await;
        assert_eq!(got.status, 401, "{name}");
        let took = began.elapsed().as_millis();
        assert!(took >= 250, "{name} was told after {took} ms");
        answers.push(got.body);
    }
    assert!(answers.iter().all(|one| *one == answers[0]));
}

/// Strangers from everywhere guess at Sam's codes. They get ten tries all
/// together, and then not even the right one helps them. Sam still comes in at
/// once from a browser they used before, and from a new one with two codes.
#[tokio::test(flavor = "multi_thread")]
async fn guessing_ends_and_the_owner_is_not_locked_out() {
    let server = Server::start().await;
    let (mut sam, mut keeps) = Client::sam(&server).await;
    let from = |n: usize| {
        let network = format!("10.{}.{}.1", n / 200, n % 200);
        server.browser().with("x-forwarded-for", &network)
    };
    let guesses = (0..60).map(|n| {
        let client = from(n);
        async move {
            let digits = format!("{:06}", 7919 * n);
            let ask = with_app("sam", &digits);
            client.post("/auth/authenticator", ask).await.status
        }
    });
    let came = futures_util::future::join_all(guesses).await;
    assert!(came.iter().all(|status| *status == 401), "{came:?}");

    // One code is not enough any more, and nobody hears that it was right.
    let one = keeps.shows(1);
    let got = from(500)
        .post("/auth/authenticator", with_app("sam", &one))
        .await;
    assert_eq!(got.status, 401);
    // Where Sam was before, it still is.
    let got = sam.post("/auth/sign_out", json!({})).await.ok();
    sam.take_cookies(&got);
    let got = sam.post("/auth/authenticator", with_app("sam", &one)).await;
    sam.take_cookies(&got.ok());
    sam.get("/v1/me").await.ok();
    // A code on paper is not guessed at.
    another(&server, &mut keeps).await;
}

/// The right code after too many wrong ones needs the next one with it.
#[tokio::test(flavor = "multi_thread")]
async fn two_codes_in_a_row_open_what_one_does_not() {
    let server = Server::start().await;
    let (_, keeps) = Client::sam(&server).await;
    let new = server.browser();
    let try_it = async |digits: String, next: Option<String>| {
        let ask = json!({"user": "sam", "digits": digits, "next": next});
        new.post("/auth/authenticator", ask).await.status.as_u16()
    };
    for n in 0..10 {
        assert_eq!(try_it(format!("{n:06}"), None).await, 401);
    }
    // The one that is shown now was used to add the app.
    keeps.next_one().await;
    assert_eq!(try_it(keeps.shows(0), None).await, 401);
    assert_eq!(try_it(keeps.shows(1), Some(keeps.shows(0))).await, 401);
    assert_eq!(try_it(keeps.shows(0), Some("123456".into())).await, 401);
    assert_eq!(try_it(keeps.shows(0), Some(keeps.shows(1))).await, 200);
}

/// Somebody saw the code, or read it on the way. It opened the door once.
#[tokio::test(flavor = "multi_thread")]
async fn a_code_that_was_used_opens_nothing() {
    let server = Server::start().await;
    let (_, mut keeps) = Client::sam(&server).await;
    // The one that showed that the app works.
    let first = with_app("sam", &keeps.shows(0));
    let got = server.browser().post("/auth/authenticator", first).await;
    assert_eq!(got.status, 401);
    // Eight at the same moment with the same one.
    let digits = with_app("sam", &keeps.digits().await);
    let all = (0..8).map(|_| {
        let (browser, digits) = (server.browser(), digits.clone());
        async move { browser.post("/auth/authenticator", digits).await.status }
    });
    let came = futures_util::future::join_all(all).await;
    let came = came.iter().filter(|status| status.is_success()).count();
    assert_eq!(came, 1);
    let again = server.browser().post("/auth/authenticator", digits).await;
    assert_eq!(again.status, 401);

    let code = json!({"code": keeps.code()});
    let all = (0..8).map(|_| {
        let (browser, code) = (server.browser(), code.clone());
        async move { browser.post("/auth/code", code).await.status }
    });
    let came = futures_util::future::join_all(all).await;
    let came = came.iter().filter(|status| status.is_success()).count();
    assert_eq!(came, 1);
    assert_eq!(server.browser().post("/auth/code", code).await.status, 401);
}

/// Such as in a demo that was brought back from a backup. The code is right, and
/// whoever has it must not hear that it is wrong.
#[tokio::test]
async fn the_last_way_in_of_the_only_admin_is_not_used_up() {
    let server = Server::start().await;
    let (_, keeps) = Client::sam(&server).await;
    let only_one = Box::new(|way: &mut nbk_core::WayIn| {
        way.authenticator = None;
        way.codes.truncate(1);
        Ok(())
    });
    let sam = "u-sam".parse().unwrap();
    server.core.change_way_in(&sam, only_one).await.unwrap();
    let code = json!({"code": keeps.codes[0]});
    for _ in 0..2 {
        let got = server.browser().post("/auth/code", code.clone()).await;
        assert_eq!(got.error(), "refused");
        let why = got.json()["message"].to_string();
        assert!(why.contains("--let-in sam"), "{why}");
    }
}

#[tokio::test]
async fn an_app_gets_a_key_and_no_cookie() {
    let server = Server::start().await;
    let (_, mut keeps) = Client::sam(&server).await;
    let phone = server.stranger();
    let mut asks = with_app("sam", &keeps.digits().await);
    asks["app"] = "Notes on a\u{202e} phone".into();
    let got = phone.post("/auth/authenticator", asks).await.ok();
    assert!(!got.headers.contains_key("set-cookie"));
    let got = got.json();
    assert_eq!(got["connection"]["name"], "Notes on a phone");
    let key = got["key"].as_str().unwrap();
    holds(&server, key).get("/v1/me").await.ok();
    // One that does not say its name gets nothing, and has not used up the code.
    let mut asks = json!({"code": keeps.code()});
    let got = phone.post("/auth/code", asks.clone()).await;
    assert_eq!(
        (got.error(), &got.json()["field"]),
        ("bad_input".into(), &json!("app"))
    );
    asks["app"] = "A phone".into();
    phone.post("/auth/code", asks.clone()).await.ok();
    assert_eq!(phone.post("/auth/code", asks).await.status, 401, "once");
}

#[tokio::test]
async fn cutting_a_session_off_works_at_once() {
    let server = Server::start().await;
    let (one, mut keeps) = Client::sam(&server).await;
    let (mut two, got) = another(&server, &mut keeps).await;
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
async fn everybody_else_can_be_signed_out() {
    let server = Server::start().await;
    let (one, mut keeps) = Client::sam(&server).await;
    let (two, _) = another(&server, &mut keeps).await;
    let script = server.program("sam");
    one.post("/auth/sign_out_others", json!({})).await.ok();
    assert_eq!(two.get("/v1/me").await.status, 401);
    one.get("/v1/me").await.ok();
    // Keys for scripts and other programs stay.
    script.get("/v1/me").await.ok();
}

/// Sam and somebody who came in as Sam both sign out everybody else at the same
/// moment. One of them is first, and that ends it for the other.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_cut_off_cannot_finish_changing_anything() {
    for _ in 0..4 {
        let server = Server::start().await;
        let (one, mut keeps) = Client::sam(&server).await;
        let (two, _) = another(&server, &mut keeps).await;
        let set = async |who: &Client<'_>| {
            let out = who.post("/auth/sign_out_others", json!({})).await.status;
            let codes = who.post("/auth/new_codes", json!({})).await.status;
            (out.is_success(), codes.is_success())
        };
        let (a, b) = tokio::join!(set(&one), set(&two));
        assert!(a.0 != b.0, "{a:?} {b:?}");
        assert!(a.1 != b.1, "{a:?} {b:?}");
    }
}

/// An app, a script, and somebody who has not shown who they are for a while.
#[tokio::test]
async fn a_key_cannot_change_how_its_owner_signs_in() {
    let server = Server::start().await;
    let (sam, mut keeps) = Client::sam(&server).await;
    let steps = [
        "new_passkey",
        "new_authenticator",
        "remove_authenticator",
        "new_codes",
        "sign_out_others",
    ];
    let script = server.program("sam").with("origin", &server.origin());
    // A key that never showed anything stands in for one that did long ago.
    let device = server.core.key("sam", nbk_core::ConnectionKind::Device);
    let device = holds(&server, &device).with("origin", &server.origin());
    for step in steps {
        let step = format!("/auth/{step}");
        assert_eq!(script.post(&step, json!({})).await.status, 403, "{step}");
        let got = device.post(&step, json!({})).await;
        let said = got.json();
        assert_eq!(
            (got.status.as_u16(), &said["error"], &said["prove"]),
            (403, &json!("prove"), &json!(true)),
            "{step}"
        );
    }
    let wrong = device
        .post("/auth/prove", json!({"digits": "000000"}))
        .await;
    assert_eq!(wrong.status, 401);
    assert_eq!(
        device.post("/auth/prove", json!({})).await.error(),
        "bad_input"
    );
    let digits = json!({"digits": keeps.digits().await});
    device.post("/auth/prove", digits.clone()).await.ok();
    assert_eq!(device.post("/auth/prove", digits).await.status, 401, "once");
    let codes = device.post("/auth/new_codes", json!({})).await.ok().json();
    // The old ones are over, and the new ones work.
    let old = json!({"code": keeps.code()});
    assert_eq!(server.browser().post("/auth/code", old).await.status, 401);
    let new = json!({"code": codes["codes"][0]});
    server.browser().post("/auth/code", new).await.ok();
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    assert_eq!((&ways["passkeys"], &ways["codes"]), (&json!([]), &json!(9)));
    assert!(ways["authenticator"]["made"].is_i64(), "{ways}");
    assert!(!ways.to_string().contains(&keeps.secret));
}

/// Whoever locks a vault and walks away left nothing behind for the next one who
/// sits down there.
#[tokio::test]
async fn forgetting_asks_again() {
    let server = Server::start().await;
    let (sam, mut keeps) = Client::sam(&server).await;
    let (other, _) = another(&server, &mut keeps).await;
    sam.post("/auth/new_codes", json!({})).await.ok();
    sam.post("/auth/forget", json!({})).await.ok();
    let asked = sam.post("/auth/new_codes", json!({})).await;
    assert_eq!(asked.error(), "prove");
    // Only there, and they are still signed in.
    other.post("/auth/new_codes", json!({})).await.ok();
    sam.get("/v1/me").await.ok();
    let digits = json!({"digits": keeps.digits().await});
    sam.post("/auth/prove", digits).await.ok();
    sam.post("/auth/new_codes", json!({})).await.ok();
    let nobody = server.browser().post("/auth/forget", json!({})).await;
    assert_eq!(nobody.status, 401);
}

/// Codes run out, so they do not count as a way in that lasts.
#[tokio::test]
async fn nobody_removes_their_last_way_in() {
    let server = Server::start().await;
    let (sam, _) = Client::sam(&server).await;
    let got = sam.post("/auth/remove_authenticator", json!({})).await;
    assert_eq!(got.error(), "refused");
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    assert!(ways["authenticator"].is_object());
}

/// Another person's code proves nothing about this one, and is not used up as
/// theirs either.
#[tokio::test]
async fn nobody_shows_who_they_are_with_what_belongs_to_somebody_else() {
    let server = Server::start().await;
    let (sam, _) = Client::sam(&server).await;
    let (_, mut dana) = come_in(&server.browser(), "invite-dana", None).await;
    let digits = json!({"digits": dana.digits().await});
    assert_eq!(sam.post("/auth/prove", digits).await.status, 401);
    let code = json!({"code": dana.code()});
    assert_eq!(sam.post("/auth/prove", code.clone()).await.status, 401);
    server.browser().post("/auth/code", code).await.ok();
}

/// Somebody who lost everything. What they had before goes on working, but the
/// codes and the app are the new ones.
#[tokio::test]
async fn a_new_invitation_lets_somebody_back_in() {
    let server = Server::start().await;
    let (_, mut old) = Client::sam(&server).await;
    server.core.invite("sam", "again");
    let (_, new) = come_in(&server.browser(), "again", None).await;
    assert_ne!(old.secret, new.secret);
    let codes = json!({"code": old.code()});
    assert_eq!(server.browser().post("/auth/code", codes).await.status, 401);
    let digits = with_app("sam", &old.digits().await);
    let got = server.browser().post("/auth/authenticator", digits).await;
    assert_eq!(got.status, 401);
}

/// Sam's computer shows a picture, and Sam scans it with a phone.
mod beside {
    use super::*;

    async fn ask(client: &Client<'_>, what: Value) -> Value {
        client.post("/auth/ask", what).await.ok().json()
    }

    async fn hear(client: &Client<'_>, asked: &Value) -> Got {
        let answer = json!({"code": asked["code"], "secret": asked["secret"]});
        client.post("/auth/ask_answer", answer).await
    }

    fn say(asked: &Value, yes: bool) -> Value {
        json!({"code": asked["code"], "yes": yes})
    }

    #[tokio::test]
    async fn a_phone_signs_in_the_computer_beside_it() {
        let server = Server::start().await;
        let (phone, _) = Client::sam(&server).await;
        let mac = "Mozilla/5.0 (Macintosh) Version/19 Safari/605";
        let mut computer = server.browser().with("user-agent", mac);
        let asked = ask(&computer, json!({})).await;
        let link = asked["link"].as_str().unwrap();
        let code = asked["code"].as_str().unwrap();
        assert_eq!(link, format!("{}/let-in?code={code}", server.origin()));
        assert!(asked["picture"].as_array().unwrap().len() > 20);
        assert!(!link.contains(asked["secret"].as_str().unwrap()));
        assert_eq!(hear(&computer, &asked).await.ok().json()["waiting"], true);

        // What Sam sees. Nobody else does.
        let look = json!({"code": code.to_lowercase()});
        let seen = phone.post("/auth/asked", look.clone()).await.ok().json();
        assert_eq!(seen["name"], "Safari on a Mac");
        assert_eq!(
            (&seen["proof"], &seen["near"]),
            (&json!(false), &json!(true))
        );
        let far = phone.with("x-forwarded-for", "203.0.113.9");
        let seen = far.post("/auth/asked", look.clone()).await.ok().json();
        assert_eq!(seen["near"], false);
        let nobody = server.browser().post("/auth/asked", look).await;
        assert_eq!(nobody.status, 401);

        phone.post("/auth/say", say(&asked, true)).await.ok();
        let got = hear(&computer, &asked).await.ok();
        assert_eq!(got.json()["user"]["handle"], "sam");
        assert!(got.json().get("key").is_none());
        computer.take_cookies(&got);
        computer.get("/v1/me").await.ok();
        // Once.
        assert_eq!(hear(&computer, &asked).await.error(), "refused");
        let again = phone.post("/auth/say", say(&asked, true)).await;
        assert_eq!(again.error(), "refused");
    }

    /// Somebody took a picture of the screen.
    #[tokio::test]
    async fn a_stolen_picture_signs_nobody_in() {
        let server = Server::start().await;
        let (phone, _) = Client::sam(&server).await;
        let computer = server.browser();
        let asked = ask(&computer, json!({})).await;
        phone.post("/auth/say", say(&asked, true)).await.ok();
        for secret in ["", "0", asked["code"].as_str().unwrap()] {
            let theirs = json!({"code": asked["code"], "secret": secret});
            assert_eq!(hear(&server.browser(), &theirs).await.error(), "refused");
        }
        // And it is still there for whoever asked.
        hear(&computer, &asked).await.ok();
    }

    /// A phone that lies around, signed in for weeks, and a script with a key.
    #[tokio::test]
    async fn yes_takes_somebody_who_just_showed_who_they_are() {
        let server = Server::start().await;
        let (_, mut keeps) = Client::sam(&server).await;
        let computer = server.browser();
        let asked = ask(&computer, json!({})).await;
        let script = server.program("sam");
        let got = script.post("/auth/say", say(&asked, true)).await;
        assert_eq!(got.status, 403);
        let old = server.core.key("sam", nbk_core::ConnectionKind::Device);
        let old = holds(&server, &old);
        let got = old.post("/auth/say", say(&asked, true)).await;
        assert_eq!(got.error(), "prove");
        assert_eq!(hear(&computer, &asked).await.ok().json()["waiting"], true);
        let digits = json!({"digits": keeps.digits().await});
        old.post("/auth/prove", digits).await.ok();
        old.post("/auth/say", say(&asked, true)).await.ok();
        hear(&computer, &asked).await.ok();
    }

    #[tokio::test]
    async fn no_is_the_end_of_it() {
        let server = Server::start().await;
        let (phone, _) = Client::sam(&server).await;
        let computer = server.browser();
        let asked = ask(&computer, json!({})).await;
        phone.post("/auth/say", say(&asked, false)).await.ok();
        assert_eq!(hear(&computer, &asked).await.error(), "refused");
    }

    /// Sam says yes, and somebody cuts that phone off before the computer hears it.
    #[tokio::test]
    async fn a_phone_that_was_cut_off_let_nobody_in() {
        let server = Server::start().await;
        let (one, mut keeps) = Client::sam(&server).await;
        let (phone, got) = another(&server, &mut keeps).await;
        let id = got.json()["connection"]["id"].clone();
        let computer = server.browser();
        let asked = ask(&computer, json!({})).await;
        phone.post("/auth/say", say(&asked, true)).await.ok();
        let off = json!({"id": id, "on": false});
        one.post("/v1/set_connection", off).await.ok();
        assert_eq!(hear(&computer, &asked).await.status, 401);
    }

    /// An app cannot use a passkey, so it asks through the browser. Only the same
    /// person can answer for it.
    #[tokio::test]
    async fn an_app_shows_who_is_using_it_through_a_browser() {
        let server = Server::start().await;
        let (sam, _) = Client::sam(&server).await;
        let mut dana = server.browser();
        let (got, _) = come_in(&dana, "invite-dana", None).await;
        dana.take_cookies(&got);
        let app = server.core.key("sam", nbk_core::ConnectionKind::Device);
        let app = holds(&server, &app);
        assert_eq!(
            app.post("/auth/new_codes", json!({})).await.error(),
            "prove"
        );
        let asked = ask(&app, json!({"prove": true})).await;
        for step in ["/auth/asked", "/auth/say"] {
            let mut body = say(&asked, true);
            if step == "/auth/asked" {
                body = json!({"code": asked["code"]});
            }
            let got = dana.post(step, body).await;
            assert_eq!(got.error(), "refused", "{step}");
        }
        sam.post("/auth/say", say(&asked, true)).await.ok();
        assert_eq!(
            hear(&app, &asked).await.ok().json(),
            json!({"proved": true})
        );
        app.post("/auth/new_codes", json!({})).await.ok();
        // Nobody asks for that without being signed in.
        let nobody = server.browser();
        let got = nobody.post("/auth/ask", json!({"prove": true})).await;
        assert_eq!(got.status, 401);
    }

    #[tokio::test]
    async fn an_app_that_asks_gets_a_key() {
        let server = Server::start().await;
        let (phone, _) = Client::sam(&server).await;
        let app = server.stranger();
        let nameless = app.post("/auth/ask", json!({})).await;
        assert_eq!(nameless.error(), "bad_input");
        let asked = ask(&app, json!({"app": "Notes on an iPhone"})).await;
        phone.post("/auth/say", say(&asked, true)).await.ok();
        let got = hear(&app, &asked).await.ok().json();
        assert_eq!(got["connection"]["kind"], "device");
        let key = got["key"].as_str().unwrap();
        holds(&server, key).get("/v1/me").await.ok();
    }
}

/// Everybody in a demo is made up. Their codes are printed in the terminal and
/// work as often as somebody likes. A real server has none of this.
#[tokio::test]
async fn only_a_demo_lets_people_in_twice_with_one_code() {
    for (server, demo) in [(Server::demo().await, true), (Server::start().await, false)] {
        let about = server.stranger().get("/auth/about").await.ok().json();
        assert_eq!(about.get("demo").is_some(), demo);
        let (_, mut keeps) = Client::sam(&server).await;
        let code = json!({"code": keeps.code()});
        let mut browser = server.browser();
        let got = browser.post("/auth/code", code.clone()).await.ok();
        browser.take_cookies(&got);
        let again = server.browser().post("/auth/code", code).await;
        assert_eq!(again.status.is_success(), demo);
        let proved = browser.post("/auth/prove", json!({})).await;
        assert_eq!(proved.status.is_success(), demo);
    }
}

/// Anybody may ask, so what is not in the answer matters as much as what is.
#[tokio::test]
async fn before_signing_in_a_server_says_what_it_speaks_and_not_whose_it_is() {
    let server = Server::start().await;
    Client::sam(&server).await;
    let answer = |ways: &[&str]| {
        let speaks = json!({ "speaks": nbk_core::SPEAKS, "since": nbk_core::SINCE });
        json!({ "node_black": speaks, "ways": ways })
    };
    let all = ["passkey", "authenticator", "code", "phone"];
    let mut anybody = server.stranger();
    let got = anybody.get("/auth/about").await.ok();
    assert_eq!(got.json(), answer(&all));
    assert_eq!(got.headers["cache-control"], "no-store");
    // A passkey belongs to a name, and a number is none.
    for number in ["127.0.0.1:4747", "[::1]:4747"] {
        anybody.set("host", number);
        let got = anybody.get("/auth/about").await.ok();
        assert_eq!(got.json(), answer(&all[1..]), "{number}");
    }

    // A server that knows its own name is asked by whatever stands in front of it.
    let known = Server::with(Web::default(), Some("https://files.example.org")).await;
    let mut proxy = known.stranger();
    proxy.set("host", "10.0.0.5:4747");
    let got = proxy.get("/auth/about").await.ok().json();
    assert_eq!(got["ways"], json!(all));
}

/// A letter with an accent can be one character or two. Both are the same name,
/// so the two spellings must share one count of wrong tries. Otherwise the server
/// tells, by whether the second spelling is fresh, whether the two are one
/// account.
#[tokio::test(flavor = "multi_thread")]
async fn two_spellings_of_a_name_share_one_count() {
    let server = Server::start().await;
    let guess = server.browser().with("x-forwarded-for", "10.1.1.1");
    let spelled = ["caf\u{e9}", "cafe\u{301}"];
    let tries = (0..31).map(|_| guess.post("/auth/authenticator", with_app(spelled[0], "000000")));
    futures_util::future::join_all(tries).await;
    for name in spelled {
        let got = guess
            .post("/auth/authenticator", with_app(name, "000000"))
            .await;
        assert_eq!(got.status, 429, "{name}");
        let wait: u32 = got.header("retry-after").parse().unwrap();
        assert!((1..=30).contains(&wait), "{wait}");
    }
}

/// What strangers send is kept in memory until all of it is here.
#[tokio::test]
async fn strangers_cannot_send_much() {
    let server = Server::start().await;
    let much = format!(r#"{{"code": "{}"}}"#, "x".repeat(100_000));
    let got = server.browser().send("POST", "/auth/code", much).await;
    assert_eq!(got.status, 413, "{got:?}");
}

/// A page on another port, or beside us on the same domain, counts as the same
/// site for a browser, which sends our cookie along. It cannot read an answer,
/// but it could see whether there was one.
#[tokio::test]
async fn a_page_nearby_cannot_find_out_what_is_here() {
    let server = Server::start().await;
    let mut sam = server.browser();
    let (got, _) = come_in(&sam, "invite-sam", None).await;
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
