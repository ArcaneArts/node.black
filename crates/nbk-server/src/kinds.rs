//! What a file is, by the ending of its name, and how a browser may show it.
//!
//! A file can come from a stranger, and it is served from the same address as
//! the app. So this is a list of what is known to be harmless, and everything
//! else is a download. No file is ever sent as a script or a style sheet: if a
//! page of ours had a hole, a file would otherwise be a way to run code in it.

/// How a browser may show something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Show {
    /// The browser draws it by itself, and nothing in it can run.
    Plain,
    /// Pages that could hold code. Only in a sandbox, with no way out.
    Boxed,
    /// Not at all.
    Save,
}

/// The type of a file, and how to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kind {
    /// For the `Content-Type` header.
    pub(crate) mime: &'static str,
    /// How to show it.
    pub(crate) show: Show,
}

const TEXT: &str = "text/plain; charset=utf-8";

/// Finds out by the name.
pub(crate) fn of(name: &str) -> Kind {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let ending = ending.to_ascii_lowercase();
    let (mime, show) = match ending.as_str() {
        "png" | "apng" => ("image/png", Show::Plain),
        "jpg" | "jpeg" | "jfif" => ("image/jpeg", Show::Plain),
        "gif" => ("image/gif", Show::Plain),
        "webp" => ("image/webp", Show::Plain),
        "avif" => ("image/avif", Show::Plain),
        "heic" => ("image/heic", Show::Plain),
        "heif" => ("image/heif", Show::Plain),
        "bmp" => ("image/bmp", Show::Plain),
        "ico" => ("image/x-icon", Show::Plain),
        "tif" | "tiff" => ("image/tiff", Show::Plain),
        "mp4" | "m4v" => ("video/mp4", Show::Plain),
        "mov" => ("video/quicktime", Show::Plain),
        "webm" => ("video/webm", Show::Plain),
        "ogv" => ("video/ogg", Show::Plain),
        "mkv" => ("video/x-matroska", Show::Plain),
        "3gp" => ("video/3gpp", Show::Plain),
        "avi" => ("video/x-msvideo", Show::Plain),
        "mp3" => ("audio/mpeg", Show::Plain),
        "m4a" => ("audio/mp4", Show::Plain),
        "aac" => ("audio/aac", Show::Plain),
        "ogg" | "oga" | "opus" => ("audio/ogg", Show::Plain),
        "wav" => ("audio/wav", Show::Plain),
        "flac" => ("audio/flac", Show::Plain),
        "weba" => ("audio/webm", Show::Plain),
        "aif" | "aiff" => ("audio/aiff", Show::Plain),
        "caf" => ("audio/x-caf", Show::Plain),
        "pdf" => ("application/pdf", Show::Plain),
        "html" | "htm" | "xhtml" => ("text/html; charset=utf-8", Show::Boxed),
        "svg" => ("image/svg+xml", Show::Boxed),
        "json" | "ipynb" | "webmanifest" => ("application/json", Show::Plain),
        "md" | "markdown" => ("text/markdown; charset=utf-8", Show::Plain),
        "csv" => ("text/csv; charset=utf-8", Show::Save),
        "tsv" => ("text/tab-separated-values; charset=utf-8", Show::Save),
        "ics" => ("text/calendar; charset=utf-8", Show::Save),
        "vcf" => ("text/vcard; charset=utf-8", Show::Save),
        "rtf" => ("application/rtf", Show::Save),
        "eml" => ("message/rfc822", Show::Save),
        "zip" => ("application/zip", Show::Save),
        "woff" => ("font/woff", Show::Save),
        "woff2" => ("font/woff2", Show::Save),
        "ttf" => ("font/ttf", Show::Save),
        "otf" => ("font/otf", Show::Save),
        "docx" => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Show::Save,
        ),
        "xlsx" => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Show::Save,
        ),
        "pptx" => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            Show::Save,
        ),
        "odt" => ("application/vnd.oasis.opendocument.text", Show::Save),
        // Code, and XML with it, because a browser would run a style sheet in
        // that. All of it is text to look at.
        "txt" | "text" | "log" | "xml" | "xsl" | "rss" | "atom" | "yaml" | "yml" | "toml"
        | "ini" | "cfg" | "conf" | "env" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "tsx"
        | "css" | "scss" | "less" | "vue" | "svelte" | "rs" | "go" | "py" | "rb" | "php"
        | "java" | "kt" | "swift" | "dart" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "m"
        | "mm" | "zig" | "lua" | "pl" | "r" | "jl" | "ex" | "exs" | "erl" | "hs" | "ml"
        | "scala" | "clj" | "sql" | "graphql" | "proto" | "sh" | "bash" | "zsh" | "fish"
        | "ps1" | "bat" | "diff" | "patch" | "tex" | "rst" | "adoc" | "org" | "srt" | "vtt"
        | "lock" | "gradle" | "cmake" | "dockerfile" | "gitignore" | "editorconfig" => {
            (TEXT, Show::Plain)
        }
        _ => ("application/octet-stream", Show::Save),
    };
    Kind { mime, show }
}

/// Whether it gets smaller by compressing it.
pub(crate) fn shrinks(mime: &str) -> bool {
    let mime = mime.split(';').next().unwrap_or_default().trim();
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/javascript"
                | "application/manifest+json"
                | "application/rtf"
                | "application/wasm"
                | "image/svg+xml"
                | "image/bmp"
                | "message/rfc822"
        )
}

/// The ending to ask a driver for, if somebody wants a file as another type.
pub(crate) fn ending(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "text/html" => "html",
        "text/markdown" => "md",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "text/calendar" => "ics",
        "text/vcard" => "vcf",
        "application/json" => "json",
        "application/pdf" => "pdf",
        "application/rtf" | "text/rtf" => "rtf",
        "message/rfc822" => "eml",
        "image/svg+xml" => "svg",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_from_a_stranger_can_run() {
        let endings = [
            "js", "mjs", "cjs", "css", "html", "HTM", "xhtml", "svg", "SVG", "xml", "xsl", "wasm",
            "swf", "jar", "exe", "mht", "mhtml", "shtml", "hta", "", "js ", "html.", "js/",
        ];
        for ending in endings {
            let kind = of(&format!("a.{ending}"));
            let runs = ["script", "css", "wasm", "xml"];
            let code = runs.iter().any(|r| kind.mime.contains(r));
            assert!(!code || kind.show == Show::Boxed, "{ending}: {kind:?}");
            if kind.mime.contains("html") {
                assert_eq!(kind.show, Show::Boxed, "{ending}");
            }
        }
    }

    #[test]
    fn known_and_unknown_names() {
        assert_eq!(of("Holiday.JPG").mime, "image/jpeg");
        assert_eq!(of("main.rs").mime, TEXT);
        assert_eq!(of("no ending").show, Show::Save);
        assert_eq!(of(".mp4").mime, "video/mp4");
        assert!(shrinks("text/html; charset=utf-8") && !shrinks("video/mp4"));
    }
}
