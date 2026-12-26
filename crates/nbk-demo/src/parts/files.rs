//! Files that are not text: photographs, PDFs, Office files, an archive and a
//! sound.

use super::content;
use crate::Size;
use crate::exports;
use crate::make::art::Scene;
use crate::make::office::{Cell, docx, xlsx};
use crate::make::paper::Paper;
use crate::make::{pdf, sound, zip};
use crate::script::Script;

/// Who made a picture, when and where, and what is on it.
struct Shot {
    days: i32,
    hour: i8,
    minute: i8,
    who: &'static str,
    path: &'static str,
    scene: Scene,
}

const PLAIN: Scene = Scene {
    seed: 1,
    sky: 1,
    sun: (0.7, 0.4),
    fog: 0.0,
    boats: &[],
    jetty: false,
};

const SHOTS: &[Shot] = &[
    Shot {
        days: -7,
        hour: 10,
        minute: 12,
        who: "noor",
        path: "/launch/photos/01 jetty in the fog.jpg",
        scene: Scene {
            seed: 21,
            sky: 4,
            sun: (0.62, 0.34),
            fog: 0.9,
            boats: &[(0.66, 0.62, false)],
            jetty: true,
        },
    },
    Shot {
        days: -7,
        hour: 10,
        minute: 14,
        who: "noor",
        path: "/launch/photos/02 rowing, from the breakwater.jpg",
        scene: Scene {
            seed: 8,
            sky: 1,
            sun: (0.24, 0.30),
            fog: 0.25,
            boats: &[(0.55, 0.42, true)],
            jetty: false,
        },
    },
    Shot {
        days: -6,
        hour: 12,
        minute: 30,
        who: "noor",
        path: "/launch/photos/03 hull 6 and 7.jpg",
        scene: Scene {
            seed: 33,
            sky: 3,
            sun: (0.80, 0.26),
            fog: 0.08,
            boats: &[(0.64, 0.60, true), (0.27, 0.36, true)],
            jetty: false,
        },
    },
    Shot {
        days: -6,
        hour: 17,
        minute: 40,
        who: "noor",
        path: "/launch/photos/04 evening, first try.jpg",
        scene: Scene {
            seed: 14,
            sky: 0,
            sun: (0.36, 0.50),
            fog: 0.0,
            boats: &[(0.30, 0.50, false)],
            jetty: false,
        },
    },
    Shot {
        days: -6,
        hour: 17,
        minute: 41,
        who: "noor",
        path: "/launch/photos/05 too dark.jpg",
        scene: Scene {
            seed: 15,
            sky: 2,
            sun: (0.90, 0.585),
            fog: 0.0,
            boats: &[(0.48, 0.52, true)],
            jetty: false,
        },
    },
    Shot {
        days: -46,
        hour: 9,
        minute: 10,
        who: "lee",
        path: "/workshop/first boats/hull 1, first day.jpg",
        scene: Scene {
            seed: 52,
            sky: 5,
            sun: (0.52, 0.42),
            fog: 0.1,
            boats: &[(0.50, 0.74, false)],
            jetty: false,
        },
    },
    Shot {
        days: -46,
        hour: 9,
        minute: 11,
        who: "lee",
        path: "/workshop/first boats/hull 3 and somebody's thumb.jpg",
        scene: Scene {
            seed: 61,
            sky: 3,
            sun: (0.18, 0.36),
            fog: 0.3,
            boats: &[(0.72, 0.46, true)],
            jetty: true,
        },
    },
];

/// What Tidewater took along from the services it used before. The one from Slack
/// has private conversations in it, so Dana keeps it to herself.
fn from_before(s: &mut Script) {
    let home = "/avatars/dana/from before";
    s.folder(s.at(-56, 9, 0), "dana", home);
    let slack = format!("{home}/{}", exports::SLACK);
    s.file(s.at(-56, 9, 2), "dana", &slack, exports::slack());
    let trello = format!("/company/{}", exports::TRELLO);
    s.file(s.at(-56, 9, 10), "dana", &trello, exports::trello());
    let notion = format!("/company/{}", exports::NOTION);
    s.file(s.at(-56, 9, 20), "dana", &notion, exports::notion());
    // Her own mail is in it.
    for (name, part) in exports::GOOGLE.iter().zip(exports::google()) {
        s.file(s.at(-56, 9, 30), "dana", &format!("{home}/{name}"), part);
    }
}

pub fn write(s: &mut Script) {
    from_before(s);
    if s.size == Size::Tiny {
        let small = SHOTS[0].scene.paint(120).jpeg();
        s.file(s.at(-7, 10, 12), "noor", SHOTS[0].path, small);
        return;
    }
    for shot in SHOTS {
        let at = s.at(shot.days, shot.hour, shot.minute);
        s.file(at, shot.who, shot.path, shot.scene.paint(1000).jpeg());
    }
    let harbor = Scene {
        seed: 77,
        sky: 5,
        sun: (0.76, 0.48),
        jetty: true,
        ..PLAIN
    };
    s.file(
        s.at(-52, 16, 0),
        "dana",
        "/company/harbor.png",
        harbor.paint(560).png(),
    );
    // One page for each picture, small, as photographers send them.
    let small: Vec<_> = SHOTS[..4]
        .iter()
        .map(|shot| shot.scene.paint(420))
        .collect();
    let sheet = pdf::pictures("Contact sheet", "Noor", &small);
    s.file(
        s.at(-6, 18, 5),
        "noor",
        "/launch/photos/contact sheet.pdf",
        sheet,
    );

    s.file(
        s.at(-5, 9, 40),
        "lee",
        "/company/foghorn.wav",
        sound::foghorn(),
    );
    office(s);
    workshop(s);
}

/// A page with its dates filled in.
fn paper(s: &Script, author: &str, text: &str) -> Paper {
    Paper::read(author, &s.when.fill(text).replace("**", ""))
}

fn office(s: &mut Script) {
    let lease = content!("legal/lease.md");
    // The first one was not signed yet, and said a little less.
    let draft = lease.replace(
        "# Lease of the boathouse",
        "# Lease of the boathouse, draft",
    );
    let draft = draft.split("## 6. The jetty").next().unwrap_or_default();
    let draft = pdf::pdf(&paper(s, "Harbor Office", draft));
    let signed = pdf::pdf(&paper(s, "Harbor Office", lease));
    let at = "/legal/lease of the boathouse.pdf";
    s.file(s.at(-55, 10, 0), "dana", at, draft);
    s.replace(s.at(-54, 15, 20), "dana", at, signed);
    let insurance = pdf::pdf(&paper(s, "Harbor Mutual", content!("legal/insurance.md")));
    s.file(s.at(-41, 11, 0), "dana", "/legal/insurance.pdf", insurance);
    let agreement = paper(s, "Ines", content!("legal/agreement.md"));
    let agreement = docx(&agreement, s.when.work(-22));
    s.file(
        s.at(-22, 15, 30),
        "ines",
        "/legal/agreement with Aldersund.docx",
        agreement,
    );

    let at = "/money/budget {{year 14}}.xlsx";
    let (first, now) = (budget(s, 36, 9), budget(s, 40, 12));
    s.file(s.at(-36, 13, 0), "ines", at, first);
    s.replace(s.at(-6, 14, 40), "ines", at, now);
    for (days, number, to, rows) in [
        (
            -48,
            131,
            "Kell and Daughters",
            "| Oarlocks, bronze, pair | 12 | 61.00 | 732.00 |\n| Screws, bronze, 4 x 25 | 1,400 | 0.09 | 126.00 |\n| Together | | | 858.00 |",
        ),
        (
            -30,
            134,
            "Brightwater Resins",
            "| Epoxy, 5 l | 14 | 74.00 | 1,036.00 |\n| Oil, 1 l | 12 | 18.50 | 222.00 |\n| Together | | | 1,258.00 |",
        ),
        (
            -9,
            141,
            "Aldersund Timber",
            "| Okoume plywood 4 mm | 48 | 38.00 | 1,824.00 |\n| Spruce 28 x 60, 4 m | 60 | 11.40 | 684.00 |\n| Together | | | 2,508.00 |",
        ),
    ] {
        let text = format!(
            "# Invoice {number}\n\nFrom {to}, to Tidewater, the boathouse at the old slip. \
             {{{{date {days}}}}} {{{{year {days}}}}}.\n\n\
             | What | How many | Each | Together |\n|--|--|--|--|\n{rows}\n\n\
             Please pay within 30 days and write the number {number} on it."
        );
        let invoice = pdf::pdf(&paper(s, to, &text));
        let path = format!("/money/invoices/{number} {to}.pdf");
        s.file(s.at(days, 14, 20), "ines", &path, invoice);
    }
}

/// What Ines thinks the first months will bring.
fn budget(s: &Script, kits: u32, boats: u32) -> Vec<u8> {
    let months = ["January", "February", "March", "April", "May"];
    let head = |first: &str| {
        let mut row = vec![Cell::from(first)];
        row.extend(months.map(Cell::from));
        row.push("Together".into());
        row
    };
    let share = [0.45, 0.2, 0.15, 0.1, 0.1];
    let line = |name: &str, at: usize, all: f64, share: [f64; 5]| {
        let parts = share.map(|part| (all * part).round());
        let mut row = vec![Cell::from(name)];
        row.extend(parts.map(Cell::Number));
        let sum = format!("SUM(B{at}:F{at})");
        row.push(Cell::Formula(sum, parts.iter().sum()));
        (row, parts)
    };
    let even = [0.2; 5];
    let (kits, boats) = (f64::from(kits), f64::from(boats));
    let (boat, a) = line(
        "Finished boats",
        2,
        boats * 4900.0,
        [0.0, 0.25, 0.25, 0.25, 0.25],
    );
    let (kit, b) = line("Kits", 3, kits * 1650.0, share);
    let (wood, c) = line(
        "Wood, epoxy, metal",
        5,
        -(boats * 957.0 + kits * 729.0),
        share,
    );
    let (rent, d) = line("Rent and insurance", 6, -8_450.0, even);
    let (pay, e) = line("Wages", 7, -52_000.0, even);
    let mut left = vec![Cell::from("What is left")];
    let mut together = 0.0;
    for month in 0..5 {
        let sum: f64 = [a, b, c, d, e].iter().map(|row| row[month]).sum();
        together += sum;
        let column = char::from(b'B' + month as u8);
        left.push(Cell::Formula(format!("SUM({column}2:{column}7)"), sum));
    }
    left.push(Cell::Formula("SUM(B8:F8)".into(), together));
    let rows = vec![head("In"), boat, kit, head("Out"), wood, rent, pay, left];
    let notes = [
        "The finished boats are paid when they are picked up, so January has none.",
        "Wages are for six people, two of them half days.",
        "If we sell fewer than 30 kits, we have to talk in March.",
    ];
    let notes = notes.map(|note| vec![Cell::from(note)]).into();
    xlsx(
        &[("January to May", rows), ("Notes", notes)],
        s.when.work(-6),
    )
}

fn workshop(s: &mut Script) {
    let manual = content!("workshop/building manual.md");
    let manual = pdf::pdf(&paper(s, "Tidewater", manual));
    s.file(
        s.at(-4, 16, 0),
        "mika",
        "/workshop/building manual, to print.pdf",
        manual.clone(),
    );
    let read_me = "Plover, drawing 7\r\n\r\nPrint lines.svg at 1:10 and check the line of 100 mm. \
                   The numbers in offsets.json win if the two disagree.\r\n";
    let files: [(&str, &[u8]); 5] = [
        ("READ ME.txt", read_me.as_bytes()),
        (
            "drawings/lines.svg",
            content!("workshop/lines.svg").as_bytes(),
        ),
        (
            "drawings/offsets.json",
            content!("workshop/offsets.json").as_bytes(),
        ),
        (
            "parts/cutting list.csv",
            content!("workshop/cutting list.csv").as_bytes(),
        ),
        ("building manual.pdf", &manual),
    ];
    let archive = zip::zip(&files, s.when.work(-4));
    s.file(
        s.at(-4, 16, 20),
        "mika",
        "/workshop/kit, drawing 7.zip",
        archive,
    );
}
