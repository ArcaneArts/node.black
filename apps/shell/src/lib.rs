//! What every node.black app shares: its window, its tray, and the Rust that keeps working when
//! no window is open. An app adds a name, an icon and a few words about itself. See `docs/APPS.md`.

mod clock;
#[cfg(desktop)]
mod desktop;
#[cfg_attr(mobile, allow(dead_code))]
mod engine;
mod handed;
mod line;
mod links;
#[cfg_attr(desktop, allow(dead_code))]
mod news;
#[cfg(debug_assertions)]
mod ours;
#[cfg_attr(desktop, allow(dead_code))]
pub mod work;

use tauri::Manager;

/// What an app says about itself, under `plugins` in its `tauri.conf.json`.
#[derive(Debug, Default, Clone, serde::Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct App {
    /// The one app that this is, such as `calendar`. The main app has none, and shows everything.
    only: Option<String>,
    /// What the share sheet of a phone offers to it, as kinds of files: `text/plain`, `image/*`.
    /// Read while building.
    #[allow(dead_code)]
    takes: Vec<String>,
    /// What touching and holding the icon offers. Read while building.
    #[allow(dead_code)]
    adds: Vec<serde_json::Value>,
    /// Reminders to the minute. Android's store allows this for calendars. Read while building.
    #[allow(dead_code)]
    exact: bool,
    /// People can call each other in it, so it may ask for the microphone and the camera. Read while
    /// building.
    #[allow(dead_code)]
    calls: bool,
}

impl App {
    /// Reads them. A mistake in there shows when somebody opens the app for the first time.
    fn of(app: &tauri::AppHandle) -> Result<Self, String> {
        match app.config().plugins.0.get("node-black") {
            Some(words) => serde_json::from_value(words.clone()).map_err(|e| e.to_string()),
            None => Ok(Self::default()),
        }
    }
}

/// Whether this is the app with everything in it, and not one for a single job.
#[cfg(desktop)]
fn is_main(app: &tauri::AppHandle) -> bool {
    App::of(app).is_ok_and(|words| words.only.is_none())
}

/// What the page needs to know about the app it runs in.
#[derive(serde::Serialize)]
struct About {
    name: String,
    version: String,
    only: Option<String>,
    /// `ios`, `android`, `macos`, `windows` or `linux`.
    system: &'static str,
    /// Whether this is a build for ourselves.
    debug: bool,
    /// Asked of SQLite itself, so an answer means that it is in the app and works.
    sqlite: String,
    /// When the phone last let us work in the background.
    looked: Vec<work::Looked>,
}

#[tauri::command]
fn about(app: tauri::AppHandle) -> Result<About, String> {
    let sqlite = rusqlite::Connection::open_in_memory()
        .and_then(|db| db.query_row("select sqlite_version()", [], |row| row.get(0)))
        .map_err(|error| error.to_string())?;
    let config = app.config();
    let words = App::of(&app)?;
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let about = About {
        name: config.product_name.clone().unwrap_or_default(),
        version: config.version.clone().unwrap_or_default(),
        only: words.only,
        system: std::env::consts::OS,
        debug: cfg!(debug_assertions),
        sqlite,
        looked: work::looked(&folder),
    };
    // Proof that a page came up and reached Rust. The checks on GitHub look for this line.
    println!(
        "{} {} has a page, and SQLite {}",
        about.name, about.version, about.sqlite
    );
    Ok(about)
}

/// Runs an app until someone quits it.
///
/// # Panics
///
/// If the app cannot start at all, for example because the system has no web view.
pub fn run(context: tauri::Context) {
    #[cfg(desktop)]
    if desktop::git::asked(&context.config().identifier) {
        return;
    }
    // An iPhone may start us only to work. Then there is never a window, and Tauri never begins.
    #[cfg(target_os = "ios")]
    {
        if let Some(home) = std::env::home_dir() {
            let ours = home.join("Library/Application Support");
            work::lives_in(ours.join(&context.config().identifier));
        }
        tauri_plugin_nbk_phone::early();
    }

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(links::Waiting::default())
        .manage(line::Line::default())
        .manage(line::live::Lives::default())
        .register_asynchronous_uri_scheme_protocol("nbk", |cx, request, answer| {
            let app = cx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                answer.respond(line::contents(app, request).await);
            });
        })
        .invoke_handler(tauri::generate_handler![
            about,
            engine::keeps,
            engine::chosen,
            engine::always,
            handed::hand,
            #[cfg(debug_assertions)]
            handed::handed_is,
            links::arrived,
            links::share,
            line::place,
            line::find_server,
            line::belong,
            line::together::next_door,
            line::together::go_on,
            line::auth,
            line::outside,
            line::run,
            line::live::live_open,
            line::live::live_say,
            line::live::live_close,
            #[cfg(debug_assertions)]
            ours::said,
            #[cfg(debug_assertions)]
            ours::try_secret,
        ]);

    #[cfg(debug_assertions)]
    let builder = ours::serve(builder);

    #[cfg(desktop)]
    let builder = desktop::plugins(builder).setup(|app| {
        handed::tidy(&handed::folder(app.handle())?);
        line::begin(app.handle());
        desktop::start(app)?;
        // Not before the tray is there, which shows what the engine does.
        let app = app.handle().clone();
        tauri::async_runtime::spawn(async move { line::open_engine(&app).await });
        Ok(())
    });

    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_haptics::init())
        .plugin(tauri_plugin_nbk_phone::init())
        .setup(|app| {
            work::lives_in(app.path().app_data_dir()?);
            handed::tidy(&handed::folder(app.handle())?);
            line::begin(app.handle());
            let page = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default());
            // The bar with arrows above the keyboard belongs to web pages, not to apps.
            #[cfg(target_os = "ios")]
            let page = page.with_input_accessory_view_builder(|_| None);
            page.build()?;
            Ok(())
        });

    #[allow(unused_mut)]
    let mut app = builder.build(context).expect("the app starts");
    #[cfg(desktop)]
    desktop::before(&mut app);
    app.run(|app, event| {
        #[cfg(target_os = "ios")]
        if let tauri::RunEvent::Opened { urls } = &event
            && let Some(url) = urls.last()
        {
            links::come(app, url.as_str());
        }
        #[cfg(desktop)]
        desktop::on(app, &event);
        #[cfg(mobile)]
        let _ = (app, event);
    });
}
