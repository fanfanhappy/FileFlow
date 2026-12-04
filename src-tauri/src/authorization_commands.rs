use super::{commands, BusyGuard, State};
use fileflow::{
    authorization::{self, Health, Selection, Summary},
    core, organizer,
};
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Mutex, OnceLock},
    time::Instant,
};
use tauri::Manager;

#[tauri::command]
pub fn authorization_overview(s: tauri::State<State>) -> Result<Vec<Summary>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let mut cache = s.authorization_cache.lock().map_err(|e| e.to_string())?;
    authorization::cached_overview(&c, &mut cache)
}
#[tauri::command]
pub fn authorization_audit(s: tauri::State<State>) -> Result<Vec<authorization::Audit>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    authorization::audit(&c)
}
#[tauri::command]
pub fn authorization_change(
    selections: Vec<Selection>,
    action: String,
    confirmed: bool,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<Vec<organizer::Root>, String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束正在执行的任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let roots = authorization::change(&mut c, &selections, &action, confirmed)?;
    commands::configuration_changed(&app);
    Ok(roots)
}
type ProbeCache = HashMap<String, (String, Instant, Health)>;
static PROBES: OnceLock<Mutex<ProbeCache>> = OnceLock::new();
#[tauri::command]
pub async fn authorization_probe(
    id: String,
    refresh: Option<bool>,
    app: tauri::AppHandle,
) -> Result<Health, String> {
    let root = {
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("目录未授权")?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let cache = PROBES.get_or_init(|| Mutex::new(HashMap::new()));
        if !refresh.unwrap_or(false) {
            if let Some((path, time, health)) = cache.lock().map_err(|e| e.to_string())?.get(&id) {
                if path == &root.path
                    && time.elapsed().as_secs() < if health.state == "available" { 60 } else { 10 }
                {
                    return Ok(health.clone());
                }
            }
        }
        let health = authorization::probe(&root);
        let mut cache = cache.lock().map_err(|e| e.to_string())?;
        if cache.len() >= 1000 {
            cache.clear();
        }
        cache.insert(id, (root.path, Instant::now(), health.clone()));
        Ok(health)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn authorization_open(id: String, app: tauri::AppHandle) -> Result<(), String> {
    let root = {
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("目录未授权")?
    };
    tauri::async_runtime::spawn_blocking(move || {
        core::authorized(std::path::Path::new(&root.path))?;
        let _guard = fileflow::secure::pin_root(std::path::Path::new(&root.path))?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let explorer = std::path::PathBuf::from(
                std::env::var_os("SystemRoot").ok_or("无法定位资源管理器")?,
            )
            .join("explorer.exe");
            if !explorer.is_absolute() {
                return Err("无法定位资源管理器".into());
            }
            let path = if let Some(unc) = root.path.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{unc}")
            } else {
                root.path
                    .strip_prefix(r"\\?\")
                    .unwrap_or(&root.path)
                    .to_string()
            };
            std::process::Command::new(explorer)
                .arg(path)
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|e| format!("无法打开资源管理器：{e}"))?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err("当前仅支持Windows资源管理器".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
