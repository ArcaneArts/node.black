//! Which page a request comes from.
//!
//! A browser sends our cookie along with requests that other sites make. It
//! also says which site made them, and no page can change that. So a request
//! that relies on a cookie has to come from a page of ours. Programs use a key,
//! which no other site has, and are not asked.

use axum::http::{HeaderMap, header};
use url::Url;

/// Whether an origin, such as `https://files.example.org`, is this server.
///
/// It is if the browser sent the request to the same host the page came from.
/// Whoever points a name of their own at this server gets past this, and gains
/// nothing, because the browser has no cookie for that name. `known` is the
/// address from the settings, for a proxy that changes the host.
fn ours(origin: &str, headers: &HeaderMap, known: Option<&Url>) -> bool {
    let Ok(origin) = Url::parse(origin) else {
        return false;
    };
    if known.is_some_and(|known| known.origin() == origin.origin()) {
        return true;
    }
    if !matches!(origin.scheme(), "http" | "https") {
        return false;
    }
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    // The same scheme, so that a port left out means the same on both sides.
    let here = host.and_then(|host| Url::parse(&format!("{}://{host}", origin.scheme())).ok());
    here.is_some_and(|here| here.host() == origin.host() && here.port() == origin.port())
}

/// Whether a page of ours sent this. Says no if the browser did not tell.
pub(crate) fn from_us(headers: &HeaderMap, known: Option<&Url>) -> bool {
    let text = |name: &str| headers.get(name).and_then(|h| h.to_str().ok());
    match (text("origin"), text("sec-fetch-site")) {
        (Some(origin), _) => ours(origin, headers, known),
        (None, Some(site)) => site == "same-origin",
        (None, None) => false,
    }
}

/// Whether a page of another site wants this as a part of itself, such as a
/// picture or a frame. It cannot read what it gets, but it can see whether there
/// was something, and so find out what is here. A link that somebody follows is
/// not a part of anything.
///
/// Browsers count another port or another name of the same domain as the same
/// site, and send our cookie along from there.
pub(crate) fn inside_another(headers: &HeaderMap) -> bool {
    let is = |name: &str, all: &[&str]| {
        let value = headers.get(name).and_then(|h| h.to_str().ok());
        value.is_some_and(|value| all.contains(&value))
    };
    is("sec-fetch-site", &["cross-site", "same-site"]) && !is("sec-fetch-dest", &["document"])
}

/// The address of the page that sent this, if it is ours. Passkeys belong to
/// one, and a cookie needs to know if the connection is protected.
pub(crate) fn page(headers: &HeaderMap, known: Option<&Url>) -> Option<Url> {
    let origin = headers.get(header::ORIGIN)?.to_str().ok()?;
    ours(origin, headers, known).then(|| Url::parse(origin).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(all: &[(&'static str, &'static str)]) -> bool {
        let headers = all.iter().map(|(name, value)| {
            let name = axum::http::HeaderName::from_static(name);
            (name, axum::http::HeaderValue::from_static(value))
        });
        let known = Url::parse("https://files.example.org").unwrap();
        from_us(&headers.collect(), Some(&known))
    }

    #[test]
    fn a_link_may_lead_here_and_nothing_else_may() {
        let asks = |site: &'static str, dest: &'static str| {
            let all = [("sec-fetch-site", site), ("sec-fetch-dest", dest)];
            let headers = all.map(|(name, value)| {
                let name = axum::http::HeaderName::from_static(name);
                (name, axum::http::HeaderValue::from_static(value))
            });
            inside_another(&headers.into_iter().collect())
        };
        for site in ["cross-site", "same-site"] {
            assert!(!asks(site, "document"), "{site}");
            for part in ["object", "iframe", "image", "script", "empty"] {
                assert!(asks(site, part), "{site} {part}");
            }
        }
        assert!(!asks("same-origin", "image") && !asks("none", "image"));
        // Apps, scripts and browsers over plain HTTP do not say.
        assert!(!inside_another(&HeaderMap::new()));
    }

    #[test]
    fn only_our_own_pages_count() {
        let host = ("host", "10.0.0.5:4747");
        assert!(asked(&[host, ("origin", "http://10.0.0.5:4747")]));
        assert!(asked(&[host, ("origin", "https://files.example.org")]));
        assert!(asked(&[("host", "a.org"), ("origin", "https://a.org")]));
        assert!(asked(&[("host", "a.org:443"), ("origin", "https://a.org")]));
        assert!(asked(&[host, ("sec-fetch-site", "same-origin")]));
        for wrong in [
            "http://10.0.0.5",
            "http://10.0.0.5:4748",
            "http://evil.example",
            "https://files.example.org.evil.example",
            "https://files.example.org:444",
            "http://files.example.org",
            "file://10.0.0.5:4747",
            "null",
            "",
        ] {
            assert!(!asked(&[host, ("origin", wrong)]), "{wrong}");
        }
        for site in ["same-site", "cross-site", "none"] {
            assert!(!asked(&[host, ("sec-fetch-site", site)]), "{site}");
        }
        // The page counts, not the fetch, when they disagree.
        let both = [
            host,
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "same-origin"),
        ];
        assert!(!asked(&both));
        assert!(!asked(&[host]));
    }
}
