//! Reading and writing CSV, and blocks of cells from a spreadsheet, which are
//! the same with tabs.

/// The most cells in one row. Nobody has more columns, and a damaged file might.
const WIDEST: usize = 1000;

/// Turns bytes into text. Files from old spreadsheets are often not UTF-8.
pub(crate) fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|b| western(*b)).collect(),
        },
    }
}

fn wide(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units = bytes.chunks_exact(2).map(|two| read([two[0], two[1]]));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or('\u{fffd}'))
        .collect()
}

/// Windows-1252, which is what "ANSI" means in a spreadsheet.
fn western(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž',
        '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{fffd}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// What stands between two cells: whatever splits the first lines into the same
/// number of cells most often.
pub(crate) fn delimiter(text: &str) -> char {
    let start: String = text.chars().take(20_000).collect();
    let mut best = (',', 0);
    for mark in ['\t', ',', ';', '|'] {
        let rows = read(&start, mark);
        let first = rows.first().map_or(0, Vec::len);
        let same = rows.iter().take(50).filter(|r| r.len() == first).count();
        let score = if first < 2 { 0 } else { same * 100 + first };
        if score > best.1 {
            best = (mark, score);
        }
    }
    best.0
}

/// Takes a text apart into rows of cells. Anything can be read: a quote that is
/// never closed goes on to the end.
pub(crate) fn read(text: &str, mark: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell) = (Vec::new(), String::new());
    let (mut quoted, mut anything) = (false, false);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted => {
                if letters.peek() == Some(&'"') {
                    letters.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            }
            c if quoted => cell.push(c),
            '"' if cell.is_empty() => (quoted, anything) = (true, true),
            c if c == mark => {
                if row.len() < WIDEST {
                    row.push(std::mem::take(&mut cell));
                }
                cell.clear();
                anything = true;
            }
            '\r' | '\n' => {
                if c == '\r' && letters.peek() == Some(&'\n') {
                    letters.next();
                }
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                anything = false;
            }
            c => {
                cell.push(c);
                anything = true;
            }
        }
    }
    if anything || !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Writes one row.
pub(crate) fn write(out: &mut String, cells: &[String]) {
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let around = cell.starts_with(' ') || cell.ends_with(' ');
        if around || cell.contains([',', '"', '\n', '\r', ';', '\t']) {
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(cell);
        }
    }
    out.push_str("\r\n");
}

/// A spreadsheet runs a cell that starts like a formula. What somebody else
/// wrote in a table must not, so such a text gets the mark that says "this is
/// text".
pub(crate) fn safe(text: String) -> String {
    match text.starts_with(['=', '@', '+', '-', '\t', '\r']) {
        true => format!("'{text}"),
        false => text,
    }
}

/// The other way round.
pub(crate) fn unsafe_again(text: &str) -> &str {
    let rest = text.strip_prefix('\'');
    rest.filter(|r| r.starts_with(['=', '@', '+', '-', '\t', '\r']))
        .unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_with_everything_in_them_come_back() {
        let rows = [
            vec!["a".to_owned(), "b,c".into(), "say \"hi\"".into()],
            vec!["two\nlines".into(), String::new(), " space ".into()],
            vec!["ü;ö".into(), "\t".into(), "last".into()],
        ];
        let mut text = String::new();
        rows.iter().for_each(|row| write(&mut text, row));
        assert_eq!(read(&text, ','), rows);
    }

    #[test]
    fn odd_files() {
        assert_eq!(read("", ','), Vec::<Vec<String>>::new());
        assert_eq!(read("a\r\rb", ','), [["a"], [""], ["b"]]);
        assert_eq!(read("a,\"never closed\nb", ','), [["a", "never closed\nb"]]);
        assert_eq!(read("a,b,\n", ','), [["a", "b", ""]]);
        assert_eq!(read("5\" pipe,x", ','), [["5\" pipe", "x"]]);
        assert_eq!(read(&",".repeat(5000), ',')[0].len(), WIDEST + 1);
    }

    #[test]
    fn finds_what_is_between_cells() {
        assert_eq!(delimiter("a;b;c\n1,5;2;3\n"), ';');
        assert_eq!(delimiter("a\tb\n1, 2\t3"), '\t');
        assert_eq!(delimiter("name,note\nx,\"a;b;c\"\n"), ',');
        assert_eq!(delimiter("just one column\nx"), ',');
    }

    #[test]
    fn old_files_keep_their_letters() {
        assert_eq!(decode(b"M\xfcller \x80 5"), "Müller € 5");
        assert_eq!(decode(b"\xff\xfeA\0\xe4\0"), "Aä");
        assert_eq!(decode("\u{feff}ä".as_bytes()), "ä");
    }

    #[test]
    fn a_cell_is_never_run_as_a_formula() {
        let bad = "=HYPERLINK(\"http://evil\")".to_owned();
        assert_eq!(safe(bad.clone()), format!("'{bad}"));
        assert_eq!(unsafe_again(&safe(bad.clone())), bad);
        assert_eq!(unsafe_again("'quoted'"), "'quoted'");
    }
}
