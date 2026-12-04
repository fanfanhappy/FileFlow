//! Current-user SendTo shortcut. Never overwrites or removes another owner's link.
use fileflow::{core, maintenance, secure};
use serde::Serialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
        UI::Shell::*,
    },
};
const NAME: &str = "使用 FileFlow 整理.lnk";
const OWNER: &str = "FileFlow.SendTo.v1 · 只生成预览";
const ARGS: &str = "--send-to --";
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub installed: bool,
    pub needs_update: bool,
    pub conflict: bool,
    pub directory: String,
}
struct Com(bool);
impl Com {
    fn new() -> Result<Self, String> {
        let h = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if h.is_ok() {
            Ok(Self(true))
        } else if h.0 as u32 == 0x80010106 {
            Ok(Self(false))
        } else {
            Err(format!("无法初始化发送到接口：{h:?}"))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn win(e: windows::core::Error) -> String {
    format!("发送到快捷方式处理失败：{e}")
}
fn serialize_link(exe: &Path) -> Result<Vec<u8>, String> {
    let _com = Com::new()?;
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(win)?;
        link.SetPath(PCWSTR(wide(&exe.to_string_lossy()).as_ptr()))
            .map_err(win)?;
        link.SetArguments(PCWSTR(wide(ARGS).as_ptr()))
            .map_err(win)?;
        link.SetDescription(PCWSTR(wide(OWNER).as_ptr()))
            .map_err(win)?;
        link.SetIconLocation(PCWSTR(wide(&exe.to_string_lossy()).as_ptr()), 0)
            .map_err(win)?;
        let persist: IPersistStream = link.cast().map_err(win)?;
        let stream = CreateStreamOnHGlobal(Default::default(), true).map_err(win)?;
        persist.Save(&stream, true).map_err(win)?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).map_err(win)?;
        if stat.cbSize > 1024 * 1024 {
            return Err("快捷方式数据异常，已停止写入".into());
        }
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(win)?;
        let mut bytes = vec![0u8; stat.cbSize as usize];
        let mut read = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut read),
            )
            .ok()
            .map_err(win)?;
        if read as usize != bytes.len() {
            return Err("快捷方式读取不完整".into());
        }
        Ok(bytes)
    }
}
fn inspect(bytes: &[u8]) -> Result<(String, String, String), String> {
    let _com = Com::new()?;
    unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true).map_err(win)?;
        let mut written = 0;
        stream
            .Write(
                bytes.as_ptr().cast(),
                bytes.len() as u32,
                Some(&mut written),
            )
            .ok()
            .map_err(win)?;
        if written as usize != bytes.len() {
            return Err("快捷方式读取不完整".into());
        }
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(win)?;
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(win)?;
        let persist: IPersistStream = link.cast().map_err(win)?;
        persist.Load(&stream).map_err(win)?;
        let mut description = vec![0u16; 2048];
        link.GetDescription(&mut description).map_err(win)?;
        let mut target = vec![0u16; 32768];
        link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .map_err(win)?;
        let mut args = vec![0u16; 2048];
        link.GetArguments(&mut args).map_err(win)?;
        let decode = |v: &[u16]| {
            String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(v.len())])
        };
        Ok((decode(&description), decode(&target), decode(&args)))
    }
}
fn read_file(file: &mut std::fs::File) -> Result<Vec<u8>, String> {
    secure::ensure_primary_stream_only(file)?;
    let mut bytes = vec![];
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("同名快捷方式过大，未修改".into());
    }
    Ok(bytes)
}
fn normalized(path: &str) -> String {
    path.strip_prefix(r"\\?\").unwrap_or(path).to_lowercase()
}
pub fn status_at(directory: &Path, exe: &Path) -> Result<Status, String> {
    let directory = core::authorized(directory)?;
    let guard = secure::pin_root(&directory)?;
    let mut status = Status {
        installed: false,
        needs_update: false,
        conflict: false,
        directory: directory.to_string_lossy().into(),
    };
    match std::fs::symlink_metadata(directory.join(NAME)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(status),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    let result = (|| {
        let (_parent, mut file) = secure::lock_file(&guard, NAME, false)?;
        inspect(&read_file(&mut file.file)?)
    })();
    match result {
        Ok((owner, target, args)) if owner == OWNER => {
            status.installed = true;
            status.needs_update =
                normalized(&target) != normalized(&exe.to_string_lossy()) || args != ARGS;
        }
        _ => status.conflict = true,
    };
    Ok(status)
}
pub fn change_at(
    directory: &Path,
    exe: &Path,
    install: bool,
    confirmed: bool,
) -> Result<Status, String> {
    if !confirmed {
        return Err("请确认变更当前用户的发送到入口".into());
    }
    let directory = core::authorized(directory)?;
    let guard = secure::pin_root(&directory)?;
    let bytes = if install {
        Some(serialize_link(exe)?)
    } else {
        None
    };
    match std::fs::symlink_metadata(directory.join(NAME)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
        Ok(_) => {
            let (_parent, mut file) = secure::lock_file(&guard, NAME, true)?;
            let (owner, _, _) = inspect(&read_file(&mut file.file)?)
                .map_err(|_| "同名文件不是FileFlow快捷方式，未修改")?;
            if owner != OWNER {
                return Err("同名快捷方式不属于FileFlow，未覆盖或移除".into());
            }
            secure::delete_handle(&file.file)?;
        }
    }
    if let Some(bytes) = bytes {
        maintenance::write_new(&directory.join(NAME), &bytes)?;
    }
    status_at(&directory, exe)
}
fn location(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("FILEFLOW_DEV_SENDTO_DIR") {
        let p = PathBuf::from(p);
        let data = super::data_directory(app)?;
        let canon = core::authorized(&p)?;
        if !canon.starts_with(&data) {
            return Err("开发发送到目录必须位于隔离应用数据目录内".into());
        }
        return Ok(canon);
    }
    let _ = app;
    let _com = Com::new()?;
    unsafe {
        let value = SHGetKnownFolderPath(&FOLDERID_SendTo, KF_FLAG_DEFAULT, None).map_err(win)?;
        let path = PathBuf::from(value.to_string().map_err(|_| "发送到路径不是有效Unicode")?);
        CoTaskMemFree(Some(value.0.cast()));
        core::authorized(&path)
    }
}
#[tauri::command]
pub async fn sendto_status(app: tauri::AppHandle) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || {
        status_at(
            &location(&app)?,
            &std::env::current_exe().map_err(|e| e.to_string())?,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn sendto_change(
    install: bool,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || {
        change_at(
            &location(&app)?,
            &std::env::current_exe().map_err(|e| e.to_string())?,
            install,
            confirmed,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn sendto_open(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        super::authorization_commands::open_directory(&location(&app)?)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_shortcut_roundtrip_updates_and_removes_only_owned_link() {
        let d = tempfile::tempdir().unwrap();
        let a = Path::new(r"D:\中文 目录\FileFlow.exe");
        assert!(change_at(d.path(), a, true, false).is_err());
        assert!(!status_at(d.path(), a).unwrap().installed);
        assert!(change_at(d.path(), a, true, true).unwrap().installed);
        assert!(!status_at(d.path(), a).unwrap().needs_update);
        let b = Path::new(r"D:\版本 2\FileFlow.exe");
        assert!(status_at(d.path(), b).unwrap().needs_update);
        assert!(!change_at(d.path(), b, true, true).unwrap().needs_update);
        assert!(!change_at(d.path(), b, false, true).unwrap().installed);
    }
    #[test]
    fn foreign_or_corrupted_shortcut_is_never_overwritten_or_removed() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(NAME);
        std::fs::write(&p, b"foreign link bytes").unwrap();
        let exe = Path::new(r"D:\FileFlow.exe");
        assert!(status_at(d.path(), exe).unwrap().conflict);
        assert!(change_at(d.path(), exe, true, true).is_err());
        assert!(change_at(d.path(), exe, false, true).is_err());
        assert_eq!(std::fs::read(p).unwrap(), b"foreign link bytes");
    }
}
