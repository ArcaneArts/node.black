//! The cookies we set. One holds the key of a session. One says that somebody
//! signed in here before, see [`guard`](crate::guard). No script can read those two.
//! The third says to our own page who is signed in, before the page can ask.

use axum::http::{HeaderMap, HeaderValue, header};
use nbk_core::Error;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::time::Duration;
use url::Url;

/// Holds the key of a session.
pub(crate) const SESSION: &str = "nbk";
/// Tells that this browser was let in before. It opens nothing.
pub(crate) const KNOWN: &str = "nbk_known";

/// Tells our page whose session this browser has. The page puts on their colors with
/// it before it draws anything, and nobody else's. It opens nothing.
pub(crate) const WHO: &str = "nbk_who";

/// The name of a cookie. On a protected connection, `__Host-` makes the browser
/// refuse one that another site on the same domain tries to plant. Without
/// protection there is no such thing, and all ports of a computer share their
/// cookies, so the port goes in the name.
fn name(what: &str, secure: bool, headers: &HeaderMap) -> String {
    if secure {
        return format!("__Host-{what}");
    }
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let port = host
        .and_then(|host| host.rsplit_once(':'))
        .map(|(_, port)| port);
    match port.filter(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())) {
        Some(port) => format!("{what}_{port}"),
        None => what.to_owned(),
    }
}

/// A cookie of ours. One without `__Host-` does not count where people use a
/// protected address.
pub(crate) fn read(headers: &HeaderMap, what: &str, known: Option<&Url>) -> Option<String> {
    let find = |name: &str| {
        let all = headers.get_all(header::COOKIE).iter();
        let mut all = all
            .filter_map(|c| c.to_str().ok())
            .flat_map(|c| c.split(';'));
        all.find_map(|one| one.trim().strip_prefix(name)?.strip_prefix('='))
    };
    let mut found = find(&name(what, true, headers));
    if found.is_none() && known.is_none_or(|known| known.scheme() != "https") {
        found = find(&name(what, false, headers));
    }
    let text = percent_decode_str(found?).decode_utf8().ok()?;
    Some(text.into_owned()).filter(|text| !text.is_empty())
}

/// Sets a cookie, or removes it if there is no value. `page` is the page that
/// asked.
pub(crate) fn set(
    what: &str,
    value: Option<(&str, Duration)>,
    page: &Url,
    headers: &HeaderMap,
) -> Result<HeaderValue, Error> {
    let secure = page.scheme() == "https";
    let name = name(what, secure, headers);
    let (value, lasts) = value.unwrap_or_default();
    let value = utf8_percent_encode(value, NON_ALPHANUMERIC);
    let secure = if secure { "; Secure" } else { "" };
    let lasts = lasts.as_secs();
    let text = format!("{name}={value}; Path=/; Max-Age={lasts}; HttpOnly; SameSite=Lax{secure}");
    HeaderValue::from_str(&text).map_err(|_| Error::broken("a cookie could not be made"))
}

/// What to set with a page, so that [`WHO`] is right. `None` if it is already.
pub(crate) fn who(
    who: Option<&str>,
    lasts: Duration,
    known: Option<&Url>,
    headers: &HeaderMap,
) -> Option<HeaderValue> {
    if read(headers, WHO, known).as_deref() == who {
        return None;
    }
    // A page is asked for without saying from where. But the session has a name that
    // there only is on a protected connection.
    let sent = |what: &str| {
        let name = format!("__Host-{what}=");
        let mut all = headers.get_all(header::COOKIE).iter();
        all.any(|c| c.to_str().is_ok_and(|c| c.contains(&name)))
    };
    let secure = sent(SESSION) || sent(WHO);
    let name = name(WHO, secure, headers);
    let value = utf8_percent_encode(who.unwrap_or_default(), NON_ALPHANUMERIC);
    let secure = if secure { "; Secure" } else { "" };
    let lasts = who.map_or(0, |_| lasts.as_secs());
    let text = format!("{name}={value}; Path=/; Max-Age={lasts}; SameSite=Lax{secure}");
    HeaderValue::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_hears_who_is_signed_in_only_if_that_is_news() {
        let day = Duration::from_secs(86_400);
        let sent = |text: &'static str| {
            let host = (header::HOST, HeaderValue::from_static("localhost:4747"));
            HeaderMap::from_iter([host, (header::COOKIE, HeaderValue::from_static(text))])
        };
        let says = |now, headers: &HeaderMap| {
            let set = who(now, day, None, headers)?;
            Some(set.to_str().unwrap().to_owned())
        };
        let open = "nbk_who_4747=dana; Path=/; Max-Age=86400; SameSite=Lax";
        assert_eq!(says(Some("dana"), &sent("nbk_4747=x")).unwrap(), open);
        assert_eq!(says(Some("dana"), &sent("nbk_who_4747=dana")), None);
        assert_eq!(says(None, &sent("nbk_4747=x")), None);
        let over = "nbk_who_4747=; Path=/; Max-Age=0; SameSite=Lax";
        assert_eq!(says(None, &sent("nbk_who_4747=dana")).unwrap(), over);
        let safe = "__Host-nbk_who=dana; Path=/; Max-Age=86400; SameSite=Lax; Secure";
        assert_eq!(says(Some("dana"), &sent("__Host-nbk=x")).unwrap(), safe);
    }

    #[test]
    fn a_cookie_comes_back_as_it_was() {
        let host = |host: &'static str| {
            HeaderMap::from_iter([(header::HOST, HeaderValue::from_static(host))])
        };
        for (page, at, starts) in [
            ("https://a.org", "a.org", "__Host-nbk="),
            ("http://localhost:4747", "localhost:4747", "nbk_4747="),
            ("http://localhost", "localhost", "nbk="),
        ] {
            let page = Url::parse(page).unwrap();
            let mut headers = host(at);
            let lasts = Duration::from_secs(5);
            let made = set(SESSION, Some(("a; b=ä", lasts)), &page, &headers).unwrap();
            let made = made.to_str().unwrap().to_owned();
            assert!(made.starts_with(starts), "{made}");
            assert_eq!(made.contains("; Secure"), page.scheme() == "https");
            let pair = made.split(';').next().unwrap().to_owned();
            let sent = HeaderValue::from_str(&format!("x=1; {pair}; y=2")).unwrap();
            headers.insert(header::COOKIE, sent);
            assert_eq!(read(&headers, SESSION, None).as_deref(), Some("a; b=ä"));
            assert_eq!(read(&headers, KNOWN, None), None);
        }
    }

    #[test]
    fn a_planted_cookie_does_not_count_on_a_protected_address() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("nbk=planted"));
        let https = Url::parse("https://a.org").unwrap();
        assert_eq!(read(&headers, SESSION, Some(&https)), None);
        let both = "nbk=planted; __Host-nbk=real";
        headers.insert(header::COOKIE, HeaderValue::from_static(both));
        assert_eq!(read(&headers, SESSION, None).as_deref(), Some("real"));
    }
}
