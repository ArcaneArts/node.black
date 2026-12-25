//! Coming in the way an app of ours does, with an authenticator app in a few lines.

use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

fn post(address: &str, path: &str, body: &Value) -> Value {
    let config = ureq::Agent::config_builder().http_status_as_error(false);
    let agent = config.build().new_agent();
    let sent = agent.post(format!("{address}{path}")).send_json(body);
    let mut got = sent.expect("an answer");
    let status = got.status().as_u16();
    let body: Value = got.body_mut().read_json().expect("JSON");
    assert_eq!(status, 200, "{path}: {body}");
    body
}

/// Uses an invitation. Gives what the server said: `user`, `connection`, `key`,
/// and `codes` to come in again.
pub fn let_in(address: &str, code: &str) -> Value {
    let ask = json!({ "code": code });
    let new = post(address, "/auth/new_authenticator", &ask);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.expect("after 1970").as_millis() as i64;
    let secret = new["secret"].as_str().expect("a secret");
    let digits = nbk_server::code_at(secret, now);
    let answer = json!({ "id": new["id"], "digits": digits, "code": code, "app": "A test" });
    post(address, "/auth/new_authenticator_answer", &answer)
}

/// Comes in with a code, as an app with this name.
#[allow(dead_code, reason = "not every test does")]
pub fn with_code(address: &str, code: &Value, app: &str) -> Value {
    post(address, "/auth/code", &json!({ "code": code, "app": app }))
}
