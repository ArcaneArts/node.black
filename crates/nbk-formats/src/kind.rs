//! What a file is. Its contents decide where they can, and its name only where
//! they cannot: a picture called `report.pdf` is a picture, and nothing but the
//! name tells Rust from Go.

use crate::source::ReadSeek;
use crate::{Result, archive::zip::Zip, text};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, SeekFrom};

/// What a file is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kind {
    /// What to do with it.
    pub group: Group,
    /// Its media type, such as `image/png`.
    pub media: String,
    /// The language to highlight it as, for text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Kinds of file that are opened in the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Text for people.
    Text,
    /// Markdown.
    Markdown,
    /// A program, or anything else that is written like one.
    Code,
    /// JSON, YAML, TOML and XML.
    Data,
    /// CSV and TSV.
    Table,
    /// A web page.
    Web,
    /// SVG.
    Drawing,
    /// What changed between files.
    Diff,
    /// What a program wrote down.
    Log,
    /// A Jupyter notebook.
    Notebook,
    /// Rich text.
    Rtf,
    /// Word, Excel, PowerPoint and OpenDocument.
    Office,
    /// PDF.
    Pdf,
    /// A picture.
    Picture,
    /// Music and speech.
    Sound,
    /// Moving pictures.
    Video,
    /// A font.
    Font,
    /// One mail.
    Mail,
    /// Many mails.
    Mailbox,
    /// A calendar.
    Calendar,
    /// Contacts.
    Contacts,
    /// Files in a file.
    Archive,
    /// Something else, which can be downloaded.
    Other,
}

/// How much to look at.
const START: u64 = 8192;

/// Finds out what a file is.
pub fn of(mut file: impl ReadSeek, name: &str) -> Result<Kind> {
    file.seek(SeekFrom::Start(0))?;
    let mut start = Vec::new();
    file.by_ref().take(START).read_to_end(&mut start)?;
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if start.starts_with(b"PK\x03\x04") || start.starts_with(b"PK\x05\x06") {
        return Ok(zipped(file, &name));
    }
    if let Some((group, media)) = magic(&start) {
        return Ok(kind(group, media));
    }
    if start.starts_with(b"\x1f\x8b") {
        return Ok(kind(Group::Archive, "application/gzip"));
    }
    if crate::archive::is_tar(&start) {
        return Ok(kind(Group::Archive, "application/x-tar"));
    }
    match readable(&start) {
        Some(text) => Ok(written(&text, &name)),
        // It does not say so in its first bytes, so its name has to agree.
        None if name.ends_with(".tga") => Ok(kind(Group::Picture, "image/x-tga")),
        None => Ok(kind(Group::Other, "application/octet-stream")),
    }
}

/// The same, where it only takes comparing bytes: a file that says what it is in
/// its first ones, and a text in UTF-8. `None` for everything that has to be
/// taken apart or decoded to know, which belongs in a [process of its
/// own](crate::Apart).
///
/// Starting a process takes a hundred times longer than this, and whoever makes
/// the search index does it for every file there is.
pub fn at_a_glance(start: &[u8], name: &str) -> Option<Kind> {
    let start = &start[..start.len().min(START as usize)];
    if start.starts_with(b"PK") {
        return None;
    }
    if let Some((group, media)) = magic(start) {
        return Some(kind(group, media));
    }
    // What was cut off may end in the middle of a letter.
    let text = match std::str::from_utf8(start) {
        Ok(text) => text,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&start[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    // Zeros are in no text, unless it is one with two bytes for each letter.
    if text.contains('\0') {
        return None;
    }
    of(io::Cursor::new(start), name).ok()
}

fn kind(group: Group, media: &str) -> Kind {
    Kind {
        group,
        media: media.into(),
        language: None,
    }
}

/// What a camera keeps of a photo, with a finished picture inside.
const RAW: &str = "image/x-raw";

/// Files that say what they are in their first bytes.
fn magic(start: &[u8]) -> Option<(Group, &'static str)> {
    use Group::{Font, Office, Other, Pdf, Picture, Rtf, Sound, Video};
    let at = |from: usize, what: &[u8]| start.get(from..).is_some_and(|s| s.starts_with(what));
    let first: [(&[u8], Group, &str); 35] = [
        (b"\x89PNG\r\n\x1a\n", Picture, "image/png"),
        (b"\xff\xd8\xff", Picture, "image/jpeg"),
        (b"GIF87a", Picture, "image/gif"),
        (b"GIF89a", Picture, "image/gif"),
        (b"II*\0", Picture, "image/tiff"),
        (b"MM\0*", Picture, "image/tiff"),
        (b"\0\0\x01\0", Picture, "image/x-icon"),
        (b"\xff\x0a", Picture, "image/jxl"),
        (b"\0\0\0\x0cJXL ", Picture, "image/jxl"),
        (b"8BPS", Picture, "image/vnd.adobe.photoshop"),
        (b"qoif", Picture, "image/qoi"),
        (b"DDS ", Picture, "image/vnd.ms-dds"),
        // The files of cameras that do not begin like a TIFF.
        (b"FUJIFILMCCD-RAW", Picture, RAW),
        (b"IIRO", Picture, RAW),
        (b"IIRS", Picture, RAW),
        (b"MMOR", Picture, RAW),
        (b"IIU\0", Picture, RAW),
        (b"{\\rtf", Rtf, "application/rtf"),
        (b"ID3", Sound, "audio/mpeg"),
        (b"fLaC", Sound, "audio/flac"),
        (b"MThd", Sound, "audio/midi"),
        (b"FORM", Sound, "audio/aiff"),
        (b"\x1a\x45\xdf\xa3", Video, "video/webm"),
        (b"\0\x01\0\0\0", Font, "font/ttf"),
        (b"true\0", Font, "font/ttf"),
        (b"OTTO", Font, "font/otf"),
        (b"wOFF", Font, "font/woff"),
        (b"wOF2", Font, "font/woff2"),
        (b"ttcf", Font, "font/collection"),
        // Word, Excel and PowerPoint before 2007.
        (
            b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1",
            Office,
            "application/x-ole-storage",
        ),
        (b"SQLite format 3\0", Other, "application/vnd.sqlite3"),
        (b"\x7fELF", Other, "application/x-elf"),
        (b"7z\xbc\xaf\x27\x1c", Other, "application/x-7z-compressed"),
        (b"Rar!\x1a\x07", Other, "application/vnd.rar"),
        (b"\xfd7zXZ\0", Other, "application/x-xz"),
    ];
    if let Some((_, group, media)) = first.iter().find(|(what, ..)| start.starts_with(what)) {
        return Some((*group, media));
    }
    if at(0, b"RIFF") {
        return match start.get(8..12)? {
            b"WEBP" => Some((Picture, "image/webp")),
            b"WAVE" => Some((Sound, "audio/wav")),
            b"AVI " => Some((Video, "video/x-msvideo")),
            _ => None,
        };
    }
    if at(0, b"BM") && start.get(6..10) == Some(&[0; 4]) {
        return Some((Picture, "image/bmp"));
    }
    if at(0, b"OggS") {
        let video = start.windows(6).any(|w| w == b"theora");
        return Some(match video {
            true => (Video, "video/ogg"),
            false => (Sound, "audio/ogg"),
        });
    }
    // The simplest pictures there are: `P6 640 480 255`.
    if let [b'P', b'1'..=b'7', space, next, ..] = start
        && space.is_ascii_whitespace()
        && (next.is_ascii_digit() || matches!(next, b'#' | b'W'))
    {
        return Some((Picture, "image/x-portable-anymap"));
    }
    // A few bytes may stand before it.
    if start.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return Some((Pdf, "application/pdf"));
    }
    if at(4, b"ftyp") {
        return Some(match start.get(8..12)? {
            b"avif" | b"avis" => (Picture, "image/avif"),
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1" => {
                (Picture, "image/heic")
            }
            b"crx " => (Picture, RAW),
            b"M4A " | b"M4B " => (Sound, "audio/mp4"),
            b"qt  " => (Video, "video/quicktime"),
            _ => (Video, "video/mp4"),
        });
    }
    // MP3 and AAC without anything in front: twelve bits that are all set.
    let [first, second, third, ..] = start else {
        return None;
    };
    let real = *third != 0xff && third >> 4 != 0;
    match (first, second & 0xf6) {
        (0xff, 0xf0) if real => Some((Sound, "audio/aac")),
        (0xff, 0xf2 | 0xf4 | 0xf6) if real => Some((Sound, "audio/mpeg")),
        _ => None,
    }
}

/// Many formats are a zip underneath.
fn zipped(file: impl ReadSeek, name: &str) -> Kind {
    let Ok(mut zip) = Zip::open(file) else {
        return kind(Group::Archive, "application/zip");
    };
    let says = zip.find("mimetype").map(|at| zip.read(at, 200));
    let says = says.and_then(Result::ok).unwrap_or_default();
    of_zip(zip.names(), &String::from_utf8_lossy(&says), name)
}

/// What a zip is, by the names of what is in it, for whoever has read only its
/// list. `says` is what stands in its file `mimetype`, if it has one.
pub fn of_zip<'a>(names: impl Iterator<Item = &'a str> + Clone, says: &str, name: &str) -> Kind {
    let says = says.trim();
    if says.starts_with("application/vnd.oasis.opendocument.") {
        return kind(Group::Office, says);
    }
    if says == "application/epub+zip" {
        return kind(Group::Archive, says);
    }
    let has = |part: &str| {
        let mut names = names.clone();
        names.any(|n| n.trim_start_matches('/').eq_ignore_ascii_case(part))
    };
    // Apple's own. We cannot read them, but most have a picture inside.
    if has("Index/Document.iwa") {
        let name = name.to_ascii_lowercase();
        let media = match name.rsplit('.').next() {
            Some("numbers") => "application/vnd.apple.numbers",
            Some("key") => "application/vnd.apple.keynote",
            _ => "application/vnd.apple.pages",
        };
        return kind(Group::Other, media);
    }
    let office = "application/vnd.openxmlformats-officedocument";
    for (part, what) in [
        ("word/document.xml", "wordprocessingml.document"),
        ("xl/workbook.xml", "spreadsheetml.sheet"),
        ("ppt/presentation.xml", "presentationml.presentation"),
    ] {
        if has(part) {
            return kind(Group::Office, &format!("{office}.{what}"));
        }
    }
    kind(Group::Archive, "application/zip")
}

/// The start of a text, or `None` if it is not one.
fn readable(start: &[u8]) -> Option<String> {
    // The end may stand in the middle of a letter.
    let end = (0..4).map(|n| start.len().saturating_sub(n));
    let whole = end
        .map(|n| &start[..n])
        .find(|s| std::str::from_utf8(s).is_ok());
    let found = text::decode(whole.unwrap_or(start));
    let odd =
        |c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\x0c' | '\x1b' | '\x08');
    let odd = found
        .text
        .chars()
        .filter(|c| odd(*c) || *c == '\u{fffd}')
        .count();
    (odd * 50 <= found.text.chars().count()).then_some(found.text)
}

/// A file with text in it.
fn written(text: &str, name: &str) -> Kind {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let start = text.trim_start();
    let begins = |what: &str| {
        let start = start.get(..what.len());
        start.is_some_and(|s| s.eq_ignore_ascii_case(what))
    };
    let clear = [
        ("BEGIN:VCALENDAR", Group::Calendar, "text/calendar"),
        ("BEGIN:VCARD", Group::Contacts, "text/vcard"),
        ("<!DOCTYPE html", Group::Web, "text/html"),
        ("<html", Group::Web, "text/html"),
        ("<svg", Group::Drawing, "image/svg+xml"),
    ];
    if let Some((_, group, media)) = clear.iter().find(|(what, ..)| begins(what)) {
        return kind(*group, media);
    }
    if begins("<?xml") && text.contains("<svg") {
        return kind(Group::Drawing, "image/svg+xml");
    }
    if let Some((_, group, media, language)) = NAMED
        .iter()
        .find(|(ends, ..)| ends.split(' ').any(|e| e == ending))
    {
        return Kind {
            group: *group,
            media: (*media).into(),
            language: (!language.is_empty()).then(|| (*language).to_owned()),
        };
    }
    if let Some(language) = language(name, ending, start) {
        return Kind {
            group: Group::Code,
            media: "text/plain".into(),
            language: Some(language.into()),
        };
    }
    // No ending that helps, so look at how it is written.
    if begins("From ") && text.lines().nth(1).is_some_and(|l| l.contains(':')) {
        return kind(Group::Mailbox, "application/mbox");
    }
    let mail = [
        "Return-Path:",
        "Received:",
        "Delivered-To:",
        "MIME-Version:",
        "Message-ID:",
    ];
    if mail.iter().any(|m| begins(m)) {
        return kind(Group::Mail, "message/rfc822");
    }
    if begins("diff --git ") || begins("--- ") && text.contains("\n+++ ") {
        return kind(Group::Diff, "text/x-diff");
    }
    if begins("<?xml") {
        return data("application/xml", "xml");
    }
    let json = begins("{") || begins("[");
    if json && serde_json::from_str::<serde_json::Value>(text).is_ok() {
        return data("application/json", "json");
    }
    kind(Group::Text, "text/plain")
}

fn data(media: &str, language: &str) -> Kind {
    Kind {
        group: Group::Data,
        media: media.into(),
        language: Some(language.into()),
    }
}

/// Endings that say what to do: endings, group, media type and language.
const NAMED: &[(&str, Group, &str, &str)] = &[
    (
        "md markdown mdown mkd",
        Group::Markdown,
        "text/markdown",
        "markdown",
    ),
    ("mdx", Group::Markdown, "text/markdown", "markdown"),
    ("txt text", Group::Text, "text/plain", ""),
    (
        "json geojson webmanifest har",
        Group::Data,
        "application/json",
        "json",
    ),
    (
        "jsonc json5 jsonl ndjson",
        Group::Data,
        "application/json",
        "json",
    ),
    ("yaml yml", Group::Data, "application/yaml", "yaml"),
    ("toml", Group::Data, "application/toml", "toml"),
    (
        "xml xsd xsl xslt rss atom plist gpx kml",
        Group::Data,
        "application/xml",
        "xml",
    ),
    ("csv", Group::Table, "text/csv", ""),
    ("tsv tab", Group::Table, "text/tab-separated-values", ""),
    ("html htm xhtml", Group::Web, "text/html", "html"),
    ("svg", Group::Drawing, "image/svg+xml", "xml"),
    ("diff patch", Group::Diff, "text/x-diff", "diff"),
    ("log", Group::Log, "text/plain", ""),
    ("ipynb", Group::Notebook, "application/x-ipynb+json", "json"),
    ("eml", Group::Mail, "message/rfc822", ""),
    ("mbox mbx", Group::Mailbox, "application/mbox", ""),
    ("ics ical ifb", Group::Calendar, "text/calendar", ""),
    ("vcf vcard", Group::Contacts, "text/vcard", ""),
];

/// The language of a program: by its whole name, its ending, or its first line.
fn language(name: &str, ending: &str, start: &str) -> Option<&'static str> {
    let find = |list: &[(&'static str, &str)], word: &str| {
        let known = list
            .iter()
            .find(|(_, all)| all.split(' ').any(|a| a == word));
        known.map(|(language, _)| *language)
    };
    if let Some(found) = find(NAMES, name) {
        return Some(found);
    }
    if let Some(found) = find(ENDINGS, ending).filter(|_| !ending.is_empty()) {
        return Some(found);
    }
    let line = start.strip_prefix("#!")?.lines().next()?;
    let mut words = line.split(['/', ' ', '\t']).filter(|w| !w.is_empty()).rev();
    words.find_map(|word| {
        let bare = word.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        find(PROGRAMS, bare)
    })
}

const NAMES: &[(&str, &str)] = &[
    ("dockerfile", "dockerfile containerfile"),
    ("makefile", "makefile gnumakefile"),
    ("cmake", "cmakelists.txt"),
    (
        "ruby",
        "gemfile rakefile podfile vagrantfile brewfile fastfile",
    ),
    ("groovy", "jenkinsfile"),
    ("toml", "cargo.lock"),
    ("ini", ".gitconfig .editorconfig .npmrc .gitmodules"),
    (
        "shell",
        ".bashrc .zshrc .profile .bash_profile .zprofile .env",
    ),
    (
        "text",
        ".gitignore .dockerignore .gitattributes license readme authors codeowners",
    ),
];

const PROGRAMS: &[(&str, &str)] = &[
    ("shell", "sh bash zsh dash ksh fish"),
    ("python", "python pypy"),
    ("javascript", "node bun"),
    ("typescript", "deno ts-node tsx"),
    ("ruby", "ruby"),
    ("perl", "perl"),
    ("php", "php"),
    ("lua", "lua"),
    ("swift", "swift"),
    ("r", "rscript"),
];

const ENDINGS: &[(&str, &str)] = &[
    ("asm", "asm s"),
    ("bat", "bat cmd"),
    ("c", "c h"),
    ("clojure", "clj cljs cljc edn"),
    ("cmake", "cmake"),
    ("cpp", "cc cpp cxx c++ hpp hh hxx ino"),
    ("csharp", "cs csx"),
    ("css", "css"),
    ("dart", "dart"),
    ("elixir", "ex exs"),
    ("elm", "elm"),
    ("erlang", "erl hrl"),
    ("fsharp", "fs fsi fsx"),
    ("glsl", "glsl vert frag wgsl"),
    ("go", "go"),
    ("graphql", "graphql gql"),
    ("groovy", "groovy gradle"),
    ("haskell", "hs lhs"),
    ("hcl", "hcl tf tfvars"),
    ("ini", "ini cfg conf properties desktop service"),
    ("java", "java"),
    ("javascript", "js mjs cjs jsx"),
    ("julia", "jl"),
    ("kotlin", "kt kts"),
    ("latex", "tex sty cls bib"),
    ("less", "less"),
    ("lisp", "lisp el scm rkt"),
    ("lua", "lua"),
    ("makefile", "mk mak"),
    ("matlab", "m"),
    ("nix", "nix"),
    ("objective-c", "mm"),
    ("ocaml", "ml mli"),
    ("pascal", "pas pp"),
    ("perl", "pl pm"),
    ("php", "php phtml"),
    ("powershell", "ps1 psm1 psd1"),
    ("protobuf", "proto"),
    ("python", "py pyi pyw"),
    ("r", "r rmd"),
    ("ruby", "rb erb rake gemspec"),
    ("rust", "rs"),
    ("sass", "scss sass"),
    ("scala", "scala sc sbt"),
    ("shell", "sh bash zsh fish ksh env"),
    ("solidity", "sol"),
    ("sql", "sql"),
    ("svelte", "svelte"),
    ("swift", "swift"),
    ("toml", "lock"),
    ("typescript", "ts mts cts tsx"),
    ("vb", "vb vbs"),
    ("verilog", "v sv svh"),
    ("vhdl", "vhd vhdl"),
    ("vue", "vue"),
    ("zig", "zig"),
];
