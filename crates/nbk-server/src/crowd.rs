//! How many can be connected at once, and who leaves when it is full.
//!
//! Every connection takes up an open file, and the store needs some of those as
//! well. If strangers could take them all, nobody else would get in, and whoever
//! is in already could not save.
//!
//! So there is a number, below what the system allows. Somebody who shows a key
//! that works belongs here. Everybody else is a stranger, and when it is full,
//! the stranger who has been here longest makes room for whoever comes next.

use std::collections::BTreeMap;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::{Sleep, sleep};

/// How long somebody may take nothing of what we send. A browser stops taking a
/// film while it is paused, and asks again for the rest if we have hung up.
const TAKING: Duration = Duration::from_secs(5 * 60);

/// Everybody who is connected.
pub(crate) struct Crowd {
    /// `None` if there is no end.
    most: Option<usize>,
    inside: Mutex<Inside>,
}

#[derive(Default)]
struct Inside {
    last: u64,
    /// By when they came. Each can be told to leave.
    strangers: BTreeMap<u64, Arc<Notify>>,
    known: usize,
}

/// The place of one connection. It is free again when nobody has this any more.
#[derive(Clone)]
pub(crate) struct Seat(Arc<Place>);

struct Place {
    crowd: Arc<Crowd>,
    number: u64,
    known: AtomicBool,
    leave: Arc<Notify>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut inside = self.crowd.inside();
        if *self.known.get_mut() {
            inside.known -= 1;
        } else {
            // Not there if they were told to leave.
            inside.strangers.remove(&self.number);
        }
    }
}

impl Crowd {
    pub(crate) fn new(most: Option<usize>) -> Arc<Self> {
        Arc::new(Self {
            most,
            inside: Mutex::default(),
        })
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for somebody new. `None` if it is full of people who belong here.
    pub(crate) fn enter(self: &Arc<Self>) -> Option<Seat> {
        let mut inside = self.inside();
        let all = inside.strangers.len() + inside.known;
        if self.most.is_some_and(|most| all >= most) {
            let (_, oldest) = inside.strangers.pop_first()?;
            oldest.notify_one();
        }
        inside.last += 1;
        let (number, leave) = (inside.last, Arc::new(Notify::new()));
        inside.strangers.insert(number, leave.clone());
        Some(Seat(Arc::new(Place {
            crowd: self.clone(),
            number,
            known: AtomicBool::new(false),
            leave,
        })))
    }
}

impl Seat {
    /// They showed a key that works.
    pub(crate) fn belongs(&self) {
        let mut inside = self.0.crowd.inside();
        // Not there if they were told to leave, or belong here already.
        if inside.strangers.remove(&self.0.number).is_some() {
            inside.known += 1;
            self.0.known.store(true, Ordering::Relaxed);
        }
    }

    /// Waits until they have to make room.
    pub(crate) async fn has_to_leave(&self) {
        self.0.leave.notified().await;
    }
}

/// A connection that has a place for as long as it is open, and is over once
/// the other side takes nothing for too long.
pub(crate) struct Seated {
    stream: TcpStream,
    /// How long they may take nothing of what we send.
    how_long: Duration,
    /// Runs while we wait for them to take something.
    stuck: Option<Pin<Box<Sleep>>>,
    _seat: Seat,
}

impl Seated {
    pub(crate) fn new(stream: TcpStream, seat: Seat) -> Self {
        Self {
            stream,
            how_long: TAKING,
            stuck: None,
            _seat: seat,
        }
    }

    /// What came of trying to send something, unless that has taken too long.
    fn unless_stuck(
        &mut self,
        sent: Poll<io::Result<usize>>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<usize>> {
        if sent.is_ready() {
            self.stuck = None;
            return sent;
        }
        let how_long = self.how_long;
        let stuck = self.stuck.get_or_insert_with(|| Box::pin(sleep(how_long)));
        ready!(stuck.as_mut().poll(cx));
        Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
    }
}

impl AsyncRead for Seated {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = into.filled().len();
        let read = Pin::new(&mut self.stream).poll_read(cx, into);
        // Bytes in either direction are progress. A clone or a push can be quiet
        // one way for minutes while the other keeps moving.
        if matches!(read, Poll::Ready(Ok(())) if into.filled().len() > before) {
            self.stuck = None;
        }
        read
    }
}

impl AsyncWrite for Seated {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let sent = Pin::new(&mut self.stream).poll_write(cx, bytes);
        self.unless_stuck(sent, cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let sent = Pin::new(&mut self.stream).poll_write_vectored(cx, bytes);
        self.unless_stuck(sent, cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Whether somebody was told to leave.
    async fn told(seat: &Seat) -> bool {
        let told = tokio::time::timeout(Duration::from_millis(1), seat.has_to_leave());
        told.await.is_ok()
    }

    #[tokio::test]
    async fn strangers_make_room_and_nobody_else_does() {
        let crowd = Crowd::new(Some(3));
        let sam = crowd.enter().unwrap();
        sam.belongs();
        sam.belongs();
        let (first, second) = (crowd.enter().unwrap(), crowd.enter().unwrap());
        let third = crowd.enter().expect("a stranger makes room");
        assert!(told(&first).await, "the one who was here longest");
        assert!(!told(&second).await && !told(&third).await && !told(&sam).await);
        // Too late to stay, and it must not count twice.
        first.belongs();
        drop(first);
        second.belongs();
        third.belongs();
        assert!(crowd.enter().is_none(), "everybody belongs here");
        drop((second, third, sam));
        let inside = crowd.inside();
        assert_eq!((inside.known, inside.strangers.len()), (0, 0));
    }

    #[tokio::test]
    async fn without_a_number_everybody_gets_in() {
        let crowd = Crowd::new(None);
        let all: Vec<_> = (0..500).filter_map(|_| crowd.enter()).collect();
        assert_eq!(all.len(), 500);
        assert!(!told(&all[0]).await);
    }

    /// Two ends of a connection, the first one ours.
    async fn pair() -> (Seated, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let other = TcpStream::connect(listener.local_addr().unwrap());
        let (other, ours) = tokio::join!(other, listener.accept());
        let seat = Crowd::new(None).enter().unwrap();
        (Seated::new(ours.unwrap().0, seat), other.unwrap())
    }

    #[tokio::test]
    async fn whoever_takes_nothing_is_let_go() {
        let (mut ours, _other) = pair().await;
        ours.how_long = Duration::from_millis(200);
        // Far more than the system keeps on its way, so it fills up and the
        // other side, which never reads, has to take some for it to go on.
        let much = vec![0; 64 << 20];
        let send = tokio::spawn(async move { ours.write_all(&much).await });
        let end = tokio::time::timeout(Duration::from_secs(10), send).await;
        let end = end.expect("it gives up on its own").unwrap();
        assert_eq!(
            end.expect_err("nobody took it").kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[tokio::test]
    async fn whoever_takes_a_little_now_and_then_stays() {
        let (mut ours, mut other) = pair().await;
        let much = vec![7; 8 << 20];
        let send = tokio::spawn(async move { ours.write_all(&much).await });
        let mut got = 0;
        let mut piece = vec![0; 1 << 20];
        while got < 8 << 20 {
            got += other.read(&mut piece).await.unwrap();
        }
        send.await.unwrap().expect("all of it arrived");
    }
}
