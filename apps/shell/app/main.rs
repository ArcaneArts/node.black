//! Starts the app on a computer. Phones start it through the library.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "lib.rs"]
mod app;

fn main() {
    app::run();
}
