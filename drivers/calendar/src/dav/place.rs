//! Addresses, and the names that events have in them.

/// Where a request goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The top, where clients begin.
    Root,
    /// Whoever signed in.
    Principal,
    /// All of their calendars.
    Home,
    Calendar(String),
    /// A calendar and the name of an event in it, without the ending.
    Event(String, String),
}

impl Place {
    /// From the path after the address where this is mounted.
    pub fn read(path: &str) -> Option<Self> {
        let parts: Vec<String> = path
            .split('/')
            .filter(|p| !p.is_empty())
            .map(decode)
            .collect::<Option<_>>()?;
        // What somebody could use to get somewhere else.
        if parts
            .iter()
            .any(|p| p == "." || p == ".." || p.contains(['/', '\0']))
        {
            return None;
        }
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        match parts.as_slice() {
            [] => Some(Self::Root),
            ["me"] => Some(Self::Principal),
            ["calendars"] => Some(Self::Home),
            // Our IDs have no capitals, and what Apple makes up has nothing else.
            ["calendars", calendar] => Some(Self::Calendar(calendar.to_ascii_lowercase())),
            ["calendars", calendar, file] => {
                let name = file.strip_suffix(".ics").unwrap_or(file);
                (!name.is_empty())
                    .then(|| Self::Event(calendar.to_ascii_lowercase(), name.to_owned()))
            }
            _ => None,
        }
    }

    /// As an address, with `base` in front.
    pub fn href(&self, base: &str) -> String {
        match self {
            Self::Root => format!("{base}/"),
            Self::Principal => format!("{base}/me/"),
            Self::Home => format!("{base}/calendars/"),
            Self::Calendar(calendar) => format!("{base}/calendars/{}/", encode(calendar)),
            Self::Event(calendar, name) => {
                format!("{base}/calendars/{}/{}.ics", encode(calendar), encode(name))
            }
        }
    }
}

/// Clients choose the name of an event they add, and ask for it by that name
/// later. So the name becomes its ID here. Underscores mean something in our
/// IDs, and are written another way.
pub fn to_id(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'@' => out.push(byte as char),
            other => out.push_str(&format!("~{other:02x}")),
        }
    }
    out
}

/// The name of an event, from its ID.
pub fn to_name(id: &str) -> String {
    let (mut out, bytes, mut at) = (Vec::new(), id.as_bytes(), 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'~')
            .then(|| id.get(at + 1..at + 3))
            .flatten();
        match code.and_then(|c| u8::from_str_radix(c, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| id.to_owned())
}

pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'@' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn decode(text: &str) -> Option<String> {
    let (mut out, bytes, mut at) = (Vec::with_capacity(text.len()), text.as_bytes(), 0);
    while at < bytes.len() {
        if bytes[at] == b'%' {
            out.push(u8::from_str_radix(text.get(at + 1..at + 3)?, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for name in [
            "6F1C2D3E-0000-4000-8000-00000000AAAA",
            "a b_c/ü%.x@google.com",
            "id000001_from_20270105",
            "~5f",
        ] {
            let id = to_id(name);
            assert_eq!(to_name(&id), name);
            assert!(!id.contains('_'), "{id}");
            let place = Place::Event("k29x".into(), name.replace('/', "-"));
            let href = place.href("/dav");
            assert_eq!(Place::read(href.strip_prefix("/dav").unwrap()), Some(place));
        }
        // An ID of our own is its own name.
        assert_eq!(to_name("id000001_from_20270105"), "id000001_from_20270105");
    }

    #[test]
    fn nobody_climbs_out() {
        for path in [
            "/calendars/../secrets",
            "/calendars/a/%2e%2e",
            "/calendars/a%2Fb/c.ics",
            "/calendars/%ff",
            "/x",
            "/calendars/a/b/c",
            "/calendars/a/.ics",
        ] {
            assert_eq!(Place::read(path), None, "{path}");
        }
        assert_eq!(Place::read("//calendars//"), Some(Place::Home));
    }
}
