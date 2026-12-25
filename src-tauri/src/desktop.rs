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
    pub monitor_attention: u64,
    pub monitor_active: bool,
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
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
        };
        let subkey = run_key_wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = run_key_wide("FileFlow");
        let mut hkey: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status != 0 {
            return Ok(false);
        }
        let mut val_type: u32 = 0;
        let mut size: u32 = 0;
        let query = unsafe {
            RegQueryValueExW(
                hkey,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut val_type,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        let enabled = if query == 0 && val_type == REG_SZ && (2..=8192).contains(&size) {
            let mut buf = vec![0u16; (size as usize).div_ceil(2)];
            let mut read_size = size;
            let q2 = unsafe {
                RegQueryValueExW(
                    hkey,
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    &mut val_type,
                    buf.as_mut_ptr().cast::<u8>(),
                    &mut read_size,
                )
            };
            if q2 == 0 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let stored = String::from_utf16_lossy(&buf[..len]);
                std::env::current_exe()
                    .map(|exe| {
                        let expected = format!("\"{}\" --background", exe.display());
                        stored.trim().eq_ignore_ascii_case(&expected)
                    })
                    .unwrap_or(false)
            } else {
                false
            }
        } else {
            false
        };
        unsafe {
            RegCloseKey(hkey);
        }
        Ok(enabled)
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
pub fn hide_to_tray(app: &tauri::AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("主窗口不可用")?;
    let _ = w.set_skip_taskbar(true);
    w.hide().map_err(|e| e.to_string())
}
pub fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_skip_taskbar(false);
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
pub async fn desktop_action(action: String, app: tauri::AppHandle) -> Result<(), String> {
    action_internal(action, app).await
}
async fn action_internal(action: String, app: tauri::AppHandle) -> Result<(), String> {
    match action.as_str() {
        "show" => show(&app),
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
pub(crate) fn begin_quit(app: &tauri::AppHandle) -> Result<String, String> {
    let d = app.state::<Desktop>();
    if d.quitting.swap(true, Ordering::SeqCst) {
        return Ok("quitting".into());
    }
    {
        let mut status = d.status.lock().map_err(|e| e.to_string())?;
        status.quitting = true;
    }
    {
        let state = app.state::<State>();
        state.cancel.store(true, Ordering::SeqCst);
        state.tasks.cancel_all();
    }
    let _ = app.emit("fileflow:background-changed", ());
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let state = app.state::<State>();
            state.cancel.store(true, Ordering::SeqCst);
            state.tasks.cancel_all();
            // Reserve the task gate before terminating. Existing journaled operations finish first.
            if state
                .busy
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                if let Ok(c) = state.db.lock() {
                    let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
                }
                app.exit(0);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    Ok("quitting".into())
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
        hide_to_tray(&app)?;
        return Ok("hidden".into());
    }
    if !confirmed {
        return Ok("confirmExit".into());
    }
    begin_quit(&app)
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
        let menu = Menu::with_items(app, &[&open, &attention_item, &summary, &toggle, &exit])?;
        let mut tray = TrayIconBuilder::with_id("fileflow-background")
            .menu(&menu)
            .tooltip("FileFlow · 后台监控")
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id.as_ref() {
                "show" => show(app),
                "attention" => {
                    show(app);
                    let only_monitor = app
                        .state::<Desktop>()
                        .status
                        .lock()
                        .ok()
                        .is_some_and(|s| s.monitor_attention > 0 && s.attention == s.monitor_attention);
                    let _ = app.emit(
                        if only_monitor {
                            "fileflow:open-monitor"
                        } else {
                            "fileflow:open-attention"
                        },
                        (),
                    );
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
    std::thread::spawn(move || {
        let mut conn: Option<rusqlite::Connection> = None;
        loop {
            if app.state::<Desktop>().quitting.load(Ordering::SeqCst) {
                break;
            }
            if app.state::<State>().compacting.load(Ordering::SeqCst) {
                conn = None;
                std::thread::sleep(std::time::Duration::from_secs(1));
                continue;
            }
            if conn.is_none() {
                conn = commands::open_db(&app).ok();
            }
            if let Some(c) = conn.as_ref() {
                let update = (|| -> Result<Status, String> {
                    let d = app.state::<Desktop>();
                    let mut value = d.status.lock().map_err(|e| e.to_string())?.clone();
                    let monitors = fileflow::folder_monitor::list(c)?;
                    value.running = monitors.iter().filter(|m| m.state == "running").count() as u64;
                    value.paused = monitors.iter().filter(|m| m.state == "paused").count() as u64;
                    value.stopped = monitors.iter().filter(|m| m.state == "stopped").count() as u64;
                    value.legacy = fileflow::organizer::profiles(c)?
                        .iter()
                        .filter(|p| p.enabled && p.monitor_enabled)
                        .count() as u64;
                    value.pending=c.query_row("SELECT (SELECT COUNT(*) FROM batches WHERE status='preview')+(SELECT COUNT(*) FROM queue WHERE state='pending')",[],|r|r.get(0)).or_else(|_|c.query_row("SELECT COUNT(*) FROM batches WHERE status='preview'",[],|r|r.get(0))).map_err(|e|e.to_string())?;
                    let att = fileflow::attention::summary(c).ok();
                    value.monitor_attention =
                        att.as_ref().map(|a| a.monitor_attention).unwrap_or(0);
                    value.attention = att
                        .as_ref()
                        .map(|a| a.total.saturating_add(a.monitor_attention))
                        .unwrap_or(0);
                    value.monitor_active =
                        app.state::<State>().monitor_active.load(Ordering::Relaxed);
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
                        conn = None;
                        if let Ok(mut status) = app.state::<Desktop>().status.lock() {
                            status.error = error;
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    });
}

static LAST_NOTIFY: Mutex<(String, u64)> = Mutex::new((String::new(), 0));

/// Shows a quiet native Windows notification when background monitoring finishes or needs attention.
/// Respects the `desktopNotifications` setting and Windows Focus Assist (`NIIF_RESPECT_QUIET_TIME`).
pub fn notify_monitor(app: &tauri::AppHandle, title: &str, body: &str, click_target: &str) {
    if app.state::<Desktop>().quitting.load(Ordering::SeqCst) {
        return;
    }
    let enabled = commands::open_db(app)
        .ok()
        .and_then(|c| settings::get(&c).ok())
        .map(|s| s.values.desktop_notifications)
        .unwrap_or(true);
    if !enabled {
        return;
    }
    let now = fileflow::core::now();
    let dedup_key = format!("{title}|{body}");
    if let Ok(mut guard) = LAST_NOTIFY.lock() {
        if guard.0 == dedup_key && now.saturating_sub(guard.1) < 15 {
            return;
        }
        *guard = (dedup_key, now);
    }
    #[cfg(windows)]
    {
        let app = app.clone();
        let title = title.to_string();
        let body = body.to_string();
        let target = click_target.to_string();
        let _ = std::thread::Builder::new()
            .name("fileflow-notify".into())
            .spawn(move || show_windows_toast(app, &title, &body, &target));
    }
    #[cfg(not(windows))]
    {
        let _ = (title, body, click_target);
    }
}

#[cfg(windows)]
fn copy_utf16_trunc(src: &str, dst: &mut [u16]) {
    if dst.is_empty() {
        return;
    }
    let max_units = dst.len() - 1;
    let mut i = 0;
    for ch in src.chars() {
        let mut buf = [0u16; 2];
        let encoded = ch.encode_utf16(&mut buf);
        if i + encoded.len() > max_units {
            break;
        }
        for u in encoded.iter().copied() {
            dst[i] = u;
            i += 1;
        }
    }
    dst[i] = 0;
}

#[cfg(windows)]
fn show_windows_toast(app: tauri::AppHandle, title: &str, body: &str, click_target: &str) {
    use std::sync::atomic::AtomicU32;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{
                    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
                    NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIN_BALLOONHIDE,
                    NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW,
                },
                WindowsAndMessaging::{
                    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                    GetWindowLongPtrW, LoadIconW, PeekMessageW, RegisterClassW, SetWindowLongPtrW,
                    TranslateMessage, GWLP_USERDATA, HWND_MESSAGE, IDI_APPLICATION, MSG, PM_REMOVE,
                    WINDOW_EX_STYLE, WINDOW_STYLE, WM_USER, WNDCLASSW,
                },
            },
        },
    };

    const WM_NOTIFY_CB: u32 = WM_USER + 108;
    static NEXT_UID: AtomicU32 = AtomicU32::new(0x4600);
    struct ToastState {
        clicked: AtomicBool,
        closed: AtomicBool,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NOTIFY_CB {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ToastState;
            if !ptr.is_null() {
                let st = &*ptr;
                let event = (lparam.0 as u32) & 0xFFFF;
                if event == NIN_BALLOONUSERCLICK {
                    st.clicked.store(true, Ordering::SeqCst);
                    st.closed.store(true, Ordering::SeqCst);
                } else if event == NIN_BALLOONTIMEOUT || event == NIN_BALLOONHIDE {
                    st.closed.store(true, Ordering::SeqCst);
                }
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    let class_name: Vec<u16> = "FileFlowToastSink\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE::default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        ) else {
            return;
        };
        let toast_state = Box::new(ToastState {
            clicked: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        });
        let state_ptr = Box::into_raw(toast_state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        let uid = NEXT_UID.fetch_add(1, Ordering::Relaxed);
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: uid,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO,
            uCallbackMessage: WM_NOTIFY_CB,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            dwInfoFlags: (if click_target != "none" && title.contains("需要关注") {
                NIIF_WARNING
            } else {
                NIIF_INFO
            }) | NIIF_RESPECT_QUIET_TIME,
            ..Default::default()
        };
        copy_utf16_trunc("FileFlow", &mut nid.szTip);
        copy_utf16_trunc(title, &mut nid.szInfoTitle);
        copy_utf16_trunc(body, &mut nid.szInfo);
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            let started = std::time::Instant::now();
            let mut msg = MSG::default();
            while started.elapsed() < std::time::Duration::from_secs(12)
                && !(*state_ptr).closed.load(Ordering::SeqCst)
                && !app.state::<Desktop>().quitting.load(Ordering::SeqCst)
            {
                while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            if (*state_ptr).clicked.swap(false, Ordering::SeqCst) {
                show(&app);
                if click_target == "monitor" {
                    let _ = app.emit("fileflow:open-monitor", ());
                } else if click_target == "attention" {
                    let _ = app.emit("fileflow:open-attention", ());
                }
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(state_ptr));
    }
}
