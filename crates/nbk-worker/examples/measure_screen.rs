//! How much a screen takes on the line, and how long it takes to find that out. Give
//! it folders with pictures, which are taken as one after the other:
//!
//! ```sh
//! cargo run -p nbk-worker --example measure_screen \
//!   --config 'profile.dev.package.nbk-worker.opt-level=3' -- type scroll drag film
//! ```

use nbk_link::screen::How;
use nbk_worker::desktop::{Eye, Picture};
use std::time::{Duration, Instant};

fn main() {
    for folder in std::env::args().skip(1) {
        let all = std::fs::read_dir(&folder).expect("a folder with pictures");
        let mut all: Vec<_> = all.flatten().map(|one| one.path()).collect();
        all.sort();
        let (mut eye, mut now) = (Eye::default(), Instant::now());
        let (mut bytes, mut took, mut worst, mut parts, mut moved) = (0, 0, 0, 0, 0);
        for (i, path) in all.iter().enumerate() {
            let image = image::open(path).expect("a picture").to_rgb8();
            let dots = image.pixels().map(|dot| {
                let [r, g, b] = dot.0;
                u32::from_be_bytes([0, r, g, b])
            });
            let picture = Picture {
                width: image.width() as usize,
                height: image.height() as usize,
                dots: dots.collect(),
            };
            now += Duration::from_millis(33);
            let since = Instant::now();
            let told = eye.look(picture, 60, now);
            let one = since.elapsed().as_micros();
            // The first one is all of it, and not what this is about.
            if i > 0 {
                let long = told.bytes.len() + told.parts.len() * 60;
                (bytes, took) = (bytes + long, took + one);
                (worst, parts) = (worst.max(long), parts + told.parts.len());
                let from = |how: &How| matches!(how, How::From { .. });
                moved += told.parts.iter().filter(|part| from(&part.how)).count();
            }
        }
        let count = all.len() - 1;
        println!(
            "{folder}: {} KB for each picture, {} KB at most, {} ms, {} parts, {} of them moved",
            bytes / count / 1024,
            worst / 1024,
            took as usize / count / 1000,
            parts / count,
            moved / count,
        );
    }
}
