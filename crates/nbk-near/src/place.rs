//! Where a device is in its own networks.

use std::fmt;
use std::net::{IpAddr, SocketAddr};

/// An address in a private network, and how much of it is the network:
/// `192.168.1.20/24`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    /// The address.
    pub ip: IpAddr,
    /// How many of its bits are the same for everybody there.
    pub bits: u8,
}

/// Whether nobody on the internet has an address like this. The server never tells
/// a device to connect to any other, whatever somebody says about themselves.
///
/// The addresses that a computer has for itself count, for trying all of this on
/// one. No device says them on its own, or connects to one.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback(),
    }
}

/// The part of an address that is the network.
fn network(ip: IpAddr, bits: u8) -> (bool, u128) {
    let (is_new, all, long) = match ip {
        IpAddr::V4(ip) => (false, u128::from(ip.to_bits()), 32),
        IpAddr::V6(ip) => (true, ip.to_bits(), 128),
    };
    let rest = u32::from(long - bits.min(long));
    (is_new, all.checked_shr(rest).unwrap_or(0))
}

impl Place {
    /// Reads one. Nothing if it is in no private network, or in one that would be
    /// larger than any there is.
    pub fn parse(text: &str) -> Option<Self> {
        let (ip, bits) = text.trim().split_once('/')?;
        let (ip, bits): (IpAddr, u8) = (ip.parse().ok()?, bits.parse().ok()?);
        let (least, most) = match ip {
            IpAddr::V4(_) => (8, 32),
            IpAddr::V6(_) => (48, 128),
        };
        let fits = is_private(ip) && (least..=most).contains(&bits);
        fits.then_some(Self { ip, bits })
    }

    /// Whether an address is in the same network.
    pub fn reaches(&self, ip: IpAddr) -> bool {
        network(self.ip, self.bits) == network(ip, self.bits)
    }

    /// Whether two devices are in one network, as far as both of them say so.
    pub fn is_near(&self, other: &Self) -> bool {
        self.reaches(other.ip) && other.reaches(self.ip)
    }

    /// Something that listens there.
    pub fn with_port(&self, port: u16) -> SocketAddr {
        SocketAddr::new(self.ip, port)
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.ip, self.bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Place {
        Place::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn two_are_near_if_both_say_so() {
        let near = |a: &str, b: &str| at(a).is_near(&at(b));
        assert!(near("192.168.1.20/24", "192.168.1.31/24"));
        assert!(!near("192.168.1.20/24", "192.168.2.31/24"));
        // One of them has a wider idea of it.
        assert!(near("10.0.1.2/16", "10.0.1.3/24"));
        assert!(!near("10.0.1.2/16", "10.0.2.3/24"));
        // A line from one point to another is no network.
        assert!(!near("10.8.0.2/32", "10.8.0.3/32"));
        assert!(near("fd00:1:2:3::4/64", "fd00:1:2:3::5/64"));
        assert!(!near("fd00:1:2:3::4/64", "fd00:1:2:4::5/64"));
        assert!(!near("10.0.0.1/8", "fd00::1/64"));
    }

    #[test]
    fn nothing_leads_out_of_a_private_network() {
        for wrong in [
            "8.8.8.8/24",
            "169.254.3.4/16",
            "100.64.0.3/10",
            "192.168.1.20/0",
            "192.168.1.20/33",
            "192.168.1.20",
            "2001:db8::1/64",
            "fe80::1/64",
            "fd00::1/8",
            "0.0.0.0/8",
            "example.org/24",
            "",
        ] {
            assert_eq!(Place::parse(wrong), None, "{wrong}");
        }
        let one = at(" 192.168.1.20/24 ");
        assert_eq!(one.to_string(), "192.168.1.20/24");
        assert_eq!(one.with_port(4748).to_string(), "192.168.1.20:4748");
    }
}
