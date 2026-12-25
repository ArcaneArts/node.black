//! Writes every tray icon as raw pixels, to look at: `cargo run -p nbk-desktop --example icons -- <folder>`.
//! Each file is `<name>-<size>.rgba`.

use nbk_desktop::{Glance, Ink, draw};
use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let folder = PathBuf::from(env::args().nth(1).unwrap_or_else(|| "icons".into()));
    fs::create_dir_all(&folder)?;
    let all = [
        ("in-step", Glance::InStep, 0),
        ("moving-0", Glance::Moving, 0),
        ("moving-1", Glance::Moving, 1),
        ("moving-2", Glance::Moving, 2),
        ("stuck", Glance::Stuck, 0),
        ("paused", Glance::Paused, 0),
        ("offline", Glance::Offline, 0),
    ];
    for (name, glance, frame) in all {
        for (ink, word) in [(Ink::Black, "black"), (Ink::Edged, "white")] {
            for size in [36, 216] {
                let file = folder.join(format!("{name}-{word}-{size}.rgba"));
                fs::write(file, draw(glance, size, ink, frame))?;
            }
        }
    }
    Ok(())
}
