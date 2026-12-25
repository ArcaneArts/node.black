//! The screens are made for one manifest. This keeps the copy they have in
//! step with the driver.

use nbk_driver::Driver;
use std::path::Path;

#[test]
fn the_screens_know_this_manifest() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/stand-in/manifest.json");
    let now = nbk_domain::Domains::default().manifest();
    let now = serde_json::to_string_pretty(&now).unwrap() + "\n";
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(&path, &now).unwrap();
    }
    let known = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        known == now,
        "run this again with UPDATE=1 to give the screens the new manifest"
    );
}
