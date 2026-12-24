use crate::vcf::{Birthday, contacts, read, write};

pub const NEW: &str = "BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
UID:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1\r\n\
FN:Dana van Dijk\r\n\
N:van Dijk;Dana;Maria,Anna;Dr.;\r\n\
ORG:Example BV;Research\r\n\
EMAIL;TYPE=work;PREF=1:dana@example.org\r\n\
EMAIL;TYPE=home:dana@home.example\r\n\
TEL;VALUE=uri;TYPE=\"voice,cell\":tel:+31-6-12345678\r\n\
ADR;TYPE=home:;;Keizersgracht 1;Amsterdam;;1015 CJ;Netherlands\r\n\
BDAY:--0412\r\n\
NOTE:Likes tea\\, not coffee\r\n\
PHOTO:data:image/png;base64,iVBORw0KGgo=\r\n\
END:VCARD\r\n";

/// Version 2.1, in Windows' own encoding for western Europe.
pub const OLD: &[u8] = b"BEGIN:VCARD\r\n\
VERSION:2.1\r\n\
N;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:M=C3=BCller;J=C3=BCrgen;;;\r\n\
TEL;WORK;FAX:030 123456\r\n\
TEL;CELL;PREF:0170 123456\r\n\
NOTE;ENCODING=QUOTED-PRINTABLE;CHARSET=ISO-8859-1:first line=0D=0Asecond =\r\n\
line with =E9=\r\n\
=E8\r\n\
ORG:B\xe4ckerei\r\n\
PHOTO;JPEG;ENCODING=BASE64:\r\n /9j/4AAQ\r\n SkZJRg==\r\n\r\n\
END:VCARD\r\n";

pub const APPLE: &str = "BEGIN:VCARD\nVERSION:3.0\nN:;;;;\nFN:\nORG:The Bakery;\n\
item1.TEL;type=pref:020 1234567\nitem1.X-ABLabel:_$!<Main>!$_\n\
item2.URL;type=pref:https://bakery.example\nitem2.X-ABLabel:order here\n\
BDAY;X-APPLE-OMIT-YEAR=1604:1604-02-29\nX-ABShowAs:COMPANY\nEND:VCARD\n";

#[test]
fn reads_a_new_card() {
    let dana = contacts(NEW.as_bytes()).unwrap().remove(0);
    assert_eq!(dana.name, "Dana van Dijk");
    assert_eq!(
        (dana.given.as_deref(), dana.family.as_deref()),
        (Some("Dana"), Some("van Dijk"))
    );
    assert_eq!(dana.organization, ["Example BV", "Research"]);
    assert_eq!(
        (dana.emails[0].label.as_str(), dana.emails[0].preferred),
        ("work", true)
    );
    assert_eq!(
        (dana.phones[0].label.as_str(), dana.phones[0].value.as_str()),
        ("mobile", "+31-6-12345678")
    );
    assert_eq!(
        dana.addresses[0].value,
        "Keizersgracht 1\n1015 CJ Amsterdam\nNetherlands"
    );
    assert_eq!(
        dana.birthday,
        Some(Birthday {
            year: None,
            month: 4,
            day: 12
        })
    );
    assert_eq!(dana.note.as_deref(), Some("Likes tea, not coffee"));
    let card = read(NEW.as_bytes()).unwrap().components.remove(0);
    let (kind, photo) = card.get("PHOTO").unwrap().bytes().unwrap();
    assert_eq!(
        (kind.as_deref(), photo.as_slice()),
        (Some("image/png"), b"\x89PNG\r\n\x1a\n".as_slice())
    );
}

#[test]
fn reads_an_old_card() {
    let one = contacts(OLD).unwrap().remove(0);
    assert_eq!(one.name, "Jürgen Müller");
    assert_eq!(one.note.as_deref(), Some("first line\nsecond line with éè"));
    assert_eq!(one.organization, ["Bäckerei"]);
    assert_eq!(one.phones[0].label, "work fax");
    assert_eq!(
        (one.phones[1].label.as_str(), one.phones[1].preferred),
        ("mobile", true)
    );
    let card = read(OLD).unwrap().components.remove(0);
    let (kind, photo) = card.get("PHOTO").unwrap().bytes().unwrap();
    assert_eq!(
        (kind.as_deref(), photo.as_slice()),
        (Some("JPEG"), b"\xff\xd8\xff\xe0\0\x10JFIF".as_slice())
    );
}

#[test]
fn reads_a_card_from_apple() {
    let bakery = contacts(APPLE.as_bytes()).unwrap().remove(0);
    assert_eq!(bakery.name, "The Bakery");
    assert_eq!(
        (bakery.phones[0].label.as_str(), bakery.phones[0].preferred),
        ("main", true)
    );
    assert_eq!(bakery.links[0].label, "order here");
    assert_eq!(
        bakery.birthday,
        Some(Birthday {
            year: None,
            month: 2,
            day: 29
        })
    );
}

#[test]
fn writing_what_was_read_loses_nothing() {
    for file in [NEW.as_bytes(), OLD, APPLE.as_bytes()] {
        let found = read(file).unwrap();
        let written = write(&found.components);
        assert_eq!(
            read(written.as_bytes()).unwrap().components,
            found.components
        );
    }
}

#[test]
fn many_cards_and_a_broken_one() {
    let file = format!("{NEW}BEGIN:VCARD\r\nFN:Lee\r\n{NEW}");
    let found = contacts(file.as_bytes()).unwrap();
    assert_eq!(found[0].name, "Dana van Dijk");
    assert!(read(file.as_bytes()).unwrap().cut);
    assert!(contacts(b"FN:Dana").is_err());
}
