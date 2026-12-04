//! Docked preview bookmarks. Filesystem work remains in the existing authorized input pipeline.
use super::{commands, desktop, input};
use fileflow::{core, organizer, settings};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use tauri::{Emitter, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bookmark {
    pub id: String,
    #[serde(default)]
    pub short_name: String,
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
pub struct Dropzone {
    changes: Mutex<()>,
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
fn first(profile_id: Option<String>) -> Bookmark {
    Bookmark {
        id: "1".into(),
        profile_id,
        short_name: String::new(),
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
            || !(8..=92).contains(&b.position)
        {
            return Err("书签编号、停靠边、颜色或位置无效".into());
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
    validate(&p.bookmarks)?;
    Ok(p)
}
fn store(c: &rusqlite::Connection, p: &mut Preferences) -> Result<(), String> {
    p.profile_id = p.bookmarks.first().and_then(|b| b.profile_id.clone());
    c.execute("INSERT INTO settings VALUES('entry.dropzone',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",
        rusqlite::params![serde_json::to_string(p).map_err(|e|e.to_string())?,core::now()]).map_err(|e|e.to_string())?;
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
#[cfg(test)]
fn slots(items: &[Bookmark], edge: &str, length: f64) -> HashMap<String, f64> {
    slots_expanded(items, edge, length, &HashMap::new())
}
fn slots_expanded(
    items: &[Bookmark],
    edge: &str,
    length: f64,
    expanded: &HashMap<String, bool>,
) -> HashMap<String, f64> {
    let items: Vec<_> = items
        .iter()
        .filter(|b| b.edge == edge && b.visible)
        .collect();
    let extent = |b: &&Bookmark| {
        if expanded.get(&b.id) == Some(&true) {
            if edge == "top" {
                196.
            } else {
                112.
            }
        } else {
            84.
        }
    };
    let total = items.iter().map(extent).sum::<f64>() + 8. * items.len().saturating_sub(1) as f64;
    let start = (length * items.first().map_or(24., |b| b.position as f64) / 100. - 42.)
        .clamp(16., (length - total - 16.).max(16.));
    let mut result = HashMap::new();
    let mut offset = start;
    for b in &items {
        result.insert(b.id.clone(), offset);
        offset += extent(b) + 8.;
    }
    result
}
fn geometry(
    edge: &str,
    expanded: bool,
    area: (f64, f64, f64, f64),
    slot: f64,
) -> (f64, f64, f64, f64) {
    let (ax, ay, aw, ah) = area;
    let (w, h) = if expanded {
        (196., 112.)
    } else if edge == "top" {
        (84., 34.)
    } else {
        (34., 84.)
    };
    let (x, y) = match edge {
        "left" => (ax, ay + slot),
        "top" => (ax + slot, ay),
        _ => (ax + aw - w, ay + slot),
    };
    (
        x.clamp(ax, (ax + aw - w).max(ax)),
        y.clamp(ay, (ay + ah - h).max(ay)),
        w,
        h,
    )
}
fn place(
    app: &tauri::AppHandle,
    p: &Preferences,
    b: &Bookmark,
    expanded: bool,
) -> Result<(), String> {
    let Some(w) = app.get_webview_window(&label(&b.id)) else {
        return Ok(());
    };
    let monitors = w.available_monitors().map_err(|e| e.to_string())?;
    let primary = w
        .primary_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("未找到主显示器")?;
    let monitor = b
        .monitor
        .as_ref()
        .and_then(|id| monitors.iter().find(|m| m.name() == Some(id)))
        .unwrap_or(&primary);
    let scale = monitor.scale_factor();
    let a = monitor.work_area();
    let area = (
        a.position.x as f64 / scale,
        a.position.y as f64 / scale,
        a.size.width as f64 / scale,
        a.size.height as f64 / scale,
    );
    let available = if b.edge == "top" { area.2 } else { area.3 };
    let monitor_name = monitor.name();
    let group: Vec<_> = p
        .bookmarks
        .iter()
        .filter(|item| {
            let selected = item
                .monitor
                .as_ref()
                .and_then(|id| monitors.iter().find(|m| m.name() == Some(id)))
                .unwrap_or(&primary);
            selected.name() == monitor_name
        })
        .cloned()
        .collect();
    let count = group
        .iter()
        .filter(|item| item.visible && item.edge == b.edge)
        .count();
    if count as f64 * 84. + count.saturating_sub(1) as f64 * 8. + 32. > available {
        return Err("当前屏幕的同侧空间不足，请减少书签或换一个停靠边".into());
    }
    let mut expansion = app
        .state::<Dropzone>()
        .expanded
        .lock()
        .map_err(|e| e.to_string())?
        .clone();
    expansion.insert(b.id.clone(), expanded);
    let needed = group
        .iter()
        .filter(|item| item.visible && item.edge == b.edge)
        .map(|item| {
            if expansion.get(&item.id) == Some(&true) {
                if b.edge == "top" {
                    196.
                } else {
                    112.
                }
            } else {
                84.
            }
        })
        .sum::<f64>()
        + count.saturating_sub(1) as f64 * 8.
        + 32.;
    if needed > available {
        return Err("当前屏幕展开空间不足，请先收起其他书签或调整停靠边".into());
    }
    let slot = slots_expanded(&group, &b.edge, available, &expansion)
        .get(&b.id)
        .copied()
        .unwrap_or(16.);
    let (x, y, width, height) = geometry(&b.edge, expanded, area, slot);
    // Physical bounds shrink too: no invisible, expanded hit target remains on the desktop.
    w.set_size(tauri::PhysicalSize::new(
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    ))
    .map_err(|e| e.to_string())?;
    w.set_position(tauri::PhysicalPosition::new(
        (x * scale).round() as i32,
        (y * scale).round() as i32,
    ))
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn sync(app: &tauri::AppHandle, p: &Preferences) -> Result<(), String> {
    let d = app.state::<Dropzone>();
    d.expanded.lock().map_err(|e| e.to_string())?.clear();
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
            .title(format!("FileFlow · 投递书签 {id}"))
            .initialization_script(
                "Object.defineProperty(window,'__FILEFLOW_SURFACE__',{value:'dropzone'});",
            )
            .inner_size(34., 84.)
            .resizable(false)
            .decorations(false)
            .focused(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .transparent(true)
            .visible(false)
            .build()
            .map_err(|e| format!("无法打开投递书签：{e}"))?;
        }
        if let Some(w) = app.get_webview_window(&label(id)) {
            d.expanded
                .lock()
                .map_err(|e| e.to_string())?
                .insert(id.into(), false);
            if show {
                place(app, p, item.unwrap(), false)?;
                w.show().map_err(|e| e.to_string())?;
            } else {
                w.hide().map_err(|e| e.to_string())?;
            }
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
pub fn start(app: &tauri::AppHandle) {
    app.manage(Dropzone {
        changes: Mutex::new(()),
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
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if check_running(&watcher).is_err() {
                break;
            }
            let Some(main) = watcher.get_webview_window("main") else {
                break;
            };
            let Ok(monitors) = main.available_monitors() else {
                continue;
            };
            let fingerprint = format!("{monitors:?}");
            if previous.is_empty() {
                previous = fingerprint;
                continue;
            }
            if previous != fingerprint {
                previous = fingerprint;
                if let Err(e) = restore(&watcher) {
                    let _ = watcher.emit("fileflow:input-error", e);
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
        if visible {
            for b in &mut p.bookmarks {
                b.visible = true;
            }
        }
        apply(&a, &c, &mut p)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("fileflow:dropzone-changed", ());
    Ok(())
}
fn status(app: &tauri::AppHandle, id: &str) -> Result<Status, String> {
    let c = commands::open_db(app)?;
    let p = preferences(&c)?;
    let profiles = organizer::profiles(&c)?
        .into_iter()
        .map(|p| ProfileChoice {
            id: p.id,
            name: p.name,
            enabled: p.enabled,
        })
        .collect();
    let d = app.state::<Dropzone>();
    let last = d.last.lock().map_err(|e| e.to_string())?.clone();
    let expanded = d.expanded.lock().map_err(|e| e.to_string())?.clone();
    let bookmarks: Vec<_> = p
        .bookmarks
        .iter()
        .map(|b| {
            let f = last.get(&b.id).cloned().unwrap_or_default();
            BookmarkStatus {
                bookmark: b.clone(),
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
    let id = if is_bookmark(window.label()) {
        id_for(window.label())?
    } else {
        "1".into()
    };
    status(&app, &id)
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
) -> Result<(), String> {
    let id = id_for(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        let d = app.state::<Dropzone>();
        let _guard = d.changes.lock().map_err(|e| e.to_string())?;
        check_running(&app)?;
        let p = preferences(&commands::open_db(&app)?)?;
        let b = p
            .bookmarks
            .iter()
            .find(|b| b.id == id)
            .ok_or("书签已移除")?;
        if p.visible && b.visible {
            place(&app, &p, b, expanded)?;
            d.expanded
                .lock()
                .map_err(|e| e.to_string())?
                .insert(id, expanded);
            let expansion = d.expanded.lock().map_err(|e| e.to_string())?.clone();
            for other in p
                .bookmarks
                .iter()
                .filter(|other| other.id != b.id && other.visible)
            {
                place(&app, &p, other, *expansion.get(&other.id).unwrap_or(&false))?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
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
        if d.last
            .lock()
            .map_err(|e| e.to_string())?
            .get(&selected)
            .is_some_and(|f| matches!(f.state.as_str(), "processing" | "authorization"))
        {
            return Err("请先在主窗口完成上次投递的检查".into());
        }
        let proposal = input::propose_with_profile(&a, paths, Some(profile), "floatingDrop")?;
        d.last.lock().map_err(|e| e.to_string())?.insert(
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
        desktop::show(&a);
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
    fn expanded_slots_reserve_their_real_extent_in_both_orientations() {
        for edge in ["right", "top"] {
            let items: Vec<_> = (1..=4)
                .map(|id| Bookmark {
                    id: id.to_string(),
                    edge: edge.into(),
                    ..first(None)
                })
                .collect();
            let expanded = HashMap::from([("1".into(), true)]);
            let slots = slots_expanded(&items, edge, 1000., &expanded);
            let extent = if edge == "top" { 196. } else { 112. };
            assert!(slots["2"] >= slots["1"] + extent + 8.);
            assert!(slots["4"] + 84. <= 984.);
        }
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
    fn four_equal_positions_are_separated_and_geometry_stays_in_negative_origin_work_area() {
        let items: Vec<_> = (1..=4)
            .map(|id| Bookmark {
                id: id.to_string(),
                ..first(None)
            })
            .collect();
        let s = slots(&items, "right", 720.);
        let mut v: Vec<_> = s.values().copied().collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!(v.windows(2).all(|p| p[1] - p[0] >= 84.));
        assert!(v[0] >= 16. && v[3] + 84. <= 704.);
        for edge in ["left", "right", "top"] {
            for expanded in [false, true] {
                let (x, y, w, h) = geometry(edge, expanded, (-1920., -200., 1920., 1040.), 10000.);
                assert!(x >= -1920. && y >= -200. && x + w <= 0. && y + h <= 840.);
                if !expanded {
                    assert_eq!(w * h, 2856.);
                }
            }
        }
    }
}
