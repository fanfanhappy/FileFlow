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

#[tauri::command]
pub fn onboarding_status(s: tauri::State<State>) -> Result<fileflow::onboarding::Status, String> {
    fileflow::onboarding::status(&*s.db.lock().map_err(|e| e.to_string())?)
}
#[tauri::command]
pub fn onboarding_dismiss(
    revision: u64,
    s: tauri::State<State>,
) -> Result<fileflow::onboarding::Status, String> {
    fileflow::onboarding::dismiss(&mut *s.db.lock().map_err(|e| e.to_string())?, revision)
}
#[tauri::command]
pub fn onboarding_configure(
    input: fileflow::onboarding::Configure,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<fileflow::onboarding::Completed, String> {
    if s.busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("请等待当前任务结束后保存引导配置".into());
    }
    let _guard = super::BusyGuard(&s.busy);
    let result =
        fileflow::onboarding::configure(&mut *s.db.lock().map_err(|e| e.to_string())?, input)?;
    let _ = app.emit("fileflow:settings-changed", &result.settings);
    super::commands::configuration_changed(&app);
    Ok(result)
}
