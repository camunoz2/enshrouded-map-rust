mod commands;
mod window;

use std::path::PathBuf;
use std::sync::Mutex;

use enshrouded_core::Db;
use tauri::path::BaseDirectory;
use tauri::Manager;

pub struct AppState {
    pub db: Mutex<Db>,
    /// Bundled `seed.json`, if the importer was run before building.
    pub seed_path: Option<PathBuf>,
}

pub fn run() {
    tauri::Builder::default()
        // Must be the first plugin: a second launch only focuses this window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| window::focus_existing(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let mut db = Db::open(dir.join("pins.sqlite"))?;

            let seed_path = app
                .path()
                .resolve("seed.json", BaseDirectory::Resource)
                .ok()
                .filter(|p| p.exists());
            match &seed_path {
                Some(p) => match db.apply_seed_json_if_changed(&std::fs::read_to_string(p)?) {
                    Ok(Some(r)) => eprintln!(
                        "seed loaded: {} categories, {} markers, {} removed",
                        r.categories, r.upserted, r.removed
                    ),
                    Ok(None) => {}
                    Err(e) => eprintln!("seed not loaded: {e}"),
                },
                None => eprintln!("no bundled seed.json; run `npm run import-wiki` and rebuild"),
            }

            app.manage(AppState { db: Mutex::new(db), seed_path });
            window::setup(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_categories,
            commands::list_pins,
            commands::progress,
            commands::create_pin,
            commands::update_pin,
            commands::delete_pin,
            commands::set_found,
            commands::set_user_note,
            commands::export_progress,
            commands::import_progress,
            commands::reseed,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
