//! When things repeat, compared with python-dateutil on hundreds of rules, and
//! by hand on the days that go wrong.

use crate::rule::{Ends, Rule};
use crate::walk::Walk;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use std::time::{Duration, Instant};

fn clock(text: &str) -> DateTime {
    DateTime::strptime("%Y%m%dT%H%M%S", text).unwrap()
}

fn walk<'a>(rule: &'a Rule, start: DateTime, from: Option<DateTime>) -> Walk<'a> {
    let until = match rule.ends {
        Ends::Until(until) => Some(until.on_clock(&TimeZone::UTC)),
        _ => None,
    };
    Walk::new(rule, start, until, from)
}

fn falls(start: &str, rule: &str, most: usize) -> Vec<String> {
    let rule = rule.parse().unwrap();
    let all = walk(&rule, clock(start), None).take(most);
    all.map(|at| at.strftime("%Y%m%d").to_string()).collect()
}

#[test]
fn agrees_with_dateutil() {
    let mut wrong = Vec::new();
    let mut tried = 0;
    for line in include_str!("../../tests/known/rules.txt").lines() {
        let mut parts = line.split(' ');
        let (start, text) = (clock(parts.next().unwrap()), parts.next().unwrap());
        let known: Vec<_> = parts
            .next()
            .unwrap()
            .split(',')
            .filter(|t| !t.is_empty())
            .map(clock)
            .collect();
        let rule: Rule = text.parse().unwrap_or_else(|e| panic!("{text}: {e}"));
        let ours: Vec<_> = walk(&rule, start, None).skip(1).take(14).collect();
        if ours != known {
            wrong.push(format!("{line}\n  ours: {ours:?}"));
        }
        // Starting halfway gives the rest of the same list.
        if let Some(from) = known.get(known.len() / 2) {
            let left = known.len() - known.len() / 2;
            let rest: Vec<_> = walk(&rule, start, Some(*from)).take(left).collect();
            if rest != known[known.len() / 2..] {
                wrong.push(format!("{line}\n  from {from}: {rest:?}"));
            }
        }
        // What we write means the same.
        assert_eq!(rule.to_string().parse::<Rule>().unwrap(), rule, "{text}");
        tried += 1;
    }
    assert!(tried > 700, "only {tried} rules");
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
}

#[test]
fn days_that_do_not_exist_are_skipped() {
    assert_eq!(
        falls("20240229T100000", "FREQ=YEARLY", 4),
        ["20240229", "20280229", "20320229", "20360229"]
    );
    // 2100 is not a leap year.
    assert_eq!(
        falls("20960229T100000", "FREQ=YEARLY", 2),
        ["20960229", "21040229"]
    );
    assert_eq!(
        falls("20270131T100000", "FREQ=MONTHLY", 4),
        ["20270131", "20270331", "20270531", "20270731"]
    );
    assert_eq!(
        falls("20270131T100000", "FREQ=MONTHLY;BYMONTHDAY=-1", 4),
        ["20270131", "20270228", "20270331", "20270430"]
    );
}

#[test]
fn weeks_are_numbered_like_everywhere_else() {
    // 2020 had 53 weeks and 2021 did not, so January 2, 2022 is in week 52.
    assert_eq!(
        falls("20210103T100000", "FREQ=YEARLY;BYWEEKNO=53;BYDAY=SU", 3),
        ["20210103", "20270103", "20330102"]
    );
}

#[test]
fn a_rule_that_never_falls_ends() {
    assert_eq!(
        falls("20270101T100000", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", 5),
        ["20270101"]
    );
    assert_eq!(
        falls("20270101T100000", "FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30", 5),
        ["20270101"]
    );
    assert_eq!(
        falls("20270101T100000", "FREQ=SECONDLY;INTERVAL=2;BYSECOND=1", 5),
        ["20270101"]
    );
    assert_eq!(
        falls("99991230T100000", "FREQ=DAILY", 5),
        ["99991230", "99991231"]
    );
    assert_eq!(
        falls("99980101T100000", "FREQ=YEARLY;INTERVAL=4000000000", 5),
        ["99980101"]
    );
}

#[test]
fn the_start_always_counts() {
    // A Thursday, and a rule for Mondays.
    assert_eq!(
        falls("20261224T100000", "FREQ=WEEKLY;BYDAY=MO;COUNT=3", 9),
        ["20261224", "20261228", "20270104"]
    );
}

#[test]
fn looking_far_ahead_is_quick() {
    let rule: Rule = "FREQ=DAILY".parse().unwrap();
    let far = clock("90001224T100000");
    let at = walk(&rule, clock("20261224T100000"), Some(far)).next();
    assert_eq!(at, Some(far));
    let mut walk = walk(&rule, clock("20261224T100000"), Some(far));
    walk.next();
    assert!(walk.tried() < 3, "{} periods", walk.tried());
}

/// Files from strangers can ask for any of these.
#[test]
fn a_rule_made_to_be_endless_work_is_not() {
    let started = Instant::now();
    let long_ago = clock("16010101T000000");
    let now = clock("20261225T000000");
    for rule in [
        "FREQ=SECONDLY;COUNT=4294967295",
        "FREQ=MINUTELY;COUNT=4294967295",
        "FREQ=DAILY;COUNT=4294967295;BYMONTH=2;BYMONTHDAY=29",
    ] {
        let rule: Rule = rule.parse().unwrap();
        let _ = walk(&rule, long_ago, Some(now)).take(10).count();
    }
    // One second a day, for more than five years.
    let rule: Rule = "FREQ=SECONDLY;BYHOUR=23;BYMINUTE=59;BYSECOND=58"
        .parse()
        .unwrap();
    let found: Vec<_> = walk(&rule, long_ago, Some(now)).take(2_000).collect();
    assert_eq!(found[0], clock("20261225T235958"));
    assert_eq!(found[1_999], clock("20320615T235958"));
    assert!(started.elapsed() < Duration::from_secs(20));
}
