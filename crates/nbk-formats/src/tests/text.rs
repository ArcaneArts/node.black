use crate::text::{decode, decode_as};

#[test]
fn knows_an_encoding_by_its_bytes() {
    let wide = |order: fn(u16) -> [u8; 2]| {
        "Grüße aus Köln"
            .encode_utf16()
            .flat_map(order)
            .collect::<Vec<_>>()
    };
    let marked = |mark: &[u8], rest: &[u8]| [mark, rest].concat();
    for (bytes, encoding, mark) in [
        ("Grüße aus Köln".as_bytes().to_vec(), "UTF-8", false),
        (
            marked(b"\xef\xbb\xbf", "Grüße aus Köln".as_bytes()),
            "UTF-8",
            true,
        ),
        (wide(u16::to_le_bytes), "UTF-16LE", false),
        (wide(u16::to_be_bytes), "UTF-16BE", false),
        (
            marked(b"\xff\xfe", &wide(u16::to_le_bytes)),
            "UTF-16LE",
            true,
        ),
        (b"Gr\xfc\xdfe aus K\xf6ln".to_vec(), "windows-1252", false),
    ] {
        let found = decode(&bytes);
        assert_eq!(found.text, "Grüße aus Köln", "{encoding}");
        assert_eq!(
            (found.encoding.as_str(), found.mark, found.damaged),
            (encoding, mark, false)
        );
    }
}

#[test]
fn guesses_other_alphabets() {
    let text = "Съешь же ещё этих мягких французских булок, да выпей чаю";
    let (bytes, ..) = encoding_rs::WINDOWS_1251.encode(text);
    assert_eq!(decode(&bytes).text, text);
    let text = "これは日本語の文章です。文字コードを当ててください。";
    let (bytes, ..) = encoding_rs::SHIFT_JIS.encode(text);
    assert_eq!(decode(&bytes).text, text);
}

#[test]
fn one_bad_byte_does_not_change_the_encoding() {
    let mut bytes = "Größe, Maße, Füße, Süße, Öl".as_bytes().to_vec();
    bytes.push(0xff);
    let found = decode(&bytes);
    assert_eq!(found.encoding, "UTF-8");
    assert!(found.damaged);
    assert!(found.text.starts_with("Größe, Maße"));
}

#[test]
fn a_label_helps_and_a_wrong_one_does_no_harm() {
    assert_eq!(decode_as(b"\xe9t\xe9", "ISO-8859-1").text, "été");
    assert_eq!(decode_as("été".as_bytes(), "klingon").text, "été");
}

#[test]
fn names_from_others_are_made_safe() {
    use crate::safe_name;
    for (from, to) in [
        ("report.pdf", Some("report.pdf")),
        ("../../etc/passwd", Some("passwd")),
        ("C:\\Users\\sam\\a.txt", Some("a.txt")),
        ("annexe\u{202e}gpj.exe", Some("annexegpj.exe")),
        ("a\0b\r\nc", Some("abc")),
        ("what?.txt", Some("what_.txt")),
        ("..", None),
        ("a/", None),
        ("  ", None),
    ] {
        assert_eq!(safe_name(from).as_deref(), to, "{from:?}");
    }
    let long = safe_name(&"ü".repeat(500)).unwrap();
    assert_eq!(long.len(), 254);
}
