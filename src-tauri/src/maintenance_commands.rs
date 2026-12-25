use super::{commands, BusyGuard, OwnedBusyGuard, State};
use fileflow::{core, maintenance as m, organizer};
use serde::Serialize;
use std::{path::Path, sync::atomic::Ordering};
use tauri::Manager;
pub struct PreparedRestore {
    pub bundle: m::Bundle,
    pub expires: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub ticket: String,
    pub created_at: u64,
    pub version: String,
    pub profile_names: Vec<String>,
    pub rule_count: usize,
}
#[tauri::command]
pub async fn maintenance_overview(app: tauri::AppHandle) -> Result<m::Overview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = super::data_directory(&app)?;
        // Perform disk directory scanning for backups outside the global DB mutex.
        let backups = m::backup_page(&data, 0)?;
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        m::overview_with_backups(&c, &data, backups)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_backups(
    offset: usize,
    app: tauri::AppHandle,
) -> Result<m::BackupPage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        m::backup_page(&super::data_directory(&app)?, offset)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_areas(
    root_id: String,
    app: tauri::AppHandle,
) -> Result<Vec<m::Area>, String> {
    let root = {
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?
    };
    tauri::async_runtime::spawn_blocking(move || m::areas(&root))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_trash_area(
    root_id: String,
    kind: String,
    confirmed: bool,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<m::TrashAreaResult, String> {
    if window.label() != "main" {
        return Err("仅主窗口可执行暂存区清理".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请等待当前任务结束后再清理暂存区".into());
    }
    let guard = OwnedBusyGuard(s.busy.clone());
    let root = {
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        m::trash_staging_area(&root, &kind, confirmed)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_backup(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = super::data_directory(&app)?;
        let bytes = {
            let s = app.state::<State>();
            let c = s.db.lock().map_err(|e| e.to_string())?;
            m::create(&c)?
        };
        let guard = m::backup_dir(&data, true)?;
        let id = uuid::Uuid::new_v4().to_string();
        m::write_new(&guard.path.join(format!("{id}.fileflow.json")), &bytes)?;
        Ok(id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_export(diagnostic: bool, app: tauri::AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = {
            let s = app.state::<State>();
            let c = s.db.lock().map_err(|e| e.to_string())?;
            if diagnostic {
                m::diagnostics(&c, env!("FILEFLOW_BUILD_TIMESTAMP"))?
            } else {
                m::create(&c)?
            }
        };
        let name = if diagnostic {
            "FileFlow-脱敏诊断.json"
        } else {
            "FileFlow-配置备份.fileflow.json"
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter("JSON文件", &["json"])
            .save_file()
        else {
            return Ok(false);
        };
        m::write_new(&path, &bytes)?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn maintenance_prepare_restore(
    id: Option<String>,
    app: tauri::AppHandle,
) -> Result<Option<RestorePreview>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = super::data_directory(&app)?;
        let bytes = if let Some(id) = id {
            let guard = m::backup_dir(&data, false)?;
            let path = m::backup_path(&data, &id)?;
            let result = m::read_selected(&path)?;
            drop(guard);
            result
        } else {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("FileFlow配置备份", &["json"])
                .pick_file()
            else {
                return Ok(None);
            };
            m::read_selected(&path)?
        };
        let bundle = m::parse(&bytes)?;
        let ticket = uuid::Uuid::new_v4().to_string();
        let preview = RestorePreview {
            ticket: ticket.clone(),
            created_at: bundle.content.created_at,
            version: bundle.content.version.clone(),
            profile_names: bundle
                .content
                .packages
                .iter()
                .map(|p| {
                    p["profile"]["name"]
                        .as_str()
                        .unwrap_or("备份方案")
                        .to_string()
                })
                .collect(),
            rule_count: bundle
                .content
                .packages
                .iter()
                .map(|p| p["rules"].as_array().map_or(0, Vec::len))
                .sum(),
        };
        let s = app.state::<State>();
        let mut pending = s.maintenance_imports.lock().map_err(|e| e.to_string())?;
        pending.retain(|_, p| p.expires >= core::now());
        if pending.len() >= 3 {
            pending.clear();
        }
        pending.insert(
            ticket,
            PreparedRestore {
                bundle,
                expires: core::now() + 900,
            },
        );
        Ok(Some(preview))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn maintenance_restore(
    ticket: String,
    confirmed: bool,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<m::RestoreResult, String> {
    if !confirmed {
        return Err("请明确确认恢复为停用副本".into());
    }
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务再恢复配置".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut imports = s.maintenance_imports.lock().map_err(|e| e.to_string())?;
    let pending = imports
        .get(&ticket)
        .filter(|p| p.expires >= core::now())
        .ok_or("恢复确认已过期，请重新选择备份")?;
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let result = m::restore(&mut c, &pending.bundle, true)?;
    imports.remove(&ticket);
    commands::configuration_changed(&app);
    Ok(result)
}
#[tauri::command]
pub fn maintenance_discard_restore(ticket: String, s: tauri::State<State>) -> Result<(), String> {
    s.maintenance_imports
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&ticket);
    Ok(())
}
#[tauri::command]
pub async fn maintenance_open(
    location: String,
    root_id: Option<String>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let data = super::data_directory(&app)?;
    let path = match location.as_str() {
        "data" => data,
        "configBackups" => {
            let guard = m::backup_dir(&data, true)?;
            guard.path.clone()
        }
        area => {
            let id = root_id.ok_or("请先选择授权目录")?;
            let root = {
                let s = app.state::<State>();
                let c = s.db.lock().map_err(|e| e.to_string())?;
                organizer::roots(&c)?
                    .into_iter()
                    .find(|r| r.id == id)
                    .ok_or("目录未授权")?
            };
            let base = core::authorized(Path::new(&root.path))?;
            base.join(m::area_name(area)?)
        }
    };
    tauri::async_runtime::spawn_blocking(move || {
        super::authorization_commands::open_directory(&path)
    })
    .await
    .map_err(|e| e.to_string())?
}
