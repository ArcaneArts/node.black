//! Whole messages over TCP: two bytes for how long one is, and then the message.
//! What is in them is encrypted by whoever uses this.

use nbk_link::Pipe;
use std::io;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// How much is handed to the system at once.
const PART: usize = 256 << 10;
/// How many messages wait on either side. What a stream may have on its way is
/// limited by the line above this.
const WAITING: usize = 16;

/// Speaks over a connection until one of the two sides is gone.
pub(crate) fn pipe(socket: TcpStream) -> Pipe {
    // Without it, the last part of something waits for the next.
    let _ = socket.set_nodelay(true);
    let (from, to) = socket.into_split();
    let (send, mut sent) = mpsc::channel::<Vec<u8>>(WAITING);
    let (came, coming) = mpsc::channel(WAITING);
    tokio::spawn(async move {
        let mut to = BufWriter::with_capacity(PART, to);
        while let Some(message) = sent.recv().await {
            if write(&mut to, &message).await.is_err() {
                return;
            }
            // As long as there is more, it goes out together.
            while let Ok(message) = sent.try_recv() {
                if write(&mut to, &message).await.is_err() {
                    return;
                }
            }
            if to.flush().await.is_err() {
                return;
            }
        }
        let _ = to.shutdown().await;
    });
    tokio::spawn(async move {
        let mut from = BufReader::with_capacity(PART, from);
        loop {
            let read = async {
                let mut message = vec![0; usize::from(from.read_u16().await?)];
                from.read_exact(&mut message).await?;
                Ok::<_, io::Error>(message)
            };
            let message = tokio::select! {
                read = read => read,
                () = came.closed() => return,
            };
            let Ok(message) = message else { return };
            if came.send(message).await.is_err() {
                return;
            }
        }
    });
    Pipe {
        to: send,
        from: coming,
    }
}

async fn write(to: &mut (impl AsyncWriteExt + Unpin), message: &[u8]) -> io::Result<()> {
    let long = u16::try_from(message.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    to.write_u16(long).await?;
    to.write_all(message).await
}
