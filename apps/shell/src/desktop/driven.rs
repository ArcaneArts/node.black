//! Only in builds for ourselves: a script uses the app, on a computer where somebody is working.
//!
//! With `NBK_DRIVE` set to a folder, no window comes in front, notices are printed and never shown,
//! and nobody is asked for a folder. What is in `main-1.js` runs in the page of the app, `tray-1.js`
//! in the one of the tray, and what comes of it is printed as `main-1: …`. With `NBK_SEEN` as well,
//! everything is shown as usual, for pictures. `apps/desktop/real/run.sh` uses it.

use nbk_desktop::Show;
use std::{fs, path::PathBuf, thread, time::Duration};
use tauri::{AppHandle, Manager, Wry, utils::config::BackgroundThrottlingPolicy};

type Window<'a> = tauri::WebviewWindowBuilder<'a, Wry, AppHandle>;

fn folder() -> Option<PathBuf> {
    cfg!(debug_assertions).then(|| std::env::var_os("NBK_DRIVE").map(PathBuf::from))?
}

/// Whether a script is at work, and nobody may notice.
pub(super) fn is() -> bool {
    folder().is_some() && std::env::var_os("NBK_SEEN").is_none()
}

/// Lets a page go on at full speed where nobody sees it.
pub(super) fn awake<'a>(window: Window<'a>) -> Window<'a> {
    match is() {
        true => window.background_throttling(BackgroundThrottlingPolicy::Disabled),
        false => window,
    }
}

/// The folder a script chooses, in place of a person: what is written in `pick`.
pub(super) fn pick() -> Option<PathBuf> {
    let name = fs::read_to_string(folder()?.join("pick")).ok()?;
    Some(name.trim().into())
}

/// What a person would see.
pub(super) fn notice(one: &Show) {
    println!("notice: {} | {}", one.title, one.body);
}

/// Runs whatever is put in the folder, one after the other.
pub(super) fn begin(app: &AppHandle) {
    let Some(folder) = folder() else { return };
    let app = app.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(100));
            let files = fs::read_dir(&folder).into_iter().flatten().flatten();
            let mut files: Vec<_> = files.map(|one| one.path()).collect();
            files.retain(|one| one.extension().is_some_and(|it| it == "js"));
            files.sort();
            for file in files {
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                let window = app.get_webview_window(name.split('-').next().unwrap_or_default());
                let (Some(window), Ok(script)) = (window, fs::read_to_string(&file)) else {
                    continue;
                };
                let _ = fs::remove_file(&file);
                let _ = window.eval(format!(
                    "{{ const say = (it) => window.__TAURI__.core.invoke('said', {{ line: '{name}: ' + it }}); \
                     (async () => {{ {script} }})().then((it) => say(JSON.stringify(it) ?? 'done'), (e) => say('failed, ' + e)); }}"
                ));
            }
        }
    });
}
