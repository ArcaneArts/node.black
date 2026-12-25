//! The screens are tried without a server, with a copy of the manifest.

use nbk_calendar::Calendars;
use nbk_driver::Driver;

#[test]
fn the_screens_have_the_manifest_of_this_driver() {
    let copy: serde_json::Value =
        serde_json::from_str(include_str!("../web/stand-in/manifest.json")).unwrap();
    let own = serde_json::to_value(Calendars::default().manifest()).unwrap();
    assert!(
        copy == own,
        "make it again: cargo run -p nbk-calendar --example manifest > drivers/calendar/web/stand-in/manifest.json"
    );
}
