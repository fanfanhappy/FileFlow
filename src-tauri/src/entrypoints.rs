use super::{commands, input, BusyGuard, State};
use fileflow::{
    core,
    external::{self, Invocation, Request},
    organizer,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tauri::Manager;
pub struct InstanceLock {
    _file: File,
}
pub struct Launch {
    pub lock: InstanceLock,
    pub directory: PathBuf,
    pub request: Option<Request>,
    pub background: bool,
}
#[derive(Serialize, Deserialize)]
struct Response {
    error: Option<String>,
    result: Option<serde_json::Value>,
}
fn directory() -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("FILEFLOW_DEV_DATA_DIR") {
        let p = PathBuf::from(p);
        if !p.is_absolute() {
            return Err("开发数据目录必须为绝对路径".into());
        }
        return Ok(p);
    }
    Ok(
        PathBuf::from(std::env::var_os("APPDATA").ok_or("无法确定当前用户应用数据目录")?)
            .join("app.fileflow.desktop"),
    )
}
pub fn lock(dir: &Path) -> Result<InstanceLock, std::io::Error> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    options
        .open(dir.join("fileflow.lock"))
        .map(|file| InstanceLock { _file: file })
}
fn initialize(dir: &Path) -> Result<rusqlite::Connection, String> {
    super::initialize_database(dir).map_err(|e| e.to_string())
}
#[cfg(windows)]
fn attach_parent_console_preserving_redirects() {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE},
        System::Console::{
            AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
            STD_OUTPUT_HANDLE,
        },
    };
    unsafe {
        let orig_out = GetStdHandle(STD_OUTPUT_HANDLE);
        let orig_err = GetStdHandle(STD_ERROR_HANDLE);
        let is_redirected = |h: *mut std::ffi::c_void| {
            !h.is_null()
                && h != INVALID_HANDLE_VALUE
                && matches!(GetFileType(h), FILE_TYPE_DISK | FILE_TYPE_PIPE)
        };
        let out_redir = is_redirected(orig_out);
        let err_redir = is_redirected(orig_err);
        if !out_redir || !err_redir {
            AttachConsole(ATTACH_PARENT_PROCESS);
            if out_redir {
                SetStdHandle(STD_OUTPUT_HANDLE, orig_out);
            }
            if err_redir {
                SetStdHandle(STD_ERROR_HANDLE, orig_err);
            }
        }
    }
}

pub fn launch() -> Result<Option<Launch>, (i32, String)> {
    #[cfg(windows)]
    attach_parent_console_preserving_redirects();
    let mut background = false;
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os()
        .skip(1)
        .filter(|arg| {
            if arg.to_str() == Some("--background") {
                background = true;
                false
            } else {
                true
            }
        })
        .collect();
    let invocation = external::parse(
        raw_args,
        &std::env::current_dir().map_err(|e| (2, e.to_string()))?,
    )
    .map_err(|e| (2, e))?;
    if matches!(invocation, Invocation::Help) {
        println!("{}", external::HELP);
        return Ok(None);
    }
    let dir = directory().map_err(|e| (2, e))?;
    if matches!(invocation, Invocation::Profiles) {
        let path = dir.join("fileflow.db");
        if !path.exists() {
            println!("[{{\"id\":\"default\",\"name\":\"默认方案\",\"enabled\":true}}]");
            return Ok(None);
        }
        let c =
            rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| (2, e.to_string()))?;
        println!(
            "{}",
            serde_json::to_string_pretty(&organizer::profiles(&c).map_err(|e| (2, e))?)
                .map_err(|e| (2, e.to_string()))?
        );
        return Ok(None);
    }
    let Invocation::Open { request, output } = invocation else {
        unreachable!()
    };
    std::fs::create_dir_all(&dir).map_err(|e| (2, e.to_string()))?;
    let dir = core::authorized(&dir).map_err(|e| (2, e))?;
    if !request.paths.is_empty() {
        external::authorization_roots(&request.paths).map_err(|e| (2, e))?;
    }
    if let Some(profile) = request.profile.as_deref() {
        let database = dir.join("fileflow.db");
        if database.exists() {
            let c = rusqlite::Connection::open_with_flags(
                database,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .map_err(|e| (2, e.to_string()))?;
            let has_profiles:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='profiles')",[],|r|r.get(0)).map_err(|e|(2,e.to_string()))?;
            if has_profiles {
                external::resolve_profile(&c, Some(profile)).map_err(|e| (2, e))?;
            } else if !["default", "默认方案"].contains(&profile) {
                return Err((2, "方案不存在，请先在FileFlow中创建方案".into()));
            }
        } else if !["default", "默认方案"].contains(&profile) {
            return Err((2, "方案不存在，请先在FileFlow中创建方案".into()));
        }
    }
    if let Some(path) = &output {
        if path.exists() {
            return Err((2, "JSON输出已存在，请使用新文件名，不会覆盖文件".into()));
        }
        core::authorized(path.parent().ok_or((2, "输出文件缺少目录".into()))?)
            .map_err(|e| (2, e))?;
    }
    match lock(&dir) {
        Ok(lock) => {
            if request.headless {
                let mut c = initialize(&dir).map_err(|e| (2, e))?;
                let pages = external::prepare(
                    &mut c,
                    &request.paths,
                    request.profile.as_deref().unwrap_or("default"),
                    &AtomicBool::new(false),
                )
                .map_err(|e| (2, e))?;
                let result = complete_result(&c, pages).map_err(|e| (2, e))?;
                write_output(output.as_ref().unwrap(), &result).map_err(|e| (2, e))?;
                drop(lock);
                return Ok(None);
            }
            let bg = background && request.paths.is_empty();
            Ok(Some(Launch {
                lock,
                directory: dir,
                request: if request.paths.is_empty() {
                    None
                } else {
                    Some(request)
                },
                background: bg,
            }))
        }
        Err(e) if e.raw_os_error() == Some(32) => forward(&dir, &request, output.as_deref()),
        Err(e) => Err((2, format!("无法锁定数据目录：{e}"))),
    }
}
fn complete_result(
    c: &rusqlite::Connection,
    pages: Vec<organizer::Page>,
) -> Result<serde_json::Value, String> {
    let mut batches = vec![];
    let mut total = 0;
    let mut total_bytes = 0;
    for page in pages {
        let mut rows = vec![];
        let mut offset = 0;
        loop {
            let part = organizer::page(c, &page.batch.id, offset, 500, "all")?;
            let len = part.rows.len();
            total_bytes += serde_json::to_vec(&part.rows)
                .map_err(|e| e.to_string())?
                .len();
            if total_bytes > 64 * 1024 * 1024 {
                return Err("JSON结果超过64MB，请分批处理".into());
            }
            rows.extend(part.rows);
            offset += len as u64;
            total += len;
            if total > 100000 {
                return Err("导出超过100000步，请在桌面预览或分批处理".into());
            }
            if len == 0 || offset >= part.total {
                break;
            }
        }
        batches.push(serde_json::json!({"batch":page.batch,"counts":page.counts,"rows":rows,"total":page.total}));
    }
    Ok(serde_json::json!({"formatVersion":1,"readOnly":true,"executed":false,"batches":batches}))
}
fn write_output(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("JSON结果超过64MB，请分批处理".into());
    }
    fileflow::maintenance::write_new(path, &bytes)?;
    println!("已生成只读预览：{}", path.display());
    Ok(())
}
fn inbox(dir: &Path) -> Result<PathBuf, String> {
    let p = dir.join("entry-inbox");
    std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    core::authorized(&p)
}
fn atomic_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    f.write_all(&bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&temp, path).map_err(|e| e.to_string())
}
fn forward(
    dir: &Path,
    request: &Request,
    output: Option<&Path>,
) -> Result<Option<Launch>, (i32, String)> {
    let inbox = inbox(dir).map_err(|e| (3, e))?;
    let path = inbox.join(format!("{}.request.json", request.id));
    let response = inbox.join(format!("{}.response.json", request.id));
    atomic_json(&path, request).map_err(|e| (3, e))?;
    let timeout = if request.headless { 120 } else { 10 };
    let start = Instant::now();
    loop {
        if response.exists() {
            let result: Response = read_json(&response, 70 * 1024 * 1024).map_err(|e| (3, e))?;
            let _ = std::fs::remove_file(&response);
            if let Some(error) = result.error {
                return Err((2, error));
            }
            if let Some(output) = output {
                write_output(
                    output,
                    &result.result.ok_or((3, "运行中的实例未返回预览".into()))?,
                )
                .map_err(|e| (2, e))?;
            } else {
                println!("请求已转交当前FileFlow窗口，请选择方案并检查预览。");
            }
            return Ok(None);
        }
        // A short-lived headless owner may finish without serving an inbox. Take over safely.
        if let Ok(lock) = lock(dir) {
            if response.exists() {
                drop(lock);
                continue;
            }
            let _ = std::fs::remove_file(&path);
            if request.headless {
                let mut c = initialize(dir).map_err(|e| (2, e))?;
                let pages = external::prepare(
                    &mut c,
                    &request.paths,
                    request.profile.as_deref().unwrap_or("default"),
                    &AtomicBool::new(false),
                )
                .map_err(|e| (2, e))?;
                let result = complete_result(&c, pages).map_err(|e| (2, e))?;
                write_output(output.ok_or((2, "未指定输出路径".into()))?, &result)
                    .map_err(|e| (2, e))?;
                return Ok(None);
            }
            return Ok(Some(Launch {
                lock,
                directory: dir.to_path_buf(),
                request: if request.paths.is_empty() {
                    None
                } else {
                    Some(request.clone())
                },
                background: false,
            }));
        }
        if start.elapsed().as_secs() >= timeout {
            let _ = std::fs::remove_file(&path);
            return Err((if request.headless {4}else{3},"等待现有FileFlow响应超时。请检查运行中的任务；旧版不支持请求转交，请关闭旧版后重试。".into()));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Result<T, String> {
    if core::special(&std::fs::symlink_metadata(path).map_err(|e| e.to_string())?) {
        return Err("请求文件不能是重解析点".into());
    }
    let mut bytes = vec![];
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("请求或响应超过大小上限".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
fn focus(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn start(app: tauri::AppHandle, initial: Option<Request>) {
    if let Some(request) = initial {
        if let Err(e) = input::propose_external(
            &app,
            request.paths,
            request.profile.as_deref(),
            &request.origin,
        ) {
            eprintln!("{e}");
        }
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        if app
            .state::<super::desktop::Desktop>()
            .quitting
            .load(Ordering::SeqCst)
        {
            break;
        }
        let Ok(dir) = super::data_directory(&app) else {
            continue;
        };
        let Ok(inbox) = inbox(&dir) else {
            continue;
        };
        let Ok(files) = std::fs::read_dir(&inbox) else {
            continue;
        };
        for entry in files
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".request.json"))
            .take(128)
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".request.json") else {
                continue;
            };
            if uuid::Uuid::parse_str(id).is_err() {
                continue;
            }
            let path = entry.path();
            let request: Result<Request, _> = read_json(&path, 2 * 1024 * 1024);
            let response = match request {
                Ok(request)
                    if request.id == id
                        && request.paths.len() <= 1000
                        && request.paths.iter().all(|p| p.is_absolute())
                        && ["commandLine", "contextMenu", "sendTo", "modernMenu"]
                            .contains(&request.origin.as_str()) =>
                {
                    if request.headless {
                        if !request.confirm_read || request.paths.is_empty() {
                            Response {
                                error: Some("无界面请求未确认只读访问".into()),
                                result: None,
                            }
                        } else {
                            let s = app.state::<State>();
                            if app
                                .state::<super::desktop::Desktop>()
                                .quitting
                                .load(Ordering::SeqCst)
                                || s.busy.swap(true, Ordering::SeqCst)
                            {
                                continue;
                            }
                            let _guard = BusyGuard(&s.busy);
                            s.cancel.store(false, Ordering::SeqCst);
                            if app
                                .state::<super::desktop::Desktop>()
                                .quitting
                                .load(Ordering::SeqCst)
                            {
                                s.cancel.store(true, Ordering::SeqCst);
                                break;
                            }
                            let result = (|| {
                                let mut c = commands::open_db(&app)?;
                                let pages = external::prepare(
                                    &mut c,
                                    &request.paths,
                                    request.profile.as_deref().unwrap_or("default"),
                                    &s.cancel,
                                )?;
                                complete_result(&c, pages)
                            })();
                            match result {
                                Ok(result) => Response {
                                    error: None,
                                    result: Some(result),
                                },
                                Err(error) => Response {
                                    error: Some(error),
                                    result: None,
                                },
                            }
                        }
                    } else {
                        focus(&app);
                        let result = if request.paths.is_empty() {
                            Ok(())
                        } else {
                            input::propose_external(
                                &app,
                                request.paths,
                                request.profile.as_deref(),
                                &request.origin,
                            )
                        };
                        Response {
                            error: result.err(),
                            result: None,
                        }
                    }
                }
                _ => Response {
                    error: Some("无效的外部预览请求".into()),
                    result: None,
                },
            };
            let _ = atomic_json(&inbox.join(format!("{id}.response.json")), &response);
            let _ = std::fs::remove_file(path);
        }
    });
}
