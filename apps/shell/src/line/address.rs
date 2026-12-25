//! What somebody types as the address of a server: `files.example.org`, `192.168.1.20:4747`, or a
//! whole invite link out of a message.

use std::net::IpAddr;
use tauri::Url;
use tauri::Url as Address;

/// An address, as far as the text tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Typed {
    /// What to try, in this order. Each is only a scheme, a host and a port.
    pub(crate) try_these: Vec<Address>,
    /// The code, if it was an invite link.
    pub(crate) invite: Option<String>,
    /// The code, if it was a link that signs somebody in, as a demo prints them.
    pub(crate) code: Option<String>,
}

/// Reads it, or says nothing if it cannot be an address.
pub(crate) fn read(text: &str) -> Option<Typed> {
    let text = text.trim();
    let written = text.contains("://");
    let whole = if written {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };
    if !matches!(whole.scheme(), "http" | "https") || !whole.has_host() {
        return None;
    }
    let mut parts = whole.path().split('/').filter(|part| !part.is_empty());
    let (invite, code) = match (parts.next(), parts.next()) {
        (Some("invite"), Some(code)) => (Some(code.to_owned()), None),
        (Some("in"), Some(code)) => (None, Some(code.to_owned())),
        _ => (None, None),
    };
    let mut plain = whole.clone();
    plain.set_path("");
    plain.set_query(None);
    plain.set_fragment(None);
    let _ = plain.set_username("");
    let _ = plain.set_password(None);

    let mut try_these = vec![plain.clone()];
    // Nobody types `http://` for the computer in the next room. Elsewhere we never go without
    // protection by ourselves.
    if !written && near(&plain) {
        let port = plain.port();
        let mut open = plain;
        let _ = open.set_scheme("http");
        let _ = open.set_port(port);
        try_these.push(open);
    }
    Some(Typed {
        try_these,
        invite,
        code,
    })
}

/// Whether it is on this computer or on the same network, as far as the name tells.
pub(super) fn near(address: &Address) -> bool {
    let host = address.host_str().unwrap_or_default();
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return match ip {
            // The last one is what private networks such as Tailscale use.
            IpAddr::V4(ip) => {
                let [a, b, ..] = ip.octets();
                ip.is_loopback()
                    || ip.is_private()
                    || ip.is_link_local()
                    || (a == 100 && (64..128).contains(&b))
            }
            IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        };
    }
    !host.contains('.') || host.ends_with(".local") || host.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tries(text: &str) -> Vec<String> {
        let typed = read(text).unwrap_or_else(|| panic!("{text} is an address"));
        typed.try_these.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_name_is_protected() {
        assert_eq!(tries(" files.example.org "), ["https://files.example.org/"]);
        assert_eq!(
            tries("files.example.org:8443/some/page?x#y"),
            ["https://files.example.org:8443/"]
        );
    }

    #[test]
    fn a_computer_nearby_may_have_no_protection() {
        assert_eq!(
            tries("localhost:4747"),
            ["https://localhost:4747/", "http://localhost:4747/"]
        );
        assert_eq!(
            tries("nas.local"),
            ["https://nas.local/", "http://nas.local/"]
        );
        for near in [
            "192.168.1.20:4747",
            "10.0.0.2",
            "100.101.5.4",
            "[::1]:4747",
            "nas",
        ] {
            assert_eq!(tries(near).len(), 2, "{near}");
        }
        for far in ["8.8.8.8", "100.20.5.4", "example.org", "local.example.org"] {
            assert_eq!(tries(far).len(), 1, "{far}");
        }
    }

    #[test]
    fn what_somebody_wrote_out_is_taken_as_it_is() {
        assert_eq!(
            tries("http://files.example.org"),
            ["http://files.example.org/"]
        );
        assert_eq!(tries("https://192.168.1.20"), ["https://192.168.1.20/"]);
        assert_eq!(
            tries("https://sam:secret@files.example.org"),
            ["https://files.example.org/"]
        );
    }

    #[test]
    fn an_invite_link_has_both() {
        let typed = read("https://files.example.org/invite/tide-84-wren").unwrap();
        assert_eq!(typed.invite.as_deref(), Some("tide-84-wren"));
        assert_eq!(typed.try_these[0].as_str(), "https://files.example.org/");
        assert_eq!(read("files.example.org/invite/").unwrap().invite, None);
        let demo = read("http://192.168.1.20:4748/in/dana-k7qf93").unwrap();
        assert_eq!(
            (demo.invite, demo.code.as_deref()),
            (None, Some("dana-k7qf93"))
        );
    }

    #[test]
    fn other_things_are_not_addresses() {
        for bad in [
            "",
            "   ",
            "hello there",
            "ftp://files.example.org",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "://",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
