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

/// `1 file`, `3 files`.
pub(crate) fn count(of: usize, one: &str) -> String {
    match of {
        1 => format!("1 {one}"),
        _ => format!("{of} {one}s"),
    }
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
pub(crate) fn problem(files: &[&str], why: &Why) -> (String, String) {
    let one = files.first().copied().unwrap_or_default();
    let name = match files.len() {
        1 => one.rsplit('/').next().unwrap_or(one).to_owned(),
        many => count(many, "file"),
    };
    let several = files.len() != 1;
    let (it, is) = if several {
        ("Them", "are")
    } else {
        ("It", "is")
    };
    let they = if several { "They" } else { "It" };
    let why = match why {
        Why::Name if several => {
            format!(
                "{} cannot have files with these names.",
                sentence_start(HERE)
            )
        }
        Why::Name => format!(
            "{} cannot have a file with this name.",
            sentence_start(HERE)
        ),
        Why::TooLong => format!(
            "The {} too long for this disk.",
            if several { "names are" } else { "name is" }
        ),
        Why::SameName(other) => format!(
            "For {HERE} this is the same name as {}.",
            other.rsplit('/').next().unwrap_or(other)
        ),
        Why::Leads => format!(
            "{they} only {} to something else.",
            if several { "lead" } else { "leads" }
        ),
        Why::Repository => {
            format!("{they} {is} a Git repository, which has its own place in node.black.")
        }
        Why::NotAllowed => format!(
            "{} does not let node.black open {}.",
            sentence_start(HERE),
            it.to_lowercase()
        ),
        Why::Elsewhere => format!("{they} {is} in another cloud and not on this disk."),
    };
    (name, why)
}

fn sentence_start(text: &str) -> String {
    let whole = sentence(text);
    whole.trim_end_matches('.').to_owned()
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
