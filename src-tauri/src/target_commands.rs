// SPDX-License-Identifier: GPL-3.0-only
use super::{commands, BusyGuard, State};
use fileflow::{authorization, target_location};
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager};
fn main_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("请在主窗口选择目标位置".into())
    }
}
#[tauri::command]
pub async fn target_pick(
    root_id: Option<String>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Option<target_location::Choice>, String> {
    main_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut picker =
            rfd::FileDialog::new().set_title("选择目标文件夹（此步骤不会授予写入权限）");
        let c = commands::open_db(&app)?;
        if let Some(id) = root_id {
            if let Some(root) = fileflow::organizer::roots(&c)?
                .into_iter()
                .find(|r| r.id == id)
            {
                picker = picker.set_directory(root.path);
            }
        }
        let Some(path) = picker.pick_folder() else {
            return Ok(None);
        };
        let s = app.state::<State>();
        let result = s
            .target_picks
            .lock()
            .map_err(|e| e.to_string())?
            .prepare(&c, &path)
            .map(Some);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn target_discard(
    ticket: String,
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
) -> Result<(), String> {
    main_window(&window)?;
    s.target_picks
        .lock()
        .map_err(|e| e.to_string())?
        .discard(&ticket);
    Ok(())
}
#[tauri::command]
pub fn target_authorize(
    ticket: String,
    confirmed: bool,
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<target_location::Choice, String> {
    main_window(&window)?;
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前文件任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let choice = s
        .target_picks
        .lock()
        .map_err(|e| e.to_string())?
        .authorize(&mut c, &ticket, confirmed)?;
    let changed = target_location::Changed {
        roots: fileflow::organizer::roots(&c)?,
        invalidated_batches: vec![],
    };
    let _ = app.emit("fileflow:inline-authorization-changed", changed);
    Ok(choice)
}
#[tauri::command]
pub fn target_grant(
    selection: authorization::Selection,
    confirmed: bool,
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<target_location::Changed, String> {
    main_window(&window)?;
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前文件任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let changed = target_location::grant(
        &mut *s.db.lock().map_err(|e| e.to_string())?,
        &selection,
        confirmed,
    )?;
    let _ = app.emit("fileflow:inline-authorization-changed", &changed);
    let _ = app.emit("fileflow:queue-updated", ());
    Ok(changed)
}
