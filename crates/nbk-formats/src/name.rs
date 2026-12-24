/// A file name from somebody else, made safe to show and to save under: no
/// folders, nothing invisible, not longer than a disk allows. `None` if nothing
/// is left of it.
///
/// Characters that turn the direction of text around go too. With them,
/// `annexe\u{202e}gpj.exe` reads as a picture.
pub fn safe_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut out = String::new();
    for c in last.chars().filter(|c| !invisible(*c)) {
        if out.len() + c.len_utf8() > 255 {
            break;
        }
        out.push(match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        });
    }
    let out = out.trim().trim_end_matches('.');
    (!out.is_empty()).then(|| out.to_owned())
}

fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}
