use serde::Serialize;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    installed: bool,
    needs_update: bool,
    command: Option<String>,
}
const BASE: &str = "Software\\Classes";
#[cfg(windows)]
mod registry {
    use super::*;
    use std::{path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    };
    const OWNER: &str = "app.fileflow.desktop";
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn open(path: &str, create: bool) -> Result<Option<Key>, String> {
        let mut key = ptr::null_mut();
        let p = wide(path);
        let code = unsafe {
            if create {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    p.as_ptr(),
                    0,
                    ptr::null(),
                    0,
                    KEY_READ | KEY_WRITE,
                    ptr::null(),
                    &mut key,
                    ptr::null_mut(),
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, KEY_READ, &mut key)
            }
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if code != ERROR_SUCCESS {
            return Err(format!("无法访问当前用户右键菜单配置：系统错误{code}"));
        }
        Ok(Some(Key(key)))
    }
    fn get(key: &Key, name: &str) -> Result<Option<String>, String> {
        let name = wide(name);
        let mut kind = 0;
        let mut len = 0;
        let code = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut len,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if code != 0 || kind != REG_SZ || len > 32768 {
            return Err("右键菜单配置格式无效".into());
        }
        let mut bytes = vec![0u16; (len as usize).div_ceil(2) + 1];
        let code = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                bytes.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if code != 0 {
            return Err(format!("读取右键菜单失败：{code}"));
        }
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf16(&bytes[..end])
            .map(Some)
            .map_err(|e| e.to_string())
    }
    fn set(key: &Key, name: &str, value: &str) -> Result<(), String> {
        let name = wide(name);
        let value = wide(value);
        let code = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if code == 0 {
            Ok(())
        } else {
            Err(format!("保存右键菜单失败：{code}"))
        }
    }
    fn entries(base: &str) -> Vec<(String, &'static str)> {
        vec![
            (format!("{base}\\*\\shell\\FileFlow.Organize"), "%1"),
            (
                format!("{base}\\Directory\\shell\\FileFlow.Organize"),
                "%1\\.",
            ),
            (
                format!("{base}\\Directory\\Background\\shell\\FileFlow.Organize"),
                "%V\\.",
            ),
        ]
    }
    fn command(exe: &Path, arg: &str) -> String {
        format!("\"{}\" --context-menu -- \"{arg}\"", exe.display())
    }
    pub fn status_at(base: &str, exe: &Path) -> Result<Status, String> {
        let mut installed = 0;
        let mut needs_update = false;
        let mut saved = None;
        for (path, arg) in entries(base) {
            if let Some(key) = open(&path, false)? {
                if get(&key, "FileFlowOwner")?.as_deref() == Some(OWNER) {
                    installed += 1;
                    let cmd = open(&format!("{path}\\command"), false)?
                        .map(|k| get(&k, ""))
                        .transpose()?
                        .flatten();
                    needs_update |= cmd.as_deref() != Some(command(exe, arg).as_str());
                    if saved.is_none() {
                        saved = cmd;
                    }
                }
            }
        }
        Ok(Status {
            installed: installed == 3,
            needs_update: needs_update || installed > 0 && installed < 3,
            command: saved,
        })
    }
    pub fn install_at(base: &str, exe: &Path) -> Result<(), String> {
        for (path, _) in entries(base) {
            if let Some(key) = open(&path, false)? {
                if get(&key, "FileFlowOwner")?.as_deref() != Some(OWNER) {
                    return Err("发现非FileFlow所有的同名菜单项，未覆盖".into());
                }
            }
        }
        for (path, arg) in entries(base) {
            let key = open(&path, true)?.ok_or("无法创建菜单项")?;
            set(&key, "FileFlowOwner", OWNER)?;
            set(&key, "", "使用 FileFlow 整理")?;
            set(&key, "Icon", &format!("\"{}\",0", exe.display()))?;
            set(&key, "MultiSelectModel", "Document")?;
            let sub = open(&format!("{path}\\command"), true)?.ok_or("无法创建菜单命令")?;
            set(&sub, "", &command(exe, arg))?;
        }
        Ok(())
    }
    pub fn remove_at(base: &str) -> Result<(), String> {
        for (path, _) in entries(base) {
            if let Some(key) = open(&path, false)? {
                if get(&key, "FileFlowOwner")?.as_deref() != Some(OWNER) {
                    return Err("同名菜单项不属于FileFlow，未移除".into());
                }
                drop(key);
                let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&path).as_ptr()) };
                if code != 0 && code != ERROR_FILE_NOT_FOUND {
                    return Err(format!("移除菜单失败：{code}"));
                }
            }
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn chinese_registration_roundtrip_is_isolated_and_ownership_checked() {
            let base = format!("Software\\FileFlow.Tests\\{}", uuid::Uuid::new_v4());
            let exe = Path::new(r"D:\中文 目录\FileFlow.exe");
            install_at(&base, exe).unwrap();
            let status = status_at(&base, exe).unwrap();
            assert!(status.installed && !status.needs_update);
            assert!(status.command.unwrap().contains("--context-menu --"));
            assert!(
                status_at(&base, Path::new(r"D:\另一个位置\FileFlow.exe"))
                    .unwrap()
                    .needs_update
            );
            remove_at(&base).unwrap();
            assert!(!status_at(&base, exe).unwrap().installed);
            let path = entries(&base)[0].0.clone();
            let key = open(&path, true).unwrap().unwrap();
            set(&key, "FileFlowOwner", "someone-else").unwrap();
            drop(key);
            assert!(install_at(&base, exe).is_err());
            assert!(remove_at(&base).is_err());
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&base).as_ptr()) };
        }
    }
}
#[tauri::command]
pub fn shell_status() -> Result<Status, String> {
    #[cfg(windows)]
    {
        registry::status_at(BASE, &std::env::current_exe().map_err(|e| e.to_string())?)
    }
    #[cfg(not(windows))]
    {
        Err("资源管理器右键菜单仅支持Windows".into())
    }
}
#[tauri::command]
pub fn shell_install(confirmed: bool) -> Result<Status, String> {
    if !confirmed {
        return Err("请确认安装当前用户的FileFlow右键菜单".into());
    }
    #[cfg(windows)]
    {
        registry::install_at(BASE, &std::env::current_exe().map_err(|e| e.to_string())?)?;
        shell_status()
    }
    #[cfg(not(windows))]
    {
        Err("仅支持Windows".into())
    }
}
#[tauri::command]
pub fn shell_remove(confirmed: bool) -> Result<Status, String> {
    if !confirmed {
        return Err("请确认移除FileFlow右键菜单".into());
    }
    #[cfg(windows)]
    {
        registry::remove_at(BASE)?;
        shell_status()
    }
    #[cfg(not(windows))]
    {
        Err("仅支持Windows".into())
    }
}
