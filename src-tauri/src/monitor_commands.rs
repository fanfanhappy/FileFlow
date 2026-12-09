use super::{commands, BusyGuard, State};
use fileflow::{core, folder_monitor as fm, organizer};
use std::{collections::HashMap, path::Path, sync::atomic::Ordering, time::Duration};
use tauri::{Emitter, Manager};
#[tauri::command]
pub fn folder_monitor_list(s: tauri::State<State>) -> Result<Vec<fm::Monitor>, String> {
    fm::list(&*s.db.lock().map_err(|e| e.to_string())?)
}
#[tauri::command]
pub fn folder_monitor_runs(
    monitor_id: Option<String>,
    query: Option<fileflow::run_query::Query>,
    s: tauri::State<State>,
) -> Result<serde_json::Value, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let value = if let (Some(id), Some(q)) = (&monitor_id, query) {
        serde_json::to_value(fileflow::run_query::page(&c, id, &q)?)
    } else {
        serde_json::to_value(match monitor_id {
            Some(id) => fm::runs_for(&c, &id)?,
            None => fm::runs(&c)?,
        })
    };
    value.map_err(|e| e.to_string())
}
#[tauri::command]
pub fn folder_monitor_latest_runs(
    s: tauri::State<State>,
) -> Result<Vec<fileflow::run_query::Latest>, String> {
    fileflow::run_query::latest(&*s.db.lock().map_err(|e| e.to_string())?)
}
#[tauri::command]
pub fn folder_monitor_archives(s: tauri::State<State>) -> Result<Vec<fm::Run>, String> {
    fm::archives(&*s.db.lock().map_err(|e| e.to_string())?)
}
#[tauri::command]
pub fn folder_monitor_save(
    monitor: fm::Monitor,
    confirmed: bool,
    s: tauri::State<State>,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请等待当前任务结束后保存监控".into());
    }
    let _guard = BusyGuard(&s.busy);
    fm::save(
        &mut *s.db.lock().map_err(|e| e.to_string())?,
        monitor,
        confirmed,
    )
}
#[tauri::command]
pub fn folder_monitor_control(
    id: String,
    state: String,
    s: tauri::State<State>,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("当前轮次正在处理，请等待结束后更改监控状态".into());
    }
    let _guard = BusyGuard(&s.busy);
    fm::control(&mut *s.db.lock().map_err(|e| e.to_string())?, &id, &state)
}
#[tauri::command]
pub fn folder_monitor_bulk_stop(
    ids: Vec<String>,
    state: String,
    confirmed: bool,
    s: tauri::State<State>,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("当前轮次正在处理，请等待结束后更改监控状态".into());
    }
    let _guard = BusyGuard(&s.busy);
    fm::bulk_stop(
        &mut *s.db.lock().map_err(|e| e.to_string())?,
        &ids,
        &state,
        confirmed,
    )
}
#[tauri::command]
pub fn folder_monitor_delete(
    id: String,
    confirmed: bool,
    s: tauri::State<State>,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请等待当前任务结束后移除监控".into());
    }
    let _guard = BusyGuard(&s.busy);
    fm::delete(&*s.db.lock().map_err(|e| e.to_string())?, &id, confirmed)
}
#[cfg(windows)]
struct Watch(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Watch {
    fn new(path: &Path, recursive: bool) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*};
        let path = core::authorized(path).ok()?;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            FindFirstChangeNotificationW(
                wide.as_ptr(),
                recursive as i32,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_ATTRIBUTES,
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
    fn changed(&self) -> bool {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0, Storage::FileSystem::FindNextChangeNotification,
            System::Threading::WaitForSingleObject,
        };
        if unsafe { WaitForSingleObject(self.0, 0) } == WAIT_OBJECT_0 {
            unsafe { FindNextChangeNotification(self.0) };
            true
        } else {
            false
        }
    }
}
#[cfg(windows)]
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Storage::FileSystem::FindCloseChangeNotification(self.0) };
    }
}
#[cfg(not(windows))]
struct Watch;
#[cfg(not(windows))]
impl Watch {
    fn new(_: &Path, _: bool) -> Option<Self> {
        None
    }
    fn changed(&self) -> bool {
        false
    }
}
struct Runtime {
    revision: String,
    watch: Option<Watch>,
    last: u64,
    changed: bool,
    retry_after: u64,
}
pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut states: HashMap<String, Runtime> = HashMap::new();
        let mut last_tick_wall = std::time::SystemTime::now();
        let mut last_tick_mono = std::time::Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let now_wall = std::time::SystemTime::now();
            let now_mono = std::time::Instant::now();
            let mono_secs = now_mono.duration_since(last_tick_mono).as_secs();
            let wall_secs = now_wall
                .duration_since(last_tick_wall)
                .map(|d| d.as_secs())
                .unwrap_or(mono_secs);
            last_tick_wall = now_wall;
            last_tick_mono = now_mono;
            // Detect OS sleep/hibernate resume or large clock jump: rebuild watchers & clear backoff.
            if wall_secs > mono_secs.saturating_add(15) {
                states.clear();
            }
            if app
                .state::<super::desktop::Desktop>()
                .quitting
                .load(Ordering::SeqCst)
            {
                break;
            }
            if super::desktop::blocked(&app) {
                continue;
            }
            let Ok(mut c) = commands::open_db(&app) else {
                continue;
            };
            let Ok(monitors) = fm::list(&c) else {
                continue;
            };
            states.retain(|id, _| monitors.iter().any(|m| &m.id == id && m.state == "running"));
            for m in monitors.iter().filter(|m| m.state == "running") {
                let revision = serde_json::to_string(m).unwrap_or_default();
                if states.get(&m.id).is_none_or(|s| s.revision != revision) {
                    let watch = organizer::roots(&c)
                        .ok()
                        .and_then(|rs| rs.into_iter().find(|r| r.id == m.root_id))
                        .and_then(|r| Watch::new(Path::new(&r.path), m.recursive));
                    if watch.is_none() {
                        let _ = fm::record(
                            &c,
                            m,
                            "fallback",
                            "事件监听不可用，使用定期扫描补漏",
                            0,
                            None,
                        );
                    }
                    states.insert(
                        m.id.clone(),
                        Runtime {
                            revision,
                            watch,
                            last: 0,
                            changed: false,
                            retry_after: 0,
                        },
                    );
                }
                let runtime = states.get_mut(&m.id).unwrap();
                runtime.changed |= runtime.watch.as_ref().is_some_and(|w| w.changed());
                let now = core::now();
                let stable_due:Option<u64>=c.query_row("SELECT MIN(since) FROM folder_observations WHERE monitor_id=?1 AND handled=0",[&m.id],|r|r.get(0)).ok().flatten();
                if now < runtime.retry_after {
                    continue;
                }
                let due = now >= runtime.last + m.interval_seconds
                    || ((runtime.changed
                        || stable_due.is_some_and(|t| now >= t + m.stable_seconds))
                        && now >= runtime.last + 5);
                if !due {
                    continue;
                }
                let s = app.state::<State>();
                if s.busy.swap(true, Ordering::SeqCst) {
                    continue;
                }
                let _guard = BusyGuard(&s.busy);
                s.cancel.store(false, Ordering::SeqCst);
                if super::desktop::blocked(&app) {
                    if app
                        .state::<super::desktop::Desktop>()
                        .quitting
                        .load(Ordering::SeqCst)
                    {
                        s.cancel.store(true, Ordering::SeqCst);
                        break;
                    }
                    continue;
                }
                runtime.last = now;
                runtime.changed = false;
                if let Err(error) = fm::process(&mut c, m, &s.cancel) {
                    runtime.retry_after = now + m.interval_seconds;
                    let _ = fm::record(&c, m, "error", &error, 0, None);
                }
                let last_status:Option<String>=c.query_row("SELECT json_extract(payload,'$.status') FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1",[&m.id],|r|r.get(0)).ok();
                if last_status
                    .as_deref()
                    .is_some_and(|s| ["completed", "failed", "cancelled"].contains(&s))
                {
                    let _ = app.emit("fileflow:files-changed", ());
                }
                let _ = app.emit("fileflow:queue-updated", ());
            }
        }
    });
}

#[tauri::command]
pub fn folder_monitor_attention(s: tauri::State<State>) -> Result<Vec<String>, String> {
    fileflow::attention::monitor_ids(&*s.db.lock().map_err(|e| e.to_string())?)
}
