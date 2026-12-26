//! How long a file takes: `cargo run --release -p nbk-settings --example speed -- pnpm-lock.yaml`

use nbk_settings::{File, Format, New};
use std::time::Instant;

fn main() {
    for name in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&name).expect("a text");
        let format = Format::of(&name).expect("a format this knows");
        let start = Instant::now();
        let file = File::read(&text, format).expect("a whole file");
        let read = start.elapsed();
        let one = (0..file.values().len())
            .rfind(|at| file.values()[*at].what.is_one() && file.values()[*at].locked.is_none())
            .expect("a value");
        let start = Instant::now();
        let new = New::Text("something else".into());
        let done = file.set(one, &new).is_ok();
        println!(
            "{name}: {} KB, {} values, read in {read:?}, changed in {:?} ({done})",
            text.len() / 1024,
            file.values().len(),
            start.elapsed()
        );
    }
}
