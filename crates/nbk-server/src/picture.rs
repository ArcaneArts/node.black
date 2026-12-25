//! Pictures that a phone reads with its camera.

use nbk_core::{Error, Result};
use qrcodegen::{QrCode, QrCodeEcc};

fn made(text: &str) -> Result<QrCode> {
    QrCode::encode_text(text, QrCodeEcc::Low)
        .map_err(|_| Error::broken("this is too much for a picture"))
}

/// The rows of one, with `1` for dark. Whoever shows it draws it, with four empty
/// rows around it.
pub(crate) fn rows(text: &str) -> Result<Vec<String>> {
    let code = made(text)?;
    let row = |y| {
        let dark = (0..code.size()).map(|x| code.get_module(x, y));
        dark.map(|dark| if dark { '1' } else { '0' }).collect()
    };
    Ok((0..code.size()).map(row).collect())
}

/// One for a terminal, two rows in each line. Dark is where nothing is printed, as
/// most terminals are dark, and phones read it either way.
pub fn for_a_terminal(text: &str) -> Result<String> {
    let code = made(text)?;
    let light = |x, y| !code.get_module(x, y);
    let mut out = String::new();
    for y in (-2..code.size() + 2).step_by(2) {
        out.push_str("  ");
        for x in -2..code.size() + 2 {
            out.push(match (light(x, y), light(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_square_with_three_corners() {
        let rows = rows("http://192.168.1.20:4747/let-in?code=K7QF-93MD").unwrap();
        assert!(rows.iter().all(|row| row.len() == rows.len()));
        let last = rows.len() - 7;
        assert!(rows[0].starts_with("1111111") && rows[0].ends_with("1111111"));
        assert!(rows[last].starts_with("1111111") && !rows[last].ends_with("1111111"));
        let shown = for_a_terminal("x").unwrap();
        // 21 rows with two around them.
        assert_eq!(shown.lines().count(), 13);
    }
}
