//! Getting a key for a program.

use crate::{How, broken, gone};
use nbk_core::{Error, Result, User};
use nbk_driver::Value;
use reqwest::header;
use url::Url;

/// Signs a person in with their password. The program gets a key of its own, which
/// is in the list on their account under the name of `program`, and can be turned
/// off there. The password is not needed again.
pub fn sign_in(
    address: &Url,
    how: &How,
    user: &str,
    password: &str,
    program: &str,
) -> Result<(User, String)> {
    let url = address.join("/auth/password").map_err(broken)?;
    let body = serde_json::json!({ "user": user, "password": password, "app": program });
    let ask = how
        .http
        .post(url)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.to_string());
    let (done, wait) = std::sync::mpsc::sync_channel(1);
    how.runtime.spawn(async move {
        let answer = async {
            let answer = ask.send().await.map_err(|_| gone())?;
            let good = answer.status().is_success();
            let bytes = answer.bytes().await.map_err(|_| gone())?;
            Ok((good, bytes))
        };
        let _ = done.send(answer.await);
    });
    let (good, bytes) = wait.recv().unwrap_or_else(|_| Err(gone()))?;
    let said: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if !good {
        // Also "too many tries", which says how long to wait.
        let no = serde_json::from_value::<Error>(said);
        return Err(no.unwrap_or_else(|_| gone()));
    }
    let user = serde_json::from_value(said["user"].clone()).map_err(|_| gone())?;
    let key = said["key"].as_str().ok_or_else(gone)?;
    Ok((user, key.to_owned()))
}
