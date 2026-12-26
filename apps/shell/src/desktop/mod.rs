//! What only a computer has: the tray, folders on the disk, notices, and windows that come and go
//! while the app keeps running.
//!
//! An app for one job has a window and nothing else of this. The main app syncs and tells for all.
//!
//! What it decides is in `nbk-desktop`, which has no windows and can be tested. This asks the
//! system and draws.

mod commands;
mod desk;
mod driven;
#[cfg(target_os = "macos")]
mod finder;
pub(crate) mod git;
pub(crate) mod near;
mod notices;
mod tray;

use crate::{is_main, line, links};
pub(crate) use nbk_desktop::computer;
use nbk_desktop::{Opens, Show};
use std::path::Path;
use tauri::{App, AppHandle, Builder, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, Wry};

/// Said by the system when it starts the app with the computer. Then no window opens.
const QUIET: &str = "--quiet";

/// The plugins only a computer has.
pub(crate) fn plugins(builder: Builder<Wry>) -> Builder<Wry> {
    // Started with the computer, it leaves in front whatever is there.
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(!is_quiet() && !driven::is());
    // Has to be the first plugin. Opening the app twice shows the window that is there, and on
    // Windows and Linux a link arrives as a second start. One that a script uses is not that app.
    let builder = match driven::is() {
        true => builder,
        false => builder.plugin(tauri_plugin_single_instance::init(
            |app, args, _| match args.iter().skip(1).find(|arg| arg.contains(':')) {
                Some(link) => open(app, link),
                None if args.iter().any(|arg| arg == QUIET) => {}
                None => show(app),
            },
        )),
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::Builder::new().arg(QUIET).build())
        .plugin(commands::plugin())
}

fn is_quiet() -> bool {
    std::env::args().any(|arg| arg == QUIET)
}

/// Before the app starts. Started with the computer, it never shows up in the Dock.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn before(app: &mut App) {
    #[cfg(target_os = "macos")]
    if is_quiet() || driven::is() {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}

/// Puts the app in the tray and opens its window.
pub(crate) fn start(app: &mut App) -> tauri::Result<()> {
    let handle = app.handle().clone();
    if is_main(&handle) {
        // The page of the tray asks the desk, and the desk draws in the tray.
        let watch = desk::begin(&handle)?;
        tray::begin(&handle)?;
        notices::begin(&handle);
        #[cfg(target_os = "macos")]
        finder::begin(&handle);
        watch();
    }
    driven::begin(&handle);
    if is_quiet() {
        return Ok(());
    }
    window(&handle)?;
    if let Some(link) = std::env::args().skip(1).find(|arg| arg.contains(':')) {
        open(&handle, &link);
    }
    Ok(())
}

/// Brings the window back, or makes a new one.
pub(crate) fn show(app: &AppHandle) {
    let there = app.get_webview_window("main");
    if driven::is() && there.is_some() {
        return;
    }
    #[cfg(target_os = "macos")]
    if !driven::is() {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    }
    if let Some(window) = there {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else {
        // On a thread of its own. Windows stops for good if a window is made while it handles an
        // event, such as a press in the menu of the tray.
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(error) = window(&app) {
                eprintln!("could not open a window: {error}");
            }
        });
    }
}

/// Opens a link that came from outside.
pub(crate) fn open(app: &AppHandle, link: &str) {
    use nbk_desktop::{Link, read_link};
    match read_link(link, line::address(app).as_ref()) {
        Some(Link::Here(to)) => go(app, &to),
        Some(Link::Home) => show(app),
        Some(Link::OtherServer { server, .. }) => {
            show(app);
            notices::show(
                app,
                Show {
                    id: "other server".into(),
                    title: "That link is for another server".into(),
                    body: format!("It leads to {server}, where you are not signed in."),
                    opens: Opens::Page("/".into()),
                    quiet: false,
                },
            );
        }
        // Such as the path of a file, on Windows.
        None => show(app),
    }
}

/// Somebody is signed in, and this is what their computer holds. The tray, the folders and the
/// notices are about that from now on. The device has to be started. With nothing, nobody is, and
/// an error says why there is no device although somebody is.
pub(crate) fn follow(app: &AppHandle, device: Result<Option<nbk_sync::Device>, String>) {
    let engine = |device| {
        let engine = nbk_desktop::Real::new(device, crate::clock::moment);
        std::sync::Arc::new(engine) as std::sync::Arc<dyn nbk_desktop::Engine>
    };
    // An app for one job has no tray, and no folders.
    if let Some(desk) = app.try_state::<desk::Desk>() {
        desk.follow(device.map(|device| device.map(engine)));
    }
}

/// Shows an address in the window of the app.
pub(crate) fn go(app: &AppHandle, to: &str) {
    #[cfg(debug_assertions)]
    println!("opens {to}");
    links::come(app, to);
    show(app);
}

/// Syncs a folder somebody chose, and says what came of it. Gives its name in the tree.
pub(crate) fn bring(
    app: &AppHandle,
    folder: &Path,
    into: Option<&nbk_core::NodeId>,
) -> Result<String, String> {
    let name = folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy();
    let desk = app.state::<desk::Desk>();
    let done = desk.engine().and_then(|engine| {
        engine
            .bring(folder, into)
            .map_err(|error| error.to_string())
    });
    desk.look();
    let one = match &done {
        Ok(it) => Show {
            id: format!("brought {}", it.node),
            title: format!("{} is syncing", it.name),
            // Nobody has to guess who can see it now.
            body: match it.mine {
                true => format!("It is in {}, and only you can open it.", it.place),
                false => format!("It is in {}, for everybody who can open that.", it.place),
            },
            opens: Opens::Page(format!("/node/{}", it.node)),
            quiet: false,
        },
        Err(why) => Show {
            id: "not brought".into(),
            title: format!("{name} cannot be synced"),
            body: why.clone(),
            opens: Opens::Tray,
            quiet: false,
        },
    };
    notices::show(app, one);
    done.map(|it| it.name)
}

/// What somebody has in front of them, if it is this app.
fn looking_at(app: &AppHandle) -> Option<String> {
    let window = app.get_webview_window("main")?;
    let url = window.is_focused().ok()?.then(|| window.url().ok())??;
    Some(url.path().to_owned())
}

/// Somebody pressed a notice.
fn pressed(app: &AppHandle, opens: &Opens) {
    match opens {
        Opens::Page(to) => go(app, to),
        Opens::Tray => tray::show_window(app),
    }
}

/// Keeps the app alive without a window.
pub(crate) fn on(app: &AppHandle, event: &RunEvent) {
    match event {
        // The last window closed. Syncing goes on, and the tray is how to come back or quit.
        // A code means that someone chose to quit. An app for one job has no tray, so it ends with
        // its window, except on a Mac, where apps stay in the Dock.
        RunEvent::ExitRequested {
            api, code: None, ..
        } if is_main(app) || cfg!(target_os = "macos") => api.prevent_exit(),
        // With no window there is nothing to switch to, so it leaves the Dock as well. The window
        // of the tray is always there and does not count.
        #[cfg(target_os = "macos")]
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label == "main" && is_main(app) => {
            let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => show(app),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => urls.iter().for_each(|url| open(app, url.as_str())),
        _ => {}
    }
    let _ = app;
}

fn window(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title(name(app))
        .inner_size(1120.0, 760.0)
        .min_inner_size(360.0, 480.0);
    // No bar of its own on a Mac. The three buttons sit on the page.
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    let window = match driven::is() {
        true => driven::awake(window.focused(false).always_on_bottom(true)),
        false => window,
    };
    window.build()?;
    Ok(())
}

fn name(app: &AppHandle) -> String {
    app.config()
        .product_name
        .clone()
        .unwrap_or_else(|| app.package_info().name.clone())
}
