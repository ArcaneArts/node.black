//! Prints what automations bring, for the made-up server that its screens are
//! tried on.
//!
//! `cargo run -q -p nbk-automation --example manifest > drivers/automation/web/stand-in/manifest.json`

use nbk_driver::Driver as _;

fn main() {
    let manifest = nbk_automation::Automations.manifest();
    match serde_json::to_string_pretty(&manifest) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("{e}"),
    }
}
