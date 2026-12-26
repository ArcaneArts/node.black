//! Lists what a page may ask for, and brings in the Swift and Kotlin.

const COMMANDS: &[&str] = &[
    "look",
    "may_tell",
    "ask_to_tell",
    "tell",
    "remind",
    "reminders",
    "badge",
    "leave",
    "cover",
    "copy_secret",
    "register_listener",
    "remove_listener",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .ios_path("ios")
        .build();
}
