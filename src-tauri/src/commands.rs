//! Commands the frontend calls (see src/api.ts). Database errors reach JS as
//! plain messages through `enshrouded_core::Error`'s `Serialize`.

use enshrouded_core::models::*;
use enshrouded_core::{Error, Result};
use tauri::State;

use crate::AppState;

macro_rules! db {
    ($state:expr) => {
        $state.db.lock().map_err(|_| Error::Invalid("database lock poisoned".into()))?
    };
}

#[tauri::command]
pub fn list_categories(state: State<AppState>) -> Result<Vec<Category>> {
    db!(state).list_categories()
}

#[tauri::command]
pub fn list_pins(state: State<AppState>) -> Result<Vec<Pin>> {
    db!(state).list_pins()
}

#[tauri::command]
pub fn progress(state: State<AppState>) -> Result<Vec<Progress>> {
    db!(state).progress()
}

#[tauri::command]
pub fn create_pin(state: State<AppState>, pin: NewPin) -> Result<Pin> {
    db!(state).create_pin(&pin)
}

#[tauri::command]
pub fn update_pin(state: State<AppState>, id: i64, patch: PinPatch) -> Result<Pin> {
    db!(state).update_pin(id, &patch)
}

#[tauri::command]
pub fn delete_pin(state: State<AppState>, id: i64) -> Result<()> {
    db!(state).delete_pin(id)
}

#[tauri::command]
pub fn set_found(state: State<AppState>, id: i64, found: bool) -> Result<Pin> {
    db!(state).set_found(id, found)
}

#[tauri::command]
pub fn set_user_note(state: State<AppState>, id: i64, note: String) -> Result<Pin> {
    db!(state).set_user_note(id, &note)
}

/// Writes a JSON backup of found flags, notes and own pins to `path`
/// (chosen by the user in a save dialog).
#[tauri::command]
pub fn export_progress(state: State<AppState>, path: String) -> Result<()> {
    let data = db!(state).export_progress()?;
    std::fs::write(path, serde_json::to_string_pretty(&data)?)?;
    Ok(())
}

#[tauri::command]
pub fn import_progress(state: State<AppState>, path: String) -> Result<ProgressImportReport> {
    let data: ProgressExport = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    db!(state).import_progress(&data)
}

/// Re-applies the bundled seed even if it hasn't changed.
#[tauri::command]
pub fn reseed(state: State<AppState>) -> Result<ImportReport> {
    let path = state
        .seed_path
        .as_ref()
        .ok_or_else(|| Error::Invalid("no seed.json bundled; run the importer and rebuild".into()))?;
    let seed = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    db!(state).apply_seed(&seed)
}
