use crate::text::hidden;

/// A file name from somebody else, made safe to show and to save under: no
/// folders, nothing invisible, not longer than a disk allows. `None` if nothing
/// is left of it.
///
/// Characters that turn the direction of text around go too. With them,
/// `annexe\u{202e}gpj.exe` reads as a picture. Many spaces become one, since they
/// push the real ending out of sight.
pub fn safe_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut out = String::new();
    for c in last.chars().filter(|c| !invisible(*c)) {
        let c = match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            blank if blank.is_whitespace() => ' ',
            other => other,
        };
        if out.len() + c.len_utf8() > 255 {
            break;
        }
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    let out = out.trim_start().trim_end_matches([' ', '.']);
    (!out.is_empty()).then(|| out.to_owned())
}

fn invisible(c: char) -> bool {
    c.is_control()
        || hidden(c)
        || matches!(
            c,
            '\u{61c}' | '\u{200c}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{ffa0}'
        )
}

#[test]
fn names_that_pretend() {
    for (name, safe) in [
        ("../../etc/passwd", "passwd"),
        ("..\\..\\x.exe", "x.exe"),
        ("annexe\u{202e}gpj.exe", "annexegpj.exe"),
        ("a\u{2067}fdp.exe\u{2069}", "afdp.exe"),
        ("a\u{61c}b.txt", "ab.txt"),
        ("a\u{3164}\u{e0041}.txt", "a.txt"),
        ("bill.pdf          \u{a0}\u{2003}   .exe", "bill.pdf .exe"),
        ("a. . .", "a"),
        ("a\u{2028}b\r\nc", "abc"),
    ] {
        assert_eq!(safe_name(name).as_deref(), Some(safe), "{name:?}");
    }
    for nothing in ["", "..", "a/", ". .", "\u{200b}\u{2066}", "/\\"] {
        assert_eq!(safe_name(nothing), None, "{nothing:?}");
    }
    assert!(safe_name(&"\u{fc}".repeat(500)).unwrap().len() <= 255);
}
