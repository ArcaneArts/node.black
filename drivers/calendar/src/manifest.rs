//! What a calendar has, and what can be done with it.

use nbk_driver::*;

pub const KIND: &str = "calendar";

/// Colors by name: the ones every screen here can draw. Other programs know them
/// too, since they are names that web pages use.
pub const COLORS: [&str; 8] = [
    "blue", "orange", "teal", "yellow", "pink", "green", "purple", "red",
];

/// What others do not see of a private event.
pub const HIDDEN: [&str; 11] = [
    "title",
    "place",
    "notes",
    "url",
    "links",
    "tags",
    "organizer",
    "organizer_name",
    "organizer_user",
    "me",
    // A file can hold anything, and nobody checked what.
    "extra",
];
/// Where whoever made a private event keeps who comes.
pub const GUESTS: &str = "guests";

fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}

fn yes(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Bool)
}

fn time(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Time)
}

fn number(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Number)
}

fn many(id: &str, name: &str, of: Holds) -> FieldDef {
    FieldDef::new(id, name, Holds::Many(Box::new(of)))
}

fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    let all = all.iter().map(|s| (*s).to_owned()).collect();
    FieldDef::new(id, name, Holds::OneOf(all))
}

fn color() -> FieldDef {
    one_of("color", "Color", &COLORS)
}

/// What people fill in about an event, apart from when it is.
fn about() -> Vec<FieldDef> {
    vec![
        text("place", "Place"),
        text("notes", "Notes"),
        text("url", "Web address"),
        many("links", "Links", Holds::Node),
        many("tags", "Tags", Holds::Text),
        color(),
        yes("busy", "Busy"),
        one_of("status", "Status", &["sure", "maybe", "cancelled"]),
    ]
}

/// When it is. `start` and `end` are moments, or days such as `2026-12-24` for
/// something that takes whole days, the last one included. The others say what
/// the clock shows at the place it belongs to, which is what stays true.
fn when() -> Vec<FieldDef> {
    vec![
        text("from", "Starts on the clock"),
        text("to", "Ends on the clock"),
        text("zone", "Time zone"),
        text("to_zone", "Time zone at the end"),
        time("first", "First start").indexed(),
        time("last", "Last end").indexed(),
        yes("wide", "Repeats or takes long").indexed(),
    ]
}

/// Who invited, if that is somebody else.
fn invited() -> Vec<FieldDef> {
    vec![
        text("organizer", "Address of who invited"),
        text("organizer_name", "Who invited"),
        FieldDef::new("organizer_user", "User who invited", Holds::User),
        text("me", "Address that was invited"),
    ]
}

fn event() -> RecordDef {
    let mut fields = vec![
        text("title", "Title").required(),
        FieldDef::new("start", "Starts", Holds::Any)
            .required()
            .indexed(),
        FieldDef::new("end", "Ends", Holds::Any).required(),
        text("repeats", "Repeats"),
    ];
    fields.extend(about());
    fields.extend(when());
    fields.extend([
        yes("private", "Private"),
        FieldDef::new("by", "Made by", Holds::User),
    ]);
    fields.extend(invited());
    fields.extend([
        text("only", "Only this one of a series"),
        many("also", "Also on", Holds::Text),
        text("series", "Later part of").indexed(),
        text("since", "Counts from"),
        number("shift", "Days moved"),
        text("uid", "ID in other calendars").indexed(),
        number("sequence", "Version for guests"),
        time("touched", "Last changed"),
        FieldDef::new("extra", "Kept from the file", Holds::Any),
    ]);
    RecordDef::new("event", fields).file("ics")
}

/// One time of a repeating event that is different.
fn change() -> RecordDef {
    let mut fields = vec![
        text("series", "Of").required().indexed(),
        text("key", "Which one").required().indexed(),
        yes("gone", "Taken out"),
        text("title", "Title"),
        FieldDef::new("start", "Starts", Holds::Any),
        FieldDef::new("end", "Ends", Holds::Any),
        many("blank", "Without", Holds::Text),
        number("sequence", "Version for guests"),
        time("touched", "Last changed"),
        FieldDef::new("extra", "Kept from the file", Holds::Any),
    ];
    fields.extend(about());
    fields.extend(when());
    RecordDef::new("change", fields)
}

const ANSWERS: [&str; 3] = ["yes", "maybe", "no"];

fn records() -> Vec<RecordDef> {
    let event_id = || text("event", "Event").required().indexed();
    vec![
        event(),
        change(),
        // Who was asked. Somebody here, or an address.
        RecordDef::new(
            "guest",
            vec![
                event_id(),
                FieldDef::new("user", "User", Holds::User).indexed(),
                text("email", "Address").indexed(),
                text("name", "Name"),
                yes("optional", "Does not have to come"),
                // Only for an address. People here answer for themselves.
                one_of("answer", "Answer", &ANSWERS),
                text("note", "Note"),
                FieldDef::new("some", "Answers for one time", Holds::Any),
                FieldDef::new("extra", "Kept from the file", Holds::Any),
            ],
        ),
        // What somebody here said, for all of an event or for one time of it.
        RecordDef::new(
            "answer",
            vec![
                event_id(),
                text("key", "Which one"),
                FieldDef::new("user", "User", Holds::User)
                    .required()
                    .indexed(),
                one_of("answer", "Answer", &ANSWERS).required().indexed(),
                text("note", "Note"),
                time("at", "When"),
            ],
        )
        .of("user"),
        // What is private about an event, only for whoever made it.
        RecordDef::new(
            "detail",
            [
                vec![text("title", "Title")],
                about(),
                invited(),
                vec![
                    FieldDef::new(GUESTS, "Guests", Holds::Any),
                    FieldDef::new("extra", "Kept from the file", Holds::Any),
                ],
            ]
            .concat(),
        )
        .personal(),
        // When to be reminded: of one event, or of all others.
        RecordDef::new(
            "reminder",
            vec![
                many("before", "Minutes before", Holds::Number),
                many("days", "Minutes before the day", Holds::Number),
            ],
        )
        .personal(),
        // How somebody likes to see this calendar. Its color is the same for everybody, and
        // the core keeps it as for any node.
        RecordDef::new("mine", vec![yes("hidden", "Hidden")]).personal(),
        // An invitation or an answer on its way to a mail address.
        RecordDef::new(
            "letter",
            vec![
                many("to", "To", Holds::Text).required(),
                one_of("method", "What it is", &["request", "reply", "cancel"]).required(),
                text("title", "Subject").required(),
                text("text", "Text"),
                FieldDef::new("file", "File", Holds::Blob).required(),
                text("event", "Event").indexed(),
                time("made", "Written").indexed(),
                FieldDef::new("by", "From", Holds::User),
            ],
        ),
        // Where this calendar comes from, if it follows another one.
        RecordDef::new(
            "feed",
            vec![
                number("every", "Hours between looks"),
                text("problem", "What is wrong"),
                time("since", "Since"),
            ],
        ),
    ]
}

/// What somebody can fill in for a new event, or change about one.
fn form() -> Vec<FieldDef> {
    let mut out = vec![
        text("end", "Ends, or how long, such as PT45M"),
        text("zone", "Time zone, such as Europe/Amsterdam"),
        text("repeats", "Repeats, such as every 2 weeks"),
        yes("private", "Private"),
    ];
    out.extend(about());
    out
}

const STARTS: &str = "Starts, such as 2026-12-24T09:30, or 2026-12-24 for the whole day";

fn which() -> Vec<FieldDef> {
    vec![
        text("key", "Which one"),
        one_of(
            "which",
            "This one, this and later, or all",
            &["one", "later", "all"],
        ),
    ]
}

fn window() -> Vec<FieldDef> {
    vec![
        text("from", "From, such as 2026-12-21").required(),
        text("to", "Until, such as 2026-12-28").required(),
        text("zone", "Time zone"),
    ]
}

fn guests() -> FieldDef {
    many("guests", "Guests, by name or address", Holds::Text)
}

fn before() -> FieldDef {
    many("before", "Minutes before", Holds::Number)
}

fn actions() -> Vec<ActionDef> {
    let read = |id: &str, name: &str| ActionDef::new(id, name).needs(Level::Read).now();
    let with = |more: Vec<FieldDef>, rest: Vec<FieldDef>| [more, rest].concat();
    vec![
        read("look", "Show events").input(with(
            window(),
            vec![text("text", "With this in it"), number("limit", "At most")],
        )),
        read("open", "Open")
            .on("event")
            .input(vec![text("key", "Which one"), text("zone", "Time zone")]),
        read("busy", "Show when busy").input(window()).anyone(),
        read("find_time", "Find a time").input(with(
            window(),
            vec![
                number("minutes", "How long, in minutes").required(),
                FieldDef::new("busy", "When others are busy, by name", Holds::Any),
                many("optional", "Who does not have to be there", Holds::Text),
                text("day_starts", "Not before, such as 09:00"),
                text("day_ends", "Not after, such as 17:00"),
                yes("weekends", "Weekends too"),
                number("limit", "At most"),
            ],
        )),
        read("understand", "Read a sentence").input(vec![
            text("text", "Such as: lunch with Dana friday 12:30").required(),
            text("zone", "Time zone"),
            one_of("clock", "Hours on their clock", &["12", "24"]),
        ]),
        ActionDef::new("add", "Add event").input(with(
            vec![
                text("title", "Title").required(),
                text("start", STARTS).required(),
            ],
            with(form(), vec![guests(), before()]),
        )),
        ActionDef::new("quick_add", "Add from a sentence").input(vec![
            text("text", "Such as: lunch with Dana friday 12:30").required(),
            text("zone", "Time zone"),
            one_of("clock", "Hours on their clock", &["12", "24"]),
        ]),
        ActionDef::new("change", "Change").on("event").input(with(
            which(),
            with(vec![text("title", "Title"), text("start", STARTS)], form()),
        )),
        ActionDef::new("move", "Move").on("event").input(with(
            which(),
            vec![
                text("start", STARTS).required(),
                text("end", "Ends, or how long"),
                text("zone", "Time zone"),
            ],
        )),
        ActionDef::new("remove", "Remove")
            .on("event")
            .input(which()),
        ActionDef::new("invite", "Invite").on("event").input(vec![
            guests().required(),
            yes("optional", "They do not have to come"),
        ]),
        ActionDef::new("uninvite", "Take off the list")
            .on("event")
            .input(vec![guests().required()]),
        ActionDef::new("answer", "Answer")
            .on("event")
            .needs(Level::Read)
            .input(vec![
                one_of("answer", "Answer", &["yes", "maybe", "no", "none"]).required(),
                text("note", "Note"),
                text("key", "Only this one"),
            ]),
        ActionDef::new("remind", "Remind me")
            .on("event")
            .needs(Level::Read)
            .input(vec![before()]),
        ActionDef::new("reminders", "What you will be reminded of")
            .needs(Level::Read)
            .input([window(), vec![number("limit", "At most")]].concat()),
        ActionDef::new("remind_all", "Remind me of everything")
            .needs(Level::Read)
            .input(vec![
                before(),
                many("days", "Minutes before a whole day", Holds::Number),
            ]),
        ActionDef::new("look_like", "Hide it for me")
            .needs(Level::Read)
            .input(vec![yes("hidden", "Hidden")]),
        ActionDef::new("receive", "Take in a calendar file").input(vec![
            FieldDef::new("file", "File", Holds::Blob).required(),
            text("me", "Address it was sent to"),
            text("sender", "Address it came from"),
        ]),
        ActionDef::new("envelope", "Write it for an inbox")
            .on("letter")
            .now()
            .input(vec![
                text("address", "Address it goes out from").required(),
                text("name", "Name it goes out from"),
            ]),
        // What a calendar app does over CalDAV. A name and a version, as it knows
        // them.
        ActionDef::new("save_file", "Save a calendar file")
            .now()
            .input(vec![
                text("name", "Name").required(),
                text("text", "What is in it").required(),
                text("if_match", "Only over these versions"),
                text("if_none_match", "Not over these versions"),
            ]),
        ActionDef::new("remove_file", "Remove a calendar file")
            .now()
            .input(vec![
                text("name", "Name").required(),
                text("if_match", "Only these versions"),
            ]),
        ActionDef::new("sent", "Mark as sent").on("letter"),
        ActionDef::new("subscribe", "Follow another calendar")
            .needs(Level::Admin)
            .now()
            .input(vec![
                FieldDef::new("address", "Address", Holds::Secret).required(),
                number("every", "Hours between looks"),
            ]),
        ActionDef::new("refresh", "Look again").now(),
        ActionDef::new("unsubscribe", "Stop following")
            .needs(Level::Admin)
            .now(),
    ]
}

pub fn manifest() -> Manifest {
    Manifest {
        id: "calendar".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            extensions: vec!["ics".into()],
            settings: vec![text("zone", "Time zone")],
            records: records(),
            actions: actions(),
            activity: vec![
                ActivityDef::new("added", "added {title}"),
                ActivityDef::new("changed", "changed {title}"),
                ActivityDef::new("moved", "moved {title} to {first}"),
                ActivityDef::new("moved_day", "moved {title} to {day}"),
                ActivityDef::new("removed", "removed {title}"),
                ActivityDef::new("invited", "invited {who} to {title}"),
                ActivityDef::new("invited_user", "invited {user} to {title}"),
                ActivityDef::new("invited_many", "invited {count} people to {title}"),
                ActivityDef::new("uninvited", "took {who} off the list for {title}"),
                ActivityDef::new("uninvited_user", "took {user} off the list for {title}"),
                ActivityDef::new(
                    "uninvited_many",
                    "took {count} people off the list for {title}",
                ),
                ActivityDef::new("answered", "said {answer} to {title}"),
                ActivityDef::new("their_answer", "{who} said {answer} to {title}"),
                ActivityDef::new("user_answer", "{user} said {answer} to {title}"),
                ActivityDef::new("took_back", "took back their answer to {title}"),
                ActivityDef::new("private", "changed a private event"),
                ActivityDef::new("took_in", "took in {count} events"),
                ActivityDef::new("sent", "sent {title}"),
                ActivityDef::new("follows", "follows another calendar"),
                ActivityDef::new("stopped", "stopped following another calendar"),
                ActivityDef::new(
                    "fetched",
                    "found {count} changes in the calendar it follows",
                ),
                ActivityDef::new("trouble", "could not reach the calendar it follows"),
                ActivityDef::new("recovered", "reached the calendar it follows again"),
                ActivityDef::new(
                    "rules",
                    "went by the new time zone rules for {count} events",
                ),
            ],
            notices: vec![
                NoticeDef::new("soon", "{title} starts at {first}"),
                NoticeDef::new("day", "{title} is on {day}"),
                // Whoever did it stands in front of these.
                NoticeDef::new("invited", "invited you to {title}").reaches(),
                NoticeDef::new("moved", "moved {title} to {first}").reaches(),
                NoticeDef::new("moved_day", "moved {title} to {day}").reaches(),
                NoticeDef::new("changed", "changed {title}").reaches(),
                NoticeDef::new("cancelled", "cancelled {title}").reaches(),
                NoticeDef::new("answered", "said {answer} to {title}").reaches(),
                NoticeDef::new("their_answer", "{who} said {answer} to {title}"),
            ],
            runners: vec![
                RunnerDef::new("remind", When::Changed),
                RunnerDef::new("fetch", When::Asked),
                // Governments change their clocks, and an update of the program
                // brings the new rules.
                RunnerDef::new("rules", When::Every(86_400)),
            ],
            provides: vec![Provides {
                shape: "events".into(),
                record: "event".into(),
                fields: ["title", "start", "end", "repeats", "place"]
                    .map(|f| (f.into(), f.into()))
                    .into(),
            }],
            ..Kind::records(KIND, "Calendar")
        }],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn makes_sense() {
        assert_eq!(super::manifest().problems(), Vec::<String>::new());
    }
}
