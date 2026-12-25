use super::{commands, BusyGuard, State};
use fileflow::{core, folder_monitor as fm, organizer};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::atomic::Ordering,
    time::Duration,
};
use tauri::{Emitter, Manager};

/// Report actual batch scope when available. If a run failed after a possible
/// mutation without a batch id, fall back to all potential profile targets.
fn emit_monitor_files_changed(
    app: &tauri::AppHandle,
    c: &rusqlite::Connection,
    m: &fm::Monitor,
    run_id: &str,
) {
    if !m.automatic {
        return;
    }
    let scope = (|| -> Result<HashSet<String>, String> {
        let mut ids = HashSet::from([m.root_id.clone()]);
        let batch_id: Option<String> = c
            .query_row(
                "SELECT json_extract(payload,'$.batchId') FROM folder_runs WHERE id=?1",
                [run_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if let Some(batch_id) = batch_id {
            let mut q = c.prepare("SELECT DISTINCT json_extract(payload,'$.sourceRootId'),json_extract(payload,'$.targetRootId') FROM operations WHERE batch_id=?1").map_err(|e| e.to_string())?;
            let rows = q
                .query_map([batch_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|e| e.to_string())?;
            for row in rows {
                let (source, target) = row.map_err(|e| e.to_string())?;
                ids.insert(source);
                ids.insert(target);
            }
        } else {
            for rule in organizer::load_rules(c)?
                .into_iter()
                .filter(|r| r.settings.profile_id == m.profile_id)
            {
                ids.extend(rule.settings.target_root_id);
                ids.extend(
                    rule.settings
                        .actions
                        .into_iter()
                        .filter_map(|a| a.target_root_id),
                );
            }
        }
        Ok(ids)
    })();
    let payload = match scope {
        Ok(ids) => serde_json::json!({"rootIds": ids}),
        Err(_) => serde_json::Value::Null, // conservative fallback
    };
    let _ = app.emit("fileflow:files-changed", payload);
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorView {
    #[serde(flatten)]
    pub monitor: fm::Monitor,
    pub approval_valid: bool,
    pub approval_issue: Option<String>,
}
#[tauri::command]
pub fn folder_monitor_list(s: tauri::State<State>) -> Result<Vec<MonitorView>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let monitors = fm::list(&c)?;
    Ok(monitors
        .into_iter()
        .map(|m| {
            let (approval_valid, approval_issue) = if !m.automatic {
                (true, None)
            } else {
                match fm::approval(&c, &m) {
                    Ok(expected) if !m.approval.is_empty() && m.approval == expected => {
                        (true, None)
                    }
                    Ok(_) => (
                        false,
                        Some("规则或方案已变化，自动整理授权已失效，请重新编辑并确认".into()),
                    ),
                    Err(e) => (false, Some(e)),
                }
            };
            MonitorView {
                monitor: m,
                approval_valid,
                approval_issue,
            }
        })
        .collect())
}
#[tauri::command]
pub fn folder_monitor_cancel_active(s: tauri::State<State>) -> Result<bool, String> {
    if s.monitor_active.load(Ordering::SeqCst) {
        s.cancel.store(true, Ordering::SeqCst);
        return Ok(true);
    }
    Ok(false)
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
mod win_watch {
    use fileflow::core;
    use std::{
        os::windows::ffi::OsStrExt,
        path::Path,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        thread::JoinHandle,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_IO_PENDING, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{
            CreateFileW, FindCloseChangeNotification, FindFirstChangeNotificationW,
            FindNextChangeNotification, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES,
            FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
            FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::{
            Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        },
    };

    pub(super) struct ChangeState {
        paths: Vec<String>,
        overflow: bool,
    }

    pub enum ChangeDelta {
        None,
        Paths(Vec<String>),
        FullScan,
    }

    pub enum Watch {
        Incremental {
            stop: Arc<AtomicBool>,
            stop_event: usize,
            dir_handle: usize,
            state: Arc<Mutex<ChangeState>>,
            thread: Option<JoinHandle<()>>,
        },
        Fallback(HANDLE),
    }

    const NOTIFY_FLAGS: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_ATTRIBUTES;

    fn is_noise_path(rel: &str, excluded: &[String]) -> bool {
        let norm = rel.replace('\\', "/");
        if norm.is_empty() {
            return true;
        }
        let lower = norm.to_lowercase();
        if lower
            .split('/')
            .any(|seg| seg.starts_with(".fileflow_") || seg == ".git")
        {
            return true;
        }
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        if fileflow::folder_monitor::is_temporary_name(name) {
            return true;
        }
        excluded.iter().any(|pattern| {
            let p = pattern.trim().replace('\\', "/").to_lowercase();
            !p.is_empty()
                && (lower == p
                    || lower.starts_with(&format!("{p}/"))
                    || lower.split('/').any(|seg| seg == p))
        })
    }

    impl Watch {
        pub fn new(path: &Path, recursive: bool, excluded: Vec<String>) -> Option<Self> {
            let path = core::authorized(path).ok()?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let dir = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    FILE_LIST_DIRECTORY,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                    std::ptr::null_mut(),
                )
            };
            if dir != INVALID_HANDLE_VALUE && !dir.is_null() {
                let stop_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
                let io_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
                if !stop_event.is_null() && !io_event.is_null() {
                    let stop = Arc::new(AtomicBool::new(false));
                    let state = Arc::new(Mutex::new(ChangeState {
                        paths: Vec::new(),
                        overflow: false,
                    }));
                    let stop_c = stop.clone();
                    let state_c = state.clone();
                    let dir_raw = dir as usize;
                    let stop_raw = stop_event as usize;
                    let io_raw = io_event as usize;
                    let thread = std::thread::Builder::new()
                        .name("fileflow-rdcw".into())
                        .spawn(move || {
                            let dir_h = dir_raw as HANDLE;
                            let stop_h = stop_raw as HANDLE;
                            let io_h = io_raw as HANDLE;
                            let mut buf = vec![0u32; 16 * 1024]; // 64 KiB aligned
                            while !stop_c.load(Ordering::Acquire) {
                                let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
                                overlapped.hEvent = io_h;
                                let mut bytes = 0u32;
                                let ok = unsafe {
                                    ReadDirectoryChangesW(
                                        dir_h,
                                        buf.as_mut_ptr().cast(),
                                        (buf.len() * 4) as u32,
                                        recursive as i32,
                                        NOTIFY_FLAGS,
                                        &mut bytes,
                                        &mut overlapped,
                                        None,
                                    )
                                };
                                if ok == 0 {
                                    let err =
                                        std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
                                            as u32;
                                    if err != ERROR_IO_PENDING {
                                        if let Ok(mut st) = state_c.lock() {
                                            st.overflow = true;
                                        }
                                        break;
                                    }
                                }
                                let handles = [stop_h, io_h];
                                let wait = unsafe {
                                    WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX)
                                };
                                if wait == WAIT_OBJECT_0 || stop_c.load(Ordering::Acquire) {
                                    unsafe {
                                        CancelIoEx(dir_h, &overlapped);
                                        // Must wait for cancelled IRP to drain before dropping `overlapped` and `buf`
                                        // to prevent kernel write-after-free on stack/heap memory.
                                        let mut drained = 0u32;
                                        let _ = GetOverlappedResult(
                                            dir_h,
                                            &overlapped,
                                            &mut drained,
                                            1,
                                        );
                                    }
                                    break;
                                }
                                if wait != WAIT_OBJECT_0 + 1 {
                                    break;
                                }
                                let mut transferred = 0u32;
                                if unsafe {
                                    GetOverlappedResult(dir_h, &overlapped, &mut transferred, 0)
                                } == 0
                                {
                                    if let Ok(mut st) = state_c.lock() {
                                        st.overflow = true;
                                    }
                                    continue;
                                }
                                if transferred == 0 {
                                    if let Ok(mut st) = state_c.lock() {
                                        st.overflow = true;
                                    }
                                    continue;
                                }
                                let base = buf.as_ptr().cast::<u8>();
                                let limit = (transferred as usize).min(buf.len() * 4);
                                let mut offset = 0usize;
                                let mut batch = Vec::new();
                                loop {
                                    if offset + std::mem::size_of::<FILE_NOTIFY_INFORMATION>()
                                        > limit
                                    {
                                        break;
                                    }
                                    let info = unsafe {
                                        std::ptr::read_unaligned(
                                            base.add(offset).cast::<FILE_NOTIFY_INFORMATION>(),
                                        )
                                    };
                                    let name_offset =
                                        std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
                                    let name_len = info.FileNameLength as usize;
                                    if name_len.is_multiple_of(2)
                                        && offset + name_offset + name_len <= limit
                                    {
                                        let slice = unsafe {
                                            std::slice::from_raw_parts(
                                                base.add(offset + name_offset).cast::<u16>(),
                                                name_len / 2,
                                            )
                                        };
                                        let raw = String::from_utf16_lossy(slice);
                                        if !is_noise_path(&raw, &excluded) {
                                            batch.push(raw);
                                        }
                                    }
                                    if info.NextEntryOffset == 0 {
                                        break;
                                    }
                                    let step = info.NextEntryOffset as usize;
                                    if step < std::mem::size_of::<FILE_NOTIFY_INFORMATION>() {
                                        break;
                                    }
                                    offset = offset.saturating_add(step);
                                }
                                if !batch.is_empty() {
                                    if let Ok(mut st) = state_c.lock() {
                                        if st.paths.len() + batch.len() > 512 {
                                            st.overflow = true;
                                            st.paths.clear();
                                        } else {
                                            st.paths.extend(batch);
                                        }
                                    }
                                }
                            }
                            unsafe {
                                CloseHandle(io_h);
                            }
                        })
                        .ok();
                    if thread.is_some() {
                        return Some(Self::Incremental {
                            stop,
                            stop_event: stop_raw,
                            dir_handle: dir_raw,
                            state,
                            thread,
                        });
                    }
                }
                unsafe {
                    if !stop_event.is_null() {
                        CloseHandle(stop_event);
                    }
                    if !io_event.is_null() {
                        CloseHandle(io_event);
                    }
                    CloseHandle(dir);
                }
            }
            let handle = unsafe {
                FindFirstChangeNotificationW(wide.as_ptr(), recursive as i32, NOTIFY_FLAGS)
            };
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                None
            } else {
                Some(Self::Fallback(handle))
            }
        }

        pub fn is_alive(&self) -> bool {
            match self {
                Self::Incremental { thread, .. } => {
                    thread.as_ref().is_some_and(|t| !t.is_finished())
                }
                Self::Fallback(_) => true,
            }
        }

        pub fn drain_changes(&self, excluded: &[String]) -> ChangeDelta {
            match self {
                Self::Incremental { state, .. } => {
                    let Ok(mut st) = state.lock() else {
                        return ChangeDelta::None;
                    };
                    if st.overflow {
                        st.overflow = false;
                        st.paths.clear();
                        return ChangeDelta::FullScan;
                    }
                    if st.paths.is_empty() {
                        return ChangeDelta::None;
                    }
                    let paths = std::mem::take(&mut st.paths);
                    let relevant: Vec<String> = paths
                        .into_iter()
                        .filter(|p| !is_noise_path(p, excluded))
                        .map(|p| p.replace('\\', "/"))
                        .collect();
                    if relevant.is_empty() {
                        ChangeDelta::None
                    } else {
                        ChangeDelta::Paths(relevant)
                    }
                }
                Self::Fallback(handle) => {
                    if unsafe { WaitForSingleObject(*handle, 0) } == WAIT_OBJECT_0 {
                        unsafe { FindNextChangeNotification(*handle) };
                        ChangeDelta::FullScan
                    } else {
                        ChangeDelta::None
                    }
                }
            }
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            match self {
                Self::Incremental {
                    stop,
                    stop_event,
                    dir_handle,
                    thread,
                    ..
                } => {
                    stop.store(true, Ordering::Release);
                    unsafe {
                        SetEvent(*stop_event as HANDLE);
                        CancelIoEx(*dir_handle as HANDLE, std::ptr::null());
                    }
                    if let Some(handle) = thread.take() {
                        let _ = handle.join();
                    }
                    unsafe {
                        CloseHandle(*stop_event as HANDLE);
                        CloseHandle(*dir_handle as HANDLE);
                    }
                }
                Self::Fallback(handle) => unsafe {
                    FindCloseChangeNotification(*handle);
                },
            }
        }
    }
}
#[cfg(windows)]
use win_watch::{ChangeDelta, Watch};
#[cfg(not(windows))]
enum ChangeDelta {
    None,
    Paths(Vec<String>),
    FullScan,
}
#[cfg(not(windows))]
struct Watch;
#[cfg(not(windows))]
impl Watch {
    fn new(_: &Path, _: bool, _: Vec<String>) -> Option<Self> {
        None
    }
    fn is_alive(&self) -> bool {
        false
    }
    fn drain_changes(&self, _: &[String]) -> ChangeDelta {
        ChangeDelta::None
    }
}
struct Runtime {
    revision: String,
    watch: Option<Watch>,
    last: u64,
    last_full_scan: u64,
    needs_full_scan: bool,
    pending_paths: HashSet<String>,
    retry_after: u64,
    watch_retry_after: u64,
    last_notified_run_id: String,
    consecutive_errors: u32,
    burst_started_at: u64,
    last_event_at: u64,
}
pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut states: HashMap<String, Runtime> = HashMap::new();
        let mut conn: Option<rusqlite::Connection> = None;
        loop {
            let sleep_start_wall = std::time::SystemTime::now();
            let sleep_start_mono = std::time::Instant::now();
            std::thread::sleep(Duration::from_secs(2));
            let now_wall = std::time::SystemTime::now();
            let now_mono = std::time::Instant::now();
            let mono_secs = now_mono.duration_since(sleep_start_mono).as_secs();
            let wall_secs = now_wall
                .duration_since(sleep_start_wall)
                .map(|d| d.as_secs())
                .unwrap_or(mono_secs);
            // Measure only the sleep interval itself so long monitor runs (>13s) never falsely trigger sleep recovery.
            if mono_secs > 15 || wall_secs > mono_secs.saturating_add(15) {
                states.clear();
            }
            if app
                .state::<super::desktop::Desktop>()
                .quitting
                .load(Ordering::SeqCst)
            {
                break;
            }
            if app.state::<State>().compacting.load(Ordering::SeqCst) {
                conn = None;
                continue;
            }
            if super::desktop::blocked(&app) {
                continue;
            }
            if conn.is_none() {
                conn = commands::open_db(&app).ok();
            }
            let Some(c) = conn.as_mut() else {
                continue;
            };
            let Ok(monitors) = fm::list(c) else {
                conn = None;
                continue;
            };
            states.retain(|id, _| monitors.iter().any(|m| &m.id == id && m.state == "running"));
            for m in monitors.iter().filter(|m| m.state == "running") {
                let revision = serde_json::to_string(m).unwrap_or_default();
                if states.get(&m.id).is_none_or(|s| s.revision != revision) {
                    let watch = organizer::roots(c)
                        .ok()
                        .and_then(|rs| rs.into_iter().find(|r| r.id == m.root_id))
                        .and_then(|r| {
                            Watch::new(Path::new(&r.path), m.recursive, m.excluded.clone())
                        });
                    if watch.is_none() {
                        let _ = fm::record(
                            c,
                            m,
                            "fallback",
                            "事件监听不可用，使用定期扫描补漏",
                            0,
                            None,
                        );
                    }
                    let initial_run_id: String = c
                        .query_row(
                            "SELECT id FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1",
                            [&m.id],
                            |r| r.get(0),
                        )
                        .unwrap_or_default();
                    states.insert(
                        m.id.clone(),
                        Runtime {
                            revision,
                            watch,
                            last: 0,
                            last_full_scan: 0,
                            needs_full_scan: true,
                            pending_paths: HashSet::new(),
                            retry_after: 0,
                            watch_retry_after: 0,
                            last_notified_run_id: initial_run_id,
                            consecutive_errors: 0,
                            burst_started_at: 0,
                            last_event_at: 0,
                        },
                    );
                }
                let runtime = states.get_mut(&m.id).unwrap();
                let now = core::now();
                // Auto-heal exited watcher threads (e.g. SMB disconnect or transient OS error) with 30s cooldown.
                let watch_dead = runtime.watch.as_ref().is_some_and(|w| !w.is_alive());
                if (watch_dead || runtime.watch.is_none()) && now >= runtime.watch_retry_after {
                    let rebuilt = organizer::roots(c)
                        .ok()
                        .and_then(|rs| rs.into_iter().find(|r| r.id == m.root_id))
                        .and_then(|r| {
                            Watch::new(Path::new(&r.path), m.recursive, m.excluded.clone())
                        });
                    if rebuilt.is_some() {
                        runtime.watch = rebuilt;
                        runtime.needs_full_scan = true;
                        runtime.watch_retry_after = 0;
                    } else {
                        if watch_dead {
                            runtime.watch = None;
                            let _ = fm::record(
                                c,
                                m,
                                "fallback",
                                "事件监听异常中断，已降级为定期扫描补漏并将在目录恢复后自动重连",
                                0,
                                None,
                            );
                        }
                        runtime.watch_retry_after = now + 30;
                    }
                }
                if let Some(w) = runtime.watch.as_ref() {
                    match w.drain_changes(&m.excluded) {
                        ChangeDelta::None => {}
                        ChangeDelta::FullScan => {
                            runtime.needs_full_scan = true;
                            runtime.pending_paths.clear();
                            if runtime.burst_started_at == 0 {
                                runtime.burst_started_at = now;
                            }
                            runtime.last_event_at = now;
                        }
                        ChangeDelta::Paths(paths) => {
                            if runtime.burst_started_at == 0 {
                                runtime.burst_started_at = now;
                            }
                            runtime.last_event_at = now;
                            if runtime.pending_paths.len() + paths.len() > 256 {
                                runtime.needs_full_scan = true;
                                runtime.pending_paths.clear();
                            } else {
                                runtime.pending_paths.extend(paths);
                            }
                        }
                    }
                }
                let stable_due:Option<u64>=c.query_row("SELECT MIN(since) FROM folder_observations WHERE monitor_id=?1 AND handled=0",[&m.id],|r|r.get(0)).ok().flatten();
                if now < runtime.retry_after {
                    continue;
                }
                // Trailing debounce: when an event burst just arrived, wait up to 3s for it to settle (capped at 15s total).
                let burst_settling = runtime.last_event_at > 0
                    && now.saturating_sub(runtime.last_event_at) < 3
                    && now.saturating_sub(runtime.burst_started_at) < 15;
                let full_sweep_interval = m.interval_seconds.saturating_mul(5).clamp(300, 1800);
                let periodic_full_due = runtime.last_full_scan == 0
                    || now >= runtime.last_full_scan.saturating_add(full_sweep_interval)
                    || (runtime.watch.is_none() && now >= runtime.last + m.interval_seconds);
                let incremental_due = (!runtime.pending_paths.is_empty()
                    || runtime.needs_full_scan
                    || stable_due.is_some_and(|t| now >= t + m.stable_seconds))
                    && !burst_settling
                    && now >= runtime.last + 5;
                if !periodic_full_due && !incremental_due {
                    continue;
                }
                let s = app.state::<State>();
                if s.busy.swap(true, Ordering::SeqCst) {
                    continue;
                }
                let _guard = BusyGuard(&s.busy);
                struct ActiveFlag<'a>(&'a std::sync::atomic::AtomicBool);
                impl Drop for ActiveFlag<'_> {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::SeqCst);
                    }
                }
                s.monitor_active.store(true, Ordering::SeqCst);
                let _active_guard = ActiveFlag(&s.monitor_active);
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
                runtime.burst_started_at = 0;
                runtime.last_event_at = 0;
                let mut candidates: Vec<String> = Vec::new();
                let mut do_full = runtime.needs_full_scan || periodic_full_due;
                if !do_full {
                    candidates.extend(runtime.pending_paths.drain());
                    if let Ok(mut stmt) = c.prepare(
                        "SELECT path FROM folder_observations WHERE monitor_id=?1 AND handled=0 LIMIT 257",
                    ) {
                        if let Ok(rows) = stmt.query_map([&m.id], |r| r.get::<_, String>(0)) {
                            for p in rows.flatten() {
                                candidates.push(p);
                            }
                        }
                    }
                    candidates.sort();
                    candidates.dedup();
                    if candidates.len() > 256 {
                        do_full = true;
                        candidates.clear();
                    }
                }
                let run_res = if do_full {
                    runtime.needs_full_scan = false;
                    runtime.pending_paths.clear();
                    runtime.last_full_scan = now;
                    fm::process(c, m, &s.cancel)
                } else if !candidates.is_empty() {
                    fm::process_incremental(c, m, &candidates, &s.cancel)
                } else {
                    Ok(())
                };
                drop(_active_guard);
                match run_res {
                    Ok(()) => {
                        runtime.consecutive_errors = 0;
                    }
                    Err(error) => {
                        runtime.consecutive_errors = runtime.consecutive_errors.saturating_add(1);
                        let shift = runtime.consecutive_errors.saturating_sub(1).min(6);
                        let backoff = m
                            .interval_seconds
                            .saturating_mul(1u64 << shift)
                            .clamp(m.interval_seconds, 1800);
                        runtime.retry_after = now + backoff;
                        let is_missing_dir = error.contains("不存在")
                            || error.contains("找不到")
                            || error.contains("无法访问")
                            || error.contains("目录授权已撤销");
                        if is_missing_dir && runtime.consecutive_errors >= 5 {
                            let _ = fm::control(c, &m.id, "paused");
                            let _ = fm::record(
                                c,
                                m,
                                "error",
                                &format!("连续多次无法访问目录（{error}），已自动暂停监控；目录恢复后可手动重新启用"),
                                0,
                                None,
                            );
                        } else {
                            let _ = fm::record(c, m, "error", &error, 0, None);
                        }
                    }
                }
                let latest_run: Option<(String, String, String, String)> = c
                    .query_row(
                        "SELECT id, COALESCE(json_extract(payload,'$.status'),''), COALESCE(json_extract(payload,'$.message'),''), COALESCE(json_extract(payload,'$.rootName'),'') FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1",
                        [&m.id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .ok();
                if let Some((run_id, status, msg, root_name)) = latest_run {
                    if !run_id.is_empty() && run_id != runtime.last_notified_run_id {
                        if [
                            "completed",
                            "failed",
                            "cancelled",
                            "paused",
                            "error",
                            "executing",
                        ]
                        .contains(&status.as_str())
                        {
                            emit_monitor_files_changed(&app, c, m, &run_id);
                        }
                        runtime.last_notified_run_id = run_id;
                        let label = if root_name.is_empty() {
                            "监控目录"
                        } else {
                            &root_name
                        };
                        match status.as_str() {
                            "completed" => super::desktop::notify_monitor(
                                &app,
                                &format!("FileFlow · 已自动整理「{label}」"),
                                &msg,
                                "none",
                            ),
                            "preview" => super::desktop::notify_monitor(
                                &app,
                                &format!("FileFlow · 「{label}」有待确认预览"),
                                &msg,
                                "monitor",
                            ),
                            "failed" | "error" | "review" => super::desktop::notify_monitor(
                                &app,
                                &format!("FileFlow · 「{label}」需要关注"),
                                &msg,
                                "monitor",
                            ),
                            _ => {}
                        }
                    }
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

#[tauri::command]
pub async fn folder_monitor_run_now(
    id: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可手动触发监控检查".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("当前有其他任务正在执行，请稍后再试".into());
    }
    let guard = super::OwnedBusyGuard(s.busy.clone());
    s.cancel.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let s = app.state::<State>();
        struct ActiveFlag<'a>(&'a std::sync::atomic::AtomicBool);
        impl Drop for ActiveFlag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        s.monitor_active.store(true, Ordering::SeqCst);
        let _active_guard = ActiveFlag(&s.monitor_active);
        let mut c = commands::open_db(&app)?;
        let monitor = fm::list(&c)?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or("监控配置不存在")?;
        if monitor.state != "running" {
            return Err("请先启用此监控后再立即检查".into());
        }
        let previous: Option<String> = c.query_row("SELECT id FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1", [&monitor.id], |r|r.get(0)).ok();
        let res = fm::process(&mut c, &monitor, &s.cancel);
        if let Err(ref error) = res {
            let _ = fm::record(&c, &monitor, "error", error, 0, None);
        }
        if let Ok((id, status)) = c.query_row("SELECT id,json_extract(payload,'$.status') FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1", [&monitor.id], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))) {
            if previous.as_ref()!=Some(&id) && ["completed","failed","cancelled","paused","error","executing"].contains(&status.as_str()) {
                emit_monitor_files_changed(&app, &c, &monitor, &id);
            }
        }
        let _ = app.emit("fileflow:queue-updated", ());
        res
    })
    .await
    .map_err(|e| e.to_string())?
}
