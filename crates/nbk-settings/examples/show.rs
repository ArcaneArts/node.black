//! Shows what is found in a file: `cargo run -p nbk-settings --example show -- a.yaml`

use nbk_settings::{File, Format};

fn main() {
    for name in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&name)
            .expect("a text")
            .replace("\r\n", "\n");
        let format = Format::of(&name).expect("a format this knows");
        match File::read(&text, format) {
            Err(e) => println!("{name}: {e}"),
            Ok(file) => {
                for (at, one) in file.values().iter().enumerate() {
                    let place = &text[one.place.clone()];
                    let place = if one.what.is_one() { place } else { "" };
                    let line = file.line(at);
                    println!(
                        "{line:4} {:40} {:?} {:?} [{place}] {:?}{}",
                        file.path(at),
                        one.what,
                        one.text,
                        one.locked,
                        if one.shared { " shared" } else { "" }
                    );
                }
            }
        }
    }
}
