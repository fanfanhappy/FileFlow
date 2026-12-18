//! Docked preview bookmarks. Filesystem work remains in the existing authorized input pipeline.
use super::{
    bookmark_layout::{self, Placement, Screen},
    commands, desktop, input,
};
use fileflow::{core, organizer, settings};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tauri::{Emitter, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bookmark {
    pub id: String,
    #[serde(default)]
    pub short_name: String,
    #[serde(default = "standard_size")]
    pub size: String,
    #[serde(default)]
    pub monitor: Option<String>,
    pub profile_id: Option<String>,
    pub edge: String,
    pub color: String,
    pub position: u8,
    pub visible: bool,
    #[serde(default)]
    pub auto_execute: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preferences {
    visible: bool,
    profile_id: Option<String>,
    #[serde(default)]
    bookmarks: Vec<Bookmark>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChoice {
    id: String,
    name: String,
    enabled: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct BookmarkMode {
    auto_execute: bool,
    approval: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Feedback {
    profile_id: Option<String>,
    id: Option<String>,
    state: String,
    message: String,
    count: usize,
    preview_ids: Vec<String>,
    unread: bool,
    attention_count: usize,
    ready_count: usize,
    quick_summary: String,
    can_quick_execute: bool,
    can_undo: bool,
    done_batches: Vec<(String, String)>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkStatus {
    #[serde(flatten)]
    bookmark: Bookmark,
    expanded: bool,
    state: String,
    message: String,
    count: usize,
    request_id: Option<String>,
    unread: bool,
    attention_count: usize,
    ready_count: usize,
    quick_summary: String,
    can_quick_execute: bool,
    can_undo: bool,
    bounds: Option<Bounds>,
    effective_size: String,
    layout_note: String,
    actual_monitor: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    visible: bool,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    monitors: Vec<String>,
    visible: bool,
    profile_id: Option<String>,
    profiles: Vec<ProfileChoice>,
    state: String,
    message: String,
    count: usize,
    request_id: Option<String>,
    bookmark_id: String,
    bookmarks: Vec<BookmarkStatus>,
}
#[derive(Clone, Debug)]
struct DragContext {
    screen: Screen,
    edge: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PhysRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
impl PhysRect {
    fn contains(self, x: i32, y: i32, pad: i32) -> bool {
        x >= self.left - pad
            && x <= self.right + pad
            && y >= self.top - pad
            && y <= self.bottom + pad
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HitZones {
    handle: PhysRect,
    card: PhysRect,
}
pub struct Dropzone {
    changes: Mutex<()>,
    layout: Mutex<HashMap<String, Placement>>,
    hit_zones: Mutex<HashMap<String, HitZones>>,
    drag_ctx: Mutex<HashMap<String, DragContext>>,
    cached_screens: Mutex<Vec<Screen>>,
    cached_prefs: Mutex<Option<Preferences>>,
    preview: Mutex<Option<Vec<Bookmark>>>,
    dragging: AtomicBool,
    reflow_requested: AtomicBool,
    dpi_reflow_gen: std::sync::atomic::AtomicU64,
    fullscreen_hidden: AtomicBool,
    result_save: Mutex<()>,
    last: Mutex<HashMap<String, Feedback>>,
    expanded: Mutex<HashMap<String, bool>>,
}
pub fn is_bookmark(label: &str) -> bool {
    matches!(
        label,
        "dropzone" | "dropzone-2" | "dropzone-3" | "dropzone-4"
    )
}
fn label(id: &str) -> String {
    if id == "1" {
        "dropzone".into()
    } else {
        format!("dropzone-{id}")
    }
}
fn id_for(label: &str) -> Result<String, String> {
    if !is_bookmark(label) {
        return Err("请从投递书签操作".into());
    }
    Ok(if label == "dropzone" {
        "1".into()
    } else {
        label.trim_start_matches("dropzone-").into()
    })
}
fn standard_size() -> String {
    "standard".into()
}
fn first(profile_id: Option<String>) -> Bookmark {
    Bookmark {
        id: "1".into(),
        profile_id,
        short_name: String::new(),
        size: standard_size(),
        monitor: None,
        edge: "right".into(),
        color: "blue".into(),
        position: 24,
        visible: true,
        auto_execute: false,
    }
}
fn profile_rules_hash(c: &rusqlite::Connection, profile_id: &str) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let profiles = organizer::profiles(c)?;
    let profile = profiles
        .iter()
        .find(|p| p.id == profile_id && p.enabled)
        .ok_or("绑定的方案不存在或已停用")?;
    let mut rules: Vec<_> = organizer::load_rules(c)?
        .into_iter()
        .filter(|r| r.settings.profile_id == profile_id)
        .collect();
    rules.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.id.cmp(&b.id)));
    let payload = serde_json::json!({
        "profileId": profile.id,
        "enabled": profile.enabled,
        "rules": rules,
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&payload).map_err(|e| e.to_string())?);
    Ok(format!("{:x}", hasher.finalize()))
}
fn load_modes(c: &rusqlite::Connection) -> Result<HashMap<String, BookmarkMode>, String> {
    use rusqlite::OptionalExtension;
    let modes: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='entry.bookmark-modes'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(text) = modes else {
        return Ok(HashMap::new());
    };
    if text.len() > 16384 {
        return Err("书签模式设置过大".into());
    }
    let parsed: HashMap<String, BookmarkMode> =
        serde_json::from_str(&text).map_err(|_| "书签模式设置无效")?;
    if parsed.len() > 4
        || parsed
            .keys()
            .any(|id| !matches!(id.as_str(), "1" | "2" | "3" | "4"))
    {
        return Err("书签模式设置无效".into());
    }
    Ok(parsed)
}
fn validate(items: &[Bookmark]) -> Result<(), String> {
    if items.is_empty() || items.len() > 4 {
        return Err("请保留1至4个投递书签".into());
    }
    let mut seen = std::collections::HashSet::new();
    let mut profiles = std::collections::HashSet::new();
    for b in items {
        if let Some(profile) = &b.profile_id {
            if !profiles.insert(profile) {
                return Err("同一方案只能绑定一个书签，请编辑已有书签".into());
            }
        }
        if b.short_name.chars().count() > 2
            || b.short_name.trim() != b.short_name
            || b.monitor.as_ref().is_some_and(|m| m.len() > 256)
        {
            return Err("简称最多两个字，显示器标识无效".into());
        }
        if !matches!(b.id.as_str(), "1" | "2" | "3" | "4")
            || !seen.insert(&b.id)
            || !matches!(b.edge.as_str(), "left" | "right" | "top")
            || !matches!(b.color.as_str(), "blue" | "mint" | "amber" | "violet")
            || bookmark_layout::parse_size_scale(&b.size).is_none()
            || !(8..=92).contains(&b.position)
        {
            return Err("书签编号、尺寸、停靠边、颜色或位置无效".into());
        }
    }
    Ok(())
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
    let mut p: Preferences = if let Some(text) = text {
        serde_json::from_str(&text).map_err(|_| "投递书签设置无效，请检查配置备份".to_string())?
    } else {
        Preferences {
            visible: false,
            profile_id: Some(settings::get(c)?.values.default_profile_id),
            bookmarks: vec![],
        }
    };
    // Preserve the legacy scheme and visibility without silently choosing a different scheme.
    if p.bookmarks.is_empty() {
        p.bookmarks.push(first(p.profile_id.clone()));
    }
    let sizes: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='entry.bookmark-sizes'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(text) = sizes {
        if text.len() > 4096 {
            return Err("书签尺寸设置过大".into());
        }
        let sizes: HashMap<String, String> =
            serde_json::from_str(&text).map_err(|_| "书签尺寸设置无效")?;
        if sizes.len() > 4
            || sizes.iter().any(|(id, size)| {
                !matches!(id.as_str(), "1" | "2" | "3" | "4")
                    || bookmark_layout::parse_size_scale(size).is_none()
            })
        {
            return Err("书签尺寸设置无效".into());
        }
        for b in &mut p.bookmarks {
            if let Some(size) = sizes.get(&b.id) {
                b.size = size.clone();
            }
        }
    }
    let modes = load_modes(c)?;
    for b in &mut p.bookmarks {
        if let Some(m) = modes.get(&b.id) {
            b.auto_execute = m.auto_execute;
        }
    }
    validate(&p.bookmarks)?;
    Ok(p)
}
fn store(c: &rusqlite::Connection, p: &mut Preferences) -> Result<(), String> {
    p.profile_id = p.bookmarks.first().and_then(|b| b.profile_id.clone());
    let sizes: HashMap<_, _> = p.bookmarks.iter().map(|b| (&b.id, &b.size)).collect();
    let existing_modes = load_modes(c).unwrap_or_default();
    let mut modes: HashMap<String, BookmarkMode> = HashMap::new();
    for b in &p.bookmarks {
        if b.auto_execute {
            let approval = b
                .profile_id
                .as_deref()
                .and_then(|pid| profile_rules_hash(c, pid).ok())
                .or_else(|| existing_modes.get(&b.id).map(|m| m.approval.clone()))
                .unwrap_or_default();
            modes.insert(
                b.id.clone(),
                BookmarkMode {
                    auto_execute: true,
                    approval,
                },
            );
        }
    }
    let mut legacy = serde_json::to_value(&*p).map_err(|e| e.to_string())?;
    for b in legacy["bookmarks"].as_array_mut().ok_or("书签设置无效")? {
        let obj = b.as_object_mut().ok_or("书签设置无效")?;
        obj.remove("size");
        obj.remove("autoExecute");
    }
    // Older released binaries deny unknown bookmark fields. Keep their payload readable.
    let tx = c.unchecked_transaction().map_err(|e| e.to_string())?;
    for (key, value) in [
        (
            "entry.dropzone",
            serde_json::to_string(&legacy).map_err(|e| e.to_string())?,
        ),
        (
            "entry.bookmark-sizes",
            serde_json::to_string(&sizes).map_err(|e| e.to_string())?,
        ),
        (
            "entry.bookmark-modes",
            serde_json::to_string(&modes).map_err(|e| e.to_string())?,
        ),
    ] {
        tx.execute("INSERT INTO settings VALUES(?1,?2,?3,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",rusqlite::params![key,value,core::now()]).map_err(|e|e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}
fn load_results(c: &rusqlite::Connection) -> Result<HashMap<String, Feedback>, String> {
    use rusqlite::OptionalExtension;
    let value: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='entry.bookmark-results'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(value) = value else {
        return Ok(HashMap::new());
    };
    if value.len() > 100_000 {
        return Err("书签结果记录过大".into());
    }
    let mut results: HashMap<String, Feedback> =
        serde_json::from_str(&value).map_err(|e| e.to_string())?;
    if results.len() > 4 {
        return Err("书签结果数量无效".into());
    }
    let p = preferences(c)?;
    results.retain(|id, f| {
        p.bookmarks
            .iter()
            .any(|b| &b.id == id && b.profile_id == f.profile_id)
            && matches!(f.state.as_str(), "ready" | "done" | "error" | "cancelled")
    });
    Ok(results)
}
fn save_results(app: &tauri::AppHandle) {
    let save = || -> Result<(), String> {
        let d = app.state::<Dropzone>();
        let _saving = d.result_save.lock().map_err(|e| e.to_string())?;
        let mut results = d.last.lock().map_err(|e| e.to_string())?.clone();
        results.retain(|_, f| matches!(f.state.as_str(), "ready" | "done" | "error" | "cancelled"));
        let text = serde_json::to_string(&results).map_err(|e| e.to_string())?;
        let c = commands::open_db(app)?;
        c.execute("INSERT INTO settings VALUES('entry.bookmark-results',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",rusqlite::params![text,core::now()]).map_err(|e|e.to_string())?;
        Ok(())
    };
    if let Err(e) = save() {
        let _ = app.emit(
            "fileflow:input-error",
            format!("书签结果未能保存，预览仍可从待确认任务查看：{e}"),
        );
    }
}
// Reflow neighbouring bookmarks during expansion so no window covers another target.
fn screens(app: &tauri::AppHandle) -> Result<Vec<Screen>, String> {
    let main = app.get_webview_window("main").ok_or("主窗口不可用")?;
    let primary = main
        .primary_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("未找到主显示器")?;
    let monitors = main.available_monitors().map_err(|e| e.to_string())?;
    Ok(monitors
        .iter()
        .map(|m| {
            let a = m.work_area();
            Screen {
                id: m
                    .name()
                    .cloned()
                    .unwrap_or_else(|| format!("屏幕@{},{}", m.position().x, m.position().y)),
                x: a.position.x,
                y: a.position.y,
                width: a.size.width,
                height: a.size.height,
                scale: m.scale_factor(),
                primary: m.position() == primary.position() && m.name() == primary.name(),
            }
        })
        .collect())
}
fn apply_window_bounds(w: &tauri::WebviewWindow, r: &Placement) -> Result<(), String> {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE,
        };
        // Two-stage physical placement: when crossing a 4K <-> 1K DPI boundary, Windows sends
        // WM_DPICHANGED during the first SetWindowPos and overrides the rect; checking GetWindowRect
        // and applying a second SetWindowPos locks the exact physical target coordinates.
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                r.x,
                r.y,
                r.width as i32,
                r.height as i32,
                SWP_NOACTIVATE,
            )
        };
        if ok.is_ok() {
            let mut actual = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut actual) }.is_ok() {
                let actual_w = actual.right - actual.left;
                let actual_h = actual.bottom - actual.top;
                if actual.left != r.x
                    || actual.top != r.y
                    || actual_w != r.width as i32
                    || actual_h != r.height as i32
                {
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            r.x,
                            r.y,
                            r.width as i32,
                            r.height as i32,
                            SWP_NOACTIVATE,
                        )
                    };
                    restore_dwm_transparency(hwnd);
                }
            }
            return Ok(());
        }
    }
    w.set_position(tauri::PhysicalPosition::new(r.x, r.y))
        .map_err(|e| e.to_string())?;
    w.set_size(tauri::PhysicalSize::new(r.width, r.height))
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn apply_window_pos_only(w: &tauri::WebviewWindow, x: i32, y: i32) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        };
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        return;
    }
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}
#[cfg(windows)]
fn orig_wndprocs() -> &'static Mutex<HashMap<isize, isize>> {
    static MAP: std::sync::OnceLock<Mutex<HashMap<isize, isize>>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}
#[cfg(windows)]
unsafe extern "system" fn bookmark_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GWL_STYLE, STYLESTRUCT, WM_NCACTIVATE, WM_NCCALCSIZE,
        WM_NCDESTROY, WM_NCPAINT, WM_STYLECHANGING, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    let key = hwnd.0 as isize;
    match msg {
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        WM_NCPAINT => return LRESULT(0),
        WM_NCACTIVATE => return LRESULT(1),
        WM_STYLECHANGING if wparam.0 as i32 == GWL_STYLE.0 && lparam.0 != 0 => {
            let ss = &mut *(lparam.0 as *mut STYLESTRUCT);
            let strip = WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0
                | WS_SYSMENU.0
                | WS_BORDER.0
                | WS_DLGFRAME.0;
            ss.styleNew = (ss.styleNew & !strip) | WS_POPUP.0;
        }
        _ => {}
    }
    let orig = if msg == WM_NCDESTROY {
        orig_wndprocs().lock().ok().and_then(|mut m| m.remove(&key))
    } else {
        orig_wndprocs()
            .lock()
            .ok()
            .and_then(|m| m.get(&key).copied())
    };
    if let Some(prev) = orig {
        let proc: unsafe extern "system" fn(
            windows::Win32::Foundation::HWND,
            u32,
            windows::Win32::Foundation::WPARAM,
            windows::Win32::Foundation::LPARAM,
        ) -> LRESULT = std::mem::transmute(prev);
        CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
#[cfg(windows)]
fn install_bookmark_subclass(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_WNDPROC};
    let key = hwnd.0 as isize;
    let Ok(mut map) = orig_wndprocs().lock() else {
        return;
    };
    if map.contains_key(&key) {
        return;
    }
    let prev =
        unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, bookmark_wndproc as *const () as isize) };
    if prev != 0 && prev != bookmark_wndproc as *const () as isize {
        map.insert(key, prev);
    }
}
#[cfg(windows)]
fn strip_window_frame_styles(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME,
    };
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let strip = WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_SYSMENU.0
            | WS_BORDER.0
            | WS_DLGFRAME.0;
        let clean = (style & !strip) | WS_POPUP.0;
        if clean != style {
            let _ = SetWindowLongW(hwnd, GWL_STYLE, clean as i32);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let desired_ex = ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        if desired_ex != ex {
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, desired_ex as i32);
        }
    }
}
#[cfg(windows)]
fn set_click_through(hwnd: windows::Win32::Foundation::HWND, ignore: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let bits = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
        let next = if ignore { ex | bits } else { ex & !bits };
        if next != ex {
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
        }
    }
}
#[cfg(windows)]
fn restore_dwm_transparency(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWM_BB_BLURREGION, DWM_BB_ENABLE,
        DWM_BLURBEHIND, DWM_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
    unsafe {
        let region = CreateRectRgn(0, 0, -1, -1);
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        if !region.is_invalid() {
            let _ = DeleteObject(region.into());
        }
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&no_border as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let no_round: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&no_round as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}
fn show_window_noactivate(w: &tauri::WebviewWindow) -> Result<(), String> {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        restore_dwm_transparency(hwnd);
        return Ok(());
    }
    w.show().map_err(|e| e.to_string())
}
const BASE_CARD_W: f64 = 236.0;
const BASE_CARD_H: f64 = 126.0;
const BASE_HANDLE_THIN: f64 = 34.0;
const MAX_SCALE: f64 = 1.40;
const CANVAS_PAD_INNER: f64 = 18.0;
const CANVAS_PAD_SIDE: f64 = 16.0;

type CanvasLayoutPlan = (HashMap<String, Placement>, HashMap<String, HitZones>);
type EdgeGroupItem = (String, Placement, f64, Screen);

fn hit_zones_for(placement: &Placement, edge: &str, scale: f64, dpi: f64) -> HitZones {
    let vis_w = (BASE_CARD_W * scale * dpi).round() as i32;
    let vis_h = (BASE_CARD_H * scale * dpi).round() as i32;
    let vis_thin = (BASE_HANDLE_THIN * scale * dpi).round() as i32;
    let cw = placement.width as i32;
    let ch = placement.height as i32;
    match edge {
        "top" => {
            let cx_left = placement.x + (cw - vis_w) / 2;
            let top = placement.y;
            HitZones {
                handle: PhysRect {
                    left: cx_left,
                    top,
                    right: cx_left + vis_w,
                    bottom: top + vis_thin,
                },
                card: PhysRect {
                    left: cx_left,
                    top,
                    right: cx_left + vis_w,
                    bottom: top + vis_h,
                },
            }
        }
        "left" => {
            let cy_top = placement.y + (ch - vis_h) / 2;
            let left = placement.x;
            HitZones {
                handle: PhysRect {
                    left,
                    top: cy_top,
                    right: left + vis_thin,
                    bottom: cy_top + vis_h,
                },
                card: PhysRect {
                    left,
                    top: cy_top,
                    right: left + vis_w,
                    bottom: cy_top + vis_h,
                },
            }
        }
        _ => {
            let cy_top = placement.y + (ch - vis_h) / 2;
            let right = placement.x + cw;
            HitZones {
                handle: PhysRect {
                    left: right - vis_thin,
                    top: cy_top,
                    right,
                    bottom: cy_top + vis_h,
                },
                card: PhysRect {
                    left: right - vis_w,
                    top: cy_top,
                    right,
                    bottom: cy_top + vis_h,
                },
            }
        }
    }
}

fn compute_canvas_layouts(
    active: &[Bookmark],
    screen_list: &[Screen],
) -> Result<CanvasLayoutPlan, String> {
    if screen_list.is_empty() || !active.iter().any(|b| b.visible) {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let base = bookmark_layout::plan(active, screen_list, &HashMap::new())?;
    let mut canvas_map: HashMap<String, Placement> = HashMap::new();
    let mut zones_map: HashMap<String, HitZones> = HashMap::new();

    let mut groups: HashMap<(String, String), Vec<EdgeGroupItem>> = HashMap::new();
    for (id, r) in base {
        let Some(b) = active.iter().find(|item| item.id == id) else {
            continue;
        };
        let Some(screen) = screen_list.iter().find(|s| s.id == r.monitor) else {
            continue;
        };
        let scale_factor = if r.compact {
            0.85
        } else {
            bookmark_layout::parse_size_scale(&b.size).unwrap_or(1.0)
        };
        groups
            .entry((r.monitor.clone(), b.edge.clone()))
            .or_default()
            .push((id, r, scale_factor, screen.clone()));
    }

    let max_card_w = (BASE_CARD_W * MAX_SCALE).ceil();
    let max_card_h = (BASE_CARD_H * MAX_SCALE).ceil();

    for ((_monitor, edge), mut items) in groups {
        if edge == "top" {
            items.sort_by_key(|(id, r, _, _)| (r.x, id.clone()));
        } else {
            items.sort_by_key(|(id, r, _, _)| (r.y, id.clone()));
        }

        let mut prev_vis_end: Option<i32> = None;
        // (id, placement, vis_offset_in_canvas, vis_extent_phys, scale, dpi)
        let mut placed: Vec<(String, Placement, i32, i32, f64, f64)> = Vec::new();
        for (id, r, s, screen) in items {
            let dpi = screen.scale.max(1.0);
            let gap_phys = (8.0 * dpi).round() as i32;

            if edge == "top" {
                let canvas_w_log = max_card_w + CANVAS_PAD_SIDE * 2.0;
                let canvas_h_log = max_card_h + CANVAS_PAD_INNER;
                let canvas_w = (canvas_w_log * dpi).round() as u32;
                let canvas_h = (canvas_h_log * dpi).round() as u32;
                let vis_w_phys = (BASE_CARD_W * s * dpi).round() as i32;
                let vis_offset = (canvas_w as i32 - vis_w_phys) / 2;

                let anchor_center_x = r.x + r.width as i32 / 2;
                let mut cx = anchor_center_x - canvas_w as i32 / 2;
                if let Some(prev_end) = prev_vis_end {
                    let min_cx = prev_end + gap_phys - vis_offset;
                    if cx < min_cx {
                        cx = min_cx;
                    }
                }
                let min_x = screen.x - vis_offset;
                let max_x = screen.x + screen.width as i32 - vis_offset - vis_w_phys;
                cx = cx.clamp(min_x, max_x.max(min_x));
                prev_vis_end = Some(cx + vis_offset + vis_w_phys);

                let placement = Placement {
                    x: cx,
                    y: screen.y,
                    width: canvas_w,
                    height: canvas_h,
                    ..r
                };
                placed.push((id, placement, vis_offset, vis_w_phys, s, dpi));
            } else {
                let canvas_w_log = max_card_w + CANVAS_PAD_INNER;
                let canvas_h_log = max_card_h + CANVAS_PAD_SIDE * 2.0;
                let canvas_w = (canvas_w_log * dpi).round() as u32;
                let canvas_h = (canvas_h_log * dpi).round() as u32;
                let vis_h_phys = (BASE_CARD_H * s * dpi).round() as i32;
                let vis_offset = (canvas_h as i32 - vis_h_phys) / 2;

                let anchor_center_y = r.y + r.height as i32 / 2;
                let mut cy = anchor_center_y - canvas_h as i32 / 2;
                if let Some(prev_end) = prev_vis_end {
                    let min_cy = prev_end + gap_phys - vis_offset;
                    if cy < min_cy {
                        cy = min_cy;
                    }
                }
                let min_y = screen.y - vis_offset + (8.0 * dpi).round() as i32;
                let max_y = screen.y + screen.height as i32
                    - vis_offset
                    - vis_h_phys
                    - (8.0 * dpi).round() as i32;
                cy = cy.clamp(min_y, max_y.max(min_y));
                prev_vis_end = Some(cy + vis_offset + vis_h_phys);

                let cx = if edge == "left" {
                    screen.x
                } else {
                    screen.x + screen.width as i32 - canvas_w as i32
                };
                let placement = Placement {
                    x: cx,
                    y: cy,
                    width: canvas_w,
                    height: canvas_h,
                    ..r
                };
                placed.push((id, placement, vis_offset, vis_h_phys, s, dpi));
            }
        }

        if placed.len() > 1 {
            for i in (0..placed.len() - 1).rev() {
                let next_vis_start = if edge == "top" {
                    placed[i + 1].1.x + placed[i + 1].2
                } else {
                    placed[i + 1].1.y + placed[i + 1].2
                };
                let dpi = placed[i].5;
                let gap_phys = (8.0 * dpi).round() as i32;
                let curr_vis_end = if edge == "top" {
                    placed[i].1.x + placed[i].2 + placed[i].3
                } else {
                    placed[i].1.y + placed[i].2 + placed[i].3
                };
                if curr_vis_end + gap_phys > next_vis_start {
                    let shift = curr_vis_end + gap_phys - next_vis_start;
                    if let Some(screen) = screen_list.iter().find(|s| s.id == placed[i].1.monitor) {
                        if edge == "top" {
                            let min_x = screen.x - placed[i].2;
                            placed[i].1.x = (placed[i].1.x - shift).max(min_x);
                        } else {
                            let min_y = screen.y - placed[i].2 + (8.0 * dpi).round() as i32;
                            placed[i].1.y = (placed[i].1.y - shift).max(min_y);
                        }
                    }
                }
            }
        }

        for (id, placement, _, _, s, dpi) in placed {
            let hz = hit_zones_for(&placement, &edge, s, dpi);
            canvas_map.insert(id.clone(), placement);
            zones_map.insert(id, hz);
        }
    }

    Ok((canvas_map, zones_map))
}
fn reflow_with_screens(
    app: &tauri::AppHandle,
    p: &Preferences,
    _expansion: &HashMap<String, bool>,
    screen_list: &[Screen],
) -> Result<(), String> {
    let active = if p.visible {
        p.bookmarks.clone()
    } else {
        vec![]
    };
    let (layout, zones) = compute_canvas_layouts(&active, screen_list)?;
    let mut new_drag_ctx = HashMap::new();
    for (id, r) in &layout {
        if let Some(b) = active.iter().find(|b| &b.id == id) {
            if let Some(screen) = screen_list.iter().find(|s| s.id == r.monitor) {
                new_drag_ctx.insert(
                    id.clone(),
                    DragContext {
                        screen: screen.clone(),
                        edge: b.edge.clone(),
                    },
                );
                if let Some(w) = app.get_webview_window(&label(id)) {
                    apply_window_bounds(&w, r)?;
                }
            }
        }
    }
    let d = app.state::<Dropzone>();
    *d.layout.lock().map_err(|e| e.to_string())? = layout;
    *d.hit_zones.lock().map_err(|e| e.to_string())? = zones;
    *d.drag_ctx.lock().map_err(|e| e.to_string())? = new_drag_ctx;
    Ok(())
}
fn reflow(
    app: &tauri::AppHandle,
    p: &Preferences,
    expansion: &HashMap<String, bool>,
) -> Result<(), String> {
    let screen_list = if p.visible && p.bookmarks.iter().any(|b| b.visible) {
        screens(app)?
    } else {
        vec![]
    };
    reflow_with_screens(app, p, expansion, &screen_list)?;
    let d = app.state::<Dropzone>();
    if !screen_list.is_empty() {
        *d.cached_screens.lock().map_err(|e| e.to_string())? = screen_list;
    }
    *d.cached_prefs.lock().map_err(|e| e.to_string())? = Some(p.clone());
    Ok(())
}
fn sync(app: &tauri::AppHandle, p: &Preferences) -> Result<(), String> {
    let d = app.state::<Dropzone>();
    let expansion = d.expanded.lock().map_err(|e| e.to_string())?.clone();
    // Compute and apply the entire layout only after creating all required windows.
    for id in ["1", "2", "3", "4"] {
        let item = p.bookmarks.iter().find(|b| b.id == id);
        let show = p.visible && item.is_some_and(|b| b.visible);
        if item.is_none() {
            if let Some(w) = app.get_webview_window(&label(id)) {
                w.destroy().map_err(|e| e.to_string())?;
            }
            d.last.lock().map_err(|e| e.to_string())?.remove(id);
            d.expanded.lock().map_err(|e| e.to_string())?.remove(id);
            continue;
        }
        if show && app.get_webview_window(&label(id)).is_none() {
            tauri::WebviewWindowBuilder::new(
                app,
                label(id),
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("")
            .initialization_script(
                "Object.defineProperty(window,'__FILEFLOW_SURFACE__',{value:'dropzone'});Object.defineProperty(window,'__FILEFLOW_DROPZONE_CANVAS__',{value:'fixed'});",
            )
            .resizable(false)
            .decorations(false)
            .focused(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .transparent(true)
            .visible(false)
            .inner_size(349., 209.)
            .build()
            .map_err(|e| format!("无法打开投递书签：{e}"))?;
            if let Some(w) = app.get_webview_window(&label(id)) {
                #[cfg(windows)]
                if let Ok(hwnd) = w.hwnd() {
                    install_bookmark_subclass(hwnd);
                    strip_window_frame_styles(hwnd);
                    restore_dwm_transparency(hwnd);
                    set_click_through(hwnd, true);
                }
            }
            let handle = app.clone();
            let bm_id = id.to_string();
            app.get_webview_window(&label(id))
                .unwrap()
                .on_window_event(move |event| match event {
                    tauri::WindowEvent::ScaleFactorChanged { .. } => {
                        let d = handle.state::<Dropzone>();
                        if d.dragging.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(mut cached) = d.cached_screens.lock() {
                            cached.clear();
                        }
                        let gen = d.dpi_reflow_gen.fetch_add(1, Ordering::SeqCst) + 1;
                        let h = handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(45));
                            let state = h.state::<Dropzone>();
                            if state.dpi_reflow_gen.load(Ordering::SeqCst) != gen
                                || state.dragging.load(Ordering::SeqCst)
                            {
                                return;
                            }
                            let _ = restore(&h);
                            let _ = h.emit("fileflow:dropzone-changed", ());
                        });
                    }
                    tauri::WindowEvent::DragDrop(ev) => match ev {
                        tauri::DragDropEvent::Enter { .. } | tauri::DragDropEvent::Over { .. } => {
                            let h = handle.clone();
                            let bid = bm_id.clone();
                            let should_expand = h
                                .state::<Dropzone>()
                                .expanded
                                .lock()
                                .ok()
                                .map(|mut g| {
                                    let already = g.get(&bid).copied().unwrap_or(false);
                                    if !already {
                                        g.insert(bid.clone(), true);
                                    }
                                    !already
                                })
                                .unwrap_or(false);
                            if should_expand {
                                #[cfg(windows)]
                                if let Some(w) = h.get_webview_window(&label(&bid)) {
                                    if let Ok(hwnd) = w.hwnd() {
                                        set_click_through(hwnd, false);
                                    }
                                }
                                tauri::async_runtime::spawn(async move {
                                    if let Some(w) = h.get_webview_window(&label(&bid)) {
                                        let _ = dropzone_expand(true, w, h.clone()).await;
                                        let _ =
                                            h.emit_to(label(&bid), "fileflow:dropzone-changed", ());
                                    }
                                });
                            }
                        }
                        tauri::DragDropEvent::Drop { paths, .. } if !paths.is_empty() => {
                            let h = handle.clone();
                            let bid = bm_id.clone();
                            let dropped = paths.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(w) = h.get_webview_window(&label(&bid)) {
                                    let _ = dropzone_submit(dropped, w, h).await;
                                }
                            });
                        }
                        _ => {}
                    },
                    _ => {}
                });
        }
        if let Some(w) = app.get_webview_window(&label(id)) {
            if !show {
                w.hide().map_err(|e| e.to_string())?;
            }
        }
    }
    if let Err(error) = reflow(app, p, &expansion) {
        if expansion.values().any(|&value| value) {
            reflow(app, p, &HashMap::new())?;
            d.expanded.lock().map_err(|e| e.to_string())?.clear();
            for placement in d.layout.lock().map_err(|e| e.to_string())?.values_mut() {
                if !placement.note.is_empty() {
                    placement.note.push('；');
                }
                placement.note.push_str("屏幕空间变化，展开面板已收起");
            }
        } else {
            return Err(error);
        }
    }
    for b in p.bookmarks.iter().filter(|b| p.visible && b.visible) {
        if let Some(w) = app.get_webview_window(&label(&b.id)) {
            show_window_noactivate(&w)?;
        }
    }
    Ok(())
}
fn apply(
    app: &tauri::AppHandle,
    c: &rusqlite::Connection,
    p: &mut Preferences,
) -> Result<(), String> {
    let previous = preferences(c)?;
    app.state::<Dropzone>()
        .expanded
        .lock()
        .map_err(|e| e.to_string())?
        .clear();
    if let Err(error) = sync(app, p).and_then(|_| store(c, p)) {
        let _ = sync(app, &previous);
        return Err(error);
    }
    let d = app.state::<Dropzone>();
    d.last.lock().map_err(|e| e.to_string())?.retain(|id, f| {
        p.bookmarks
            .iter()
            .any(|b| &b.id == id && b.profile_id == f.profile_id)
    });
    Ok(())
}
fn check_running(app: &tauri::AppHandle) -> Result<(), String> {
    if app
        .state::<desktop::Desktop>()
        .quitting
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        Err("正在退出，请稍后重新打开FileFlow再投递".into())
    } else {
        Ok(())
    }
}
fn is_fullscreen_active() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{
            SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
            QUNS_RUNNING_D3D_FULL_SCREEN,
        };
        if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
            return matches!(
                state,
                QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
            );
        }
    }
    false
}
#[cfg(windows)]
fn cursor_position() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        Some((pt.x, pt.y))
    } else {
        None
    }
}
#[cfg(not(windows))]
fn cursor_position() -> Option<(i32, i32)> {
    None
}
#[cfg(windows)]
fn left_mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 }
}
#[cfg(not(windows))]
fn left_mouse_down() -> bool {
    false
}
pub fn start(app: &tauri::AppHandle) {
    app.manage(Dropzone {
        changes: Mutex::new(()),
        layout: Mutex::new(HashMap::new()),
        hit_zones: Mutex::new(HashMap::new()),
        drag_ctx: Mutex::new(HashMap::new()),
        cached_screens: Mutex::new(vec![]),
        cached_prefs: Mutex::new(None),
        preview: Mutex::new(None),
        dragging: AtomicBool::new(false),
        reflow_requested: AtomicBool::new(false),
        dpi_reflow_gen: std::sync::atomic::AtomicU64::new(0),
        fullscreen_hidden: AtomicBool::new(false),
        result_save: Mutex::new(()),
        last: Mutex::new(
            commands::open_db(app)
                .and_then(|c| load_results(&c))
                .unwrap_or_default(),
        ),
        expanded: Mutex::new(HashMap::new()),
    });
    // Ultra-lightweight 20ms cursor-proximity click-through controller (replaces GDI SetWindowRgn).
    #[cfg(windows)]
    {
        let hit_app = app.clone();
        std::thread::spawn(move || {
            let mut last_ignored: HashMap<String, bool> = HashMap::new();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(20));
                if check_running(&hit_app).is_err() {
                    break;
                }
                let d = hit_app.state::<Dropzone>();
                if d.dragging.load(Ordering::SeqCst) || d.fullscreen_hidden.load(Ordering::SeqCst) {
                    continue;
                }
                let zones = match d.hit_zones.lock() {
                    Ok(g) if !g.is_empty() => g.clone(),
                    _ => continue,
                };
                let Some((cx, cy)) = cursor_position() else {
                    continue;
                };
                let exp = d.expanded.lock().map(|g| g.clone()).unwrap_or_default();
                let dragging_file = left_mouse_down();
                for (id, hz) in &zones {
                    let Some(w) = hit_app.get_webview_window(&label(id)) else {
                        continue;
                    };
                    let is_expanded = exp.get(id).copied().unwrap_or(false);
                    let pad = if is_expanded {
                        6
                    } else if dragging_file {
                        14
                    } else {
                        4
                    };
                    let rect = if is_expanded { hz.card } else { hz.handle };
                    let should_ignore = !rect.contains(cx, cy, pad);
                    if last_ignored.get(id).copied() != Some(should_ignore) {
                        if let Ok(hwnd) = w.hwnd() {
                            set_click_through(hwnd, should_ignore);
                        }
                        last_ignored.insert(id.clone(), should_ignore);
                    }
                }
            }
        });
    }
    let watcher = app.clone();
    std::thread::spawn(move || {
        let mut previous = String::new();
        let mut last_error = String::new();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if check_running(&watcher).is_err() {
                break;
            }
            let d = watcher.state::<Dropzone>();
            let any_visible = ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"]
                .iter()
                .any(|l| {
                    watcher
                        .get_webview_window(l)
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false)
                });
            let fs_hidden = d.fullscreen_hidden.load(Ordering::SeqCst);
            if !any_visible && !fs_hidden && !d.reflow_requested.load(Ordering::SeqCst) {
                continue;
            }
            if is_fullscreen_active() {
                if any_visible && !fs_hidden {
                    for l in ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"] {
                        if let Some(w) = watcher.get_webview_window(l) {
                            let _ = w.hide();
                        }
                    }
                    d.fullscreen_hidden.store(true, Ordering::SeqCst);
                }
                continue;
            } else if fs_hidden {
                d.fullscreen_hidden.store(false, Ordering::SeqCst);
                let _ = restore(&watcher);
                continue;
            }
            let Ok(current) = screens(&watcher) else {
                continue;
            };
            let fingerprint = format!("{current:?}");
            let requested = d.reflow_requested.swap(false, Ordering::SeqCst);
            if previous != fingerprint || requested {
                if let Err(e) = restore(&watcher) {
                    if last_error != e {
                        let _ = watcher.emit("fileflow:input-error", &e);
                        last_error = e;
                    }
                    d.reflow_requested.store(true, Ordering::SeqCst);
                } else {
                    previous = fingerprint;
                    last_error.clear();
                }
                let _ = watcher.emit("fileflow:dropzone-changed", ());
            }
        }
    });
    if commands::open_db(app)
        .and_then(|c| preferences(&c))
        .is_ok_and(|p| p.visible)
    {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = restore(&app) {
                let _ = app.emit("fileflow:input-error", e);
            }
        });
    }
}
fn restore(app: &tauri::AppHandle) -> Result<(), String> {
    let d = app.state::<Dropzone>();
    let _guard = d.changes.lock().map_err(|e| e.to_string())?;
    check_running(app)?;
    let c = commands::open_db(app)?;
    sync(app, &preferences(&c)?)
}
pub async fn set_visibility(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let c = commands::open_db(&a)?;
        let mut p = preferences(&c)?;
        p.visible = visible;
        if visible && !p.bookmarks.iter().any(|b| b.visible) {
            for b in &mut p.bookmarks {
                b.visible = true;
            }
        }
        d.fullscreen_hidden.store(false, Ordering::SeqCst);
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}
fn status(app: &tauri::AppHandle, id: &str) -> Result<Status, String> {
    status_for(app, id, false)
}
fn status_for(app: &tauri::AppHandle, id: &str, use_preview: bool) -> Result<Status, String> {
    let c = commands::open_db(app)?;
    let mut p = preferences(&c)?;
    let d = app.state::<Dropzone>();
    if use_preview {
        if let Ok(guard) = d.preview.lock() {
            if let Some(items) = guard.as_ref() {
                p.bookmarks = items.clone();
            }
        }
    }
    let profiles = organizer::profiles(&c)?
        .into_iter()
        .map(|p| ProfileChoice {
            id: p.id,
            name: p.name,
            enabled: p.enabled,
        })
        .collect();
    let last = d.last.lock().map_err(|e| e.to_string())?.clone();
    let expanded = d.expanded.lock().map_err(|e| e.to_string())?.clone();
    let layout = d.layout.lock().map_err(|e| e.to_string())?.clone();
    let bookmarks: Vec<_> = p
        .bookmarks
        .iter()
        .map(|b| {
            let f = last.get(&b.id).cloned().unwrap_or_default();
            BookmarkStatus {
                bookmark: b.clone(),
                effective_size: if layout.get(&b.id).is_some_and(|r| r.compact) {
                    "compact"
                } else {
                    b.size.as_str()
                }
                .into(),
                layout_note: layout
                    .get(&b.id)
                    .map(|r| r.note.clone())
                    .unwrap_or_default(),
                actual_monitor: layout.get(&b.id).map(|r| r.monitor.clone()),
                expanded: *expanded.get(&b.id).unwrap_or(&false),
                state: if f.state.is_empty() {
                    "idle".into()
                } else {
                    f.state
                },
                message: if f.message.is_empty() {
                    "拖入文件，先生成预览".into()
                } else {
                    f.message
                },
                count: f.count,
                request_id: f.id,
                unread: f.unread,
                attention_count: f.attention_count,
                ready_count: f.ready_count,
                quick_summary: f.quick_summary,
                can_quick_execute: f.can_quick_execute,
                can_undo: f.can_undo,
                bounds: app.get_webview_window(&label(&b.id)).and_then(|w| {
                    let pos = w.outer_position().ok()?;
                    let size = w.inner_size().ok()?;
                    Some(Bounds {
                        x: pos.x,
                        y: pos.y,
                        width: size.width,
                        height: size.height,
                        scale: w.scale_factor().ok()?,
                        visible: w.is_visible().ok()?,
                    })
                }),
            }
        })
        .collect();
    let selected = bookmarks
        .iter()
        .find(|b| b.bookmark.id == id)
        .or(bookmarks.first())
        .ok_or("未找到投递书签")?;
    Ok(Status {
        monitors: app
            .get_webview_window("main")
            .map(|w| {
                w.available_monitors()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|m| m.name().cloned())
                    .collect()
            })
            .unwrap_or_default(),
        visible: p.visible,
        profile_id: selected.bookmark.profile_id.clone(),
        profiles,
        state: selected.state.clone(),
        message: selected.message.clone(),
        count: selected.count,
        request_id: selected.request_id.clone(),
        bookmark_id: selected.bookmark.id.clone(),
        bookmarks,
    })
}
#[tauri::command]
pub fn dropzone_status(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let is_bm = is_bookmark(window.label());
    let id = if is_bm {
        id_for(window.label())?
    } else {
        "1".into()
    };
    status_for(&app, &id, is_bm)
}
#[tauri::command]
pub async fn dropzone_configure(
    visible: Option<bool>,
    profile_id: Option<String>,
    bookmarks: Option<Vec<Bookmark>>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    if window.label() != "main" {
        return Err("请在主窗口管理投递书签".into());
    }
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let c = commands::open_db(&a)?;
        let mut p = preferences(&c)?;
        let profiles = organizer::profiles(&c)?;
        let previous = p.bookmarks.clone();
        if let Some(items) = bookmarks {
            validate(&items)?;
            p.bookmarks = items;
        }
        if let Some(id) = profile_id {
            p.bookmarks[0].profile_id = Some(id);
        }
        validate(&p.bookmarks)?;
        for b in &p.bookmarks {
            // Existing unavailable bindings remain visible as unavailable; no fallback scheme.
            let unchanged = previous
                .iter()
                .any(|old| old.id == b.id && old.profile_id == b.profile_id);
            if !unchanged
                && !profiles
                    .iter()
                    .any(|p| Some(&p.id) == b.profile_id.as_ref() && p.enabled)
            {
                return Err("新建或更换书签时请选择已启用的整理方案".into());
            }
        }
        if let Some(v) = visible {
            p.visible = v;
            if v && !p.bookmarks.iter().any(|b| b.visible) {
                for b in &mut p.bookmarks {
                    b.visible = true;
                }
            }
        }
        {
            let last = d.last.lock().map_err(|e| e.to_string())?;
            for b in &p.bookmarks {
                if previous
                    .iter()
                    .any(|old| old.id == b.id && old.profile_id != b.profile_id)
                    && last
                        .get(&b.id)
                        .is_some_and(|f| matches!(f.state.as_str(), "authorization" | "processing"))
                {
                    return Err("请先完成此书签上次投递的检查，再更换方案".into());
                }
            }
        }
        if let Ok(mut pv) = d.preview.lock() {
            *pv = None;
        }
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    save_results(&app);
    status(&app, "1")
}
#[tauri::command]
pub async fn dropzone_expand(
    expanded: bool,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    check_running(&app)?;
    let d = app.state::<Dropzone>();
    if d.dragging.load(Ordering::SeqCst) {
        return status_for(&app, &id, true);
    }
    let previously_expanded = {
        let mut exp = d.expanded.lock().map_err(|e| e.to_string())?;
        let prev: Vec<String> = exp
            .iter()
            .filter(|(other_id, &val)| val && *other_id != &id)
            .map(|(other_id, _)| other_id.clone())
            .collect();
        if expanded {
            exp.clear();
        }
        exp.insert(id.clone(), expanded);
        prev
    };
    #[cfg(windows)]
    if expanded {
        if let Ok(hwnd) = window.hwnd() {
            set_click_through(hwnd, false);
        }
    }
    if expanded {
        for other_id in previously_expanded {
            let _ = app.emit_to(label(&other_id), "fileflow:dropzone-changed", ());
        }
    }
    status_for(&app, &id, true)
}
fn find_screen_for_point(screen_list: &[Screen], px: i32, py: i32) -> Option<&Screen> {
    if let Some(s) = screen_list.iter().find(|s| {
        px >= s.x && px <= s.x + s.width as i32 && py >= s.y && py <= s.y + s.height as i32
    }) {
        return Some(s);
    }
    screen_list.iter().min_by_key(|s| {
        let cx = px.clamp(s.x, s.x + s.width as i32);
        let cy = py.clamp(s.y, s.y + s.height as i32);
        let dx = i64::from(px - cx);
        let dy = i64::from(py - cy);
        dx * dx + dy * dy
    })
}
fn snap_edge_for_point(screen: &Screen, px: i32, py: i32) -> (&'static str, u8) {
    let w = f64::from(screen.width.max(1));
    let h = f64::from(screen.height.max(1));
    let d_left = f64::from((px - screen.x).max(0)) / w;
    let d_right = f64::from((screen.x + screen.width as i32 - px).max(0)) / w;
    let d_top = f64::from((py - screen.y).max(0)) / h;
    let edge = if d_top < 0.18 && d_top < d_left && d_top < d_right {
        "top"
    } else if d_left <= d_right {
        "left"
    } else {
        "right"
    };
    let ratio = if edge == "top" {
        f64::from(px - screen.x) / w
    } else {
        f64::from(py - screen.y) / h
    };
    (edge, (ratio * 100.0).round().clamp(8.0, 92.0) as u8)
}
#[tauri::command]
pub fn dropzone_start_drag(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let id = id_for(window.label())?;
    check_running(&app)?;
    let d = app.state::<Dropzone>();
    if d.dragging
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(());
    }
    let ctx = d
        .drag_ctx
        .lock()
        .map_err(|e| e.to_string())?
        .get(&id)
        .cloned();
    let Some(ctx) = ctx else {
        d.dragging.store(false, Ordering::SeqCst);
        return Ok(());
    };
    let Some((start_px, start_py)) = cursor_position() else {
        d.dragging.store(false, Ordering::SeqCst);
        return Ok(());
    };
    let Ok(win_pos) = window.outer_position() else {
        d.dragging.store(false, Ordering::SeqCst);
        return Ok(());
    };
    let Ok(win_size) = window.outer_size() else {
        d.dragging.store(false, Ordering::SeqCst);
        return Ok(());
    };
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        set_click_through(hwnd, false);
    }
    let all_screens = screens(&app).unwrap_or_else(|_| vec![ctx.screen.clone()]);
    let layout_snapshot = d.layout.lock().map(|g| g.clone()).unwrap_or_default();
    let sibling_offsets: Vec<(String, i32, i32)> = d
        .drag_ctx
        .lock()
        .map(|g| {
            g.iter()
                .filter(|(other_id, other_ctx)| {
                    *other_id != &id
                        && other_ctx.screen.id == ctx.screen.id
                        && other_ctx.edge == ctx.edge
                })
                .filter_map(|(other_id, _)| {
                    let r = layout_snapshot.get(other_id)?;
                    Some((other_id.clone(), r.x - win_pos.x, r.y - win_pos.y))
                })
                .collect()
        })
        .unwrap_or_default();

    let grab_x = start_px - win_pos.x;
    let grab_y = start_py - win_pos.y;
    let cw = win_size.width as i32;
    let ch = win_size.height as i32;
    let screen = ctx.screen;
    let edge = ctx.edge;
    let dpi = screen.scale.max(1.0);
    let detach_threshold = (72.0 * dpi).round() as i32;
    let app_handle = app.clone();
    let drag_win = window.clone();
    std::thread::spawn(move || {
        struct DragResetGuard(tauri::AppHandle);
        impl Drop for DragResetGuard {
            fn drop(&mut self) {
                self.0
                    .state::<Dropzone>()
                    .dragging
                    .store(false, Ordering::SeqCst);
            }
        }
        let _drag_guard = DragResetGuard(app_handle.clone());
        let max_x = (screen.x + screen.width as i32 - cw).max(screen.x);
        let max_y = (screen.y + screen.height as i32 - ch).max(screen.y);
        let mut last_x = win_pos.x;
        let mut last_y = win_pos.y;
        let mut last_px = start_px;
        let mut last_py = start_py;
        let mut detached = false;
        while left_mouse_down()
            && app_handle
                .state::<Dropzone>()
                .dragging
                .load(Ordering::SeqCst)
            && check_running(&app_handle).is_ok()
        {
            if let Some((px, py)) = cursor_position() {
                last_px = px;
                last_py = py;
                let on_start_screen = px >= screen.x
                    && px <= screen.x + screen.width as i32
                    && py >= screen.y
                    && py <= screen.y + screen.height as i32;
                let edge_dist = match edge.as_str() {
                    "top" => (py - screen.y).abs(),
                    "left" => (px - screen.x).abs(),
                    _ => (screen.x + screen.width as i32 - px).abs(),
                };
                if !on_start_screen || edge_dist >= detach_threshold {
                    detached = true;
                }
                let (nx, ny) = if detached {
                    (px - grab_x, py - grab_y)
                } else if edge == "top" {
                    let nx = (px - grab_x).clamp(screen.x, max_x);
                    (nx, screen.y)
                } else {
                    let ny = (py - grab_y).clamp(screen.y, max_y);
                    let nx = if edge == "left" { screen.x } else { max_x };
                    (nx, ny)
                };
                if nx != last_x || ny != last_y {
                    apply_window_pos_only(&drag_win, nx, ny);
                    if !detached {
                        for (sib_id, dx, dy) in &sibling_offsets {
                            if let Some(sw) = app_handle.get_webview_window(&label(sib_id)) {
                                apply_window_pos_only(&sw, nx + dx, ny + dy);
                            }
                        }
                    }
                    last_x = nx;
                    last_y = ny;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let target_screen = if detached {
            find_screen_for_point(&all_screens, last_px, last_py)
                .cloned()
                .unwrap_or_else(|| screen.clone())
        } else {
            screen.clone()
        };
        let (next_edge, clamped) = if detached {
            snap_edge_for_point(&target_screen, last_px, last_py)
        } else {
            let ratio = if edge == "top" {
                f64::from(last_x + cw / 2 - screen.x) / f64::from(screen.width.max(1))
            } else {
                f64::from(last_y + ch / 2 - screen.y) / f64::from(screen.height.max(1))
            };
            let clamped = (ratio * 100.0).round().clamp(8.0, 92.0) as u8;
            (
                match edge.as_str() {
                    "left" => "left",
                    "top" => "top",
                    _ => "right",
                },
                clamped,
            )
        };
        let next_monitor = if target_screen.primary {
            None
        } else {
            Some(target_screen.id.clone())
        };
        drop(_drag_guard);
        let save_res = (|| -> Result<(), String> {
            let d = app_handle.state::<Dropzone>();
            let _guard = d.changes.lock().map_err(|e| e.to_string())?;
            check_running(&app_handle)?;
            let c = commands::open_db(&app_handle)?;
            let mut p = preferences(&c)?;
            let Some((orig_edge, orig_monitor)) = p
                .bookmarks
                .iter()
                .find(|b| b.id == id)
                .map(|b| (b.edge.clone(), b.monitor.clone()))
            else {
                return Ok(());
            };
            for b in p
                .bookmarks
                .iter_mut()
                .filter(|b| b.edge == orig_edge && b.monitor == orig_monitor)
            {
                b.edge = next_edge.into();
                b.monitor = next_monitor.clone();
                b.position = clamped;
            }
            validate(&p.bookmarks)?;
            if let Ok(mut pv) = d.preview.lock() {
                *pv = None;
            }
            if let Ok(mut cached) = d.cached_screens.lock() {
                cached.clear();
            }
            let exp = d.expanded.lock().map_err(|e| e.to_string())?.clone();
            store(&c, &mut p)?;
            reflow(&app_handle, &p, &exp)
        })();
        if save_res.is_ok() {
            let _ = app_handle.emit("fileflow:dropzone-changed", ());
        }
    });
    Ok(())
}
#[tauri::command]
pub fn dropzone_scale_preview(
    scale: Option<u8>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("请在主窗口预览投递书签".into());
    }
    check_running(&app)?;
    let d = app.state::<Dropzone>();
    let Some(pct) = scale else {
        for l in ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"] {
            let _ = app.emit_to(
                l,
                "fileflow:dropzone-scale",
                serde_json::json!({ "scale": null }),
            );
        }
        return Ok(());
    };
    let clamped = pct.clamp(80, 140);
    let factor = f64::from(clamped) / 100.0;
    // Update positions & hit zones smoothly without resizing OS windows (60fps GPU scale in WebView).
    let prefs_opt = d.cached_prefs.lock().ok().and_then(|g| g.clone());
    let screens_opt = d.cached_screens.lock().ok().map(|g| g.clone());
    if let (Some(mut prefs), Some(screen_list)) = (prefs_opt, screens_opt) {
        if prefs.visible && !screen_list.is_empty() {
            let token = format!("scale:{clamped}");
            for b in &mut prefs.bookmarks {
                b.size = token.clone();
            }
            if let Ok((new_layout, new_zones)) =
                compute_canvas_layouts(&prefs.bookmarks, &screen_list)
            {
                for (id, r) in &new_layout {
                    if let Some(w) = app.get_webview_window(&label(id)) {
                        apply_window_pos_only(&w, r.x, r.y);
                    }
                }
                if let Ok(mut hz) = d.hit_zones.lock() {
                    *hz = new_zones;
                }
                if let Ok(mut lay) = d.layout.lock() {
                    *lay = new_layout;
                }
            }
        }
    }
    for l in ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"] {
        let _ = app.emit_to(
            l,
            "fileflow:dropzone-scale",
            serde_json::json!({ "scale": factor }),
        );
    }
    Ok(())
}
#[tauri::command]
pub fn dropzone_preview(
    bookmarks: Option<Vec<Bookmark>>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("请在主窗口预览投递书签".into());
    }
    check_running(&app)?;
    let d = app.state::<Dropzone>();
    let Some(items) = bookmarks else {
        *d.preview.lock().map_err(|e| e.to_string())? = None;
        let _ = restore(&app);
        for l in ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"] {
            let _ = app.emit_to(l, "fileflow:dropzone-changed", ());
        }
        return Ok(());
    };
    validate(&items)?;
    let prev_items = d.preview.lock().map_err(|e| e.to_string())?.clone();
    let visual_changed = match &prev_items {
        None => true,
        Some(old) => {
            old.len() != items.len()
                || old.iter().zip(items.iter()).any(|(a, b)| {
                    a.id != b.id
                        || a.size != b.size
                        || a.color != b.color
                        || a.edge != b.edge
                        || a.short_name != b.short_name
                        || a.profile_id != b.profile_id
                        || a.visible != b.visible
                        || a.monitor != b.monitor
                })
        }
    };
    *d.preview.lock().map_err(|e| e.to_string())? = Some(items.clone());
    let mut prefs = {
        let cached = d.cached_prefs.lock().map_err(|e| e.to_string())?.clone();
        match cached {
            Some(p) => p,
            None => {
                let c = commands::open_db(&app)?;
                preferences(&c)?
            }
        }
    };
    if !prefs.visible {
        return Ok(());
    }
    prefs.bookmarks = items;
    let screen_list = {
        let cached = d.cached_screens.lock().map_err(|e| e.to_string())?.clone();
        if cached.is_empty() {
            screens(&app)?
        } else {
            cached
        }
    };
    let exp = d.expanded.lock().map_err(|e| e.to_string())?.clone();
    let _ = reflow_with_screens(&app, &prefs, &exp, &screen_list);
    if visual_changed {
        for l in ["dropzone", "dropzone-2", "dropzone-3", "dropzone-4"] {
            let _ = app.emit_to(l, "fileflow:dropzone-changed", ());
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn dropzone_move(
    position: u8,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    let clamped = position.clamp(8, 92);
    let selected = id.clone();
    let a = app.clone();
    app.state::<Dropzone>()
        .dragging
        .store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let c = commands::open_db(&a)?;
        let mut p = preferences(&c)?;
        let (target_edge, target_monitor, already_same) = {
            let b = p
                .bookmarks
                .iter()
                .find(|b| b.id == selected)
                .ok_or("书签已移除")?;
            let same = p
                .bookmarks
                .iter()
                .filter(|item| item.edge == b.edge && item.monitor == b.monitor)
                .all(|item| item.position == clamped);
            (b.edge.clone(), b.monitor.clone(), same)
        };
        if already_same {
            let _ = reflow(&a, &p, &HashMap::new());
            return Ok(());
        }
        for b in p
            .bookmarks
            .iter_mut()
            .filter(|b| b.edge == target_edge && b.monitor == target_monitor)
        {
            b.position = clamped;
        }
        validate(&p.bookmarks)?;
        if let Ok(mut pv) = d.preview.lock() {
            *pv = None;
        }
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    status(&app, &id)
}
pub async fn hide_bookmark(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let c = commands::open_db(&a)?;
        let mut p = preferences(&c)?;
        let b = p
            .bookmarks
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or("书签已移除")?;
        b.visible = false;
        if !p.bookmarks.iter().any(|b| b.visible) {
            p.visible = false;
        }
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}
#[tauri::command]
pub async fn dropzone_hide(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    hide_bookmark(app, id_for(window.label())?).await
}
#[tauri::command]
pub async fn dropzone_cancel(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    let selected = id.clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let req_id = {
            let mut last = d.last.lock().map_err(|e| e.to_string())?;
            let Some(f) = last.get_mut(&selected) else {
                return Ok(());
            };
            let req = f.id.take();
            f.state = "idle".into();
            f.message = "已取消上次投递，可重新拖入".into();
            f.count = 0;
            f.preview_ids.clear();
            f.unread = false;
            f.attention_count = 0;
            f.ready_count = 0;
            f.quick_summary.clear();
            f.can_quick_execute = false;
            f.can_undo = false;
            f.done_batches.clear();
            req
        };
        if let Some(req) = req_id {
            let _ = input::retire_request(&a, &req);
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    save_results(&app);
    let _ = app.emit("fileflow:dropzone-changed", ());
    status(&app, &id)
}
#[tauri::command]
pub async fn dropzone_switch_profile(
    profile_id: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    let selected = id.clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        {
            let last = d.last.lock().map_err(|e| e.to_string())?;
            if last
                .get(&selected)
                .is_some_and(|f| matches!(f.state.as_str(), "authorization" | "processing"))
            {
                return Err("请先完成或取消当前投递，再切换方案".into());
            }
        }
        let c = commands::open_db(&a)?;
        let mut p = preferences(&c)?;
        let profiles = organizer::profiles(&c)?;
        if !profiles.iter().any(|pr| pr.id == profile_id && pr.enabled) {
            return Err("只能切换至已启用的整理方案".into());
        }
        if p.bookmarks
            .iter()
            .any(|b| b.id != selected && b.profile_id.as_deref() == Some(profile_id.as_str()))
        {
            return Err("该方案已绑定到其他书签".into());
        }
        let b = p
            .bookmarks
            .iter_mut()
            .find(|b| b.id == selected)
            .ok_or("书签已移除")?;
        b.profile_id = Some(profile_id);
        validate(&p.bookmarks)?;
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    save_results(&app);
    status(&app, &id)
}
#[tauri::command]
pub async fn dropzone_submit(
    paths: Vec<PathBuf>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    check_running(&app)?;
    let selected = id.clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&a)?;
        let c = commands::open_db(&a)?;
        let p = preferences(&c)?;
        let b = p
            .bookmarks
            .iter()
            .find(|b| b.id == selected)
            .ok_or("书签已移除")?;
        if !p.visible || !b.visible {
            return Err("书签已隐藏，请先重新显示".into());
        }
        let profile = b.profile_id.as_deref().ok_or("请先绑定整理方案")?;
        if !organizer::profiles(&c)?
            .iter()
            .any(|p| p.id == profile && p.enabled)
        {
            return Err("当前方案已停用或移除，请在设置中重新绑定".into());
        }
        // Publish the request and its feedback under one lock: the background
        // worker may finish immediately after propose_with_profile returns.
        let mut last = d.last.lock().map_err(|e| e.to_string())?;
        if last
            .get(&selected)
            .is_some_and(|f| matches!(f.state.as_str(), "processing" | "authorization"))
        {
            return Err("请先在主窗口完成上次投递的检查".into());
        }
        let proposal = input::propose_with_profile(&a, paths, Some(profile), "floatingDrop")?;
        last.insert(
            selected,
            Feedback {
                profile_id: Some(profile.into()),
                id: Some(proposal.id),
                state: if proposal.requires_authorization {
                    "authorization"
                } else {
                    "processing"
                }
                .into(),
                message: if proposal.requires_authorization {
                    "请在主窗口确认只读访问"
                } else {
                    "正在生成整理预览"
                }
                .into(),
                count: proposal.paths.len(),
                preview_ids: vec![],
                unread: true,
                attention_count: 0,
                ..Feedback::default()
            },
        );
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    save_results(&app);
    status(&app, &id)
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
    for f in last.values_mut().filter(|f| f.id.as_deref() == Some(&id)) {
        f.state = state.clone();
        f.message = message.into();
    }
    drop(last);
    save_results(&app);
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}

pub fn request_feedback(app: &tauri::AppHandle, request: &str, state: &str, message: &str) {
    let d = app.state::<Dropzone>();
    if let Ok(mut last) = d.last.lock() {
        for f in last
            .values_mut()
            .filter(|f| f.id.as_deref() == Some(request))
        {
            f.state = state.into();
            f.message = message.into();
            f.unread = true;
        }
    }
    save_results(app);
    let _ = app.emit("fileflow:dropzone-changed", ());
}
fn action_label_zh(action: &core::Action) -> &'static str {
    match action {
        core::Action::Move => "移动",
        core::Action::Copy => "复制",
        core::Action::Rename => "重命名",
        core::Action::Recycle => "回收暂存",
        core::Action::Ignore => "忽略",
    }
}
fn batch_has_destructive_ready(c: &rusqlite::Connection, batch_id: &str) -> Result<bool, String> {
    let mut stmt = c
        .prepare("SELECT payload FROM operations WHERE batch_id=?1 AND state='ready'")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([batch_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let payload = row.map_err(|e| e.to_string())?;
        let op: organizer::Operation = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        if op.action == core::Action::Recycle
            || op.backup_id.is_some()
            || op.target.starts_with(".FileFlow_覆盖备份")
            || op
                .reasons
                .iter()
                .any(|r| r.contains("备份") || r.contains("替换") || r.contains("覆盖"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn summarize_pages(
    pages: &[organizer::Page],
    c: Option<&rusqlite::Connection>,
) -> (usize, usize, bool, String) {
    let mut ready_count = 0usize;
    let mut attention_count = 0usize;
    let mut has_destructive = false;
    let mut single_ready: Option<&organizer::Operation> = None;
    for p in pages {
        ready_count += p.counts.get("ready").copied().unwrap_or(0) as usize;
        attention_count += ["blocked", "conflict", "error"]
            .iter()
            .map(|k| p.counts.get(*k).copied().unwrap_or(0) as usize)
            .sum::<usize>();
        if !has_destructive {
            if let Some(conn) = c {
                if batch_has_destructive_ready(conn, &p.batch.id).unwrap_or(true) {
                    has_destructive = true;
                }
            }
        }
        for op in &p.rows {
            if op.state == "ready" {
                if op.action == core::Action::Recycle
                    || op
                        .reasons
                        .iter()
                        .any(|r| r.contains("备份") || r.contains("替换") || r.contains("覆盖"))
                {
                    has_destructive = true;
                }
                if single_ready.is_none() {
                    single_ready = Some(op);
                }
            }
        }
    }
    let summary = if ready_count == 1 {
        if let Some(op) = single_ready {
            let act = action_label_zh(&op.action);
            let target_dir = op.target_root_name.trim();
            if target_dir.is_empty() {
                format!("{act} 1 项就绪")
            } else {
                format!("{act} → {target_dir}")
            }
        } else {
            "1 项就绪".into()
        }
    } else if ready_count > 1 {
        format!("{ready_count} 项就绪")
    } else if attention_count > 0 {
        format!("{attention_count} 项受阻或冲突")
    } else {
        "无匹配规则，文件保持原位".into()
    };
    (ready_count, attention_count, has_destructive, summary)
}
struct BatchRunOutcome {
    done: usize,
    failed: usize,
    executed: Vec<(String, String)>,
}
fn run_preview_batches(
    c: &mut rusqlite::Connection,
    preview_ids: &[String],
    cancel: &AtomicBool,
) -> Result<BatchRunOutcome, String> {
    let mut done_total = 0usize;
    let mut failed_total = 0usize;
    let mut executed = Vec::new();
    for batch_id in preview_ids {
        let b = organizer::batch(c, batch_id)?;
        if b.status != "preview" {
            continue;
        }
        if batch_has_destructive_ready(c, batch_id)? {
            return Err("包含回收暂存或覆盖备份项，请在主窗口核对确认".into());
        }
        let mut stmt = c
            .prepare("SELECT id FROM operations WHERE batch_id=?1 AND state='ready' ORDER BY position LIMIT 100")
            .map_err(|e| e.to_string())?;
        let ids: Vec<String> = stmt
            .query_map([batch_id], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);
        if ids.is_empty() {
            continue;
        }
        let page =
            organizer::execute_controlled(c, batch_id, &b.token, &ids, cancel, None, |_| {})?;
        let done = page.counts.get("done").copied().unwrap_or(0) as usize;
        let failed = page.counts.get("failed").copied().unwrap_or(0) as usize
            + page.counts.get("copied").copied().unwrap_or(0) as usize;
        done_total += done;
        failed_total += failed;
        if done > 0 {
            executed.push((batch_id.clone(), b.token));
        }
    }
    Ok(BatchRunOutcome {
        done: done_total,
        failed: failed_total,
        executed,
    })
}
pub fn preview_ready(app: &tauri::AppHandle, request: &str, pages: &[organizer::Page]) {
    let d = app.state::<Dropzone>();
    let preview_ids: Vec<String> = pages.iter().map(|p| p.batch.id.clone()).collect();
    let total_count: usize = pages.iter().map(|p| p.total as usize).sum();
    let db_conn = commands::open_db(app).ok();
    let (ready_count, attention_count, has_destructive, quick_summary) =
        summarize_pages(pages, db_conn.as_ref());
    let can_quick = ready_count > 0
        && ready_count <= 20
        && attention_count == 0
        && !has_destructive
        && !preview_ids.is_empty();
    let can_auto = ready_count > 0
        && ready_count <= 50
        && attention_count == 0
        && !has_destructive
        && !preview_ids.is_empty();

    let matched_bookmark: Option<(String, Option<String>)> = d.last.lock().ok().and_then(|last| {
        last.iter()
            .find(|(_, f)| f.id.as_deref() == Some(request))
            .map(|(bm_id, f)| (bm_id.clone(), f.profile_id.clone()))
    });

    let mut auto_note: Option<String> = None;
    let mut auto_result: Option<BatchRunOutcome> = None;
    if let Some((bm_id, Some(profile_id))) = matched_bookmark {
        if let Ok(mut c) = commands::open_db(app) {
            if let Ok(modes) = load_modes(&c) {
                if let Some(mode) = modes.get(&bm_id).filter(|m| m.auto_execute) {
                    let hash_ok = profile_rules_hash(&c, &profile_id)
                        .is_ok_and(|h| !mode.approval.is_empty() && h == mode.approval);
                    if !hash_ok {
                        auto_note = Some("规则已变动，已暂停自动整理 · 请核对".into());
                    } else if !can_auto {
                        if attention_count > 0 {
                            auto_note = Some("含受阻或冲突项，已暂停自动整理".into());
                        } else if has_destructive {
                            auto_note = Some("含回收暂存或覆盖项，需手动确认".into());
                        } else if ready_count > 50 {
                            auto_note = Some("超过 50 项安全阈值，需主窗口确认".into());
                        }
                    } else {
                        let s = app.state::<super::State>();
                        match run_preview_batches(&mut c, &preview_ids, &s.cancel) {
                            Ok(res) => auto_result = Some(res),
                            Err(err) => auto_note = Some(format!("自动整理未执行：{err}")),
                        }
                    }
                }
            }
        }
    }

    if let Ok(mut last) = d.last.lock() {
        for f in last
            .values_mut()
            .filter(|f| f.id.as_deref() == Some(request))
        {
            f.preview_ids = preview_ids.clone();
            f.count = total_count;
            f.ready_count = ready_count;
            f.attention_count = attention_count;
            f.quick_summary = quick_summary.clone();
            f.unread = true;
            if let Some(outcome) = &auto_result {
                let (done, failed, executed) = (outcome.done, outcome.failed, &outcome.executed);
                if done > 0 && failed == 0 {
                    f.state = "done".into();
                    f.count = done;
                    f.message = format!("已自动整理 {done} 项");
                    f.can_quick_execute = false;
                    f.can_undo = !executed.is_empty();
                    f.done_batches = executed.clone();
                } else {
                    f.state = "ready".into();
                    f.attention_count = failed.max(attention_count);
                    f.message = format!("完成 {done} 项，{failed} 项未完成 · 点击查看");
                    f.can_quick_execute = false;
                    f.can_undo = !executed.is_empty();
                    f.done_batches = executed.clone();
                }
            } else {
                f.state = "ready".into();
                f.can_quick_execute = can_quick;
                f.can_undo = false;
                f.done_batches.clear();
                f.message = auto_note.clone().unwrap_or_else(|| {
                    if can_quick {
                        quick_summary.clone()
                    } else if attention_count > 0 {
                        format!("{attention_count} 项受阻或冲突 · 点击查看")
                    } else if ready_count == 0 {
                        "无匹配规则，文件保持原位".into()
                    } else {
                        "预览已生成 · 点击主窗口核对".into()
                    }
                });
            }
        }
    }
    if auto_result.is_some() {
        let _ = app.emit("fileflow:files-changed", ());
        let _ = app.emit("fileflow:queue-updated", ());
    }
    save_results(app);
    let _ = app.emit("fileflow:dropzone-changed", ());
}
#[tauri::command]
pub async fn dropzone_execute(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    check_running(&app)?;
    let selected = id.clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let (preview_ids, can_quick) = {
            let last = d.last.lock().map_err(|e| e.to_string())?;
            let f = last.get(&selected).ok_or("当前没有可执行的投递预览")?;
            if f.state != "ready" {
                return Err("当前投递状态不可直接执行".into());
            }
            (f.preview_ids.clone(), f.can_quick_execute)
        };
        if !can_quick || preview_ids.is_empty() {
            return Err("此投递含受阻项或超出快捷执行范围，请在主窗口核对".into());
        }
        let s = a.state::<super::State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后重试".into());
        }
        let _guard = super::BusyGuard(&s.busy);
        s.cancel.store(false, Ordering::SeqCst);
        let mut c = commands::open_db(&a)?;
        let outcome = run_preview_batches(&mut c, &preview_ids, &s.cancel)?;
        let (done, failed, executed) = (outcome.done, outcome.failed, outcome.executed);
        let mut last = d.last.lock().map_err(|e| e.to_string())?;
        if let Some(f) = last.get_mut(&selected) {
            if done > 0 && failed == 0 {
                f.state = "done".into();
                f.count = done;
                f.message = format!("已整理 {done} 项");
                f.can_quick_execute = false;
                f.can_undo = !executed.is_empty();
                f.done_batches = executed;
                f.unread = true;
            } else {
                f.state = "ready".into();
                f.attention_count = failed.max(1);
                f.message = format!("完成 {done} 项，{failed} 项未完成 · 点击查看");
                f.can_quick_execute = false;
                f.can_undo = !executed.is_empty();
                f.done_batches = executed;
                f.unread = true;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:files-changed", ());
    let _ = app.emit("fileflow:queue-updated", ());
    let _ = app.emit("fileflow:dropzone-changed", ());
    save_results(&app);
    status(&app, &id)
}
#[tauri::command]
pub async fn dropzone_undo(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    let id = id_for(window.label())?;
    check_running(&app)?;
    let selected = id.clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let d = a.state::<Dropzone>();
        let batches = {
            let last = d.last.lock().map_err(|e| e.to_string())?;
            let f = last.get(&selected).ok_or("当前没有可撤销的投递记录")?;
            if !f.can_undo || f.done_batches.is_empty() {
                return Err("没有可撤销的快捷整理记录".into());
            }
            f.done_batches.clone()
        };
        let s = a.state::<super::State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后重试".into());
        }
        let _guard = super::BusyGuard(&s.busy);
        let mut c = commands::open_db(&a)?;
        let mut partial_undo = false;
        let mut remaining_batches = Vec::new();
        for (batch_id, token) in batches.iter().rev() {
            let page = organizer::undo(&mut c, batch_id, token, true, |_| {})?;
            if page.batch.status == "partialUndo" {
                partial_undo = true;
                remaining_batches.push((batch_id.clone(), token.clone()));
            }
        }
        let mut last = d.last.lock().map_err(|e| e.to_string())?;
        if let Some(f) = last.get_mut(&selected) {
            if partial_undo {
                remaining_batches.reverse();
                f.state = "done".into();
                f.message = "部分文件未能撤销（可能已被占用或修改）· 请在历史记录核对".into();
                f.can_quick_execute = false;
                f.can_undo = false;
                f.done_batches = remaining_batches;
                f.unread = true;
            } else {
                f.state = "idle".into();
                f.message = "已撤销刚才的整理，文件已恢复原位".into();
                f.count = 0;
                f.ready_count = 0;
                f.attention_count = 0;
                f.quick_summary.clear();
                f.can_quick_execute = false;
                f.can_undo = false;
                f.done_batches.clear();
                f.preview_ids.clear();
                f.unread = false;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:files-changed", ());
    let _ = app.emit("fileflow:queue-updated", ());
    let _ = app.emit("fileflow:dropzone-changed", ());
    save_results(&app);
    status(&app, &id)
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenRequest {
    bookmark_id: String,
    request_id: Option<String>,
    preview_ids: Vec<String>,
    history_batch_id: Option<String>,
}
#[tauri::command]
pub fn dropzone_open(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<(), String> {
    let id = id_for(window.label())?;
    let d = app.state::<Dropzone>();
    let last = d.last.lock().map_err(|e| e.to_string())?.clone();
    let f = last.get(&id).cloned().unwrap_or_default();
    drop(last);
    desktop::show(&app);
    let history_batch_id = if f.state == "done" {
        f.done_batches.last().map(|(bid, _)| bid.clone())
    } else {
        None
    };
    app.emit(
        "fileflow:bookmark-open",
        OpenRequest {
            bookmark_id: id,
            request_id: f.id,
            preview_ids: f.preview_ids,
            history_batch_id,
        },
    )
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn dropzone_viewed(
    bookmark_id: String,
    request_id: Option<String>,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可确认已查看".into());
    }
    let d = app.state::<Dropzone>();
    let mut last = d.last.lock().map_err(|e| e.to_string())?;
    if let Some(f) = last.get_mut(&bookmark_id) {
        if f.id == request_id {
            f.unread = false;
        }
    }
    drop(last);
    save_results(&app);
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_results_never_cross_a_profile_rebinding_or_restore_pending_requests() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        let mut result = HashMap::new();
        result.insert(
            "1",
            Feedback {
                profile_id: Some("default".into()),
                state: "ready".into(),
                unread: true,
                preview_ids: vec!["preview-a".into()],
                attention_count: 1,
                ..Feedback::default()
            },
        );
        c.execute(
            "INSERT INTO settings VALUES('entry.bookmark-results',?1,1,1)",
            [serde_json::to_string(&result).unwrap()],
        )
        .unwrap();
        let restored = load_results(&c).unwrap();
        assert!(restored["1"].unread);
        assert_eq!(restored["1"].attention_count, 1);
        let mut p = preferences(&c).unwrap();
        p.bookmarks[0].profile_id = Some("other".into());
        store(&c, &mut p).unwrap();
        assert!(load_results(&c).unwrap().is_empty());
        p.bookmarks[0].profile_id = Some("default".into());
        store(&c, &mut p).unwrap();
        result.get_mut("1").unwrap().state = "processing".into();
        c.execute(
            "UPDATE settings SET value=?1 WHERE key='entry.bookmark-results'",
            [serde_json::to_string(&result).unwrap()],
        )
        .unwrap();
        assert!(load_results(&c).unwrap().is_empty());
    }
    #[test]
    fn legacy_binding_migrates_without_granting_permissions_or_replacing_defaults() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        let global = settings::get(&c).unwrap();
        c.execute(
            "INSERT INTO settings VALUES('entry.dropzone',?1,1,1)",
            [r#"{"visible":true,"profileId":"missing-profile"}"#],
        )
        .unwrap();
        let mut p = preferences(&c).unwrap();
        assert_eq!(p.bookmarks.len(), 1);
        assert!(p.visible);
        assert_eq!(
            p.bookmarks[0].profile_id.as_deref(),
            Some("missing-profile")
        );
        p.bookmarks.push(Bookmark {
            id: "2".into(),
            short_name: "办公".into(),
            size: standard_size(),
            monitor: None,
            profile_id: Some("default".into()),
            edge: "left".into(),
            color: "mint".into(),
            position: 50,
            visible: true,
            auto_execute: false,
        });
        store(&c, &mut p).unwrap();
        assert_eq!(preferences(&c).unwrap().bookmarks.len(), 2);
        assert_eq!(settings::get(&c).unwrap().revision, global.revision);
        assert!(organizer::roots(&c).unwrap().is_empty());
    }
    #[test]
    fn malformed_or_oversized_bookmarks_are_rejected() {
        let mut items = vec![first(None)];
        assert!(validate(&items).is_ok());
        items.push(first(None));
        assert!(validate(&items).is_err());
        items.truncate(1);
        items[0].edge = "bottom".into();
        assert!(validate(&items).is_err());
        items[0].edge = "top".into();
        items[0].position = 100;
        assert!(validate(&items).is_err());
        items[0].position = 50;
        items[0].color = "red".into();
        assert!(validate(&items).is_err());
        assert!(!is_bookmark("dropzone-5"));
        assert!(!is_bookmark("main"));
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        c.execute(
            "INSERT INTO settings VALUES('entry.dropzone','broken',1,1)",
            [],
        )
        .unwrap();
        assert!(preferences(&c).is_err());
    }
    #[test]
    fn old_bookmarks_default_to_standard_and_invalid_sizes_are_rejected() {
        let mut value = serde_json::to_value(first(Some("default".into()))).unwrap();
        value.as_object_mut().unwrap().remove("size");
        let legacy: Bookmark = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(legacy.size, "standard");
        assert_eq!(legacy.profile_id.as_deref(), Some("default"));
        value["size"] = "oversized".into();
        assert!(validate(&[serde_json::from_value(value).unwrap()]).is_err());
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        let mut p = preferences(&c).unwrap();
        p.bookmarks[0].size = "compact".into();
        store(&c, &mut p).unwrap();
        let legacy: String = c
            .query_row(
                "SELECT value FROM settings WHERE key='entry.dropzone'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let legacy: serde_json::Value = serde_json::from_str(&legacy).unwrap();
        assert!(legacy["bookmarks"][0].get("size").is_none());
        assert_eq!(preferences(&c).unwrap().bookmarks[0].size, "compact");
        c.execute_batch("CREATE TRIGGER reject_size BEFORE INSERT ON settings WHEN NEW.key='entry.bookmark-sizes' BEGIN SELECT RAISE(ABORT,'size save failed'); END;").unwrap();
        let old_edge = p.bookmarks[0].edge.clone();
        p.bookmarks[0].edge = "left".into();
        p.bookmarks[0].size = "standard".into();
        assert!(store(&c, &mut p).is_err());
        let unchanged = preferences(&c).unwrap();
        assert_eq!(unchanged.bookmarks[0].edge, old_edge);
        assert_eq!(unchanged.bookmarks[0].size, "compact");
        c.execute_batch("DROP TRIGGER reject_size;").unwrap();
        c.execute(
            "UPDATE settings SET value='not-json' WHERE key='entry.bookmark-sizes'",
            [],
        )
        .unwrap();
        assert!(preferences(&c).is_err());
    }
    #[test]
    fn fixed_canvas_layouts_separate_stacked_bookmarks_and_compute_edge_clips() {
        let screen = Screen {
            id: "primary".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
            scale: 1.25,
            primary: true,
        };
        let b1 = Bookmark {
            id: "1".into(),
            short_name: "默认".into(),
            size: "standard".into(),
            monitor: None,
            profile_id: Some("p1".into()),
            edge: "right".into(),
            color: "blue".into(),
            position: 24,
            visible: true,
            auto_execute: false,
        };
        let b2 = Bookmark {
            id: "2".into(),
            short_name: "演示".into(),
            size: "standard".into(),
            monitor: None,
            profile_id: Some("p2".into()),
            edge: "right".into(),
            color: "mint".into(),
            position: 24,
            visible: true,
            auto_execute: false,
        };
        let (layouts, zones) = compute_canvas_layouts(&[b1, b2], &[screen]).unwrap();
        let l1 = &layouts["1"];
        let l2 = &layouts["2"];
        let z1 = zones["1"];
        let z2 = zones["2"];
        assert!(l1.width > 350 && l1.height > 200);
        // Fixed max-scale canvas keeps identical window dimensions across scales while visible hit cards never overlap.
        assert_eq!(l1.width, l2.width);
        assert_eq!(l1.height, l2.height);
        assert!(z1.card.bottom < z2.card.top);
        assert!(z1.handle.left > z1.card.left && z1.handle.right == z1.card.right);
    }
    #[test]
    fn free_drag_snaps_across_4k_and_1k_monitors() {
        let s4k = Screen {
            id: "DISPLAY4K".into(),
            x: 0,
            y: 0,
            width: 3840,
            height: 2100,
            scale: 1.5,
            primary: true,
        };
        let s1k = Screen {
            id: "DISPLAY1K".into(),
            x: 3840,
            y: 400,
            width: 1920,
            height: 1040,
            scale: 1.0,
            primary: false,
        };
        let list = [s4k.clone(), s1k.clone()];
        assert_eq!(
            find_screen_for_point(&list, 5600, 900).unwrap().id,
            "DISPLAY1K"
        );
        let (edge_r, pos_r) = snap_edge_for_point(&s1k, 5700, 920);
        assert_eq!(edge_r, "right");
        assert!((45..=55).contains(&pos_r));
        let (edge_l, _) = snap_edge_for_point(&s1k, 3900, 920);
        assert_eq!(edge_l, "left");
        let (edge_t, _) = snap_edge_for_point(&s1k, 4800, 460);
        assert_eq!(edge_t, "top");
    }
    #[test]
    fn bookmark_auto_execute_persists_in_sidecar_and_strips_legacy_field() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        super::super::db_init(&c).unwrap();
        let mut p = preferences(&c).unwrap();
        assert!(!p.bookmarks[0].auto_execute);
        p.bookmarks[0].auto_execute = true;
        store(&c, &mut p).unwrap();
        let legacy: String = c
            .query_row(
                "SELECT value FROM settings WHERE key='entry.dropzone'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let legacy: serde_json::Value = serde_json::from_str(&legacy).unwrap();
        assert!(legacy["bookmarks"][0].get("autoExecute").is_none());
        let reloaded = preferences(&c).unwrap();
        assert!(reloaded.bookmarks[0].auto_execute);
        let modes = load_modes(&c).unwrap();
        assert!(modes["1"].auto_execute);
        assert!(!modes["1"].approval.is_empty());
    }
}
