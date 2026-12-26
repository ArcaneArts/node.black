//! Links that open the app.
//!
//! Anybody can write one, on any web page or in any mail. So a link only ever leads somewhere: it
//! names a place that is looked at, and never something that is done.

use url::Url;

/// The schemes this app is asked for. The second one is what the server sends people back to after
/// signing in with a browser.
const OURS: [&str; 2] = ["nodeblack", "nbk-main"];
/// The pages a link may lead to, by the first part of the address.
const PAGES: [&str; 3] = ["at", "apps", "node"];
/// What else addresses of a server begin with, as in `route.ts`. Any other word there is the name
/// of the organization, with a path in the tree behind it.
const OTHERS: [&str; 22] = [
    "search", "shared", "notices", "call", "trash", "settings", "invite", "in", "open", "connect",
    "let-in", "sync", "v1", "auth", "dav", "dial", "git", "mcp", "uploads", "assets", "frames",
    ".well-known",
];
/// Longer than any path in the tree can be.
const LONGEST: usize = 8 << 10;

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// An address in the app, such as `/node/k29x`.
    Here(String),
    /// Something on a server this app is not signed in to.
    OtherServer {
        /// Which one, such as `https://files.example.org`.
        server: String,
        /// The address there.
        to: String,
    },
    /// Only the app itself, with no place in it.
    Home,
}

/// Reads a link: `nodeblack:/node/k29x`, `nodeblack:https://files.example.org/node/k29x` or
/// `https://files.example.org/node/k29x`. `server` is where this app is signed in.
///
/// Nothing for a link that is not for us.
pub fn read_link(text: &str, server: Option<&Url>) -> Option<Link> {
    let text = text.trim();
    if text.len() > LONGEST {
        return None;
    }
    // Not with `Url`, which would take the first part of `nodeblack://node/k29x` for a server.
    let (scheme, rest) = text.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    if matches!(scheme.as_str(), "http" | "https") {
        return on_a_server(text, server);
    }
    if !OURS.contains(&scheme.as_str()) {
        return None;
    }
    let inner = rest.trim_start_matches('/');
    let starts = |with: &str| {
        inner
            .get(..with.len())
            .is_some_and(|it| it.eq_ignore_ascii_case(with))
    };
    if starts("https:") || starts("http:") {
        return on_a_server(inner, server);
    }
    Some(address(inner, false).map_or(Link::Home, Link::Here))
}

fn on_a_server(text: &str, ours: Option<&Url>) -> Option<Link> {
    let url = Url::parse(text).ok()?;
    if !url.has_host() || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let mut inner = url.path().trim_start_matches('/').to_owned();
    if let Some(query) = url.query() {
        inner = format!("{inner}?{query}");
    }
    let to = address(&inner, true);
    if ours.is_some_and(|ours| ours.origin() == url.origin()) {
        return Some(to.map_or(Link::Home, Link::Here));
    }
    Some(Link::OtherServer {
        server: url.origin().ascii_serialization(),
        to: to.unwrap_or_else(|| "/".into()),
    })
}

/// An address in the app, put together again from its parts, so that nothing strange in it
/// survives. Nothing if it leads to no page of ours. With `named`, it may begin with the name of
/// the organization, as in the browser.
fn address(text: &str, named: bool) -> Option<String> {
    let text = text.split('#').next().unwrap_or_default();
    let (path, query) = text.split_once('?').unwrap_or((text, ""));
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let first = parts.first()?;
    if !PAGES.contains(first) && (!named || OTHERS.contains(first)) {
        return None;
    }
    let bad = |part: &&str| {
        matches!(*part, "." | "..")
            || part.contains('\\')
            || part.chars().any(|c| c.is_control() || c.is_whitespace())
    };
    if parts.iter().any(bad) || query.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    Some(format!("/{}{query}", parts.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(to: &str) -> Option<Link> {
        Some(Link::Here(to.into()))
    }
    fn read(text: &str) -> Option<Link> {
        let server = Url::parse("https://files.example.org/").unwrap();
        read_link(text, Some(&server))
    }

    #[test]
    fn our_own_links_lead_to_a_page() {
        for link in [
            "nodeblack:/node/k29x",
            "nodeblack://node/k29x",
            "nodeblack:///node/k29x/",
            "NodeBlack:node/k29x",
            "nbk-main:/node/k29x",
            " nodeblack:/node/k29x\n",
            "nodeblack:https://files.example.org/node/k29x",
            "nodeblack://https://files.example.org/node/k29x",
            "https://files.example.org/node/k29x",
            "https://FILES.example.org:443/node/k29x#top",
        ] {
            assert_eq!(read(link), here("/node/k29x"), "{link}");
        }
        assert_eq!(
            read("nodeblack:/at/projects/a%20plan.md?line=12-20"),
            here("/at/projects/a%20plan.md?line=12-20")
        );
        assert_eq!(read("nodeblack:/apps/calendar"), here("/apps/calendar"));
        // As a browser has it. Without a server it could be anything.
        assert_eq!(
            read("https://files.example.org/tidewater/projects/a%20plan.md"),
            here("/tidewater/projects/a%20plan.md")
        );
        assert_eq!(read("nodeblack:/tidewater/projects"), Some(Link::Home));
        assert_eq!(
            read("https://files.example.org/settings"),
            Some(Link::Home)
        );
    }

    #[test]
    fn a_link_to_another_server_says_which() {
        let other = Some(Link::OtherServer {
            server: "https://other.example.org:8443".into(),
            to: "/node/k29x".into(),
        });
        assert_eq!(read("https://other.example.org:8443/node/k29x"), other);
        assert_eq!(
            read("nodeblack:https://other.example.org:8443/node/k29x"),
            other
        );
        // The same name without protection is not the same server.
        assert!(matches!(
            read("http://files.example.org/node/k29x"),
            Some(Link::OtherServer { .. })
        ));
        assert!(matches!(
            read_link("https://files.example.org/node/k29x", None),
            Some(Link::OtherServer { .. })
        ));
    }

    #[test]
    fn a_link_that_leads_nowhere_only_opens_the_app() {
        for link in [
            "nodeblack:",
            "nodeblack://",
            "nodeblack:/settings/sign-out",
            "nodeblack:/sync?folder=/Users/sam/.ssh",
            "nodeblack:/v1/call",
            "nodeblack:/at/../../v1/call",
            "nodeblack:/node/a\\b",
            "nodeblack:/node/a\u{0}b",
            "nodeblack:/node/a b",
            "https://files.example.org/",
        ] {
            assert_eq!(read(link), Some(Link::Home), "{link}");
        }
    }

    #[test]
    fn what_is_not_for_us_is_left_alone() {
        for link in [
            "",
            "hello",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "nodeblackish:/node/a",
            "https://sam:secret@files.example.org/node/k29x",
        ] {
            assert_eq!(read(link), None, "{link}");
        }
        assert_eq!(read(&format!("nodeblack:/at/{}", "a".repeat(9_000))), None);
    }
}
