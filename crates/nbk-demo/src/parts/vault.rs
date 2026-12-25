//! Two vaults: one for the sign-ins of the team, and one with the variables of the
//! booking service, which does not ask. Every password is made up, and leads
//! nowhere.

use crate::script::Script;
use nbk_driver::json;

/// Where people find the one with everything in it.
pub const TEAM: &str = "/launch/Team";
/// The one that a program reads.
pub const SERVER: &str = "/booking/Booking service";

pub fn write(s: &mut Script) {
    let made = s.at(-27, 10, 0);
    s.make(made, "mika", TEAM, "vault", json!({ "within": 300 }));
    let call =
        |at: &str, action: &str, input| json!({ "ref": at, "action": action, "input": input });
    let entries = json!([
        {
            "title": "Names and Sons", "user": "mika@tidewater.example",
            "addresses": ["https://names-and-sons.example/domains"],
            "password": "gull-cleat-harbor-39", "totp": "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP",
            "notes": "The domain of the Plover. Ask for Ada if it is about the transfer.",
        },
        {
            "title": "Boat fair", "user": "tidewater", "addresses": ["https://boatfair.example/exhibitors"],
            "password": "k!7Tq-eW2pXm.9sLh_4r",
            "fields": [
                { "name": "Stand", "value": "B 14", "hidden": false },
                { "name": "PIN for the gate", "value": "4071", "hidden": true },
            ],
        },
        {
            "sort": "note", "title": "Alarm of the boathouse", "section": "Boathouse",
            "notes": "The panel is behind the oars. You have thirty seconds. 2 0 4 8, then the green key.",
        },
        {
            "title": "Wi-Fi in the boathouse", "section": "Boathouse", "user": "tidewater",
            "password": "thirty-nine-kilos",
        },
    ]);
    let several = call(TEAM, "add_all", json!({ "entries": entries }));
    s.run(s.at(-27, 10, 5), "mika", "call", several);

    let made = s.at(-24, 9, 0);
    s.make(made, "sam", SERVER, "vault", json!({ "ask": false }));
    for (minute, name, value) in [
        (1, "DATABASE_URL", "postgres://booking:tide@localhost/boats"),
        (2, "PORT", "8080"),
        (3, "MAIL_FROM", "Tidewater <hello@tidewater.example>"),
        (4, "TEST_ROW_MINUTES", "45"),
    ] {
        let set = call(SERVER, "set", json!({ "name": name, "value": value }));
        s.run(s.at(-24, 9, minute), "sam", "call", set);
    }
    let set = json!({ "name": "TEST_ROW_MINUTES", "value": "60" });
    s.run(s.at(-9, 14, 20), "sam", "call", call(SERVER, "set", set));
}
