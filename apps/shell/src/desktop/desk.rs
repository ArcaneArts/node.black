//! What the desktop app does while no window is open: it watches the engine, keeps the tray and
//! its window up to date, and tells people what they should know.

use super::{notices, tray};
use nbk_desktop::{
    Clock, Engine, FRAMES, Glance, Heard, Kept, Notices, Pause, Scene, StandIn, Tray, is_quiet,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

/// The window of the tray listens to this.
pub(super) const NEWS: &str = "desktop://tray";
/// How long one picture of the icon stands while something moves.
const FRAME: Duration = Duration::from_millis(450);
/// News in quick succession are looked at once.
const SHORTLY: Duration = Duration::from_millis(120);

/// The desktop's own state, one for the whole app.
pub(crate) struct Desk {
    engine: Mutex<Option<Arc<dyn Engine>>>,
    kept: Mutex<Kept>,
    file: PathBuf,
    now: Mutex<Tray>,
    bell: mpsc::Sender<Wake>,
}

enum Wake {
    Heard(Heard),
    /// Somebody pressed something, or the engine is another one.
    Look,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts watching. The engine comes with [`Desk::follow`], once somebody is signed in.
pub(super) fn begin(app: &AppHandle) -> tauri::Result<()> {
    let file = app.path().app_config_dir()?.join("desktop.json");
    let (bell, rings) = mpsc::channel();
    app.manage(Desk {
        engine: Mutex::default(),
        kept: Mutex::new(Kept::read(&file)),
        file,
        now: Mutex::new(nbk_desktop::tray(&signed_out(), None, None)),
        bell,
    });
    // For looking at the tray without a server: `NBK_SCENE=stuck`.
    #[cfg(debug_assertions)]
    if let Some(scene) = std::env::var("NBK_SCENE")
        .ok()
        .and_then(|it| it.parse::<Scene>().ok())
    {
        app.state::<Desk>()
            .follow(Some(Arc::new(StandIn::new(scene))));
    }
    let app = app.clone();
    thread::spawn(move || watch(&app, &rings));
    Ok(())
}

fn signed_out() -> nbk_desktop::Status {
    nbk_desktop::Status {
        signed_out: true,
        ..Default::default()
    }
}

impl Desk {
    /// Watches this engine from now on, or none after signing out.
    pub(crate) fn follow(&self, engine: Option<Arc<dyn Engine>>) {
        if let Some(engine) = &engine {
            let heard = engine.hear();
            let bell = self.bell.clone();
            // Ends with the engine, which drops the other side.
            thread::spawn(move || heard.iter().try_for_each(|it| bell.send(Wake::Heard(it))));
        }
        *lock(&self.engine) = engine;
        self.look();
    }

    /// The engine, if somebody is signed in.
    pub(super) fn engine(&self) -> Result<Arc<dyn Engine>, String> {
        lock(&self.engine)
            .clone()
            .ok_or_else(|| "You are signed out".into())
    }

    /// What the tray shows right now.
    pub(super) fn tray(&self) -> Tray {
        lock(&self.now).clone()
    }

    /// Looks again now.
    pub(super) fn look(&self) {
        let _ = self.bell.send(Wake::Look);
    }

    /// The folder with everything that is always synced.
    pub(super) fn root(&self, app: &AppHandle) -> tauri::Result<PathBuf> {
        match &lock(&self.kept).root {
            Some(root) => Ok(root.clone()),
            None => Ok(app.path().home_dir()?.join("node.black")),
        }
    }

    /// Pauses for some time, or goes on.
    pub(super) fn pause(&self, long: Option<Pause>) -> Result<(), String> {
        self.engine()?
            .pause(long.is_some())
            .map_err(|e| e.to_string())?;
        let clock = clock();
        self.remember(|kept| kept.resumes = long.and_then(|it| it.ends(clock.now, clock.minutes)));
        self.look();
        Ok(())
    }

    fn remember(&self, how: impl FnOnce(&mut Kept)) {
        let mut kept = lock(&self.kept);
        how(&mut kept);
        if let Err(error) = kept.write(&self.file) {
            eprintln!("could not write {}: {error}", self.file.display());
        }
    }
}

/// Puts what is always synced on the disk, and says once what does not work.
fn arrange(app: &AppHandle, desk: &Desk, said: &mut Vec<String>) {
    let (Ok(engine), Ok(root)) = (desk.engine(), desk.root(app)) else {
        return;
    };
    let throw_away = |path: &Path| trash(path).map_err(|error| error.to_string());
    let wrong = nbk_desktop::arrange(&*engine, &root, throw_away);
    let wrong = wrong.unwrap_or_else(|error| vec![error.to_string()]);
    if *said != wrong {
        wrong
            .iter()
            .for_each(|one| eprintln!("could not arrange the folders: {one}"));
        *said = wrong;
    }
}

/// Puts a folder in the trash of the system, where people can take it out again.
fn trash(path: &Path) -> Result<(), trash::Error> {
    #[allow(unused_mut)]
    let mut how = trash::TrashContext::default();
    // The other way asks Finder to do it, and the system then asks the person whether we may.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(
        &mut how,
        trash::macos::DeleteMethod::NsFileManager,
    );
    how.delete(path)
}

/// The clock on the wall.
fn clock() -> Clock {
    let now = jiff::Zoned::now();
    Clock {
        now: now.timestamp().as_millisecond(),
        minutes: u16::try_from(i32::from(now.hour()) * 60 + i32::from(now.minute())).unwrap_or(0),
    }
}

/// A moment, for a notice.
fn moment(at: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default();
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%-d %b, %H:%M").to_string()
}

fn watch(app: &AppHandle, rings: &mpsc::Receiver<Wake>) {
    let desk = app.state::<Desk>();
    let home = app.path().home_dir().ok();
    let mut notices = Notices::after(lock(&desk.kept).told.clone());
    let mut frame = 0;
    let mut drawn = None;
    let mut said = Vec::new();
    loop {
        arrange(app, &desk, &mut said);
        let status = match desk.engine() {
            Ok(engine) => engine.status().unwrap_or_else(|error| nbk_desktop::Status {
                trouble: Some(nbk_desktop::Trouble::Broken(error.to_string())),
                ..Default::default()
            }),
            Err(_) => signed_out(),
        };
        let clock = clock();
        let resumes = lock(&desk.kept).resumes;
        if status.paused && resumes.is_some_and(|at| at <= clock.now) {
            // It ended while nobody looked, perhaps while the computer was off.
            if let Err(error) = desk.pause(None) {
                eprintln!("could not go on: {error}");
            }
        }
        let now = nbk_desktop::tray(&status, resumes, home.as_deref());

        let moving = now.glance == Glance::Moving;
        frame = if moving { (frame + 1) % FRAMES } else { 0 };
        if drawn != Some((now.glance, frame)) {
            tray::draw(app, now.glance, frame);
            drawn = Some((now.glance, frame));
        }
        if *lock(&desk.now) != now {
            tray::say(app, &now);
            let _ = app.emit_to(tray::WINDOW, NEWS, &now);
            let settings = desk.engine().map(|engine| engine.quiet()).ok();
            let quiet = settings.as_ref().is_some_and(|it| is_quiet(it, clock));
            // Somebody who never signed in here is not told that they are signed out.
            if desk.engine().is_ok() {
                let before: Vec<String> = notices.told().cloned().collect();
                let show = notices.from_tray(&now, quiet);
                show.into_iter().for_each(|one| notices::show(app, one));
                let told: Vec<String> = notices.told().cloned().collect();
                if told != before {
                    desk.remember(|kept| kept.told = told);
                }
            }
            *lock(&desk.now) = now;
        }

        let wait = match (moving, resumes) {
            (true, _) => FRAME,
            // Not longer than this, because the clock on the wall goes on while a computer sleeps.
            (_, Some(_)) => Duration::from_secs(20),
            _ => Duration::from_secs(600),
        };
        let mut heard = rings.recv_timeout(wait).ok();
        let until = Instant::now() + SHORTLY;
        while let Some(wake) = heard {
            if let Wake::Heard(Heard::Notice(notice)) = wake {
                tell(app, &desk, &notices, &notice);
            }
            heard = rings
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .ok();
        }
    }
}

fn tell(app: &AppHandle, desk: &Desk, notices: &Notices, notice: &nbk_core::Notice) {
    let Ok(engine) = desk.engine() else { return };
    let looking_at = super::looking_at(app);
    let show = notices.from_server(
        notice,
        &engine.quiet(),
        clock(),
        looking_at.as_deref(),
        &moment,
    );
    if let Some(one) = show {
        notices::show(app, one);
    }
}
