//! The tray, and windows that come and go while the app keeps running.

use tauri::{
    App, AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
};

/// Puts the app in the tray and opens its window.
pub(crate) fn start(app: &mut App) -> tauri::Result<()> {
    let name = name(app.handle());
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "open", format!("Open {name}"), true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", format!("Quit {name}"), true, None::<&str>)?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(&name)
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    window(app.handle())
}

/// Brings the window back, or makes a new one.
pub(crate) fn show(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else if let Err(error) = window(app) {
        eprintln!("could not open a window: {error}");
    }
}

/// Keeps the app alive without a window.
pub(crate) fn on(app: &AppHandle, event: &RunEvent) {
    match event {
        // The last window closed. Syncing goes on, and the tray is how to come back or quit.
        // A code means that someone chose to quit.
        RunEvent::ExitRequested {
            api, code: None, ..
        } => {
            api.prevent_exit();
            // With no window there is nothing to switch to, so it leaves the Dock as well.
            #[cfg(target_os = "macos")]
            let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => show(app),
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
    window.build()?;
    Ok(())
}

fn name(app: &AppHandle) -> String {
    app.config()
        .product_name
        .clone()
        .unwrap_or_else(|| app.package_info().name.clone())
}
