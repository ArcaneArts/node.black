//! The servers on a private network that somebody allowed.

use std::net::IpAddr;

/// Servers that drivers may connect to although they are not on the public
/// internet, such as a mail server at home. Each is a name or an address,
/// perhaps with a port: `mail.home.arpa`, `192.168.1.10:993`, `[fd12::1]:25`.
///
/// Without a port it stands for all of that computer. A name counts as it is
/// written, whatever address it has today.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed(Vec<Server>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Server {
    host: String,
    ip: Option<IpAddr>,
    port: Option<u16>,
}

/// A host the way it is compared: small letters, and without the dot at the end
/// that means the same.
pub(crate) fn tidy(host: &str) -> String {
    let host = host.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase()
}

impl Allowed {
    /// Reads a list. Says what is wrong with an entry, for whoever wrote it.
    pub fn new<T: AsRef<str>>(all: impl IntoIterator<Item = T>) -> Result<Self, String> {
        let all = all.into_iter().map(|one| Server::read(one.as_ref()));
        all.collect::<Result<_, _>>().map(Self)
    }

    pub(crate) fn has(&self, host: &str, ip: IpAddr, port: u16) -> bool {
        let host = tidy(host);
        self.0.iter().any(|one| {
            let here = one.ip.map_or(one.host == host, |known| known == ip);
            here && one.port.is_none_or(|known| known == port)
        })
    }
}

impl Server {
    fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let wrong =
            || format!("{text:?} is not a server. Write a name or an address, and perhaps a port");
        // An IPv6 address has colons of its own.
        let whole = tidy(text);
        let (host, port) = match whole.parse::<IpAddr>() {
            Ok(_) => (whole, None),
            Err(_) => match text.rsplit_once(':') {
                Some((host, port)) => (tidy(host), Some(port.parse().map_err(|_| wrong())?)),
                None => (whole, None),
            },
        };
        let ip = host.parse().ok();
        let fits = |c: char| c.is_ascii_alphanumeric() || "-._".contains(c);
        if ip.is_none() && (host.is_empty() || !host.chars().all(fits)) {
            return Err(wrong());
        }
        Ok(Self { host, ip, port })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_what_is_on_the_list_and_nothing_beside_it() {
        let list = [
            "Mail.Home.arpa",
            "192.168.1.10:993",
            "[fd12::1]:25",
            "fd12::2",
        ];
        let allowed = Allowed::new(list).unwrap();
        let has = |host: &str, ip: &str, port| allowed.has(host, ip.parse().unwrap(), port);
        assert!(has("mail.home.arpa.", "10.0.0.5", 25));
        assert!(!has("other.home.arpa", "10.0.0.5", 25));
        assert!(has("192.168.1.10", "192.168.1.10", 993));
        // Another name for the same computer.
        assert!(has("nas.home.arpa", "192.168.1.10", 993));
        assert!(!has("192.168.1.10", "192.168.1.10", 22));
        assert!(has("::1", "fd12::1", 25) && !has("::1", "fd12::1", 26));
        assert!(has("x", "fd12::2", 1));
        assert!(!Allowed::default().has("localhost", "127.0.0.1".parse().unwrap(), 80));
        for wrong in ["", "a b", "http://x", "x:", "x:99999", "x/8", "*"] {
            assert!(Allowed::new([wrong]).is_err(), "{wrong}");
        }
    }
}
