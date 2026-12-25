//! The icon in the tray, its menu, and the small window it opens.

use super::desk::Desk;
use nbk_desktop::{Area, Glance, Ink, Screen, Tray, draw as picture, spot};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition, Rect, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// The name of the window.
pub(super) const WINDOW: &str = "tray";
const ICON: &str = "main";
/// Twice the size it has in the menu bar of a Mac, for sharp screens.
const SIZE: u32 = 36;
const WIDTH: f64 = 340.0;
/// Text in this window is a little smaller than on a phone, whose layout it uses.
const ZOOM: f64 = 0.9;
/// The least and the most room it takes.
const HEIGHT: (f64, f64) = (150.0, 620.0);

/// What changes in the menu, and where the window belongs.
pub(super) struct Parts {
    line: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    at: Mutex<Option<Rect>>,
    /// When the window went away by itself.
    left: Mutex<Option<Instant>>,
}

/// Puts the icon in the tray.
pub(super) fn begin(app: &AppHandle) -> tauri::Result<()> {
    let name = super::name(app);
    let item = |id: &str, text: &str, on| MenuItem::with_id(app, id, text, on, None::<&str>);
    // On Linux a tray has nothing but this menu, so everything has to be reached from here.
    let line = item("line", "Signed out", false)?;
    let show = item("show", "Show what is going on", true)?;
    let pause = item("pause", "Pause", false)?;
    let menu = Menu::with_items(
        app,
        &[
            &line,
            &PredefinedMenuItem::separator(app)?,
            &show,
            &pause,
            &PredefinedMenuItem::separator(app)?,
            &item("open", &format!("Open {name}"), true)?,
            &item("quit", &format!("Quit {name}"), true)?,
        ],
    )?;
    TrayIconBuilder::with_id(ICON)
        .tooltip(&name)
        .icon(Image::new_owned(
            picture(Glance::SignedOut, SIZE, ink(app), 0),
            SIZE,
            SIZE,
        ))
        .icon_as_template(true)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window(app),
            "pause" => {
                let desk = app.state::<Desk>();
                let long = (!desk.tray().paused).then_some(nbk_desktop::Pause::Open);
                if let Err(error) = desk.pause(long) {
                    eprintln!("could not pause: {error}");
                }
            }
            "open" => super::show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                rect,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                clicked(tray.app_handle(), rect);
            }
        })
        .build(app)?;
    app.manage(Parts {
        line,
        pause,
        at: Mutex::default(),
        left: Mutex::default(),
    });
    // Made now and shown later, so that it is there the moment somebody asks for it.
    window(app).map(|_| ())
}

/// Draws the icon anew.
pub(super) fn draw(app: &AppHandle, glance: Glance, frame: usize) {
    let Some(tray) = app.tray_by_id(ICON) else {
        return;
    };
    let image = Image::new_owned(picture(glance, SIZE, ink(app), frame), SIZE, SIZE);
    // Both at once. One after the other flickers on a Mac.
    if let Err(error) = tray.set_icon_with_as_template(Some(image), true) {
        eprintln!("could not draw the icon: {error}");
    }
}

/// Says it in the words of the menu, and to whoever holds the pointer over the icon.
pub(super) fn say(app: &AppHandle, now: &Tray) {
    let parts = app.state::<Parts>();
    let _ = parts.line.set_text(&now.title);
    let _ = parts
        .pause
        .set_text(if now.paused { "Go on" } else { "Pause" });
    let _ = parts.pause.set_enabled(now.glance != Glance::SignedOut);
    if let Some(tray) = app.tray_by_id(ICON) {
        let _ = tray.set_tooltip(Some(now.line()));
    }
}

/// A Mac takes the black one and makes of it what fits. The others show it as it is.
fn ink(app: &AppHandle) -> Ink {
    let dark = || {
        let window = app.get_webview_window(WINDOW);
        window.and_then(|it| it.theme().ok()) == Some(tauri::Theme::Dark)
    };
    match cfg!(target_os = "macos") || !dark() {
        true => Ink::Black,
        false => Ink::White,
    }
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(WINDOW) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("tray/tray.html".into()))
        .title(super::name(app))
        .inner_size(WIDTH, HEIGHT.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .visible(false);
    // With a frame it has round corners and a shadow like every other window. The page is drawn over
    // the bar of it.
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let window = window.decorations(false).shadow(true);
    let window = window.build()?;
    window.set_zoom(ZOOM)?;
    #[cfg(target_os = "macos")]
    without_buttons(&window)?;

    let of = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => {
            hide(&of);
            let parts = of.state::<Parts>();
            *parts.left.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&of);
        }
        _ => {}
    });
    Ok(window)
}

/// Takes the three buttons of a Mac window away.
#[cfg(target_os = "macos")]
fn without_buttons(window: &WebviewWindow) -> tauri::Result<()> {
    use objc2_app_kit::{NSWindow, NSWindowButton};
    let ns = window.ns_window()?.cast::<NSWindow>();
    // SAFETY: Tauri hands out the window it holds, and this runs on the main thread while the app
    // starts.
    let ns = unsafe { &*ns };
    for one in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = ns.standardWindowButton(one) {
            button.setHidden(true);
        }
    }
    Ok(())
}

fn clicked(app: &AppHandle, rect: Rect) {
    let parts = app.state::<Parts>();
    *parts.at.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
    let open = app
        .get_webview_window(WINDOW)
        .is_some_and(|window| window.is_visible().unwrap_or(false));
    // Pressing the icon takes the focus away, which hides it. Then this press meant "close".
    let just_left = parts
        .left
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|at| at.elapsed() < Duration::from_millis(250));
    if open {
        hide(app);
    } else if !just_left {
        show_window(app);
    }
}

/// Opens the small window under the icon.
pub(super) fn show_window(app: &AppHandle) {
    let show = || -> tauri::Result<()> {
        let window = window(app)?;
        place(app, &window)?;
        window.show()?;
        window.set_focus()
    };
    if let Err(error) = show() {
        eprintln!("could not show the tray: {error}");
    }
}

pub(super) fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.hide();
    }
}

/// Makes the window as high as what is in it. `height` is what the page needs.
pub(super) fn fits(app: &AppHandle, height: f64) -> tauri::Result<()> {
    let window = window(app)?;
    let height = (height * ZOOM).clamp(HEIGHT.0, HEIGHT.1).ceil();
    window.set_size(LogicalSize::new(WIDTH, height))?;
    place(app, &window)
}

/// Puts it at the icon. `spot` has the rules.
fn place(app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
    let parts = app.state::<Parts>();
    let at = *parts.at.lock().unwrap_or_else(|e| e.into_inner());
    let at = at.or_else(|| app.tray_by_id(ICON)?.rect().ok()?);
    let icon = at.map(|rect| {
        let corner = rect.position.to_physical::<f64>(1.0);
        let size = rect.size.to_physical::<f64>(1.0);
        Area {
            x: corner.x,
            y: corner.y,
            width: size.width,
            height: size.height,
        }
    });
    let area = |x: i32, y: i32, width: u32, height: u32| Area {
        x: x.into(),
        y: y.into(),
        width: width.into(),
        height: height.into(),
    };
    let screen = |one: &Monitor| {
        let (at, size, free) = (one.position(), one.size(), one.work_area());
        Screen {
            whole: area(at.x, at.y, size.width, size.height),
            free: area(
                free.position.x,
                free.position.y,
                free.size.width,
                free.size.height,
            ),
            scale: one.scale_factor(),
        }
    };
    // The main one first, for when nobody knows where the icon is.
    let screens: Vec<Screen> = app
        .primary_monitor()?
        .into_iter()
        .chain(app.available_monitors()?)
        .map(|one| screen(&one))
        .collect();
    let size = window
        .outer_size()?
        .to_logical::<f64>(window.scale_factor()?);
    let points = cfg!(target_os = "macos");
    match spot(icon, (size.width, size.height), &screens, points) {
        Some((x, y)) if points => window.set_position(LogicalPosition::new(x, y)),
        Some((x, y)) => window.set_position(PhysicalPosition::new(x, y)),
        None => Ok(()),
    }
}
