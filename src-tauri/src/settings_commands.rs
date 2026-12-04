use super::State;
use fileflow::settings::{self, Settings, Snapshot};
use tauri::Emitter;
#[tauri::command]
pub fn settings_get(s: tauri::State<State>) -> Result<Snapshot, String> {
    {
        let c = s.db.lock().map_err(|e| e.to_string())?;
        settings::get(&c)
    }
}
#[tauri::command]
pub fn settings_set(
    values: Settings,
    revision: u64,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<Snapshot, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let result = settings::set(&mut c, values, revision)?;
    let _ = app.emit("fileflow:settings-changed", &result);
    Ok(result)
}
#[tauri::command]
pub fn settings_reset(
    values: serde_json::Value,
    group: String,
) -> Result<serde_json::Value, String> {
    settings::reset(values, &group)
}
