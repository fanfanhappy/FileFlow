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

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelocatePick {
    pub ticket: String,
    pub path: String,
}
#[tauri::command]
pub async fn authorization_relocate_pick(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Option<RelocatePick>, String> {
    if window.label() != "main" {
        return Err("仅主窗口可重新定位授权目录".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("选择重新定位的目录（新授权默认只读）")
            .pick_folder()
        else {
            return Ok(None);
        };
        let canonical = core::authorized(&path)?;
        let ticket = uuid::Uuid::new_v4().to_string();
        let now = core::now();
        let s = app.state::<State>();
        let mut picks = s.relocate_picks.lock().map_err(|e| e.to_string())?;
        picks.retain(|_, (_, exp)| *exp > now);
        if picks.len() >= 64 {
            picks.clear();
        }
        picks.insert(ticket.clone(), (canonical.clone(), now + 600));
        Ok(Some(RelocatePick {
            ticket,
            path: canonical.to_string_lossy().into_owned(),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn authorization_relocate(
    selection: Selection,
    ticket: String,
    confirmed: bool,
    window: tauri::WebviewWindow,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<Vec<organizer::Root>, String> {
    if window.label() != "main" {
        return Err("仅主窗口可执行目录重新定位".into());
    }
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let now = core::now();
    let target_path = {
        let mut picks = s.relocate_picks.lock().map_err(|e| e.to_string())?;
        picks.retain(|_, (_, exp)| *exp > now);
        let Some((path, exp)) = picks.remove(&ticket) else {
            return Err("重新定位凭据无效或已过期，请重新选择目录".into());
        };
        if exp <= now {
            return Err("重新定位凭据已过期，请重新选择目录".into());
        }
        path
    };
    let roots = authorization::relocate(
        &mut *s.db.lock().map_err(|e| e.to_string())?,
        &selection,
        &target_path,
        confirmed,
    )?;
    commands::configuration_changed(&app);
    Ok(roots)
}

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
    tauri::async_runtime::spawn_blocking(move || open_directory(std::path::Path::new(&root.path)))
        .await
        .map_err(|e| e.to_string())?
}
pub(super) fn open_directory(directory: &std::path::Path) -> Result<(), String> {
    core::authorized(directory)?;
    let _guard = fileflow::secure::pin_root(directory)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let explorer =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法定位资源管理器")?)
                .join("explorer.exe");
        if !explorer.is_absolute() {
            return Err("无法定位资源管理器".into());
        }
        let raw = directory.to_string_lossy();
        let path = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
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
}
fn resolve_safe_reveal_target(
    root_path: &std::path::Path,
    relative_path: &str,
) -> Result<std::path::PathBuf, String> {
    let guard = fileflow::secure::pin_root(root_path)?;
    if relative_path.trim().is_empty() {
        return Ok(guard.path.clone());
    }
    let rel = fileflow::secure::normalize_relative(relative_path)?;
    let mut current = guard.path.clone();
    for component in rel.components() {
        let std::path::Component::Normal(part) = component else {
            return Err("目标路径无效，出于安全策略拒绝定位".into());
        };
        current.push(part);
        let meta = std::fs::symlink_metadata(&current)
            .map_err(|_| "文件或目录已不存在，无法在资源管理器中定位")?;
        if core::special_path(&current, &meta) {
            return Err("路径包含符号链接或重解析点，出于安全策略拒绝定位".into());
        }
    }
    Ok(current)
}
#[tauri::command]
pub async fn reveal_in_explorer(
    root_id: String,
    relative_path: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let root = {
        let s = app.state::<State>();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let root_path = std::path::Path::new(&root.path);
        let target = resolve_safe_reveal_target(root_path, &relative_path)?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
            };
            use windows::Win32::UI::Shell::{
                ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems,
            };
            let raw = target.to_string_lossy();
            let clean = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{unc}")
            } else {
                raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
            };
            let wide: Vec<u16> = std::ffi::OsStr::new(&clean)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let hr_com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
                let res = if pidl.is_null() {
                    Err("无法解析目标路径以定位资源管理器".into())
                } else {
                    let select = SHOpenFolderAndSelectItems(pidl, None, 0)
                        .map_err(|e| format!("无法打开资源管理器：{e}"));
                    ILFree(Some(pidl));
                    select
                };
                if hr_com.is_ok() {
                    CoUninitialize();
                }
                res
            }
        }
        #[cfg(not(windows))]
        {
            let _ = target;
            Err("当前仅支持Windows资源管理器".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reveal_rejects_traversal_and_accepts_nested_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("docs");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("report.pdf");
        std::fs::write(&file, b"ok").unwrap();
        assert!(resolve_safe_reveal_target(dir.path(), "docs/report.pdf").is_ok());
        assert!(resolve_safe_reveal_target(dir.path(), "../outside.txt").is_err());
        assert!(resolve_safe_reveal_target(dir.path(), "docs/missing.pdf").is_err());
    }
}
