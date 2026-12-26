//! Notices from the server, as notices of the phone.
//!
//! Nobody outside can wake a phone without Apple or Google in between. So the phone asks, whenever
//! it lets us work. What push would take is in `docs/NEEDS-YOU.md`.

use crate::{
    clock,
    line::{Fail, Reply, Server},
};
use nbk_core::{Entry, Notice, NoticeSettings};
use nbk_desktop::{Clock, Notices, Opens, is_quiet};
use serde_json::{Map, json};
use std::{fs, path::Path};

/// More than this at once becomes a single one.
const AT_ONCE: usize = 3;
/// What an app for one job tells about, by the kind of node it happened in. The main app tells about
/// the rest, and about these as well if that app is not on the phone.
const APPS: &[(&str, &[&str])] = &[
    ("calendar", &["calendar"]),
    ("chat", &["channel", "direct"]),
    ("code", &["repository"]),
    ("mail", &["inbox"]),
    ("notes", &["note"]),
    ("tables", &["table"]),
    ("vaults", &["vault"]),
];
const FILE: &str = "told.json";
/// How far ahead the phone keeps reminders, in days. Whoever does not open the app for longer than
/// that, and whose phone never lets it look, hears nothing after it.
const DAYS: i64 = 14;
/// How many it keeps. An iPhone takes 64.
const REMINDERS: usize = 60;
/// A notice of the server and a reminder of ours are the same if they are this close, in
/// milliseconds. The server is later if it was off for a while.
const SAME: i64 = 3 * 60_000;

/// What the phone is to do. `Work.kt` and `Work.swift` read it.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub(crate) struct News {
    /// Show these now.
    pub(crate) tell: Vec<Tell>,
    /// These are all the reminders from now on. Nothing if nobody could say, and then the ones the
    /// phone has stay.
    pub(crate) remind: Option<Vec<Remind>>,
    /// The number on the icon of an app for one job: its notices that nobody has seen. Nothing for
    /// the main app, or if nobody could say.
    pub(crate) count: Option<usize>,
}

/// A notice at a moment, shown by the phone itself, also without a connection.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Remind {
    id: String,
    at: i64,
    title: String,
    body: String,
    link: String,
}

/// A notice for the phone to show. `Reminders.kt` and `Notices.swift` read it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Tell {
    id: String,
    title: String,
    body: String,
    link: String,
    /// Without a sound, and without covering anything.
    quiet: bool,
    /// When it happened.
    #[serde(skip)]
    at: i64,
}

/// Which app this is, and which others are on the phone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Whose<'a> {
    pub(crate) app: &'a str,
    pub(crate) others: &'a [String],
}

impl Whose<'_> {
    /// The kinds of node that an app for one job is about.
    fn kinds(&self) -> Option<&'static [&'static str]> {
        let mine = APPS.iter().find(|(app, _)| *app == self.app);
        mine.map(|(_, kinds)| *kinds)
    }

    /// Whether this app is the one that tells about something in a node of this kind.
    fn tells(&self, kind: Option<&str>) -> bool {
        let of = kind.and_then(|kind| APPS.iter().find(|(_, kinds)| kinds.contains(&kind)));
        match of {
            Some((app, _)) if self.app == "main" => !self.others.iter().any(|other| other == app),
            Some((app, _)) => *app == self.app,
            None => self.app == "main",
        }
    }
}

/// Asks for all of it.
pub(crate) async fn all(server: &Server, folder: &Path, whose: Whose<'_>) -> News {
    let remind = match whose.tells(Some("calendar")) {
        true => ahead(server).await.ok(),
        false => Some(Vec::new()),
    };
    let kept = remind.as_deref().unwrap_or_default();
    let (mut tell, count) = look(server, folder, whose).await.unwrap_or_default();
    // The phone has shown these by itself, at the right moment.
    tell.retain(|it| !kept.iter().any(|mine| mine.is(it)));
    News {
        tell,
        remind,
        count,
    }
}

/// What the calendars of this person will remind them of. Anything with events can say so.
async fn ahead(server: &Server) -> Reply<Vec<Remind>> {
    #[derive(serde::Deserialize)]
    struct Found {
        items: Vec<Entry>,
    }
    #[derive(serde::Deserialize)]
    struct Said {
        reminders: Vec<Reminder>,
    }
    #[derive(serde::Deserialize)]
    struct Reminder {
        id: String,
        at: i64,
        title: String,
        #[serde(default)]
        body: String,
        about: String,
    }
    let ask = Map::from_iter([
        ("shape".into(), "events".into()),
        ("limit".into(), 200.into()),
    ]);
    let found = server.run("find", &ask).await?;
    let Found { items } = serde_json::from_value(found).map_err(Fail::here)?;
    // From a little before now, so that what the server is about to tell can be recognized.
    let now = jiff::Timestamp::now();
    let from = now - jiff::SignedDuration::from_mins(10);
    let to = now + jiff::SignedDuration::from_hours(24 * DAYS);
    let zone = jiff::tz::TimeZone::system();
    let mut out = Vec::new();
    for node in items {
        let input = json!({
            "from": from.to_string(), "to": to.to_string(),
            "zone": zone.iana_name().unwrap_or("UTC"), "limit": REMINDERS
        });
        let ask = json!({"ref": node.r#ref, "action": "reminders", "input": input});
        let Some(ask) = ask.as_object() else { continue };
        let said = match server.run("call", ask).await {
            Ok(said) => said["reply"].clone(),
            Err(e @ Fail::Unreachable(_)) => return Err(e),
            // Something with dates that has no reminders.
            Err(Fail::Said(_)) => continue,
        };
        let Ok(Said { reminders }) = serde_json::from_value(said) else {
            continue;
        };
        let node = node.r#ref.to_string();
        out.extend(reminders.into_iter().map(|it| Remind {
            id: format!("{node} {}", it.id),
            at: it.at,
            title: it.title,
            body: it.body,
            link: address(&format!("{node}{}", it.about)),
        }));
    }
    out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    out.truncate(REMINDERS);
    Ok(out)
}

/// The address of a ref in the app, as `toRef` in `packages/app` writes it.
fn address(to: &str) -> String {
    let to = to.strip_prefix("node:").unwrap_or(to);
    format!("/node/{}", to.replacen('#', "%23", 1))
}

impl Remind {
    /// Whether a notice of the server says the same.
    fn is(&self, it: &Tell) -> bool {
        it.link == self.link && (0..=SAME).contains(&(it.at - self.at))
    }
}

/// Asks the server what is new since the last time.
async fn look(
    server: &Server,
    folder: &Path,
    whose: Whose<'_>,
) -> Reply<(Vec<Tell>, Option<usize>)> {
    #[derive(serde::Deserialize)]
    struct Page {
        items: Vec<Notice>,
    }
    let mut ask = Map::from_iter([("unseen".into(), true.into()), ("limit".into(), 100.into())]);
    let kinds = whose.kinds();
    if let Some(kinds) = kinds {
        ask.insert("kinds".into(), json!(kinds));
    }
    let page = server.run("notices", &ask).await?;
    let Page { items } = serde_json::from_value(page).map_err(Fail::here)?;
    let count = kinds.map(|_| items.len());
    let file = folder.join(FILE);
    let last: Option<i64> = fs::read(&file)
        .ok()
        .and_then(|it| serde_json::from_slice(&it).ok());
    let newest = items.iter().map(|it| it.at).max();
    // Somebody just signed in. What has been waiting there for weeks is in the app, and no news.
    let Some(last) = last else {
        keep(&file, newest.unwrap_or(0))?;
        return Ok((Vec::new(), count));
    };
    let new = items.into_iter().filter(|it| it.at > last);
    let new: Vec<_> = new.filter(|it| whose.tells(it.kind.as_deref())).collect();
    let show = if new.is_empty() {
        Vec::new()
    } else {
        let settings = server.run("get_notice_settings", &Map::new()).await?;
        let settings = serde_json::from_value(settings).map_err(Fail::here)?;
        in_words(&new, &settings, clock::now())
    };
    if let Some(newest) = newest.filter(|at| *at > last) {
        keep(&file, newest)?;
    }
    Ok((show, count))
}

/// Whoever signs in next starts from there.
pub(crate) fn forget(folder: &Path) {
    let _ = fs::remove_file(folder.join(FILE));
}

fn keep(file: &Path, last: i64) -> Reply<()> {
    fs::write(file, last.to_string()).map_err(Fail::here)
}

fn in_words(new: &[Notice], settings: &NoticeSettings, clock: Clock) -> Vec<Tell> {
    if new.len() > AT_ONCE {
        return vec![Tell {
            id: "server several".into(),
            title: format!("{} new notices", new.len()),
            body: String::new(),
            link: "/notices".into(),
            quiet: is_quiet(settings, clock),
            at: clock.now,
        }];
    }
    let words = Notices::default();
    new.iter()
        .filter_map(|it| {
            let show = words.from_server(it, settings, clock, None, &clock::moment)?;
            Some((it.at, show))
        })
        .map(|(at, show)| Tell {
            at,
            id: show.id,
            title: show.title,
            body: show.body,
            link: match show.opens {
                Opens::Page(to) => to,
                Opens::Tray => "/".into(),
            },
            quiet: show.quiet,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whose<'a>(app: &'a str, others: &'a [String]) -> Whose<'a> {
        Whose { app, others }
    }

    #[test]
    fn everything_is_told_by_exactly_one_app() {
        let both = ["calendar".to_owned(), "main".to_owned()];
        for kind in [Some("calendar"), Some("direct"), Some("folder"), None] {
            let main = whose("main", &both).tells(kind);
            let calendar = whose("calendar", &both).tells(kind);
            assert!(main != calendar, "{kind:?}");
        }
        assert!(whose("main", &[]).tells(Some("calendar")));
        assert!(!whose("notes", &[]).tells(Some("calendar")));
    }

    #[test]
    fn the_phone_does_not_say_twice_what_it_said_itself() {
        let mine = Remind {
            id: "node:k29x ev1/10".into(),
            at: 60_000,
            title: "Lunch".into(),
            body: String::new(),
            link: address("node:k29x#event/ev1"),
        };
        let theirs = |link: &str, at: i64| Tell {
            id: "server 1".into(),
            title: "Harbor".into(),
            body: "Lunch is about to begin.".into(),
            link: link.into(),
            quiet: false,
            at,
        };
        assert!(mine.is(&theirs("/node/k29x%23event/ev1", 61_000)));
        assert!(!mine.is(&theirs("/node/k29x%23event/ev2", 61_000)));
        // An hour later somebody mentioned them in the same event.
        assert!(!mine.is(&theirs("/node/k29x%23event/ev1", 3_660_000)));
    }

    fn notice(id: &str) -> Notice {
        serde_json::from_value(json!({
            "id": id, "who": null, "ref": "node:k29x#event/ev1", "name": "Harbor", "kind": "calendar", "what": "mentioned",
            "said": {"id": "begins", "text": "{title} is about to begin", "values": {"title": "Lunch"}, "holds": {}},
            "file": null, "at": 5, "times": 1, "seen": false, "quiet": false
        }))
        .unwrap()
    }

    #[test]
    fn a_few_are_told_one_by_one_and_many_at_once() {
        let settings =
            serde_json::from_value(json!({"hours": [], "zone": "UTC", "until": null, "nodes": []}));
        let settings: NoticeSettings = settings.unwrap();
        let clock = Clock {
            now: 10,
            minutes: 600,
            day: 0,
        };
        let one = in_words(&[notice("a")], &settings, clock);
        assert_eq!(one[0].title, "Harbor");
        assert_eq!(one[0].body, "Lunch is about to begin.");
        assert_eq!(one[0].link, "/node/k29x%23event/ev1");
        assert!(!one[0].quiet);
        let many = ["a", "b", "c", "d"].map(notice);
        let many = in_words(
            &many,
            &NoticeSettings {
                until: Some(20),
                ..settings
            },
            clock,
        );
        assert_eq!(many.len(), 1);
        assert_eq!(many[0].title, "4 new notices");
        assert!(many[0].quiet);
    }
}
