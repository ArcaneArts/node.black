//! What there is in an automation, and what can be done to it.

use crate::plan::{DOES, HAPPENS};
use nbk_driver::*;

fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}
fn any(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Any)
}
fn number(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Number)
}
fn time(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Time)
}
fn node(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Node)
}
fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    let all = all.iter().map(|one| (*one).to_owned()).collect();
    FieldDef::new(id, name, Holds::OneOf(all))
}

/// How a condition is written.
const ONLY: &str = "Only if: a list of { what, is, value }, such as { \"what\": \"{start.subject}\", \"is\": \"has\", \"value\": \"boat\" }, or { any: [...] }";

fn records() -> Vec<RecordDef> {
    let start = vec![
        one_of("when", "Starts", &["hand", "happens", "time"]),
        text("at", "Where it happens"),
        one_of("what", "What happens", HAPPENS),
        text("kind", "Only to this kind of node"),
        text("record", "Only to this type of record"),
        text("field", "Only if this field changes"),
        any("to", "Only if it changes to this"),
        any("only", ONLY),
        time("first", "The first time"),
        any("every", "How often: { n, unit, days }"),
        text("zone", "Time zone"),
        // So that a place knows which automations use it.
        FieldDef::new("places", "Places", Holds::Many(Box::new(Holds::Node))),
        FieldDef::new("on", "On", Holds::Bool).worked_out(),
        any("behind", "Who it acts for").worked_out(),
    ];
    let step = vec![
        number("pos", "Place among the steps").required(),
        text("inside", "The step it is in"),
        one_of("does", "Does", DOES).required(),
        text("at", "Where"),
        text("to", "Where to"),
        text("action", "Action"),
        text("on", "The record to use it on"),
        any("input", "What the action asks for"),
        text("name", "Name"),
        text("kind", "Kind"),
        text("text", "Text"),
        any("file", "File"),
        text("record", "Type of record"),
        any("only", ONLY),
        any("over", "For each of these"),
        any("who", "Whom to tell"),
        number("n", "How many"),
        text("unit", "Unit"),
        text("until", "Until"),
    ];
    // Everybody who can open the automation sees its runs, and not everybody of
    // them can open the places it works in. So nothing of what was in there is
    // written down here: only refs, and what kind of mistake it was.
    let run = vec![
        one_of(
            "state",
            "State",
            &["waiting", "done", "nothing", "failed", "stopped"],
        )
        .required()
        .indexed(),
        time("at", "Started").required().indexed(),
        time("until", "Goes on").indexed(),
        time("ended", "Ended"),
        node("because", "Because of"),
        number("number", "The change that started it"),
        text("press", "Who pressed"),
        text("of", "The version it goes by"),
        number("rounds", "How many others are behind it"),
        node("through", "The automation before it"),
        any("log", "What each step did"),
        FieldDef::new("changes", "Changes", Holds::Many(Box::new(Holds::Number))),
        text("error", "What went wrong"),
        text("step", "Where it went wrong"),
        text("field", "The value that was wrong"),
        number("tries", "Tries"),
    ];
    let press = vec![
        FieldDef::new("by", "By", Holds::User).required(),
        time("at", "When").required(),
        one_of("what", "What", &["run", "again", "stop"]).required(),
        node("item", "With"),
        text("run", "The run"),
    ];
    let switch = vec![
        FieldDef::new("on", "On", Holds::Bool).required(),
        time("at", "Since").required(),
        FieldDef::new("by", "By", Holds::User),
    ];
    vec![
        RecordDef::new("start", start),
        RecordDef::new("step", step),
        // What people call a step, with the ID of that step. By itself, because it
        // is not a part of what the automation does: with better words for a step
        // it goes on, and everything else about a step stops it.
        RecordDef::new("title", vec![text("text", "Title").required()]),
        RecordDef::new("run", run),
        RecordDef::new("press", press),
        RecordDef::new("switch", switch),
    ]
}

fn actions() -> Vec<ActionDef> {
    let avatar = || FieldDef::new("avatar", "Act as this avatar, in place of you", Holds::User);
    vec![
        ActionDef::new("save", "Save").stands().input(vec![
            any(
                "start",
                "What starts it: { when: \"happens\", at, what, record, only }, { when: \"time\", first, every } or { when: \"hand\" }",
            )
            .required(),
            any(
                "steps",
                "What it does, in order. Each has a does: call { at, action, on, input }, create { at, name, text or file }, move { at, to }, comment { at, text }, tell { who, text }, wait { n, unit }, only_if { only }, for_each { over, steps }, find { at, record, only }. {start.x} and {s1.ref} are values",
            )
            .required(),
            FieldDef::new("on", "Turn it on, to act for you", Holds::Bool),
            avatar(),
        ]),
        ActionDef::new("turn_on", "Turn on").stands().input(vec![avatar()]),
        ActionDef::new("turn_off", "Turn off").stands(),
        ActionDef::new("show", "Show what it does").needs(Level::Read),
        ActionDef::new("try", "Try").needs(Level::Read).now().input(vec![
            node("item", "Something that could start it"),
            any("start", "What starts it, if that is not saved yet"),
            any("steps", "What it does, if that is not saved yet"),
        ]),
        ActionDef::new("run", "Run now")
            .now()
            .input(vec![node("item", "What to run it with")]),
        ActionDef::new("again", "Run again").on("run").now(),
        ActionDef::new("stop", "Stop").on("run").now(),
    ]
}

pub(crate) fn manifest() -> Manifest {
    let say = ActivityDef::new;
    let automation = Kind {
        records: records(),
        actions: actions(),
        activity: vec![
            say("saved", "changed what it does"),
            say("on", "turned it on"),
            say("off", "turned it off"),
            say("pressed", "started it by hand"),
            say("stopping", "stopped a run"),
            say("ran", "ran"),
            say("tidied", "forgot old runs"),
        ],
        notices: vec![
            // For whoever stands behind it, with every word of it. For the Admins
            // only that it happened, because they may not open the other place.
            NoticeDef::new("failed", "Did not work. {step}: {why}").reaches(),
            NoticeDef::new("failed_here", "Did not work. {step} went wrong"),
            NoticeDef::new("circles", "Stopped, because it goes round in circles with others").reaches(),
            NoticeDef::new("too_many", "Too much happened at once. Some of it was left out").reaches(),
            NoticeDef::new(
                "changed",
                "Does nothing since it was changed. Somebody has to turn it on again",
            )
            .reaches(),
            NoticeDef::new(
                "gone",
                "Does nothing any more, because whoever turned it on has no access here",
            )
            .reaches(),
            NoticeDef::new(
                "closed",
                "Cannot reach one of its places any more, because whoever turned it on lost access there",
            )
            .reaches(),
            NoticeDef::new("told", "{text}"),
        ],
        runners: vec![
            RunnerDef::new("hear", When::Elsewhere),
            RunnerDef::new("clock", When::Asked),
            RunnerDef::new("work", When::Asked),
            RunnerDef::new("look", When::Every(300)),
        ],
        acts_by: vec!["start".into(), "step".into()],
        ..Kind::records("automation", "Automation")
    };
    Manifest {
        id: "automation".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT,
        kinds: vec![automation],
    }
}
