//! The disk in the boathouse, as a folder of everybody's.

use crate::script::Script;
use nbk_core::Level::{Admin, Read, Write};
use nbk_driver::{Value, json};

/// Where it is in the tree.
pub const DISK: &str = "/boathouse disk";

/// Lee connects it, and people look around in it.
pub fn write(s: &mut Script, settings: Value) {
    s.make(s.at(-43, 9, 0), "dana", DISK, "mount", settings);
    s.share(s.at(-43, 9, 5), "dana", DISK, "lee", Admin);
    // Only those who look after the disk or the money need to know what somebody earned.
    let wages = format!("{DISK}/wages");
    let list = |at: &str| json!({ "ref": at });
    s.run(s.at(-43, 9, 6), "dana", "list", list(DISK));
    let limit = json!({ "ref": wages, "on": true });
    s.run(s.at(-43, 9, 7), "dana", "limit", limit);
    s.share(s.at(-43, 9, 8), "dana", &wages, "ines", Write);
    s.share(s.at(-9, 9, 2), "lee", DISK, "claude", Read);
    let drawing = format!("{DISK}/drawings/hull 5/lines.svg");
    for at in ["photos", "drawings", "drawings/hull 5"] {
        s.run(
            s.at(-42, 10, 0),
            "lee",
            "list",
            list(&format!("{DISK}/{at}")),
        );
    }
    let question =
        json!({ "ref": drawing, "text": "Is this the one we built from, or the one before?" });
    s.run(s.at(-12, 11, 0), "sam", "comment", question);
}
