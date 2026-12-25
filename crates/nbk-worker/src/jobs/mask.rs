//! Taking secrets out of what a job prints, before it leaves this computer.
//!
//! A secret is looked for as it is, line by line if it has several, and the way
//! programs often write it: in Base64, in an address, and in JSON. A program that
//! wants to give a secret away can always write it in another way. This is for
//! those that do it by mistake, which is nearly all of them.

/// What stands in place of a secret.
const HIDDEN: &[u8] = b"***";
/// Anything shorter would be found in ordinary words.
pub const SHORTEST: usize = 4;

/// Takes secrets out of bytes that come piece by piece.
#[derive(Default)]
pub struct Mask {
    /// The longest first, so that a part of one is not found before all of it.
    secrets: Vec<Vec<u8>>,
    /// What came last and could be the beginning of a secret.
    rest: Vec<u8>,
}

impl std::fmt::Debug for Mask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mask of {}", self.secrets.len())
    }
}

const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for n in 0..=three.len() {
            out.push(SIGNS[(all >> (18 - 6 * n) & 63) as usize]);
        }
    }
    out
}

/// The part of the Base64 of something longer that only depends on these bytes,
/// for each of the three places they can begin at.
fn inside_base64(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for before in 0..3 {
        let padded = [vec![0; before], bytes.to_vec()].concat();
        let written = base64(&padded);
        // The signs that also have something in them of what is around it.
        let first = [0, 2, 3][before];
        let last = padded.len() * 8 / 6;
        if last > first {
            out.push(written[first..last].to_vec());
        }
    }
    let web = |one: &Vec<u8>| {
        let sign = |b: &u8| match b {
            b'+' => b'-',
            b'/' => b'_',
            b => *b,
        };
        one.iter().map(sign).collect()
    };
    let more: Vec<Vec<u8>> = out.iter().map(web).collect();
    out.extend(more);
    out
}

fn in_an_address(bytes: &[u8]) -> Vec<u8> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    let one = |b: &u8| match plain(*b) {
        true => vec![*b],
        false => format!("%{b:02X}").into_bytes(),
    };
    bytes.iter().flat_map(one).collect()
}

impl Mask {
    /// Hides these.
    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a str>) -> Self {
        let mut all: Vec<Vec<u8>> = Vec::new();
        for secret in secrets {
            let lines = secret.lines().map(str::trim);
            for one in std::iter::once(secret.trim()).chain(lines) {
                let bytes = one.as_bytes();
                if bytes.len() < SHORTEST {
                    continue;
                }
                all.push(bytes.to_vec());
                all.push(in_an_address(bytes));
                if let Ok(json) = serde_json::to_string(one) {
                    all.push(json.as_bytes()[1..json.len() - 1].to_vec());
                }
                all.extend(inside_base64(bytes));
            }
        }
        all.retain(|one| one.len() >= SHORTEST);
        all.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        all.dedup();
        Self {
            secrets: all,
            rest: vec![],
        }
    }

    /// The next piece, without secrets. What could still become one comes with
    /// the piece after it.
    pub fn next(&mut self, piece: &[u8]) -> Vec<u8> {
        if self.secrets.is_empty() {
            return piece.to_vec();
        }
        self.rest.extend_from_slice(piece);
        self.take(false)
    }

    /// What is left at the end.
    pub fn end(&mut self) -> Vec<u8> {
        self.take(true)
    }

    fn take(&mut self, all: bool) -> Vec<u8> {
        let (mut out, mut at) = (Vec::with_capacity(self.rest.len()), 0);
        while at < self.rest.len() {
            let left = &self.rest[at..];
            if let Some(found) = self.secrets.iter().find(|one| left.starts_with(one)) {
                // Not while a longer one could still begin here.
                let longer = |one: &Vec<u8>| one.len() > left.len() && one.starts_with(left);
                if !all && self.secrets.iter().any(longer) {
                    break;
                }
                out.extend_from_slice(HIDDEN);
                at += found.len();
                continue;
            }
            if !all && self.secrets.iter().any(|one| one.starts_with(left)) {
                break;
            }
            out.push(self.rest[at]);
            at += 1;
        }
        self.rest.drain(..at);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(secrets: &[&str], text: &str, size: usize) -> String {
        let mut mask = Mask::new(secrets.iter().copied());
        let pieces = text.as_bytes().chunks(size);
        let mut out: Vec<u8> = pieces.flat_map(|piece| mask.next(piece)).collect();
        out.extend(mask.end());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_secret_is_gone_however_the_text_is_cut() {
        let secret = "hunter2/+ä";
        let forms = [
            secret.to_owned(),
            "hunter2%2F%2B%C3%A4".to_owned(),
            String::from_utf8(base64(secret.as_bytes())).unwrap(),
            String::from_utf8(base64(format!("a{secret}b").as_bytes())).unwrap(),
            String::from_utf8(base64(format!("ab{secret}").as_bytes())).unwrap(),
        ];
        for form in &forms {
            let text = format!("before {form} after {form}");
            for size in 1..text.len() {
                let shown = whole(&[secret], &text, size);
                assert!(
                    shown.starts_with("before ") && shown.contains(" after "),
                    "{shown}"
                );
                assert_eq!(shown.matches("***").count(), 2, "{form} in {size}: {shown}");
                assert!(
                    !shown.contains("unter2") && !shown.contains(&form[2..6]),
                    "{shown}"
                );
            }
        }
    }

    #[test]
    fn each_line_of_a_key_is_hidden_by_itself() {
        let key = "-----BEGIN KEY-----\nabcdefgh\nijklmnop\n-----END KEY-----\n";
        assert_eq!(whole(&[key], "line ijklmnop.", 3), "line ***.");
        assert_eq!(whole(&[key], key.trim(), 5), "***");
    }

    #[test]
    fn a_longer_secret_wins_over_the_start_of_it() {
        assert_eq!(
            whole(&["pass", "password"], "password pass passwort", 1),
            "*** *** ***wort"
        );
    }

    #[test]
    fn everything_else_stays_as_it_is() {
        let text = "hunt hunter hunter1 \u{1b}[31mred";
        for size in 1..9 {
            assert_eq!(whole(&["hunter2", "abc", ""], text, size), text);
        }
    }
}
