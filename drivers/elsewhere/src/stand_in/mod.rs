//! Small servers that speak each protocol, for tests and for the demo. They keep
//! everything in memory, and wait on this computer only.
//!
//! They are strict where a real server is, so that a mistake of ours does not go
//! unnoticed: a signature is worked out again, a folder that is not empty stays, and
//! nothing appears in a folder that is not there.

mod dav;
mod disk;
mod ftp;
mod s3;
mod sftp;
mod web;

pub use dav::{BASE, dav};
pub use disk::Disk;
pub use ftp::{Certificate, ftp};
pub use s3::{Bucket, NAME, REGION, s3};
pub use sftp::{new_key, sftp, sftp_at};

use std::net::SocketAddr;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Who may come in.
pub const USER: &str = "sam";
/// And with which password.
pub const PASSWORD: &str = "correct horse battery";

/// A server that runs until this is dropped.
pub struct Running {
    /// Where it waits.
    pub at: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Running {
    /// `127.0.0.1:50123`
    pub fn address(&self) -> String {
        self.at.to_string()
    }

    /// Waits for connections, and lets each have a task of its own.
    async fn start<F>(
        each: impl Fn(tokio::net::TcpStream) -> F + Send + 'static,
    ) -> std::io::Result<Self>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Self::start_at(0, each).await
    }

    /// The same on a port of one's own.
    async fn start_at<F>(
        port: u16,
        each: impl Fn(tokio::net::TcpStream) -> F + Send + 'static,
    ) -> std::io::Result<Self>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let door = TcpListener::bind(("127.0.0.1", port)).await?;
        let at = door.local_addr()?;
        let task = tokio::spawn(async move {
            // They end with the server, as if somebody pulled the plug.
            let mut all = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = door.accept().await {
                let _ = stream.set_nodelay(true);
                all.spawn(each(stream));
                while all.try_join_next().is_some() {}
            }
        });
        Ok(Self { at, task })
    }
}
