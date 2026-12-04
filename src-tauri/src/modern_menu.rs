//! Packaged IExplorerCommand registration. No certificate trust or developer-mode changes.
use fileflow::{core, secure};
use serde::Serialize;
use std::path::{Path, PathBuf};
use windows::{
    core::{HSTRING, PCWSTR},
    Foundation::Uri,
    Management::Deployment::{AddPackageOptions, PackageManager},
    Win32::{Storage::Packaging::Appx::*, System::Com::*, UI::Shell::SHCreateStreamOnFileEx},
};
struct Apartment(bool);
impl Apartment {
    fn new() -> Result<Self, String> {
        let h = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if h.is_ok() {
            Ok(Self(true))
        } else if h.0 as u32 == 0x80010106 {
            Ok(Self(false))
        } else {
            Err(format!("无法初始化现代菜单接口：{h:?}"))
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
const NAME: &str = "FileFlow.ContextMenu";
const PUBLISHER: &str = "CN=FileFlow";
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub supported: bool,
    pub extension_ready: bool,
    pub package_ready: bool,
    pub installed: bool,
    pub needs_update: bool,
    pub message: String,
}
fn err(e: windows::core::Error) -> String {
    format!("现代菜单处理失败：{e}")
}
fn normal(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_lowercase()
}
fn uri(p: &Path) -> Result<Uri, String> {
    let s = p.to_string_lossy();
    let path = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else {
        PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
    };
    let value = url::Url::from_file_path(path).map_err(|_| "安装路径不是有效文件位置")?;
    Uri::CreateUri(&HSTRING::from(value.as_str())).map_err(err)
}
fn directory() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(Path::to_path_buf)
        .ok_or("无法定位程序目录".into())
}
fn supported() -> bool {
    #[repr(C)]
    struct Version {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(v: *mut Version) -> i32;
    }
    let mut v = Version {
        size: std::mem::size_of::<Version>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service: [0; 128],
    };
    unsafe { RtlGetVersion(&mut v) == 0 && v.build >= 22000 }
}
fn packages(manager: &PackageManager) -> Result<Vec<windows::ApplicationModel::Package>, String> {
    Ok(manager
        .FindPackagesByUserSecurityIdNamePublisher(
            &HSTRING::new(),
            &HSTRING::from(NAME),
            &HSTRING::from(PUBLISHER),
        )
        .map_err(err)?
        .into_iter()
        .collect())
}
fn regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !core::special(&m))
}
fn state(root: &Path) -> Result<Status, String> {
    let _apartment = Apartment::new()?;
    let extension_ready = regular(&root.join("FileFlow.Shell.dll"));
    let package_ready = regular(&root.join("modern/FileFlow.identity.msix"));
    let supported = supported();
    let manager = PackageManager::new().map_err(err)?;
    let installed = packages(&manager)?;
    let needs_update = installed.iter().any(|p| {
        p.EffectiveExternalPath()
            .map(|v| normal(Path::new(&v.to_string())) != normal(root))
            .unwrap_or(true)
    });
    Ok(Status {
        supported,
        extension_ready,
        package_ready,
        installed: !installed.is_empty(),
        needs_update,
        message: if !supported {
            "现代一级菜单仅适用于Windows 11"
        } else if !installed.is_empty() && needs_update {
            "注册位置与当前程序不一致，请从新版本重新安装"
        } else if !installed.is_empty() {
            "现代菜单已注册；资源管理器的实际显示请另行核对"
        } else if !extension_ready {
            "未找到现代菜单扩展，请使用完整发布包"
        } else if !package_ready {
            "扩展已提供，正式安装还需要受信任的签名身份包"
        } else {
            "签名身份包已放置，可确认安装；Windows将校验签名"
        }
        .into(),
    })
}
fn validate_package(path: &Path) -> Result<(), String> {
    let _apartment = Apartment::new()?;
    let parent = path.parent().ok_or("身份包路径无效")?;
    let root = secure::pin_root(parent)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("身份包名称无效")?;
    let (_p, file) = secure::lock_file(&root, name, false)?;
    if file.file.metadata().map_err(|e| e.to_string())?.len() > 10 * 1024 * 1024 {
        return Err("身份包超过10MB，未安装".into());
    }
    unsafe {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let stream = SHCreateStreamOnFileEx(
            PCWSTR(wide.as_ptr()),
            (STGM_READ | STGM_SHARE_DENY_WRITE).0,
            0,
            false,
            None,
        )
        .map_err(err)?;
        let factory: IAppxFactory =
            CoCreateInstance(&AppxFactory, None, CLSCTX_INPROC_SERVER).map_err(err)?;
        let reader = factory.CreatePackageReader(&stream).map_err(err)?;
        let id = reader
            .GetManifest()
            .map_err(err)?
            .GetPackageId()
            .map_err(err)?;
        let name = id.GetName().map_err(err)?;
        let publisher = id.GetPublisher().map_err(err)?;
        let values = (name.to_string(), publisher.to_string());
        CoTaskMemFree(Some(name.0.cast()));
        CoTaskMemFree(Some(publisher.0.cast()));
        if values.0.map_err(|_| "身份包名称无效")? != NAME
            || values.1.map_err(|_| "身份包发布者无效")? != PUBLISHER
        {
            return Err("该身份包不属于FileFlow，未安装".into());
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn modern_menu_status() -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || state(&directory()?))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn modern_menu_change(install: bool, confirmed: bool) -> Result<Status, String> {
    if !confirmed {
        return Err("请确认变更当前用户的现代菜单入口".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _apartment = Apartment::new()?;
        let root = directory()?;
        let root = core::authorized(&root)?;
        let _guard = secure::pin_root(&root)?;
        let status = state(&root)?;
        if !status.supported {
            return Err("仅支持Windows 11现代菜单".into());
        }
        let manager = PackageManager::new().map_err(err)?;
        if install {
            if !status.package_ready || !status.extension_ready {
                return Err("需要完整扩展和受信任的签名身份包，当前安装条件未满足".into());
            }
            let folder = secure::pin_root(&root.join("modern"))?;
            let (_parent, _file) = secure::lock_file(&folder, "FileFlow.identity.msix", false)?;
            let path = folder.path.join("FileFlow.identity.msix");
            validate_package(&path)?;
            let options = AddPackageOptions::new().map_err(err)?;
            options.SetExternalLocationUri(&uri(&root)?).map_err(err)?;
            let result = manager
                .AddPackageByUriAsync(&uri(&path)?, &options)
                .map_err(err)?
                .join()
                .map_err(|e| {
                    format!("Windows未完成注册，请检查签名及安装条件；原文件未修改：{e}")
                })?;
            if result.ExtendedErrorCode().map_err(err)?.is_err() {
                return Err(format!(
                    "Windows未完成注册：{}",
                    result.ErrorText().map_err(err)?
                ));
            }
        } else {
            for package in packages(&manager)? {
                let result = manager
                    .RemovePackageAsync(&package.Id().map_err(err)?.FullName().map_err(err)?)
                    .map_err(err)?
                    .join()
                    .map_err(err)?;
                if result.ExtendedErrorCode().map_err(err)?.is_err() {
                    return Err("现代菜单移除失败，请关闭相关资源管理器窗口后重试".into());
                }
            }
        }
        state(&root)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_or_foreign_package_never_reaches_deployment() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("FileFlow.identity.msix");
        std::fs::write(&p, b"not a package").unwrap();
        assert!(validate_package(&p).is_err());
        assert_eq!(std::fs::read(p).unwrap(), b"not a package");
    }
}
