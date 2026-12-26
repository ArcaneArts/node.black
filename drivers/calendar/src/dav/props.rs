//! What a client can ask about a place: its name, its version, what may be done
//! there.

use super::place::{Place, to_name};
use super::save;
use super::xml::{APPLE, CALDAV, DAV, Name, SERVER, Writer, c, child, d, is, name, name_of, read};
use super::{Calendar, Someone};
use crate::ics::Sheet;
use nbk_driver::{Level, Result};

/// The colors that people choose from, each with its hue and its saturation, and the way
/// Apple writes the one closest to it. The screens have the same ones in `colors.ts`.
const SHADES: [((u16, u8), &str); 8] = [
    ((24, 82), "#FF3B30FF"),
    ((48, 90), "#FF9500FF"),
    ((84, 100), "#FFCC00FF"),
    ((145, 88), "#34C759FF"),
    ((180, 100), "#30B0C7FF"),
    ((255, 88), "#007AFFFF"),
    ((292, 78), "#AF52DEFF"),
    ((356, 76), "#FF2D55FF"),
];
/// Less than this is a gray for whoever looks at it.
const HARDLY: u8 = 12;

/// The one of ours that looks most like another color.
pub fn nearest(text: &str) -> Option<(u16, u8)> {
    let parts = |text: &str| {
        let digits = text.trim().strip_prefix('#')?;
        let one = |at: usize| i64::from_str_radix(digits.get(at..at + 2)?, 16).ok();
        Some([one(0)?, one(2)?, one(4)?])
    };
    let wanted = parts(text)?;
    let far = |shade: &str| {
        parts(shade).map(|all| {
            all.iter()
                .zip(wanted)
                .map(|(a, b)| (a - b).pow(2))
                .sum::<i64>()
        })
    };
    let near = SHADES.iter().min_by_key(|(_, shade)| far(shade))?;
    Some(near.0)
}

/// The other way round, by the hue. Apps know their own few colors.
fn as_apple((hue, saturation): (u16, u8)) -> &'static str {
    if saturation < HARDLY {
        return "#8E8E93FF";
    }
    let far = |one: u16| {
        let far = one.abs_diff(hue);
        far.min(360_u16.saturating_sub(far))
    };
    let near = SHADES.iter().min_by_key(|((one, _), _)| far(*one));
    near.map_or(SHADES[0].1, |(_, shade)| shade)
}

/// What a request wants to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// Everything usual.
    All,
    /// Only what there is, by name.
    Names,
    These(Vec<Name>),
}

impl Wanted {
    pub fn read(body: &str) -> Result<Self> {
        if body.trim().is_empty() {
            return Ok(Self::All);
        }
        Ok(Self::of(read(body)?.root_element()))
    }

    /// From the element that has the `prop` in it.
    pub fn of(node: roxmltree::Node<'_, '_>) -> Self {
        if let Some(prop) = child(node, DAV, "prop") {
            return Self::These(
                prop.children()
                    .filter(|n| n.is_element())
                    .map(name_of)
                    .collect(),
            );
        }
        if child(node, DAV, "propname").is_some() {
            Self::Names
        } else {
            Self::All
        }
    }

    /// Whether the events themselves are wanted, and not only their versions.
    pub fn wants_text(&self) -> bool {
        matches!(self, Self::These(all) if all.contains(&c("calendar-data")) || all.contains(&d("getcontentlength")))
    }
}

/// What a client wants to set: names with their new texts.
pub fn given(body: &str) -> Result<Vec<(Name, String)>> {
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let file = read(body)?;
    let sets = file
        .root_element()
        .children()
        .filter(|n| is(*n, DAV, "set") || is(*n, DAV, "remove"));
    let all = sets
        .filter_map(|set| child(set, DAV, "prop"))
        .flat_map(|prop| prop.children());
    let text = |n: roxmltree::Node<'_, '_>| n.text().unwrap_or_default().to_owned();
    Ok(all
        .filter(|n| n.is_element())
        .map(|n| (name_of(n), text(n)))
        .collect())
}

/// A place, with everything that was looked up about it.
#[derive(Debug, Clone)]
pub struct Here {
    pub place: Place,
    calendar: Option<(Calendar, String, bool)>,
    version: Option<String>,
    text: Option<String>,
    /// Whether nothing here can be changed.
    fixed: bool,
}

pub fn status(code: u16) -> &'static str {
    match code {
        200 => "HTTP/1.1 200 OK",
        403 => "HTTP/1.1 403 Forbidden",
        _ => "HTTP/1.1 404 Not Found",
    }
}

const EVERYWHERE: [(&str, &str); 7] = [
    (DAV, "resourcetype"),
    (DAV, "displayname"),
    (DAV, "current-user-principal"),
    (DAV, "current-user-privilege-set"),
    (DAV, "owner"),
    (DAV, "principal-collection-set"),
    (DAV, "supported-report-set"),
];

impl Here {
    pub fn at(place: Place) -> Self {
        Self {
            place,
            calendar: None,
            version: None,
            text: None,
            fixed: false,
        }
    }
    pub fn calendar(calendar: Calendar, follows: bool) -> Self {
        let place = Place::Calendar(calendar.id.clone());
        Self {
            calendar: Some((calendar, follows)),
            ..Self::at(place)
        }
    }
    pub fn version(calendar: &str, event: &str, version: &str) -> Self {
        let place = Place::Event(calendar.to_owned(), to_name(event));
        Self {
            version: Some(version.to_owned()),
            ..Self::at(place)
        }
    }
    pub fn event(calendar: &str, event: &str, sheet: &Sheet) -> Self {
        let text = crate::ics::write(sheet, None);
        Self {
            text: Some(text),
            ..Self::version(calendar, event, &save::version(sheet))
        }
    }
    /// The same, for somebody who may or may not change it.
    pub fn changeable(mut self, may: bool) -> Self {
        self.fixed = !may;
        self
    }
    /// The same with only a part of it, such as the times in one month.
    pub fn with_text(mut self, text: String) -> Self {
        self.text = Some(text);
        self
    }

    fn names(&self) -> Vec<Name> {
        let mut all = EVERYWHERE.to_vec();
        match self.place {
            Place::Root | Place::Home => {}
            Place::Principal => all.extend([
                (DAV, "principal-URL"),
                (CALDAV, "calendar-home-set"),
                (CALDAV, "calendar-user-address-set"),
            ]),
            Place::Calendar(_) => all.extend([
                (DAV, "sync-token"),
                (SERVER, "getctag"),
                (APPLE, "calendar-color"),
                (CALDAV, "supported-calendar-component-set"),
                (CALDAV, "supported-calendar-data"),
                (CALDAV, "max-resource-size"),
            ]),
            Place::Event(..) => all.extend([(DAV, "getetag"), (DAV, "getcontenttype")]),
        }
        all.into_iter()
            .map(|(space, tag)| name(space, tag))
            .collect()
    }

    /// Writes what was asked, and says what is not here.
    pub fn write(&self, out: &mut Writer, base: &str, me: &Someone, wanted: &Wanted, brief: bool) {
        let names = match wanted {
            Wanted::These(names) => names.clone(),
            Wanted::All | Wanted::Names => self.names(),
        };
        let known = |name: &Name| self.knows(name);
        let (here, missing): (Vec<Name>, Vec<Name>) = names.into_iter().partition(known);
        out.open(&d("response"));
        out.text(&d("href"), &self.place.href(base));
        // Something has to be there, or it is no answer.
        if !here.is_empty() || missing.is_empty() || brief {
            out.inside(&d("propstat"), |out| {
                out.inside(&d("prop"), |out| {
                    for name in &here {
                        match wanted {
                            Wanted::Names => out.empty(name),
                            _ => self.value(out, base, me, name),
                        }
                    }
                });
                out.text(&d("status"), status(200));
            });
        }
        if !missing.is_empty() && !brief {
            out.inside(&d("propstat"), |out| {
                out.inside(&d("prop"), |out| {
                    missing.iter().for_each(|name| out.empty(name))
                });
                out.text(&d("status"), status(404));
            });
        }
        out.close(&d("response"));
    }

    fn knows(&self, wanted: &Name) -> bool {
        let color = self
            .calendar
            .as_ref()
            .is_some_and(|(calendar, _)| calendar.color.is_some());
        match (wanted.0.as_str(), wanted.1.as_str()) {
            (APPLE, "calendar-color") => color,
            (CALDAV, "calendar-data") | (DAV, "getcontentlength") => self.text.is_some(),
            (DAV, "displayname") => !matches!(self.place, Place::Event(..)),
            _ => self.names().contains(wanted),
        }
    }

    pub fn may_write(&self) -> bool {
        let calendar = self.calendar.as_ref();
        let may = calendar.is_none_or(|(c, follows)| c.level >= Level::Write && !follows);
        may && !self.fixed
    }

    fn value(&self, out: &mut Writer, base: &str, me: &Someone, wanted: &Name) {
        let href = |out: &mut Writer, place: Place| out.text(&d("href"), &place.href(base));
        match (wanted.0.as_str(), wanted.1.as_str()) {
            (DAV, "resourcetype") => out.inside(wanted, |out| match self.place {
                Place::Principal => out.empty(&d("principal")),
                Place::Calendar(_) => {
                    out.empty(&d("collection"));
                    out.empty(&c("calendar"));
                }
                Place::Event(..) => {}
                Place::Root | Place::Home => out.empty(&d("collection")),
            }),
            (DAV, "displayname") => {
                let calendar = self.calendar.as_ref().map(|(c, _)| c.name.as_str());
                out.text(wanted, calendar.unwrap_or(&me.name));
            }
            (DAV, "current-user-principal" | "owner" | "principal-URL") => {
                out.inside(wanted, |out| href(out, Place::Principal));
            }
            (DAV, "principal-collection-set") => out.inside(wanted, |out| href(out, Place::Root)),
            (CALDAV, "calendar-home-set") => out.inside(wanted, |out| href(out, Place::Home)),
            (CALDAV, "calendar-user-address-set") => out.inside(wanted, |out| {
                if !me.email.is_empty() {
                    out.text(&d("href"), &format!("mailto:{}", me.email));
                }
                out.text(&d("href"), &format!("urn:nbk:user:{}", me.id));
            }),
            (DAV, "current-user-privilege-set") => out.inside(wanted, |out| {
                let mut all = vec![
                    d("read"),
                    d("read-current-user-privilege-set"),
                    c("read-free-busy"),
                ];
                if self.may_write() {
                    all.extend(
                        [
                            "write",
                            "write-content",
                            "write-properties",
                            "bind",
                            "unbind",
                        ]
                        .map(d),
                    );
                }
                for one in all {
                    out.inside(&d("privilege"), |out| out.empty(&one));
                }
            }),
            (DAV, "supported-report-set") => out.inside(wanted, |out| {
                let all = match self.place {
                    Place::Calendar(_) => vec![
                        c("calendar-query"),
                        c("calendar-multiget"),
                        c("free-busy-query"),
                        d("sync-collection"),
                    ],
                    _ => vec![],
                };
                for one in all {
                    out.inside(&d("supported-report"), |out| {
                        out.inside(&d("report"), |out| out.empty(&one))
                    });
                }
            }),
            (DAV, "sync-token") => out.text(wanted, &token(self.revision())),
            (SERVER, "getctag") => out.text(wanted, &self.revision().to_string()),
            (DAV, "getetag") => out.text(wanted, self.version.as_deref().unwrap_or_default()),
            (DAV, "getcontenttype") => {
                out.text(wanted, "text/calendar; charset=utf-8; component=vevent")
            }
            (DAV, "getcontentlength") => {
                let long = self.text.as_ref().map_or(0, String::len);
                out.text(wanted, &long.to_string());
            }
            (CALDAV, "calendar-data") => out.text(wanted, self.text.as_deref().unwrap_or_default()),
            (CALDAV, "supported-calendar-component-set") => {
                out.inside(wanted, |out| out.with(&c("comp"), &[("name", "VEVENT")]));
            }
            (CALDAV, "supported-calendar-data") => out.inside(wanted, |out| {
                out.with(
                    &c("calendar-data"),
                    &[("content-type", "text/calendar"), ("version", "2.0")],
                );
            }),
            (CALDAV, "max-resource-size") => out.text(wanted, &super::LARGEST.to_string()),
            (APPLE, "calendar-color") => {
                let color = self
                    .calendar
                    .as_ref()
                    .and_then(|(calendar, _)| calendar.color);
                out.text(wanted, color.map_or(SHADES[0].1, as_apple));
            }
            _ => out.empty(wanted),
        }
    }

    fn revision(&self) -> i64 {
        self.calendar
            .as_ref()
            .map_or(0, |(calendar, _)| calendar.revision)
    }
}

/// Where a client was when it last looked.
pub fn token(revision: i64) -> String {
    format!("urn:nbk:sync:{revision}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_there_and_back() {
        for (color, shade) in SHADES {
            assert_eq!(nearest(shade), Some(color));
            assert_eq!(as_apple(color), shade);
        }
        // Whatever else somebody chose is shown as the one next to it.
        assert_eq!(as_apple((359, 100)), "#FF2D55FF");
        assert_eq!(as_apple((7, 100)), as_apple((356, 76)));
        assert_eq!(as_apple((200, 5)), "#8E8E93FF");
        assert_eq!(
            (nearest("#1D9BF6"), nearest("blue"), nearest("#é")),
            (Some((255, 88)), None, None)
        );
    }
}
