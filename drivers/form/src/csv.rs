//! Writing CSV that is safe to open. Strangers write what is in it, and a
//! spreadsheet runs a cell that begins like a formula.

/// One cell. `said` is for what a person typed.
pub(crate) fn cell(text: &str, said: bool) -> String {
    let runs = said
        && text
            .trim_start()
            .starts_with(['=', '+', '-', '@', '\t', '\r']);
    let text = if runs {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    match text.contains([',', '"', '\n', '\r', ';', '\t']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

/// One line.
pub(crate) fn line(cells: &[String]) -> String {
    format!("{}\r\n", cells.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_somebody_typed_runs_in_a_spreadsheet() {
        for bad in [
            "=1+1",
            "+SUM(A1)",
            "-2+3",
            "@cmd",
            " =HYPERLINK(\"http://x\")",
            "\t=1",
        ] {
            let safe = cell(bad, true);
            assert!(safe.trim_start_matches('"').starts_with('\''), "{safe}");
        }
        assert_eq!(cell("-5", false), "-5");
        assert_eq!(cell("a \"b\", c", true), "\"a \"\"b\"\", c\"");
        assert_eq!(cell("two\nlines", true), "\"two\nlines\"");
    }
}
