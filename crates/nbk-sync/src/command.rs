//! What `nbk sync <folder>` does. A whole device without an app.

use crate::{Connect, Decision, Device, Folder, FolderState, Heard, Server, Settings};
use nbk_core::{Error, Result, Target};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// What to keep in step, and how.
#[derive(Debug, Clone)]
pub struct Sync {
    /// Where the device keeps what it knows. The same every time for the same
    /// account, or everything is looked at from the start.
    pub state: PathBuf,
    /// The folder on this computer.
    pub folder: PathBuf,
    /// The node it belongs to. If there is none with this path yet, it is made in
    /// the folder above, which has to be there.
    pub node: Target,
    /// Stop when everything is the same on both sides, and do not go on.
    pub once: bool,
    /// What to do if half of the folder is gone. Without it, the command says so
    /// and waits.
    pub decide: Option<Decision>,
    /// Do not keep it in step any more. Both sides stay as they are.
    pub forget: bool,
    /// Somebody looked at who can open what, after the server was put back from a
    /// backup. So it gets what only this computer still has: [`Device::give_back`].
    pub give_back: bool,
    /// What people call this computer.
    pub name: String,
}

/// Something to print.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// How the folder is doing, whenever that is different.
    Folder(Box<Folder>),
    /// The connection is there, or is gone.
    Online(bool),
    /// What is left, and what is moving, as one short text.
    Progress(String),
    /// What cannot be kept in step, whenever that is different.
    Problems(Vec<crate::Problem>),
    /// So many things are only here, because the server was put back from a backup and
    /// forgot who lost access since. See [`Sync::give_back`].
    Held(usize),
    /// Something people should know.
    Note(crate::Note),
    /// Something did not work, and is tried again.
    Trouble(String),
}

/// Keeps a folder in step with a node until `stop` is set, or once. Everything
/// there is to say goes to `say`.
pub fn sync(
    server: Arc<dyn Server>,
    what: &Sync,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Line),
) -> Result<()> {
    let settings = Settings {
        name: what.name.clone(),
        ..Settings::default()
    };
    let device = Device::open(&what.state, server, settings).map_err(|e| match e {
        crate::Error::InUse { .. } => {
            Error::refused(format!("{} is in step already", what.folder.display()))
        }
        e => e.into(),
    })?;
    if what.forget {
        let path = canonical(&what.folder)?;
        let known = device.folders()?.into_iter().find(|one| one.path == path);
        let known = known.ok_or_else(|| Error::refused("it is not in step with anything"))?;
        return device.disconnect(known.id);
    }
    let heard = device.hear();
    let threads = device.start(4);
    let done = come_back(&device, stop).and_then(|()| follow(&device, &heard, what, stop, say));
    device.stop();
    for thread in threads {
        // A thread that ended in a panic has said so on its own.
        let _ = thread.join();
    }
    if matches!(done, Err(Error::NoAccess { .. })) {
        // The folder stays as it is. What we had of it besides that goes now, also half of
        // a file, because nobody may start this again for a long time.
        device.it.live().clear_at = Duration::ZERO;
        device.it.clear_useless()?;
    }
    done
}

/// Somebody who was signed out or cut off the last time may have a new key by now.
/// Nothing is shown until the server has said who that is, so this waits for it.
fn come_back(device: &Device, stop: &AtomicBool) -> Result<()> {
    while device.status()?.signed_out && !stop.load(Ordering::Relaxed) {
        match crate::server::ask(&*device.it.server, nbk_core::op::GetMe {}, None) {
            // One of the threads finds that out as well, and writes it down.
            Ok(me) => match device.it.db.read(crate::about::me)? {
                Some(before) if before.user.id != me.user.id => {
                    return Err(crate::Error::SomebodyElse.into());
                }
                _ => device.nudge(),
            },
            Err(crate::Error::Server(e @ (Error::SignedOut | Error::CutOff))) => return Err(e),
            // The network is not there. It is tried again.
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Why the server does not know us any more. Whoever is cut off in the middle of a
/// request only hears that they are signed out, so this asks once more.
fn why_out(device: &Device) -> Result<Error> {
    if let Err(e @ crate::Error::Server(Error::CutOff)) =
        crate::server::ask(&*device.it.server, nbk_core::op::GetMe {}, None)
    {
        device.it.signed_out(e)?;
        device.it.forget_if_cut_off()?;
    }
    Ok(match device.status()?.cut_off {
        true => Error::CutOff,
        false => Error::SignedOut,
    })
}

fn follow(
    device: &Device,
    heard: &std::sync::mpsc::Receiver<Heard>,
    what: &Sync,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Line),
) -> Result<()> {
    let folder = find_or_connect(device, what)?;
    let began = Instant::now();
    let mut last: Option<Folder> = None;
    let mut said = String::new();
    let mut held = 0;
    let mut notes = device
        .status()?
        .notes
        .last()
        .map_or(0, |(number, _)| *number);
    let mut rests: Option<Instant> = None;
    // Counting what is left takes a moment with ten thousand files. So most of the time is
    // for the work itself.
    let mut pause = Duration::ZERO;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(pause);
        let first = match heard.recv_timeout(Duration::from_millis(200)) {
            Ok(first) => Some(first),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Everything that came at once is one look.
        for it in first.into_iter().chain(heard.try_iter()) {
            match it {
                Heard::Online(on) => say(Line::Online(on)),
                Heard::Trouble(e) => say(Line::Trouble(e.to_string())),
                // Somebody has to come and sign in, so there is nothing to wait for.
                Heard::SignedOut(true) => return Err(why_out(device)?),
                Heard::SignedOut(false)
                | Heard::Moving(_)
                | Heard::Node(_)
                | Heard::Folder(_)
                | Heard::Notice(_) => {}
            }
        }
        let looked = Instant::now();
        let status = device.status()?;
        pause = (looked.elapsed() * 5).min(Duration::from_secs(2));
        if status.signed_out {
            // Nothing is shown from that moment on, and the news of it can still be on
            // its way.
            return Err(why_out(device)?);
        }
        if status.held && what.give_back {
            device.give_back()?;
            continue;
        }
        let now_held = match status.held {
            true => status.stuck.iter().filter(|one| one.held).count(),
            false => 0,
        };
        if now_held > 0 && held == 0 {
            say(Line::Held(now_held));
        }
        held = now_held;
        for (number, note) in status.notes {
            if number > notes {
                notes = number;
                say(Line::Note(note));
            }
        }
        let Some(now) = status.folders.into_iter().find(|one| one.id == folder) else {
            return Err(Error::not_found("the folder"));
        };
        if last.as_ref().is_none_or(|last| last.state != now.state) {
            say(Line::Folder(Box::new(now.clone())));
        }
        let before = last.as_ref().map_or(&[][..], |last| &last.problems);
        if now.problems != before {
            say(Line::Problems(now.problems.clone()));
        }
        if let (FolderState::Asks { .. }, Some(decision)) = (&now.state, what.decide) {
            device.decide(folder, decision)?;
        }
        if matches!(now.state, FolderState::Lost | FolderState::PutAway { .. }) {
            return Err(Error::NoAccess {
                needs: nbk_core::Level::Read,
            });
        }
        let left = now.left + status.waiting + status.coming;
        let mut progress = match left {
            0 => "in step".to_owned(),
            left => format!("{left} to go"),
        };
        for one in &status.moving {
            let part = one.done * 100 / one.bytes.max(1);
            progress += &format!(", {} {part}%", one.name);
        }
        if progress != said {
            said.clone_from(&progress);
            say(Line::Progress(progress));
        }
        // It has to stay that way for a moment, because a file that was just
        // written is only looked at once it is quiet.
        let at_rest = left == 0 && now.looked && status.online && now.state == FolderState::Fine;
        rests = match (at_rest, rests) {
            (false, _) => None,
            (true, None) => Some(Instant::now()),
            (true, since) => since,
        };
        let long = rests.is_some_and(|since| since.elapsed() > Duration::from_secs(4));
        if what.once && long && began.elapsed() > Duration::from_secs(5) {
            return Ok(());
        }
        last = Some(now);
    }
    Ok(())
}

/// The number of the folder, connected now or before.
fn find_or_connect(device: &Device, what: &Sync) -> Result<i64> {
    let path = canonical(&what.folder)?;
    if let Some(known) = device.folders()?.into_iter().find(|one| one.path == path) {
        if known.state == FolderState::Lost {
            // It was closed to us, or we were cut off, and somebody wants it again.
            // Nobody knows any more what was the same, so what is different by now is
            // there twice. It is never made anew where somebody took it away.
            let node = device.it.learn(&what.node)?;
            device.disconnect(known.id)?;
            return device.connect(&node.into(), &path, Connect::Existing);
        }
        // Its node can have another path by now, and it can be that nobody answers.
        // Only if the path leads to something else, somebody asked for that.
        return match device.it.learn(&what.node) {
            Ok(node) if node != known.node => Err(Error::bad_input(
                "folder",
                format!("is in step with {} already. --forget ends that", known.name),
            )),
            _ => Ok(known.id),
        };
    }
    match device.connect(&what.node, &path, Connect::Existing) {
        Err(Error::NotFound { .. }) => {}
        done => return done,
    }
    // It does not exist yet, so it is made where the path says.
    let missing = || Error::not_found(what.node.to_string());
    let Target::Path(place) = &what.node else {
        return Err(missing());
    };
    let (name, above) = place.names().split_last().ok_or_else(missing)?;
    let above: Target = format!("/{}", above.join("/")).parse()?;
    match device.bring(&path, &above, Some(name)) {
        // Another computer made it a moment ago, so it is there after all.
        Err(Error::Taken { .. }) => device.connect(&what.node, &path, Connect::Existing),
        done => done,
    }
}

fn canonical(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .map_err(|e| Error::bad_input("folder", format!("{}: {e}", path.display())))
}
