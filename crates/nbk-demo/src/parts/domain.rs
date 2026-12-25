//! The domain of the new boat. It belongs to nobody, and nothing outside this
//! computer hears of it.

use super::content;
use crate::script::Script;
use nbk_driver::json;

/// Its path. It is called what the domain is called.
pub const DOMAIN: &str = "/launch/plover.example";

pub fn write(s: &mut Script) {
    let file = json!({ "name": "plover.example" });
    s.make(s.at(-28, 14, 0), "mika", DOMAIN, "domain", file);
    let call = |action: &str, input| json!({ "ref": DOMAIN, "action": action, "input": input });
    // Where it was before, somebody pressed "Export".
    let zone = json!({ "text": content!("plover.zone") });
    s.run(s.at(-28, 14, 5), "mika", "call", call("bring_in", zone));
    for host in ["ns1", "ns2"] {
        let known = json!({ "host": format!("{host}.plover.example"), "ipv4": "192.0.2.53" });
        s.run(
            s.at(-28, 14, 20),
            "mika",
            "call",
            call("save_server", known),
        );
    }
    let details = json!({
        "registrar": "Names and Sons",
        "manage": "https://names-and-sons.example/domains",
        "runs_out": "{{iso 32}}",
        "cost": 14.9,
        "currency": "EUR",
        "contact": "mika@tidewater.example",
    });
    s.run(s.at(-28, 14, 30), "mika", "call", call("details", details));
    let guest = json!({
        "name": "guest", "type": "A", "value": "192.168.4.20",
        "note": "Only for the open day, in our own network",
    });
    s.run(s.at(-6, 10, 10), "jo", "call", call("add", guest));
}
