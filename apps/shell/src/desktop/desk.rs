//! What the desktop app does while no window is open: it watches the engine, keeps the tray and
//! its window up to date, and tells people what they should know.

use super::{near, notices, tray};
use crate::clock;
use nbk_desktop::{Engine, FRAMES, Glance, Heard, Kept, Notices, Pause, Tray, is_quiet};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

/// The window of the tray listens to this.
pub(super) const NEWS: &str = "desktop://tray";
/// The same for what it shows of the settings.
const SETTINGS: &str = "desktop://settings";
/// How long one picture of the icon stands while something moves.
const FRAME: Duration = Duration::from_millis(450);
/// News in quick succession are looked at once.
const SHORTLY: Duration = Duration::from_millis(120);

/// The desktop's own state, one for the whole app.
pub(crate) struct Desk {
    engine: Mutex<Option<Arc<dyn Engine>>>,
    /// Why there is no engine, although somebody is signed in.
    broken: Mutex<Option<String>>,
    kept: Mutex<Kept>,
    file: PathBuf,
    now: Mutex<Tray>,
    /// Held while folders are put on the disk or let go, so that neither sees the other half done.
    arranging: Mutex<()>,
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

/// Makes the desk, and answers with what starts it once the tray is there to be drawn. The engine
/// comes with [`Desk::follow`], once somebody is signed in.
pub(super) fn begin(app: &AppHandle) -> tauri::Result<impl FnOnce() + use<>> {
    let file = app.path().app_config_dir()?.join("desktop.json");
    let (bell, rings) = mpsc::channel();
    let kept = Kept::read(&file);
    let to = app.clone();
    near::begin(kept.direct != Some(false), move || {
        let _ = to.emit_to(tray::WINDOW, SETTINGS, ());
    });
    app.manage(Desk {
        engine: Mutex::default(),
        broken: Mutex::default(),
        kept: Mutex::new(kept),
        file,
        now: Mutex::new(nbk_desktop::tray(&without(None), None, None)),
        arranging: Mutex::default(),
        bell,
    });
    // For looking at the tray without a server: `NBK_SCENE=stuck`.
    #[cfg(debug_assertions)]
    if let Some(scene) = std::env::var("NBK_SCENE")
        .ok()
        .and_then(|it| it.parse().ok())
    {
        app.state::<Desk>()
            .follow(Ok(Some(Arc::new(nbk_desktop::StandIn::new(scene)))));
    }
    let app = app.clone();
    Ok(move || {
        thread::spawn(move || watch(&app, &rings));
    })
}

/// What is shown without an engine: that somebody has to sign in, or why there is none.
fn without(broken: Option<String>) -> nbk_desktop::Status {
    nbk_desktop::Status {
        signed_out: broken.is_none(),
        trouble: broken.map(nbk_desktop::Trouble::Broken),
        ..Default::default()
    }
}

impl Desk {
    /// Watches this engine from now on, or none after signing out. Or says why there is none.
    pub(crate) fn follow(&self, engine: Result<Option<Arc<dyn Engine>>, String>) {
        let (engine, broken) = match engine {
            Ok(engine) => (engine, None),
            Err(why) => (None, Some(why)),
        };
        if let Some(engine) = &engine {
            let heard = engine.hear();
            let bell = self.bell.clone();
            // Ends with the engine, which drops the other side.
            thread::spawn(move || heard.iter().try_for_each(|it| bell.send(Wake::Heard(it))));
        }
        *lock(&self.broken) = broken;
        *lock(&self.engine) = engine;
        self.look();
    }

    /// The engine, if somebody is signed in.
    pub(super) fn engine(&self) -> Result<Arc<dyn Engine>, String> {
        let engine = lock(&self.engine).clone();
        engine.ok_or_else(|| {
            let broken = lock(&self.broken).clone();
            broken.unwrap_or_else(|| "You are signed out".into())
        })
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

    /// Whether this person was asked already what should always be here.
    pub(super) fn has_asked(&self, user: &str) -> bool {
        lock(&self.kept).asked.iter().any(|one| one == user)
    }

    /// Whether there is no engine although somebody is signed in. Then nothing can be kept.
    pub(super) fn is_broken(&self) -> bool {
        lock(&self.broken).is_some()
    }

    /// They were asked, and this is what they chose.
    pub(super) fn keep_here(&self, user: String, nodes: &[nbk_core::NodeId]) -> Result<(), String> {
        let engine = self.engine()?;
        for node in nodes {
            engine
                .always(node, true)
                .map_err(|error| error.to_string())?;
        }
        self.remember(|kept| kept.asked.push(user));
        self.look();
        Ok(())
    }

    /// Stops syncing a folder. Its files stay.
    pub(super) fn let_go(&self, folder: i64) -> Result<(), String> {
        let _only = lock(&self.arranging);
        nbk_desktop::let_go(&*self.engine()?, folder).map_err(|error| error.to_string())
    }

    /// Pauses for some time, or goes on.
    pub(super) fn pause(&self, long: Option<Pause>) -> Result<(), String> {
        self.engine()?
            .pause(long.is_some())
            .map_err(|e| e.to_string())?;
        let clock = clock::now();
        self.remember(|kept| kept.resumes = long.and_then(|it| it.ends(clock.now, clock.minutes)));
        self.look();
        Ok(())
    }

    /// Lets this computer and others in the same network pass files to each other, or not.
    pub(super) fn pass_directly(&self, on: bool) {
        self.remember(|kept| kept.direct = Some(on));
        near::turn(on);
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
    let _only = lock(&desk.arranging);
    let wrong = nbk_desktop::arrange(&*engine, &root);
    let wrong = wrong.unwrap_or_else(|error| vec![error.to_string()]);
    if *said != wrong {
        wrong
            .iter()
            .for_each(|one| eprintln!("could not arrange the folders: {one}"));
        *said = wrong;
    }
}

fn watch(app: &AppHandle, rings: &mpsc::Receiver<Wake>) {
    let desk = app.state::<Desk>();
    let home = app.path().home_dir().ok();
    let mut notices = Notices::after(lock(&desk.kept).told.clone());
    let mut frame = 0;
    let mut drawn = None;
    let mut said = Vec::new();
    loop {
        let began = Instant::now();
        arrange(app, &desk, &mut said);
        let status = match desk.engine() {
            Ok(engine) => engine.status().unwrap_or_else(|error| nbk_desktop::Status {
                trouble: Some(nbk_desktop::Trouble::Broken(error.to_string())),
                ..Default::default()
            }),
            Err(_) => without(lock(&desk.broken).clone()),
        };
        let clock = clock::now();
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
            // The page shows which of them are on the disk.
            let _ = app.emit_to("main", "changed", ());
            let quiet = || {
                let settings = desk.engine().map(|engine| engine.quiet());
                settings.is_ok_and(|it| is_quiet(&it, clock))
            };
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
            // The engine says that a folder is another one, and not that its last file is there.
            _ if status
                .folders
                .iter()
                .any(|one| one.own.is_none() && one.left > 0) =>
            {
                Duration::from_secs(3)
            }
            _ => Duration::from_secs(600),
        };
        // With very many files, looking takes a moment. Then it is done less often, so that most of
        // the time is left for syncing.
        let rest = SHORTLY.max(began.elapsed() * 5);
        let mut heard = rings.recv_timeout(wait).ok();
        let until = Instant::now() + rest;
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
        clock::now(),
        looking_at.as_deref(),
        &clock::moment,
    );
    if let Some(one) = show {
        notices::show(app, one);
    }
}
