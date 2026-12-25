//! Searching without an index: go through everything there is, leave out what
//! the person cannot open, and look at every word. Slow, and plain enough to
//! believe.

use super::world::State;
use crate::ask::{Around, Table, read};
use crate::expr::Expr;
use crate::sections::sections;
use crate::source::Viewer;
use crate::words::{Words, tidy};
use crate::{Ask, tags};
use nbk_core::{NodeId, Part, Time, UserId};
use std::collections::BTreeSet;

/// Something that can be found.
struct Item<'a> {
    node: &'a NodeId,
    part: String,
    owner: Option<&'a UserId>,
    title: String,
    text: String,
    time: Time,
    /// Everything besides its words.
    tags: Vec<String>,
}

fn items(state: &State) -> Vec<Item<'_>> {
    let mut out = Vec::new();
    for (id, node) in &state.nodes {
        let mut about = vec![format!("k={}", node.spot.kind)];
        for user in &node.spot.people {
            about.extend([tags::user(user.as_str()), tags::fact("from", user.as_str())]);
        }
        let mut text = String::new();
        let mut time = node.spot.changed;
        if let Some(contents) = &node.contents {
            text = tidy(&contents.text);
            time = contents.when.unwrap_or(time);
            about.extend(tags::facts(&contents.facts));
            if tidy(contents.title.trim()) != tidy(&node.spot.name) {
                about.extend(Words::of(&tidy(&contents.title)).iter().map(str::to_owned));
            }
        }
        out.push(Item {
            node: id,
            part: String::new(),
            owner: None,
            title: tidy(&node.spot.name),
            text,
            time,
            tags: about,
        });
        for ((part, _), thing) in node.things.iter().filter(|(_, thing)| !thing.gone) {
            let piece = node.piece(thing);
            let mut tags = tags::facts(&piece.facts);
            tags.push(format!("k={}", node.spot.kind));
            tags.extend(thing.people.iter().map(|user| tags::user(user.as_str())));
            if piece.title.trim().is_empty() && piece.text.trim().is_empty() {
                continue;
            }
            out.push(Item {
                node: id,
                part: part.clone(),
                owner: thing.owner.as_ref(),
                title: tidy(piece.title.trim()),
                text: tidy(&piece.text),
                time: piece.when.unwrap_or(thing.changed),
                tags,
            });
        }
        for path in &node.listed {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            let mut tags = vec![format!("k={}", node.spot.kind)];
            tags.extend(Words::of(&tidy(folder)).iter().map(str::to_owned));
            out.push(Item {
                node: id,
                part: crate::feed::rest(id, &Part::Path(path.clone())),
                owner: None,
                title: tidy(name),
                text: String::new(),
                time: 0,
                tags,
            });
        }
    }
    out
}

fn words(text: &str) -> (Vec<String>, Vec<String>) {
    let words = Words::of(text);
    (words.iter().map(str::to_owned).collect(), words.more())
}

/// Every ref that fits a question and that the viewer can open, without an
/// order.
pub fn search(state: &State, viewer: &Viewer, ask: &Ask) -> BTreeSet<String> {
    let around = Around {
        people: &state.people,
        now: viewer.now,
        ahead: ask.ahead,
    };
    let typed = read(&ask.text, &around);
    assert!(
        typed.places.is_empty(),
        "this does not know folders by name"
    );
    let mut facts = typed.facts.clone();
    if let Some(user) = &ask.by {
        facts.push(crate::ask::by(user, &state.people));
    }
    if let Some(what) = &ask.has {
        facts.push(Expr::Word(format!("has={what}")));
    }
    let kinds = |kind: &str| {
        ask.kind.as_deref().is_none_or(|want| want == kind)
            && ask
                .kinds
                .as_ref()
                .is_none_or(|all| all.iter().any(|want| want == kind))
            && (typed.kinds.is_empty() || typed.kinds.iter().any(|want| kind.starts_with(want)))
    };
    let from = ask.from.max(typed.from);
    let to = [ask.to, typed.to].into_iter().flatten().min();
    let nothing = typed.terms.is_empty() && facts.is_empty() && typed.kinds.is_empty();
    if nothing && ask.kind.is_none() && ask.kinds.is_none() && from.is_none() && to.is_none() {
        return BTreeSet::new();
    }
    let fits = |item: &Item<'_>| {
        let may =
            state.opens(viewer, item.node) && item.owner.is_none_or(|owner| *owner == viewer.user);
        let place = ask.under.as_ref().is_none_or(|under| {
            let itself = item.node == under && !item.part.is_empty();
            itself || state.is_below(item.node, under)
        });
        let kind = kinds(&state.nodes[item.node].spot.kind);
        let time = from.is_none_or(|from| item.time >= from) && to.is_none_or(|to| item.time < to);
        if !(may && place && kind && time) {
            return false;
        }
        let (title, more) = words(&item.title);
        let more: Vec<String> = more.into_iter().chain(item.tags.clone()).collect();
        // A row for the name, and one for each part of the text.
        let mut rows = vec![(Table::Names, vec![title.clone(), more.clone()])];
        for section in sections(&item.text, usize::MAX) {
            let (text, other) = words(section);
            if !text.is_empty() {
                let more = other.into_iter().chain(more.clone()).collect();
                rows.push((Table::Bodies, vec![title.clone(), text, more]));
            }
        }
        let unwanted = typed
            .not
            .iter()
            .any(|not| rows.iter().any(|(_, row)| not.holds(row)));
        let wanted = rows.iter().any(|(table, row)| {
            let mut terms = typed.terms.iter().filter(|term| !term.soft);
            terms.all(|term| term.expr(*table).holds(row))
                && facts.iter().all(|fact| fact.holds(row))
        });
        wanted && !unwanted
    };
    let all = items(state);
    let found = all.iter().filter(|item| fits(item));
    found
        .map(|item| format!("node:{}{}", item.node, item.part))
        .collect()
}
