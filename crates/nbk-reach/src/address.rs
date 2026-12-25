//! Which addresses are on the public internet, and which are not.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

/// Whether an address can only be a server on the public internet. Everything
/// that is not certain is private: this computer, networks at home and in an
/// office, what a cloud answers its own machines with, and every range that is
/// kept for something else.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => v6(ip),
    }
}

/// The ranges that are not for everybody, from IANA's list of special ones, as
/// the first address and how many bits count.
const V4: &[([u8; 4], u32)] = &[
    ([0, 0, 0, 0], 8),        // This computer
    ([10, 0, 0, 0], 8),       // Private
    ([100, 64, 0, 0], 10),    // Shared by a provider's customers, and clouds
    ([127, 0, 0, 0], 8),      // This computer
    ([169, 254, 0, 0], 16),   // This cable, and what a cloud tells its machines
    ([172, 16, 0, 0], 12),    // Private
    ([192, 0, 0, 0], 24),     // Kept for protocols
    ([192, 0, 2, 0], 24),     // Examples
    ([192, 88, 99, 0], 24),   // Once a way into IPv6
    ([192, 168, 0, 0], 16),   // Private
    ([198, 18, 0, 0], 15),    // Measuring networks
    ([198, 51, 100, 0], 24),  // Examples
    ([203, 0, 113, 0], 24),   // Examples
    ([224, 0, 0, 0], 4),      // Many at once
    ([240, 0, 0, 0], 4),      // Kept for later, and everybody at once
    ([168, 63, 129, 16], 32), // Azure answers its own machines here
];

fn v4(ip: Ipv4Addr) -> bool {
    let within = |(first, bits): &([u8; 4], u32)| {
        let shift = 32 - bits;
        ip.to_bits() >> shift == u32::from_be_bytes(*first) >> shift
    };
    !V4.iter().any(within)
}

fn v6(ip: Ipv6Addr) -> bool {
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let inner = || {
        let [first, second] = g.to_be_bytes();
        let [third, fourth] = h.to_be_bytes();
        Ipv4Addr::new(first, second, third, fourth)
    };
    match (a, b) {
        // An IPv4 address written as IPv6, and one behind a network that only
        // has IPv6. What counts is where it ends up.
        (0, 0) if (c, d, e, f) == (0, 0, 0, 0xffff) => v4(inner()),
        (0x64, 0xff9b) if (c, d, e, f) == (0, 0, 0, 0) => v4(inner()),
        // Kept for protocols, among them tunnels that end anywhere.
        (0x2001, 0..=0x1ff) => false,
        // Examples.
        (0x2001, 0xdb8) | (0x3fff, 0..=0xfff) => false,
        // A tunnel to an IPv4 address.
        (0x2002, _) => false,
        // Everything public is in here so far.
        (0x2000..=0x3fff, _) => true,
        _ => false,
    }
}

/// Whether this is an address of this very computer, though it looks public.
/// The system picks the address to send from, without sending anything, and to
/// itself it sends from the same one.
pub(crate) fn is_ours(ip: IpAddr) -> bool {
    let any: IpAddr = match ip {
        IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let from = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect((ip, 9))?;
        socket.local_addr()
    });
    from.is_ok_and(|from| from.ip() == ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_internet_is_public() {
        let public = [
            "1.1.1.1",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "168.63.129.17",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.0",
            "198.20.0.0",
            "223.255.255.255",
            "2606:4700:4700::1111",
            "2001:200::1",
            "2a00::1",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
        ];
        let private = [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "100.100.100.200",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.169.254",
            "168.63.129.16",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.192",
            "192.0.2.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.255.255",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::7f00:1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::1",
            "100::1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "3fff::1",
            "5f00::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
        ];
        for ip in public {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in private {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn knows_this_computer() {
        assert!(is_ours("127.0.0.1".parse().unwrap()));
        assert!(!is_ours("192.0.2.1".parse().unwrap()));
    }
}
