//! What people write beside a file: about a sentence, a spot in a picture, or
//! all of it.

use crate::Size;
use crate::script::Script;
use nbk_core::Time;
use nbk_driver::{Value, json};

/// A conversation about one file.
struct Talk<'a> {
    s: &'a mut Script,
    path: &'static str,
    /// The name of the thread, for the replies.
    name: String,
    last: (Time, &'static str),
}

impl Talk<'_> {
    fn reply(mut self, at: Time, who: &'static str, text: &str) -> Self {
        let thread = format!("{{{{got {}}}}}", self.name);
        let input = json!({ "ref": self.path, "text": text, "thread": thread });
        self.s.run(at, who, "comment", input);
        self.last = (at, who);
        self
    }

    /// Whoever spoke last marks it as done, a minute later.
    fn done(self) {
        let (at, who) = self.last;
        let thread = format!("{{{{got {}}}}}", self.name);
        let input = json!({ "ref": self.path, "thread": thread, "on": true });
        self.s.run(at + 60_000, who, "resolve", input);
    }
}

/// Starts a conversation. `place` is the words it is about, a spot in a
/// picture, or nothing.
fn talk<'a>(
    s: &'a mut Script,
    at: Time,
    who: &'static str,
    path: &'static str,
    place: Value,
    text: &str,
) -> Talk<'a> {
    let name = format!("thread {path} {at}");
    let input = json!({ "ref": path, "text": text, "place": place });
    s.run(at, who, "comment", input).keep(&name, "/id");
    Talk {
        s,
        path,
        name,
        last: (at, who),
    }
}

fn words(quote: &str) -> Value {
    json!({ "quote": quote })
}

fn spot(x: f32, y: f32) -> Value {
    json!({ "x": x, "y": y })
}

pub fn write(s: &mut Script) {
    let at = |s: &Script, days, hour, minute| s.at(days, hour, minute);
    let brief = "/launch/launch brief.md";
    let (a, b) = (at(s, -29, 9, 5), at(s, -29, 9, 40));
    talk(
        s,
        a,
        "lee",
        brief,
        words("without swearing"),
        "Down is easy. The swearing is when they carry it up.",
    )
    .reply(b, "dana", "Then we do not mention up.")
    .done();
    if s.size == Size::Tiny {
        return;
    }
    let (a, b) = (at(s, -14, 16, 12), at(s, -14, 16, 14));
    talk(
        s,
        a,
        "sam",
        brief,
        words("64 of the 117"),
        "Is that people or letters? I count 112 people.",
    )
    .reply(b, "claude", "Letters. Five of them wrote twice.");
    let a = s.ago(12);
    talk(
        s,
        a,
        "dana",
        brief,
        words("Who answers the phone on the first Saturday?"),
        "I do. Put me in the calendar, please.",
    );

    let fog = "/launch/photos/01 jetty in the fog.jpg";
    let (a, b, c) = (at(s, -7, 11, 6), at(s, -7, 11, 20), at(s, -7, 11, 24));
    talk(
        s,
        a,
        "dana",
        fog,
        spot(0.21, 0.80),
        "Can we lose the posts? They pull my eye to the left.",
    )
    .reply(
        b,
        "noor",
        "They are your posts. People will tie a boat to them.",
    )
    .reply(c, "dana", "You are right. They stay.")
    .done();
    let evening = "/launch/photos/04 evening, first try.jpg";
    let (a, b) = (at(s, -5, 9, 10), at(s, -5, 10, 2));
    talk(
        s,
        a,
        "mika",
        evening,
        spot(0.80, 0.20),
        "The headline goes here, so please keep this corner as empty as it is.",
    )
    .reply(
        b,
        "noor",
        "It will be emptier. I go again when there are no clouds.",
    );
    let c = s.ago(66);
    talk(
        s,
        c,
        "claude",
        evening,
        spot(0.36, 0.72),
        "On a phone the picture is cut at the sides, and then the boat touches the edge. A little more water on the left would help.",
    );

    let handbook = "/handbook.md";
    let (a, b) = (at(s, -4, 8, 25), at(s, -4, 9, 40));
    talk(
        s,
        a,
        "dana",
        handbook,
        words("before leaving, not after"),
        "Three people forgot this week. One of them was me.",
    )
    .reply(b, "sam", "There is a pen on a string now.");

    let site = "/launch/website text.md";
    let (a, b, c) = (at(s, -12, 9, 15), at(s, -12, 9, 31), at(s, -12, 9, 33));
    talk(
        s,
        a,
        "jo",
        site,
        words("room for two and a picnic"),
        "How big is the picnic? People will ask.",
    )
    .reply(b, "mika", "Small. No chairs.")
    .reply(c, "jo", "I will say no chairs.")
    .done();

    let prices = "/launch/price list.csv";
    let (a, b) = (at(s, -8, 14, 20), at(s, -8, 14, 41));
    talk(
        s,
        a,
        "dana",
        prices,
        words("Delivery farther away"),
        "[@Ines]({{ref /avatars/ines}}) do they really have to ask?",
    )
    .reply(
        b,
        "ines",
        "Yes. It depends on the ferry, and the ferry depends on the weather.",
    );

    let hours = "/booking/opening hours.yaml";
    let (a, b) = (at(s, -10, 16, 3), at(s, -9, 9, 12));
    talk(
        s,
        a,
        "jo",
        hours,
        words("saturday"),
        "An hour later. Nobody comes at nine on a Saturday, and neither do I.",
    )
    .reply(b, "sam", "Fair.")
    .done();

    let deal = "/legal/agreement with Aldersund.docx";
    let a = at(s, -22, 15, 35);
    talk(
        s,
        a,
        "ines",
        deal,
        Value::Null,
        "This is the one we both signed. The paper is in the blue folder.",
    );
    let budget = "/money/budget {{year 14}}.xlsx";
    let (a, b) = (at(s, -5, 13, 0), at(s, -5, 13, 25));
    talk(s, a, "dana", budget, Value::Null, "So 30 kits is the line?").reply(
        b,
        "ines",
        "Below 30 I start to sleep badly. 40 would be nice.",
    );
    let manual = "/workshop/building manual.md";
    let a = s.ago(108);
    talk(
        s,
        a,
        "jo",
        manual,
        words("a wire is too tight"),
        "[@Lee]({{ref /avatars/lee}}) how tight is too tight? I bent one yesterday.",
    );
}
