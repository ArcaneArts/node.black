use nbk_core::{Gate, Grant, Lasts, Level, Limits, NodeId, Reach, Share, Spot, Time};
use std::collections::BTreeMap;

const NOW: Time = 1_000;

fn id(text: &str) -> NodeId {
    text.parse().unwrap()
}

/// Everything one node can be like, for one user.
#[derive(Clone, Copy, Debug)]
struct Case {
    gate: Kind,
    share: Option<Share>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Open,
    Limited,
    Mine,
    MineAsAvatar,
    Theirs,
}

fn cases() -> Vec<Case> {
    let mut shares = vec![None];
    for level in [Level::Read, Level::Write, Level::Admin] {
        for only_here in [false, true] {
            for until in [None, Some(NOW), Some(NOW + 1)] {
                let share = Share {
                    level,
                    only_here,
                    until,
                };
                shares.push(Some(share));
            }
        }
    }
    let gates = [
        Kind::Open,
        Kind::Limited,
        Kind::Mine,
        Kind::MineAsAvatar,
        Kind::Theirs,
    ];
    let each = |gate| {
        shares.iter().map(move |share| Case {
            gate,
            share: *share,
        })
    };
    gates.into_iter().flat_map(each).collect()
}

/// The rules said the other way round: take every share on the way down, and see
/// whether it gets as far as the last node. Slow, and easy to believe.
fn expected(way: &[Case], last_holds_nodes: bool) -> Option<Level> {
    let last = way.len() - 1;
    let gets_through = |from: usize, level: Level| {
        way[from + 1..].iter().all(|case| match case.gate {
            Kind::Open => true,
            Kind::Limited => level == Level::Admin,
            Kind::Mine | Kind::MineAsAvatar | Kind::Theirs => false,
        })
    };
    let mut best = None;
    for (at, case) in way.iter().enumerate() {
        let own = match case.gate {
            Kind::Mine => Some(Level::Admin),
            Kind::MineAsAvatar => Some(Level::Write),
            _ => None,
        };
        best = best.max(own.filter(|level| gets_through(at, *level)));
        let Some(share) = case.share else { continue };
        let far_enough = !share.only_here || at == last || (at + 1 == last && !last_holds_nodes);
        if far_enough && share.until.is_none_or(|end| NOW < end) && gets_through(at, share.level) {
            best = best.max(Some(share.level));
        }
    }
    best
}

/// Every mix of three nodes above each other, about 1.7 million.
#[test]
fn the_rules_agree_with_a_plain_reading_of_them() {
    let (me, someone) = (id("me"), id("someone"));
    let all = cases();
    let shares: Vec<_> = all
        .iter()
        .map(|case| {
            case.share
                .map(|share| (me.clone(), share))
                .into_iter()
                .collect()
        })
        .collect::<Vec<BTreeMap<_, _>>>();
    let spot = |n: usize, holds_nodes| {
        let gate = match all[n].gate {
            Kind::Open => Gate::Open,
            Kind::Limited => Gate::Limited,
            Kind::Mine => Gate::Personal {
                owner: &me,
                avatar: false,
            },
            Kind::MineAsAvatar => Gate::Personal {
                owner: &me,
                avatar: true,
            },
            Kind::Theirs => Gate::Personal {
                owner: &someone,
                avatar: false,
            },
        };
        Spot {
            shares: &shares[n],
            gate,
            holds_nodes,
        }
    };
    let from_the_top = |a: usize| {
        let top = Reach::enter(None, spot(a, true), &me);
        for b in 0..all.len() {
            let middle = Reach::enter(Some(&top), spot(b, true), &me);
            for c in 0..all.len() {
                for holds_nodes in [true, false] {
                    let last = Reach::enter(Some(&middle), spot(c, holds_nodes), &me);
                    let way = [all[a], all[b], all[c]];
                    let expected = expected(&way, holds_nodes);
                    assert_eq!(last.here.level(NOW), expected, "{way:?}, {holds_nodes}");
                }
            }
        }
    };
    std::thread::scope(|threads| {
        for part in 0..4 {
            let all = (part..all.len()).step_by(4);
            threads.spawn(move || all.for_each(from_the_top));
        }
    });
}

fn open(shares: &BTreeMap<NodeId, Share>) -> Spot<'_> {
    Spot {
        shares,
        gate: Gate::Open,
        holds_nodes: true,
    }
}

#[test]
fn a_share_ends_without_anyone_doing_anything() {
    let sam = id("sam");
    let share = |level, until| Share {
        level,
        only_here: false,
        until,
    };
    let above = [(sam.clone(), share(Level::Read, None))].into();
    let here = [(sam.clone(), share(Level::Admin, Some(NOW)))].into();
    let reach = Reach::walk([open(&above), open(&here)], &sam).unwrap();
    assert_eq!(reach.here.level(NOW - 1), Some(Level::Admin));
    assert_eq!(reach.here.level(NOW), Some(Level::Read));
}

#[test]
fn sharing_deeper_gives_more_and_never_less() {
    let sam = id("sam");
    let share = |level| Share {
        level,
        only_here: false,
        until: None,
    };
    let above = [(sam.clone(), share(Level::Write))].into();
    let here = [(sam.clone(), share(Level::Read))].into();
    let reach = Reach::walk([open(&above), open(&here)], &sam).unwrap();
    assert_eq!(reach.here.level(NOW), Some(Level::Write));
    let nobody = Reach::walk([open(&above), open(&here)], &id("lee")).unwrap();
    assert_eq!(nobody.here.level(NOW), None);
}

#[test]
fn having_it_for_longer_is_having_more() {
    let grant = |level, lasts| Grant::new(level, lasts);
    let until = |time| Lasts::Until(NOW + time);
    let write = grant(Level::Write, Lasts::Always);
    let is = |mine: Grant, theirs: Grant| mine.is_within(theirs, NOW);
    assert!(is(grant(Level::Read, Lasts::Always), write));
    assert!(is(write, write));
    assert!(!is(grant(Level::Admin, until(5)), write));
    assert!(is(grant(Level::Write, until(5)), write));
    assert!(!is(write, grant(Level::Admin, until(5))));
    assert!(!is(write, Grant::NONE));
    // What is over is nothing.
    assert!(is(grant(Level::Admin, until(0)), Grant::NONE));
}

#[test]
fn a_connection_never_has_more_than_was_chosen() {
    let way = [id("top"), id("projects"), id("api")];
    let limits = |level, only: Option<&[&str]>| Limits {
        level,
        only: only.map(|only| only.iter().map(|one| id(one)).collect()),
    };
    let admin = Some(Level::Admin);
    let cap = |limits: Limits, level, ai| limits.cap(level, ai, &way);
    assert_eq!(cap(Limits::NONE, admin, false), admin);
    assert_eq!(
        cap(Limits::NONE, admin, true),
        Some(Level::Write),
        "an AI got Admin"
    );
    assert_eq!(
        cap(limits(Level::Read, None), admin, false),
        Some(Level::Read)
    );
    assert_eq!(
        cap(limits(Level::Admin, None), Some(Level::Read), true),
        Some(Level::Read)
    );
    assert_eq!(
        cap(limits(Level::Write, Some(&["projects"])), admin, true),
        Some(Level::Write)
    );
    assert_eq!(
        cap(limits(Level::Write, Some(&["legal"])), admin, false),
        None
    );
    assert_eq!(cap(limits(Level::Write, Some(&[])), admin, false), None);
    assert_eq!(cap(Limits::NONE, None, false), None);
}
