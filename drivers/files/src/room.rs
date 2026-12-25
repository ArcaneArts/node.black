//! How much of all files together may be in memory at once.
//!
//! The reader only takes a few files at a time. Without this, everybody who
//! waits for it would hold a whole file while waiting, and a few hundred
//! requests for one large archive would take all the memory of the server.

use nbk_driver::{Body, Cx, Error, Result};
use std::sync::Arc;
use tokio::io::AsyncReadExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// In megabytes.
const ROOM: u32 = 1024;
const MEGABYTE: u64 = 1 << 20;

/// How many may unpack something at once. Each has up to 64 MB of it, whatever
/// the size of the archive, and the reader gets a copy.
const UNPACK: usize = 6;

/// The room there is. Copies share it.
#[derive(Debug, Clone)]
pub(crate) struct Room {
    megabytes: Arc<Semaphore>,
    unpack: Arc<Semaphore>,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            megabytes: Arc::new(Semaphore::new(ROOM as usize)),
            unpack: Arc::new(Semaphore::new(UNPACK)),
        }
    }
}

/// A file in memory. Its room is free again when this is dropped, so keep it
/// until the reader is done.
#[derive(Debug, Default)]
pub(crate) struct Held {
    /// The file, or its beginning.
    pub bytes: Vec<u8>,
    /// Whether that is all of it.
    pub all: bool,
    _room: Option<OwnedSemaphorePermit>,
}

impl Held {
    /// A file from an archive. Its room comes from [`Room::unpack`].
    pub fn unpacked(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            all: true,
            _room: None,
        }
    }
}

impl Room {
    /// Waits until something may be unpacked. Ask for this before reading the
    /// archive.
    pub async fn unpack(&self) -> Result<OwnedSemaphorePermit> {
        let turn = self.unpack.clone().acquire_owned().await;
        turn.map_err(|e| Error::broken(e.to_string()))
    }

    /// Reads the contents, up to `most` bytes. Nothing in it gives an empty one.
    pub async fn read(&self, cx: &Cx, most: u64) -> Result<Held> {
        let Some(body) = cx.open_contents().await? else {
            return Ok(Held::default());
        };
        let size = body.bytes;
        // Hundreds of open files are no better than their contents.
        drop(body);
        let open = async || Ok(cx.open_contents().await?.unwrap_or_else(Body::empty));
        self.fill(size, most, open).await
    }

    /// Reads whatever `open` gives, up to `most` bytes. Waits for room before the
    /// first byte, and without holding on to anything. `size` is how long it says
    /// it is.
    pub async fn fill(
        &self,
        size: Option<u64>,
        most: u64,
        open: impl AsyncFnOnce() -> Result<Body>,
    ) -> Result<Held> {
        let size = size.unwrap_or(most).min(most);
        // Twice, since the reader gets a copy.
        let need = u32::try_from(size.div_ceil(MEGABYTE) * 2).unwrap_or(ROOM);
        let room = self
            .megabytes
            .clone()
            .acquire_many_owned(need.clamp(1, ROOM))
            .await;
        let room = room.map_err(|e| Error::broken(e.to_string()))?;
        let body = open().await?;
        // It may have grown in the meantime. Then this is its beginning.
        let mut bytes = Vec::with_capacity(size as usize + 1);
        let read = body.from.take(size + 1).read_to_end(&mut bytes).await;
        read.map_err(|e| Error::bad_input("file", e.to_string()))?;
        let all = bytes.len() as u64 <= size;
        bytes.truncate(size as usize);
        Ok(Held {
            bytes,
            all,
            _room: Some(room),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ROOM, Room};
    use crate::Files;
    use nbk_driver::{Change, Level, Outcome, Value};
    use nbk_driver_test::Rig;
    use std::sync::Arc;
    use std::time::Duration;

    async fn rig(size: usize) -> Rig {
        let rig = Rig::create(Arc::new(Files::default()), "file", Value::Null).await;
        let rig = rig.unwrap();
        let cx = rig.cx("sam", Level::Write);
        let blob = cx.put_blob("", vec![b'a'; size]).await.unwrap();
        let wrote = Outcome::default().change(Change::Contents(blob));
        rig.save_for_test(&cx, wrote).await.unwrap();
        rig
    }

    #[tokio::test]
    async fn a_file_waits_until_there_is_room_for_it() {
        let rig = rig(3 << 20).await;
        let cx = rig.cx("sam", Level::Read);
        let room = Room::default();
        let held = room.read(&cx, 1 << 30).await.unwrap();
        assert_eq!((held.bytes.len(), held.all), (3 << 20, true));
        assert_eq!(room.megabytes.available_permits(), ROOM as usize - 6);
        // Somebody else has nearly everything.
        let others = room
            .megabytes
            .clone()
            .acquire_many_owned(ROOM - 8)
            .await
            .unwrap();
        let soon = Duration::from_millis(100);
        let next = tokio::time::timeout(soon, room.read(&cx, 1 << 30)).await;
        assert!(next.is_err(), "it did not wait");
        // Whoever gave up waiting left nothing behind.
        assert_eq!(room.megabytes.available_permits(), 2);
        drop(held);
        assert!(room.read(&cx, 1 << 30).await.unwrap().all);
        drop(others);
        assert_eq!(room.megabytes.available_permits(), ROOM as usize);
    }

    #[tokio::test]
    async fn a_file_that_is_too_large_gives_its_beginning() {
        let rig = rig(3 << 20).await;
        let cx = rig.cx("sam", Level::Read);
        let held = Room::default().read(&cx, 1 << 20).await.unwrap();
        assert_eq!((held.bytes.len(), held.all), (1 << 20, false));
    }
}
