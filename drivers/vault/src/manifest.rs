//! What a vault is, as plain data. Everything in one is closed: the core gives it
//! to nobody, and the actions here decide who sees what.

use crate::entry::Sort;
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
fn any(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Any)
}
fn texts(id: &str, name: &str) -> FieldDef {
    field(id, name, Holds::Many(Box::new(Holds::Text)))
}
fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    field(
        id,
        name,
        Holds::OneOf(all.iter().map(|one| (*one).into()).collect()),
    )
}

/// Everything an entry can have, apart from its sort.
fn entry() -> Vec<FieldDef> {
    vec![
        text("title", "Title, or the name of a variable"),
        text("section", "Section"),
        text("user", "User name"),
        texts("addresses", "Addresses"),
        text("password", "Password"),
        text("totp", "Secret of the authenticator code"),
        text("value", "Value of a variable"),
        text("notes", "Notes"),
        any("fields", "Other fields, each with name, value and hidden"),
        any("passkey", "Passkey"),
    ]
}

fn records() -> Vec<RecordDef> {
    let changed = [
        // Sealed, both of them. In a vault that is encrypted end to end there is
        // something inside that the server cannot read either.
        text("show", "What is seen").required(),
        text("hide", "What is hidden").required(),
        number("gen", "Generation of the key"),
        // A new one with each change, so that nobody writes over what they have not
        // seen.
        text("stamp", "Stamp").required(),
        field("changed", "Changed", Holds::Time).required(),
        field("by", "By", Holds::User),
    ];
    vec![
        RecordDef::new(
            "about",
            vec![
                yes("sealed", "Encrypted end to end"),
                // It only ever starts to ask. Undo looks past this, so it cannot
                // make it stop.
                yes("asks", "Asks who somebody is").keeps_count(),
                number("within", "Not again for so many seconds"),
                number("gen", "Generation of the key"),
                text(
                    "people",
                    "Whose keys these are, as somebody with the key said",
                ),
                text("file_key", "Public key of the file"),
                text("file_box", "The key for the file"),
            ],
        )
        .closed(),
        RecordDef::new(
            "entry",
            [
                vec![field("made", "Made", Holds::Time).required()],
                changed.to_vec(),
            ]
            .concat(),
        )
        .closed(),
        // An entry as it was.
        RecordDef::new(
            "past",
            [
                vec![text("entry", "Entry").required().indexed()],
                changed.to_vec(),
            ]
            .concat(),
        )
        .closed(),
        // Somebody with a key of their own. They leave it here themselves.
        RecordDef::new(
            "holder",
            vec![
                field("user", "Who", Holds::User).required(),
                text("key", "Their public key").required(),
                text("box", "The key of the vault, for them"),
                number("gen", "Generation of the key in it"),
                // Whoever had a key still knows it. So this outlives the box, also if
                // somebody takes back that they were let in.
                number("had", "Generation of the last key they had").keeps_count(),
                // Somebody else may sign in to the same avatar later.
                number("at", "When they left their public key"),
            ],
        )
        .of("user")
        .closed(),
        // The key before, encrypted with the next one.
        RecordDef::new(
            "link",
            vec![
                number("gen", "Generation").required(),
                text("link", "The key before it").required(),
            ],
        )
        .closed(),
    ]
}

fn actions() -> Vec<ActionDef> {
    let new = entry().into_iter().map(|def| match def.id.as_str() {
        "title" => def.required(),
        _ => def,
    });
    let sort = || one_of("sort", "What it is", &Sort::ALL);
    let look = |id: &str, name: &str| ActionDef::new(id, name).needs(Level::Read).now();
    let act = |id: &str, name: &str| ActionDef::new(id, name).now();
    let gen_of = || number("gen", "Generation of the key").required();
    // There is one list for everybody, so nobody may write over a newer one.
    let seen = || text("seen", "The list it was made from").required();
    vec![
        look("open", "Open"),
        look("reveal", "Show or copy").on("entry").input(vec![
            text(
                "field",
                "password, code, totp, notes, value, passkey, fields/0, or all",
            )
            .required(),
            one_of("why", "What for", &["shown", "copied"]),
            text("past", "An earlier version"),
        ]),
        look("past", "Earlier versions").on("entry"),
        look("export", "Export").input(vec![
            texts("entries", "Which ones"),
            one_of("as", "As", &["entries", "env"]),
        ]),
        act("add", "Add").input([vec![sort()], new.collect()].concat()),
        act("add_all", "Add several").input(vec![any("entries", "Entries").required()]),
        act("change", "Change")
            .on("entry")
            .input([entry(), vec![text("seen", "Stamp of what was seen")]].concat()),
        // For scripts, which know a variable by its name.
        act("set", "Set a variable").input(vec![
            text("name", "Name").required(),
            text("value", "Value").required(),
            text("section", "Section"),
        ]),
        act("remove", "Remove")
            .on("entry")
            .input(vec![texts("also", "And these")]),
        act("rules", "Change how it asks")
            .needs(Level::Admin)
            .input(vec![
                number("within", "Not again for so many seconds, 60 to 3600"),
                yes("ask", "Ask who somebody is, from now on"),
            ]),
        // The rest is for a vault that is encrypted end to end. What is sent was
        // encrypted before, and the app does it.
        look("knock", "Leave a key").input(vec![
            text("key", "Public key").required(),
            text(
                "box",
                "The key of the vault, for whoever opened it with its file",
            ),
            number("gen", "Generation of the key in it"),
        ]),
        act("write", "Save encrypted entries").input(vec![
            gen_of(),
            any("entries", "Each with id, show, hide and seen").required(),
        ]),
        act("let_in", "Let somebody in").input(vec![
            field("user", "Who", Holds::User).required(),
            text("key", "Their public key").required(),
            text("box", "The key of the vault, for them").required(),
            text("people", "Whose keys these are").required(),
            seen(),
            gen_of(),
        ]),
        act("turn", "Change the key").input(vec![
            gen_of(),
            seen(),
            any("boxes", "The new key, for each user").required(),
            text("link", "The key before, encrypted").required(),
            text("people", "Whose keys these are").required(),
            text("file_box", "The new key, for the file"),
        ]),
        act("keep_file", "Make a file that opens it").input(vec![
            text("key", "Public key of the file").required(),
            text("box", "The key of the vault, for the file").required(),
            text("people", "Whose keys these are").required(),
            seen(),
            gen_of(),
        ]),
    ]
}

pub(crate) fn manifest() -> Manifest {
    let line = |id: &str, text: &str| ActivityDef::new(id, text);
    Manifest {
        id: "vault".into(),
        version: "0.1.0".into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            input: vec![
                yes("ask", "Ask who somebody is"),
                number("within", "Not again for so many seconds, 60 to 3600"),
                yes("sealed", "Encrypted end to end"),
                text("key", "Your public key"),
                text("box", "The key of the vault, for you"),
                text("people", "Whose keys these are"),
            ],
            records: records(),
            actions: actions(),
            // No line has a value in it. They are for everybody who can open the
            // vault, also when it is locked.
            activity: vec![
                line("added", "added something"),
                line("changed", "changed something"),
                line("removed", "removed something"),
                line("rules", "changed how it asks"),
                line("knocked", "asked to be let in"),
                line("unlocked", "opened it with its file"),
                line("let_in", "let somebody in"),
                line("turned", "changed its key"),
                line("file", "made a file that opens it"),
                line("opened", "opened it"),
                line("shown", "looked at something hidden in it"),
                line("copied", "copied something from it"),
                line("past", "looked at earlier versions"),
                line("exported", "exported from it"),
            ],
            notices: vec![NoticeDef::new(
                "knocked",
                "{who} waits to be let into {vault}",
            )],
            ..Kind::records("vault", "Vault")
        }],
    }
}
