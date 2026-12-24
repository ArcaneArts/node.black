//! Bytes to text, whatever the encoding.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Serialize};

/// Text and how it was stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    /// The text, without a byte order mark.
    pub text: String,
    /// The encoding's name, such as `UTF-8` or `windows-1252`.
    pub encoding: String,
    /// Whether the file began with a byte order mark.
    pub mark: bool,
    /// Whether some bytes made no sense and became `�`. Saving such a text
    /// would lose them.
    pub damaged: bool,
}

/// Reads text in any encoding. A byte order mark decides, then whether it is
/// valid UTF-8, then a guess from the letters in it.
pub fn decode(bytes: &[u8]) -> Text {
    if let Some((encoding, mark)) = Encoding::for_bom(bytes) {
        return with(encoding, &bytes[mark..], true);
    }
    with(guess(bytes), bytes, false)
}

/// Reads text in the encoding it says it has. An unknown name is ignored.
pub fn decode_as(bytes: &[u8], label: &str) -> Text {
    match Encoding::for_label(label.trim().as_bytes()) {
        Some(encoding) if Encoding::for_bom(bytes).is_none() => with(encoding, bytes, false),
        _ => decode(bytes),
    }
}

fn with(encoding: &'static Encoding, bytes: &[u8], mark: bool) -> Text {
    let (text, damaged) = encoding.decode_without_bom_handling(bytes);
    Text {
        text: text.into_owned(),
        encoding: encoding.name().into(),
        mark,
        damaged,
    }
}

fn guess(bytes: &[u8]) -> &'static Encoding {
    if let Some(wide) = wide(bytes) {
        return wide;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return UTF_8;
    }
    // A mostly valid UTF-8 file with one bad byte is a damaged UTF-8 file.
    let (mut good, mut bad) = (0, 0);
    for chunk in bytes.utf8_chunks() {
        good += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        bad += usize::from(!chunk.invalid().is_empty());
    }
    if good > bad * 4 {
        return UTF_8;
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    detector.guess(None, Utf8Detection::Deny)
}

/// UTF-16 without a mark: in most texts, every other byte is zero.
fn wide(bytes: &[u8]) -> Option<&'static Encoding> {
    let start = &bytes[..bytes.len().min(4096) & !1];
    let zeros = |odd: usize| {
        let half = start.iter().skip(odd).step_by(2);
        half.filter(|b| **b == 0).count() * 2
    };
    let (even, odd, half) = (zeros(0), zeros(1), start.len() / 2);
    match start.len() >= 4 {
        true if odd > half && even * 8 < odd => Some(UTF_16LE),
        true if even > half && odd * 8 < even => Some(UTF_16BE),
        _ => None,
    }
}
