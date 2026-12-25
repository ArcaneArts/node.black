//! What stands in the cells of a Notion database. A CSV file has no types, so
//! this knows how Notion writes the ones that mean more than their letters:
//!
//! | Column | In a cell |
//! | --- | --- |
//! | Relation | `Plover (https://www.notion.so/Plover-0123…?pvs=21), Tern (…)` |
//! | The same in older exports | `Plover (Boats/Plover%200123….md)` |
//! | Files | `Boats/Plover/hull.png, Boats/Plover/plan.pdf` |
//! | Date | `March 12, 2025`, `March 12, 2025 9:30 AM (GMT+1) → 11:00 AM` |

use super::notion::{Lead, lead};
use super::one_line;
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A database.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Table {
    /// What its columns are called. The first one is the title.
    pub columns: Vec<String>,
    /// Its rows, each as long as `columns`. Where something leads somewhere, only
    /// the names are in the cell. Dates are written as `2025-03-12`.
    pub rows: Vec<Vec<String>>,
    /// What each row is called, the way [`Page::called`](super::notion::Page) says
    /// it.
    pub names: Vec<String>,
    /// The columns that lead somewhere.
    pub leading: Vec<Leading>,
    /// The columns with nothing but dates in them.
    pub dates: Vec<Dates>,
}

/// A column that leads somewhere, in every cell that has something in it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Leading {
    /// Which one.
    pub column: usize,
    /// They look like paths of files, and it takes the list of files to know.
    /// Their cells are as they were.
    pub files: bool,
    /// Where to, by the number of the row.
    pub cells: BTreeMap<usize, Vec<Lead>>,
}

/// A column of dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Dates {
    /// Which one.
    pub column: usize,
    /// Some have a time.
    pub time: bool,
    /// Some have an end.
    pub range: bool,
}

/// No address that Notion writes is longer.
const LONGEST: usize = 2000;

/// Takes the lines of a CSV file apart. `folder` is where the file is.
pub(super) fn table(mut lines: impl Iterator<Item = Vec<String>>, folder: &str) -> Table {
    let columns: Vec<String> = lines.next().unwrap_or_default();
    let columns: Vec<String> = columns.iter().map(|name| one_line(name)).collect();
    let mut out = Table {
        rows: lines
            .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()))
            .map(|mut row| {
                row.resize(columns.len(), String::new());
                row
            })
            .collect(),
        columns,
        ..Table::default()
    };
    let first = |row: &Vec<String>| row.first().map_or_else(String::new, |name| called(name));
    out.names = out.rows.iter().map(first).collect();
    // The first column says what a row is, whatever it looks like.
    for column in 1..out.columns.len() {
        let filled = || {
            let all = out.rows.iter().enumerate();
            let all = all.map(|(n, row)| (n, row[column].trim()));
            all.filter(|(_, cell)| !cell.is_empty())
        };
        if filled().next().is_none() {
            continue;
        }
        let read: Option<Vec<_>> = filled()
            .map(|(n, cell)| Some((n, relation(cell, folder)?)))
            .collect();
        if let Some(read) = read {
            let mut cells = BTreeMap::new();
            for (n, all) in read {
                let (names, leads): (Vec<_>, Vec<_>) = all.into_iter().unzip();
                out.rows[n][column] = names.join(", ");
                cells.insert(n, leads);
            }
            out.leading.push(Leading {
                column,
                files: false,
                cells,
            });
            continue;
        }
        let read: Option<BTreeMap<_, _>> = filled()
            .map(|(n, cell)| Some((n, files(cell, folder)?)))
            .collect();
        if let Some(cells) = read {
            out.leading.push(Leading {
                column,
                files: true,
                cells,
            });
            continue;
        }
        let read: Option<Vec<_>> = filled().map(|(n, cell)| Some((n, date(cell)?))).collect();
        if let Some(read) = read {
            let mut dates = Dates {
                column,
                ..Dates::default()
            };
            for (n, one) in read {
                dates.time |= one.time;
                dates.range |= one.text.contains(TO);
                out.rows[n][column] = one.text;
            }
            out.dates.push(dates);
        }
    }
    out
}

/// A name without what tells the one in a cell from the one on a page: the marks
/// that Markdown needs, and how its spaces are written.
pub(super) fn called(name: &str) -> String {
    let words = name.split_whitespace().collect::<Vec<_>>().join(" ");
    words.replace('\\', "")
}

/// A value the way [`table`] writes it, so that the page of a row and the row can
/// be compared.
pub(super) fn normal(value: &str) -> String {
    let value = value.trim();
    if let Some(all) = relation(value, "") {
        let names: Vec<_> = all.into_iter().map(|(name, _)| name).collect();
        return names.join(", ");
    }
    date(value).map_or_else(|| value.to_owned(), |date| date.text)
}

/// `Plover (https://…), Tern (https://…)`. A name can have commas and brackets in
/// it, so only an address that leads to a page ends one.
fn relation(cell: &str, folder: &str) -> Option<Vec<(String, Lead)>> {
    let mut out = Vec::new();
    let mut rest = cell.trim();
    while !rest.is_empty() {
        let (name, to, after) = rest.match_indices('(').find_map(|(at, _)| {
            let inside = &rest[at + 1..];
            let mut near = inside.char_indices().take_while(|(at, _)| *at < LONGEST);
            let (end, _) = near.find(|(_, c)| matches!(c, ')' | ' ' | '('))?;
            let (to, after) = (&inside[..end], inside[end..].strip_prefix(')')?);
            if !after.is_empty() && !after.starts_with(',') {
                return None;
            }
            let found = lead(to, folder)?;
            let page = |path: &str| path.ends_with(".md") || path.ends_with(".csv");
            let fits = match &found {
                Lead::File(path) => page(path),
                Lead::Page { .. } => true,
            };
            fits.then(|| (rest[..at].trim(), found, after))
        })?;
        let name = one_line(name);
        out.push((
            if name.is_empty() {
                "Untitled".into()
            } else {
                name
            },
            to,
        ));
        rest = after.trim_start_matches(',').trim_start();
    }
    (!out.is_empty()).then_some(out)
}

/// `Boats/Plover/hull.png, Boats/Plover/plan.pdf`
fn files(cell: &str, folder: &str) -> Option<Vec<Lead>> {
    let one = |part: &str| {
        let part = part.trim();
        let name = part.rsplit_once('/')?.1;
        let ending = name.rsplit_once('.')?.1;
        let short = (1..=8).contains(&ending.len());
        let file = short && ending.bytes().all(|b| b.is_ascii_alphanumeric());
        match lead(part, folder) {
            Some(Lead::File(path)) if file => Some(Lead::File(path)),
            _ => None,
        }
    };
    cell.split(',').map(one).collect()
}

/// What stands between the two ends of a range.
const TO: &str = " → ";

/// A date as `2025-03-12`, and with a time as `2025-03-12 09:30` or with its zone
/// as `2025-03-12T09:30:00+01:00`.
struct Written {
    text: String,
    time: bool,
}

fn date(cell: &str) -> Option<Written> {
    let (start, end) = match cell.split_once('→') {
        Some((start, end)) => (start, Some(end)),
        None => (cell, None),
    };
    let start = Moment::read(start, None)?;
    let end = match end {
        Some(end) => Some(Moment::read(end, Some(&start))?),
        None => None,
    };
    let time = start.time.is_some() || end.as_ref().is_some_and(|end| end.time.is_some());
    let mut text = start.write();
    if let Some(end) = end {
        text = text + TO + &end.write();
    }
    Some(Written { text, time })
}

struct Moment {
    day: Date,
    time: Option<Time>,
    /// How many minutes it is ahead of UTC.
    zone: Option<i32>,
}

impl Moment {
    /// `after` is where a range starts. Its end can be only a time.
    fn read(text: &str, after: Option<&Self>) -> Option<Self> {
        let text = text.trim();
        if text.len() > 60 {
            return None;
        }
        let (text, zone) = match text.strip_suffix(')').and_then(|t| t.rsplit_once('(')) {
            Some((text, zone)) => (text.trim(), Some(minutes(zone)?)),
            // The way it is written below.
            None => match text.split_at_checked(19) {
                Some((text, zone)) if text.contains('T') && zone.starts_with(['+', '-']) => {
                    (text, Some(minutes(&format!("GMT{zone}"))?))
                }
                _ => (text, None),
            },
        };
        let (day, rest) = match (day(text), after) {
            (Some(found), _) => found,
            (None, Some(start)) => (start.day, text),
            _ => return None,
        };
        let rest = rest.trim();
        let time = match rest {
            "" => None,
            rest => Some(time(rest)?),
        };
        let zone = zone.or(after.and_then(|start| start.zone));
        // Something has to be there.
        (!text.is_empty()).then_some(Self {
            day,
            time,
            zone: zone.filter(|_| time.is_some()),
        })
    }

    fn write(&self) -> String {
        let day = self.day;
        let Some(time) = self.time else {
            return day.to_string();
        };
        let (hour, minute) = (time.hour(), time.minute());
        match self.zone {
            None => format!("{day} {hour:02}:{minute:02}"),
            Some(zone) => {
                let sign = if zone < 0 { '-' } else { '+' };
                let zone = zone.abs();
                let (hours, minutes) = (zone / 60, zone % 60);
                format!("{day}T{hour:02}:{minute:02}:00{sign}{hours:02}:{minutes:02}")
            }
        }
    }
}

/// `UTC`, `GMT+1`, `GMT-3:30`. The letters of a zone, such as `CST`, mean several.
fn minutes(zone: &str) -> Option<i32> {
    let bare = zone.strip_prefix("GMT").or(zone.strip_prefix("UTC"))?;
    if bare.is_empty() {
        return Some(0);
    }
    let (sign, bare) = match bare.split_at_checked(1)? {
        ("+", bare) => (1, bare),
        ("-", bare) => (-1, bare),
        _ => return None,
    };
    let (hours, minutes) = bare.split_once(':').unwrap_or((bare, "0"));
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    ((0..=14).contains(&hours) && (0..60).contains(&minutes))
        .then_some(sign * (hours * 60 + minutes))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The day that a text begins with, and the rest.
fn day(text: &str) -> Option<(Date, &str)> {
    let number = |text: &str| {
        let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse::<i16>().ok()).flatten()
    };
    let date = |year: i16, month: i16, day: i16| {
        Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?).ok()
    };
    // `March 12, 2025`
    let named = MONTHS.iter().enumerate();
    let mut named = named.filter_map(|(n, month)| Some((n, text.strip_prefix(month)?)));
    if let Some((month, rest)) = named.next() {
        let (first, rest) = rest.strip_prefix(' ')?.split_once(", ")?;
        let (year, rest) = rest.split_at_checked(4)?;
        let found = date(number(year)?, month as i16 + 1, number(first)?)?;
        return Some((found, rest));
    }
    // `2025/03/12` and `2025-03-12`
    for mark in ['/', '-'] {
        if let Some((whole, rest)) = text.split_at_checked(10)
            && let [year, month, last] = whole.split(mark).collect::<Vec<_>>()[..]
            && year.len() == 4
            && let (Some(year), Some(month), Some(last)) =
                (number(year), number(month), number(last))
        {
            return Some((date(year, month, last)?, rest.trim_start_matches('T')));
        }
    }
    // `2025年3月12日` and `2025년 3월 12일`
    for [years, months, days] in [["年", "月", "日"], ["년", "월", "일"]] {
        if let Some((year, rest)) = text.split_once(years)
            && let Some((month, rest)) = rest.split_once(months)
            && let Some((last, rest)) = rest.split_once(days)
        {
            let [year, month, last] = [year, month, last].map(|part| number(part.trim()));
            return Some((date(year?, month?, last?)?, rest));
        }
    }
    None
}

/// `9:30 AM`, `21:30`, `오후 9:30`
fn time(text: &str) -> Option<Time> {
    let halves = [
        ("AM", false),
        ("PM", true),
        ("午前", false),
        ("午後", true),
        ("上午", false),
        ("下午", true),
        ("오전", false),
        ("오후", true),
    ];
    let found = halves.iter().find_map(|(word, late)| {
        let bare = text.strip_suffix(word).or(text.strip_prefix(word))?;
        Some((bare.trim(), *late))
    });
    let (bare, late) = found.map_or((text, None), |(bare, late)| (bare, Some(late)));
    let (hour, minute) = bare.split_once(':')?;
    // Seconds are always none.
    let minute = minute.split(':').next().unwrap_or_default();
    let (mut hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
    if let Some(late) = late {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if late { 12 } else { 0 };
    }
    Time::new(hour, minute, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";

    fn page(id: &str, name: &str) -> Lead {
        Lead::Page {
            id: id.into(),
            address: format!("https://www.notion.so/{name}-{id}?pvs=21"),
        }
    }

    #[test]
    fn what_a_relation_leads_to() {
        let cell = format!(
            "Plover (https://www.notion.so/Plover-{A}?pvs=21), Oars, sails (2) (https://www.notion.so/Oars-{B}?pvs=21)"
        );
        let expected = vec![
            ("Plover".to_owned(), page(A, "Plover")),
            ("Oars, sails (2)".to_owned(), page(B, "Oars")),
        ];
        assert_eq!(relation(&cell, "x"), Some(expected));
        let older = format!("Plover (Boats/Plover%20{A}.md)");
        let expected = Lead::File(format!("Home/Boats/Plover {A}.md"));
        assert_eq!(
            relation(&older, "Home"),
            Some(vec![("Plover".to_owned(), expected)])
        );
        let untitled = format!("(https://www.notion.so/{A})");
        assert_eq!(relation(&untitled, "").unwrap()[0].0, "Untitled");
        for not in [
            "Tom (away)",
            "see (https://example.org/a)",
            "a (plan.pdf)",
            &format!("Plover (https://www.notion.so/{A}) and more"),
            &"(".repeat(100_000),
        ] {
            assert_eq!(relation(not, ""), None);
        }
    }

    #[test]
    fn dates_in_every_way_notion_writes_them() {
        for (theirs, ours) in [
            ("March 12, 2025", "2025-03-12"),
            ("2025/03/12", "2025-03-12"),
            ("2025年3月12日", "2025-03-12"),
            ("2025년 3월 12일 오후 3:05", "2025-03-12 15:05"),
            ("March 2, 2025 12:05 AM", "2025-03-02 00:05"),
            (
                "March 12, 2025 9:30 AM (GMT+1)",
                "2025-03-12T09:30:00+01:00",
            ),
            (
                "March 12, 2025 9:30 PM (GMT-3:30)",
                "2025-03-12T21:30:00-03:30",
            ),
            ("March 12, 2025 → April 2, 2025", "2025-03-12 → 2025-04-02"),
            (
                "March 12, 2025 9:30 AM → 11:00 AM",
                "2025-03-12 09:30 → 2025-03-12 11:00",
            ),
            (
                "March 12, 2025 9:30 AM (GMT+1) → 11:00 AM",
                "2025-03-12T09:30:00+01:00 → 2025-03-12T11:00:00+01:00",
            ),
        ] {
            let read = date(theirs).unwrap_or_else(|| panic!("{theirs}"));
            assert_eq!(read.text, ours, "{theirs}");
            assert_eq!(read.time, ours.contains(':'), "{theirs}");
            // Reading it again changes nothing.
            assert_eq!(normal(ours), ours, "{theirs}");
        }
        for not in [
            "",
            "→",
            "March",
            "March 40, 2025",
            "12",
            "March 12, 2025 at noon",
            "March 12, 2025 9:30 AM (CST)",
            "10:30",
            "2025/03/1",
            "ä2345678901",
        ] {
            assert!(date(not).is_none(), "{not}");
        }
    }

    #[test]
    fn a_column_counts_only_if_all_of_it_fits() {
        let lines = [
            ["Name", "Boat", "Due", "Plan", "Note"].map(str::to_owned),
            [
                "March 1, 2025".to_owned(),
                format!("Plover (https://www.notion.so/Plover-{A}?pvs=21)"),
                "March 1, 2025".into(),
                "Tasks/Sand/plan%20b.pdf".into(),
                "March 1, 2025".into(),
            ],
            ["", "", "", "", ""].map(str::to_owned),
            ["Paint", "", "March 2, 2025 → March 4, 2025", "", "soon"].map(str::to_owned),
        ];
        let table = table(lines.into_iter().map(Vec::from), "Home");
        assert_eq!(table.rows.len(), 2, "an empty line is no row");
        // What a row is called stays as it is.
        assert_eq!(table.rows[0][0], "March 1, 2025");
        assert_eq!(table.rows[0][1], "Plover");
        assert_eq!(table.rows[1][2], "2025-03-02 → 2025-03-04");
        assert_eq!(table.rows[0][4], "March 1, 2025");
        let dates = Dates {
            column: 2,
            time: false,
            range: true,
        };
        assert_eq!(table.dates, [dates]);
        let files = Lead::File("Home/Tasks/Sand/plan b.pdf".into());
        let expected =
            [(1, false, page(A, "Plover")), (3, true, files)].map(|(column, files, lead)| {
                Leading {
                    column,
                    files,
                    cells: BTreeMap::from([(0, vec![lead])]),
                }
            });
        assert_eq!(table.leading, expected);
    }
}
