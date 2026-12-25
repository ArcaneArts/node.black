//! What every node.black app shares: its window, its tray, and the Rust that keeps working when
//! no window is open. An app adds a name, an icon and a page. See `docs/APPS.md`.

#[cfg(desktop)]
mod desktop;

/// What the page shows about the app it runs in.
#[derive(serde::Serialize)]
struct About {
    name: String,
    version: String,
    /// Asked of SQLite itself, so an answer means that it is in the app and works.
    sqlite: String,
}

#[tauri::command]
fn about(app: tauri::AppHandle) -> Result<About, String> {
    let sqlite = rusqlite::Connection::open_in_memory()
        .and_then(|db| db.query_row("select sqlite_version()", [], |row| row.get(0)))
        .map_err(|error| error.to_string())?;
    let config = app.config();
    let about = About {
        name: config.product_name.clone().unwrap_or_default(),
        version: config.version.clone().unwrap_or_default(),
        sqlite,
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
    let builder = tauri::Builder::default().invoke_handler(tauri::generate_handler![about]);

    #[cfg(desktop)]
    let builder = builder
        // Has to be the first plugin. Opening the app twice shows the window that is there.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show(app)
        }))
        .setup(|app| desktop::start(app).map_err(Into::into));

    #[cfg(mobile)]
    let builder = builder.setup(|app| {
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default()).build()?;
        Ok(())
    });

    let app = builder.build(context).expect("the app starts");
    app.run(|app, event| {
        #[cfg(desktop)]
        desktop::on(app, &event);
        #[cfg(mobile)]
        let _ = (app, event);
    });
}
