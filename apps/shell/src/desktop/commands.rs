//! What the window of the tray can ask for. `apps/desktop/web/wire.ts` is the other side.
//!
//! Every command here is `(async)`, so that it runs on another thread. Without it, Tauri calls it on
//! the main one and holds the list of its plugins meanwhile. A command that then changes a window
//! hears of that at once on Windows, needs the same list, and waits for itself for good.

use super::{desk::Desk, tray};
use nbk_desktop::{Does, Pause, Tray};
use std::path::PathBuf;
use tauri::{
    AppHandle, State, Wry,
    plugin::{Builder, TauriPlugin},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

type Done<T = ()> = Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A small plugin, so that its commands have a list of their own.
pub(super) fn plugin() -> TauriPlugin<Wry> {
    Builder::new("desktop")
        .invoke_handler(tauri::generate_handler![
            now,
            settings,
            starts,
            pause,
            does,
            bring,
            open_app,
            open_folder,
            close,
            quit,
            fits
        ])
        .build()
}

/// What the window shows.
#[tauri::command(async)]
fn now(desk: State<'_, Desk>) -> Tray {
    desk.tray()
}

#[derive(serde::Serialize)]
struct Settings {
    starts: bool,
}

#[tauri::command(async)]
fn settings(app: AppHandle) -> Settings {
    // Asked of the system each time, because people can change it there as well.
    let starts = app.autolaunch().is_enabled().unwrap_or(false);
    Settings { starts }
}

/// Whether the app starts with the computer.
#[tauri::command(async)]
fn starts(app: AppHandle, on: bool) -> Done {
    let list = app.autolaunch();
    if on { list.enable() } else { list.disable() }.map_err(text)
}

#[tauri::command(async)]
fn pause(desk: State<'_, Desk>, long: Option<Pause>) -> Done {
    desk.pause(long)
}

/// Does what is on a button. Not on the main thread: a dialog that waits would stop everything.
#[tauri::command(async)]
fn does(app: AppHandle, desk: State<'_, Desk>, what: Does) -> Done {
    let done = match what {
        Does::SignIn => {
            super::go(&app, "/");
            Ok(())
        }
        Does::Open { node } => {
            super::go(&app, &format!("/node/{node}"));
            Ok(())
        }
        Does::Sharing { node } => {
            super::go(&app, &format!("/node/{node}?share=node:{node}"));
            Ok(())
        }
        Does::Show { path } => {
            return tauri_plugin_opener::reveal_item_in_dir(path).map_err(text);
        }
        Does::Settings => {
            let page =
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
            return tauri_plugin_opener::open_url(page, None::<&str>).map_err(text);
        }
        Does::Find { folder } => match pick(&app, "Where is it now?") {
            Some(to) => desk.engine()?.moved(&folder, &to),
            None => Ok(()),
        },
        Does::Save { note } => {
            let name = desk.engine()?.status().map_err(text)?;
            let name = name.notes.iter().find_map(|(id, one)| match one {
                nbk_desktop::Note::Kept { name } if *id == note => Some(name.clone()),
                _ => None,
            });
            let file = app.dialog().file().set_file_name(name.unwrap_or_default());
            match file.blocking_save_file().and_then(|to| to.into_path().ok()) {
                Some(to) => desk.engine()?.save(note, &to),
                None => Ok(()),
            }
        }
        Does::Decide { folder, what } => desk.engine()?.decide(&folder, what),
        Does::LetGo { folder } => desk.engine()?.let_go(&folder),
        Does::Again => desk.engine()?.again(),
        Does::Dismiss { note } => desk.engine()?.dismiss(note),
    };
    desk.look();
    done.map_err(text)
}

fn pick(app: &AppHandle, title: &str) -> Option<PathBuf> {
    let folder = app.dialog().file().set_title(title).blocking_pick_folder();
    folder.and_then(|it| it.into_path().ok())
}

/// Asks for a folder and syncs it.
#[tauri::command(async)]
fn bring(app: AppHandle) -> Done {
    match pick(&app, "Which folder?") {
        Some(folder) => super::bring(&app, &folder),
        None => Ok(()),
    }
}

#[tauri::command(async)]
fn open_app(app: AppHandle) {
    super::show(&app);
}

#[tauri::command(async)]
fn open_folder(app: AppHandle, desk: State<'_, Desk>) -> Done {
    let root = desk.root(&app).map_err(text)?;
    tauri_plugin_opener::open_path(root, None::<&str>).map_err(text)
}

#[tauri::command(async)]
fn close(app: AppHandle) {
    tray::hide(&app);
}

#[tauri::command(async)]
fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command(async)]
fn fits(app: AppHandle, height: f64) -> Done {
    tray::fits(&app, height).map_err(text)
}

#[cfg(test)]
mod tests {
    /// See the top of this file. On a Mac nobody would notice.
    #[test]
    fn no_command_runs_while_tauri_holds_its_plugins() {
        let all = include_str!("commands.rs").lines();
        let commands: Vec<&str> = all
            .filter(|line| line.starts_with("#[tauri::command"))
            .collect();
        assert!(commands.len() > 5);
        assert!(
            commands
                .iter()
                .all(|line| *line == "#[tauri::command(async)]")
        );
    }
}
