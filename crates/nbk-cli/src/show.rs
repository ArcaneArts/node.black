//! Answers, for somebody at a terminal. What comes from a server can have signs in
//! it that move the cursor or change what was printed before, so nothing is
//! printed as it is.

use crate::acts::level;
use nbk_core::{Access, Description, Entry, Hit, Job, Operation, Time, Who};
use nbk_driver::{ActionDef, FieldDef, Holds, Undo};
use serde_json::Value;

/// A text without anything that a terminal would obey.
pub fn plain(text: &str) -> String {
    let safe = |c: char| match c {
        '\n' | '\t' => c,
        c if c.is_control() => '\u{fffd}',
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '\u{fffd}',
        c => c,
    };
    text.chars().map(safe).collect()
}

/// A moment, the way somebody types it: with its distance to UTC, or as it is on
/// this computer.
pub fn moment(text: &str) -> Option<Time> {
    if let Ok(time) = text.parse::<jiff::Timestamp>() {
        return Some(time.as_millisecond());
    }
    let here: jiff::civil::DateTime = text.parse().ok()?;
    let zoned = here.to_zoned_datetime(jiff::tz::TimeZone::system()).ok()?;
    Some(zoned.timestamp().as_millisecond())
}

/// The end of something, for `--until`: a moment, or a day with all of it.
pub fn end(text: &str) -> Option<Time> {
    if let Some(moment) = moment(text).filter(|_| text.contains(':')) {
        return Some(moment);
    }
    let today = jiff::ZonedDateTime::now().date();
    let day = match text.parse::<jiff::civil::Date>() {
        Ok(day) => day,
        // The next day of that name. On a Friday, friday is today.
        Err(_) => {
            let names = [
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
                "sunday",
            ];
            let text = text.to_lowercase();
            let wanted = names.iter().position(|name| *name == text)?;
            let now = today.weekday().to_monday_zero_offset();
            let days = (wanted as i64 - i64::from(now)).rem_euclid(7);
            today.checked_add(jiff::Span::new().days(days)).ok()?
        }
    };
    let next = day.tomorrow().ok()?.at(0, 0, 0, 0);
    moment(&next.to_string())
}

fn time(at: Time) -> String {
    let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default();
    let here = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    here.strftime("%Y-%m-%d %H:%M").to_string()
}

pub fn size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if size < 1000.0 {
            return match unit {
                "B" => format!("{bytes} B"),
                _ => format!("{size:.1} {unit}"),
            };
        }
        size /= 1000.0;
    }
    format!("{size:.1} TB")
}

fn who(who: &Who) -> String {
    let name = |one: &Option<_>, of: fn(&nbk_core::UserName) -> &str| {
        one.as_ref().map(|one| plain(of(one)))
    };
    let user = name(&who.user, |one| &one.name).unwrap_or_default();
    let through = who.through.as_ref().map(|one| plain(&one.name));
    match (name(&who.really, |one| &one.name), through) {
        (Some(really), _) => format!("{really}, as {user}"),
        (None, Some(through)) => format!("{user}, through {through}"),
        (None, None) => user,
    }
}

/// Columns, each as wide as what is in it. The last one takes what it needs.
fn table(rows: &[Vec<String>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
    let width = |at: usize| {
        let all = rows.iter().filter_map(|row| row.get(at));
        all.map(|cell| cell.chars().count()).max().unwrap_or(0)
    };
    let widths: Vec<usize> = (0..columns).map(width).collect();
    let line = |row: &Vec<String>| {
        let cells = row.iter().zip(&widths);
        let cells = cells.map(|(cell, width)| {
            let gap = width.saturating_sub(cell.chars().count());
            format!("{cell}{}", " ".repeat(gap))
        });
        cells.collect::<Vec<_>>().join("  ").trim_end().to_owned()
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

pub fn entries(all: &[Entry]) -> String {
    let rows = all.iter().map(|one| {
        let end = if one.holds_nodes { "/" } else { "" };
        vec![
            plain(&one.name) + end,
            match one.level {
                None => "closed".into(),
                Some(_) => plain(&one.kind),
            },
            one.bytes.map(size).unwrap_or_default(),
            one.changed.map(time).unwrap_or_default(),
            one.changed_by.as_ref().map(who).unwrap_or_default(),
        ]
    });
    table(&rows.collect::<Vec<_>>())
}

/// Jobs, one in each line.
pub fn jobs(all: &[Job]) -> String {
    if all.is_empty() {
        return "There are none.".into();
    }
    let rows = all.iter().map(|job| {
        let on = job.turns.last().and_then(|turn| turn.computer.as_ref());
        vec![
            job.id.clone(),
            crate::job::word(job).to_owned(),
            time(job.asked),
            who(&job.who),
            on.map(|on| plain(&on.name)).unwrap_or_default(),
            plain(&job.title),
        ]
    });
    table(&rows.collect::<Vec<_>>())
}

/// Everything about one job.
pub fn job(job: &Job) -> String {
    let mut rows = vec![
        vec!["job".to_owned(), job.id.clone()],
        vec!["title".into(), plain(&job.title)],
        vec!["state".into(), crate::job::word(job).into()],
        vec!["for".into(), who(&job.who)],
        vec!["started".into(), time(job.asked)],
    ];
    let mut add = |name: &str, value: Option<String>| {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            rows.push(vec![name.into(), plain(&value)]);
        }
    };
    add("why", job.why.clone());
    add("next try", job.due.map(time));
    add("image", job.image.clone());
    add("script", job.run.clone());
    add("program", Some(job.args.join(" ")));
    add("tags", Some(job.tags.join(", ")));
    add("only on", job.computer.as_ref().map(|on| on.name.clone()));
    add("secrets", Some(job.secrets.join(", ")));
    let left: Vec<_> = job.left.iter().map(ToString::to_string).collect();
    add("left", Some(left.join(", ")));
    for turn in &job.turns {
        let on = turn.computer.as_ref();
        let on = on.map_or("a computer you cannot see".to_owned(), |on| on.name.clone());
        let how = match (turn.code, &turn.why, turn.ended) {
            (_, Some(why), _) => why.clone(),
            (Some(code), None, _) => format!("ended with {code}"),
            (None, None, None) => "running".into(),
            (None, None, Some(_)) => "nobody knows how it ended".into(),
        };
        let name = if turn.refused { "refused" } else { "try" };
        let line = format!("{name} {}, {}, {on}: {how}", turn.turn, time(turn.began));
        rows.push(vec![String::new(), plain(&line)]);
    }
    table(&rows)
}

pub fn hits(all: &[Hit]) -> String {
    let one = |hit: &Hit| {
        let above = hit.entry.above.iter().skip(1).map(|one| plain(&one.name));
        let mut place: Vec<String> = above.collect();
        place.push(plain(&hit.entry.name));
        let mut out = format!("/{}", place.join("/"));
        if hit.title != hit.entry.name {
            out.push_str(&format!("  {}", plain(&hit.title)));
        }
        if !hit.text.is_empty() {
            out.push_str(&format!("\n    {}", plain(&hit.text)));
        }
        out
    };
    match all.is_empty() {
        true => "Nothing was found".into(),
        false => all.iter().map(one).collect::<Vec<_>>().join("\n"),
    }
}

pub fn access(access: &Access) -> String {
    let people = access.users.iter().map(|has| {
        let mut row = vec![plain(&has.user.name), level(Some(has.level)).to_owned()];
        let until = has.here.as_ref().and_then(|share| share.until);
        row.extend(until.map(|until| format!("until {}", time(until))));
        row
    });
    let people = table(&people.collect::<Vec<_>>());
    let links = access.links.iter().map(|link| {
        let mut about = format!(
            "a link by {}, to {}",
            plain(&link.by.name),
            link.to
                .as_ref()
                .map_or("a folder above".into(), |to| plain(&to.name))
        );
        if let Some(until) = link.until {
            about.push_str(&format!(", until {}", time(until)));
        }
        vec![
            plain(&link.name),
            about,
            format!("--end {}", plain(&link.id)),
        ]
    });
    let links = links.collect::<Vec<_>>();
    match links.is_empty() {
        true => people,
        false => format!(
            "{people}\n\nAnybody who has one of these can look:\n{}",
            table(&links)
        ),
    }
}

/// A list to choose from, each once. A driver may take the name of a choice as
/// well as its ID, and either will do.
fn choices(all: &[String]) -> String {
    let same = |one: &str| one.to_lowercase().replace(['_', '-'], " ");
    let mut seen = std::collections::BTreeSet::new();
    let once = all.iter().filter(|one| seen.insert(same(one)));
    let once: Vec<String> = once.map(|one| plain(one)).collect();
    once.join(", ")
}

/// What a field takes.
fn holds(it: &Holds) -> String {
    match it {
        Holds::Text => "text".into(),
        Holds::Number => "a number".into(),
        Holds::Bool => "yes or no".into(),
        Holds::Time => "a time, such as 2027-01-08 09:00".into(),
        Holds::Date => "a day, such as 2027-01-08".into(),
        Holds::User => "the ID of an avatar".into(),
        Holds::Node => "a ref".into(),
        Holds::Blob => "a file, as @photo.jpg from here or a ref from there".into(),
        Holds::OneOf(all) => choices(all),
        Holds::Many(one) => format!("{}, as often as you like", holds(one)),
        Holds::Any => "JSON".into(),
        Holds::Secret => "a password or key".into(),
    }
}

fn field(it: &FieldDef) -> Vec<String> {
    let needed = if it.required { "needed" } else { "" };
    let about = format!("{}: {}", plain(&it.name), holds(&it.holds));
    vec![format!("  {}=", plain(&it.id)), needed.into(), about]
}

/// How to use one action.
pub fn action(it: &ActionDef) -> String {
    let mut out = format!("{}  {}", plain(&it.id), plain(&it.name));
    if let Some(on) = &it.on {
        out.push_str(&format!(", for one {} with --on", plain(on)));
    }
    if it.undo == Undo::Never {
        out.push_str(". It cannot be taken back");
    }
    let rows: Vec<_> = it.input.iter().map(field).collect();
    if !rows.is_empty() {
        out.push('\n');
        out.push_str(&table(&rows));
    }
    out
}

/// What can be done with a node.
pub fn description(it: &Description) -> String {
    let entry = &it.entry;
    let head = format!(
        "{} is a {}, and you may {} it.",
        plain(&entry.name),
        plain(&entry.kind),
        match level(entry.level) {
            "admin" => "do everything with",
            level => level,
        },
    );
    let kind = it.kind.iter().flat_map(|kind| &kind.actions);
    let own = kind.filter(|action| it.actions.contains(&action.id));
    let own: Vec<String> = own.map(action).collect();
    match own.is_empty() {
        true => format!("{head} It has no actions."),
        false => format!("{head}\n\n{}", own.join("\n\n")),
    }
}

/// A sentence, without the line breaks of the code it was written in.
fn first(about: &str) -> String {
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    match about.split_once(". ") {
        Some((first, _)) => first.to_owned(),
        None => about.trim_end_matches('.').to_owned(),
    }
}

pub fn operations(all: &[&Operation]) -> String {
    let rows = all.iter().map(|op| vec![op.id.to_owned(), first(op.about)]);
    table(&rows.collect::<Vec<_>>())
}

/// How to use one operation.
pub fn operation(op: &Operation) -> String {
    let schema = op.input_schema();
    let needed = schema.get("required").and_then(Value::as_array);
    let needed = |name: &str| needed.is_some_and(|all| all.iter().any(|one| one == name));
    let fields = schema.get("properties").and_then(Value::as_object);
    let rows = fields.into_iter().flatten().map(|(name, field)| {
        let about = field.get("description").and_then(Value::as_str);
        let about = about.unwrap_or_default().split_whitespace();
        vec![
            format!("  {name}="),
            if needed(name) { "needed" } else { "" }.to_owned(),
            about.collect::<Vec<_>>().join(" "),
        ]
    });
    let about = op.about.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}  {about}\n{}", op.id, table(&rows.collect::<Vec<_>>()))
}

/// What a driver answered. Text as it is, and anything else as JSON.
pub fn value(value: &Value) -> String {
    match value {
        Value::String(text) => plain(text),
        value => plain(&serde_json::to_string_pretty(value).unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_is_printed_moves_the_cursor() {
        assert_eq!(
            plain("a\u{1b}[2Jb\nc\u{202e}d"),
            "a\u{fffd}[2Jb\nc\u{fffd}d"
        );
    }

    #[test]
    fn a_time_can_be_typed() {
        assert_eq!(moment("1970-01-02T00:00:00Z"), Some(86_400_000));
        assert_eq!(moment("1970-01-02T01:00:00+01:00"), Some(86_400_000));
        assert!(moment("2027-01-08 09:00").is_some());
        assert_eq!(moment("tomorrow"), None);
    }

    #[test]
    fn an_end_can_be_a_day() {
        let day = |text| end(text).unwrap();
        assert_eq!(day("2027-01-08"), moment("2027-01-09 00:00").unwrap());
        assert_eq!(day("2027-01-08 09:00"), moment("2027-01-08 09:00").unwrap());
        let now = jiff::Timestamp::now().as_millisecond();
        let week = 7 * 86_400_000 + 3_600_000;
        assert!((now..=now + week).contains(&day("Friday")));
        assert_eq!(end("someday"), None);
    }

    #[test]
    fn columns_line_up() {
        let row = |all: [&str; 3]| all.map(str::to_owned).to_vec();
        let rows = [row(["a", "1", "x"]), row(["bcd", "", "y"])];
        assert_eq!(table(&rows), "a    1  x\nbcd     y");
    }
}
