//! What a job printed, made safe to show.
//!
//! A program can print signs that move the cursor, change what was printed before,
//! rename a window or put something in the clipboard. Whoever looks at the output
//! of somebody else's job must not have that happen to their terminal, and an AI
//! must not read words that nobody sees. Colors stay, and nothing else.

/// Takes out everything a terminal would obey, apart from colors, new lines and
/// tabs. A line that was printed over itself, as programs do to show how far they
/// are, shows as several.
pub(crate) fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(sign) = rest.next() {
        match sign {
            '\n' | '\t' => out.push(sign),
            '\r' => {
                // Alone, it goes back to the start of the line.
                if rest.peek() != Some(&'\n') && !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
            }
            '\u{1b}' => escape(&mut rest, &mut out),
            // The same in one sign.
            '\u{9b}' => sequence(&mut rest, &mut out),
            '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' => until_the_end(&mut rest),
            c if c.is_control() => {}
            // What turns the order of letters around, or is not seen at all.
            '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}' => {}
            c => out.push(c),
        }
    }
    out
}

type Rest<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn escape(rest: &mut Rest<'_>, out: &mut String) {
    match rest.next() {
        Some('[') => sequence(rest, out),
        // A title, a link, the clipboard, a picture.
        Some(']' | 'P' | 'X' | '^' | '_') => until_the_end(rest),
        // One more sign that says which letters are used.
        Some('(' | ')' | '*' | '+' | '#' | '%' | ' ') => {
            rest.next();
        }
        _ => {}
    }
}

/// `ESC [ 1 ; 31 m`. Only a color is kept, and only if it is written like one.
fn sequence(rest: &mut Rest<'_>, out: &mut String) {
    let mut numbers = String::new();
    while let Some(sign) = rest.peek().copied() {
        match sign {
            ' '..='?' => {
                numbers.push(sign);
                rest.next();
            }
            '@'..='~' => {
                rest.next();
                let color = numbers
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == ';' || c == ':');
                if sign == 'm' && color && numbers.len() <= 40 {
                    out.push_str("\u{1b}[");
                    out.push_str(&numbers);
                    out.push('m');
                }
                return;
            }
            // Not a sequence after all. What comes is read as usual.
            _ => return,
        }
    }
}

/// Up to the bell, or to `ESC \`. One that never ends takes the line with it, and
/// no more.
fn until_the_end(rest: &mut Rest<'_>) {
    while let Some(sign) = rest.peek().copied() {
        if sign == '\n' {
            return;
        }
        rest.next();
        match sign {
            '\u{7}' | '\u{9c}' => return,
            '\u{1b}' if rest.peek() == Some(&'\\') => {
                rest.next();
                return;
            }
            _ => {}
        }
    }
}

/// The same without colors, for whoever has no use for them.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.split('\u{1b}');
    out.push_str(rest.next().unwrap_or_default());
    for part in rest {
        // Only colors are left by now.
        out.push_str(part.split_once('m').map_or(part, |(_, after)| after));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_stay_and_everything_else_goes() {
        for (printed, shown) in [
            ("plain\ttext\n", "plain\ttext\n"),
            ("\u{1b}[1;31mred\u{1b}[0m", "\u{1b}[1;31mred\u{1b}[0m"),
            // Clears the screen, moves up, hides the cursor.
            ("a\u{1b}[2J\u{1b}[5A\u{1b}[?25lb", "ab"),
            // A title, the clipboard, a link that says something else.
            ("a\u{1b}]0;root\u{7}b", "ab"),
            ("a\u{1b}]52;c;cm0gLXJm\u{1b}\\b", "ab"),
            ("\u{1b}]8;;http://evil\u{7}here\u{1b}]8;;\u{7}", "here"),
            // One that never ends does not take the rest with it.
            ("a\u{1b}]0;never\nb", "a\nb"),
            // The same in one sign.
            ("a\u{9b}2Jb\u{9d}0;x\u{9c}c", "abc"),
            // Printed over itself.
            ("10%\r50%\r\ndone\r\n", "10%\n50%\ndone\n"),
            ("x\u{8}\u{8}y\u{0}z", "xyz"),
            // Turned around, and not seen.
            ("a\u{202e}txt.exe\u{200b}", "atxt.exe"),
            ("\u{e0041}hidden", "hidden"),
            // Cut in half.
            ("end\u{1b}", "end"),
            ("end\u{1b}[31", "end"),
            ("a\u{1b}[31é", "aé"),
        ] {
            assert_eq!(clean(printed), shown, "{printed:?}");
        }
        assert_eq!(plain("\u{1b}[1;31mred\u{1b}[0m!"), "red!");
    }
}
