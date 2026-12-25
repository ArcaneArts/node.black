//! Films and songs in a form that every browser plays, for a device that does not
//! know theirs. The program `ffmpeg` makes it, if somebody installed it on the
//! server. We bring none.
//!
//! A film from a stranger is as good a way into a program as any other file. So
//! ffmpeg gets only what it needs:
//!
//! | It cannot | Because |
//! | --- | --- |
//! | Reach the network, or read another file a film names | It may only open files, and only takes formats that hold everything themselves |
//! | See who runs the server, or its keys | It starts with an empty environment, in a folder of its own |
//! | Run forever, or for nobody | It is stopped when nobody has asked for a minute |
//! | Take the whole computer | One at a time, with half of the cores |
//! | Fill the disk | What it wrote is thrown away when newer ones need the room |
//!
//! What it makes is only ever a copy. It is in a folder that goes when the server
//! stops.

use crate::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::OnceCell;

/// Formats that hold everything themselves. Others can name files and servers, and
/// ffmpeg would open them.
const FORMATS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,flv,mpeg,mpegts,mpegvideo,ogg,wav,aiff,\
     amr,flac,mp3,aac,ac3,caf,ape,wv,rm,dv,mxf,w64,au,tta,dsf";
/// How much all copies take together, in bytes.
const MOST: u64 = 8 << 30;
/// The largest film that is copied, before ffmpeg starts on it.
const LARGEST: u64 = 16 << 30;
/// Who wants a copy asks every second or two.
const NOBODY: Duration = Duration::from_secs(60);
/// No film takes longer than this, and one that was made to does.
const ENDLESS: Duration = Duration::from_secs(4 * 60 * 60);
/// How much ffmpeg may say when something goes wrong.
const WORDS: u64 = 4000;

/// How far a copy is.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// It is being made. From 0 to 1, if that is known.
    Making(Option<f64>),
    /// It is there.
    Ready,
    /// It could not be made.
    Failed(String),
}

/// The copies there are, and the program that makes them. Clones share them.
#[derive(Clone, Default)]
pub struct Films(Arc<Inner>);

#[derive(Default)]
struct Inner {
    found: OnceCell<Option<Tool>>,
    /// Not made before somebody wants a copy.
    folder: Mutex<Option<TempDir>>,
    all: Mutex<HashMap<String, Copy>>,
    turn: tokio::sync::Mutex<()>,
}

struct Copy {
    state: State,
    file: PathBuf,
    bytes: u64,
    asked: Instant,
}

/// What is installed here.
#[derive(Debug, Clone)]
struct Tool {
    program: PathBuf,
    /// The best way it has to write a picture that every browser knows.
    picture: String,
}

impl std::fmt::Debug for Films {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Films({} copies)", hold(&self.0.all).len())
    }
}

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where people install it. A server that starts by itself often has a short list
/// of places to look in.
fn places() -> impl Iterator<Item = PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let known = [
        "/usr/bin",
        "/usr/local/bin",
        "/opt/homebrew/bin",
        "/snap/bin",
    ];
    let all: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let all = all.into_iter().chain(known.map(PathBuf::from));
    all.filter(|folder| folder.is_absolute())
}

async fn find() -> Option<Tool> {
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    for program in places().map(|folder| folder.join(&name)) {
        let mut ask = Command::new(&program);
        ask.args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let Ok(Ok(said)) = tokio::time::timeout(Duration::from_secs(20), ask.output()).await else {
            continue;
        };
        let said = String::from_utf8_lossy(&said.stdout).into_owned();
        let has = |encoder: &str| said.split_whitespace().any(|word| word == encoder);
        // The first does it well everywhere. The others use what the computer has.
        let known = ["libx264", "h264_videotoolbox", "libopenh264", "h264_mf"];
        if let Some(picture) = known.into_iter().find(|one| has(one))
            && has("aac")
        {
            let picture = picture.to_owned();
            return Some(Tool { program, picture });
        }
    }
    None
}

impl Films {
    /// Whether there is a program that can make copies.
    pub async fn work(&self) -> bool {
        self.0.found.get_or_init(find).await.is_some()
    }

    /// How far a copy is, if somebody wanted it before. Asking keeps it.
    pub fn state(&self, id: &str) -> Option<State> {
        let mut all = hold(&self.0.all);
        let copy = all.get_mut(id)?;
        copy.asked = Instant::now();
        Some(copy.state.clone())
    }

    /// Where a finished copy is.
    pub fn file(&self, id: &str) -> Option<PathBuf> {
        let mut all = hold(&self.0.all);
        let copy = all.get_mut(id).filter(|copy| copy.state == State::Ready)?;
        copy.asked = Instant::now();
        Some(copy.file.clone())
    }

    /// Begins to make a copy, unless somebody has. `from` is the film, `seconds` how
    /// long it is, and `sound` says that it is only sound.
    pub async fn make(
        &self,
        id: &str,
        from: impl tokio::io::AsyncRead + Send + Unpin + 'static,
        seconds: Option<f64>,
        sound: bool,
    ) -> Result<()> {
        let Some(tool) = self.0.found.get_or_init(find).await.clone() else {
            return Err(Error::unsupported("a film on this server"));
        };
        let folder = self.folder()?;
        {
            let mut all = hold(&self.0.all);
            if all.contains_key(id) {
                return Ok(());
            }
            let file = tempfile::Builder::new()
                .prefix("copy-")
                .suffix(if sound { ".m4a" } else { ".mp4" })
                .tempfile_in(&folder)
                .and_then(|file| file.into_temp_path().keep().map_err(|e| e.error));
            let copy = Copy {
                state: State::Making(None),
                file: file.map_err(Error::not_working)?,
                bytes: 0,
                asked: Instant::now(),
            };
            all.insert(id.to_owned(), copy);
        }
        let (films, id) = (self.clone(), id.to_owned());
        tokio::spawn(async move {
            let made = films.run(&tool, &id, from, seconds, sound, &folder).await;
            films.finish(&id, made);
        });
        Ok(())
    }

    fn folder(&self) -> Result<PathBuf> {
        let mut folder = hold(&self.0.folder);
        if folder.is_none() {
            let made = tempfile::Builder::new().prefix("nbk-films-").tempdir();
            *folder = Some(made.map_err(Error::not_working)?);
        }
        let folder = folder.as_ref().map(|folder| folder.path().to_owned());
        folder.ok_or_else(|| Error::not_working("there is no folder"))
    }

    fn finish(&self, id: &str, made: Result<()>) {
        let mut all = hold(&self.0.all);
        let Some(copy) = all.get_mut(id) else { return };
        match made {
            Ok(()) => {
                copy.bytes = std::fs::metadata(&copy.file).map_or(0, |about| about.len());
                copy.state = State::Ready;
            }
            // Nobody waited for it. The next one who asks starts over.
            Err(Error::Missing { .. }) => {
                let _ = std::fs::remove_file(&copy.file);
                all.remove(id);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&copy.file);
                copy.state = State::Failed(e.to_string());
            }
        }
        // Lets go of those that nobody asked for the longest.
        while all.values().map(|copy| copy.bytes).sum::<u64>() > MOST {
            let done = all
                .iter()
                .filter(|(one, copy)| copy.state == State::Ready && *one != id);
            let oldest = done
                .min_by_key(|(_, copy)| copy.asked)
                .map(|(id, _)| id.clone());
            let Some(gone) = oldest.and_then(|id| all.remove(&id)) else {
                break;
            };
            let _ = std::fs::remove_file(&gone.file);
        }
    }

    /// Whether somebody still wants it.
    fn wanted(&self, id: &str) -> bool {
        hold(&self.0.all)
            .get(id)
            .is_some_and(|copy| copy.asked.elapsed() < NOBODY)
    }

    fn tell(&self, id: &str, done: f64) {
        if let Some(copy) = hold(&self.0.all).get_mut(id) {
            copy.state = State::Making(Some(done.clamp(0.0, 1.0)));
        }
    }

    async fn run(
        &self,
        tool: &Tool,
        id: &str,
        from: impl tokio::io::AsyncRead + Send + Unpin + 'static,
        seconds: Option<f64>,
        sound: bool,
        folder: &Path,
    ) -> Result<()> {
        let _turn = self.0.turn.lock().await;
        let nobody = || Error::missing("person who waits");
        if !self.wanted(id) {
            return Err(nobody());
        }
        let to = hold(&self.0.all)
            .get(id)
            .map(|copy| copy.file.clone())
            .ok_or_else(nobody)?;
        // Many films say at their end what is in them, so it has to be a file.
        let film = tempfile::Builder::new().prefix("film-").tempfile_in(folder);
        let film = film.map_err(Error::not_working)?.into_temp_path();
        let mut into = tokio::fs::File::create(&film).await?;
        let mut from = from.take(LARGEST + 1);
        let here = tokio::runtime::Handle::current();
        // Whoever gives the film may make its thread wait for the disk.
        let copied = tokio::task::spawn_blocking(move || {
            here.block_on(async move {
                let long = tokio::io::copy(&mut from, &mut into).await?;
                into.flush().await?;
                std::io::Result::Ok(long)
            })
        });
        if copied.await.map_err(Error::not_working)?? > LARGEST {
            return Err(Error::too_much(crate::Limit::Input));
        }
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        let threads = (cores / 2).max(1).to_string();
        let mut command = Command::new(&tool.program);
        command.args([
            "-nostdin",
            "-hide_banner",
            "-v",
            "error",
            "-progress",
            "pipe:1",
            "-y",
        ]);
        command.args(["-protocol_whitelist", "file", "-format_whitelist", FORMATS]);
        command.arg("-i").arg(&film);
        command.args([
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-sn",
            "-dn",
            "-threads",
            &threads,
        ]);
        match sound {
            true => command.args(["-map", "0:a:0", "-vn"]),
            false => command.args([
                "-map", "0:v:0", "-map", "0:a:0?", "-c:v", &tool.picture, "-pix_fmt", "yuv420p",
                // No larger than most screens, and with sides that can be halved.
                "-vf", "scale=w='min(1920,iw)':h='min(1920,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
                "-b:v", "5M",
            ]),
        };
        if !sound && tool.picture == "libx264" {
            command.args([
                "-preset", "veryfast", "-crf", "23", "-maxrate", "8M", "-bufsize", "16M",
            ]);
        }
        command.args([
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-ac",
            "2",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ]);
        command.arg(&to);
        command
            .env_clear()
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(Error::not_working)?;
        let (out, errors) = (child.stdout.take(), child.stderr.take());
        let listen = async {
            let mut said = String::new();
            if let Some(errors) = errors {
                let mut errors = errors;
                let _ = (&mut errors).take(WORDS).read_to_string(&mut said).await;
                let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
            }
            said
        };
        let follow = async {
            let Some(out) = out else { return };
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let at = line
                    .strip_prefix("out_time_us=")
                    .and_then(|us| us.parse::<f64>().ok());
                if let (Some(at), Some(seconds)) = (at, seconds.filter(|s| *s > 0.0)) {
                    self.tell(id, at / 1e6 / seconds);
                }
            }
        };
        let left = async {
            while self.wanted(id) {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        };
        let work = async {
            let ((), said) = tokio::join!(follow, listen);
            (child.wait().await, said)
        };
        tokio::select! {
            (ended, said) = work => match ended? {
                status if status.success() => Ok(()),
                _ => {
                    let why = said.lines().last().unwrap_or("it did not say why");
                    Err(Error::damaged(why.trim().chars().take(200).collect::<String>()))
                }
            },
            () = left => Err(nobody()),
            () = tokio::time::sleep(ENDLESS) => Err(Error::too_much(crate::Limit::Time)),
        }
    }
}
