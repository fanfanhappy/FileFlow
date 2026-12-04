//! Compact secondary window. Only queues preview requests; never executes operations.
use super::{commands, desktop, input};
use fileflow::{core, organizer, settings};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex};
use tauri::{Emitter, Manager};
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub visible: bool,
    pub profile_id: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChoice {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub visible: bool,
    pub profile_id: Option<String>,
    pub profiles: Vec<ProfileChoice>,
    pub state: String,
    pub message: String,
    pub count: usize,
    pub request_id: Option<String>,
}
pub struct Dropzone {
    last: Mutex<(Option<String>, String, String, usize)>,
}
fn preferences(c: &rusqlite::Connection) -> Result<Preferences, String> {
    use rusqlite::OptionalExtension;
    let text: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='entry.dropzone'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(text) = text {
        return serde_json::from_str(&text)
            .map_err(|_| "悬浮投递设置无效，请在集成设置中重新选择方案".into());
    }
    Ok(Preferences {
        visible: false,
        profile_id: Some(settings::get(c)?.values.default_profile_id),
    })
}
fn store(c: &rusqlite::Connection, value: &Preferences) -> Result<(), String> {
    c.execute("INSERT INTO settings VALUES('entry.dropzone',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",rusqlite::params![serde_json::to_string(value).map_err(|e|e.to_string())?,core::now()]).map_err(|e|e.to_string())?;
    Ok(())
}
pub fn start(app: &tauri::AppHandle) {
    app.manage(Dropzone {
        last: Mutex::new((None, "idle".into(), "拖入文件，先生成预览".into(), 0)),
    });
    if commands::open_db(app)
        .and_then(|c| preferences(&c))
        .is_ok_and(|p| p.visible)
    {
        // WebView creation must not block the Windows setup/event-loop thread.
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(error) = show(&app) {
                let _ = app.emit("fileflow:input-error", error);
            }
        });
    }
}
pub fn show(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("dropzone") {
        return window.show().map_err(|e| e.to_string());
    }
    let window = tauri::WebviewWindowBuilder::new(
        app,
        "dropzone",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("FileFlow · 悬浮投递")
    .initialization_script(
        "Object.defineProperty(window,'__FILEFLOW_SURFACE__',{value:'dropzone'});",
    )
    .inner_size(264., 174.)
    .min_inner_size(264., 174.)
    .max_inner_size(264., 174.)
    .resizable(false)
    .decorations(false)
    .focused(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .visible(false)
    .build()
    .map_err(|e| format!("无法打开悬浮投递：{e}"))?;
    if let Some(monitor) = window.current_monitor().map_err(|e| e.to_string())? {
        let size = monitor.size();
        let pos = monitor.position();
        let scale = monitor.scale_factor();
        window
            .set_position(tauri::PhysicalPosition::new(
                pos.x + (size.width as f64 - 290. * scale).max(0.) as i32,
                pos.y + (size.height as f64 - 280. * scale).max(0.) as i32,
            ))
            .map_err(|e| e.to_string())?;
    }
    window.show().map_err(|e| e.to_string())
}
pub fn hide(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("dropzone") {
        w.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[tauri::command]
pub fn dropzone_status(app: tauri::AppHandle) -> Result<Status, String> {
    let c = commands::open_db(&app)?;
    let p = preferences(&c)?;
    let choices = organizer::profiles(&c)?
        .into_iter()
        .map(|p| ProfileChoice {
            id: p.id,
            name: p.name,
            enabled: p.enabled,
        })
        .collect();
    let d = app.state::<Dropzone>();
    let last = d.last.lock().map_err(|e| e.to_string())?;
    Ok(Status {
        visible: app
            .get_webview_window("dropzone")
            .is_some_and(|w| w.is_visible().unwrap_or(false)),
        profile_id: p.profile_id,
        profiles: choices,
        state: last.1.clone(),
        message: last.2.clone(),
        count: last.3,
        request_id: last.0.clone(),
    })
}
#[tauri::command]
pub async fn dropzone_configure(
    visible: Option<bool>,
    profile_id: Option<String>,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    if app
        .state::<desktop::Desktop>()
        .quitting
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Err("正在退出，请稍后重新打开FileFlow再投递".into());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let c = commands::open_db(&handle)?;
        let mut p = preferences(&c)?;
        if let Some(id) = profile_id {
            if !organizer::profiles(&c)?
                .iter()
                .any(|p| p.id == id && p.enabled)
            {
                return Err("请选择已启用的整理方案".into());
            }
            p.profile_id = Some(id);
        }
        if let Some(visible) = visible {
            if visible {
                show(&handle)?;
            } else {
                hide(&handle)?;
            }
            p.visible = visible;
        }
        store(&c, &p)?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    dropzone_status(app)
}
#[tauri::command]
pub async fn dropzone_submit(
    paths: Vec<PathBuf>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    if window.label() != "dropzone" {
        return Err("请从悬浮投递区提交文件".into());
    }
    if app
        .state::<desktop::Desktop>()
        .quitting
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Err("正在退出，请稍后重新打开FileFlow再投递".into());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let c = commands::open_db(&handle)?;
        let p = preferences(&c)?;
        let id = p.profile_id.as_deref().ok_or("请先选择整理方案")?;
        if !organizer::profiles(&c)?
            .iter()
            .any(|p| p.id == id && p.enabled)
        {
            return Err("当前方案已停用或移除，请重新选择".into());
        }
        drop(c);
        let proposal = input::propose_with_profile(&handle, paths, Some(id), "floatingDrop")?;
        let d = handle.state::<Dropzone>();
        let mut last = d.last.lock().map_err(|e| e.to_string())?;
        *last = (
            Some(proposal.id),
            if proposal.requires_authorization {
                "authorization"
            } else {
                "processing"
            }
            .into(),
            if proposal.requires_authorization {
                "请在主窗口确认只读访问"
            } else {
                "正在生成整理预览"
            }
            .into(),
            proposal.paths.len(),
        );
        desktop::show(&handle);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    dropzone_status(app)
}
#[tauri::command]
pub fn dropzone_feedback(
    id: String,
    state: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可更新预览结果".into());
    }
    let message = match state.as_str() {
        "ready" => "预览已生成，请在主窗口确认",
        "error" => "预览失败，请到主窗口重试",
        "cancelled" => "本次投递已取消",
        _ => return Err("无效的投递状态".into()),
    };
    let d = app.state::<Dropzone>();
    let mut last = d.last.lock().map_err(|e| e.to_string())?;
    if last.0.as_deref() != Some(&id) {
        return Ok(());
    }
    last.1 = state;
    last.2 = message.into();
    drop(last);
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_and_profile_preferences_do_not_grant_permissions_or_replace_global_settings() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        let old = settings::get(&c).unwrap();
        let mut p = preferences(&c).unwrap();
        assert!(!p.visible);
        assert_eq!(p.profile_id.as_deref(), Some("default"));
        p.visible = true;
        store(&c, &p).unwrap();
        assert!(preferences(&c).unwrap().visible);
        assert_eq!(settings::get(&c).unwrap().revision, old.revision);
        assert!(organizer::roots(&c).unwrap().is_empty());
    }
    #[test]
    fn corrupt_entry_preferences_are_not_silently_replaced_by_another_profile() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        c.execute(
            "INSERT INTO settings VALUES('entry.dropzone','broken',1,1)",
            [],
        )
        .unwrap();
        assert!(preferences(&c).is_err());
    }
}
