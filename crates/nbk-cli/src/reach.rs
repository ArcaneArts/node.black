//! Where a phone, or another computer, finds the server on this one.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;
use tokio::net::{TcpStream, lookup_host};

/// How long this computer may take to answer itself.
const PATIENCE: Duration = Duration::from_secs(2);

/// An address, and what somebody has to know about it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Way {
    /// A name or a number.
    host: String,
    about: String,
}

/// What an address of this computer is good for. `None` if no phone gets to it.
fn about(ip: Ipv4Addr, card: &str) -> Option<String> {
    let inside = [
        "docker", "br-", "veth", "vmnet", "vboxnet", "virbr", "bridge",
    ];
    if ip.is_loopback() || ip.is_link_local() || inside.iter().any(|it| card.starts_with(it)) {
        return None;
    }
    // Tailscale and the like give everybody one of these.
    let [a, b, ..] = ip.octets();
    let between = a == 100 && (64..128).contains(&b);
    let tunnel = ["utun", "tun", "tap", "wg", "tailscale", "zt"];
    Some(if between || tunnel.iter().any(|it| card.starts_with(it)) {
        format!("through a VPN ({card}), if the phone is in it as well")
    } else if ip.is_private() {
        format!("in the same network ({card})")
    } else {
        format!("from the internet ({card}), if nothing in between stops it")
    })
}

/// The address this computer would use to go out. Nothing is sent for this.
fn first_choice() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|at| at.ip())
}

/// What this computer calls itself in its own network, such as `studio.local`.
fn name() -> Option<String> {
    // A Mac has several names, and tells its network this one.
    #[cfg(target_os = "macos")]
    let name = {
        let mut ask = std::process::Command::new("/usr/sbin/scutil");
        let said = ask.args(["--get", "LocalHostName"]).output().ok()?;
        String::from_utf8(said.stdout).ok()?
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    #[cfg(not(unix))]
    let name = std::env::var("COMPUTERNAME").ok()?;
    let name = name.trim().split('.').next().unwrap_or_default().to_owned();
    (!name.is_empty() && name != "localhost").then(|| format!("{name}.local"))
}

/// Every address that others could use, the best one first.
async fn ways(port: u16) -> Vec<Way> {
    let first = first_choice();
    let mut cards = if_addrs::get_if_addrs().unwrap_or_default();
    cards.sort_by_key(|card| Some(card.ip()) != first);
    let mut out = Vec::new();
    for card in &cards {
        let IpAddr::V4(ip) = card.ip() else { continue };
        if let Some(about) = about(ip, &card.name) {
            out.push(Way {
                host: ip.to_string(),
                about,
            });
        }
    }
    // The number can be another one tomorrow, and the name stays.
    if let Some(name) = name() {
        let found = lookup_host((name.as_str(), port)).await;
        let found: Vec<IpAddr> = found.into_iter().flatten().map(|at| at.ip()).collect();
        let ours = |ip: &IpAddr| !ip.is_loopback() && cards.iter().any(|card| card.ip() == *ip);
        if found.iter().any(ours) {
            let about = "by name, which stays when the number changes".into();
            out.insert(out.len().min(1), Way { host: name, about });
        }
    }
    out
}

/// Whether somebody answers there. This computer asks itself, so it says nothing about
/// what is between it and a phone.
async fn answers(way: &Way, port: u16) -> bool {
    let connect = TcpStream::connect((way.host.as_str(), port));
    matches!(tokio::time::timeout(PATIENCE, connect).await, Ok(Ok(_)))
}

/// How others get to a server.
#[derive(Default)]
pub struct Others {
    /// To read.
    pub text: String,
    /// The best address, if there is one.
    pub best: Option<String>,
}

/// Says how others get to a server that listens at `at`.
pub async fn tell(at: SocketAddr) -> Others {
    let only = |text: &str| Others {
        text: text.into(),
        best: None,
    };
    if at.ip().is_loopback() {
        return only(
            "\nOnly this computer can reach it. With --lan, phones and computers in the same \
                network can as well.\n",
        );
    }
    let port = at.port();
    let ways = match at.ip().is_unspecified() {
        true => ways(port).await,
        // Somebody chose the one address themselves.
        false => vec![Way {
            host: at.ip().to_string(),
            about: "the address you chose".into(),
        }],
    };
    let mut good = Vec::new();
    let mut bad = Vec::new();
    for way in ways {
        match answers(&way, port).await {
            true => good.push(way),
            false => bad.push(way),
        }
    }
    if good.is_empty() {
        return only("\nThis computer is in no network right now, so no phone can reach it.\n");
    }
    let mut out = "\nOn a phone or another computer, open one of these, or type it into an app. \
                   The first is the best:\n"
        .to_owned();
    let link = |way: &Way| format!("http://{}:{port}", way.host);
    let widest = good.iter().map(|way| link(way).len()).max().unwrap_or(0);
    for way in &good {
        out += &format!("  {:widest$}  {}\n", link(way), way.about);
    }
    for way in &bad {
        out += &format!("  (nothing answers at {}, {})\n", link(way), way.about);
    }
    out += "This computer gets an answer at each. If a phone does not:\n  \
           - It has to be in the same Wi-Fi. A guest network often keeps devices apart.\n  \
           - An iPhone asks once whether an app may find devices in your network. Allow it, or \
           turn it on in Settings, Privacy & Security, Local Network.\n  \
           - A VPN on the phone, or a firewall on this computer, can be in the way.\n  \
           - This computer must not be asleep.\n\
           Nothing protects this on its way, so use it only in a network you trust.\n\
           It says here when another device gets through.\n";
    Others {
        text: out,
        best: good.first().map(link),
    }
}

/// Whether an address is one of this computer's own.
pub fn is_ours(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    let cards = if_addrs::get_if_addrs().unwrap_or_default();
    ip.is_loopback() || cards.iter().any(|card| card.ip() == ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_an_address_is_good_for() {
        let about = |ip: &str, card| about(ip.parse().unwrap(), card);
        assert!(
            about("192.168.50.206", "en0")
                .unwrap()
                .contains("same network")
        );
        assert!(about("100.101.4.7", "utun4").unwrap().contains("VPN"));
        assert!(about("10.8.0.2", "tun0").unwrap().contains("VPN"));
        assert!(about("203.0.113.9", "eth0").unwrap().contains("internet"));
        for (ip, card) in [
            ("127.0.0.1", "lo0"),
            ("169.254.3.4", "en5"),
            ("172.17.0.1", "docker0"),
            ("192.168.64.1", "bridge100"),
        ] {
            assert_eq!(about(ip, card), None, "{ip}");
        }
    }

    #[tokio::test]
    async fn alone_it_says_how_to_let_others_in() {
        assert!(
            tell("127.0.0.1:4747".parse().unwrap())
                .await
                .text
                .contains("--lan")
        );
    }
}
