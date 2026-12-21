use super::{commands, BusyGuard, State};
use fileflow::{core, history_query, retention as r};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Mutex},
    time::Duration,
};
use tauri::{Emitter, Manager};
struct Prepared {
    expires: u64,
    policy: r::Policy,
    rows: Vec<r::Candidate>,
}
#[derive(Default)]
struct Maintenance {
    plans: Mutex<HashMap<String, Prepared>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    ticket: String,
    expires_at: u64,
    inventory: r::Inventory,
}
#[tauri::command]
pub fn pending_summary(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let c = commands::open_db(&app)?;
    let discovered: u64 = c
        .query_row(
            "SELECT COUNT(*) FROM queue WHERE state='pending'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let (ready,expired):(u64,u64)=c.query_row("SELECT COALESCE(SUM(CASE WHEN json_valid(payload) AND COALESCE(json_extract(payload,'$.expiresAt'),0)>=?1 THEN 1 ELSE 0 END),0),COALESCE(SUM(CASE WHEN json_valid(payload) AND COALESCE(json_extract(payload,'$.expiresAt'),0)>=?1 THEN 0 ELSE 1 END),0) FROM batches WHERE status='preview'",[core::now()],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|e.to_string())?;
    let actionable: u64 = c.query_row("SELECT COUNT(*) FROM batches b WHERE b.status='preview' AND json_valid(b.payload) AND COALESCE(json_extract(b.payload,'$.expiresAt'),0)>=?1 AND EXISTS(SELECT 1 FROM operations o WHERE o.batch_id=b.id AND o.state IN ('ready','conflict','blocked'))", [core::now()], |r| r.get(0)).map_err(|e|e.to_string())?;
    Ok(
        serde_json::json!({"discovered":discovered,"ready":ready,"expired":expired,"actionable":actionable}),
    )
}
fn disk_footprint(app: &tauri::AppHandle) -> (u64, u64, u64) {
    let Ok(dir) = super::data_directory(app) else {
        return (0, 0, 0);
    };
    let wal = ["fileflow.db-wal", "fileflow.db-shm"]
        .iter()
        .filter_map(|name| std::fs::metadata(dir.join(name)).ok().map(|m| m.len()))
        .sum();
    let mut backup_bytes = 0u64;
    let mut backup_count = 0u64;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("fileflow-before-v") && name.ends_with(".db") {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        backup_bytes += meta.len();
                        backup_count += 1;
                    }
                }
            }
        }
    }
    (wal, backup_bytes, backup_count)
}
fn attach_footprint(app: &tauri::AppHandle, inv: &mut r::Inventory) {
    let (wal, backup_bytes, backup_count) = disk_footprint(app);
    inv.wal_bytes = wal;
    inv.migration_backup_bytes = backup_bytes;
    inv.migration_backup_count = backup_count;
    let total_disk = inv.database_bytes + wal + backup_bytes;
    if total_disk > inv.policy.warning_mb * 1024 * 1024 {
        inv.warning = true;
    }
}
#[tauri::command]
pub async fn retention_inventory(app: tauri::AppHandle) -> Result<r::Inventory, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut inv = r::inventory(&commands::open_db(&app)?, core::now())?;
        attach_footprint(&app, &mut inv);
        Ok(inv)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn retention_prepare(app: tauri::AppHandle) -> Result<Preview, String> {
    let a = app.clone();
    let inventory = tauri::async_runtime::spawn_blocking(move || {
        let mut inv = r::inventory(&commands::open_db(&a)?, core::now())?;
        attach_footprint(&a, &mut inv);
        Ok::<_, String>(inv)
    })
    .await
    .map_err(|e| e.to_string())??;
    let ticket = uuid::Uuid::new_v4().to_string();
    let expires_at = core::now() + 300;
    let state = app.state::<Maintenance>();
    let mut plans = state.plans.lock().map_err(|e| e.to_string())?;
    plans.retain(|_, v| v.expires >= core::now());
    if plans.len() >= 4 {
        return Err("清理预览较多，请先关闭旧预览".into());
    }
    plans.insert(
        ticket.clone(),
        Prepared {
            expires: expires_at,
            policy: inventory.policy.clone(),
            rows: inventory.candidates.clone(),
        },
    );
    Ok(Preview {
        ticket,
        expires_at,
        inventory,
    })
}
#[tauri::command]
pub fn retention_discard(ticket: String, app: tauri::AppHandle) -> Result<(), String> {
    app.state::<Maintenance>()
        .plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&ticket);
    Ok(())
}
#[tauri::command]
pub async fn retention_execute(
    ticket: String,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<r::Outcome, String> {
    if !confirmed {
        return Err("请确认清理范围，文件和恢复凭据不会删除".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("请等待扫描、整理或监控轮次结束后维护".into());
        }
        let _guard = BusyGuard(&s.busy);
        let state = app.state::<Maintenance>();
        let (rows, policy) = {
            let plans = state.plans.lock().map_err(|e| e.to_string())?;
            let p = plans
                .get(&ticket)
                .filter(|p| p.expires >= core::now())
                .ok_or("清理确认已过期，请重新预览")?;
            (p.rows.clone(), p.policy.clone())
        };
        let mut conn = commands::open_db(&app)?;
        let result = r::execute(&mut conn, &ticket, &rows, &policy, true, false, core::now())?;
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        if let Ok(mut plans) = state.plans.lock() {
            plans.remove(&ticket);
        }
        let _ = app.emit("fileflow:records-maintained", ());
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn retention_policy(
    policy: r::Policy,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<r::Policy, String> {
    r::set_policy(&commands::open_db(&app)?, &policy, confirmed)?;
    Ok(policy)
}
#[tauri::command]
pub fn retention_hold(
    owner: String,
    items: Vec<(String, String)>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    r::hold(&commands::open_db(&app)?, &owner, &items, core::now())
}
#[tauri::command]
pub fn retention_pin(
    kind: String,
    id: String,
    value: bool,
    app: tauri::AppHandle,
) -> Result<(), String> {
    r::pin(&commands::open_db(&app)?, &kind, &id, value)
}
#[tauri::command]
pub fn history_archive(
    id: String,
    archived: bool,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<(), String> {
    history_query::archive(&commands::open_db(&app)?, &id, archived, confirmed)
}
#[tauri::command]
pub async fn maintenance_compact(confirmed: bool, app: tauri::AppHandle) -> Result<(), String> {
    if !confirmed {
        return Err("请确认在空闲时收缩应用数据库".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("当前有任务进行中，暂不能收缩数据库".into());
        }
        let _guard = BusyGuard(&s.busy);
        let mut c = s.db.lock().map_err(|e| e.to_string())?;
        r::shrink_legacy_payloads(&mut c)?;
        let (busy, _log, _remaining): (i64, i64, i64) = c
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| e.to_string())?;
        if busy != 0 {
            return Err("仍有数据库读写连接占用，请稍后重试".into());
        }
        c.execute_batch("VACUUM;PRAGMA optimize;")
            .map_err(|e| format!("数据库未能完成收缩，请检查磁盘余量并稍后重试：{e}"))?;
        // In WAL mode, VACUUM writes all rebuilt pages into the WAL file; truncate it immediately.
        let busy: i64 = c
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if busy != 0 {
            return Err("数据库已重建，但日志文件仍被占用，请稍后重试收缩".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn maintenance_clean_backups(
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    if !confirmed {
        return Err("请确认清理历史版本升级前遗留的数据库备份".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("当前有任务进行中，请稍后重试".into());
    }
    let _guard = BusyGuard(&s.busy);
    let dir = super::data_directory(&app)?;
    let mut deleted = 0u64;
    let mut freed_bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("fileflow-before-v") && name.ends_with(".db") {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        let len = meta.len();
                        if std::fs::remove_file(entry.path()).is_ok() {
                            deleted += 1;
                            freed_bytes += len;
                        }
                    }
                }
            }
        }
    }
    Ok(serde_json::json!({ "deleted": deleted, "freedBytes": freed_bytes }))
}
pub fn start(app: &tauri::AppHandle) {
    app.manage(Maintenance::default());
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(60));
        if app
            .state::<super::desktop::Desktop>()
            .quitting
            .load(Ordering::SeqCst)
        {
            break;
        }
        let check = || -> Result<(), String> {
            let mut c = commands::open_db(&app)?;
            let p = r::policy(&c)?;
            if !p.automatic {
                return Ok(());
            }
            let now = core::now();
            let last:u64=c.query_row("SELECT CAST(value AS INTEGER) FROM settings WHERE key='maintenance.last-evaluation'",[],|r|r.get(0)).unwrap_or(0);
            if last.saturating_add(86400) > now {
                return Ok(());
            }
            let s = app.state::<State>();
            if s.busy.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            let _guard = BusyGuard(&s.busy);
            let inventory = r::inventory(&c, now)?;
            if !inventory.limited && !inventory.candidates.is_empty() {
                r::execute(
                    &mut c,
                    &uuid::Uuid::new_v4().to_string(),
                    &inventory.candidates,
                    &p,
                    true,
                    true,
                    now,
                )?;
                let _ = app.emit("fileflow:records-maintained", ());
            }
            c.execute("INSERT INTO settings VALUES('maintenance.last-evaluation',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",rusqlite::params![now.to_string(),now]).map_err(|e|e.to_string())?;
            Ok(())
        };
        if let Err(e) = check() {
            let _ = app.emit("fileflow:input-error", format!("记录维护已跳过：{e}"));
        }
    });
}
