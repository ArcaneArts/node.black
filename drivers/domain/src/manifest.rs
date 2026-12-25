//! What a domain is, as plain data.

use crate::data::TYPES;
use nbk_driver::*;

fn field(id: &str, name: &str, holds: Holds) -> FieldDef {
    FieldDef::new(id, name, holds)
}
fn text(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Text)
}
fn number(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Number)
}
fn yes(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Bool)
}
fn time(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Time)
}

/// The type of a record, and what goes with it.
fn line() -> [FieldDef; 6] {
    let types = TYPES.iter().map(|kind| (*kind).to_owned()).collect();
    [
        text("name", "Name"),
        field("type", "Type", Holds::OneOf(types)),
        text("value", "Value"),
        number("priority", "Priority"),
        number("ttl", "Kept by others for, in seconds"),
        text("note", "Note"),
    ]
}

/// What somebody knows about the domain itself.
fn details() -> Vec<FieldDef> {
    vec![
        text("registrar", "Bought at"),
        text("manage", "Address of its page there"),
        field("runs_out", "Runs out on", Holds::Date),
        yes("renews", "Renews by itself"),
        number("cost", "Costs"),
        text("currency", "Currency"),
        number("years", "For how many years"),
        text("contact", "Mail address of whoever looks after it"),
        number("ttl", "Kept by others for, in seconds"),
        text("note", "Note"),
        yes("weekly", "Ask its registry every week when it runs out"),
    ]
}

fn records() -> Vec<RecordDef> {
    let line = line().into_iter().map(|def| match def.id.as_str() {
        "name" => def.required().indexed(),
        "type" | "value" => def.required(),
        _ => def,
    });
    let kept = vec![
        text("name", "Domain").required().indexed(),
        // What the world said when somebody last asked.
        field("seen", "What the world sees", Holds::Any),
        time("asked", "Registry last asked"),
        // For one that is looked after on another server.
        text("from", "Fetched from"),
        text("soa", "How it began there"),
        time("fetched", "Last fetched"),
        text("problem", "Problem"),
        text("key_name", "Name of the key"),
        // How its mail works, if it has mail here. See `mail.rs`.
        field("mail", "Mail", Holds::Any),
    ];
    vec![
        RecordDef::new("domain", [kept, details()].concat()),
        RecordDef::new(
            "server",
            vec![
                text("host", "Name").required(),
                text("ipv4", "IPv4 address"),
                text("ipv6", "IPv6 address"),
            ],
        ),
        RecordDef::new("record", line.chain([yes("off", "Switched off")]).collect()),
        // `sam@example.org`, or `*@example.org` for everything nobody else has, and
        // the inbox it leads to.
        RecordDef::new(
            "address",
            vec![
                text("address", "Address").required().indexed(),
                field("to", "Leads to", Holds::Node).required().indexed(),
            ],
        ),
        // Other name servers that fetch all of it.
        RecordDef::new(
            "reader",
            vec![
                text("address", "Address").required(),
                time("told", "Last told of a change"),
                text("problem", "Problem"),
            ],
        ),
    ]
}

fn actions() -> Vec<ActionDef> {
    let secret = || field("key", "Key, in Base64", Holds::Secret);
    let new = line().into_iter().map(|def| match def.id.as_str() {
        "type" | "value" => def.required(),
        _ => def,
    });
    vec![
        ActionDef::new("add", "Add a record").input(new.collect()),
        ActionDef::new("change", "Change").on("record").input(
            line()
                .into_iter()
                .chain([yes("off", "Switched off")])
                .collect(),
        ),
        ActionDef::new("remove", "Remove")
            .on("record")
            .input(vec![field(
                "also",
                "And these records",
                Holds::Many(Box::new(Holds::Text)),
            )]),
        ActionDef::new("save_server", "Save a name server").input(vec![
            text("id", "Which one"),
            text("host", "Name").required(),
            text("ipv4", "IPv4 address"),
            text("ipv6", "IPv6 address"),
        ]),
        ActionDef::new("remove_server", "Remove").on("server"),
        ActionDef::new("details", "Change the details").input(details()),
        ActionDef::new("bring_in", "Bring in a zone file").input(vec![
            field("file", "Zone file", Holds::Blob),
            text("text", "Or its text"),
            yes("replace", "Remove what is not in it"),
        ]),
        ActionDef::new("hints", "Look for mistakes")
            .needs(Level::Read)
            .input([vec![text("id", "In place of this record")], line().to_vec()].concat())
            .now(),
        // These two only ask, but they tell others that somebody wants to know.
        ActionDef::new("look", "Check what the world sees").outside(),
        ActionDef::new("ask_registry", "Ask the registry when it runs out").outside(),
        ActionDef::new("share_zone", "Let another name server fetch it")
            .needs(Level::Admin)
            .input(vec![
                text("address", "Its address").required(),
                text("key_name", "Name of the key"),
                secret(),
            ]),
        ActionDef::new("drop_reader", "Stop telling it")
            .on("reader")
            .needs(Level::Admin),
        ActionDef::new("follow", "Fetch it from another name server")
            .needs(Level::Admin)
            .input(vec![
                text("from", "Address of the other one").required(),
                text("key_name", "Name of the key").required(),
                secret().required(),
            ])
            .now(),
        ActionDef::new("unfollow", "Look after it here").needs(Level::Admin),
        ActionDef::new("fetch_now", "Fetch it now").now(),
        // Mail.
        ActionDef::new("mail", "Look at its mail")
            .needs(Level::Read)
            .now(),
        ActionDef::new("mail_on", "Have mail here")
            .input(vec![text("host", "Name of the mail server")]),
        ActionDef::new("mail_off", "Have no mail here any more").needs(Level::Admin),
        ActionDef::new("mail_records", "Add the records mail needs").input(vec![
            field("only", "Only these", Holds::Many(Box::new(Holds::Text))),
            yes("replace", "Also where something else is there"),
            text("ipv4", "IPv4 address of the mail server"),
            text("ipv6", "IPv6 address of the mail server"),
        ]),
        ActionDef::new("mail_settings", "Change how its mail goes out")
            .needs(Level::Admin)
            .input(vec![
                text("host", "Name of the mail server"),
                text("relay_host", "Send it through this server"),
                number("relay_port", "Port of that server"),
                field(
                    "relay_tls",
                    "Protection",
                    Holds::OneOf(["always", "later", "never"].map(str::to_owned).into()),
                ),
                text("relay_user", "Signs in there as"),
                field("relay_password", "Password there", Holds::Secret),
                text("relay_spf", "What that server wants in SPF"),
                number("daily", "People one inbox may write to in a day"),
            ]),
        ActionDef::new("look_at_mail", "Check what the world sees of its mail").outside(),
        ActionDef::new("add_address", "Add an address").input(vec![
            text("name", "In front of the @, or * for everything else").required(),
            field("to", "The inbox it leads to", Holds::Node).required(),
        ]),
        ActionDef::new("change_address", "Lead it somewhere else")
            .on("address")
            .input(vec![
                field("to", "The inbox it leads to", Holds::Node).required(),
            ]),
        ActionDef::new("remove_address", "Remove this address").on("address"),
    ]
}

pub(crate) fn manifest() -> Manifest {
    let line = |id: &str, text: &str| ActivityDef::new(id, text);
    let same = |id: &str| (id.to_owned(), id.to_owned());
    Manifest {
        id: "domain".into(),
        version: "0.1.0".into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            extensions: vec!["zone".into()],
            input: vec![
                text("name", "Domain, such as example.org"),
                field("file", "Zone file", Holds::Blob),
                text("from", "Or fetch it from this name server"),
                text("key_name", "Name of the key"),
                field("key", "Key, in Base64", Holds::Secret),
            ],
            records: records(),
            actions: actions(),
            activity: vec![
                line("added", "added {what}"),
                line("changed", "changed {what}"),
                line("removed", "removed {what}"),
                line("removed_many", "removed {count} records"),
                line("on", "switched on {what}"),
                line("off", "switched off {what}"),
                line("server", "changed the name server {host}"),
                line("no_server", "removed the name server {host}"),
                line("details", "changed the details of {name}"),
                line(
                    "brought_in",
                    "brought in a zone file: {added} added, {removed} removed",
                ),
                line("looked", "checked what the world sees of {name}"),
                line("registry", "asked the registry when {name} runs out"),
                line("shared", "let {address} fetch {name}"),
                line("not_shared", "stopped telling {address}"),
                line("follows", "had {name} fetched from {from}"),
                line("no_follow", "had {name} looked after here"),
                line("fetched", "{name} changed on {from}"),
                line("mail_on", "turned on mail for {name}"),
                line("mail_off", "turned off mail for {name}"),
                line("mail_settings", "changed how the mail of {name} goes out"),
                line("mail_records", "added {count} records for mail"),
                line("address", "led {address} to an inbox"),
                line("no_address", "removed {address}"),
            ],
            runners: vec![
                // Whether it runs out soon, and what the registry says.
                RunnerDef::new("dates", When::Every(6 * 60 * 60)),
                // Looks for changes where it is fetched from.
                RunnerDef::new("fetch", When::Every(5 * 60)),
                // Tells those who fetch it from here.
                RunnerDef::new("notice", When::Changed),
                RunnerDef::new("tell", When::Asked),
            ],
            provides: vec![
                Provides {
                    shape: "domains".into(),
                    record: "domain".into(),
                    fields: [same("name"), ("post".to_owned(), "mail".to_owned())].into(),
                },
                Provides {
                    shape: "addresses".into(),
                    record: "address".into(),
                    fields: ["address", "to"].map(same).into(),
                },
            ],
            notices: vec![
                NoticeDef::new("soon", "{name} runs out on {runs_out}"),
                NoticeDef::new("renews", "{name} renews on {runs_out}{cost}"),
                NoticeDef::new("over", "{name} ran out on {runs_out}"),
                NoticeDef::new("stuck", "{name} cannot be fetched: {problem}"),
            ],
            ..Kind::records("domain", "Domain")
        }],
    }
}
