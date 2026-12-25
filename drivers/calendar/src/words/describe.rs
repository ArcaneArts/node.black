//! A rule in words.

use super::{MONTHS, WEEKDAYS, nth};
use crate::rule::{Ends, Freq, Rule};
use crate::zones::Zone;
use jiff::civil::DateTime;

/// `Every 2 weeks on Monday and Wednesday, until 4 January 2027`.
pub fn describe(rule: &Rule, start: DateTime, zone: &Zone) -> String {
    let unit = match rule.freq {
        Freq::Yearly => "year",
        Freq::Monthly => "month",
        Freq::Weekly => "week",
        Freq::Daily => "day",
        Freq::Hourly => "hour",
        Freq::Minutely => "minute",
        Freq::Secondly => "second",
    };
    let workdays: Vec<(i16, u8)> = (0..5).map(|day| (0, day)).collect();
    let every_workday = rule.weekdays == workdays
        && rule.every == 1
        && rule.freq <= Freq::Weekly
        && rule.freq >= Freq::Daily;
    let mut out = match rule.every {
        _ if every_workday => "Every weekday".to_owned(),
        1 => format!("Every {unit}"),
        2 if rule.freq == Freq::Daily => "Every other day".to_owned(),
        n => format!("Every {n} {unit}s"),
    };
    let months = rule
        .months
        .iter()
        .map(|m| MONTHS[usize::try_from(m - 1).unwrap_or(0) % 12].to_owned());
    let months: Vec<_> = months.collect();
    let days = weekdays(rule, &workdays);
    let numbers = month_days(rule);
    if rule.freq == Freq::Yearly
        && days.is_empty()
        && numbers.is_empty()
        && rule.weeks.is_empty()
        && rule.year_days.is_empty()
    {
        let month = MONTHS[usize::try_from(start.month() - 1).unwrap_or(0) % 12];
        let months = if months.is_empty() {
            month.to_owned()
        } else {
            list(&months)
        };
        out += &format!(" on {} {months}", start.day());
    } else {
        if !days.is_empty() && !every_workday {
            out += &format!(" on {days}");
        } else if rule.freq == Freq::Weekly && rule.every > 1 && days.is_empty() {
            out += &format!(
                " on {}",
                WEEKDAYS[usize::from(super::weekday_of(start.date()))]
            );
        }
        if !numbers.is_empty() {
            out += &format!(
                "{} {numbers}",
                if days.is_empty() { " on" } else { ", if it is" }
            );
        } else if rule.freq == Freq::Monthly && days.is_empty() {
            out += &format!(" on the {}", nth(start.day().into()));
        }
        if !months.is_empty() {
            out += &format!(" in {}", list(&months));
        }
    }
    let numbers = |all: &[i16]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
    if !rule.weeks.is_empty() {
        out += &format!(" in week {}", list(&numbers(&rule.weeks)));
    }
    if !rule.year_days.is_empty() {
        out += &format!(" on day {} of the year", list(&numbers(&rule.year_days)));
    }
    if !rule.hours.is_empty() {
        let hours: Vec<_> = rule.hours.iter().map(|h| format!("{h}:00")).collect();
        out += &format!(", in the hours from {}", list(&hours));
    }
    match rule.ends {
        Ends::Never => {}
        Ends::After(1) => out += ", once",
        Ends::After(n) => out += &format!(", {n} times"),
        Ends::Until(until) => {
            let day = until.on_clock(zone.rules(zone)).date();
            let month = MONTHS[usize::try_from(day.month() - 1).unwrap_or(0) % 12];
            out += &format!(", until {} {month} {}", day.day(), day.year());
        }
    }
    out
}

fn weekdays(rule: &Rule, workdays: &[(i16, u8)]) -> String {
    let place = |n: i16| match n {
        1 => "first".to_owned(),
        2 => "second".to_owned(),
        3 => "third".to_owned(),
        4 => "fourth".to_owned(),
        -1 => "last".to_owned(),
        n if n < 0 => format!("{} to last", nth((-n).into())),
        n => nth(n.into()),
    };
    if let [one] = rule.places.as_slice()
        && !rule.weekdays.is_empty()
    {
        let of = match rule.weekdays.as_slice() {
            days if days == workdays => "weekday".to_owned(),
            [(0, 5), (0, 6)] => "weekend day".to_owned(),
            days if days.len() == 7 => "day".to_owned(),
            days => days
                .iter()
                .map(|(_, d)| WEEKDAYS[usize::from(*d)])
                .collect::<Vec<_>>()
                .join(" or "),
        };
        return format!("the {} {of}", place(*one));
    }
    let one = |(n, day): &(i16, u8)| match n {
        0 => WEEKDAYS[usize::from(*day)].to_owned(),
        n => format!("the {} {}", place(*n), WEEKDAYS[usize::from(*day)]),
    };
    list(&rule.weekdays.iter().map(one).collect::<Vec<_>>())
}

fn month_days(rule: &Rule) -> String {
    let one = |n: &i16| match n {
        -1 => "the last day".to_owned(),
        n if *n < 0 => format!("the {} to last day", nth((-n).into())),
        n => format!("the {}", nth((*n).into())),
    };
    // The last days read better after the others.
    let (from_end, others): (Vec<i16>, Vec<i16>) = rule.month_days.iter().partition(|n| **n < 0);
    list(&others.iter().chain(&from_end).map(one).collect::<Vec<_>>())
}

fn list(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
