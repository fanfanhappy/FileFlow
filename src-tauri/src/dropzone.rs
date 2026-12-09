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
struct Feedback {
    profile_id: Option<String>,
    id: Option<String>,
    state: String,
    message: String,
    count: usize,
    preview_ids: Vec<String>,
    unread: bool,
    attention_count: usize,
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
struct ClipRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
}
pub struct Dropzone {
    changes: Mutex<()>,
    layout: Mutex<HashMap<String, Placement>>,
    clip_rects: Mutex<HashMap<String, ClipRect>>,
    drag_ctx: Mutex<HashMap<String, DragContext>>,
    cached_screens: Mutex<Vec<Screen>>,
    cached_prefs: Mutex<Option<Preferences>>,
    preview: Mutex<Option<Vec<Bookmark>>>,
    dragging: AtomicBool,
    reflow_requested: AtomicBool,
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
    }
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
    validate(&p.bookmarks)?;
    Ok(p)
}
fn store(c: &rusqlite::Connection, p: &mut Preferences) -> Result<(), String> {
    p.profile_id = p.bookmarks.first().and_then(|b| b.profile_id.clone());
    let sizes: HashMap<_, _> = p.bookmarks.iter().map(|b| (&b.id, &b.size)).collect();
    let mut legacy = serde_json::to_value(&*p).map_err(|e| e.to_string())?;
    for b in legacy["bookmarks"].as_array_mut().ok_or("书签设置无效")? {
        b.as_object_mut().ok_or("书签设置无效")?.remove("size");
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
            && matches!(f.state.as_str(), "ready" | "error" | "cancelled")
    });
    Ok(results)
}
fn save_results(app: &tauri::AppHandle) {
    let save = || -> Result<(), String> {
        let d = app.state::<Dropzone>();
        let _saving = d.result_save.lock().map_err(|e| e.to_string())?;
        let mut results = d.last.lock().map_err(|e| e.to_string())?.clone();
        results.retain(|_, f| matches!(f.state.as_str(), "ready" | "error" | "cancelled"));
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
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
        // Update position and size in one atomic Win32 DWM frame to avoid right-edge jump/flash.
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                None,
                r.x,
                r.y,
                r.width as i32,
                r.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if ok.is_ok() {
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
fn strip_window_frame_styles(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    unsafe {
        // tao keeps WS_CAPTION/WS_THICKFRAME/WS_SYSMENU on frameless windows; when SetWindowRgn
        // is active, Windows falls back to Basic theme and paints a classic blue titlebar unless
        // those frame styles are stripped down to pure WS_POPUP.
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
        // Re-apply tao's empty-blur-region DWM transparency so SetWindowRgn never leaves
        // a pale-blue Aero glass backdrop or 1px DWM border on the transparent shadow pad.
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
fn apply_window_region(w: &tauri::WebviewWindow, clip: Option<ClipRect>) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
        strip_window_frame_styles(hwnd);
        unsafe {
            match clip {
                None => {
                    let _ = SetWindowRgn(hwnd, None, true);
                    restore_dwm_transparency(hwnd);
                }
                Some(c) => {
                    let rgn =
                        CreateRoundRectRgn(c.left, c.top, c.right, c.bottom, c.radius, c.radius);
                    if !rgn.is_invalid() {
                        // Windows takes ownership of the region when SetWindowRgn succeeds (nonzero).
                        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
                            let _ = DeleteObject(rgn.into());
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (w, clip);
}
type CanvasLayoutPlan = (HashMap<String, Placement>, HashMap<String, ClipRect>);
type EdgeGroupItem = (String, Placement, f64, Screen);

fn compute_canvas_layouts(
    active: &[Bookmark],
    screen_list: &[Screen],
) -> Result<CanvasLayoutPlan, String> {
    if screen_list.is_empty() || !active.iter().any(|b| b.visible) {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let base = bookmark_layout::plan(active, screen_list, &HashMap::new())?;
    let mut canvas_map: HashMap<String, Placement> = HashMap::new();
    let mut clip_map: HashMap<String, ClipRect> = HashMap::new();

    // Group visible bookmarks by (monitor, edge) so stacked cards keep a clean gap.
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

    for ((_monitor, edge), mut items) in groups {
        if edge == "top" {
            items.sort_by_key(|(id, r, _, _)| (r.x, id.clone()));
        } else {
            items.sort_by_key(|(id, r, _, _)| (r.y, id.clone()));
        }

        let mut prev_card_end: Option<i32> = None;
        let mut placed: Vec<(String, Placement, ClipRect, i32, i32)> = Vec::new();
        for (id, r, s, screen) in items {
            let dpi = screen.scale.max(1.0);
            let card_w = (236.0 * s).round();
            let card_h = (126.0 * s).round();
            let handle_thin = (34.0 * s).round();
            let gap_phys = (8.0 * dpi).round() as i32;
            let radius = (14.0 * dpi).round() as i32;

            if edge == "top" {
                let pad_h = 14.0;
                let pad_bottom = 16.0;
                let canvas_w_log = card_w + pad_h * 2.0;
                let canvas_h_log = card_h + pad_bottom;
                let canvas_w = (canvas_w_log * dpi).round() as u32;
                let canvas_h = (canvas_h_log * dpi).round() as u32;
                let card_w_phys = (card_w * dpi).round() as i32;
                let pad_h_phys = (pad_h * dpi).round() as i32;

                let anchor_center_x = r.x + r.width as i32 / 2;
                let mut cx = anchor_center_x - canvas_w as i32 / 2;
                if let Some(prev_end) = prev_card_end {
                    let min_cx = prev_end + gap_phys - pad_h_phys;
                    if cx < min_cx {
                        cx = min_cx;
                    }
                }
                let max_x = screen.x + (screen.width as i32 - canvas_w as i32).max(0);
                cx = cx.clamp(screen.x, max_x);
                prev_card_end = Some(cx + pad_h_phys + card_w_phys);

                let clip = ClipRect {
                    left: (pad_h * dpi).round() as i32,
                    top: -radius,
                    right: ((pad_h + card_w) * dpi).round() as i32,
                    bottom: (handle_thin * dpi).round() as i32,
                    radius,
                };
                let placement = Placement {
                    x: cx,
                    y: screen.y,
                    width: canvas_w,
                    height: canvas_h,
                    ..r
                };
                placed.push((id, placement, clip, pad_h_phys, card_w_phys));
            } else {
                let pad_inner = 16.0;
                let pad_v = 12.0;
                let canvas_w_log = card_w + pad_inner;
                let canvas_h_log = card_h + pad_v * 2.0;
                let canvas_w = (canvas_w_log * dpi).round() as u32;
                let canvas_h = (canvas_h_log * dpi).round() as u32;
                let card_h_phys = (card_h * dpi).round() as i32;
                let pad_v_phys = (pad_v * dpi).round() as i32;

                let anchor_center_y = r.y + r.height as i32 / 2;
                let mut cy = anchor_center_y - canvas_h as i32 / 2;
                if let Some(prev_end) = prev_card_end {
                    let min_cy = prev_end + gap_phys - pad_v_phys;
                    if cy < min_cy {
                        cy = min_cy;
                    }
                }
                let max_y = screen.y + (screen.height as i32 - canvas_h as i32).max(0);
                cy = cy.clamp(screen.y, max_y);
                prev_card_end = Some(cy + pad_v_phys + card_h_phys);

                let cx = if edge == "left" {
                    screen.x
                } else {
                    screen.x + (screen.width as i32 - canvas_w as i32).max(0)
                };
                let clip = if edge == "left" {
                    ClipRect {
                        left: -radius,
                        top: (pad_v * dpi).round() as i32,
                        right: (handle_thin * dpi).round() as i32,
                        bottom: ((pad_v + card_h) * dpi).round() as i32,
                        radius,
                    }
                } else {
                    ClipRect {
                        left: ((canvas_w_log - handle_thin).max(0.0) * dpi).round() as i32,
                        top: (pad_v * dpi).round() as i32,
                        right: canvas_w as i32 + radius,
                        bottom: ((pad_v + card_h) * dpi).round() as i32,
                        radius,
                    }
                };
                let placement = Placement {
                    x: cx,
                    y: cy,
                    width: canvas_w,
                    height: canvas_h,
                    ..r
                };
                placed.push((id, placement, clip, pad_v_phys, card_h_phys));
            }
        }

        // Backward pass: if lower bookmarks hit the bottom/right edge, gently push upper ones back so cards stay separated.
        if placed.len() > 1 {
            for i in (0..placed.len() - 1).rev() {
                let next_start = if edge == "top" {
                    placed[i + 1].1.x + placed[i + 1].3
                } else {
                    placed[i + 1].1.y + placed[i + 1].3
                };
                let dpi = screen_list
                    .iter()
                    .find(|s| s.id == placed[i].1.monitor)
                    .map(|s| s.scale.max(1.0))
                    .unwrap_or(1.0);
                let gap_phys = (8.0 * dpi).round() as i32;
                let curr_end = if edge == "top" {
                    placed[i].1.x + placed[i].3 + placed[i].4
                } else {
                    placed[i].1.y + placed[i].3 + placed[i].4
                };
                if curr_end + gap_phys > next_start {
                    let shift = curr_end + gap_phys - next_start;
                    if let Some(screen) = screen_list.iter().find(|s| s.id == placed[i].1.monitor) {
                        if edge == "top" {
                            placed[i].1.x = (placed[i].1.x - shift).max(screen.x);
                        } else {
                            placed[i].1.y = (placed[i].1.y - shift).max(screen.y);
                        }
                    }
                }
            }
        }

        for (id, placement, clip, _, _) in placed {
            canvas_map.insert(id.clone(), placement);
            clip_map.insert(id, clip);
        }
    }

    Ok((canvas_map, clip_map))
}
fn reflow_with_screens(
    app: &tauri::AppHandle,
    p: &Preferences,
    expansion: &HashMap<String, bool>,
    screen_list: &[Screen],
) -> Result<(), String> {
    let active = if p.visible {
        p.bookmarks.clone()
    } else {
        vec![]
    };
    let (layout, clips) = compute_canvas_layouts(&active, screen_list)?;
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
                    let is_expanded = expansion.get(id).copied().unwrap_or(false);
                    apply_window_region(
                        &w,
                        if is_expanded {
                            None
                        } else {
                            clips.get(id).copied()
                        },
                    );
                }
            }
        }
    }
    let d = app.state::<Dropzone>();
    *d.layout.lock().map_err(|e| e.to_string())? = layout;
    *d.clip_rects.lock().map_err(|e| e.to_string())? = clips;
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
    let initial_screens = if p.visible && p.bookmarks.iter().any(|b| b.visible) {
        screens(app).unwrap_or_default()
    } else {
        vec![]
    };
    let (initial_layout, initial_clips) = if !initial_screens.is_empty() {
        compute_canvas_layouts(&p.bookmarks, &initial_screens).unwrap_or_default()
    } else {
        (HashMap::new(), HashMap::new())
    };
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
            let mut builder = tauri::WebviewWindowBuilder::new(
                app,
                label(id),
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title(format!("FileFlow · 投递书签 {id}"))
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
            .visible(true);
            if let Some(r) = initial_layout.get(id) {
                let scale = initial_screens
                    .iter()
                    .find(|s| s.id == r.monitor)
                    .map(|s| s.scale.max(1.0))
                    .unwrap_or(1.0);
                builder = builder
                    .position(f64::from(r.x) / scale, f64::from(r.y) / scale)
                    .inner_size(f64::from(r.width) / scale, f64::from(r.height) / scale);
            } else {
                builder = builder.inner_size(252., 150.);
            }
            builder
                .build()
                .map_err(|e| format!("无法打开投递书签：{e}"))?;
            if let Some(w) = app.get_webview_window(&label(id)) {
                #[cfg(windows)]
                if let Ok(hwnd) = w.hwnd() {
                    strip_window_frame_styles(hwnd);
                    restore_dwm_transparency(hwnd);
                }
                if !expansion.get(id).copied().unwrap_or(false) {
                    apply_window_region(&w, initial_clips.get(id).copied());
                }
            }
            let handle = app.clone();
            let bm_id = id.to_string();
            app.get_webview_window(&label(id))
                .unwrap()
                .on_window_event(move |event| match event {
                    tauri::WindowEvent::ScaleFactorChanged { .. } => {
                        handle
                            .state::<Dropzone>()
                            .reflow_requested
                            .store(true, Ordering::SeqCst);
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
                                if let Some(w) = h.get_webview_window(&label(&bid)) {
                                    apply_window_region(&w, None);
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
        clip_rects: Mutex::new(HashMap::new()),
        drag_ctx: Mutex::new(HashMap::new()),
        cached_screens: Mutex::new(vec![]),
        cached_prefs: Mutex::new(None),
        preview: Mutex::new(None),
        dragging: AtomicBool::new(false),
        reflow_requested: AtomicBool::new(false),
        fullscreen_hidden: AtomicBool::new(false),
        result_save: Mutex::new(()),
        last: Mutex::new(
            commands::open_db(app)
                .and_then(|c| load_results(&c))
                .unwrap_or_default(),
        ),
        expanded: Mutex::new(HashMap::new()),
    });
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
    let clips = d.clip_rects.lock().map_err(|e| e.to_string())?.clone();
    apply_window_region(
        &window,
        if expanded {
            None
        } else {
            clips.get(&id).copied()
        },
    );
    if expanded {
        for other_id in previously_expanded {
            if let Some(other_win) = app.get_webview_window(&label(&other_id)) {
                apply_window_region(&other_win, clips.get(&other_id).copied());
            }
            let _ = app.emit_to(label(&other_id), "fileflow:dropzone-changed", ());
        }
    }
    status_for(&app, &id, true)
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
    let grab_x = start_px - win_pos.x;
    let grab_y = start_py - win_pos.y;
    let cw = win_size.width as i32;
    let ch = win_size.height as i32;
    let screen = ctx.screen;
    let edge = ctx.edge;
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
        while left_mouse_down()
            && app_handle
                .state::<Dropzone>()
                .dragging
                .load(Ordering::SeqCst)
            && check_running(&app_handle).is_ok()
        {
            if let Some((px, py)) = cursor_position() {
                let (nx, ny) = if edge == "top" {
                    let nx = (px - grab_x).clamp(screen.x, max_x);
                    (nx, screen.y)
                } else {
                    let ny = (py - grab_y).clamp(screen.y, max_y);
                    let nx = if edge == "left" { screen.x } else { max_x };
                    (nx, ny)
                };
                if nx != last_x || ny != last_y {
                    apply_window_pos_only(&drag_win, nx, ny);
                    last_x = nx;
                    last_y = ny;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let ratio = if edge == "top" {
            f64::from(last_x + cw / 2 - screen.x) / f64::from(screen.width.max(1))
        } else {
            f64::from(last_y + ch / 2 - screen.y) / f64::from(screen.height.max(1))
        };
        let clamped = (ratio * 100.0).round().clamp(8.0, 92.0) as u8;
        drop(_drag_guard);
        let save_res = (|| -> Result<(), String> {
            let d = app_handle.state::<Dropzone>();
            let _guard = d.changes.lock().map_err(|e| e.to_string())?;
            check_running(&app_handle)?;
            let c = commands::open_db(&app_handle)?;
            let mut p = preferences(&c)?;
            let Some((target_edge, target_monitor)) = p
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
                .filter(|b| b.edge == target_edge && b.monitor == target_monitor)
            {
                b.position = clamped;
            }
            validate(&p.bookmarks)?;
            if let Ok(mut pv) = d.preview.lock() {
                *pv = None;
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
pub fn preview_ready(app: &tauri::AppHandle, request: &str, pages: &[organizer::Page]) {
    let d = app.state::<Dropzone>();
    if let Ok(mut last) = d.last.lock() {
        for f in last
            .values_mut()
            .filter(|f| f.id.as_deref() == Some(request))
        {
            f.preview_ids = pages.iter().map(|p| p.batch.id.clone()).collect();
            f.state = "ready".into();
            f.message = "预览已生成 · 点击查看".into();
            f.unread = true;
            f.count = pages.iter().map(|p| p.total as usize).sum();
            f.attention_count = pages
                .iter()
                .map(|p| {
                    ["blocked", "conflict", "error"]
                        .iter()
                        .map(|k| p.counts.get(*k).copied().unwrap_or(0) as usize)
                        .sum::<usize>()
                })
                .sum();
        }
    }
    save_results(app);
    let _ = app.emit("fileflow:dropzone-changed", ());
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenRequest {
    bookmark_id: String,
    request_id: Option<String>,
    preview_ids: Vec<String>,
}
#[tauri::command]
pub fn dropzone_open(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<(), String> {
    let id = id_for(window.label())?;
    let d = app.state::<Dropzone>();
    let last = d.last.lock().map_err(|e| e.to_string())?.clone();
    let f = last.get(&id).cloned().unwrap_or_default();
    drop(last);
    desktop::show(&app);
    app.emit(
        "fileflow:bookmark-open",
        OpenRequest {
            bookmark_id: id,
            request_id: f.id,
            preview_ids: f.preview_ids,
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
        };
        let (layouts, clips) = compute_canvas_layouts(&[b1, b2], &[screen]).unwrap();
        let l1 = &layouts["1"];
        let l2 = &layouts["2"];
        let c1 = clips["1"];
        assert!(l1.width > 250 && l1.height > 150);
        // Visible cards (inside 12px logical vertical padding) must not overlap.
        let pad_v = (12.0 * 1.25_f64).round() as i32;
        let card_h = (126.0 * 1.25_f64).round() as i32;
        assert!(l1.y + pad_v + card_h < l2.y + pad_v);
        assert!(c1.left > 0 && c1.right > l1.width as i32 && c1.bottom > c1.top);
    }
}
