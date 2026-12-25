//! What things are called on a disk, and what stays out.

use nbk_core::{LONGEST_NAME, check_name};
use std::ffi::OsStr;
use unicode_normalization::UnicodeNormalization;

/// The folder of ours at the top of each connected one. It has the mark by which
/// we know the folder again, and files on their way in or out.
pub(crate) const OURS: &str = ".node.black";

/// The systems that do not allow every name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum System {
    Windows,
    /// Everything that only forbids the slash.
    Other,
}

impl System {
    pub const THIS: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Other
    };
}

/// The name something gets on a disk. Mostly its own. What the system forbids is
/// replaced with something that looks alike, so people still recognize it.
pub(crate) fn name_on_disk(name: &str, system: System) -> String {
    if system == System::Other {
        return name.to_owned();
    }
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' => '＜',
            '>' => '＞',
            ':' => '：',
            '"' => '＂',
            '\\' => '＼',
            '|' => '｜',
            '?' => '？',
            '*' => '＊',
            c => c,
        })
        .collect();
    // Windows quietly drops these at the end.
    if let Some(last) = out.chars().last().filter(|c| matches!(c, '.' | ' ')) {
        out.pop();
        out.push(if last == '.' { '．' } else { '\u{a0}' });
    }
    let stem = out.split('.').next().unwrap_or_default().trim_end();
    let numbered = |start: &str| {
        let rest = stem.get(..3).filter(|s| s.eq_ignore_ascii_case(start));
        let digit = stem.get(3..).filter(|d| d.len() == 1);
        rest.is_some() && digit.is_some_and(|d| d.as_bytes()[0].is_ascii_digit() && d != "0")
    };
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    if reserved.iter().any(|one| one.eq_ignore_ascii_case(stem))
        || numbered("COM")
        || numbered("LPT")
    {
        out.insert(0, '_');
    }
    out
}

/// A name that every system takes, also for a folder that goes to another
/// computer. Something that looks alike is in the place of what one of them
/// forbids. It can still be too long, or `.` or empty.
pub fn name_anywhere(name: &str) -> String {
    let seen = |c: char| match c {
        '/' => '／',
        c if c.is_control() => ' ',
        c => c,
    };
    let name: String = name.chars().map(seen).collect();
    name_on_disk(&name, System::Windows)
}

/// The name a node gets for something on a disk, or why it cannot have one.
pub(crate) fn name_for_node(name: &OsStr) -> Result<String, String> {
    let Some(name) = name.to_str() else {
        return Err("has a name that is not text".into());
    };
    // A Mac may write é as two characters. Everybody else would take that for
    // another name.
    let name: String = name.nfc().collect();
    match check_name(&name) {
        Ok(()) => Ok(name),
        Err(nbk_core::Error::BadInput { why, .. }) if name.len() > LONGEST_NAME => Err(why),
        Err(e) => Err(e.to_string()),
    }
}

/// Whether the system put something there by itself. A folder with nothing else in
/// it is empty.
pub(crate) fn is_junk(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    const NAMES: &[&str] = &[
        ".DS_Store",
        ".localized",
        "Icon\r",
        "Thumbs.db",
        "ehthumbs.db",
        "desktop.ini",
        ".Spotlight-V100",
        ".Trashes",
        ".TemporaryItems",
        ".DocumentRevisions-V100",
        ".fseventsd",
        ".apdisk",
        "$RECYCLE.BIN",
        "System Volume Information",
        ".directory",
    ];
    // The second kind is what a Mac writes beside each file on a disk that is not
    // its own.
    NAMES.iter().any(|one| one.eq_ignore_ascii_case(name)) || name.starts_with("._")
}

/// Whether something is only there for the system or for a program that is
/// running, and means nothing on another computer.
pub(crate) fn stays_out(name: &OsStr) -> bool {
    if is_junk(name) {
        return true;
    }
    let Some(name) = name.to_str() else {
        return false;
    };
    // What Office and LibreOffice write while a document is open, what Vim does,
    // and downloads that are not done.
    let starts = ["~$", ".~lock.", ".Trash-", ".nfs"];
    let ends = [
        ".crdownload",
        ".part",
        ".partial",
        ".download",
        ".swp",
        ".swx",
    ];
    name.eq_ignore_ascii_case(OURS)
        || starts.iter().any(|start| name.starts_with(start))
        || ends.iter().any(|end| name.ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_windows_forbids_get_ones_that_look_alike() {
        for (name, there) in [
            ("plan.md", "plan.md"),
            ("a:b?.txt", "a：b？.txt"),
            ("con", "_con"),
            ("aux.txt", "_aux.txt"),
            ("Com1.log", "_Com1.log"),
            ("com10.log", "com10.log"),
            ("console", "console"),
            ("end.", "end．"),
            ("end ", "end\u{a0}"),
        ] {
            assert_eq!(name_on_disk(name, System::Windows), there);
            assert_eq!(name_on_disk(name, System::Other), name);
        }
    }

    #[test]
    fn names_from_a_disk_are_made_the_same_everywhere() {
        let two = OsStr::new("Cafe\u{301}.txt");
        assert_eq!(name_for_node(two).unwrap(), "Caf\u{e9}.txt");
        assert!(name_for_node(OsStr::new("a\u{202e}gpj.exe")).is_err());
        assert!(name_for_node(OsStr::new(&"é".repeat(200))).is_err());
        for name in [".DS_Store", "~$plan.docx", "film.mp4.part", ".Node.Black"] {
            assert!(stays_out(OsStr::new(name)), "{name}");
        }
        for name in [".env", "plan.md", "part", ".gitignore", "~notes"] {
            assert!(!stays_out(OsStr::new(name)), "{name}");
        }
    }
}
