//! Passkeys, with a sensor in software. It follows the standard and shares no
//! code with what checks its answers. A real browser was tried as well, by hand.

use crate::client::{Client as Browser, Got, Server};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn text(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A phone with room for one passkey, and somebody who always touches the
/// sensor.
struct Phone {
    page: String,
    key: SigningKey,
    /// Whose passkey it is, once there is one. Comes from the server.
    user: Option<Value>,
    /// How often it was used. Most phones always say 0.
    count: u32,
    /// Whether it asked for a finger or a PIN, and not only for a touch.
    knows_them: bool,
}

const ID: &[u8] = b"the only passkey";

impl Phone {
    fn new(server: &Server) -> Self {
        let mut key = [0; 32];
        getrandom::fill(&mut key).expect("random numbers");
        Self {
            page: server.origin(),
            key: SigningKey::from_slice(&key).expect("a key"),
            user: None,
            count: 0,
            knows_them: true,
        }
    }

    /// What was asked and by which page, as a browser writes it.
    fn client_data(&self, what: &str, ask: &Value) -> Vec<u8> {
        let challenge = &ask["publicKey"]["challenge"];
        assert!(challenge.is_string(), "{ask}");
        let data = json!({"type": what, "challenge": challenge, "origin": self.page});
        data.to_string().into_bytes()
    }

    /// The site, that somebody was there and is who they say, and the counter.
    fn about(&self, more: u8) -> Vec<u8> {
        let mut out = Sha256::digest("localhost").to_vec();
        let them = if self.knows_them { 0x05 } else { 0x01 };
        out.push(them | more);
        out.extend(self.count.to_be_bytes());
        out
    }

    /// Makes a passkey, as `navigator.credentials.create` does.
    fn make(&mut self, ask: &Value) -> Value {
        self.user = Some(ask["publicKey"]["user"]["id"].clone());
        let mut about = self.about(0x40);
        about.extend([0; 16]);
        about.extend((ID.len() as u16).to_be_bytes());
        about.extend(ID);
        // The public key: a map in CBOR with its type, its algorithm, and both
        // halves of a point.
        let point = self.key.verifying_key().to_sec1_point(false);
        about.extend([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]);
        about.extend(&point.as_bytes()[1..33]);
        about.extend([0x22, 0x58, 0x20]);
        about.extend(&point.as_bytes()[33..65]);
        let mut made = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
        made.push(u8::try_from(about.len()).expect("short"));
        made.extend(about);
        let data = self.client_data("webauthn.create", ask);
        Self::answer(json!({
            "attestationObject": text(&made),
            "clientDataJSON": text(&data),
        }))
    }

    /// Uses it, as `navigator.credentials.get` does.
    fn touch(&self, ask: &Value) -> Value {
        let about = self.about(0);
        let data = self.client_data("webauthn.get", ask);
        let mut signed = about.clone();
        signed.extend(Sha256::digest(&data));
        let signature: Signature = self.key.sign(&signed);
        Self::answer(json!({
            "authenticatorData": text(&about),
            "clientDataJSON": text(&data),
            "signature": text(signature.to_der().as_bytes()),
            "userHandle": self.user,
        }))
    }

    fn answer(response: Value) -> Value {
        let (id, extensions) = (text(ID), json!({}));
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": response,
            "clientExtensionResults": extensions,
        })
    }

    async fn sign_in(&self, browser: &Browser<'_>) -> Got {
        let asked = browser.post("/auth/passkey", json!({})).await.ok().json();
        let answer = self.touch(&asked["ask"]);
        let answer = json!({"id": asked["id"], "answer": answer});
        browser.post("/auth/passkey_answer", answer).await
    }
}

/// Sam accepts an invitation with a passkey and nothing else.
async fn sam<'a>(server: &'a Server, phone: &mut Phone) -> Browser<'a> {
    let mut sam = server.browser();
    let code = json!({"code": "invite-sam"});
    let asked = sam.post("/auth/new_passkey", code).await.ok().json();
    assert_eq!(
        asked["ask"]["publicKey"]["authenticatorSelection"]["residentKey"],
        "required"
    );
    let answer = phone.make(&asked["ask"]);
    let answer =
        json!({"id": asked["id"], "answer": answer, "code": "invite-sam", "name": "Phone"});
    let got = sam.post("/auth/new_passkey_answer", answer).await.ok();
    sam.take_cookies(&got);
    sam
}

#[tokio::test]
async fn a_passkey_is_enough_and_nobody_types_a_name() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    let sam = sam(&server, &mut phone).await;
    assert_eq!(sam.get("/v1/me").await.ok().json()["user"]["handle"], "sam");
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    assert_eq!(ways["passkeys"][0]["name"], "Phone");
    assert_eq!(
        (&ways["authenticator"], &ways["codes"]),
        (&json!(null), &json!(10))
    );

    let mut other = server.browser();
    for _ in 0..3 {
        let got = phone.sign_in(&other).await.ok();
        other.take_cookies(&got);
        assert_eq!(
            other.get("/v1/me").await.ok().json()["user"]["handle"],
            "sam"
        );
    }
}

#[tokio::test]
async fn an_answer_counts_once_and_only_where_it_was_asked() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    sam(&server, &mut phone).await;
    let browser = server.browser();
    let asked = browser.post("/auth/passkey", json!({})).await.ok().json();
    let answer = phone.touch(&asked["ask"]);
    let answer = json!({"id": asked["id"], "answer": answer});
    let evil = browser.with("origin", "https://evil.example");
    assert_eq!(
        evil.post("/auth/passkey_answer", answer.clone())
            .await
            .status,
        403
    );
    browser
        .post("/auth/passkey_answer", answer.clone())
        .await
        .ok();
    assert_eq!(
        browser
            .post("/auth/passkey_answer", answer.clone())
            .await
            .error(),
        "refused"
    );
    // The same answer to a new question.
    let asked = browser.post("/auth/passkey", json!({})).await.ok().json();
    let mut again = answer.clone();
    again["id"] = asked["id"].clone();
    assert_eq!(
        browser.post("/auth/passkey_answer", again).await.error(),
        "refused"
    );
}

/// Two phones answer the same invitation. The one that is told no has no way in
/// afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_passkey_that_was_too_late_opens_nothing() {
    let server = Server::start().await;
    let mut phones = [Phone::new(&server), Phone::new(&server)];
    let mut answers = Vec::new();
    for phone in &mut phones {
        let code = json!({"code": "invite-sam"});
        let asked = server.browser().post("/auth/new_passkey", code).await;
        let asked = asked.ok().json();
        let answer = phone.make(&asked["ask"]);
        answers.push(json!({"id": asked["id"], "answer": answer, "code": "invite-sam"}));
    }
    let send = async |answer: &Value| {
        let browser = server.browser();
        browser
            .post("/auth/new_passkey_answer", answer.clone())
            .await
    };
    let (one, two) = tokio::join!(send(&answers[0]), send(&answers[1]));
    let came = [one.status.is_success(), two.status.is_success()];
    assert!(came[0] != came[1], "{one:?} {two:?}");
    for (phone, came) in phones.iter().zip(came) {
        let got = phone.sign_in(&server.browser()).await;
        assert_eq!(got.status.is_success(), came, "{got:?}");
    }
}

/// A passkey opens the one account it was made for. It does not say which: only
/// the way in it belongs to, which is not the ID of the account.
#[tokio::test]
async fn a_passkey_does_not_say_whose_it_is() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    sam(&server, &mut phone).await;
    let user = phone.user.clone().unwrap();
    let user = URL_SAFE_NO_PAD.decode(user.as_str().unwrap()).unwrap();
    assert_eq!(user.len(), 16);
    assert!(!String::from_utf8_lossy(&user).contains("sam"));
}

/// Sam lends out a computer, and somebody else tries to stay in with a passkey of
/// their own, or to take away the one that Sam has.
#[tokio::test]
async fn changing_ways_in_takes_somebody_who_just_showed_who_they_are() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    let sam = sam(&server, &mut phone).await;
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    let id = ways["passkeys"][0]["id"].clone();
    let old = server.core.key("sam", nbk_core::ConnectionKind::Browser);
    let old = server
        .browser()
        .with("authorization", &format!("Bearer {old}"));
    for (step, body) in [
        ("new_passkey", json!({})),
        ("remove_passkey", json!({"id": id})),
    ] {
        let got = old.post(&format!("/auth/{step}"), body).await;
        assert_eq!(got.error(), "prove", "{step}");
    }
    // A passkey is a way to show it.
    let asked = old.post("/auth/passkey", json!({})).await.ok().json();
    let answer = phone.touch(&asked["ask"]);
    let answer = json!({"id": asked["id"], "answer": answer, "prove": true});
    let got = old.post("/auth/passkey_answer", answer).await.ok();
    assert!(!got.headers.contains_key("set-cookie"));
    // The last one stays, although there are codes on paper.
    let got = old.post("/auth/remove_passkey", json!({"id": id})).await;
    assert_eq!(got.error(), "refused");
    // With an app beside it, it can go, and opens nothing after that.
    let new = old
        .post("/auth/new_authenticator", json!({}))
        .await
        .ok()
        .json();
    let digits = nbk_server::code_at(new["secret"].as_str().unwrap(), {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        now.unwrap().as_millis() as i64
    });
    let answer = json!({"id": new["id"], "digits": digits});
    old.post("/auth/new_authenticator_answer", answer)
        .await
        .ok();
    old.post("/auth/remove_passkey", json!({"id": id}))
        .await
        .ok();
    let got = old.post("/auth/remove_passkey", json!({"id": id})).await;
    assert_eq!(got.error(), "not_found");
    assert_eq!(phone.sign_in(&server.browser()).await.error(), "refused");
}

/// Somebody copied a passkey out of a device that counts. The one that is behind is
/// refused, and nobody gets in who only touched it.
#[tokio::test]
async fn a_copied_passkey_is_noticed() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    phone.count = 1;
    sam(&server, &mut phone).await;
    let browser = server.browser();
    phone.count = 5;
    phone.sign_in(&browser).await.ok();
    for behind in [5, 4, 0] {
        phone.count = behind;
        assert_eq!(phone.sign_in(&browser).await.error(), "refused", "{behind}");
    }
    phone.count = 6;
    phone.knows_them = false;
    assert_eq!(phone.sign_in(&browser).await.error(), "refused");
    phone.knows_them = true;
    phone.sign_in(&browser).await.ok();
}

/// Everybody can read whose passkey it is. Only the phone has the key.
#[tokio::test]
async fn another_key_does_not_open_it() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    sam(&server, &mut phone).await;
    let browser = server.browser();
    let mut thief = Phone::new(&server);
    thief.user = phone.user.clone();
    assert_eq!(thief.sign_in(&browser).await.error(), "refused");
    // The right key on a page that is not ours.
    let page = std::mem::replace(&mut phone.page, "https://evil.example".into());
    assert_eq!(phone.sign_in(&browser).await.error(), "refused");
    phone.page = page;
    phone.sign_in(&browser).await.ok();
}

#[tokio::test]
async fn an_address_made_of_numbers_has_no_passkeys() {
    let server = Server::start().await;
    let at = server.at.to_string();
    let browser = server
        .browser()
        .with("host", &at)
        .with("origin", &format!("http://{at}"));
    let got = browser.post("/auth/passkey", json!({})).await;
    assert_eq!(got.error(), "unsupported");
}
