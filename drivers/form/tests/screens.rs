//! The screens are made for one manifest. This keeps the copy they have in step
//! with the driver: `UPDATE=1 cargo test -p nbk-form --test screens`

use nbk_driver::Driver;
use nbk_form::Forms;
use std::path::Path;

#[test]
fn the_screens_know_this_manifest() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/stand-in/manifest.json");
    let now = serde_json::to_string_pretty(&Forms.manifest()).unwrap() + "\n";
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(&path, &now).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == now,
        "{} is old. Run this again with UPDATE=1",
        path.display()
    );
}
