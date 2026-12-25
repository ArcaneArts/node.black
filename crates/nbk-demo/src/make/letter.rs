//! A letter as mail programs save it: a text, the same with a look, a picture in
//! it, and a file.

/// The letters that stand for 6 bits each.
const SIX: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes as letters, in lines that every mail server lets through.
fn letters(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + bytes.len() / 50);
    for line in bytes.chunks(57) {
        for three in line.chunks(3) {
            let all = three.iter().fold(0_u32, |all, b| all << 8 | u32::from(*b));
            let all = all << (8 * (3 - three.len()));
            for n in 0..4 {
                let six = all >> (18 - 6 * n) & 63;
                out.push(match n <= three.len() {
                    true => char::from(SIX[six as usize]),
                    false => '=',
                });
            }
        }
        out.push('\n');
    }
    out
}

/// Something that comes with a letter.
pub struct Enclosed<'a> {
    /// What it is, such as `application/pdf`.
    pub kind: &'a str,
    /// What it is called.
    pub name: &'a str,
    /// The file.
    pub bytes: &'a [u8],
}

/// A letter. The HTML shows the picture where it says `cid:picture`.
pub fn eml(head: &str, text: &str, html: &str, picture: &Enclosed, file: &Enclosed) -> Vec<u8> {
    let part = |one: &Enclosed| {
        let (kind, bytes) = (one.kind, letters(one.bytes));
        format!("Content-Type: {kind}\nContent-Transfer-Encoding: base64\n\n{bytes}")
    };
    let words = |kind: &str, text: &str| {
        format!(
            "Content-Type: text/{kind}; charset=utf-8\nContent-Transfer-Encoding: 8bit\n\n{}\n",
            text.trim()
        )
    };
    // Boxes in boxes, from the outside in.
    let start =
        |kind: &str| format!("Content-Type: multipart/{kind}; boundary=\"{kind}\"\n\n--{kind}\n");
    let mut out = format!("{}\nMIME-Version: 1.0\n", head.trim());
    out += &start("mixed");
    out += &start("alternative");
    out += &words("plain", text);
    out += "--alternative\n";
    out += &start("related");
    out += &words("html", html);
    let name = picture.name;
    out += &format!(
        "--related\nContent-ID: <picture>\nContent-Disposition: inline; filename=\"{name}\"\n"
    );
    out += &part(picture);
    out += "--related--\n--alternative--\n--mixed\n";
    let name = file.name;
    out += &format!("Content-Disposition: attachment; filename=\"{name}\"\n");
    out += &part(file);
    out += "--mixed--\n";
    out.replace('\n', "\r\n").into_bytes()
}
