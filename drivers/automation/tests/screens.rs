//! The screens are made for one manifest. This keeps the copy they have in step
//! with the driver.

use nbk_driver::Driver;

#[test]
fn the_screens_know_this_manifest() {
    let known = include_str!("../web/stand-in/manifest.json");
    let now = nbk_automation::Automations.manifest();
    assert!(
        serde_json::from_str::<nbk_driver::Manifest>(known).ok() == Some(now),
        "make it again: cargo run -q -p nbk-automation --example manifest > drivers/automation/web/stand-in/manifest.json"
    );
}
