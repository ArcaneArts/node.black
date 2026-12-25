//! Which notices the system shows, and what each opens.
//!
//! Only what somebody would want to be told while they do something else. The rest is in the tray.

use crate::say::sentence;
use crate::tray::{Glance, Need, Tray};
use nbk_core::{Notice, NoticeSettings, Said, Time};
use nbk_driver::Holds;
use serde_json::Value;
use std::collections::BTreeSet;

/// More than this at once becomes a single one.
const AT_ONCE: usize = 3;

/// A notice for the system to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Show {
    /// Another one with the same ID takes its place.
    pub id: String,
    /// The first line.
    pub title: String,
    /// The second one.
    pub body: String,
    /// Where pressing it leads.
    pub opens: Opens,
    /// Goes on the list of the system without a sound and without covering anything.
    pub quiet: bool,
}

/// Where pressing a notice leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// An address in the app.
    Page(String),
    /// The window of the tray.
    Tray,
}

/// The clock on the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// Milliseconds since 1970.
    pub now: Time,
    /// Minutes since midnight, here.
    pub minutes: u16,
    /// The day of the week, here. Monday is 0.
    pub day: u8,
}

/// Whether this person wants to be left alone right now.
pub fn is_quiet(settings: &NoticeSettings, clock: Clock) -> bool {
    // Hours that end the next morning belong to the evening before.
    let yesterday = (clock.day + 6) % 7;
    let at = clock.minutes;
    let hours = settings.hours.iter().any(|hours| {
        let on = |day: u8| hours.days.iter().any(|one| *one as u8 == day);
        match hours.from < hours.to {
            true => on(clock.day) && (hours.from..hours.to).contains(&at),
            false => (on(clock.day) && at >= hours.from) || (on(yesterday) && at < hours.to),
        }
    });
    hours || settings.until.is_some_and(|until| clock.now < until)
}

/// Decides what to show, and remembers what it has shown.
#[derive(Debug, Default)]
pub struct Notices {
    told: BTreeSet<String>,
}

impl Notices {
    /// Goes on from what was shown before the app was started.
    pub fn after(told: impl IntoIterator<Item = String>) -> Self {
        let told = told.into_iter().collect();
        Self { told }
    }

    /// What was shown and is still there, to remember it.
    pub fn told(&self) -> impl Iterator<Item = &String> {
        self.told.iter()
    }

    /// A notice from the server. `looking_at` is the address in the window, if that is in front.
    /// `moment` writes a time the way this person reads it.
    pub fn from_server(
        &self,
        it: &Notice,
        settings: &NoticeSettings,
        clock: Clock,
        looking_at: Option<&str>,
        moment: &dyn Fn(Time) -> String,
    ) -> Option<Show> {
        let to = it.r#ref.as_ref().map(address);
        // They see it already.
        let sees = |to: &String| {
            looking_at.is_some_and(|at| at == to || at.starts_with(&format!("{to}/")))
        };
        if it.seen || to.as_ref().is_some_and(sees) {
            return None;
        }
        let said = filled(&it.said, moment);
        let who = it.who.as_ref().and_then(|who| who.user.as_ref());
        Some(Show {
            id: format!("server {}", it.id),
            title: it.name.clone().unwrap_or_else(|| "node.black".into()),
            body: match who {
                Some(who) => sentence(&format!("{} {said}", who.name)),
                None => sentence(&said),
            },
            opens: to.map_or(Opens::Page("/".into()), Opens::Page),
            quiet: it.quiet || is_quiet(settings, clock),
        })
    }

    /// What the tray has now that it did not have before. Each thing is told once, and again only
    /// if it was solved in between. `quiet` is asked only if there is something to tell.
    pub fn from_tray(&mut self, tray: &Tray, quiet: impl FnOnce() -> bool) -> Vec<Show> {
        let mut there: BTreeSet<String> = tray
            .needs
            .iter()
            .filter(|need| need.tells)
            .map(|need| need.id.clone())
            .collect();
        let signed_out = tray.glance == Glance::SignedOut;
        if signed_out {
            there.insert("signed out".into());
        }
        let new: Vec<&Need> = tray
            .needs
            .iter()
            .filter(|need| need.tells && !self.told.contains(&need.id))
            .collect();
        let tells_out = signed_out && !self.told.contains("signed out");
        let quiet = (tells_out || !new.is_empty()) && quiet();
        let mut show = Vec::new();
        if tells_out {
            show.push(Show {
                id: "signed out".into(),
                // Somebody may have cut this computer off, and that is another thing to hear.
                title: tray.title.clone(),
                body: tray.note.clone().unwrap_or_default(),
                opens: Opens::Page("/".into()),
                quiet,
            });
        }
        if new.len() > AT_ONCE {
            show.push(Show {
                id: "several".into(),
                title: format!("{} things need you", new.len()),
                body: format!("node.black has them {}.", crate::say::TRAY),
                opens: Opens::Tray,
                quiet,
            });
        } else {
            show.extend(new.into_iter().map(|need| Show {
                id: need.id.clone(),
                title: need.name.clone(),
                body: need.why.clone(),
                opens: Opens::Tray,
                quiet,
            }));
        }
        self.told = there;
        show
    }
}

/// A sentence with the values in their places: `moved {title} to {start}`.
pub(crate) fn filled(said: &Said, moment: &dyn Fn(Time) -> String) -> String {
    let mut out = String::new();
    let mut rest = said.text.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        out.push_str(&match said.values.get(name) {
            Some(Value::String(text)) => text.clone(),
            Some(value) => match value.as_i64() {
                Some(at) if said.holds.get(name) == Some(&Holds::Time) => moment(at),
                _ if value.is_null() => name.to_owned(),
                _ => value.to_string(),
            },
            None => name.to_owned(),
        });
        rest = after;
    }
    out + rest
}

/// The address of a ref in the app, as `toRef` in `packages/app` writes it.
fn address(to: &nbk_core::Ref) -> String {
    let text = to.to_string();
    let text = text.strip_prefix("node:").unwrap_or(&text);
    format!("/node/{}", text.replacen('#', "%23", 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scene, StandIn, tray};
    use nbk_core::{Day, QuietHours};

    fn moment(at: Time) -> String {
        format!("{at} o'clock")
    }
    fn at(minutes: u16) -> Clock {
        Clock {
            now: 1_000,
            minutes,
            day: 0,
        }
    }
    fn every_day((from, to): (u16, u16)) -> QuietHours {
        use Day::*;
        QuietHours {
            days: vec![
                Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, Sunday,
            ],
            from,
            to,
        }
    }
    fn settings(hours: Option<(u16, u16)>, until: Option<Time>) -> NoticeSettings {
        NoticeSettings {
            hours: hours.into_iter().map(every_day).collect(),
            zone: "UTC".into(),
            until,
            nodes: vec![],
        }
    }
    fn notice(to: &str) -> Notice {
        serde_json::from_value(serde_json::json!({
            "id": "n1", "ref": to, "name": "Launch brief", "what": "mentioned", "at": 0, "times": 1, "seen": false, "quiet": false,
            "who": { "user": { "id": "dana", "name": "Dana", "avatar": false }, "through": null, "really": null },
            "said": { "id": "mentioned", "text": "mentioned you at {start} in {title}{gone}", "holds": { "start": "time" },
                "values": { "start": 5, "title": "Ropes" } },
        }))
        .unwrap()
    }

    #[test]
    fn hours_can_go_over_midnight() {
        let night = settings(Some((22 * 60, 7 * 60)), None);
        for (minutes, quiet) in [
            (23 * 60, true),
            (0, true),
            (6 * 60 + 59, true),
            (7 * 60, false),
            (12 * 60, false),
        ] {
            assert_eq!(is_quiet(&night, at(minutes)), quiet, "{minutes}");
        }
        let lunch = settings(Some((12 * 60, 13 * 60)), None);
        assert!(is_quiet(&lunch, at(12 * 60)) && !is_quiet(&lunch, at(13 * 60)));
        assert!(is_quiet(&settings(None, Some(1_001)), at(0)));
        // Friday night goes on into Saturday morning, and no other day is meant.
        let mut friday = night;
        friday.hours[0].days = vec![Day::Friday];
        let on = |day: u8, minutes: u16| Clock { day, ..at(minutes) };
        assert!(is_quiet(&friday, on(4, 23 * 60)) && is_quiet(&friday, on(5, 60)));
        assert!(!is_quiet(&friday, on(4, 60)) && !is_quiet(&friday, on(5, 23 * 60)));
        assert!(!is_quiet(&settings(None, Some(1_000)), at(0)));
    }

    #[test]
    fn a_notice_opens_what_it_is_about() {
        let none = settings(None, None);
        let event = notice("node:k29x#event/ev1");
        let show = Notices::default()
            .from_server(&event, &none, at(0), None, &moment)
            .unwrap();
        assert_eq!(show.title, "Launch brief");
        assert_eq!(show.body, "Dana mentioned you at 5 o'clock in Ropesgone.");
        assert_eq!(show.opens, Opens::Page("/node/k29x%23event/ev1".into()));
        assert!(!show.quiet);
    }

    #[test]
    fn what_somebody_looks_at_is_not_told() {
        let none = settings(None, None);
        let look = |page| {
            Notices::default().from_server(&notice("node:k29x"), &none, at(0), Some(page), &moment)
        };
        assert_eq!(look("/node/k29x"), None);
        assert_eq!(look("/node/k29x/src/main.rs"), None);
        assert!(look("/node/k29xy").is_some());
    }

    #[test]
    fn everything_is_told_once_until_it_is_solved() {
        let stuck = tray(&StandIn::new(Scene::Stuck).now(), None, None);
        let fine = tray(&StandIn::new(Scene::InStep).now(), None, None);
        let mut notices = Notices::default();
        assert!(!notices.from_tray(&stuck, || false).is_empty());
        assert_eq!(notices.from_tray(&stuck, || false), []);
        // Also after a restart.
        let mut again = Notices::after(notices.told().cloned().collect::<Vec<_>>());
        assert_eq!(again.from_tray(&stuck, || false), []);
        assert_eq!(again.from_tray(&fine, || false), []);
        assert!(
            !again
                .from_tray(&stuck, || true)
                .iter()
                .any(|show| !show.quiet)
        );
    }

    #[test]
    fn many_at_once_are_one() {
        let mut crowd = tray(&StandIn::new(Scene::Stuck).now(), None, None);
        let one = crowd.needs.iter().find(|need| need.tells).cloned().unwrap();
        crowd.needs = (0..9)
            .map(|n| Need {
                id: format!("n{n}"),
                ..one.clone()
            })
            .collect();
        let shown = Notices::default().from_tray(&crowd, || false);
        assert_eq!(shown.len(), 1);
        assert_eq!(
            (shown[0].title.as_str(), &shown[0].opens),
            ("9 things need you", &Opens::Tray)
        );
    }
}
