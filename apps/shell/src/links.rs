//! What comes from outside: links that open the app, such as `nbk-calendar:/node/k29x`, a tapped
//! notice, and what other apps share with us on a phone.
//!
//! It may be what started the app, and then no page is there to hear about it. So it waits until the
//! page asks. Links on Android and everything shared wait in the phone plugin.

use std::sync::Mutex;
use tauri::{AppHandle, State};

/// A link nobody has looked at yet. A newer one takes its place.
pub(crate) struct Waiting(Mutex<Option<String>>);

impl Default for Waiting {
    fn default() -> Self {
        // For our own checks: a simulator asks a person before it opens a link.
        let first = cfg!(debug_assertions).then(|| std::env::var("NBK_OPEN").ok());
        Self(Mutex::new(first.flatten()))
    }
}

/// A file from another app. The page only gets a name for it, as if it had handed it over itself.
#[derive(serde::Serialize)]
pub(crate) struct File {
    handed: String,
    name: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    size: u64,
}

/// What another app shared.
#[derive(serde::Serialize)]
pub(crate) struct Shared {
    text: Option<String>,
    title: Option<String>,
    files: Vec<File>,
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Arrived {
    link: Option<String>,
    shared: Vec<Shared>,
}

/// Everything that is waiting, once.
#[tauri::command]
pub(crate) async fn arrived(
    app: AppHandle,
    waiting: State<'_, Waiting>,
) -> Result<Arrived, String> {
    let link = waiting.0.lock().ok().and_then(|mut one| one.take());
    #[cfg(desktop)]
    {
        let _ = app;
        Ok(Arrived {
            link,
            shared: Vec::new(),
        })
    }
    #[cfg(mobile)]
    phone::arrived(&app, link).await
}

/// Leads the page to a link or an address, now or as soon as there is a page. On Android the plugin
/// does this.
#[cfg(not(target_os = "android"))]
pub(crate) fn come(app: &AppHandle, to: &str) {
    use tauri::{Emitter, Manager};
    #[cfg(debug_assertions)]
    println!("links: opened with {to}");
    if let Ok(mut one) = app.state::<Waiting>().0.lock() {
        *one = Some(to.to_owned());
    }
    let _ = app.emit("arrived", ());
}

/// Shows the share sheet of a phone. Files are named the way [`crate::handed`] names them, with the
/// name they get outside.
#[tauri::command]
pub(crate) async fn share(
    app: AppHandle,
    text: Option<String>,
    url: Option<String>,
    files: Vec<(String, String)>,
) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        let _ = (app, text, url, files);
        Err("only a phone has a share sheet".into())
    }
    #[cfg(mobile)]
    phone::share(&app, text.as_deref(), url.as_deref(), files).await
}

#[cfg(mobile)]
mod phone {
    use super::{Arrived, File, Shared};
    use crate::handed;
    use std::{fs, path::PathBuf};
    use tauri::AppHandle;
    use tauri_plugin_nbk_phone::PhoneExt;

    fn why(error: impl ToString) -> String {
        error.to_string()
    }

    pub(super) async fn arrived(app: &AppHandle, link: Option<String>) -> Result<Arrived, String> {
        let found = app.phone().arrived().await.map_err(why)?;
        let folder = handed::folder(app).map_err(why)?;
        let take = |file: tauri_plugin_nbk_phone::File| {
            let handed = handed::take(&folder, &file.path).ok()?;
            Some(File {
                size: fs::metadata(folder.join(&handed)).ok()?.len(),
                handed,
                name: file.name,
                kind: file.kind.filter(|k| !k.is_empty()),
            })
        };
        #[cfg(debug_assertions)]
        println!("links: the phone has {:?}, and Tauri {link:?}", found.link);
        let shared = found.shared.into_iter().map(|one| Shared {
            text: one.text.filter(|t| !t.is_empty()),
            title: one.title.filter(|t| !t.is_empty()),
            files: one.files.into_iter().filter_map(take).collect(),
        });
        Ok(Arrived {
            link: found.link.or(link),
            shared: shared.collect(),
        })
    }

    pub(super) async fn share(
        app: &AppHandle,
        text: Option<&str>,
        url: Option<&str>,
        files: Vec<(String, String)>,
    ) -> Result<bool, String> {
        let folder = handed::folder(app).map_err(why)?;
        let named = files.iter().map(|(handed, name)| {
            let file = handed::file(&folder, handed).ok_or(std::io::ErrorKind::InvalidInput)?;
            // The other app sees this name, so the file gets it, in a folder of its own.
            let name = name.replace(['/', '\\'], "_");
            let own = folder.join(format!("{handed}-out"));
            fs::create_dir_all(&own)?;
            let to = own.join(if name.trim_matches('.').is_empty() {
                "file"
            } else {
                &name
            });
            fs::rename(file, &to)?;
            Ok(to)
        });
        let named: Vec<PathBuf> = named.collect::<std::io::Result<_>>().map_err(why)?;
        let done = app.phone().share(text, url, &named).await;
        done.map_err(why)
    }
}
