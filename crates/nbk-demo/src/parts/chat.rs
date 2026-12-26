//! What people say to each other. The words are in `content/chat`.

use super::content;
use crate::Size;
use crate::script::Script;
use nbk_core::{Level, Time};
use nbk_driver::{Value, json};

/// One line of a conversation.
#[derive(Debug, PartialEq)]
struct Line {
    at: Time,
    who: String,
    says: Says,
}

#[derive(Debug, PartialEq)]
enum Says {
    Message {
        id: String,
        /// The message whose thread it is in.
        thread: Option<String>,
        text: String,
    },
    Reaction {
        to: String,
        emoji: String,
    },
}

/// Reads a conversation. A line is when, who and what:
///
/// ```text
/// -13 11:30 dana [date] It is decided.
///     A line that starts with spaces goes on with the message above.
/// -13 11:41 ines >date Fine for me.
/// -13 12:03 +❤️ date mika
/// ~22 sam This was 22 minutes ago.
/// ```
fn read(s: &Script, place: &str, text: &str) -> Vec<Line> {
    // Made from the place and a name, so it is the same every time.
    let id = |name: &str| format!("demo{place}{name}");
    let mut out: Vec<Line> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("    ") {
            if let Some(Says::Message { text, .. }) = out.last_mut().map(|line| &mut line.says) {
                text.push('\n');
                text.push_str(line.trim_start());
            }
            continue;
        }
        let odd = || format!("line {} of {place}: {line}", n + 1);
        let next = |rest: &str| {
            let split = rest
                .split_once(' ')
                .map(|(a, b)| (a.to_owned(), b.to_owned()));
            split.unwrap_or_else(|| panic!("{} stops too soon", odd()))
        };
        let (when, rest) = next(line);
        let (at, rest) = match when.strip_prefix('~') {
            Some(minutes) => (
                s.ago(minutes.parse().unwrap_or_else(|_| panic!("{}", odd()))),
                rest,
            ),
            None => {
                let (clock, rest) = next(&rest);
                let (hour, minute) = clock.split_once(':').unwrap_or_else(|| panic!("{}", odd()));
                let number =
                    |text: &str| text.parse::<i8>().unwrap_or_else(|_| panic!("{}", odd()));
                let days = when.parse().unwrap_or_else(|_| panic!("{}", odd()));
                (s.at(days, number(hour), number(minute)), rest)
            }
        };
        if let Some(rest) = rest.strip_prefix('+') {
            let (emoji, rest) = next(rest);
            let (to, who) = next(&format!("{rest} "));
            // With one word it is who, about the message right above.
            let (to, who) = match who.trim() {
                "" => (None, to),
                who => (Some(to), who.to_owned()),
            };
            let above = out.iter().rev().find_map(|line| match &line.says {
                Says::Message { id, .. } => Some(id.clone()),
                Says::Reaction { .. } => None,
            });
            let to = to.map(|name| id(&name)).or(above);
            let to = to.unwrap_or_else(|| panic!("{}", odd()));
            out.push(Line {
                at,
                who,
                says: Says::Reaction { to, emoji },
            });
            continue;
        }
        let (who, rest) = next(&rest);
        let (thread, rest) = match rest.strip_prefix('>') {
            Some(rest) => {
                let (name, rest) = next(rest);
                (Some(id(&name)), rest)
            }
            None => (None, rest),
        };
        let is_name = |name: &&str| name.chars().all(|c| c.is_ascii_lowercase());
        let named = rest
            .strip_prefix('[')
            .and_then(|rest| rest.split_once("] "));
        let (name, text) = match named.filter(|(name, _)| is_name(name)) {
            Some((name, text)) => (name.to_owned(), text.to_owned()),
            None => (format!("{n:04}"), rest),
        };
        out.push(Line {
            at,
            who,
            says: Says::Message {
                id: id(&name),
                thread,
                text,
            },
        });
    }
    out
}

/// Says everything in a channel, and marks how far each person has read.
fn talk(s: &mut Script, place: &str, path: &str, text: &str, seen: &[(&str, i64)]) {
    let lines = read(s, place, text);
    for line in &lines {
        let (action, on, input) = match &line.says {
            Says::Message { id, thread, text } => {
                let input = json!({ "id": id, "text": text, "thread": thread });
                ("send", Value::Null, input)
            }
            Says::Reaction { to, emoji } => {
                ("react", json!(to), json!({ "emoji": emoji, "on": true }))
            }
        };
        let call = json!({ "ref": path, "action": action, "on": on, "input": input });
        s.run(line.at, &line.who, "call", call);
    }
    // Messages are numbered in the order they were sent.
    let mut sent: Vec<_> = lines
        .iter()
        .filter(|line| matches!(line.says, Says::Message { .. }))
        .map(|line| line.at)
        .collect();
    sent.sort_unstable();
    for (who, minutes) in seen {
        let at = s.ago(*minutes);
        let number = sent.partition_point(|sent| *sent <= at);
        let input = json!({ "to": number, "threads": false });
        let call = json!({ "ref": path, "action": "read", "input": input });
        s.run(at, who, "call", call);
    }
}

pub fn write(s: &mut Script) {
    let channel = |topic: &str, section: &str, position: u32, main: bool| json!({ "topic": topic, "section": section, "position": position, "main": main });
    let topic = channel("Everything that concerns everybody", "Tidewater", 1, false);
    s.make(s.at(-58, 9, 0), "dana", "/general", "channel", topic);
    // Jo can only read what is at the top, and talks here all the same.
    s.share(s.at(-58, 9, 1), "dana", "/general", "jo", Level::Write);
    s.share(s.at(-20, 9, 53), "dana", "/general", "claude", Level::Write);
    let seen = [
        ("dana", 46),
        ("sam", 140),
        ("lee", 44),
        ("mika", 48),
        ("ines", 50),
        ("jo", 200),
    ];
    talk(
        s,
        "general",
        "/general",
        content!("chat/general.txt"),
        &seen,
    );
    if s.size == Size::Tiny {
        return;
    }
    let topic = channel("What is for lunch", "Tidewater", 2, false);
    s.make(s.at(-57, 11, 0), "ines", "/company/lunch", "channel", topic);
    s.share(
        s.at(-57, 11, 1),
        "dana",
        "/company/lunch",
        "jo",
        Level::Write,
    );
    talk(
        s,
        "lunch",
        "/company/lunch",
        content!("chat/lunch.txt"),
        &[("dana", 130), ("lee", 132), ("mika", 129)],
    );

    let topic = channel("The Plover, until {{date launch}}", "Work", 3, true);
    s.make(s.at(-14, 9, 25), "mika", "/launch/chat", "channel", topic);
    let seen = [
        ("dana", 40),
        ("sam", 92),
        ("lee", 160),
        ("mika", 21),
        ("ines", 60),
        ("jo", 80),
        ("claude", 90),
    ];
    talk(
        s,
        "launch",
        "/launch/chat",
        content!("chat/launch.txt"),
        &seen,
    );
    let pin = |id: &str| json!({ "ref": "/launch/chat", "action": "pin", "on": id, "input": { "on": true } });
    s.run(s.at(-14, 9, 36), "mika", "call", pin("demolaunchbrief"));

    let topic = channel("Wood, glue, boats", "Work", 4, true);
    s.make(s.at(-46, 7, 40), "lee", "/workshop/chat", "channel", topic);
    let seen = [("lee", 110), ("jo", 125), ("ines", 116), ("mika", 300)];
    talk(
        s,
        "workshop",
        "/workshop/chat",
        content!("chat/workshop.txt"),
        &seen,
    );

    let topic = channel("The booking service", "Work", 5, true);
    s.make(s.at(-28, 9, 40), "sam", "/booking/chat", "channel", topic);
    let seen = [("sam", 62), ("jo", 57), ("claude", 63), ("lee", 330)];
    talk(
        s,
        "booking",
        "/booking/chat",
        content!("chat/booking.txt"),
        &seen,
    );
    // Jo can only read that folder, and has something to say about it.
    s.share(s.at(-28, 9, 42), "sam", "/booking/chat", "jo", Level::Write);
    poll(s);

    for (days, owner, other, name, place, text, seen) in [
        (
            -19,
            "dana",
            "sam",
            "Sam",
            "danasam",
            content!("chat/direct dana sam.txt"),
            [("dana", 30), ("sam", 30)],
        ),
        (
            -10,
            "jo",
            "lee",
            "Lee",
            "jolee",
            content!("chat/direct jo lee.txt"),
            [("jo", 164), ("lee", 160)],
        ),
        // Dana has not seen the last one yet.
        (
            -7,
            "mika",
            "dana",
            "Dana",
            "mikadana",
            content!("chat/direct mika dana.txt"),
            [("mika", 73), ("dana", 200)],
        ),
    ] {
        let folder = format!("/avatars/{owner}/Messages");
        s.folder(s.at(days, 8, 50), owner, &folder);
        let path = format!("{folder}/{name}");
        let people = json!({ "people": [format!("{{{{user {other}}}}}")] });
        s.make(s.at(days, 8, 51), owner, &path, "direct", people);
        s.share(s.at(days, 8, 51), owner, &path, other, Level::Write);
        talk(s, place, &path, text, &seen);
    }
}

/// A question to everybody, which is still open.
fn poll(s: &mut Script) {
    let question = json!({
        "id": "demopollevening",
        "question": "The evening after the launch: what do we do?",
        "options": ["Soup in the boathouse", "The fish place", "Sleep"],
        "until": s.at(3, 17, 0),
    });
    let call = |action: &str, on: Value, input: Value| json!({ "ref": "/general", "action": action, "on": on, "input": input });
    s.run(
        s.at(-1, 13, 5),
        "dana",
        "call",
        call("poll", Value::Null, question),
    );
    for (hour, minute, who, pick) in [
        (13, 9, "lee", 0),
        (13, 20, "jo", 1),
        (14, 2, "mika", 0),
        (16, 45, "ines", 2),
    ] {
        let vote = call("vote", json!("demopollevening"), json!({ "picks": [pick] }));
        s.run(s.at(-1, hour, minute), who, "call", vote);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::When;
    use jiff::tz::TimeZone;

    #[test]
    fn a_conversation_is_read_line_by_line() {
        let when = When::new(1_798_195_200_000, TimeZone::UTC);
        let s = Script::new(when, Size::Tiny, Default::default());
        let text = "# Not said\n\n-1 09:12 dana [plan] Morning.\n    Second line.\n\
                    -1 09:13 lee >plan [x](y) is not a name\n-1 09:14 +👍 sam\n~5 +👍 plan jo\n";
        let message = |name: &str, thread: Option<&str>, text: &str| Says::Message {
            id: format!("demohere{name}"),
            thread: thread.map(|name| format!("demohere{name}")),
            text: text.into(),
        };
        let like = |name: &str| Says::Reaction {
            to: format!("demohere{name}"),
            emoji: "👍".into(),
        };
        let line = |at, who: &str, says| Line {
            at,
            who: who.into(),
            says,
        };
        let expected = [
            line(
                s.at(-1, 9, 12),
                "dana",
                message("plan", None, "Morning.\nSecond line."),
            ),
            line(
                s.at(-1, 9, 13),
                "lee",
                message("0004", Some("plan"), "[x](y) is not a name"),
            ),
            line(s.at(-1, 9, 14), "sam", like("0004")),
            line(s.ago(5), "jo", like("plan")),
        ];
        assert_eq!(read(&s, "here", text), expected);
    }
}
