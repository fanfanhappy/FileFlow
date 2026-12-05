use super::{commands, BusyGuard, State};
use fileflow::{core, organizer};
use rusqlite::params;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{Emitter, Manager};
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DropProposal {
    pub id: String,
    pub paths: Vec<String>,
    pub authorization_roots: Vec<String>,
    pub origin: String,
    pub profile_id: Option<String>,
    pub requires_authorization: bool,
}
fn authorization_roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    fileflow::external::authorization_roots(paths)
}
pub fn propose(app: &tauri::AppHandle, paths: Vec<PathBuf>) {
    if let Err(error) = propose_external(app, paths, None, "drop") {
        let _ = app.emit("fileflow:input-error", error);
    }
}
pub fn propose_external(
    app: &tauri::AppHandle,
    paths: Vec<PathBuf>,
    profile: Option<&str>,
    origin: &str,
) -> Result<(), String> {
    propose_with_profile(app, paths, profile, origin).map(|_| ())
}
pub fn propose_with_profile(
    app: &tauri::AppHandle,
    paths: Vec<PathBuf>,
    profile: Option<&str>,
    origin: &str,
) -> Result<DropProposal, String> {
    let roots = authorization_roots(&paths)?;
    let s = app.state::<State>();
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let profile_id = profile
        .map(|p| fileflow::external::resolve_profile(&c, Some(p)))
        .transpose()?;
    let known = organizer::roots(&c)?;
    drop(c);
    let requires_authorization = roots.iter().any(|p| {
        !known
            .iter()
            .any(|r| core::authorized(Path::new(&r.path)).is_ok_and(|root| p.starts_with(root)))
    });
    let id = uuid::Uuid::new_v4().to_string();
    let proposal = DropProposal {
        id: id.clone(),
        paths: paths.iter().map(|p| p.to_string_lossy().into()).collect(),
        authorization_roots: roots.iter().map(|p| p.to_string_lossy().into()).collect(),
        origin: origin.into(),
        profile_id,
        requires_authorization,
    };
    let mut pending = s.pending_drops.lock().map_err(|e| e.to_string())?;
    let mut proposals = s.pending_proposals.lock().map_err(|e| e.to_string())?;
    if pending.len() >= 32 {
        return Err("待确认的外部请求已达32项，请先处理现有请求".into());
    }
    pending.insert(id, paths);
    proposals.push_back(proposal.clone());
    drop(proposals);
    drop(pending);
    let _ = app.emit("fileflow:drop-proposal", &proposal);
    Ok(proposal)
}
#[tauri::command]
pub fn drop_pending(s: tauri::State<State>) -> Result<Option<DropProposal>, String> {
    Ok(s.pending_proposals
        .lock()
        .map_err(|e| e.to_string())?
        .front()
        .cloned())
}
#[tauri::command]
pub async fn drop_preview(
    id: String,
    profile_id: String,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<Vec<organizer::Page>, String> {
    if !confirmed {
        return Err("请确认只读访问本次来源范围".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("已有任务进行中，请稍后重试".into());
    }
    s.cancel.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        let paths = s
            .pending_drops
            .lock()
            .map_err(|e| e.to_string())?
            .get(&id)
            .cloned()
            .ok_or("外部请求已失效，请重新提交")?;
        let mut c = commands::open_db(&app)?;
        let pages = fileflow::external::prepare(&mut c, &paths, &profile_id, &s.cancel)?;
        if let Ok(mut pending) = s.pending_drops.lock() {
            pending.remove(&id);
        }
        if let Ok(mut queue) = s.pending_proposals.lock() {
            queue.retain(|p| p.id != id);
        }
        super::dropzone::preview_ready(&app, &id, &pages);
        Ok(pages)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn drop_dismiss(id: String, s: tauri::State<State>) {
    if let Ok(mut pending) = s.pending_drops.lock() {
        pending.remove(&id);
    }
    if let Ok(mut queue) = s.pending_proposals.lock() {
        queue.retain(|p| p.id != id);
    }
}
#[tauri::command]
pub async fn drop_accept(
    id: String,
    profile_id: String,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<usize, String> {
    if !confirmed {
        return Err("请先确认只读访问拖入的目录".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("已有任务进行中".into());
    }
    s.cancel.store(false, Ordering::SeqCst);
    let paths = match s
        .pending_drops
        .lock()
        .map_err(|e| {
            s.busy.store(false, Ordering::SeqCst);
            e.to_string()
        })?
        .remove(&id)
    {
        Some(paths) => paths,
        None => {
            s.busy.store(false, Ordering::SeqCst);
            return Err("拖入请求已失效，请重新拖入".into());
        }
    };
    if let Ok(mut queue) = s.pending_proposals.lock() {
        queue.retain(|p| p.id != id);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        let mut c = commands::open_db(&app)?;
        let profile = organizer::profiles(&c)?
            .into_iter()
            .find(|p| p.id == profile_id)
            .ok_or("方案不存在")?;
        let authorized = authorization_roots(&paths)?;
        for path in authorized {
            let known = organizer::roots(&c)?;
            if known
                .iter()
                .any(|r| Path::new(&r.path) == path || path.starts_with(Path::new(&r.path)))
            {
                continue;
            }
            let new_id = uuid::Uuid::new_v4().to_string();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            c.execute(
                "INSERT OR IGNORE INTO roots VALUES(?1,?2,?3)",
                params![new_id, path.to_string_lossy(), name],
            )
            .map_err(|e| e.to_string())?;
        }
        let roots = organizer::roots(&c)?;
        let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for path in paths {
            let p = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
            let root = roots
                .iter()
                .filter(|r| p.starts_with(&r.path))
                .max_by_key(|r| r.path.len())
                .ok_or("拖入路径未授权")?;
            groups.entry(root.id.clone()).or_default().push(path);
        }
        let count = groups.len();
        for (root_id, paths) in groups {
            let root = roots
                .iter()
                .find(|r| r.id == root_id)
                .ok_or("根目录不存在")?;
            let scan =
                core::scan_selected(Path::new(&root.path), root_id.clone(), &paths, &s.cancel)?;
            store_scan(&mut c, &scan, "selected")?;
            enqueue(&c, &root_id, &profile.id, &scan.id)?;
        }
        Ok(count)
    })
    .await
    .map_err(|e| e.to_string())?
}
fn store_scan(
    c: &mut rusqlite::Connection,
    scan: &core::Scan,
    purpose: &str,
) -> Result<(), String> {
    c.execute(
        "INSERT INTO scans VALUES(?1,?2,?3,?4)",
        params![
            scan.id,
            scan.root_id,
            serde_json::to_string(scan).map_err(|e| e.to_string())?,
            scan.timestamp
        ],
    )
    .map_err(|e| e.to_string())?;
    fileflow::retention::tag_scan(
        c,
        &scan.id,
        purpose,
        if purpose == "selected" {
            &scan.id
        } else {
            "full"
        },
    )?;
    Ok(())
}
fn enqueue(c: &rusqlite::Connection, root: &str, profile: &str, scan: &str) -> Result<(), String> {
    let existing:Option<String>=c.query_row("SELECT id FROM queue WHERE root_id=?1 AND profile_id=?2 AND state='pending' ORDER BY created DESC LIMIT 1",params![root,profile],|r|r.get(0)).ok();
    if let Some(id) = existing {
        c.execute(
            "UPDATE queue SET scan_id=?1,created=?2 WHERE id=?3",
            params![scan, core::now(), id],
        )
        .map_err(|e| e.to_string())?;
    } else {
        c.execute(
            "INSERT INTO queue VALUES(?1,?2,?3,?4,?5,'pending')",
            params![
                uuid::Uuid::new_v4().to_string(),
                root,
                profile,
                scan,
                core::now()
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub root_id: String,
    pub root_name: String,
    pub profile_id: String,
    pub profile_name: String,
    pub created_at: u64,
    pub state: String,
}
#[tauri::command]
pub fn queue_list(
    query: Option<fileflow::history_query::Query>,
    s: tauri::State<State>,
) -> Result<serde_json::Value, String> {
    let legacy = query.is_none();
    let query = query.unwrap_or_default();
    if query.offset > 10_000_000 {
        return Err("页码超出范围".into());
    }
    let limit = query.limit.unwrap_or(100).clamp(10, 200);
    let offset = query.offset;
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let profiles = organizer::profiles(&c)?;
    let mut q=c.prepare(&format!("SELECT q.id,q.root_id,r.name,q.profile_id,q.created,q.state FROM queue q JOIN roots r ON r.id=q.root_id WHERE q.state='pending' ORDER BY q.created DESC,q.id DESC LIMIT {limit} OFFSET {offset}")).map_err(|e|e.to_string())?;
    let rows = q
        .query_map([], |r| {
            Ok(QueueItem {
                id: r.get(0)?,
                root_id: r.get(1)?,
                root_name: r.get(2)?,
                profile_id: r.get(3)?,
                profile_name: String::new(),
                created_at: r.get(4)?,
                state: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let items: Vec<QueueItem> = rows
        .map(|r| {
            let mut item = r.map_err(|e| e.to_string())?;
            item.profile_name = profiles
                .iter()
                .find(|p| p.id == item.profile_id)
                .map(|p| p.name.clone())
                .unwrap_or("已删除的方案".into());
            Ok(item)
        })
        .collect::<Result<_, String>>()?;
    let total: u64 = c
        .query_row(
            "SELECT COUNT(*) FROM queue WHERE state='pending'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if legacy {
        serde_json::to_value(items).map_err(|e| e.to_string())
    } else {
        Ok(serde_json::json!({"items":items,"total":total,"offset":offset,"limit":limit}))
    }
}
#[tauri::command]
pub fn queue_dismiss(id: String, s: tauri::State<State>) -> Result<(), String> {
    s.db.lock()
        .map_err(|e| e.to_string())?
        .execute("UPDATE queue SET state='dismissed' WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
pub async fn queue_preview(id: String, app: tauri::AppHandle) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后生成预览".into());
        }
        let _guard = BusyGuard(&s.busy);
        let mut c = commands::open_db(&app)?;
        let (scan_id, profile_id): (String, String) = c
            .query_row(
                "SELECT scan_id,profile_id FROM queue WHERE id=?1 AND state='pending'",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "待确认任务不存在")?;
        let payload: String = c
            .query_row("SELECT payload FROM scans WHERE id=?1", [scan_id], |r| {
                r.get(0)
            })
            .map_err(|_| "扫描记录已失效，请重新扫描")?;
        let old = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        let (scan, full) = fileflow::freshness::refresh(&c, &old, &AtomicBool::new(false))?;
        fileflow::freshness::complete(&scan)?;
        fileflow::freshness::store(&c, &scan, full)?;
        let page = organizer::create_preview(&mut c, &scan, &profile_id)?;
        c.execute("UPDATE queue SET state='reviewed' WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(page)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorState {
    pub root_id: String,
    pub profile_id: String,
    pub checked_at: u64,
    pub error: Option<String>,
}
#[tauri::command]
pub fn monitor_status(s: tauri::State<State>) -> Result<Vec<MonitorState>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let mut q=c.prepare("SELECT root_id,profile_id,checked,error FROM monitor_state ORDER BY checked DESC LIMIT 100").map_err(|e|e.to_string())?;
    let rows = q
        .query_map([], |r| {
            Ok(MonitorState {
                root_id: r.get(0)?,
                profile_id: r.get(1)?,
                checked_at: r.get(2)?,
                error: r.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
}
pub fn start_monitor(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut last = HashMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if super::desktop::blocked(&app) {
                continue;
            }
            let Ok(mut c) = commands::open_db(&app) else {
                continue;
            };
            let Ok(profiles) = organizer::profiles(&c) else {
                continue;
            };
            let Ok(roots) = organizer::roots(&c) else {
                continue;
            };
            for profile in profiles.iter().filter(|p| p.monitor_enabled && p.enabled) {
                for root_id in &profile.root_ids {
                    let key = format!("{}:{root_id}", profile.id);
                    if core::now()
                        < last.get(&key).copied().unwrap_or(0)
                            + profile.interval_seconds.clamp(30, 86400)
                    {
                        continue;
                    }
                    let s = app.state::<State>();
                    if s.busy.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    let _guard = BusyGuard(&s.busy);
                    if super::desktop::blocked(&app) {
                        continue;
                    }
                    s.cancel.store(false, Ordering::SeqCst);
                    last.insert(key, core::now());
                    let result = (|| {
                        let root = roots
                            .iter()
                            .find(|r| &r.id == root_id)
                            .ok_or("监听目录已撤销授权")?;
                        let scan = core::scan(Path::new(&root.path), root.id.clone(), &s.cancel)?;
                        if scan.cancelled {
                            return Err("监听扫描已取消".into());
                        }
                        let signature = monitor_signature(&scan)?;
                        let previous:Option<String>=c.query_row("SELECT signature FROM monitor_state WHERE root_id=?1 AND profile_id=?2",params![root_id,profile.id],|r|r.get(0)).ok();
                        if previous.as_ref() != Some(&signature) {
                            store_scan(&mut c, &scan, "legacy-monitor")?;
                            enqueue(&c, root_id, &profile.id, &scan.id)?;
                            let _ = app.emit("fileflow:queue-updated", ());
                        }
                        c.execute("INSERT INTO monitor_state VALUES(?1,?2,?3,?4,NULL) ON CONFLICT(root_id,profile_id) DO UPDATE SET checked=excluded.checked,signature=excluded.signature,error=NULL",params![root_id,profile.id,core::now(),signature]).map_err(|e|e.to_string())?;
                        Ok::<(), String>(())
                    })();
                    if let Err(error) = result {
                        let _=c.execute("INSERT INTO monitor_state VALUES(?1,?2,?3,'',?4) ON CONFLICT(root_id,profile_id) DO UPDATE SET checked=excluded.checked,error=excluded.error",params![root_id,profile.id,core::now(),error]);
                    }
                }
            }
        }
    });
}
fn monitor_signature(scan: &core::Scan) -> Result<String, String> {
    let mut entries = scan
        .entries
        .iter()
        .filter(|e| !e.directory)
        .map(|e| {
            (
                &e.path,
                e.size,
                e.modified,
                e.modified_ns,
                e.readonly,
                e.created,
                e.hidden,
                e.system,
            )
        })
        .collect::<Vec<_>>();
    entries.sort();
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&entries).map_err(|e| e.to_string())?)
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_detects_readonly_and_subsecond_changes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.pdf"), b"content").unwrap();
        let scan = core::scan(
            dir.path(),
            "r".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let original = monitor_signature(&scan).unwrap();
        let mut changed = scan.clone();
        changed.entries[1].readonly = !changed.entries[1].readonly;
        assert_ne!(original, monitor_signature(&changed).unwrap());
        changed = scan;
        changed.entries[1].modified_ns = changed.entries[1].modified_ns.map(|n| n + 100);
        assert_ne!(original, monitor_signature(&changed).unwrap());
    }
}
