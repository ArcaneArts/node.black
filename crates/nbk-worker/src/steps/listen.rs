//! The door of a job: where its programs reach the server, at `nbk.localhost`.
//!
//! Only this computer listens there, for this job. Every connection is carried through
//! the line to the server, so the job needs to know no address and no other way there.

use crate::Result;
use crate::jobs::keeper::Steps;
use nbk_link::{Piece, Stream};
use std::net::IpAddr;
use std::process::Stdio;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, mpsc};

/// How much is read at once.
const PART: usize = 64 << 10;

/// Connections that wait for somebody to carry them.
pub(crate) struct Calls {
    pub port: u16,
    waiting: Mutex<mpsc::Receiver<TcpStream>>,
    listens: tokio::task::JoinHandle<()>,
}

impl Drop for Calls {
    fn drop(&mut self) {
        self.listens.abort();
    }
}

async fn asks(program: &str, args: &[&str]) -> Result<String> {
    let mut command = tokio::process::Command::new(program);
    let done = command
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await;
    let done = done.map_err(|e| format!("{program}: {e}"))?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned()),
        false => Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()),
    }
}

/// Begins to listen, where only this job and this computer reach it. For a job in
/// containers this also makes the network they have.
pub(crate) async fn open(steps: &mut Steps, contained: bool) -> Result<Calls> {
    let mut at = IpAddr::from([127, 0, 0, 1]);
    if contained {
        let (program, name) = (&*steps.program, &*steps.name);
        asks(
            program,
            &["network", "create", "--label", &steps.label, name],
        )
        .await?;
        // On a Mac, containers are in a machine of their own, which finds us at our own
        // `localhost`. On Linux we are at the end of their network.
        if cfg!(target_os = "linux") {
            let ask = "{{range .IPAM.Config}}{{.Gateway}} {{end}}";
            let said = asks(program, &["network", "inspect", "--format", ask, name]).await?;
            let found = said
                .split_whitespace()
                .find_map(|one| one.parse::<IpAddr>().ok());
            at = found.ok_or("the network for this job has no address for this computer")?;
            steps.gateway = at.to_string();
        }
    }
    let listener = TcpListener::bind((at, 0)).await;
    let listener =
        listener.map_err(|e| format!("this computer cannot listen at {at} for the job: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (tell, waiting) = mpsc::channel(64);
    let listens = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((call, _)) => {
                    if tell.send(call).await.is_err() {
                        return;
                    }
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        }
    });
    Ok(Calls {
        port,
        waiting: Mutex::new(waiting),
        listens,
    })
}

impl Calls {
    /// Takes the next connection, and carries it through this stream until it ends.
    pub async fn carry(&self, stream: &mut Stream) -> Result<()> {
        let next = async {
            let mut waiting = self.waiting.lock().await;
            waiting.recv().await
        };
        let call = tokio::select! {
            call = next => call,
            // The server does not want it any more.
            over = stream.into.over_early() => match over {
                Err(e) => return Err(e.to_string()),
                Ok(()) => return Ok(()),
            },
        };
        let Some(call) = call else { return Ok(()) };
        let _ = call.set_nodelay(true);
        let (mut from, mut to) = call.into_split();
        let Stream { out, into } = stream;
        let going = async {
            let mut part = vec![0; PART];
            while let Ok(read @ 1..) = from.read(&mut part).await {
                if out.send(&part[..read]).await.is_err() {
                    return;
                }
            }
            let _ = out.end().await;
        };
        let coming = async {
            while let Ok(Piece::Bytes(bytes)) = into.next().await {
                if to.write_all(&bytes).await.is_err() {
                    return;
                }
            }
            let _ = to.shutdown().await;
        };
        // Once the server has said everything, nobody waits for more questions.
        tokio::pin!(going);
        tokio::select! {
            () = coming => {}
            () = async { (&mut going).await; std::future::pending::<()>().await } => {}
        }
        Ok(())
    }
}

/// Removes everything of jobs whose names begin like this, and that are ours.
pub(crate) async fn clear(program: &str, name: &str, label: &str) {
    if program.is_empty() {
        return;
    }
    let (name, label) = (format!("name={name}"), format!("label={label}"));
    for (list, remove) in [
        (&["ps", "--all"][..], &["rm", "--force", "--volumes"][..]),
        (&["volume", "ls"], &["volume", "rm", "--force"]),
        (&["network", "ls"], &["network", "rm"]),
    ] {
        let list = [list, &["--quiet", "--filter", &name, "--filter", &label]].concat();
        let found = asks(program, &list).await.unwrap_or_default();
        let found: Vec<&str> = found.split_whitespace().collect();
        if !found.is_empty() {
            let _ = asks(program, &[remove, &found[..]].concat()).await;
        }
    }
}
