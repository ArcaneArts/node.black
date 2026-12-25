//! Who is at Tidewater, and the AIs that work with them.

use crate::Person;
use crate::script::{Ai, Script};
use nbk_core::Level;
use nbk_driver::json;

/// The working day on which everything started.
pub const FOUNDED: i32 = -62;

pub const PEOPLE: &[Person] = &[
    Person {
        handle: "dana",
        name: "Dana",
        about: "Runs Tidewater. Admin of everything, except what is in other people's own folders.",
    },
    Person {
        handle: "sam",
        name: "Sam",
        about: "Makes the booking service. Has an avatar called Claude.",
    },
    Person {
        handle: "lee",
        name: "Lee",
        about: "Runs the workshop. Sees the first page of money, and not the invoices.",
    },
    Person {
        handle: "mika",
        name: "Mika",
        about: "Draws the boats. Admin of the launch folder.",
    },
    Person {
        handle: "ines",
        name: "Ines",
        about: "Money, contracts and new accounts. Admin of users, and not of everything.",
    },
    Person {
        handle: "jo",
        name: "Jo",
        about: "Answers everybody who writes. Can change the launch and the workshop, and only read the rest.",
    },
    Person {
        handle: "noor",
        name: "Noor",
        about: "A photographer from outside. Has one folder, until a week after the launch.",
    },
];

pub fn write(s: &mut Script) {
    s.join(
        s.at(-61, 9, 20),
        "dana",
        "Ines",
        "Edge on the office computer",
    );
    // From here on, somebody else can add people.
    let manage = json!({ "ref": "/avatars", "user": "ines", "level": "admin" });
    s.run(s.at(-61, 9, 31), "dana", "share", manage);
    s.join(
        s.at(-60, 8, 10),
        "ines",
        "Lee",
        "Chrome on the workshop tablet",
    );
    s.join(s.at(-60, 9, 2), "ines", "Sam", "Firefox on Linux");
    s.join(s.at(-59, 10, 15), "ines", "Mika", "Safari on an iPad");
    s.join(s.at(-59, 13, 40), "ines", "Jo", "Chrome on a phone");
    s.join(s.at(-14, 11, 5), "ines", "Noor", "Safari on a Mac");

    // An avatar belongs to whoever is Admin of it. Dana makes it and hands it
    // over, because Sam does not manage users.
    let at = s.at(-20, 9, 30);
    let avatar = json!({ "name": "Claude", "avatar": true });
    s.run(at, "dana", "add_avatar", avatar);
    s.share(
        s.at(-20, 9, 32),
        "dana",
        "/avatars/claude",
        "sam",
        Level::Admin,
    );
    let mine = json!({ "ref": "/avatars/claude", "user": "dana" });
    s.run(s.at(-20, 9, 41), "sam", "unshare", mine);
    let avatar = Ai {
        user: Some("claude"),
        name: "Claude Code on Sam's laptop",
        level: Level::Admin,
        only: None,
    };
    s.connect(s.at(-20, 9, 48), "sam", "claude", avatar);
    // The other way: an AI on somebody's own account, for one folder.
    let own = Ai {
        user: None,
        name: "Claude on the workshop tablet",
        level: Level::Write,
        only: Some(&["/workshop"]),
    };
    s.connect(s.at(-7, 8, 0), "lee", "lee's ai", own);
}
