//! Passkeys, with an authenticator in software that somebody else wrote.

use crate::client::{Client as Browser, Got, Server};
use nbk_driver::async_trait;
use passkey::authenticator::{Authenticator, UiHint, UserCheck, UserValidationMethod};
use passkey::client::{Client, DefaultClientData};
use passkey::crypto::rust_crypto::RustCryptoBackend;
use passkey::types::Passkey;
use passkey::types::ctap2::{Aaguid, Ctap2Error};
use serde_json::{Value, json};
use url::Url;

/// Somebody who touches the sensor whenever they are asked.
struct Touch;

#[async_trait]
impl UserValidationMethod for Touch {
    type PasskeyItem = Passkey;

    async fn check_user<'a>(
        &self,
        _: UiHint<'a, Passkey>,
        presence: bool,
        verification: bool,
    ) -> Result<UserCheck, Ctap2Error> {
        Ok(UserCheck {
            presence,
            verification,
        })
    }
    fn is_presence_enabled(&self) -> bool {
        true
    }
    fn is_verification_enabled(&self) -> Option<bool> {
        Some(true)
    }
}

struct Phone {
    /// The one passkey it has.
    key: Option<Passkey>,
    page: Url,
}

/// The part of it that a browser talks to.
macro_rules! sensor {
    ($phone:expr) => {{
        let aaguid = Aaguid::new_empty();
        let key = $phone.key.clone();
        let sensor = Authenticator::new(aaguid, key, Touch, RustCryptoBackend);
        Client::new(sensor).allows_insecure_localhost(true)
    }};
}

impl Phone {
    fn new(server: &Server) -> Self {
        Self {
            key: None,
            page: server.origin().parse().expect("an address"),
        }
    }

    /// Makes a passkey, as `navigator.credentials.create` does.
    async fn make(&mut self, ask: &Value) -> Value {
        let ask = serde_json::from_value(ask.clone()).expect("what a browser takes");
        let mut sensor = sensor!(self);
        let made = sensor.register(&self.page, ask, DefaultClientData).await;
        self.key = sensor.authenticator().store().clone();
        serde_json::to_value(made.expect("a passkey")).expect("JSON")
    }

    /// Uses it, as `navigator.credentials.get` does.
    async fn touch(&mut self, ask: &Value) -> Value {
        let ask = serde_json::from_value(ask.clone()).expect("what a browser takes");
        let mut sensor = sensor!(self);
        let used = sensor
            .authenticate(&self.page, ask, DefaultClientData)
            .await;
        self.key = sensor.authenticator().store().clone();
        serde_json::to_value(used.expect("an answer")).expect("JSON")
    }

    async fn sign_in(&mut self, browser: &Browser<'_>) -> Got {
        let asked = browser.post("/auth/passkey", json!({})).await.ok().json();
        let answer = self.touch(&asked["ask"]).await;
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
    let answer = phone.make(&asked["ask"]).await;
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
    assert_eq!(
        (&ways["password"], &ways["passkeys"][0]["name"]),
        (&json!(false), &json!("Phone"))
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
    let answer = phone.touch(&asked["ask"]).await;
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

#[tokio::test]
async fn nobody_locks_themselves_out() {
    let server = Server::start().await;
    let mut phone = Phone::new(&server);
    let sam = sam(&server, &mut phone).await;
    let ways = sam.post("/auth/ways", json!({})).await.ok().json();
    let id = json!({"id": ways["passkeys"][0]["id"]});
    assert_eq!(
        sam.post("/auth/remove_passkey", id.clone()).await.error(),
        "refused"
    );
    let password = json!({"password": "a long sentence"});
    sam.post("/auth/set_password", password).await.ok();
    sam.post("/auth/remove_passkey", id.clone()).await.ok();
    assert_eq!(
        sam.post("/auth/remove_passkey", id).await.error(),
        "not_found"
    );
    assert_eq!(phone.sign_in(&server.browser()).await.error(), "refused");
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
