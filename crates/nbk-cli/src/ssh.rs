//! Where `nbk serve` listens for SSH, and the key that shows which server it is.

use nbk_server::HostKey;
use std::net::SocketAddr;
use std::path::Path;
use tokio::net::TcpListener;

/// Whether to listen for SSH.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Way {
    #[default]
    Not,
    /// If nobody else has that port. Without it everything else works.
    Maybe(SocketAddr),
    /// There, or on any other port if somebody has that one.
    Near(SocketAddr),
    /// Somebody asked for it, so there and nowhere else.
    At(SocketAddr),
}

impl Way {
    /// Takes the port. The key of the server is made the first time.
    pub async fn open(self, folder: &Path) -> Result<Option<(TcpListener, HostKey)>, String> {
        let (Self::Maybe(at) | Self::Near(at) | Self::At(at)) = self else {
            return Ok(None);
        };
        let bound = match (TcpListener::bind(at).await, self) {
            (Err(_), Self::Near(_)) => TcpListener::bind(SocketAddr::new(at.ip(), 0)).await,
            (bound, _) => bound,
        };
        let listener = match bound {
            Ok(listener) => listener,
            Err(e) => {
                let why = format!("it cannot listen on {at} for SSH: {e}");
                if self == Self::At(at) {
                    return Err(why);
                }
                eprintln!("nbk: {why}. It goes on without SSH");
                return Ok(None);
            }
        };
        let key = HostKey::open(&folder.join("ssh"));
        let key = key.map_err(|e| format!("the key for SSH: {e}"))?;
        Ok(Some((listener, key)))
    }
}
