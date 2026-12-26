//! Reading a project that GitHub packed: tar inside of gzip. Whoever wrote it is a
//! stranger, so this only ever looks for a few files, and unpacks nothing.

use std::io::{self, Read};

/// The most that is read, unpacked.
const MOST: u64 = 1 << 30;
/// How large a file can be that is looked at.
const LARGEST: u64 = 1 << 20;

fn number(field: &[u8]) -> u64 {
    // Large ones are written in another way, which none of ours need.
    let text = field.iter().take_while(|b| **b != 0 && **b != b' ');
    text.fold(0, |sum, b| {
        sum.wrapping_mul(8) + u64::from(b.wrapping_sub(b'0') & 7)
    })
}

fn text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// The path in a longer header: `30 path=some/where\n`.
fn long_path(header: &[u8]) -> Option<String> {
    let mut rest = header;
    while !rest.is_empty() {
        let space = rest.iter().position(|b| *b == b' ')?;
        let long: usize = std::str::from_utf8(&rest[..space]).ok()?.parse().ok()?;
        let line = rest.get(space + 1..long)?;
        if let Some(path) = line.strip_prefix(b"path=") {
            return Some(String::from_utf8_lossy(path).trim_end().to_owned());
        }
        rest = rest.get(long..)?;
    }
    None
}

/// Gives every ordinary file whose path `wants`, without the folder that everything is
/// in. A file that is too large is left out.
pub fn files(
    packed: impl Read,
    wants: impl Fn(&str) -> bool,
) -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut from = flate2::read::MultiGzDecoder::new(packed).take(MOST);
    let (mut out, mut named) = (Vec::new(), None::<String>);
    let mut header = [0_u8; 512];
    loop {
        match from.read_exact(&mut header) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(out),
            read => read?,
        }
        if header.iter().all(|b| *b == 0) {
            return Ok(out);
        }
        let long = number(&header[124..136]);
        let room = long.div_ceil(512).saturating_mul(512);
        let mut skip = room;
        match header[156] {
            // The name of the next one, in one of two ways.
            sort @ (b'x' | b'L') if long <= LARGEST => {
                let mut bytes = vec![0; long as usize];
                from.read_exact(&mut bytes)?;
                skip -= long;
                named = if sort == b'x' {
                    long_path(&bytes)
                } else {
                    Some(text(&bytes))
                };
            }
            b'g' => {}
            sort => {
                let short = text(&header[..100]);
                let above = text(&header[345..500]);
                let is_new = &header[257..262] == b"ustar" && !above.is_empty();
                let short = if is_new {
                    format!("{above}/{short}")
                } else {
                    short
                };
                let path = named.take().unwrap_or(short);
                let path = path.split_once('/').map_or("", |(_, path)| path).to_owned();
                if matches!(sort, b'0' | 0) && long <= LARGEST && wants(&path) {
                    let mut bytes = vec![0; long as usize];
                    from.read_exact(&mut bytes)?;
                    skip -= long;
                    out.push((path, bytes));
                }
            }
        }
        let skipped = io::copy(&mut from.by_ref().take(skip), &mut io::sink())?;
        if skipped < skip {
            return Ok(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::files;
    use std::process::Command;

    #[test]
    fn files_are_found_whatever_their_names() {
        let folder = tempfile::tempdir().unwrap();
        let deep = format!("project-1/{}/{}", "a".repeat(80), "b".repeat(80));
        std::fs::create_dir_all(folder.path().join(&deep)).unwrap();
        for (path, text) in [
            ("project-1/action.yml", "one"),
            (&*format!("{deep}/action.yml"), "two"),
            ("project-1/other", "no"),
        ] {
            std::fs::write(folder.path().join(path), text).unwrap();
        }
        for format in ["ustar", "pax", "gnutar"] {
            let pack = folder.path().join("pack.tgz");
            let mut tar = Command::new("tar");
            tar.arg("-czf").arg(&pack).arg(format!("--format={format}"));
            tar.arg("-C").arg(folder.path()).arg("project-1");
            // Or a Mac packs its own notes on every file as files of their own.
            tar.env("COPYFILE_DISABLE", "1");
            if !tar.output().unwrap().status.success() {
                // Not every tar writes every sort.
                continue;
            }
            let read = std::fs::read(&pack).unwrap();
            let mut found = files(&*read, |path| path.ends_with("action.yml")).unwrap();
            found.sort_by_key(|(path, _)| path.len());
            let found: Vec<_> = found
                .iter()
                .map(|(path, text)| (path.len(), &text[..]))
                .collect();
            assert_eq!(found, [(10, &b"one"[..]), (172, b"two")], "{format}");
            // Cut anywhere, it is no crash.
            for end in (0..read.len()).step_by(37) {
                let _ = files(&read[..end], |_| true);
            }
        }
        assert!(files(&b"not packed"[..], |_| true).is_err());
    }
}
