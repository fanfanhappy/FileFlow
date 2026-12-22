use super::{commands, BusyGuard, State};
use fileflow::{file_explain, one_off, organizer};
use std::sync::atomic::Ordering;
use tauri::Manager;
#[tauri::command]
pub async fn one_off_preview(
    request: one_off::Request,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("请先完成当前文件任务".into());
        }
        let _guard = BusyGuard(&s.busy);
        one_off::create(
            &mut commands::open_db(&app)?,
            &request,
            &std::sync::atomic::AtomicBool::new(false),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn one_off_rule_draft(
    id: String,
    s: tauri::State<State>,
) -> Result<fileflow::core::Rule, String> {
    one_off::draft(&*s.db.lock().map_err(|e| e.to_string())?, &id)
}
#[tauri::command]
pub async fn file_rule_explain(
    root_id: String,
    profile_id: String,
    relative_path: String,
    app: tauri::AppHandle,
) -> Result<file_explain::FileDecision, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explain::inspect(
            &commands::open_db(&app)?,
            &root_id,
            &profile_id,
            &relative_path,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
