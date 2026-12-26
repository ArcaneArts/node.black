//! One sign-in for all of our apps on a phone. Whoever signs in leaves it for the others, and an app in
//! which nobody is signed in offers to go on with it. It is one key, so signing out in one of them
//! signs out all of them, and an account has one line for the phone.

use super::{Fail, Line, Now, Place, Reply, file, keys};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(not(target_os = "ios"))]
mod kept {
    //! Nowhere else can our apps keep something for each other yet.
    pub(super) fn keep_together(_: Option<&str>) {}
    pub(super) fn together() -> Option<String> {
        None
    }
}
#[cfg(target_os = "ios")]
use tauri_plugin_nbk_phone as kept;

#[derive(Serialize, Deserialize)]
struct Together {
    #[serde(flatten)]
    place: Place,
    key: String,
    /// What the person is called.
    who: String,
}

fn found() -> Option<Together> {
    serde_json::from_str(&kept::together()?).ok()
}

/// Leaves the sign-in of this app for the others. In the background, because it asks the server who
/// it is.
pub(super) fn leave(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let line = app.state::<Line>();
        let (place, key) = {
            let now = line.now.read().await;
            (now.place.clone(), now.key.clone())
        };
        let (Some(place), Some(key)) = (place, key) else {
            return;
        };
        let Ok(server) = line.server().await else {
            return;
        };
        let Ok(me) = server.run("me", &Map::new()).await else {
            return;
        };
        let who = me["user"]["name"].as_str().unwrap_or_default().to_owned();
        let all = serde_json::to_string(&Together { place, key, who });
        kept::keep_together(all.ok().as_deref());
    });
}

/// That key is over, so nobody goes on with it. Another one stays.
pub(super) fn over(key: &str) {
    if found().is_some_and(|it| it.key == key) {
        kept::keep_together(None);
    }
}

/// Who is signed in next door. Never the key.
#[derive(Serialize)]
pub(crate) struct Offer {
    #[serde(flatten)]
    place: Place,
    who: String,
}

/// What this app could go on with.
#[tauri::command]
pub(crate) async fn next_door() -> Option<Offer> {
    let Together { place, who, .. } = found()?;
    Some(Offer { place, who })
}

/// Goes on with it, if the server still knows the key.
#[tauri::command]
pub(crate) async fn go_on(app: AppHandle, line: State<'_, Line>) -> Reply<Place> {
    let over = || Fail::Said(serde_json::json!({ "error": "signed_out" }));
    let Together { mut place, key, .. } = found().ok_or_else(over)?;
    #[cfg(target_os = "ios")]
    super::may_go_near(&place.address).await?;
    let mut server = line.stranger(place.address.clone());
    server.key = Some(key.clone());
    let me = match server.run("me", &Map::<String, Value>::new()).await {
        Err(e) if e.signed_out() => {
            self::over(&key);
            return Err(e);
        }
        done => done?,
    };
    place.user = me["user"]["id"].as_str().map(str::to_owned);
    let kept = serde_json::to_vec(&place).map_err(Fail::here)?;
    fs::write(file(&app)?, kept).map_err(Fail::here)?;
    keys::keep(&app, Some(&key)).map_err(Fail::here)?;
    *line.now.write().await = Now {
        place: Some(place.clone()),
        key: Some(key),
    };
    let _ = app.emit("signed-in", ());
    Ok(place)
}
