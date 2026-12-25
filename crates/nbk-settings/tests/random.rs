//! Changes values in files from well-known programs and in made-up ones, and
//! compares everything else. `SEED=7 cargo test -p nbk-settings --test random`
//! tries others.

use nbk_settings::{File, Format, New, Put, What, apply};
use std::fmt::Write as _;

/// The same numbers every time, so a failure can be looked at again.
struct Dice(u64);

impl Dice {
    fn new(number: u64) -> Self {
        let seed: u64 = std::env::var("SEED")
            .ok()
            .and_then(|seed| seed.parse().ok())
            .unwrap_or(1);
        Self((seed * 1_000_003 + number).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % below
    }
    fn one<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.next(all.len())]
    }
    fn chance(&mut self, of: usize) -> bool {
        self.next(of) == 0
    }
}

/// Texts that somebody could type, and that mean something in one of the formats.
const NASTY: [&str; 34] = [
    "x",
    "two words",
    "no",
    "on",
    "1.20",
    "0x1F",
    "null",
    "~",
    "2026-12-24",
    "22:22",
    "a: b",
    "a #b",
    "- x",
    "it's",
    "say \"x\"",
    "C:\\new\\x",
    "",
    " x ",
    "é ñ 😀",
    "a,b",
    "[x]",
    "{x}",
    "&x",
    "*x",
    "!x",
    "%x",
    "@x",
    "<x>&amp;",
    "a=b;c",
    "${HOME}/x",
    "one\ntwo",
    "one\n\n  two\n",
    "\ttab",
    "\u{1}\u{85}\u{2028}",
];
const NUMBERS: [&str; 6] = ["0", "-7", "3.50", "1e6", "65535", "120"];

/// What the parts of a file say, with where they are.
fn said(file: &File) -> Vec<(String, What, String)> {
    let all = file.values().iter().enumerate();
    all.map(|(at, one)| (file.path(at), one.what, one.text.clone()))
        .collect()
}

/// Every letter that was not asked about is still there, in the same order.
fn only_there(before: &str, after: &str, puts: &[Put]) {
    let gone: usize = puts.iter().map(|put| put.place.len()).sum();
    let come: usize = puts.iter().map(|put| put.text.len()).sum();
    assert_eq!(before.len() - gone, after.len() - come);
    let (mut a, mut b) = (0, 0);
    for put in puts {
        let same = put.place.start - a;
        assert_eq!(before[a..put.place.start], after[b..b + same]);
        (a, b) = (put.place.end, b + same + put.text.len());
    }
    assert_eq!(before[a..], after[b..]);
}

#[derive(Default)]
struct Count {
    done: usize,
    refused: usize,
}

fn try_one(name: &str, format: Format, before: &str, dice: &mut Dice, count: &mut Count) {
    let file = File::read(before, format).unwrap_or_else(|e| panic!("{name}: {e}\n{before}"));
    let value = dice.next(file.values().len());
    let one = &file.values()[value];
    let new = match (one.what, dice.next(8)) {
        (What::Number, 0..6) => New::Written(dice.one(&NUMBERS).into()),
        (What::Bool, 0..6) => New::Bool(dice.chance(2)),
        (What::Nothing, 0..4) => New::Typed(dice.one(&NASTY).into()),
        _ => New::Text(dice.one(&NASTY).into()),
    };
    let was = said(&file);
    let path = file.path(value);
    if one.what == What::List && file.is_simple(value) {
        let puts = if dice.chance(2) {
            file.add(value, &new)
        } else {
            let items: Vec<usize> = file.inside(value).collect();
            if items.is_empty() {
                return;
            }
            file.take(items[dice.next(items.len())])
        };
        match puts {
            Err(_) => count.refused += 1,
            Ok(puts) => {
                let after = apply(before, &puts);
                only_there(before, &after, &puts);
                let now = File::read(&after, format)
                    .unwrap_or_else(|e| panic!("{name} {path}: {e}\n{after}"));
                // Outside of the list everything is what it was.
                let outside = |all: Vec<(String, What, String)>| {
                    let inside = format!("{path}/");
                    all.into_iter()
                        .filter(|(at, ..)| *at != path && !at.starts_with(&inside))
                        .collect::<Vec<_>>()
                };
                assert_eq!(outside(was), outside(said(&now)), "{name} {path}");
                count.done += 1;
            }
        }
        return;
    }
    match file.set(value, &new) {
        Err(_) => count.refused += usize::from(one.what.is_one() && one.locked.is_none()),
        Ok(puts) => {
            assert!(one.what.is_one() && one.locked.is_none(), "{name} {path}");
            for put in &puts {
                assert!(
                    put.place.start >= one.place.start && put.place.end <= one.place.end,
                    "{name} {path}: {put:?}"
                );
            }
            let after = apply(before, &puts);
            only_there(before, &after, &puts);
            let now = said(
                &File::read(&after, format)
                    .unwrap_or_else(|e| panic!("{name} {path}: {e}\n{after}")),
            );
            assert_eq!(was.len(), now.len(), "{name} {path}");
            for (at, (was, now)) in was.iter().zip(&now).enumerate() {
                assert!(
                    at == value || was == now,
                    "{name}: {path} to {new:?} also changed {was:?} to {now:?}"
                );
            }
            if let New::Text(text) = &new {
                assert_eq!(&now[value].2, text, "{name} {path}");
                assert!(
                    format.is_loose() || now[value].1 == What::Text,
                    "{name} {path}: {:?}",
                    now[value]
                );
            }
            others_agree(name, format, before, &after, &path);
            count.done += 1;
        }
    }
}

/// A reader that is not ours finds the same change.
fn others_agree(name: &str, format: Format, before: &str, after: &str, path: &str) {
    if format != Format::Json {
        return;
    }
    let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
    let Some(mut before) = read(before) else {
        return;
    };
    let after = read(after).unwrap_or_else(|| panic!("{name} {path}\n{after}"));
    if let (Some(old), Some(new)) = (before.pointer_mut(path), after.pointer(path)) {
        *old = new.clone();
        assert_eq!(before, after, "{name} {path}");
    }
}

#[test]
fn files_of_well_known_programs() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let known = here.join("tests/known");
    let mut all: Vec<_> = std::fs::read_dir(known)
        .unwrap()
        .map(|one| one.unwrap().path())
        .collect();
    let ours = [
        "Cargo.toml",
        "package.json",
        "tsconfig.base.json",
        "pnpm-workspace.yaml",
        ".github/workflows/apps.yml",
        ".github/workflows/check.yml",
        "apps/main/tauri.conf.json",
    ];
    all.extend(ours.iter().map(|name| here.join("../..").join(name)));
    all.sort();
    let mut tried = 0;
    for (number, path) in all.iter().enumerate() {
        let name = path.file_name().unwrap().to_string_lossy();
        let Some(format) = Format::of(&name) else {
            continue;
        };
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let mut dice = Dice::new(number as u64);
        let mut count = Count::default();
        for _ in 0..60 {
            try_one(&name, format, &text, &mut dice, &mut count);
        }
        // Nothing in these is so odd that it has to be refused often.
        assert!(
            count.refused * 3 <= count.done,
            "{name}: {} refused, {} done",
            count.refused,
            count.done
        );
        tried += 1;
    }
    assert!(tried >= 19, "{tried}");
}

fn space(dice: &mut Dice) -> &'static str {
    dice.one(&[
        "",
        " ",
        "",
        "  ",
        "\n",
        "\n  ",
        " /* note, \"x\": 1 */ ",
        " // note ]}\n",
        "\t",
    ])
}

fn json(dice: &mut Dice, deep: usize, out: &mut String) {
    match dice.next(if deep > 4 { 5 } else { 9 }) {
        0 => out.push_str(dice.one(&["true", "false", "null"])),
        1 | 2 => out.push_str(dice.one(&NUMBERS)),
        3 | 4 => out.push_str(dice.one(&[
            r#""""#,
            r#""x""#,
            r#""a\"b\\""#,
            r#""// no""#,
            r#""\u00e9\ud83d\ude00""#,
            r#"",]}""#,
            "\"#ff0000\"",
        ])),
        sign => {
            let group = sign > 6;
            out.push(if group { '{' } else { '[' });
            let many = dice.next(5);
            let simple = !group && dice.chance(2);
            for at in 0..many {
                out.push_str(space(dice));
                if group {
                    let _ = write!(
                        out,
                        "\"{}{at}\"{}:{}",
                        dice.one(&["k", "a/b", "~", "x y"]),
                        space(dice),
                        space(dice)
                    );
                }
                json(dice, if simple { 9 } else { deep + 1 }, out);
                out.push_str(space(dice));
                if at + 1 < many || dice.chance(4) {
                    out.push(',');
                }
            }
            out.push_str(space(dice));
            out.push(if group { '}' } else { ']' });
        }
    }
}

const BARE: [&str; 16] = [
    "x",
    "two words",
    "80",
    "1.0",
    "0x1F",
    "1_000",
    "yes",
    "NO",
    "~",
    "2026-12-24",
    "8080:80",
    "http://a.b/#c",
    "it's",
    "'single ''q'''",
    "\"a\\tb # c\"",
    "é: x",
];

fn yaml(dice: &mut Dice, deep: usize, out: &mut String) {
    let space = "  ".repeat(deep);
    let note = |dice: &mut Dice| dice.one(&["", "", "", " # note: x", "   # [x"]);
    let group = !dice.chance(3);
    for at in 0..=dice.next(4) {
        match dice.next(8) {
            0 => out.push('\n'),
            1 => out.push_str("# a: comment\n"),
            _ => {}
        }
        out.push_str(&space);
        if group {
            let _ = write!(
                out,
                "{}{at}:",
                dice.one(&["k", "on", "a b", "'q'x", "é", "80"])
                    .replace("'q'x", "q-")
            );
        } else {
            out.push('-');
        }
        match dice.next(if deep > 3 { 6 } else { 9 }) {
            0..4 => {
                let bare = dice.one(&BARE[..15]);
                let _ = writeln!(out, " {bare}{}", note(dice));
            }
            4 => {
                let _ = writeln!(
                    out,
                    " {}{}",
                    dice.one(&[
                        "[]",
                        "{}",
                        "[a, 'b', 80]",
                        "{a: 1, b: [x, y]}",
                        "[a,\n                 b]",
                        "",
                        "&x{} y"
                    ])
                    .replace("{}", &format!("{}{}", out.len(), at))
                    .replace("{}", ""),
                    note(dice)
                );
            }
            5 => {
                let _ = writeln!(
                    out,
                    " {}",
                    dice.one(&["|", ">", "|-", ">-", "|+", "| # note"])
                );
                for _ in 0..=dice.next(3) {
                    let _ = writeln!(
                        out,
                        "{space}    {}",
                        dice.one(&["one", "two words", "# no comment", "- x"])
                    );
                    if dice.chance(3) {
                        out.push('\n');
                    }
                }
            }
            _ => {
                let _ = writeln!(out, "{}", note(dice));
                yaml(dice, deep + 1, out);
            }
        }
    }
}

fn toml(dice: &mut Dice, out: &mut String) {
    let words = [
        "\"x\"",
        "'C:\\x'",
        "80",
        "1_000",
        "0x1F",
        "1.50",
        "true",
        "1979-05-27",
        "07:32:00",
        "\"\"\"a\n\"b\" \\\n   c\"\"\"",
        "'''\nx'''",
        "[1, 2]",
        "[\n  \"a\", # one\n  'b',\n]",
        "[]",
        "{ a = 1, b.c = 'x' }",
        "inf",
    ];
    for table in 0..dice.next(5) {
        if table > 0 {
            let _ = writeln!(
                out,
                "{}[{}t{table}]{}",
                dice.one(&["", "\n", "# x = 1\n"]),
                dice.one(&["", "a.", "\"q.r\"."]),
                dice.one(&["", " # note"])
            );
        }
        for at in 0..dice.next(5) {
            let _ = writeln!(
                out,
                "{}{}{at}{}={}{}{}",
                dice.one(&["", "  "]),
                dice.one(&["k", "a-", "d.e"]),
                dice.one(&["", " "]),
                dice.one(&["", " "]),
                dice.one(&words),
                dice.one(&["", " # note", "  "])
            );
        }
    }
    for at in 0..dice.next(3) {
        let _ = writeln!(
            out,
            "[[many]]\nn = {at}\n[many.sub]\nx = {}",
            dice.one(&words)
        );
    }
}

fn lines(dice: &mut Dice, ini: bool, out: &mut String) {
    for at in 0..dice.next(12) {
        match dice.next(6) {
            0 => out.push('\n'),
            1 => out.push_str(dice.one(&["# note = x\n", if ini { "; x\n" } else { "! x\n" }])),
            2 if ini => {
                let _ = writeln!(out, "[part {}]", dice.next(4));
            }
            _ => {
                let value = if ini {
                    dice.one(&[
                        "x",
                        "1",
                        "Off",
                        "\"a b\"",
                        "'c' ; note",
                        "a b  # note",
                        "",
                        "#fff",
                        "C:\\x",
                    ])
                } else {
                    dice.one(&[
                        "x",
                        "1",
                        "true",
                        "a\\u00A7b",
                        "a, \\\n   b",
                        "\\ x",
                        "c\\:d",
                        "C:\\\\x",
                        "",
                    ])
                };
                let _ = writeln!(out, "k{at}.x{}{value}", dice.one(&["=", " = ", ":", ": "]));
            }
        }
    }
}

fn xml(dice: &mut Dice, deep: usize, out: &mut String) {
    let name = dice.one(&["a", "b", "x-y", "item"]);
    let _ = write!(
        out,
        "<{name}{}",
        dice.one(&[
            "",
            "",
            " k='v'",
            " k=\"1 &amp; 2\" l = 'true'",
            "\n   m=\">\""
        ])
    );
    match dice.next(if deep > 4 { 5 } else { 9 }) {
        0 => out.push_str("/>"),
        1..5 => {
            let _ = write!(
                out,
                ">{}</{name}>",
                dice.one(&[
                    "x",
                    "80",
                    " true ",
                    "\n  a &lt; b\n",
                    "",
                    "<![CDATA[a<b]]>",
                    "a<!-- c -->b",
                    "x&#33;"
                ])
            );
        }
        _ => {
            out.push('>');
            for _ in 0..dice.next(4) {
                out.push_str(dice.one(&["\n  ", "", "<!-- <a> -->", "\n"]));
                xml(dice, deep + 1, out);
            }
            let _ = write!(out, "{}</{name} >", dice.one(&["", "\n", " "]));
        }
    }
}

#[test]
fn made_up_files() {
    for format in [
        Format::Json,
        Format::Json5,
        Format::Yaml,
        Format::Toml,
        Format::Properties,
        Format::Ini,
        Format::Xml,
    ] {
        let (mut count, mut odd) = (Count::default(), 0);
        for number in 0..1500 {
            let mut dice = Dice::new(number);
            let mut text = String::new();
            match format {
                Format::Json | Format::Json5 => json(&mut dice, 0, &mut text),
                Format::Yaml => yaml(&mut dice, 0, &mut text),
                Format::Toml => toml(&mut dice, &mut text),
                Format::Properties => lines(&mut dice, false, &mut text),
                Format::Ini => lines(&mut dice, true, &mut text),
                Format::Xml => xml(&mut dice, 0, &mut text),
            }
            if dice.chance(3) {
                text.truncate(text.trim_end().len());
            }
            if File::read(&text, format).is_err() {
                odd += 1;
                continue;
            }
            for _ in 0..4 {
                try_one(
                    &format!("{format:?} {number}"),
                    format,
                    &text,
                    &mut dice,
                    &mut count,
                );
            }
        }
        println!(
            "{format:?}: {} done, {} refused, {odd} were no files",
            count.done, count.refused
        );
        assert!(
            count.done > 1000 && odd < 300,
            "{format:?}: {} done, {odd} odd",
            count.done
        );
        assert!(
            count.refused * 3 <= count.done,
            "{format:?}: {} refused, {} done",
            count.refused,
            count.done
        );
    }
}
