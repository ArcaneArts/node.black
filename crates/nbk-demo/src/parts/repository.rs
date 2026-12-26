//! The code of the booking service: who wrote what, two pull requests that were
//! merged, and three that are open. One of those is in conflict with `main`.

use super::content;
use crate::Size;
use crate::script::Script;
use nbk_core::Time;
use nbk_driver::{Value, json};
use std::collections::BTreeMap;

const AT: &str = "/booking/boathouse";

/// What each branch has in it, to change a passage without writing the whole
/// file again.
struct Code<'a> {
    s: &'a mut Script,
    branches: BTreeMap<&'static str, BTreeMap<&'static str, String>>,
}

/// One changed file: a whole new one, a passage in an old one, or one less.
enum Change {
    New(&'static str, String),
    Edit(&'static str, &'static str, &'static str),
    Gone(&'static str),
}
use Change::{Edit, Gone, New};

impl Code<'_> {
    fn call(&mut self, at: Time, who: &str, action: &str, on: Value, input: Value) -> &mut Script {
        let call = json!({ "ref": AT, "action": action, "on": on, "input": input });
        self.s.run(at, who, "call", call)
    }

    fn branch(&mut self, at: Time, who: &str, name: &'static str) {
        let files = self.branches["main"].clone();
        self.branches.insert(name, files);
        let input = json!({ "name": name, "from": "main" });
        self.call(at, who, "make_branch", Value::Null, input);
    }

    /// Commits changes, and keeps the ID of the commit under a name.
    fn commit(
        &mut self,
        at: Time,
        who: &str,
        branch: &'static str,
        name: &str,
        message: &str,
        changes: Vec<Change>,
    ) {
        let files = self.branches.entry(branch).or_default();
        let mut sent = Vec::new();
        for change in changes {
            let (path, text) = match change {
                New(path, text) => (path, text),
                Edit(path, from, to) => {
                    let now = files.get(path).expect("a file that was written");
                    assert_eq!(now.matches(from).count(), 1, "{path} has {from:?} once");
                    (path, now.replacen(from, to, 1))
                }
                Gone(path) => {
                    files.remove(path).expect("a file that was written");
                    sent.push(json!({ "path": path, "gone": true }));
                    continue;
                }
            };
            sent.push(json!({ "path": path, "text": text }));
            files.insert(path, text);
        }
        let input = json!({ "branch": branch, "files": sent, "message": message });
        self.call(at, who, "write_files", Value::Null, input)
            .keep(&format!("commit {name}"), "/reply/commit");
    }

    fn pull(
        &mut self,
        at: Time,
        who: &str,
        from: &'static str,
        title: &str,
        text: &str,
        more: Value,
    ) {
        let mut input = more;
        input["title"] = title.into();
        input["text"] = text.into();
        input["from"] = from.into();
        input["into"] = "main".into();
        self.call(at, who, "open_pull", Value::Null, input)
            .keep(&format!("pull {from}"), "/reply/id");
    }

    fn on_pull(&mut self, at: Time, who: &str, from: &str, action: &str, input: Value) {
        self.call(
            at,
            who,
            action,
            json!(format!("{{{{got pull {from}}}}}")),
            input,
        );
    }

    fn check(&mut self, at: Time, commit: &str, state: &str, text: &str) {
        let commit = format!("{{{{got commit {commit}}}}}");
        let input = json!({ "commit": commit, "name": "tests", "state": state, "text": text });
        self.call(at, "sam", "report_check", Value::Null, input);
    }
}

fn new(path: &'static str, text: &str) -> Change {
    New(path, text.to_owned())
}

pub fn write(s: &mut Script) {
    s.make(s.at(-38, 9, 50), "sam", AT, "repository", json!({}));
    let mut code = Code {
        s,
        branches: BTreeMap::new(),
    };
    let when = code.s.when.clone();
    let at = |days, hour, minute| when.at(days, hour, minute);
    let slots = content!("code/src/slots.rs").replace("[6, 7]", "[1, 2]");
    code.commit(at(-38, 10, 5), "sam", "main", "first", "Make all slots of a month ahead, empty\n\nSee the first decision for why it is not the other way around.", vec![
        new("README.md", content!("code/README.md")),
        new("Cargo.toml", content!("code/Cargo.toml")),
        new(".gitignore", content!("code/gitignore")),
        new("src/main.rs", content!("code/src/main.rs")),
        New("src/slots.rs", slots),
    ]);
    if code.s.size == Size::Tiny {
        return;
    }
    code.commit(at(-37, 14, 20), "sam", "main", "holds", "Hold a slot for ten minutes", vec![
        new("src/holds.rs", content!("code/src/holds.rs")),
        new("src/lib.rs", "//! What the service knows. `main` only starts it.\n\npub mod holds;\npub mod slots;\n"),
        Edit("src/main.rs", "mod slots;\n\nuse slots::Slots;", "use boathouse::slots::Slots;"),
    ]);
    code.commit(
        at(-33, 11, 10),
        "sam",
        "main",
        "letters",
        "Write a letter after booking, and one the evening before",
        vec![
            New(
                "src/letters.rs",
                content!("code/src/letters.rs")
                    .replace("         If you cannot come: {link}\\n\\n\\\n", "")
                    .replace(", link: &str", ""),
            ),
            Edit(
                "src/lib.rs",
                "pub mod slots;",
                "pub mod letters;\npub mod slots;",
            ),
        ],
    );
    code.commit(at(-31, 16, 40), "sam", "main", "link", "Put the link for changing a booking in the letter\n\nNo accounts. Whoever has the letter can move or cancel the row.", vec![
        new("src/letters.rs", content!("code/src/letters.rs")),
    ]);
    code.commit(
        at(-27, 7, 50),
        "lee",
        "main",
        "names",
        "The boats are 6 and 7. 1 and 2 are firewood",
        vec![Edit("src/slots.rs", "[1, 2]", "[6, 7]")],
    );
    code.commit(
        at(-26, 15, 0),
        "mika",
        "main",
        "page",
        "A page that looks like us",
        vec![
            new("web/index.html", content!("code/web/index.html")),
            new("web/style.css", content!("code/web/style.css")),
        ],
    );
    code.commit(
        at(-25, 18, 30),
        "lee",
        "main",
        "door",
        "Write down what hangs on the door",
        vec![new(
            "docs/door.md",
            "# On the door\n\nBoats go out from nine to six.\n\nNo booking, no boat. The booking is on your phone, or in your letter.\n",
        )],
    );
    let weather = content!("code/src/weather.rs");
    let without_tests = weather.split("\n#[cfg(test)]").next().unwrap_or_default();
    let trusting = without_tests.replace(
        "    // No answer is not good weather.\n    reading.is_some_and(|reading| reading.force <= CLOSE_ABOVE)",
        "    reading.is_none_or(|reading| reading.force <= CLOSE_ABOVE)",
    );
    code.commit(
        at(-18, 12, 10),
        "sam",
        "main",
        "weather",
        "Let the wind decide at seven",
        vec![
            New("src/weather.rs", trusting),
            Edit(
                "src/lib.rs",
                "pub mod slots;",
                "pub mod slots;\npub mod weather;",
            ),
        ],
    );

    // Claude's first one.
    code.branch(at(-17, 10, 2), "claude", "silent-station");
    code.commit(
        at(-17, 10, 6),
        "claude",
        "silent-station",
        "silent",
        "Close the day if the weather station does not answer",
        vec![new("src/weather.rs", weather)],
    );
    code.pull(at(-17, 10, 8), "claude", "silent-station", "Close the day if the weather station does not answer",
        "Without an answer the day was on. {{day -18}} it was a gull and the station said 0, and next time it may say nothing at all, at seven as well.\n\nThe test covers a calm day, a windy day and no answer.",
        json!({ "reviewers": ["{{user sam}}"] }));
    code.check(at(-17, 10, 12), "silent", "passed", "3 tests");
    let yes =
        json!({ "says": "approved", "text": "Yes. Jo would rather stay home once too often." });
    code.on_pull(at(-17, 11, 30), "sam", "silent-station", "review", yes);
    code.on_pull(
        at(-17, 11, 31),
        "sam",
        "silent-station",
        "merge_pull",
        json!({ "how": "squash" }),
    );
    let merged = code.branches["silent-station"].clone();
    code.branches.insert("main", merged);

    code.call(at(-6, 9, 5), "sam", "make_tag", Value::Null,
        json!({ "name": "trial-1", "on": "main", "message": "What Jo and Lee tried on two phones" }));

    // The one everybody talked about.
    let title = "Check the hold again when the name is written";
    code.branch(at(-5, 15, 36), "claude", "late-name");
    code.commit(
        at(-5, 15, 44),
        "claude",
        "late-name",
        "red",
        "Test two people and one boat\n\nThis fails, as Jo and Lee showed.",
        vec![new("tests/holds.rs", content!("code/tests/holds.rs"))],
    );
    code.check(
        at(-5, 15, 49),
        "red",
        "failed",
        "holds.rs: a_hold_that_ran_out_does_not_win",
    );
    code.commit(
        at(-4, 10, 58),
        "claude",
        "late-name",
        "green",
        "Give every hold a number, and check it at the end",
        vec![new("src/holds.rs", content!("code/src/holds fixed.rs"))],
    );
    code.pull(at(-4, 11, 6), "claude", "late-name", title,
        "Jo picked hull 7, took longer than ten minutes, and Lee picked it in between. Both got a letter.\n\nA hold now has a number. Whoever finishes has to show the number that counts, so only the last hold can win.\n\nThe first commit is the test alone, so you can see it fail.",
        json!({ "reviewers": ["{{user sam}}"], "labels": ["bug"] }));
    code.check(at(-4, 11, 10), "green", "passed", "4 tests");
    let yes = json!({ "says": "approved", "text": "Read it, like it. The number is better than comparing times, which is what I would have done." });
    code.on_pull(at(-4, 11, 38), "sam", "late-name", "review", yes);
    code.on_pull(
        at(-4, 11, 40),
        "sam",
        "late-name",
        "merge_pull",
        json!({ "how": "merge" }),
    );
    let merged = code.branches["late-name"].clone();
    code.branches.insert("main", merged);

    // What Lee wrote in the evening, and what Sam changed since: the same line,
    // the same end of a file, and a file that is gone.
    let too_strong = "If the wind is too strong, you hear from us at seven.";
    let start = "The settings are in `settings.toml` and are read again every minute.\n";
    code.branch(at(-4, 20, 15), "lee", "word-of-jo");
    code.commit(at(-4, 20, 40), "lee", "word-of-jo", "jo", "Say it the way Jo says it", vec![
        Edit("src/letters.rs", too_strong, "Jo looks at the water at seven. If it is a no, you get a letter."),
        Edit("README.md", start, "The settings are in `settings.toml` and are read again every minute.\n\nAsk Jo about the boats, and Lee about the letters.\n"),
        Edit("docs/door.md", "No booking, no boat.", "Jo says: no booking, no boat."),
    ]);
    code.pull(
        at(-4, 20, 44),
        "lee",
        "word-of-jo",
        "Say it the way Jo says it",
        "Nobody on the pier says \"too strong\". They say what Jo says.",
        json!({ "reviewers": ["{{user sam}}"] }),
    );
    code.commit(at(-3, 9, 30), "sam", "main", "shorter", "Say who decides about the wind, and take the paper off the door", vec![
        Edit("src/letters.rs", too_strong, "At seven we decide about the wind, and write to you if it is too strong."),
        Edit("README.md", start, "The settings are in `settings.toml` and are read again every minute.\n\nQuestions go to the chat of the booking folder.\n"),
        Gone("docs/door.md"),
    ]);

    let rule = json!({
        "branches": "main", "keep_history": true, "keep": true, "through_pull": true,
        "approvals": 1, "checks": ["tests"],
    });
    code.call(at(-3, 14, 0), "sam", "add_rule", Value::Null, rule);

    // A draft that waits for Mika.
    code.branch(at(-1, 16, 30), "sam", "both-boats");
    code.commit(at(-1, 17, 5), "sam", "both-boats", "boats", "Show both boats side by side", vec![
        Edit("web/index.html", "  <ul id=\"slots\"></ul>\n", "  <div class=\"boats\">\n    <section><h2>Hull 6</h2><ul data-boat=\"6\"></ul></section>\n    <section><h2>Hull 7</h2><ul data-boat=\"7\"></ul></section>\n  </div>\n"),
        Edit("web/style.css", "#slots { list-style: none; padding: 0; }\n#slots li { padding: .7em 0; border-bottom: 1px solid #d8c9a8; }\n#slots .held { opacity: .5; }", ".boats { display: grid; grid-template-columns: 1fr 1fr; gap: 2em; }\n.boats ul { list-style: none; padding: 0; }\n.boats li { padding: .7em 0; border-bottom: 1px solid #d8c9a8; }\n.boats .held { opacity: .5; }"),
    ]);
    code.pull(
        at(-1, 17, 9),
        "sam",
        "both-boats",
        "Show both boats side by side",
        "People asked Jo which boat is which. Now they see it.\n\nMika, I guessed the distances.",
        json!({ "draft": true, "reviewers": ["{{user mika}}"] }),
    );
    code.check(at(-1, 17, 14), "boats", "passed", "4 tests");
    let ago = |minutes| when.ago(minutes);
    let no = json!({ "says": "changes", "text": "On my phone the columns are too narrow for \"14:30, held\". One below the other under 30em, please. The rest is good." });
    code.on_pull(ago(150), "mika", "both-boats", "review", no);

    // And one that does not work yet.
    code.branch(ago(56), "claude", "low-tide");
    code.commit(ago(52), "claude", "low-tide", "tide", "Say in the evening letter when the tide is low", vec![
        Edit("src/letters.rs", "pub fn tomorrow(name: &str, when: &str) -> String {", "pub fn tomorrow(name: &str, when: &str, low_tide: &str) -> String {"),
        Edit("src/letters.rs", "At seven we decide about the wind, and write to you if it is too strong.\\n\\n\\\n", "At seven we decide about the wind, and write to you if it is too strong.\\n\\n\\\n         The tide is lowest at {low_tide}. Boots are a good idea.\\n\\n\\\n"),
    ]);
    code.pull(ago(50), "claude", "low-tide", "Say in the evening letter when the tide is low",
        "Asked for in the chat of the booking folder. The times come from the table Jo keeps.\n\nOpen: the test for the letters fails, because I do not know yet what to write on a day with two low tides. Jo, which one do people need?",
        json!({ "reviewers": ["{{user sam}}", "{{user jo}}"] }));
    code.check(
        ago(46),
        "tide",
        "failed",
        "letters.rs: a day with two low tides",
    );
}
