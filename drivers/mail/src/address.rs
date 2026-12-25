//! Names and addresses.

use nbk_formats::mail::Person;

/// `Dana Lee <dana@example.org>`, or only the address.
pub(crate) fn write(person: &Person) -> String {
    match person.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() && name != person.address => {
            format!("{name} <{}>", person.address)
        }
        _ => person.address.clone(),
    }
}

/// Reads what [`write`] wrote, or what a person typed.
pub(crate) fn read(text: &str) -> Person {
    let text = text.trim();
    let split = text
        .strip_suffix('>')
        .and_then(|rest| rest.rsplit_once('<'));
    let (name, address) = split.unwrap_or(("", text));
    let name = name.trim().trim_matches('"').trim();
    Person {
        name: (!name.is_empty()).then(|| name.to_owned()),
        address: address.trim().to_owned(),
    }
}

/// Only the address, in lowercase, for comparing.
pub(crate) fn plain(text: &str) -> String {
    read(text).address.to_lowercase()
}

/// Whether mail can be sent to it. Says what is wrong with it, if not.
pub(crate) fn wrong(address: &str) -> Option<&'static str> {
    let Some((user, domain)) = address.rsplit_once('@') else {
        return Some("is not an address");
    };
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>(),;:\\\"[]".contains(c);
    if user.is_empty() || address.contains(odd) {
        return Some("is not an address");
    }
    if !address.is_ascii() {
        return Some("has letters that mail servers do not all understand");
    }
    let parts: Vec<_> = domain.split('.').collect();
    let fits = |p: &&str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
        !p.is_empty() && p.chars().all(plain)
    };
    (parts.len() < 2 || !parts.iter().all(fits)).then_some("is not an address")
}

/// What to call somebody in a list: their first name, or what comes before the @.
pub(crate) fn short(person: &Person) -> String {
    match person.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => {
            let user = person.address.split('@').next().unwrap_or_default();
            user.to_owned()
        }
    }
}

#[test]
fn addresses() {
    let dana = read("\"Lee, Dana\" <Dana@Example.org>");
    assert_eq!(dana.name.as_deref(), Some("Lee, Dana"));
    assert_eq!(read(&write(&dana)), dana);
    assert_eq!(plain("Dana <Dana@Example.org>"), "dana@example.org");
    for fine in ["a@b.c", "a+b@c-d.e", "o'neil@x.test"] {
        assert_eq!(wrong(fine), None, "{fine}");
    }
    for bad in [
        "",
        "a",
        "@b.c",
        "a@",
        "a@b",
        "a@b..c",
        "a b@c.d",
        "a@b.c>\r\nRCPT",
        "ü@b.c",
    ] {
        assert!(wrong(bad).is_some(), "{bad}");
    }
}
