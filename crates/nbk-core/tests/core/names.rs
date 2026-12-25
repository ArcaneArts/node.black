use nbk_core::{LONGEST_NAME, check_name, free_name, name_key};

#[test]
fn ordinary_names_are_fine() {
    let long = "a".repeat(LONGEST_NAME);
    for name in [
        "README.md",
        ".env",
        "a",
        "日本語",
        "plan (2).md",
        "👩‍👩‍👧 family",
        "❤️ and ❤️‍🔥",
        "1️⃣ first",
        "🏴󠁧󠁢󠁳󠁣󠁴󠁿 trip",
        "می‌خواهم",
        " x",
        "a:b",
        &long,
    ] {
        assert_eq!(check_name(name), Ok(()), "{name:?}");
    }
}

#[test]
fn names_that_cause_trouble_are_not() {
    let long = "é".repeat(LONGEST_NAME / 2 + 1);
    for name in [
        "",
        "  ",
        ".",
        "..",
        "a/b",
        "a\0",
        "a\nb",
        "a\u{7f}",
        "photo\u{202e}gpj.exe",
        "dana\u{200b}",
        "da\u{200d}na",
        "\u{feff}dana",
        "dana\u{3164}",
        "dana\u{fe0f}",
        "dana\u{e0061}",
        &long,
    ] {
        assert!(check_name(name).is_err(), "{name:?} was allowed");
    }
}

#[test]
fn names_that_are_one_file_on_a_mac_have_one_key() {
    for (one, other) in [
        ("README", "readme"),
        ("caf\u{e9}", "cafe\u{301}"),
        ("CAF\u{c9}", "cafe\u{301}"),
        ("ΟΔΟΣ", "οδος"),
        ("οδοσ", "οδος"),
        // All of these were tried on a Mac's own disk.
        ("Masse", "Maße"),
        ("straße", "STRASSE"),
        ("\u{1e9e}", "ß"),
        ("\u{17f}un", "sun"),
        ("\u{fb01}le", "file"),
        ("α\u{345}", "αι"),
        ("\u{130}", "i\u{307}"),
        ("\u{390}", "\u{1fd3}"),
        ("\u{2126}", "ω"),
    ] {
        assert_eq!(name_key(one), name_key(other), "{one} and {other}");
    }
    for (one, other) in [
        ("a", "b"),
        ("cafe", "café"),
        ("a b", "ab"),
        ("mase", "Maße"),
    ] {
        assert_ne!(name_key(one), name_key(other), "{one} and {other}");
    }
}

#[test]
fn a_free_name_keeps_the_ending_and_fits() {
    let taken = |all: &'static [&'static str]| move |key: &str| all.contains(&key);
    assert_eq!(free_name("Plan.md", taken(&[])), "Plan.md");
    assert_eq!(
        free_name("Plan.md", taken(&["plan.md", "plan 2.md"])),
        "Plan 3.md"
    );
    assert_eq!(free_name(".env", taken(&[".env"])), ".env 2");
    assert_eq!(
        free_name("v1.2 last call", taken(&["v1.2 last call"])),
        "v1.2 last call 2"
    );
    let long = format!("{}.md", "é".repeat(126));
    let free = free_name(&long, |key| key == name_key(&long));
    assert!(
        free.ends_with(" 2.md") && check_name(&free).is_ok(),
        "{free}"
    );
}
