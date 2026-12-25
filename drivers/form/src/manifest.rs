//! Everything a form has, as plain data.

use crate::question::Type;
use nbk_driver::*;

fn texts(all: &[&str]) -> Holds {
    Holds::OneOf(all.iter().map(ToString::to_string).collect())
}

/// What makes up a question, for the record and for whoever changes one.
fn asked() -> Vec<FieldDef> {
    vec![
        FieldDef::new("help", "Help under it", Holds::Text),
        FieldDef::new("must", "Has to be answered", Holds::Bool),
        // `["Red", "Blue"]`, or `[{ "id": "…", "name": "Red" }]`.
        FieldDef::new("options", "Choices", Holds::Any),
        // The kind of node to choose, such as `calendar`. Any, if left out.
        FieldDef::new("kind", "Kind to choose", Holds::Text),
        // `{ "question": "…", "is": "is", "value": true }`
        FieldDef::new("show", "Only asked if", Holds::Any),
        FieldDef::new("need", "Has to be answered if", Holds::Any),
    ]
}

fn about() -> Vec<FieldDef> {
    vec![
        FieldDef::new("intro", "What stands above it", Holds::Text),
        FieldDef::new("thanks", "Said once it is sent", Holds::Text),
        FieldDef::new("closed", "Takes no answers", Holds::Bool),
        FieldDef::new("closed_text", "Said while it is closed", Holds::Text),
    ]
}

fn with(mut first: Vec<FieldDef>, more: Vec<FieldDef>) -> Vec<FieldDef> {
    first.extend(more);
    first
}

fn records() -> Vec<RecordDef> {
    let types = || texts(&Type::ALL.map(Type::id));
    vec![
        RecordDef::new(
            crate::ABOUT,
            with(about(), vec![FieldDef::new("by", "Made by", Holds::User)]),
        ),
        RecordDef::new(
            "question",
            with(
                vec![
                    FieldDef::new("label", "Question", Holds::Text).required(),
                    FieldDef::new("type", "Type", types()).required(),
                    FieldDef::new("pos", "Place", Holds::Text)
                        .required()
                        .indexed(),
                ],
                asked(),
            ),
        ),
        RecordDef::new(
            "answer",
            vec![
                // The second it came. No two have the same one.
                FieldDef::new("at", "Number", Holds::Number)
                    .required()
                    .indexed(),
                FieldDef::new("sent", "Sent", Holds::Time).required(),
                FieldDef::new("changed", "Changed", Holds::Time),
                // Nobody, if it came through a link.
                FieldDef::new("by", "By", Holds::User).indexed(),
                FieldDef::new("label", "Begins with", Holds::Text),
                FieldDef::new("asked", "What was asked", Holds::Any).required(),
                FieldDef::new("values", "Answers", Holds::Any).required(),
                FieldDef::new("files", "Files", Holds::Many(Holds::Blob.into())),
                FieldDef::new("nodes", "Chosen", Holds::Many(Holds::Node.into())),
                // What tells whoever sent it from everybody else, as a hash.
                FieldDef::new("key", "Key", Holds::Text),
            ],
        )
        .of("by"),
        // Whether somebody wants to hear of new answers.
        RecordDef::new("bell", vec![FieldDef::new("on", "On", Holds::Bool)]).personal(),
    ]
}

fn actions() -> Vec<ActionDef> {
    let label = || FieldDef::new("label", "Question", Holds::Text);
    let kind = || FieldDef::new("type", "Type", texts(&Type::ALL.map(Type::id)));
    let places = || {
        vec![
            FieldDef::new("after", "After", Holds::Text),
            FieldDef::new("before", "Before", Holds::Text),
        ]
    };
    let mine = || {
        vec![
            FieldDef::new("answer", "Answer", Holds::Text),
            FieldDef::new("key", "Its key", Holds::Text),
        ]
    };
    vec![
        ActionDef::new("add_question", "Add question").input(with(
            with(vec![label().required(), kind().required()], asked()),
            places(),
        )),
        ActionDef::new("change_question", "Change question")
            .on("question")
            .input(with(vec![label(), kind()], asked())),
        ActionDef::new("move_question", "Move question")
            .on("question")
            .input(places()),
        ActionDef::new("remove_question", "Remove question").on("question"),
        ActionDef::new("change_form", "Change the form").input(about()),
        ActionDef::new("show_form", "What it asks")
            .needs(Level::Read)
            .by_link(),
        ActionDef::new("fill_in", "Fill in")
            .needs(Level::Read)
            .by_link()
            .adds("answer")
            .now()
            .input(with(
                vec![
                    FieldDef::new("values", "Answers", Holds::Any).required(),
                    FieldDef::new("files", "Files", Holds::Many(Holds::Blob.into())),
                ],
                mine(),
            )),
        ActionDef::new("my_answer", "What I sent")
            .needs(Level::Read)
            .by_link()
            .input(mine()),
        ActionDef::new("remove_answer", "Delete answer").on("answer"),
        ActionDef::new("tell_me", "Tell me about answers")
            .needs(Level::Read)
            .input(vec![FieldDef::new("on", "On", Holds::Bool).required()]),
    ]
}

pub(crate) fn manifest() -> Manifest {
    let line = ActivityDef::new;
    Manifest {
        id: "form".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            input: about(),
            records: records(),
            actions: actions(),
            activity: vec![
                line("added_question", "added the question {label}"),
                line("changed_question", "changed the question {label}"),
                line("moved_question", "moved the question {label}"),
                line("removed_question", "removed the question {label}"),
                line("changed_form", "changed the form"),
                line("closed", "closed the form"),
                line("opened", "opened the form"),
                line("answered", "filled it in"),
                line("changed_answer", "changed what they had sent"),
                line("removed_answer", "deleted {label}"),
            ],
            notices: vec![NoticeDef::new("answered", "{form} has a new answer")],
            ..Kind::records("form", "Form")
        }],
    }
}
