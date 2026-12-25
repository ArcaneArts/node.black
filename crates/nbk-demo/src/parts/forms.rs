//! A form that anybody can fill in, and one for whoever works here.

use crate::Size;
use crate::script::Script;
use nbk_driver::{Value, json};

const ROWS: &str = "/launch/test rows";
const BOATS: &str = "/workshop/take a boat out";

fn call(at: &str, action: &str, input: Value) -> Value {
    json!({ "ref": at, "action": action, "input": input })
}

pub fn write(s: &mut Script) {
    if s.size == Size::Tiny {
        return;
    }
    test_rows(s);
    boats(s);
}

/// Asks a question, and keeps its ID for those that depend on it.
fn ask(s: &mut Script, at: i64, who: &str, form: &str, name: &str, question: Value) {
    s.run(at, who, "call", call(form, "add_question", question));
    s.keep(&format!("question {name}"), "/reply/id");
}

/// `{{got question …}}` is the ID of a question.
fn question(name: &str) -> String {
    format!("{{{{got question {name}}}}}")
}

/// People from outside say that they want to row the new boat.
fn test_rows(s: &mut Script) {
    let made = |s: &Script, minute| s.at(-9, 10, minute);
    let about = json!({
        "intro": "On {{date 14}} we open orders for the **Plover**, 3.4 meters and 39 kilos. \
                  Before that you can row it, for half an hour and for free.",
        "thanks": "Thank you. Mika writes to you with a time, usually the next day.",
        "closed_text": "All test rows are taken. Orders open soon.",
    });
    s.make(made(s, 0), "mika", ROWS, "form", about);
    for (minute, name, what) in [
        (
            2,
            "name",
            json!({ "label": "Your name", "type": "text", "must": true }),
        ),
        (
            3,
            "mail",
            json!({ "label": "Your mail address", "type": "text", "must": true,
            "help": "Only to agree on a time" }),
        ),
        (
            4,
            "day",
            json!({ "label": "Which day suits you?", "type": "several_of", "must": true,
            "options": ["Friday", "Saturday", "Sunday"] }),
        ),
        (
            5,
            "rowed",
            json!({ "label": "Have you rowed before?", "type": "yes_no", "must": true }),
        ),
        (
            6,
            "where",
            json!({ "label": "What do you row now?", "type": "text",
            "show": { "question": question("rowed"), "is": "is", "value": true } }),
        ),
        (
            7,
            "swim",
            json!({ "label": "Can you swim 50 meters?", "type": "yes_no", "must": true }),
        ),
        (
            8,
            "tall",
            json!({ "label": "How tall are you, in centimeters?", "type": "number",
            "help": "So that we can set the foot rest" }),
        ),
        (
            9,
            "photo",
            json!({ "label": "A photo of where you row", "type": "files" }),
        ),
        (
            10,
            "more",
            json!({ "label": "Anything we should know?", "type": "long_text" }),
        ),
    ] {
        ask(s, made(s, minute), "mika", ROWS, name, what);
    }
    s.open(made(s, 30), "mika", ROWS, "On the website", "a visitor");
    for (days, hour, minute, values) in [
        (
            -8,
            12,
            14,
            json!({ "Your name": "Rosa Blum", "Your mail address": "rosa@blum.example",
            "Which day suits you?": ["Saturday", "Sunday"], "Have you rowed before?": true,
            "What do you row now?": "An old clinker skiff, 5 meters and far too heavy",
            "Can you swim 50 meters?": true, "How tall are you, in centimeters?": 168,
            "Anything we should know?": "I would bring my daughter, who is eleven.\nIs there a life jacket for her?" }),
        ),
        (
            -8,
            17,
            40,
            json!({ "Your name": "Tunde Okafor", "Your mail address": "tunde@okafor.example",
            "Which day suits you?": ["Friday"], "Have you rowed before?": false,
            "Can you swim 50 meters?": true, "How tall are you, in centimeters?": 191 }),
        ),
        (
            -6,
            9,
            5,
            json!({ "Your name": "Harbor Rowing Club", "Your mail address": "office@harbor-rowing.example",
            "Which day suits you?": ["Sunday"], "Have you rowed before?": true,
            "What do you row now?": "Two coastal quads", "Can you swim 50 meters?": true,
            "Anything we should know?": "Four of us would like to come, one after the other." }),
        ),
        (
            -3,
            20,
            51,
            json!({ "Your name": "Elif", "Your mail address": "elif@post.example",
            "Which day suits you?": ["Friday", "Saturday", "Sunday"], "Have you rowed before?": false,
            "Can you swim 50 meters?": false,
            "Anything we should know?": "I learn it at the moment!" }),
        ),
        (
            -1,
            14,
            22,
            json!({ "Your name": "Greta Lind", "Your mail address": "greta.lind@post.example",
            "Which day suits you?": ["Saturday"], "Have you rowed before?": true,
            "What do you row now?": "A Whitehall from 1998", "Can you swim 50 meters?": true,
            "How tall are you, in centimeters?": 175 }),
        ),
    ] {
        // What the link leads to is the top for whoever has it.
        let sent = call("/", "fill_in", json!({ "values": values }));
        s.run(s.at(days, hour, minute), "a visitor", "call", sent);
    }
    // Jo helps with the test rows, and wants to hear of new ones.
    let tell = call(ROWS, "tell_me", json!({ "on": true }));
    s.run(s.at(-8, 9, 12), "jo", "call", tell);
}

/// Whoever takes a boat out says so, and into which calendar it goes.
fn boats(s: &mut Script) {
    let made = |s: &Script, minute| s.at(-30, 11, minute);
    let about =
        json!({ "intro": "Before you take one of our boats out.", "thanks": "Mind the ferry." });
    s.make(made(s, 0), "lee", BOATS, "form", about);
    for (minute, name, what) in [
        (
            1,
            "boat",
            json!({ "label": "Which boat?", "type": "one_of", "must": true,
            "options": ["Plover 1", "Plover 2", "The old dinghy"] }),
        ),
        (
            2,
            "from",
            json!({ "label": "From when?", "type": "time", "must": true }),
        ),
        (
            3,
            "alone",
            json!({ "label": "Do you go alone?", "type": "yes_no", "must": true }),
        ),
        (
            4,
            "ashore",
            json!({ "label": "Who knows when you are back?", "type": "text",
            "need": { "question": question("alone"), "is": "is", "value": true } }),
        ),
        (
            5,
            "calendar",
            json!({ "label": "Which calendar does it go in?", "type": "node",
            "kind": "calendar", "help": "One of yours" }),
        ),
    ] {
        ask(s, made(s, minute), "lee", BOATS, name, what);
    }
    for (days, hour, who, values) in [
        (
            -12,
            8,
            "lee",
            json!({ "Which boat?": "Plover 1", "From when?": s.at(-12, 10, 0),
            "Do you go alone?": true, "Who knows when you are back?": "Jo" }),
        ),
        (
            -5,
            15,
            "jo",
            json!({ "Which boat?": "The old dinghy", "From when?": s.at(-4, 8, 30),
            "Do you go alone?": false }),
        ),
    ] {
        let sent = call(BOATS, "fill_in", json!({ "values": values }));
        s.run(s.at(days, hour, 20), who, "call", sent);
    }
}
