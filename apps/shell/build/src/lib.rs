//! Build steps, so that an app can depend on the shell and nothing else.
//!
//! Tauri plugins describe themselves to the build script of whoever uses them directly, and Cargo
//! passes that on one step only. Without help, every app would have to repeat the list of plugins.
//! So the shell writes down what its plugins said, and the app hands it to Tauri.

use std::{env, fs, path::Path};
use tauri_build::{Attributes, DefaultPermissionRule, InlinedPlugin};

/// See `apps/shell/src/desktop/commands.rs`.
const DESKTOP: &[&str] = &[
    "now",
    "settings",
    "starts",
    "pause",
    "does",
    "bring",
    "on_disk",
    "show",
    "first",
    "room",
    "keep_here",
    "open_app",
    "open_folder",
    "close",
    "quit",
    "fits",
    "direct",
];
const LINKS: &str = "DEP_NBK_SHELL_PLUGINS";
/// Settings of every app, seen from the folder of one.
const SETTINGS: &str = "../shell/shell.json";

/// The shell's build step.
pub fn shell() {
    let phone = matches!(
        env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("ios" | "android")
    );
    println!("cargo:rustc-check-cfg=cfg(desktop, mobile)");
    println!(
        "cargo:rustc-cfg={}",
        if phone { "mobile" } else { "desktop" }
    );

    let mut said: Vec<String> = env::vars()
        .filter(|(name, _)| name.starts_with("DEP_"))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    said.sort();
    let file = Path::new(&env::var("OUT_DIR").expect("Cargo sets OUT_DIR")).join("plugins");
    fs::write(&file, said.join("\n")).expect("the build folder is writable");
    println!("cargo:PLUGINS={}", file.display());
}

/// An app's build step.
pub fn app() {
    let file = env::var(LINKS).expect("an app depends on nbk-shell directly");
    println!("cargo:rerun-if-changed={file}");
    for line in fs::read_to_string(&file)
        .expect("the shell wrote this file")
        .lines()
    {
        if let Some((name, value)) = line.split_once('=') {
            // SAFETY: a build script has one thread, and nothing has read these yet.
            unsafe { env::set_var(name, value) };
        }
    }
    settings();
    // What the window of the tray can ask for. Tauri lets a page call only what is on a list.
    let desktop = InlinedPlugin::new()
        .commands(DESKTOP)
        .default_permission(DefaultPermissionRule::AllowAllCommands);
    tauri_build::try_build(Attributes::new().plugin("desktop", desktop)).expect("Tauri can build");
}

/// Adds `shell.json` to the app's own settings.
///
/// The `tauri` command does this when it runs the build. Xcode and plain Cargo do not use that
/// command, and without this the page could not reach Rust in what they build.
fn settings() {
    println!("cargo:rerun-if-changed={SETTINGS}");
    if env::var_os("TAURI_CONFIG").is_none() {
        let settings = fs::read_to_string(SETTINGS).expect("apps sit next to the shell");
        // Cargo takes one line, and JSON has no line breaks inside its texts.
        let line = settings.replace(['\r', '\n'], " ");
        println!("cargo:rustc-env=TAURI_CONFIG={line}");
        // SAFETY: as above.
        unsafe { env::set_var("TAURI_CONFIG", line) };
    }
}
