//! Changes one value at a time in files from this computer, and writes down each
//! file before and after it, for another program to compare.
//! `find … | cargo run -p nbk-settings --release --example sweep -- <folder> <changes in each>`

use nbk_settings::{File, Format, New, What, apply};
use std::io::{BufRead, Write};

const TEXTS: [&str; 14] = [
    "plain",
    "two words",
    "no",
    "1.20",
    "2026-12-24",
    "22:22",
    "a: b #c",
    "it's",
    "say \"x\"",
    "",
    "- x",
    "é 😀",
    "null",
    "one\ntwo",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let to = std::path::PathBuf::from(args.next().expect("a folder"));
    let each: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(4);
    let (mut files, mut broken, mut done, mut refused, mut number) = (0, 0, 0, 0, 0_u64);
    let mut list = std::fs::File::create(to.join("list")).expect("a folder");
    for name in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some(format) = Format::of(&name) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&name) else {
            continue;
        };
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        if text.len() > 300_000 || text.contains('\r') {
            continue;
        }
        files += 1;
        let file = match File::read(&text, format) {
            Ok(file) => file,
            Err(e) => {
                broken += 1;
                println!("BROKEN {name}: {e}");
                let _ = writeln!(list, "broken\t{name}");
                continue;
            }
        };
        let ones: Vec<usize> = (0..file.values().len())
            .filter(|at| file.values()[*at].what.is_one() && file.values()[*at].locked.is_none())
            .collect();
        for _ in 0..each.min(ones.len()) {
            number = number
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let value = ones[(number >> 33) as usize % ones.len()];
            let text_new = TEXTS[(number >> 40) as usize % TEXTS.len()];
            let (new, says) = match file.values()[value].what {
                What::Number if !format.is_loose() => (New::Written("4321".into()), "4321"),
                _ => (New::Text(text_new.into()), text_new),
            };
            match file.set(value, &new) {
                Err(_) => refused += 1,
                Ok(puts) => {
                    let after = apply(&text, &puts);
                    std::fs::write(to.join(format!("{done}.before")), &text).expect("room");
                    std::fs::write(to.join(format!("{done}.after")), after).expect("room");
                    let _ = writeln!(
                        list,
                        "{done}\t{name}\t{}\t{}",
                        file.path(value),
                        says.replace('\\', "\\\\").replace('\n', "\\n")
                    );
                    done += 1;
                }
            }
        }
    }
    println!("{files} files, {broken} broken, {done} changes, {refused} refused");
}
