//! Whether the computer slept, or is in another network than a moment ago. Then the engine asks the
//! server at once and does not wait for its next turn: whoever opens a lid wants to see what is new.

use std::net::{IpAddr, UdpSocket};
use std::time::{Duration, Instant, SystemTime};

/// How often to look.
pub(crate) const LOOKS: Duration = Duration::from_secs(3);
/// More than this between two looks is no delay. The computer slept.
const SLEPT: Duration = Duration::from_secs(20);

/// A moment, as this computer sees it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    /// By the clock on the wall, which goes on while a Mac or Linux sleeps.
    wall: SystemTime,
    /// By the one that stands still meanwhile. On Windows it goes on.
    ran: Instant,
    /// What this computer is called in the networks it is in.
    net: [Option<IpAddr>; 2],
}

impl Moment {
    pub(crate) fn now() -> Self {
        Self {
            wall: SystemTime::now(),
            ran: Instant::now(),
            net: [
                address("0.0.0.0:0", "192.0.2.1:9"),
                address("[::]:0", "[2001:db8::1]:9"),
            ],
        }
    }

    /// Whether there is a reason to ask now, after how it was before.
    pub(crate) fn is_news_after(&self, before: &Self) -> bool {
        let ran = self.ran.saturating_duration_since(before.ran);
        // Somebody can also have set the clock. Asking once too often costs nothing.
        let wall = self.wall.duration_since(before.wall).unwrap_or_default();
        let is_connected = self.net.iter().any(Option::is_some);
        ran.max(wall) > SLEPT || is_connected && self.net != before.net
    }
}

/// The address this computer would use for going somewhere. Those places are only for examples, and
/// nothing is sent to them: the system looks up the way and that is all.
fn address(from: &str, to: &str) -> Option<IpAddr> {
    let socket = UdpSocket::bind(from).ok()?;
    socket.connect(to).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lid_or_another_network_is_news() {
        let home: IpAddr = "192.168.1.20".parse().unwrap();
        let before = Moment {
            net: [Some(home), None],
            ..Moment::now()
        };
        let later = |wall: u64, ran: u64| Moment {
            wall: before.wall + Duration::from_secs(wall),
            ran: before.ran + Duration::from_secs(ran),
            ..before
        };
        assert!(!later(3, 3).is_news_after(&before));
        // A busy computer.
        assert!(!later(12, 12).is_news_after(&before));
        // A Mac that slept for an hour, and one with Windows.
        assert!(later(3_600, 3).is_news_after(&before));
        assert!(later(3_600, 3_600).is_news_after(&before));
        // Somebody set the clock back.
        let mut back = later(3, 3);
        back.wall = before.wall - Duration::from_secs(3_600);
        assert!(!back.is_news_after(&before));

        let gone = Moment {
            net: [None, None],
            ..later(3, 3)
        };
        assert!(!gone.is_news_after(&before), "nobody to ask");
        assert!(later(6, 6).is_news_after(&gone), "it is back");
        let train = Moment {
            net: [Some("10.0.0.7".parse().unwrap()), None],
            ..later(3, 3)
        };
        assert!(train.is_news_after(&before));
    }
}
