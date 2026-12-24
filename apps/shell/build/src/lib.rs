//! Build steps, so that an app can depend on the shell and nothing else.
//!
//! Tauri plugins describe themselves to the build script of whoever uses them directly, and Cargo
//! passes that on one step only. Without help, every app would have to repeat the list of plugins.
//! So the shell writes down what its plugins said, and the app hands it to Tauri.

use std::{env, fs, path::Path};

const LINKS: &str = "DEP_NBK_SHELL_PLUGINS";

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
    tauri_build::build();
}
