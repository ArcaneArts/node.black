//! The disk under the desk in the boathouse, on this computer. Its files are in a
//! real folder beside the rest of the demo, so whoever changes one there is
//! somebody else who works on that disk.

use crate::make::art::Scene;
use crate::make::zip;
use crate::when::When;
use crate::{Error, Result};
use nbk_driver::{Time, Value, json};
use nbk_mount::stand_in::{BASE, Disk, PASSWORD, Running, USER, dav_at};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

/// Where it listens, if nobody else does: the port after the ones for mail.
const PORT: u16 = 4751;

/// It runs until this is dropped.
pub(crate) struct Nas {
    running: Running,
}

impl Nas {
    /// Starts it, with the files that are in this folder. A connected folder
    /// remembers the port, so once there is one it has to stay the same.
    pub async fn open(folder: &Path, port: Option<u16>) -> Result<Self> {
        let io = |why| Error::Io {
            at: folder.to_owned(),
            why,
        };
        let disk = Disk::kept(folder).map_err(io)?;
        let mut running = dav_at(disk.clone(), port.unwrap_or(PORT)).await;
        let taken = |e: &std::io::Error| e.kind() == ErrorKind::AddrInUse;
        if port.is_none() && running.as_ref().is_err_and(taken) {
            running = dav_at(disk, 0).await;
        }
        let running = running.map_err(io)?;
        Ok(Self { running })
    }

    pub fn port(&self) -> u16 {
        self.running.at.port()
    }

    /// How somebody connects it.
    pub fn settings(&self) -> Value {
        json!({
            "way": "webdav", "server": format!("http://{}/{BASE}", self.running.at),
            "user": USER, "password": PASSWORD,
        })
    }

    /// Puts what has gathered on it over the years there, unless that was done
    /// before.
    pub fn gather(folder: &Path, when: &When) -> Result<()> {
        if folder.join("read me first.txt").exists() {
            return Ok(());
        }
        let picture = |seed, sky, boats| {
            let scene = Scene {
                seed,
                sky,
                sun: (0.4, 0.35),
                fog: 0.15,
                boats,
                jetty: seed % 2 == 1,
            };
            scene.paint(720).jpeg()
        };
        let read_me = "This disk is under the desk in the boathouse. Lee knows how to open it.\n\n\
                       Drawings are the ones we built from. Please do not tidy them up.\n";
        let wages = "month,people,hours,paid\nJanuary,2,310,6200\nFebruary,2,296,5920\n\
                     March,3,470,9400\nApril,3,455,9100\n";
        let old = "boat,price\nhull 1,not for sale\nhull 2,1900\nhull 3,2100\nhull 4,2400\n";
        let text = |text: &str| text.as_bytes().to_vec();
        let older = [
            (
                "hull 4/lines.svg",
                include_str!("../content/workshop/lines.svg"),
            ),
            (
                "hull 4/what we changed.txt",
                "The bow is 3 cm lower, because Lee said so.\n",
            ),
        ];
        let older = older.map(|(name, text)| (name, text.as_bytes()));
        let files = [
            (-55, "read me first.txt", text(read_me)),
            (
                -60,
                "drawings/hull 5/lines.svg",
                text(include_str!("../content/workshop/lines.svg")),
            ),
            (
                -60,
                "drawings/hull 5/cutting list.csv",
                text(include_str!("../content/workshop/cutting list.csv")),
            ),
            (-61, "old price list.csv", text(old)),
            (
                -61,
                "drawings/older hulls.zip",
                zip::zip(&older, when.work(-61)),
            ),
            (
                -61,
                "photos/hull 1 in the water.jpg",
                picture(71, 3, &[(0.5, 0.6, true)][..]),
            ),
            (
                -60,
                "photos/hull 4, two of them.jpg",
                picture(38, 1, &[(0.3, 0.45, true), (0.7, 0.6, false)][..]),
            ),
            (-59, "photos/the slip, before.jpg", picture(93, 4, &[][..])),
            (-61, "wages/first months.csv", text(wages)),
        ];
        for (days, path, bytes) in files {
            put(&folder.join(path), &bytes, when.at(days, 15, 0))?;
        }
        Ok(())
    }
}

fn put(at: &Path, bytes: &[u8], written: Time) -> Result<()> {
    let write = || {
        fs::create_dir_all(at.parent().unwrap_or(at))?;
        fs::write(at, bytes)?;
        let time = UNIX_EPOCH + Duration::from_millis(written.unsigned_abs());
        fs::File::options().write(true).open(at)?.set_modified(time)
    };
    write().map_err(|why| Error::Io {
        at: at.to_owned(),
        why,
    })
}
