//! The private networks that this computer is in.

use if_addrs::{IfAddr, IfOperStatus};
use std::fmt;
use std::net::{IpAddr, SocketAddr};

/// An address of this computer in a private network, and how much of it is the
/// network: `192.168.1.20/24`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    /// The address.
    pub ip: IpAddr,
    /// How many of its bits are the same for everybody there.
    pub bits: u8,
}

impl Place {
    /// Whether an address is in this network.
    pub fn reaches(&self, ip: IpAddr) -> bool {
        let network = |ip| match ip {
            IpAddr::V4(ip) => {
                let rest = u32::from(32 - self.bits.min(32));
                Some((
                    false,
                    u128::from(ip.to_bits().checked_shr(rest).unwrap_or(0)),
                ))
            }
            IpAddr::V6(ip) => {
                let rest = u32::from(128 - self.bits.min(128));
                Some((true, ip.to_bits().checked_shr(rest).unwrap_or(0)))
            }
        };
        network(self.ip) == network(ip)
    }

    /// One on this very computer, for trying everything without a network.
    pub fn loopback() -> Self {
        let ip = std::net::Ipv4Addr::LOCALHOST.into();
        Self { ip, bits: 8 }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.ip, self.bits)
    }
}

/// What is only inside a computer: containers and other systems that run in it. Every
/// computer has the same addresses there.
const INSIDE: [&str; 9] = [
    "docker", "br-", "veth", "vmnet", "vboxnet", "virbr", "bridge", "lxc", "podman",
];

/// Whether others in the same room can have an address like this, and nobody on the
/// internet.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.is_unique_local(),
    }
}

/// The private networks this computer is in right now. Not the ones that lead through
/// a VPN: whoever is at the other end of that is not in this room, and it may be
/// slower than the server.
pub fn here() -> Vec<Place> {
    let cards = if_addrs::get_if_addrs().unwrap_or_default().into_iter();
    let fits = cards.filter(|card| {
        let down = matches!(
            card.oper_status,
            IfOperStatus::Down | IfOperStatus::NotPresent | IfOperStatus::LowerLayerDown
        );
        let inside = INSIDE.iter().any(|name| card.name.starts_with(name));
        !down && !inside && !card.is_p2p() && is_private(card.ip())
    });
    let mut all: Vec<Place> = fits
        .map(|card| Place {
            ip: card.ip(),
            bits: match &card.addr {
                IfAddr::V4(it) => it.prefixlen,
                IfAddr::V6(it) => it.prefixlen,
            },
        })
        .collect();
    all.sort_by_key(|one| one.ip);
    all.dedup();
    all
}

/// The addresses among these that are in one of our own networks. Whatever a server
/// says, nothing here connects to any other.
pub(crate) fn within(ours: &[Place], theirs: &[String]) -> Vec<SocketAddr> {
    let parsed = theirs.iter().filter_map(|at| at.parse().ok());
    let near = parsed.filter(|at: &SocketAddr| ours.iter().any(|one| one.reaches(at.ip())));
    near.take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_connects_to_an_address_outside_of_our_networks() {
        let home = Place {
            ip: "192.168.1.20".parse().unwrap(),
            bits: 24,
        };
        let said = [
            "192.168.1.31:4748",
            "192.168.2.31:4748",
            "8.8.8.8:53",
            "127.0.0.1:22",
            "example.org:80",
            "[fd00::1]:4748",
        ]
        .map(str::to_owned);
        let near = within(&[home], &said);
        assert_eq!(near, ["192.168.1.31:4748".parse().unwrap()]);
        assert_eq!(within(&[], &said), []);
    }

    #[test]
    fn this_computer_only_says_private_addresses() {
        for one in here() {
            assert!(is_private(one.ip) && !one.ip.is_loopback(), "{one}");
        }
    }
}
