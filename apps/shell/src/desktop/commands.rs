//! What the window of the tray can ask for. `apps/desktop/web/wire.ts` is the other side.
//!
//! Every command here is `(async)`, so that it runs on another thread. Without it, Tauri calls it on
//! the main one and holds the list of its plugins meanwhile. A command that then changes a window
//! hears of that at once on Windows, needs the same list, and waits for itself for good.

use super::{desk::Desk, driven, near, tray};
use crate::line;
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

/// Does something that waits, for the server or for a person, without holding up the other
/// commands. On a computer with two cores, two of them would be all there are.
fn waits<T>(work: impl FnOnce() -> T) -> T {
    tokio::task::block_in_place(work)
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
            on_disk,
            show,
            first,
            room,
            keep_here,
            open_app,
            open_folder,
            close,
            quit,
            fits,
            direct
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
    near: near::Nearby,
}

#[tauri::command(async)]
fn settings(app: AppHandle) -> Settings {
    // Asked of the system each time, because people can change it there as well.
    let starts = app.autolaunch().is_enabled().unwrap_or(false);
    let near = near::state();
    Settings { starts, near }
}

/// Whether computers in the same network and this one pass files to each other.
#[tauri::command(async)]
fn direct(desk: State<'_, Desk>, on: bool) {
    desk.pass_directly(on);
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
    waits(|| do_it(app, &desk, what))
}

fn do_it(app: AppHandle, desk: &Desk, what: Does) -> Done {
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
            Some(to) => desk.engine()?.moved(folder, &to),
            None => Ok(()),
        },
        Does::Save { note } => {
            let name = desk.engine()?.status().map_err(text)?;
            let name = name.notes.iter().find_map(|(id, one)| match one {
                nbk_desktop::Note::Kept { name, .. } if *id == note => Some(name.clone()),
                _ => None,
            });
            let file = app.dialog().file().set_file_name(name.unwrap_or_default());
            match file.blocking_save_file().and_then(|to| to.into_path().ok()) {
                Some(to) => desk.engine()?.save(note, &to),
                None => Ok(()),
            }
        }
        Does::Decide { folder, what } => desk.engine()?.decide(folder, what),
        Does::LetGo { folder } => return desk.let_go(folder).inspect(|()| desk.look()),
        Does::PutAway { folder } => desk.engine()?.put_away(folder),
        Does::Again => desk.engine()?.again(),
        Does::GiveBack => desk.engine()?.give_back(),
        Does::Dismiss { note } => desk.engine()?.dismiss(note),
    };
    desk.look();
    done.map_err(text)
}

fn pick(app: &AppHandle, title: &str) -> Option<PathBuf> {
    let chosen = driven::pick();
    if driven::is() || chosen.is_some() {
        return chosen;
    }
    let folder = app.dialog().file().set_title(title).blocking_pick_folder();
    folder.and_then(|it| it.into_path().ok())
}

/// Asks for a folder and syncs it: into a place in the tree, or into this person's own folder.
/// Gives its name there, or nothing if they changed their mind.
#[tauri::command(async)]
fn bring(app: AppHandle, into: Option<nbk_core::NodeId>) -> Done<Option<String>> {
    waits(|| {
        let folder = pick(&app, "Which folder?");
        let brought = folder.map(|folder| super::bring(&app, &folder, into.as_ref()));
        brought.transpose()
    })
}

/// Whether to ask this person now what should always be on this computer.
#[tauri::command(async)]
fn first(app: AppHandle, desk: State<'_, Desk>) -> bool {
    !desk.is_broken() && line::user(&app).is_some_and(|user| !desk.has_asked(&user))
}

/// How many bytes are free where the folders are. Nothing if the system does not say.
#[tauri::command(async)]
fn room(app: AppHandle, desk: State<'_, Desk>) -> Option<u64> {
    nbk_desktop::free(&desk.root(&app).ok()?)
}

/// What they chose, and whether the app starts with the computer.
#[tauri::command(async)]
fn keep_here(
    app: AppHandle,
    desk: State<'_, Desk>,
    nodes: Vec<nbk_core::NodeId>,
    starts: bool,
) -> Done {
    let user = line::user(&app).ok_or("You are signed out")?;
    waits(|| desk.keep_here(user, &nodes))?;
    if starts {
        app.autolaunch().enable().map_err(text)?;
    }
    Ok(())
}

/// Which nodes are folders on this disk, for the page of the app.
#[tauri::command(async)]
fn on_disk(desk: State<'_, Desk>) -> Vec<nbk_core::NodeId> {
    let folders = desk.tray().folders;
    folders.into_iter().map(|one| one.node).collect()
}

/// Shows the folder of a node in Finder, or whatever this system has.
#[tauri::command(async)]
fn show(desk: State<'_, Desk>, node: nbk_core::NodeId) -> Done {
    let folders = desk.tray().folders;
    let found = folders.into_iter().find(|one| one.node == node);
    let folder = found.ok_or("It is not on this disk")?;
    tauri_plugin_opener::reveal_item_in_dir(folder.path).map_err(text)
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
