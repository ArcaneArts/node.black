//! The folders, who can open them, and links from one place to another.

use crate::Size;
use crate::script::Script;
use crate::when::LAUNCH;
use nbk_core::Level::{Admin, Read, Write};
use nbk_driver::json;

pub fn write(s: &mut Script) {
    for (days, hour, who, path) in [
        (-61, 10, "dana", "/company"),
        (-60, 10, "dana", "/workshop"),
        (-56, 9, "dana", "/legal"),
        (-53, 9, "dana", "/money"),
        (-40, 9, "dana", "/booking"),
        (-30, 9, "dana", "/launch"),
        (-14, 10, "mika", "/launch/photos"),
    ] {
        s.folder(s.at(days, hour, 0), who, path);
    }

    // Everybody who works here can change most things.
    for (days, user, level) in [
        (-61, "ines", Write),
        (-60, "lee", Write),
        (-60, "sam", Write),
        (-59, "mika", Write),
        (-59, "jo", Read),
    ] {
        s.share(s.at(days, 14, 0), "dana", "/", user, level);
    }
    // And each of them runs a part of it.
    s.share(s.at(-60, 14, 5), "dana", "/workshop", "lee", Admin);
    s.share(s.at(-53, 9, 5), "dana", "/money", "ines", Admin);
    s.share(s.at(-40, 9, 5), "dana", "/booking", "sam", Admin);
    s.share(s.at(-30, 9, 5), "dana", "/launch", "mika", Admin);
    s.share(s.at(-30, 9, 6), "dana", "/launch", "jo", Write);

    // Two folders are closed to everybody else, who still see their names.
    for (days, path) in [(-56, "/legal"), (-53, "/money")] {
        let limit = json!({ "ref": path, "on": true });
        s.run(s.at(days, 9, 10), "dana", "limit", limit);
    }
    s.share(s.at(-52, 9, 0), "dana", "/legal", "ines", Write);
    // Lee sees what is in this folder, and not the folders in it.
    let first_page = json!({ "ref": "/money", "user": "lee", "level": "read", "only_here": true });
    s.run(s.at(-34, 11, 0), "ines", "share", first_page);

    // Only for a while: somebody from outside, and an AI.
    let after = s.at(LAUNCH + 5, 18, 0);
    s.share_until(
        s.at(-14, 11, 20),
        "mika",
        "/launch/photos",
        "noor",
        Write,
        after,
    );
    s.share_until(s.at(-20, 9, 55), "mika", "/launch", "claude", Write, after);
    s.share(s.at(-20, 9, 50), "sam", "/booking", "claude", Write);
    // An avatar starts with nothing, so it is given the handbook as well.
    s.share(s.at(-20, 9, 52), "dana", "/handbook.md", "claude", Read);
    s.share(s.at(-9, 9, 0), "lee", "/workshop", "claude", Read);
    s.share(s.at(-11, 16, 0), "lee", "/workshop", "jo", Write);
    // One that is over already. It stays in the list, and gives nothing.
    let over = s.at(-22, 18, 0);
    s.share_until(s.at(-29, 8, 30), "sam", "/booking", "jo", Write, over);
    // Jo still changes the hours, and nothing else there. See `texts`.
    if s.size == Size::Tiny {
        return;
    }
    s.folder(s.at(-51, 9, 0), "ines", "/money/invoices");
    s.folder(s.at(-44, 9, 0), "lee", "/archive");
    // It was in the workshop at first. See `traces`.
    s.folder(s.at(-46, 9, 2), "lee", "/workshop/first boats");
    s.folder(s.at(-13, 8, 0), "dana", "/company/weekly");
    s.folder(s.at(-13, 10, 54), "ines", "/company/weekly/templates");
    s.folder(s.at(-10, 16, 0), "sam", "/avatars/sam/templates");
    s.folder(s.at(-29, 16, 0), "sam", "/avatars/sam/journal");
    s.folder(s.at(-32, 16, 0), "lee", "/avatars/lee/drawings");
    // The rest of a folder of a gigabyte is nobody's business but Noor's.
    let quota = json!({ "ref": "/launch/photos", "bytes": 1_000_000_000_u64 });
    s.run(s.at(-14, 11, 30), "mika", "set_quota", quota);

    for (days, hour, who, to, folder, name) in [
        (
            -28,
            9,
            "dana",
            "/launch/launch brief.md",
            "/avatars/dana",
            "brief",
        ),
        (-28, 10, "sam", "/booking", "/avatars/sam", "booking"),
        (
            -19,
            10,
            "sam",
            "/launch/launch brief.md",
            "/booking",
            "launch brief",
        ),
        (
            -12,
            12,
            "mika",
            "/workshop/building manual.md",
            "/launch",
            "building manual",
        ),
        (-6, 15, "ines", "/launch/price list.csv", "/money", "prices"),
        (
            -8,
            9,
            "noor",
            "/launch/photos",
            "/avatars/noor",
            "Tidewater",
        ),
    ] {
        let link = json!({ "to": to, "in": folder, "name": name });
        s.run(s.at(days, hour, 45), who, "link", link);
    }
}
