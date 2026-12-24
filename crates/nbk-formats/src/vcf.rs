//! Contact files, `.vcf`, in versions 2.1, 3.0 and 4.0.
//!
//! [`read`] gives components and properties, and loses nothing. [`contact`]
//! turns one of them into what people see on a card.

use crate::component::{self, Component, Components, Property};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// Reads a contact file. Each contact is a `VCARD`.
pub fn read(file: &[u8]) -> Result<Components> {
    let what = "a contact file";
    let found = component::read(file, what)?;
    match found.components.iter().any(|c| c.name == "VCARD") {
        true => Ok(found),
        false => Err(Error::not_that(what)),
    }
}

/// Writes a contact file.
pub fn write(components: &[Component]) -> String {
    component::write(components)
}

/// Every contact in a file, as people see them.
pub fn contacts(file: &[u8]) -> Result<Vec<Contact>> {
    let found = read(file)?;
    let cards = found.components.iter().filter(|c| c.name == "VCARD");
    Ok(cards.map(contact).collect())
}

/// A person or a company, as on a card. Not everything a file can hold: change
/// the [`Component`] and not this, or the rest is lost.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Contact {
    /// The file's own ID for them.
    pub id: Option<String>,
    /// What to call them. Never empty if anything at all is known.
    pub name: String,
    /// First name.
    pub given: Option<String>,
    /// Last name.
    pub family: Option<String>,
    /// What friends say.
    pub nickname: Option<String>,
    /// The company, and then the parts of it.
    pub organization: Vec<String>,
    /// What they do there.
    pub title: Option<String>,
    /// Mail addresses.
    pub emails: Vec<Labelled>,
    /// Phone numbers.
    pub phones: Vec<Labelled>,
    /// Web addresses.
    pub links: Vec<Labelled>,
    /// Where they are. Each is several lines.
    pub addresses: Vec<Labelled>,
    /// Their birthday.
    pub birthday: Option<Birthday>,
    /// Anything else.
    pub note: Option<String>,
    /// Whether the file has a photo in it. The bytes are in the `PHOTO`
    /// property, see [`Property::bytes`].
    pub photo: bool,
}

/// One of several, such as the mobile number.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Labelled {
    /// Such as `work` or `mobile`. Empty if the file does not say.
    pub label: String,
    /// The number, address or link.
    pub value: String,
    /// The one to use first.
    pub preferred: bool,
}

/// A birthday. Many people leave out the year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Birthday {
    /// The year, if given.
    pub year: Option<i16>,
    /// 1 to 12.
    pub month: i8,
    /// 1 to 31.
    pub day: i8,
}

/// What people see on a card.
pub fn contact(card: &Component) -> Contact {
    let names = card.get("N").map(Property::fields).unwrap_or_default();
    let part = |at: usize| {
        let text = names.get(at).map(|all| all.join(" "));
        text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    };
    let labelled = |name: &str| {
        let all = card.all(name).map(|p| Labelled {
            label: label(card, p),
            value: strip(&p.text()),
            preferred: preferred(p),
        });
        all.filter(|l| !l.value.is_empty()).collect::<Vec<_>>()
    };
    let organization = card.get("ORG").map(Property::fields).unwrap_or_default();
    let organization: Vec<_> = organization
        .into_iter()
        .map(|all| all.join(", ").trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();
    let emails = labelled("EMAIL");
    let phones = labelled("TEL");
    // Prefix, first, middle, last, suffix.
    let whole: Vec<_> = [3, 1, 2, 0, 4].into_iter().filter_map(part).collect();
    let name = card
        .text("FN")
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .or_else(|| Some(whole.join(" ")).filter(|t| !t.is_empty()))
        .or_else(|| organization.first().cloned())
        .or_else(|| emails.first().or(phones.first()).map(|l| l.value.clone()))
        .unwrap_or_default();
    Contact {
        id: card.text("UID"),
        name,
        given: part(1),
        family: part(0),
        nickname: card.text("NICKNAME"),
        organization,
        title: card.text("TITLE").or_else(|| card.text("ROLE")),
        emails,
        phones,
        links: labelled("URL"),
        addresses: card.all("ADR").filter_map(|p| address(card, p)).collect(),
        birthday: card.get("BDAY").and_then(|p| birthday(&p.text())),
        note: card.text("NOTE"),
        photo: card.get("PHOTO").is_some_and(|p| !p.value.is_empty()),
    }
}

fn address(card: &Component, p: &Property) -> Option<Labelled> {
    let fields = p.fields();
    let field = |at: usize| {
        let text = fields.get(at).map(|all| all.join(", "));
        text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    };
    let row = |at: [usize; 2]| {
        let both: Vec<_> = at.into_iter().filter_map(field).collect();
        Some(both.join(" ")).filter(|t| !t.is_empty())
    };
    // Box and extra, street, code and city, region, country.
    let lines = [row([0, 1]), field(2), row([5, 3]), field(4), field(6)];
    let value = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    (!value.is_empty()).then(|| Labelled {
        label: label(card, p),
        value,
        preferred: preferred(p),
    })
}

/// Apple keeps its own label in a property beside it, tied by a group.
fn label(card: &Component, p: &Property) -> String {
    let beside = |group: &String| {
        let mut all = card.all("X-ABLABEL");
        all.find(|l| {
            l.group
                .as_ref()
                .is_some_and(|g| g.eq_ignore_ascii_case(group))
        })
    };
    if let Some(own) = p.group.as_ref().and_then(beside).map(Property::text) {
        let own = own.trim();
        let known = own
            .strip_prefix("_$!<")
            .and_then(|t| t.strip_suffix(">!$_"));
        return known.map_or_else(|| own.to_owned(), str::to_lowercase);
    }
    let types: Vec<_> = types(p).collect();
    let has = |name: &str| types.iter().any(|t| t == name);
    let kinds = [
        ("cell", "mobile"),
        ("iphone", "mobile"),
        ("fax", "fax"),
        ("pager", "pager"),
        ("work", "work"),
        ("home", "home"),
        ("main", "main"),
        ("other", "other"),
    ];
    let found = kinds.iter().find(|(name, _)| has(name));
    match found {
        Some((_, "fax")) if has("work") => "work fax".into(),
        Some((_, "fax")) if has("home") => "home fax".into(),
        Some((_, label)) => (*label).into(),
        None => String::new(),
    }
}

fn types(p: &Property) -> impl Iterator<Item = String> {
    let all = p.params("TYPE").flat_map(|t| t.split(','));
    all.map(|t| t.trim().to_ascii_lowercase())
}

fn preferred(p: &Property) -> bool {
    p.param("PREF").is_some_and(|v| v.trim() == "1") || types(p).any(|t| t == "pref")
}

/// Version 4 writes `tel:+31-20-1234567` and `mailto:dana@example.org`.
fn strip(value: &str) -> String {
    let value = value.trim();
    let schemes = ["tel:", "mailto:"];
    let scheme = schemes.iter().find(|s| {
        let start = value.get(..s.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(s))
    });
    scheme.map_or(value, |s| &value[s.len()..]).to_owned()
}

/// `19850412`, `1985-04-12`, `--0412`, `--04-12`, any of them with a time.
fn birthday(text: &str) -> Option<Birthday> {
    let day = text.trim().split(['T', 't', ' ']).next()?;
    let (year, rest) = match day.strip_prefix("--") {
        Some(rest) => (None, rest),
        None => (Some(day.get(..4)?.parse().ok()?), day.get(4..)?),
    };
    let digits: String = rest.chars().filter(|c| *c != '-').collect();
    let digits = digits
        .get(..4)
        .filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let (month, day) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    // Apple writes 1604 for "no year", since that was a leap year.
    let year = year.filter(|y| *y != 1604);
    jiff::civil::Date::new(year.unwrap_or(1604), month, day).ok()?;
    Some(Birthday { year, month, day })
}
