//! What the labels in an export from Gmail mean.
//!
//! Google writes them in the language of the account, and its own look like
//! anybody's: `Inbox`, `Unread`, `Opened`. What nobody has told us about yet stays
//! a label, so nothing is lost.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

/// Each name in capitals, and what it is.
static NAMES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let lines = include_str!("labels.txt").lines();
    let lines = lines.filter(|line| !line.starts_with('#'));
    let all = lines.filter_map(|line| line.split_once('\t'));
    all.flat_map(|(is, names)| names.split('\t').map(move |name| (name, is)))
        .collect()
});

/// Where Gmail sorts mail by itself. Nobody chose these.
const SORTED: &[&str] = &[
    "PERSONAL",
    "SOCIAL",
    "PROMOTIONS",
    "UPDATES",
    "FORUMS",
    "PURCHASES",
    "RESERVATIONS",
];

/// Where a message was, and how it was marked.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Was {
    pub folders: BTreeSet<&'static str>,
    pub unread: bool,
    pub starred: bool,
    /// The labels that people made.
    pub labels: Vec<String>,
}

pub(crate) fn was(labels: &[String]) -> Was {
    let mut out = Was::default();
    for label in labels {
        let name = label.to_uppercase();
        let sorted = name.strip_prefix("CATEGORY ");
        if sorted.is_some_and(|by| SORTED.contains(&by)) {
            continue;
        }
        match NAMES.get(name.as_str()).copied() {
            Some("inbox") => drop(out.folders.insert("inbox")),
            Some("sent") => drop(out.folders.insert("sent")),
            Some("draft") => drop(out.folders.insert("drafts")),
            Some("spam") => drop(out.folders.insert("spam")),
            Some("trash") => drop(out.folders.insert("trash")),
            Some("starred") => out.starred = true,
            Some("unread") => out.unread = true,
            Some(_) => {}
            None => out.labels.push(label.clone()),
        }
    }
    // Whatever was thrown away is nowhere else.
    for away in ["trash", "spam"] {
        if out.folders.contains(away) {
            out.folders = [away].into();
        }
    }
    if out.folders.is_empty() {
        out.folders.insert("archive");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(labels: &[&str]) -> Was {
        let labels: Vec<_> = labels.iter().map(|l| (*l).to_owned()).collect();
        was(&labels)
    }

    #[test]
    fn labels_say_where_a_message_was() {
        let was = of(&["Inbox", "Important", "Unread", "Category Updates", "Boats"]);
        assert_eq!(was.folders, ["inbox"].into());
        assert!(was.unread && !was.starred);
        assert_eq!(was.labels, ["Boats"]);
        let was = of(&["Archived", "Opened", "Starred"]);
        assert_eq!((was.folders, was.starred), (["archive"].into(), true));
        assert_eq!(of(&["Sent", "Inbox"]).folders, ["inbox", "sent"].into());
        assert_eq!(of(&["Inbox", "Trash"]).folders, ["trash"].into());
        // Somebody made these, even if they look like Google's.
        let own = ["Category planning", "Inbox zero", "Sent to Lee"];
        assert_eq!(of(&own).labels, own);
    }

    #[test]
    fn and_in_the_language_of_the_account() {
        let was = of(&["Posteingang", "Ungelesen", "Markiert", "Büro"]);
        assert_eq!(was.folders, ["inbox"].into());
        assert!(was.unread && was.starred);
        assert_eq!(was.labels, ["Büro"]);
        assert_eq!(of(&["Boîte de réception"]).folders, ["inbox"].into());
        assert_eq!(of(&["Recibidos"]).folders, ["inbox"].into());
        assert_eq!(of(&["受信トレイ"]).folders, ["inbox"].into());
        // Nobody told us this one, so it stays to be seen.
        assert_eq!(of(&["Aperto"]).labels, ["Aperto"]);
    }

    #[test]
    fn every_name_is_one_thing_and_in_capitals() {
        let names = include_str!("labels.txt").lines();
        let names = names.filter(|l| !l.starts_with('#'));
        let names: Vec<_> = names.flat_map(|l| l.split('\t').skip(1)).collect();
        assert!(names.len() > 400);
        assert_eq!(names.len(), NAMES.len(), "one of them is there twice");
        for name in names {
            assert_eq!(name, name.to_uppercase());
        }
    }
}
