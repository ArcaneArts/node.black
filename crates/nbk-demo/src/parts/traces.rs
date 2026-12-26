//! What people leave behind: things in the trash, things that were moved, and
//! who opened what.

use crate::Size;
use crate::script::Script;
use nbk_driver::json;

pub fn write(s: &mut Script) {
    trash(s);
    if s.size == Size::Tiny {
        return;
    }
    let to = |path: &str, to: &str| json!({ "ref": path, "to": to });
    s.run(
        s.at(-43, 8, 30),
        "lee",
        "move",
        to("/workshop/first boats", "/archive"),
    );
    let name =
        json!({ "ref": "/launch/how many kits.ipynb", "name": "how many kits to cut.ipynb" });
    s.run(s.at(-3, 9, 55), "claude", "move", name);
    // Thrown away by mistake, and taken out again.
    let sheet = "/workshop/hull weights.tsv";
    s.trash(s.at(-11, 16, 40), "jo", sheet);
    s.run(
        s.at(-11, 16, 41),
        "jo",
        "restore",
        json!({ "ref": format!("{{{{ref {sheet}}}}}") }),
    );

    for (days, hour, minute, who, path) in [
        (-20, 10, 0, "claude", "/handbook.md"),
        (-19, 9, 16, "claude", "/booking/how it works.md"),
        (-19, 9, 16, "claude", "/booking/001 one row per slot.md"),
        (-19, 9, 16, "claude", "/booking/settings.toml"),
        (-14, 11, 32, "noor", "/launch/photos"),
        (-9, 9, 10, "claude", "/workshop/hull weights.tsv"),
        (-8, 9, 8, "dana", "/workshop/hull weights.tsv"),
        (-7, 11, 0, "mika", "/launch/photos/01 jetty in the fog.jpg"),
        (-7, 11, 5, "dana", "/launch/photos/01 jetty in the fog.jpg"),
        (-6, 10, 45, "ines", "/launch/launch brief.md"),
        (-5, 8, 0, "dana", "/legal/insurance.pdf"),
        (-3, 9, 2, "claude", "/launch/price list.csv"),
        (-2, 16, 40, "jo", "/launch/letter to the waiting list.md"),
        (-2, 16, 58, "sam", "/launch/letter to the waiting list.md"),
        (-1, 8, 15, "sam", "/workshop/stock.csv"),
    ] {
        // A folder is opened by looking at what is in it.
        let op = if path == "/launch/photos" {
            "list"
        } else {
            "read"
        };
        s.run(s.at(days, hour, minute), who, op, json!({ "ref": path }));
    }
    for (minutes, who, path) in [
        (125, "ines", "/workshop/stock.csv"),
        (99, "claude", "/launch/letter to the waiting list.md"),
        (88, "dana", "/launch/letter to the waiting list.md"),
        (40, "claude", "/launch/launch brief.md"),
        (30, "dana", "/launch/launch brief.md"),
    ] {
        s.run(s.ago(minutes), who, "read", json!({ "ref": path }));
    }
}

fn trash(s: &mut Script) {
    let names = "Dipper\nTern\nPlover\nSandpiper\nThe Tidewater 34 (no)\nPip\n";
    s.folder(s.at(-28, 14, 0), "mika", "/launch/name ideas");
    s.text(
        s.at(-28, 14, 2),
        "mika",
        "/launch/name ideas/birds.txt",
        names,
    );
    s.trash(s.at(-26, 9, 0), "mika", "/launch/name ideas");
    if s.size == Size::Tiny {
        return;
    }
    let old = "part,have\n\"Plywood, 4 mm\",12\n\"Epoxy\",3\n";
    s.text(s.at(-45, 7, 41), "lee", "/workshop/stock old.csv", old);
    s.trash(s.at(-45, 7, 48), "lee", "/workshop/stock old.csv");
    let query =
        "select slot, boat, count(*) from rows\ngroup by slot, boat\nhaving count(*) > 1;\n";
    s.text(
        s.at(-5, 15, 40),
        "sam",
        "/booking/two in one boat.sql",
        query,
    );
    s.trash(s.at(-4, 11, 45), "sam", "/booking/two in one boat.sql");
    s.trash(s.at(-6, 17, 55), "noor", "/launch/photos/05 too dark.jpg");
    s.text(
        s.at(-4, 9, 0),
        "dana",
        "/avatars/dana/list.md",
        "- bank\n- ring the harbor office\n- cake\n",
    );
    s.trash(s.ago(55), "dana", "/avatars/dana/list.md");
}
