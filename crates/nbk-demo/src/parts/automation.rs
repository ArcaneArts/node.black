//! Two things nobody at Tidewater does by hand any more.

use crate::Size;
use crate::script::Script;
use nbk_driver::json;

/// Whether everything they work with is there. A tiny Tidewater has neither the
/// channels nor the list of bugs.
fn can(s: &Script) -> bool {
    let needed = ["automation", "table", "channel"];
    s.size != Size::Tiny && needed.iter().all(|kind| s.has(kind))
}

/// Every working day at nine, the launch channel hears what is late.
pub fn write(s: &mut Script) {
    if !can(s) {
        return;
    }
    let at = s.at(-3, 11, 20);
    s.make(at, "mika", "/launch/what is late", "automation", json!({}));
    let first = s.at(-3, 9, 0);
    let late = json!([
        { "what": "{each.done}", "is": "is_not", "value": true },
        { "what": "{each.due}", "is": "below", "value": "{run.at|date}" },
    ]);
    let steps = json!([
        { "id": "late", "title": "Look for tasks that are late", "does": "find",
          "at": "/launch/tasks", "record": "row", "only": late },
        { "id": "any", "title": "Only if there are any", "does": "only_if",
          "only": [{ "what": "{late}", "is": "filled" }] },
        { "id": "say", "title": "Say so in the launch chat", "does": "call",
          "at": "/launch/chat", "action": "send",
          "input": { "text": "Late, {late|count} in all: {late.title}" } },
    ]);
    let start = json!({
        "when": "time", "first": first, "zone": s.when.zone(),
        "every": { "unit": "weeks", "days": ["mon", "tue", "wed", "thu", "fri"] },
    });
    save(s, at + 60_000, "mika", "/launch/what is late", start, steps);
}

/// What people write to support about booking becomes a bug, and Sam hears of it.
/// Sam runs the folder it is in and cannot open the inbox. So Sam can change this
/// one, and cannot turn it on.
pub fn letters(s: &mut Script) {
    if !can(s) {
        return;
    }
    let at = s.at(-5, 10, 5);
    s.make(
        at,
        "dana",
        "/booking/letters to bugs",
        "automation",
        json!({}),
    );
    let about = |word: &str| json!({ "what": "{start.subject}", "is": "has", "value": word });
    let start = json!({
        "when": "happens", "at": "/support", "what": "added", "record": "message",
        "only": [
            { "any": [about("booking"), about("same boat"), about("cannot book")] },
            // Not what we wrote ourselves, and not every answer.
            { "what": "{start.mine}", "is": "is_not", "value": true },
            { "none": [{ "what": "{start.subject}", "is": "starts", "value": "Re:" }] },
        ],
    });
    let steps = json!([
        { "id": "bug", "title": "Write down a bug", "does": "call", "at": "/booking/bugs",
          "action": "add", "input": {
              "title": "{start.subject}", "status": "New", "found_in": "a letter",
              "text": "{start.name} wrote:\n\n> {start.start}\n\n{start|link}",
          } },
        { "id": "tell", "title": "Tell the booking chat", "does": "call",
          "at": "/booking/chat", "action": "send",
          "input": { "text": "{start.name} wrote to support: {bug|link}" } },
    ]);
    save(
        s,
        at + 60_000,
        "dana",
        "/booking/letters to bugs",
        start,
        steps,
    );
}

fn save(
    s: &mut Script,
    at: nbk_core::Time,
    who: &str,
    path: &str,
    start: nbk_driver::Value,
    steps: nbk_driver::Value,
) {
    let input = json!({ "start": start, "steps": steps, "on": true });
    // It was just made, so there is nothing in it that they have not seen.
    let call = json!({ "ref": path, "action": "save", "input": input, "base": 0 });
    s.run(at, who, "call", call);
}
