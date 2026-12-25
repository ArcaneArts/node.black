//! Real files of many formats, made here so that nothing has to be shipped.
//! They are small, and every program that knows the format opens them.

pub mod art;
pub mod film;
pub mod font;
pub mod office;
pub mod paper;
pub mod pdf;
pub mod sound;
pub mod zip;

#[cfg(test)]
mod tests {
    use super::art::{Scene, zlib};
    use super::office::{Cell, docx, xlsx};
    use super::paper::Paper;
    use super::{pdf, sound, zip};
    use jiff::civil::date;
    use nbk_formats::{Source, archive, markdown};
    use std::io::Cursor;

    const TEXT: &str = "# Lease & more\n\nTwo <words>.\n\n## What it costs\n\n\
                        | What | A month |\n|--|--|\n| Jetty | 180.00 |\n\n___ Dana";

    /// What our own readers find in a file, which know nothing of this code.
    fn read(name: &str, bytes: Vec<u8>) -> String {
        markdown::read(Source::from(bytes), name).unwrap()
    }

    #[test]
    fn office_files_can_be_read() {
        let day = date(2026, 12, 24);
        let word = read("lease.docx", docx(&Paper::read("Dana", TEXT), day));
        for part in ["Lease & more", "Two", "What it costs", "Jetty", "180.00"] {
            assert!(word.contains(part), "no {part} in {word}");
        }
        let rows = vec![
            vec!["Kits".into(), 38.0.into()],
            vec!["Both".into(), Cell::Formula("B1*2".into(), 76.0)],
        ];
        let excel = read("budget.xlsx", xlsx(&[("January", rows)], day));
        for part in ["January", "Kits", "38", "76"] {
            assert!(excel.contains(part), "no {part} in {excel}");
        }
    }

    #[test]
    fn an_archive_gives_back_what_was_packed() {
        let files: [(&str, &[u8]); 2] = [("READ ME.txt", b"Hello"), ("plans/a.csv", b"1,2\n3,4\n")];
        let packed = zip::zip(&files, date(2026, 12, 24));
        for (n, (_, bytes)) in files.iter().enumerate() {
            let one = archive::one(Cursor::new(packed.clone()), n, 1000).unwrap();
            assert_eq!(one, *bytes);
        }
    }

    #[test]
    fn a_pdf_knows_where_everything_is() {
        let long = format!("{TEXT}\n\n{}", "Rope and more rope. ".repeat(900));
        let made = pdf::pdf(&Paper::read("Dana", &long));
        let text = String::from_utf8_lossy(&made);
        let start = text.rsplit("startxref\n").next().unwrap();
        let start: usize = start.lines().next().unwrap().parse().unwrap();
        assert!(made[start..].starts_with(b"xref\n0 "));
        let table = String::from_utf8_lossy(&made[start..]).into_owned();
        let places = table.lines().filter(|line| line.ends_with(" 00000 n "));
        let mut count = 0;
        for (n, line) in places.enumerate() {
            let at: usize = line[..10].parse().unwrap();
            let expected = format!("{} 0 obj\n", n + 1);
            assert!(
                made[at..].starts_with(expected.as_bytes()),
                "object {}",
                n + 1
            );
            count += 1;
        }
        // Five that are always there, and two for each of several pages.
        assert!(count > 5 + 2 * 2 && count % 2 == 1, "{count} objects");
    }

    #[test]
    fn pictures_and_sounds_say_what_they_are() {
        let scene = Scene {
            seed: 3,
            sky: 1,
            sun: (0.5, 0.4),
            fog: 0.2,
            boats: &[(0.5, 0.6, true)],
            jetty: true,
        };
        let picture = scene.paint(40);
        assert_eq!(picture.size(), (60, 40));
        assert!(picture.png().starts_with(b"\x89PNG\r\n\x1a\n"));
        let photo = picture.jpeg();
        assert!(photo.starts_with(&[0xff, 0xd8, 0xff]) && photo.ends_with(&[0xff, 0xd9]));
        assert_eq!(
            scene.paint(40).jpeg(),
            photo,
            "it is another picture each time"
        );
        let horn = sound::foghorn();
        let size = u32::from_le_bytes([horn[4], horn[5], horn[6], horn[7]]);
        assert_eq!(size as usize, horn.len() - 8);
        assert!(zlib(b"boat").len() > 4);
    }
}
