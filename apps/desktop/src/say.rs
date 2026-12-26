//! Words. One place says what went wrong, so the tray, its tooltip and a notice say the same.

use crate::Why;
use nbk_core::{Error, Level};
use std::path::Path;

/// What to call this computer in a sentence.
pub(crate) const HERE: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};

/// Where the icon is, in a sentence.
pub(crate) const TRAY: &str = if cfg!(target_os = "macos") {
    "in the menu bar"
} else {
    "beside the clock"
};

/// The same at the start of one.
pub(crate) fn here() -> String {
    sentence(HERE).trim_end_matches('.').to_owned()
}

/// `1 file`, `3 files`.
pub(crate) fn count(of: usize, one: &str) -> String {
    match of {
        1 => format!("1 {one}"),
        _ => format!("{of} {one}s"),
    }
}

/// How a repository on this disk is doing.
pub(crate) fn checkout(own: &nbk_sync::OwnState) -> Option<String> {
    let about = |name: &str| own.about[name].as_u64();
    if let Some(percent) = about("coming") {
        return Some(format!("Coming, {percent}%"));
    }
    let some = |name, one: &str| {
        let many = usize::try_from(about(name)?)
            .ok()
            .filter(|many| *many > 0)?;
        Some(count(many, one))
    };
    let parts: Vec<String> = [
        some("commits", "commit"),
        some("files", "changed file"),
        some("stashes", "stash").map(|text| text.replace("stashs", "stashes")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !parts.is_empty() {
        return Some(format!("{} not pushed", parts.join(", ")));
    }
    let branch = own.about["branch"].as_str()?;
    Some(format!("On {branch}"))
}

/// A name that fits. What is left out is in the middle, because the ending says what it is.
pub(crate) fn short(name: &str) -> String {
    const START: usize = 40;
    const END: usize = 14;
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= START + END + 1 {
        return name.to_owned();
    }
    let start: String = letters[..START].iter().collect();
    let end: String = letters[letters.len() - END..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// The first letter large, for a sentence that starts with a name from elsewhere.
pub(crate) fn sentence(text: &str) -> String {
    let mut rest = text.chars();
    let first = rest
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let ends = text.ends_with(['.', '!', '?']);
    format!("{first}{}{}", rest.as_str(), if ends { "" } else { "." })
}

/// Why the server did not take a change.
pub(crate) fn refused(why: &Error) -> String {
    match why {
        Error::SignedOut => "You are signed out.".into(),
        Error::CutOff => "This computer was cut off from your account.".into(),
        Error::Prove => "Show in the app that it is you first.".into(),
        Error::NotFound { .. } => "It is not on the server any more.".into(),
        Error::NoAccess {
            needs: Level::Admin,
        } => "Only an Admin can do that.".into(),
        Error::NoAccess {
            needs: Level::Write,
        } => "You can only read it.".into(),
        Error::NoAccess { .. } => "You cannot open it any more.".into(),
        Error::Taken { name } => format!("Something called {name} is there already."),
        Error::Conflict { .. } => "Somebody else changed it first.".into(),
        Error::Full { what } => format!("There is no room left in {what}."),
        Error::Unavailable { .. } => "The server is not answering.".into(),
        Error::Unsupported { .. } => "The server cannot do that with it.".into(),
        Error::BadInput { why, .. } | Error::Refused { why } => sentence(why),
        Error::Broken { why } => format!("Something is broken in node.black: {}", sentence(why)),
    }
}

/// What is wrong with files. `files` has all of them with the same problem in one folder.
pub(crate) fn problem(files: &[&Path], why: &Why) -> (String, String) {
    let one = files.first().copied().unwrap_or(Path::new(""));
    let several = files.len() != 1;
    let name = match several {
        true => count(files.len(), "file"),
        false => one
            .file_name()
            .unwrap_or(one.as_os_str())
            .to_string_lossy()
            .into_owned(),
    };
    let here = here();
    // `It is` or `They are`, and so on.
    let of = |one: &'static str, many: &'static str| if several { many } else { one };
    let they_are = of("It is", "They are");
    let they = of("it", "them");
    let why = match why {
        Why::Name(why) if several => {
            format!("Not every computer can have these names. The first one {why}.")
        }
        Why::Name(why) => format!("Not every computer can have this name. It {why}."),
        Why::TooLong => format!(
            "{} too long for {HERE}.",
            of("The path to it is", "The paths to them are")
        ),
        Why::Link => format!(
            "{} to another place, and {} here.",
            of("It only leads", "They only lead"),
            of("stays", "stay")
        ),
        Why::NotAFile => format!("There is nothing in {they} to send."),
        Why::InTheCloud => {
            format!("{they_are} in another cloud and not on this disk. Opening {they} once helps.")
        }
        Why::NotAllowed => format!("{here} does not let node.black open {they}."),
        Why::Repository => format!(
            "{they_are} {}, and Git keeps those in step.",
            of("a Git repository", "Git repositories")
        ),
        Why::AnotherDisk => {
            format!("Another disk begins there, so what is in {they} is left alone.")
        }
        Why::InTheWay => format!(
            "{} removed elsewhere, and something in {they} is only on {HERE}.",
            of("It was", "They were")
        ),
        Why::Closed => format!(
            "You cannot open the folder {} in on the server any more. Only {HERE} has {they}.",
            of("it is", "they are")
        ),
        Why::Full => format!(
            "The disk is full, so {} only on the server.",
            of("it is", "they are")
        ),
        Why::Disk(said) => format!("The disk of {HERE} refuses. {}", sentence(said)),
    };
    (name, why)
}

/// How long it still takes, as far as anybody can tell.
pub(crate) fn time_left(seconds: u64) -> String {
    match seconds {
        0..=50 => "Less than a minute left".into(),
        51..=90 => "About a minute left".into(),
        91..=3_300 => format!("About {} minutes left", seconds.div_ceil(60)),
        3_301..=5_400 => "About an hour left".into(),
        5_401..=86_400 => format!("About {} hours left", (seconds + 1_800) / 3_600),
        _ => "More than a day left".into(),
    }
}

/// A path the way people know it: `~/Pictures`.
pub(crate) fn place(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_words_for_how_long() {
        let all = [0, 60, 100, 3_400, 7_200, 100_000].map(time_left);
        assert_eq!(
            all,
            [
                "Less than a minute left",
                "About a minute left",
                "About 2 minutes left",
                "About an hour left",
                "About 2 hours left",
                "More than a day left"
            ]
        );
    }

    #[test]
    fn a_repository_says_what_was_not_pushed() {
        let says = |about: serde_json::Value| {
            checkout(&nbk_sync::OwnState {
                about,
                ..Default::default()
            })
        };
        let of = |commits, files, stashes| {
            let all = serde_json::json!({
                "branch": "main", "commits": commits, "files": files, "stashes": stashes,
            });
            says(all).unwrap()
        };
        assert_eq!(of(0, 0, 0), "On main");
        assert_eq!(of(1, 0, 0), "1 commit not pushed");
        assert_eq!(of(2, 3, 0), "2 commits, 3 changed files not pushed");
        assert_eq!(of(0, 0, 2), "2 stashes not pushed");
        assert_eq!(
            says(serde_json::json!({ "coming": 42 })).unwrap(),
            "Coming, 42%"
        );
        assert_eq!(says(serde_json::Value::Null), None);
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        assert_eq!(short("plan.md"), "plan.md");
        let long = format!("{} final.docx", "é".repeat(300));
        assert_eq!(short(&long), format!("{}…ééé final.docx", "é".repeat(40)));
    }

    #[test]
    #[cfg(unix)]
    fn a_place_in_the_home_folder_is_short() {
        let home = Path::new("/Users/sam");
        assert_eq!(
            place(Path::new("/Users/sam/Pictures"), Some(home)),
            "~/Pictures"
        );
        assert_eq!(
            place(Path::new("/Users/samuel"), Some(home)),
            "/Users/samuel"
        );
        assert_eq!(place(home, Some(home)), "~");
        assert_eq!(place(Path::new("/Volumes/Disk"), None), "/Volumes/Disk");
    }

    /// Whatever the server says, it becomes a sentence somebody can read.
    #[test]
    fn every_error_is_a_sentence() {
        let all = [
            Error::SignedOut,
            Error::CutOff,
            Error::Prove,
            Error::not_found("x"),
            Error::NoAccess { needs: Level::Read },
            Error::NoAccess {
                needs: Level::Write,
            },
            Error::NoAccess {
                needs: Level::Admin,
            },
            Error::bad_input("name", "is too long"),
            Error::refused("the last Admin has to stay"),
            Error::Taken { name: "a".into() },
            Error::Conflict {
                what: "a".into(),
                current: None,
            },
            Error::Full {
                what: "the server".into(),
            },
            Error::unsupported("x"),
            Error::Unavailable {
                what: "the server".into(),
            },
            Error::broken("lost my keys"),
        ];
        for said in all.iter().map(refused) {
            assert!(said.ends_with('.') && !said.contains(".."), "{said}");
            assert!(said.starts_with(|c: char| c.is_uppercase()), "{said}");
        }
    }
}
