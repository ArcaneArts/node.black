//! One file of every kind that the others do not bring, so that opening each of
//! them can be tried.

use super::content;
use crate::Size;
use crate::make::art::Scene;
use crate::make::letter::{Enclosed, eml};
use crate::make::odt::odt;
use crate::make::paper::Paper;
use crate::make::pptx::pptx;
use crate::make::{film, font, pdf};
use crate::script::Script;

pub fn write(s: &mut Script) {
    if s.size == Size::Tiny {
        return;
    }
    s.file(
        s.at(-6, 17, 55),
        "noor",
        "/launch/photos/06 rowing past.mp4",
        film::rowing_past(),
    );
    s.file(
        s.at(-13, 11, 0),
        "mika",
        "/launch/letters for the bow.ttf",
        font::bow(),
    );
    talk(s);
    let days = lines(s, content!("launch/launch days.ics"));
    s.file(s.at(-10, 9, 0), "jo", "/launch/launch days.ics", days);
    letter(s);
    s.text(
        s.at(-12, 15, 30),
        "ines",
        "/legal/call with the harbor office.rtf",
        content!("legal/call with the harbor office.rtf"),
    );
    // Mailboxes have the line ends of the computer they are on.
    s.text(
        s.at(-32, 10, 0),
        "dana",
        "/company/letters from the first year.mbox",
        content!("company/letters from the first year.mbox"),
    );
    s.text(
        s.at(-1, 7, 12),
        "sam",
        "/booking/wind at the harbor.xml",
        content!("booking/wind at the harbor.xml"),
    );
    let paper = s.when.fill(content!("workshop/our first apprentice.md"));
    let paper = odt(&Paper::read("Lee", &paper), s.when.work(-15));
    s.file(
        s.at(-15, 16, 45),
        "lee",
        "/workshop/our first apprentice.odt",
        paper,
    );
}

/// With its dates, and with the line ends that mail and calendars want.
fn lines(s: &Script, text: &str) -> Vec<u8> {
    s.when.fill(text).replace('\n', "\r\n").into_bytes()
}

fn talk(s: &mut Script) {
    let day = s.when.fill("{{date launch}}");
    let opens = format!("Orders open on {day}");
    let slides = [
        (
            "A boat two people can carry",
            vec!["Tidewater, at the boat fair", "Mika"],
        ),
        (
            "The Plover",
            vec![
                "3.4 meters, 39 kilos",
                "One person, or two who like each other",
                "Okoume, spruce and epoxy",
            ],
        ),
        (
            "Finished, or as a kit",
            vec![
                "Finished: 4,900",
                "Kit: 1,650, and about 80 hours",
                "Everything is cut, nothing is glued",
            ],
        ),
        (
            "Come and row",
            vec![
                opens.as_str(),
                "Test rows from the jetty, half an hour each",
            ],
        ),
    ];
    let file = pptx(&slides, s.when.work(-11));
    s.file(
        s.at(-11, 13, 20),
        "mika",
        "/launch/talk at the boat fair.pptx",
        file,
    );
}

/// A letter with a picture in it, a file, and something that would tell the
/// sender when it is read.
fn letter(s: &mut Script) {
    let jetty = Scene {
        seed: 21,
        sky: 2,
        sun: (0.7, 0.57),
        fog: 0.35,
        boats: &[],
        jetty: true,
    };
    let picture = jetty.paint(280).jpeg();
    let paper = "# Repair of a lamp\n\nThe lamp at the end of jetty 4 is replaced by the harbor. \
                 It costs the tenant nothing.\n\n___ Anton Visser, harbor master";
    let paper = pdf::pdf(&Paper::read("Harbor Office", paper));
    let head = s.when.fill(
        "From: Anton Visser <office@harbor.example>\n\
         To: Ines <ines@tidewater.example>\n\
         Cc: Dana <dana@tidewater.example>\n\
         Subject: The light on the jetty\n\
         Date: {{sent -9}} 08:20:00 +0100\n\
         Message-ID: <4711@harbor.example>",
    );
    let letter = eml(
        &head,
        content!("legal/the light on the jetty.txt"),
        content!("legal/the light on the jetty.html"),
        &Enclosed {
            kind: "image/jpeg",
            name: "jetty.jpg",
            bytes: &picture,
        },
        &Enclosed {
            kind: "application/pdf",
            name: "repair of a lamp.pdf",
            bytes: &paper,
        },
    );
    s.file(
        s.at(-9, 9, 10),
        "ines",
        "/legal/the light on the jetty.eml",
        letter,
    );
}
