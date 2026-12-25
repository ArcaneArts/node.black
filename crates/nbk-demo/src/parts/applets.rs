//! Two small apps. An AI wrote both over MCP, on this very organization, with a
//! brief of two sentences and nothing to go by but the guide it finds there. They
//! are here as it left them.

use super::content;
use crate::Size;
use crate::script::Script;

pub fn write(s: &mut Script) {
    if s.size == Size::Tiny {
        return;
    }
    // Shows a table and changes it.
    s.text(
        s.at(-4, 16, 20),
        "lee's ai",
        "/workshop/where the hulls are.applet",
        content!("workshop/where the hulls are.applet"),
    );
    // Puts a calendar and a table together.
    s.text(
        s.at(-1, 11, 45),
        "claude",
        "/booking/out today.applet",
        content!("booking/out today.applet"),
    );
}
