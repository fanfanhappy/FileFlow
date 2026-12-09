//! Windows tray and cooperative application shutdown; never performs file mutations.
use super::{commands, State};
use fileflow::{background, settings};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager,
};
#[derive(Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub tray_ready: bool,
    pub window_visible: bool,
    pub monitoring_paused: bool,
    pub quitting: bool,
    pub running: u64,
    pub paused: u64,
    pub stopped: u64,
    pub legacy: u64,
    pub pending: u64,
    pub attention: u64,
    pub error: String,
}
#[cfg(windows)]
fn run_key_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
#[tauri::command]
pub fn autostart_status() -> Result<bool, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        };
        let subkey = run_key_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = run_key_wide("FileFlow");
        let mut hkey: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status != 0 {
            return Ok(false);
        }
        let mut size: u32 = 0;
        let query = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        Ok(query == 0 && size > 0)
    }
    #[cfg(not(windows))]
    Ok(false)
}
#[tauri::command]
pub fn autostart_set(enabled: bool, window: tauri::WebviewWindow) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("请在主窗口修改开机启动设置".into());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        };
        let subkey = run_key_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = run_key_wide("FileFlow");
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            return Err(format!("无法打开当前用户启动项注册表（错误码 {status}）"));
        }
        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --background", exe.display());
            let data = run_key_wide(&cmd);
            let set = unsafe {
                RegSetValueExW(
                    hkey,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast::<u8>(),
                    (data.len() * 2) as u32,
                )
            };
            if set == 0 {
                Ok(true)
            } else {
                Err(format!("写入开机启动项失败（错误码 {set}）"))
            }
        } else {
            let del = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
            // ERROR_FILE_NOT_FOUND (2) means already removed.
            if del == 0 || del == 2 {
                Ok(false)
            } else {
                Err(format!("移除开机启动项失败（错误码 {del}）"))
            }
        };
        unsafe {
            RegCloseKey(hkey);
        }
        res
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("开机自动启动仅支持 Windows".into())
    }
}
pub struct Desktop {
    pub paused: AtomicBool,
    pub quitting: AtomicBool,
    status: Mutex<Status>,
}
pub fn blocked(app: &tauri::AppHandle) -> bool {
    let s = app.state::<Desktop>();
    s.paused.load(Ordering::SeqCst) || s.quitting.load(Ordering::SeqCst)
}
pub fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn request(app: &tauri::AppHandle, exit: bool) {
    if exit {
        show(app);
    }
    let _ = app.emit(
        "fileflow:desktop-request",
        if exit { "exit" } else { "close" },
    );
}
#[tauri::command]
pub fn desktop_status(app: tauri::AppHandle) -> Result<Status, String> {
    let d = app.state::<Desktop>();
    let mut value = d.status.lock().map_err(|e| e.to_string())?.clone();
    value.window_visible = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false));
    value.monitoring_paused = d.paused.load(Ordering::SeqCst);
    value.quitting = d.quitting.load(Ordering::SeqCst);
    Ok(value)
}

#[tauri::command]
pub async fn desktop_action(
    action: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if super::dropzone::is_bookmark(window.label())
        && !matches!(action.as_str(), "show" | "bookmarks")
    {
        return Err("请在主窗口或托盘管理后台监控".into());
    }
    action_internal(action, app).await
}
async fn action_internal(action: String, app: tauri::AppHandle) -> Result<(), String> {
    match action.as_str() {
        "show" => show(&app),
        "bookmarks" => {
            show(&app);
            let _ = app.emit("fileflow:bookmark-settings", ());
        }
        "exit" => request(&app, true),
        "pause" | "resume" => {
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let d = app.state::<Desktop>();
                if d.quitting.load(Ordering::SeqCst) {
                    return Err("正在安全退出，请等待当前操作完成".into());
                }
                let paused = action == "pause";
                // Persist before publishing the gate; a round already acquired may finish.
                let mut status = d.status.lock().map_err(|e| e.to_string())?;
                let c = commands::open_db(&app)?;
                background::set_paused(&c, paused)?;
                d.paused.store(paused, Ordering::SeqCst);
                status.monitoring_paused = paused;
                if status.tray_ready {
                    status.error.clear();
                }
                drop(status);
                let _ = app.emit("fileflow:background-changed", ());
                Ok(())
            })
            .await
            .map_err(|e| e.to_string())??;
        }
        _ => return Err("不支持的后台操作".into()),
    }
    Ok(())
}
#[tauri::command]
pub fn desktop_close(exit: bool, confirmed: bool, app: tauri::AppHandle) -> Result<String, String> {
    let d = app.state::<Desktop>();
    let should_exit = if exit {
        true
    } else {
        let c = commands::open_db(&app)?;
        let value = settings::get(&c)?.values.close_behavior;
        background::close_target(
            &value,
            d.status.lock().map_err(|e| e.to_string())?.tray_ready,
        )?
    };
    if !should_exit {
        app.get_webview_window("main")
            .ok_or("主窗口不可用")?
            .hide()
            .map_err(|e| e.to_string())?;
        return Ok("hidden".into());
    }
    if !confirmed {
        return Ok("confirmExit".into());
    }
    if d.quitting.swap(true, Ordering::SeqCst) {
        return Ok("quitting".into());
    }
    {
        let mut status = d.status.lock().map_err(|e| e.to_string())?;
        status.quitting = true;
    }
    app.state::<State>().cancel.store(true, Ordering::SeqCst);
    let _ = app.emit("fileflow:background-changed", ());
    std::thread::spawn(move || {
        loop {
            let state = app.state::<State>();
            state.cancel.store(true, Ordering::SeqCst);
            // Reserve the task gate before terminating. Existing journaled operations finish first.
            if state
                .busy
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                app.exit(0);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    Ok("quitting".into())
}
pub fn start(app: &tauri::AppHandle) {
    let (paused, error) = match commands::open_db(app).and_then(|c| background::paused(&c)) {
        Ok(v) => (v, String::new()),
        Err(e) => (true, e),
    };
    app.manage(Desktop {
        paused: AtomicBool::new(paused),
        quitting: AtomicBool::new(false),
        status: Mutex::new(Status {
            monitoring_paused: paused,
            error,
            ..Status::default()
        }),
    });
    let build = (|| -> tauri::Result<(
        MenuItem<tauri::Wry>,
        MenuItem<tauri::Wry>,
        MenuItem<tauri::Wry>,
    )> {
        let open = MenuItem::with_id(app, "show", "显示 FileFlow", true, None::<&str>)?;
        let attention_item =
            MenuItem::with_id(app, "attention", "暂无异常与需关注项", false, None::<&str>)?;
        let summary = MenuItem::with_id(app, "summary", "正在读取监控状态…", false, None::<&str>)?;
        let toggle = MenuItem::with_id(app, "toggle", "暂停全部监控", true, None::<&str>)?;
        let exit = MenuItem::with_id(app, "exit", "退出 FileFlow…", true, None::<&str>)?;
        let dropzone = MenuItem::with_id(app, "dropzone", "显示投递书签", true, None::<&str>)?;
        let menu = Menu::with_items(
            app,
            &[&open, &attention_item, &dropzone, &summary, &toggle, &exit],
        )?;
        let mut tray = TrayIconBuilder::with_id("fileflow-background")
            .menu(&menu)
            .tooltip("FileFlow · 后台监控")
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id.as_ref() {
                "show" => show(app),
                "attention" => {
                    show(app);
                    let _ = app.emit("fileflow:open-attention", ());
                }
                "dropzone" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(error) = super::dropzone::set_visibility(app.clone(), true).await
                        {
                            let _ = app.emit("fileflow:input-error", error);
                            show(&app);
                        }
                    });
                }
                "exit" => request(app, true),
                "toggle" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let action = if app.state::<Desktop>().paused.load(Ordering::SeqCst) {
                            "resume"
                        } else {
                            "pause"
                        };
                        if let Err(error) = action_internal(action.into(), app.clone()).await {
                            if let Ok(mut s) = app.state::<Desktop>().status.lock() {
                                s.error = error;
                            }
                            show(&app);
                            let _ = app.emit("fileflow:background-changed", ());
                        }
                    });
                }
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    show(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app)?;
        Ok((summary, toggle, attention_item))
    })();
    let controls = match build {
        Ok(c) => {
            app.state::<Desktop>().status.lock().unwrap().tray_ready = true;
            Some(c)
        }
        Err(e) => {
            app.state::<Desktop>().status.lock().unwrap().error = format!("托盘创建失败：{e}");
            None
        }
    };
    let app = app.clone();
    std::thread::spawn(move || loop {
        if app.state::<Desktop>().quitting.load(Ordering::SeqCst) {
            break;
        }
        if let Ok(c) = commands::open_db(&app) {
            let update = (|| -> Result<Status, String> {
                let d = app.state::<Desktop>();
                let mut value = d.status.lock().map_err(|e| e.to_string())?.clone();
                let monitors = fileflow::folder_monitor::list(&c)?;
                value.running = monitors.iter().filter(|m| m.state == "running").count() as u64;
                value.paused = monitors.iter().filter(|m| m.state == "paused").count() as u64;
                value.stopped = monitors.iter().filter(|m| m.state == "stopped").count() as u64;
                value.legacy = fileflow::organizer::profiles(&c)?
                    .iter()
                    .filter(|p| p.enabled && p.monitor_enabled)
                    .count() as u64;
                value.pending=c.query_row("SELECT (SELECT COUNT(*) FROM batches WHERE status='preview')+(SELECT COUNT(*) FROM queue WHERE state='pending')",[],|r|r.get(0)).or_else(|_|c.query_row("SELECT COUNT(*) FROM batches WHERE status='preview'",[],|r|r.get(0))).map_err(|e|e.to_string())?;
                value.attention = fileflow::attention::summary(&c)
                    .map(|a| a.total)
                    .unwrap_or(0);
                value.monitoring_paused = d.paused.load(Ordering::SeqCst);
                value.quitting = d.quitting.load(Ordering::SeqCst);
                Ok(value)
            })();
            match update {
                Ok(value) => {
                    if let Some((summary, toggle, attention_item)) = &controls {
                        let _ = summary.set_text(format!(
                            "{} · 运行 {} / 暂停 {} / 待确认 {} / 需关注 {}",
                            if value.monitoring_paused {
                                "全部暂停"
                            } else {
                                "监控就绪"
                            },
                            value.running,
                            value.paused,
                            value.pending,
                            value.attention
                        ));
                        let _ = attention_item.set_text(if value.attention > 0 {
                            format!("需关注 {} 项 · 点击查看", value.attention)
                        } else {
                            "暂无异常与需关注项".into()
                        });
                        let _ = attention_item.set_enabled(value.attention > 0);
                        let _ = toggle.set_text(if value.monitoring_paused {
                            "恢复全部监控"
                        } else {
                            "暂停全部监控"
                        });
                    }
                    if let Some(tray) = app.tray_by_id("fileflow-background") {
                        let _ = tray.set_tooltip(Some(format!(
                            "FileFlow · {} · {}个监控 · {}项待确认{}",
                            if value.monitoring_paused {
                                "全部监控已暂停"
                            } else {
                                "后台运行"
                            },
                            value.running,
                            value.pending,
                            if value.attention > 0 {
                                format!(" · 需关注 {}", value.attention)
                            } else {
                                String::new()
                            }
                        )));
                    }
                    if let Ok(mut status) = app.state::<Desktop>().status.lock() {
                        *status = value;
                    }
                }
                Err(error) => {
                    if let Ok(mut status) = app.state::<Desktop>().status.lock() {
                        status.error = error;
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    });
}
