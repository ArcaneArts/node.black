//! The core works for kinds of node it knows nothing about. The moment it names
//! one, that stops being true.

use std::path::{Path, PathBuf};

const KINDS: [&str; 17] = [
    "calendar",
    "mail",
    "inbox",
    "repository",
    "repo",
    "git",
    "chat",
    "channel",
    "markdown",
    "spreadsheet",
    "wiki",
    "kanban",
    "document",
    "photo",
    "video",
    "contact",
    "note",
];

fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_kind_of_node_is_named() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut names: Vec<String> = KINDS.map(str::to_owned).into();
    // `drivers/example-note` adds a word to look for by being there.
    for entry in std::fs::read_dir(root.join("drivers")).unwrap() {
        let folder = entry.unwrap().file_name().into_string().unwrap();
        let words = folder.split('-').map(str::to_owned);
        // These are the core's own as well. Whoever is at the other end sits at a
        // computer, and so does the server.
        let ours = ["example", "users", "files", "computer"];
        names.extend(words.filter(|word| !ours.contains(&word.as_str())));
    }
    let mut files = Vec::new();
    for ours in ["crates/nbk-core/src", "crates/nbk-tree/src"] {
        let folder = root.join(ours);
        if folder.exists() {
            sources(&folder, &mut files);
        }
    }
    assert!(files.len() > 5, "looked in the wrong place");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap().to_lowercase();
        for (n, line) in text.lines().enumerate() {
            // `broadcast::channel` is what somebody else called it.
            let ours = line.split("::").enumerate().flat_map(|(n, part)| {
                let mut words = part.split(|c: char| !c.is_alphanumeric());
                if n > 0 {
                    words.next();
                }
                words
            });
            for word in ours {
                // Also in the plural.
                let one = word.strip_suffix('s').unwrap_or(word);
                let named = names.iter().any(|name| name == word || name == one);
                assert!(!named, "{}:{} names {word}", file.display(), n + 1);
            }
        }
    }
}
