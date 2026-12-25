//! A small server to try working together on, without a network: it reads what
//! editors say from standard input, one JSON object on each line, and writes the
//! answers the same way. The files are in a folder.
//!
//! ```text
//! {"join":"a","node":"brief","client":"c1"}      the connection "a" opens a file
//! {"ask":"a","say":{"type":"push",…}}            and says something
//! {"leave":"a"}
//! {"write":"brief","text":"…","by":"claude","base":3}   another program saves the
//!                                                file it read as version 3
//! {"settle":"brief"}                             save now, then print the file
//! {"stop":true}
//! ```

use nbk_live::{File, Files, Join, Live, Pace, Save, Seat, Trouble, Who};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Files with every version they had: `brief@3`, and `brief@3.by` for who saved
/// it with which request.
struct Folder {
    path: PathBuf,
    writing: Mutex<()>,
}

impl Folder {
    fn hold(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn latest(&self, node: &str) -> Result<i64, Trouble> {
        let start = format!("{node}@");
        let entries = std::fs::read_dir(&self.path).map_err(|e| Trouble::Other(e.to_string()))?;
        let names = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok());
        let numbers = names.filter_map(|name| name.strip_prefix(&start)?.parse().ok());
        numbers.max().ok_or(Trouble::Gone)
    }
    fn save(&self, node: &str, save: &Save) -> Result<i64, Trouble> {
        let other = |e: std::io::Error| Trouble::Other(e.to_string());
        let _alone = self.hold();
        let latest = self.latest(node).unwrap_or(0);
        let next = save.base + 1;
        let place = self.path.join(format!("{node}@{next}"));
        let note = self.path.join(format!("{node}@{next}.by"));
        if latest >= next {
            let old = std::fs::read_to_string(&note).map_err(other)?;
            let same = old.lines().next() == Some(save.request.as_str());
            return if same { Ok(next) } else { Err(Trouble::Stale) };
        }
        let by = save.by.join(",");
        std::fs::write(&note, format!("{}\n{by}\n", save.request)).map_err(other)?;
        let new = self.path.join(format!("{node}.saving"));
        std::fs::write(&new, &save.bytes).map_err(other)?;
        std::fs::rename(&new, &place).map_err(other)?;
        Ok(next)
    }
}

impl Files for Folder {
    fn read(&self, node: &str) -> Result<File, Trouble> {
        let _alone = self.hold();
        let revision = self.latest(node)?;
        let read = |end: &str| std::fs::read(self.path.join(format!("{node}@{revision}{end}")));
        let bytes = read("").map_err(|e| Trouble::Other(e.to_string()))?;
        let note = String::from_utf8(read(".by").unwrap_or_default()).unwrap_or_default();
        let by = note.lines().nth(1).unwrap_or("somebody").to_owned();
        Ok(File {
            bytes,
            revision,
            by,
        })
    }
    fn write(&self, node: &str, save: &Save) -> Result<i64, Trouble> {
        self.save(node, save)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Line {
    Join {
        join: String,
        node: String,
        #[serde(flatten)]
        how: Join,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        reads: bool,
    },
    Ask {
        ask: String,
        say: serde_json::Value,
    },
    Leave {
        leave: String,
    },
    Write {
        write: String,
        text: String,
        by: String,
        base: i64,
    },
    Settle {
        settle: String,
    },
    Stop {
        #[allow(dead_code)]
        stop: bool,
    },
}

fn print(value: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // Whoever started this may be gone already.
    let _ = writeln!(out, "{value}").and_then(|()| out.flush());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args().nth(1).ok_or("give a folder")?);
    std::fs::create_dir_all(&path)?;
    let files = Arc::new(Folder {
        path: path.clone(),
        writing: Mutex::new(()),
    });
    let short = |name: &str, usual| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse().ok())
            .map_or(usual, Duration::from_millis)
    };
    let usual = Pace::default();
    let pace = Pace {
        quiet: short("QUIET", usual.quiet),
        most: short("MOST", usual.most),
        linger: short("LINGER", usual.linger),
    };
    let live = Live::open(path.join("live"), files.clone(), pace)?;
    let mut seats: HashMap<String, Seat> = HashMap::new();
    print(&serde_json::json!({ "ready": true }));
    for line in std::io::stdin().lock().lines() {
        match serde_json::from_str(&line?)? {
            Line::Join {
                join,
                node,
                how,
                name,
                reads,
            } => {
                let to = join.clone();
                let send = Box::new(move |text: &Arc<str>| {
                    let say: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
                    print(&serde_json::json!({ "to": to, "say": say }));
                });
                let name = name.unwrap_or_else(|| join.clone());
                let who = Who {
                    apart: false,
                    id: name.to_lowercase(),
                    name,
                };
                seats.insert(join, live.join(&node, how, who, !reads, send));
            }
            Line::Ask { ask, say } => {
                if let Some(seat) = seats.get(&ask) {
                    seat.ask(&say.to_string())?;
                }
            }
            Line::Leave { leave } => drop(seats.remove(&leave)),
            Line::Write {
                write,
                text,
                by,
                base,
            } => {
                live.settle(&write);
                let request = format!("{by}-{base}");
                let save = Save {
                    bytes: text.into_bytes(),
                    base,
                    by: vec![by],
                    request,
                };
                let saved = files.save(&write, &save);
                if let Ok(revision) = saved {
                    live.changed(&write, revision);
                }
                print(&serde_json::json!({ "wrote": write, "revision": saved.ok() }));
            }
            Line::Settle { settle } => {
                live.settle(&settle);
                let file = files.read(&settle)?;
                let text = String::from_utf8_lossy(&file.bytes).into_owned();
                print(
                    &serde_json::json!({ "file": settle, "text": text, "revision": file.revision }),
                );
            }
            Line::Stop { .. } => break,
        }
    }
    seats.clear();
    live.stop();
    print(&serde_json::json!({ "stopped": true }));
    Ok(())
}
