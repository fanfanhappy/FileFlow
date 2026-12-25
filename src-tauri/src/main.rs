#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use core::{Rule, Scan};
use fileflow::{core, organizer};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::Manager;
mod authorization_commands;
mod commands;
mod desktop;
mod duplicate_commands;
mod entrypoints;
mod input;
mod lifecycle_commands;
mod maintenance_commands;
mod manual_commands;
mod modern_menu;
mod monitor_commands;
mod sandbox;
mod sendto;
mod settings_commands;
mod shell_menu;
mod target_commands;
mod task_control;
use task_control::Kind;
mod update;
struct State {
    db: Mutex<Connection>,
    target_picks: Mutex<fileflow::target_location::Picks>,
    relocate_picks: Mutex<std::collections::HashMap<String, (PathBuf, u64)>>,
    cancel: AtomicBool,
    compacting: AtomicBool,
    tasks: task_control::TaskSlot,
    busy: Arc<AtomicBool>,
    monitor_active: AtomicBool,
    progress: Mutex<Option<core::ScanProgress>>,
    operation_progress: Mutex<Option<organizer::Progress>>,
    duplicate_progress: Mutex<Option<fileflow::duplicates::Progress>>,
    pending_drops: Mutex<std::collections::HashMap<String, Vec<PathBuf>>>,
    pending_proposals: Mutex<std::collections::VecDeque<input::DropProposal>>,
    authorization_cache: Mutex<fileflow::authorization::InventoryCache>,
    rule_tests: Mutex<fileflow::rule_testing::Sessions>,
    maintenance_imports:
        Mutex<std::collections::HashMap<String, maintenance_commands::PreparedRestore>>,
}
struct BusyGuard<'a>(&'a AtomicBool);
pub(crate) struct OwnedBusyGuard(Arc<AtomicBool>);
impl Drop for OwnedBusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
#[cfg(windows)]
pub(crate) fn open_system_url(url: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法定位系统浏览器启动器")?)
        .join("explorer.exe");
    if !explorer.is_absolute() {
        return Err("无法定位系统浏览器启动器".into());
    }
    std::process::Command::new(explorer)
        .arg(url)
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| format!("无法打开浏览器：{e}"))?;
    Ok(())
}
fn data_directory(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("FILEFLOW_DEV_DATA_DIR") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("开发数据目录必须是绝对路径".into());
        }
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        return core::authorized(&path);
    }
    app.path().app_data_dir().map_err(|e| e.to_string())
}
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    id: String,
    path: String,
    name: String,
}
fn db_init(c: &Connection) -> Result<(), String> {
    c.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA journal_size_limit=16777216; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-16000; PRAGMA temp_store=MEMORY; PRAGMA busy_timeout=5000;",
    )
    .map_err(|e| e.to_string())?;
    if organizer::is_fast_init_ready(c) {
        organizer::recover_interrupted_on_startup(c)?;
        return fileflow::folder_monitor::reset_unhandled_observations_on_startup(c);
    }
    c.execute_batch("CREATE TABLE IF NOT EXISTS roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL); CREATE TABLE IF NOT EXISTS scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,payload TEXT NOT NULL,timestamp INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);").map_err(|e|e.to_string())?;
    organizer::init(c)?;
    fileflow::scan_index::init(c)?;
    organizer::mark_fast_init_ready(c)
}
#[tauri::command]
fn root_list(s: tauri::State<State>) -> Result<Vec<organizer::Root>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    organizer::roots(&c)
}
#[tauri::command]
async fn select_directory(app: tauri::AppHandle) -> Result<Option<Root>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("授权只读扫描目录")
            .pick_folder()
        else {
            return Ok(None);
        };
        let p = core::authorized(&path)?;
        let root = Root {
            id: uuid::Uuid::new_v4().to_string(),
            path: p.to_string_lossy().into(),
            name: p.file_name().unwrap_or_default().to_string_lossy().into(),
        };
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        c.execute(
            "INSERT OR IGNORE INTO roots(id,path,name) VALUES(?1,?2,?3)",
            params![root.id, root.path, root.name],
        )
        .map_err(|e| e.to_string())?;
        let id = c
            .query_row("SELECT id FROM roots WHERE path=?1", [&root.path], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        Ok(Some(Root { id, ..root }))
    })
    .await
    .map_err(|e| e.to_string())?
}
fn root_path(s: &State, id: &str) -> Result<PathBuf, String> {
    s.db.lock()
        .map_err(|e| e.to_string())?
        .query_row("SELECT path FROM roots WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .map(PathBuf::from)
        .map_err(|_| "目录未授权".into())
}
#[tauri::command]
fn root_remove(
    id: String,
    confirmed: Option<bool>,
    token: Option<String>,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    authorization_commands::authorization_change(
        vec![fileflow::authorization::Selection {
            id,
            token: token.ok_or("请先检查目录影响并确认移除")?,
        }],
        "remove".into(),
        confirmed.unwrap_or(false),
        s,
        app,
    )
    .map(|_| ())
}

#[tauri::command]
async fn scan_start(
    root_id: String,
    include_special: Option<bool>,
    job_id: String,
    app: tauri::AppHandle,
) -> Result<Scan, String> {
    let s = app.state::<State>();
    let task = s.tasks.start(&s.busy, Kind::Scan, job_id)?;
    if let Ok(mut current) = s.progress.lock() {
        *current = None;
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let task = task;
        let result = (|| {
            let path = root_path(&s, &root_id)?;
            let include_special = match include_special {
                Some(value) => value,
                None => {
                    let c = s.db.lock().map_err(|e| e.to_string())?;
                    fileflow::settings::get(&c)?.values.include_special
                }
            };
            let mut scan = core::scan_with_options(
                &path,
                root_id,
                &task.signals.cancel,
                include_special,
                |progress| {
                    if let Ok(mut current) = s.progress.lock() {
                        *current = Some(progress);
                    }
                },
            )?;
            let storage_started = std::time::Instant::now();
            let payload = fileflow::compact_json::encode_scan(&scan)?;
            {
                let mut c = s.db.lock().map_err(|e| e.to_string())?;
                let tx = c.transaction().map_err(|e| e.to_string())?;
                tx.execute(
                    "INSERT INTO scans VALUES(?1,?2,?3,?4)",
                    params![scan.id, scan.root_id, payload, scan.timestamp],
                )
                .map_err(|e| e.to_string())?;
                fileflow::retention::tag_scan(
                    &tx,
                    &scan.id,
                    if scan.cancelled { "partial" } else { "full" },
                    if include_special {
                        "include-special"
                    } else {
                        "regular"
                    },
                )?;
                fileflow::scan_index::sync(&tx, &scan)?;
                tx.commit().map_err(|e| e.to_string())?;
            }
            scan.storage_ms = storage_started.elapsed().as_millis() as u64;
            Ok(scan)
        })();
        result
    })
    .await;
    result.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn scan_index_page(
    query: fileflow::scan_index::Query,
    app: tauri::AppHandle,
) -> Result<Option<fileflow::scan_index::Page>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        fileflow::scan_index::page(&commands::open_db(&app)?, &query)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn scan_progress(
    root_id: String,
    job_id: String,
    s: tauri::State<State>,
) -> Option<core::ScanProgress> {
    s.tasks.read_if_active(Kind::Scan, &job_id, || {
        s.progress
            .lock()
            .ok()?
            .as_ref()
            .filter(|p| p.root_id == root_id)
            .cloned()
    })
}
#[tauri::command]
fn scan_cancel(job_id: String, s: tauri::State<State>) {
    s.tasks.signal(Kind::Scan, &job_id, false);
}
fn load_latest_scan(c: &Connection, root_id: &str) -> Result<Option<Scan>, String> {
    let mut q = c
        .prepare(
            "SELECT s.payload FROM scans s JOIN record_meta m ON m.kind='scans' AND m.id=s.id WHERE s.root_id=?1 AND m.purpose IN ('full','unknown','partial') ORDER BY CASE WHEN m.purpose='partial' THEN 1 ELSE 0 END, s.timestamp DESC,s.rowid DESC LIMIT 1",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = q.query([root_id]).map_err(|e| e.to_string())?;
    match rows.next().map_err(|e| e.to_string())? {
        Some(r) => fileflow::compact_json::decode_col(r, 0).map(Some),
        None => Ok(None),
    }
}
#[tauri::command]
async fn scan_latest(
    root_id: String,
    app: tauri::AppHandle,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = commands::open_db(&app)?;
        let mut q = c
            .prepare(
                "SELECT s.payload FROM scans s JOIN record_meta m ON m.kind='scans' AND m.id=s.id WHERE s.root_id=?1 AND m.purpose IN ('full','unknown','partial') ORDER BY CASE WHEN m.purpose='partial' THEN 1 ELSE 0 END, s.timestamp DESC,s.rowid DESC LIMIT 1",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = q.query([root_id]).map_err(|e| e.to_string())?;
        let raw_json = match rows.next().map_err(|e| e.to_string())? {
            Some(r) => fileflow::compact_json::decode_raw_json_col(r, 0)?,
            None => "null".into(),
        };
        Ok(tauri::ipc::Response::new(
            tauri::ipc::InvokeResponseBody::Json(raw_json),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn rules_list(s: tauri::State<State>) -> Result<Vec<Rule>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let mut q = c
        .prepare("SELECT payload FROM rules ORDER BY rowid")
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    rows.map(|r| serde_json::from_str(&r.map_err(|e| e.to_string())?).map_err(|e| e.to_string()))
        .collect()
}
#[tauri::command]
fn rule_save(rule: Rule, s: tauri::State<State>, app: tauri::AppHandle) -> Result<(), String> {
    {
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::validate_rule_scope(&c, &rule)?;
    }
    s.db.lock()
        .map_err(|e| e.to_string())?
        .execute(
            "INSERT INTO rules VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",
            params![
                rule.id,
                serde_json::to_string(&rule).map_err(|e| e.to_string())?
            ],
        )
        .map_err(|e| e.to_string())?;
    commands::configuration_changed(&app);
    Ok(())
}
#[tauri::command]
fn rule_set_enabled(
    id: String,
    enabled: bool,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<Rule, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let rule = set_rule_enabled(&c, &id, enabled)?;
    commands::configuration_changed(&app);
    Ok(rule)
}
fn set_rule_enabled(c: &Connection, id: &str, enabled: bool) -> Result<Rule, String> {
    let payload: String = c
        .query_row("SELECT payload FROM rules WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .map_err(|_| "规则不存在，请刷新后重试".to_string())?;
    let mut rule: Rule = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    rule.enabled = enabled;
    c.execute(
        "UPDATE rules SET payload=?1 WHERE id=?2",
        params![serde_json::to_string(&rule).map_err(|e| e.to_string())?, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(rule)
}
#[tauri::command]
async fn profile_simulate(
    root_id: String,
    profile_id: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<fileflow::rules::ProfileSimulation, String> {
    if window.label() != "main" {
        return Err("仅主窗口可试跑规则方案".into());
    }
    let s = app.state::<State>();
    let guard = s
        .tasks
        .start(&s.busy, Kind::RuleTest, uuid::Uuid::new_v4().to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let c = commands::open_db(&app)?;
        let root = organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?;
        let rules: Vec<core::Rule> = organizer::load_rules(&c)?
            .into_iter()
            .filter(|r| r.settings.profile_id == profile_id)
            .collect();
        let include_special = fileflow::settings::get(&c)?.values.include_special;
        fileflow::rules::simulate_profile(
            std::path::Path::new(&root.path),
            &root.id,
            &root.name,
            &rules,
            include_special,
            &_guard.signals.cancel,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn rule_delete(id: String, s: tauri::State<State>, app: tauri::AppHandle) -> Result<(), String> {
    s.db.lock()
        .map_err(|e| e.to_string())?
        .execute("DELETE FROM rules WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    commands::configuration_changed(&app);
    Ok(())
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EmptyFolderScanResult {
    ticket: String,
    expires_at: u64,
    skipped_unreadable: usize,
    folders: Vec<fileflow::smart_meta::EmptyFolderItem>,
}

struct EmptyFolderTicket {
    ticket: String,
    root_id: String,
    root_fingerprint: String,
    fingerprints: std::collections::HashMap<String, String>,
    expires_at: u64,
}

fn empty_folder_ticket() -> &'static Mutex<Option<EmptyFolderTicket>> {
    static TICKET: std::sync::OnceLock<Mutex<Option<EmptyFolderTicket>>> =
        std::sync::OnceLock::new();
    TICKET.get_or_init(|| Mutex::new(None))
}

fn empty_folder_job() -> &'static Mutex<Option<String>> {
    static JOB: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    JOB.get_or_init(|| Mutex::new(None))
}
struct EmptyFolderJobGuard;
impl Drop for EmptyFolderJobGuard {
    fn drop(&mut self) {
        if let Ok(mut job) = empty_folder_job().lock() {
            *job = None;
        }
    }
}
#[tauri::command]
fn empty_folders_cancel(
    job_id: String,
    s: tauri::State<State>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可取消检测".into());
    }
    let job = empty_folder_job().lock().map_err(|e| e.to_string())?;
    if job.as_deref() == Some(job_id.as_str()) {
        s.cancel.store(true, Ordering::SeqCst);
    }
    Ok(())
}
#[tauri::command]
async fn empty_folders_scan(
    root_id: String,
    job_id: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<EmptyFolderScanResult, String> {
    if window.label() != "main" {
        return Err("仅主窗口可扫描空文件夹".into());
    }
    let s = app.state::<State>();
    {
        let mut job = empty_folder_job().lock().map_err(|e| e.to_string())?;
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有文件任务进行中，请稍后检查空文件夹".into());
        }
        s.cancel.store(false, Ordering::SeqCst);
        *job = Some(job_id);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _busy = BusyGuard(&s.busy);
        let _job = EmptyFolderJobGuard;
        if let Ok(mut slot) = empty_folder_ticket().lock() {
            *slot = None;
        }
        let c = commands::open_db(&app)?;
        let root = organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?;
        let guard = fileflow::secure::pin_root(std::path::Path::new(&root.path))?;
        let (mut folders, skipped_unreadable) =
            fileflow::smart_meta::scan_empty_folders_report(&guard.path, &s.cancel)?;
        let roots = organizer::roots(&c)?;
        folders.retain(|item| !protected_authorized_subdir(&root, &roots, &item.path));
        if s.cancel.load(Ordering::SeqCst) {
            return Err("已取消空目录检测".into());
        }
        let ticket = uuid::Uuid::new_v4().to_string();
        let expires_at = core::now() + 15 * 60;
        let fingerprints = folders
            .iter()
            .map(|item| (item.path.clone(), item.fingerprint.clone()))
            .collect();
        if let Ok(mut slot) = empty_folder_ticket().lock() {
            *slot = Some(EmptyFolderTicket {
                ticket: ticket.clone(),
                root_id: root.id,
                root_fingerprint: guard.fingerprint.id,
                fingerprints,
                expires_at,
            });
        }
        Ok(EmptyFolderScanResult {
            ticket,
            expires_at,
            skipped_unreadable,
            folders,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Independently authorized nested folders and their ancestors must not be
/// removed by a cleanup of the containing authorization.
fn protected_authorized_subdir(
    root: &organizer::Root,
    roots: &[organizer::Root],
    relative: &str,
) -> bool {
    fn key(path: &str) -> String {
        let path = path.replace('\\', "/");
        let path = path.trim_end_matches('/');
        if cfg!(windows) {
            path.to_lowercase()
        } else {
            path.to_string()
        }
    }
    let base = key(&root.path);
    let candidate = format!("{}/{}", base, key(relative));
    let within =
        |child: &str, parent: &str| child == parent || child.starts_with(&format!("{parent}/"));
    roots.iter().filter(|r| r.id != root.id).any(|r| {
        let other = key(&r.path);
        other != base
            && within(&other, &base)
            && (within(&candidate, &other) || within(&other, &candidate))
    })
}

#[tauri::command]
async fn empty_folders_clean(
    ticket: String,
    root_id: String,
    folders: Vec<String>,
    confirmed: bool,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<fileflow::smart_meta::CleanEmptyResult, String> {
    if window.label() != "main" {
        return Err("仅主窗口可执行空文件夹清理".into());
    }
    if !confirmed {
        return Err("请确认后再清理空文件夹".into());
    }
    if folders.is_empty() {
        return Err("请至少选择一个空文件夹".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        let active_ticket = {
            let mut slot = empty_folder_ticket().lock().map_err(|e| e.to_string())?;
            let Some(t) = slot.take() else {
                return Err("清理确认凭据已失效或已使用，请重新扫描空文件夹".into());
            };
            t
        };
        if active_ticket.ticket != ticket || active_ticket.root_id != root_id {
            return Err("清理确认凭据与当前目录不匹配，请重新扫描空文件夹".into());
        }
        if core::now() > active_ticket.expires_at {
            return Err("空文件夹扫描结果已过期，请重新扫描后再确认清理".into());
        }
        if folders
            .iter()
            .any(|f| !active_ticket.fingerprints.contains_key(f))
        {
            return Err("包含未在本次扫描确认清单中的目录，已拒绝执行".into());
        }
        let c = commands::open_db(&app)?;
        let root = organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?;
        if root.access != "readWrite" {
            return Err("当前目录为只读授权，请先授予写入权限后再清理空文件夹".into());
        }
        let guard = fileflow::secure::pin_root(std::path::Path::new(&root.path))?;
        if guard.path.parent().is_none() {
            return Err("不支持直接清理整个磁盘根目录，请授权并检查具体子文件夹".into());
        }
        if guard.fingerprint.id != active_ticket.root_fingerprint {
            return Err("授权目录身份已变化，请重新扫描空文件夹后再清理".into());
        }
        let roots = organizer::roots(&c)?;
        let (protected, folders): (Vec<_>, Vec<_>) = folders
            .into_iter()
            .partition(|f| protected_authorized_subdir(&root, &roots, f));
        let mut res = fileflow::smart_meta::clean_empty_folders(
            &guard.path,
            &folders,
            Some(&active_ticket.fingerprints),
        )?;
        res.skipped.extend(
            protected
                .into_iter()
                .map(|p| format!("{p}（独立授权目录及其结构受保护）")),
        );
        if !res.removed.is_empty() {
            use tauri::Emitter;
            let _ = app.emit(
                "fileflow:files-changed",
                serde_json::json!({"rootIds": [root.id]}),
            );
        }
        Ok(res)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn file_preview_data(
    root_id: String,
    relative_path: String,
    app: tauri::AppHandle,
) -> Result<fileflow::preview_media::MediaPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = commands::open_db(&app)?;
        let root = organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?;
        fileflow::preview_media::read_preview(std::path::Path::new(&root.path), &relative_path)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn preview_plan(root_id: String, s: tauri::State<State>) -> Result<Vec<core::PlanItem>, String> {
    let path = core::authorized(&root_path(&s, &root_id)?)?;
    let scan = {
        let c = s.db.lock().map_err(|e| e.to_string())?;
        load_latest_scan(&c, &root_id)?
    }
    .ok_or("请先扫描目录")?;
    if scan.cancelled {
        return Err("请先完成一次完整扫描".into());
    }
    core::plan(&scan, &rules_list(s)?, &path)
}
fn initialize_database(dir: &std::path::Path) -> Result<Connection, Box<dyn std::error::Error>> {
    let c = Connection::open(dir.join("fileflow.db"))?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    let schema: u32 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let tables: u32 = c.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='rules'",
        [],
        |r| r.get(0),
    )?;
    if schema < 10 && tables > 0 {
        let backup = dir.join(format!(
            "fileflow-before-v{}-{}.db",
            env!("CARGO_PKG_VERSION"),
            uuid::Uuid::new_v4()
        ));
        c.execute("VACUUM INTO ?1", [backup.to_string_lossy().as_ref()])?;
        rotate_migration_backups(dir, 1);
    }
    db_init(&c).map_err(std::io::Error::other)?;
    Ok(c)
}
fn rotate_migration_backups(dir: &std::path::Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("fileflow-before-v") && name.ends_with(".db") {
                let meta = entry.metadata().ok()?;
                if meta.is_file() {
                    let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                    return Some((modified, entry.path()));
                }
            }
            None
        })
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
}
fn sanitize_crash_text(raw: &str) -> String {
    let re_win = regex::Regex::new(r"(?i)([a-z]:\\[^\s'\x22,;]+|\\\\[^\s'\x22,;]+)").ok();
    let cleaned = match re_win {
        Some(re) => re.replace_all(raw, "<path>").into_owned(),
        None => raw.to_string(),
    };
    cleaned
        .replace(['\r', '\n'], " ")
        .chars()
        .take(360)
        .collect()
}
fn install_panic_hook(dir: &std::path::Path) {
    let log_dir = dir.join("logs");
    let log_path = log_dir.join("crash.log");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(&log_dir);
        if let Ok(meta) = std::fs::metadata(&log_path) {
            if meta.len() > 256 * 1024 {
                let _ = std::fs::write(&log_path, b"");
            }
        }
        let loc = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".into());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic");
        let line = format!(
            "[{}] v{} | {} | {}\n",
            core::now(),
            env!("CARGO_PKG_VERSION"),
            sanitize_crash_text(&loc),
            sanitize_crash_text(payload)
        );
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            use std::io::Write;
            let _ = f.write_all(line.as_bytes());
        }
        prev(info);
    }));
}
#[tauri::command]
fn support_summary(
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    if window.label() != "main" {
        return Err("仅主窗口可生成环境摘要".into());
    }
    let (roots_count, rules_count, profiles_count) = {
        let c = s.db.lock().map_err(|e| e.to_string())?;
        let roots: u32 = c
            .query_row("SELECT COUNT(*) FROM roots", [], |r| r.get(0))
            .unwrap_or(0);
        let rules: u32 = c
            .query_row("SELECT COUNT(*) FROM rules", [], |r| r.get(0))
            .unwrap_or(0);
        let profiles: u32 = c
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .unwrap_or(0);
        (roots, rules, profiles)
    };
    let crash_path = app
        .path()
        .app_data_dir()
        .map(|d| d.join("logs").join("crash.log"))
        .ok();
    let crash_lines: Vec<String> = crash_path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default();
    let recent_crash = crash_lines
        .last()
        .cloned()
        .unwrap_or_else(|| "无崩溃记录".into());
    Ok(format!(
        "### FileFlow 脱敏环境摘要\n- 版本：v{}（构建 {}）\n- 系统：{} / {}\n- 配置概览：{} 个授权目录 · {} 个方案 · {} 条规则\n- 本地崩溃记录：共 {} 条（最近：{}）",
        env!("CARGO_PKG_VERSION"),
        option_env!("FILEFLOW_BUILD_TIMESTAMP").unwrap_or("0"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        roots_count,
        profiles_count,
        rules_count,
        crash_lines.len(),
        recent_crash
    ))
}
#[tauri::command]
fn support_open_feedback(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可打开反馈页面".into());
    }
    const FEEDBACK_URL: &str = "https://github.com/fanfanhappy/FileFlow/issues/new/choose";
    #[cfg(windows)]
    {
        open_system_url(FEEDBACK_URL)
    }
    #[cfg(not(windows))]
    Err("请手动访问 https://github.com/fanfanhappy/FileFlow/issues".into())
}
fn main() {
    let launch = match entrypoints::launch() {
        Ok(Some(launch)) => launch,
        Ok(None) => return,
        Err((code, error)) => {
            eprintln!("FileFlow：{error}");
            std::process::exit(code);
        }
    };
    install_panic_hook(&launch.directory);
    tauri::Builder::default()
        .setup(move |app| {
            if launch.background {
                let _ = desktop::hide_to_tray(app.handle());
            }
            app.manage(launch.lock);
            let c = initialize_database(&launch.directory)
                .map_err(|e| std::io::Error::other(e.to_string()))?;

            app.manage(State {
                maintenance_imports: Mutex::new(std::collections::HashMap::new()),
                db: Mutex::new(c),
                target_picks: Mutex::new(fileflow::target_location::Picks::default()),
                relocate_picks: Mutex::new(std::collections::HashMap::new()),
                cancel: AtomicBool::new(false),
                compacting: AtomicBool::new(false),
                tasks: task_control::TaskSlot::default(),
                busy: Arc::new(AtomicBool::new(false)),
                monitor_active: AtomicBool::new(false),
                progress: Mutex::new(None),
                operation_progress: Mutex::new(None),
                duplicate_progress: Mutex::new(None),
                pending_drops: Mutex::new(std::collections::HashMap::new()),
                pending_proposals: Mutex::new(std::collections::VecDeque::new()),
                authorization_cache: Mutex::new(fileflow::authorization::InventoryCache::default()),
                rule_tests: Mutex::new(fileflow::rule_testing::Sessions::default()),
            });
            lifecycle_commands::start(app.handle());
            desktop::start(app.handle());
            input::start_requests(app.handle().clone()).map_err(std::io::Error::other)?;
            entrypoints::start(app.handle().clone(), launch.request);
            input::start_monitor(app.handle().clone());
            monitor_commands::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            root_list,
            modern_menu::modern_menu_status,
            modern_menu::modern_menu_change,
            sendto::sendto_status,
            sendto::sendto_change,
            sendto::sendto_open,
            desktop::desktop_status,
            desktop::desktop_action,
            desktop::desktop_close,
            desktop::autostart_status,
            desktop::autostart_set,
            settings_commands::settings_get,
            settings_commands::onboarding_status,
            settings_commands::onboarding_dismiss,
            settings_commands::onboarding_configure,
            settings_commands::settings_set,
            settings_commands::settings_reset,
            lifecycle_commands::pending_summary,
            lifecycle_commands::retention_inventory,
            lifecycle_commands::retention_prepare,
            lifecycle_commands::retention_discard,
            lifecycle_commands::retention_execute,
            lifecycle_commands::retention_policy,
            lifecycle_commands::retention_hold,
            lifecycle_commands::retention_pin,
            lifecycle_commands::history_archive,
            lifecycle_commands::maintenance_compact,
            lifecycle_commands::maintenance_clean_backups,
            sandbox::sandbox_create,
            sandbox::sandbox_cleanup,
            maintenance_commands::maintenance_overview,
            maintenance_commands::maintenance_backups,
            maintenance_commands::maintenance_areas,
            maintenance_commands::maintenance_trash_area,
            maintenance_commands::maintenance_backup,
            maintenance_commands::maintenance_export,
            maintenance_commands::maintenance_prepare_restore,
            maintenance_commands::maintenance_restore,
            maintenance_commands::maintenance_discard_restore,
            maintenance_commands::maintenance_open,
            authorization_commands::authorization_relocate_pick,
            authorization_commands::authorization_relocate,
            authorization_commands::authorization_overview,
            authorization_commands::authorization_audit,
            authorization_commands::authorization_change,
            authorization_commands::authorization_probe,
            authorization_commands::authorization_open,
            authorization_commands::reveal_in_explorer,
            target_commands::target_pick,
            target_commands::target_discard,
            target_commands::target_authorize,
            target_commands::target_grant,
            commands::preview_rebuild,
            select_directory,
            root_remove,
            scan_start,
            scan_cancel,
            scan_progress,
            scan_index_page,
            scan_latest,
            rules_list,
            rule_save,
            commands::rules_reorder,
            rule_set_enabled,
            rule_delete,
            profile_simulate,
            preview_plan,
            commands::root_permissions,
            monitor_commands::folder_monitor_list,
            monitor_commands::folder_monitor_attention,
            monitor_commands::folder_monitor_run_now,
            monitor_commands::folder_monitor_cancel_active,
            monitor_commands::folder_monitor_save,
            monitor_commands::folder_monitor_control,
            monitor_commands::folder_monitor_bulk_stop,
            monitor_commands::folder_monitor_delete,
            monitor_commands::folder_monitor_runs,
            monitor_commands::folder_monitor_latest_runs,
            monitor_commands::folder_monitor_archives,
            commands::profiles_list,
            commands::profile_save,
            commands::profile_delete,
            commands::profile_duplicate,
            commands::profile_backup,
            commands::profile_backups,
            commands::profile_backups_page,
            commands::profile_restore,
            commands::profile_templates,
            commands::profile_from_template,
            commands::profile_import_template_rules,
            commands::profile_make_dedicated,
            commands::profile_copy_folder_rules,
            commands::preview_create,
            commands::preview_page,
            commands::preview_expand_selection,
            commands::preview_blocked_write_roots,
            commands::preview_selection,
            commands::preview_ready_ids,
            commands::rule_test,
            commands::rule_sample_files,
            commands::rule_inspect_sample,
            commands::rule_template_preview,
            commands::plan_execute,
            commands::operation_pause,
            commands::plan_resume,
            commands::batch_retry,
            commands::exception_list,
            commands::operation_progress,
            commands::operation_cancel,
            commands::rule_test_cancel,
            commands::history_list,
            commands::preview_list,
            commands::preview_resume,
            commands::preview_regenerate,
            commands::preview_discard,
            commands::batch_recover,
            commands::batch_undo_preflight,
            commands::batch_undo,
            commands::rule_duplicate,
            commands::rules_export,
            commands::rules_import,
            commands::app_info,
            commands::attention_summary,
            commands::attention_review_state,
            commands::attention_review,
            duplicate_commands::duplicates_start,
            duplicate_commands::duplicates_latest,
            duplicate_commands::duplicates_page,
            duplicate_commands::duplicates_progress,
            duplicate_commands::duplicates_cancel,
            duplicate_commands::duplicates_preview,
            duplicate_commands::duplicate_protection_get,
            duplicate_commands::duplicate_protection_set,
            manual_commands::one_off_preview,
            manual_commands::one_off_rule_draft,
            manual_commands::file_rule_explain,
            shell_menu::shell_status,
            shell_menu::shell_install,
            shell_menu::shell_remove,
            input::drop_pending,
            input::drop_list,
            input::drop_preview,
            input::drop_dismiss,
            input::queue_list,
            input::queue_dismiss,
            input::queue_preview,
            input::monitor_status,
            support_summary,
            support_open_feedback,
            update::update_check,
            update::update_open_download,
            update::update_download_and_verify,
            update::update_launch_installer,
            file_preview_data,
            empty_folders_scan,
            empty_folders_cancel,
            empty_folders_clean
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                desktop::request(window.app_handle(), false);
            }
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                input::propose(window.app_handle(), paths.clone());
            }
        })
        .run(tauri::generate_context!())
        .expect("FileFlow failed to start");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enabling_updates_only_status_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.db");
        let c = Connection::open(&path).unwrap();
        db_init(&c).unwrap();
        let rule:Rule=serde_json::from_value(serde_json::json!({"id":"r","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"docs","renameTemplate":"{stem}.{ext}"})).unwrap();
        c.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![rule.id, serde_json::to_string(&rule).unwrap()],
        )
        .unwrap();
        let updated = set_rule_enabled(&c, "r", false).unwrap();
        let mut expected = serde_json::to_value(&rule).unwrap();
        expected["enabled"] = false.into();
        assert_eq!(serde_json::to_value(updated).unwrap(), expected);
        assert!(set_rule_enabled(&c, "missing", true).is_err());
        drop(c);
        let c = Connection::open(path).unwrap();
        let json: String = c
            .query_row("SELECT payload FROM rules WHERE id='r'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            expected
        );
    }
    #[test]
    #[ignore = "manual scanner performance benchmark; creates 20,000 disposable files"]
    fn scanner_performance() {
        let dir = tempfile::tempdir().unwrap();
        for group in 0..100 {
            let folder = dir.path().join(format!("group-{group}"));
            std::fs::create_dir(&folder).unwrap();
            for file in 0..200 {
                std::fs::write(folder.join(format!("file-{file}.txt")), b"benchmark").unwrap();
            }
        }
        for run in 1..=3 {
            let start = std::time::Instant::now();
            let scan = core::scan(dir.path(), "bench".into(), &AtomicBool::new(false)).unwrap();
            let traversal = start.elapsed();
            let start = std::time::Instant::now();
            let payload = serde_json::to_string(&scan).unwrap();
            let serialization = start.elapsed();
            let db_dir = tempfile::tempdir().unwrap();
            let c = Connection::open(db_dir.path().join(format!("bench-{run}.db"))).unwrap();
            db_init(&c).unwrap();
            c.execute("INSERT INTO roots VALUES('bench','path','name')", [])
                .unwrap();
            let start = std::time::Instant::now();
            c.execute("INSERT INTO scans VALUES('scan','bench',?1,1)", [&payload])
                .unwrap();
            println!(
                "run={run} entries={} traversal_ms={} serialize_ms={} sqlite_ms={} json_bytes={}",
                scan.entries.len(),
                traversal.as_millis(),
                serialization.as_millis(),
                start.elapsed().as_millis(),
                payload.len()
            );
        }
    }
    #[test]
    fn sqlite_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let c = Connection::open(&path).unwrap();
        db_init(&c).unwrap();
        c.execute("INSERT INTO roots VALUES('r','path','name')", [])
            .unwrap();
        c.execute("INSERT INTO scans VALUES('s','r','{}',1)", [])
            .unwrap();
        drop(c);
        let c = Connection::open(&path).unwrap();
        db_init(&c).unwrap();
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scans", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            1
        );
        let state = State {
            maintenance_imports: Mutex::new(std::collections::HashMap::new()),
            db: Mutex::new(Connection::open(&path).unwrap()),
            target_picks: Mutex::new(fileflow::target_location::Picks::default()),
            relocate_picks: Mutex::new(std::collections::HashMap::new()),
            cancel: AtomicBool::new(false),
            compacting: AtomicBool::new(false),
            tasks: task_control::TaskSlot::default(),
            busy: Arc::new(AtomicBool::new(false)),
            monitor_active: AtomicBool::new(false),
            progress: Mutex::new(None),
            operation_progress: Mutex::new(None),
            duplicate_progress: Mutex::new(None),
            pending_drops: Mutex::new(std::collections::HashMap::new()),
            pending_proposals: Mutex::new(std::collections::VecDeque::new()),
            authorization_cache: Mutex::new(fileflow::authorization::InventoryCache::default()),
            rule_tests: Mutex::new(fileflow::rule_testing::Sessions::default()),
        };
        assert!(root_path(&state, "untrusted-id").is_err());
        c.execute("DELETE FROM roots WHERE id='r'", []).unwrap();
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scans", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            0
        );
    }
}
