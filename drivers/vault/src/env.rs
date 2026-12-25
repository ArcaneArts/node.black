//! Variables as the lines of a `.env` file. The page of such a file reads the
//! same: `packages/app/src/variables.ts`.

/// Whether a program can find a variable by this name.
pub fn is_name(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
    !name.is_empty() && name.len() <= 200 && name.chars().all(fits)
}

/// One line for each, in this order.
pub fn write<'a>(all: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let line = |(name, value): (&str, &str)| format!("{name}={}\n", quoted(value));
    all.into_iter().map(line).collect()
}

/// A value the way every program reads it back: plain if it can be, in single
/// quotes where nothing has a meaning, and otherwise in double quotes with a
/// backslash before what has one.
fn quoted(value: &str) -> String {
    let odd = |c: char| c.is_whitespace() || "'\"`#$\\".contains(c);
    if !value.contains(odd) {
        return value.to_owned();
    }
    if !value.contains('\'') && !value.ends_with('\\') {
        return format!("'{}'", value.replace("\r\n", "\n"));
    }
    if !value.contains(['"', '\\', '$', '`']) {
        return format!("\"{}\"", value.replace("\r\n", "\n"));
    }
    let mut out = String::from("\"");
    for c in value.replace("\r\n", "\n").chars() {
        match c {
            '"' | '\\' | '$' | '`' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_quoted_where_they_have_to_be() {
        let all = [
            ("A", "1"),
            ("B", ""),
            ("C", "two words"),
            ("D", "it's"),
            ("E", "it's $5"),
            ("F", "a\nb"),
            ("G", "C:\\"),
            ("H", "https://x.org/?a=1&b=2"),
            ("I", "a#b"),
        ];
        let expected = "A=1\nB=\nC='two words'\nD=\"it's\"\nE=\"it's \\$5\"\nF='a\nb'\nG=\"C:\\\\\"\nH=https://x.org/?a=1&b=2\nI='a#b'\n";
        assert_eq!(write(all), expected);
    }

    /// The shell is the one program that is always there to ask.
    #[test]
    #[cfg(unix)]
    fn a_shell_reads_back_what_was_written() {
        for value in [
            "1",
            "two words",
            "it's",
            "it's \"$5\" `now`",
            "a\nb",
            "C:\\",
            "#x",
            "ü $HOME",
            "tail\\'",
        ] {
            let script = format!("{}printf %s \"$A\"", write([("A", value)]));
            let out = std::process::Command::new("sh")
                .args(["-c", &script])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), value, "{script}");
        }
    }

    #[test]
    fn a_name_is_one_a_program_can_have() {
        for name in ["PORT", "a.b-c_1", "1"] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "two words", "A=B", "Ä", "A\n"] {
            assert!(!is_name(name), "{name}");
        }
    }
}
