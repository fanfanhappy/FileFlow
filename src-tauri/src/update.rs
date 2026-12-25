//! Read-only update manifest checker with Gitee -> GitHub failover and strict domain allowlisting.
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use tauri::{Emitter, Manager};

static LAST_MANIFEST: OnceLock<Mutex<Option<UpdateCheckResult>>> = OnceLock::new();
static LAST_VERIFIED_INSTALLER: OnceLock<Mutex<Option<(PathBuf, String)>>> = OnceLock::new();

fn last_manifest() -> &'static Mutex<Option<UpdateCheckResult>> {
    LAST_MANIFEST.get_or_init(|| Mutex::new(None))
}

fn last_verified_installer() -> &'static Mutex<Option<(PathBuf, String)>> {
    LAST_VERIFIED_INSTALLER.get_or_init(|| Mutex::new(None))
}

const GITEE_PREFIX: &str = "https://gitee.com/iwhat-does-jiaran-eat-today/file-flow/";
const GITHUB_PREFIX: &str = "https://github.com/fanfanhappy/FileFlow/";
const DEFAULT_GITEE_RELEASES: &str =
    "https://gitee.com/iwhat-does-jiaran-eat-today/file-flow/releases";
const DEFAULT_GITHUB_RELEASES: &str = "https://github.com/fanfanhappy/FileFlow/releases/latest";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestDownloads {
    #[serde(default)]
    gitee: String,
    #[serde(default)]
    github: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateManifest {
    version: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    downloads: Option<ManifestDownloads>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub published_at: String,
    pub notes: String,
    pub sha256: String,
    pub source: String,
    pub gitee_url: String,
    pub github_url: String,
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn safe_url(candidate: &str, allowed_prefix: &str, fallback: &str) -> String {
    let trimmed = candidate.trim();
    if trimmed.starts_with(allowed_prefix)
        && trimmed.len() <= 256
        && !trimmed.contains([' ', '"', '\'', '<', '>', '\r', '\n'])
    {
        trimmed.to_string()
    } else {
        fallback.to_string()
    }
}

#[cfg(windows)]
fn winhttp_get_text(host: &str, path: &str) -> Result<String, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let agent = wide(&format!("FileFlow/{}", env!("CARGO_PKG_VERSION")));
    let host_w = wide(host);
    let path_w = wide(path);
    let method_w = wide("GET");

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("无法初始化系统网络会话".into());
        }
        let _session = Handle(session);
        let _ = WinHttpSetTimeouts(session, 4000, 4000, 4000, 5000);

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if connect.is_null() {
            return Err("无法连接到更新服务器".into());
        }
        let _connect = Handle(connect);

        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("无法创建更新请求".into());
        }
        let _request = Handle(request);
        let policy = windows::Win32::Networking::WinHttp::WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = windows::Win32::Networking::WinHttp::WinHttpSetOption(
            Some(request),
            windows::Win32::Networking::WinHttp::WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );

        WinHttpSendRequest(request, None, None, 0, 0, 0)
            .map_err(|_| "发送更新检查请求失败".to_string())?;
        WinHttpReceiveResponse(request, std::ptr::null_mut())
            .map_err(|_| "未收到更新服务器响应".to_string())?;

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|_| "无法读取更新响应状态".to_string())?;
        if status_code != 200 {
            return Err(format!("更新清单返回状态码 {status_code}"));
        }

        let mut body: Vec<u8> = Vec::new();
        const MAX_MANIFEST_BYTES: usize = 64 * 1024;
        loop {
            let mut available: u32 = 0;
            WinHttpQueryDataAvailable(request, &mut available)
                .map_err(|_| "读取更新清单失败".to_string())?;
            if available == 0 {
                break;
            }
            let to_read = (available as usize).min(8192);
            if body.len() + to_read > MAX_MANIFEST_BYTES {
                return Err("更新清单体积异常".into());
            }
            let mut chunk = vec![0u8; to_read];
            let mut downloaded: u32 = 0;
            WinHttpReadData(
                request,
                chunk.as_mut_ptr().cast(),
                to_read as u32,
                &mut downloaded,
            )
            .map_err(|_| "下载更新清单失败".to_string())?;
            if downloaded == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..downloaded as usize]);
        }
        String::from_utf8(body).map_err(|_| "更新清单编码无效".into())
    }
}

#[cfg(not(windows))]
fn winhttp_get_text(_host: &str, _path: &str) -> Result<String, String> {
    Err("在线更新检查仅支持 Windows".into())
}

fn parse_result(raw: &str, source: &str) -> Result<UpdateCheckResult, String> {
    let manifest: UpdateManifest =
        serde_json::from_str(raw).map_err(|_| "更新清单格式无效".to_string())?;
    let current = env!("CARGO_PKG_VERSION").to_string();
    let latest = manifest
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    if parse_semver(&latest).is_none() {
        return Err("更新清单版本号无效".into());
    }
    let dl = manifest.downloads.as_ref();
    let gitee_url = safe_url(
        dl.map(|d| d.gitee.as_str()).unwrap_or(""),
        GITEE_PREFIX,
        DEFAULT_GITEE_RELEASES,
    );
    let github_url = safe_url(
        dl.map(|d| d.github.as_str()).unwrap_or(""),
        GITHUB_PREFIX,
        DEFAULT_GITHUB_RELEASES,
    );
    Ok(UpdateCheckResult {
        has_update: is_newer(&current, &latest),
        current_version: current,
        latest_version: latest,
        published_at: manifest.published_at.chars().take(32).collect(),
        notes: manifest.notes.chars().take(400).collect(),
        sha256: manifest.sha256.trim().chars().take(64).collect(),
        source: source.to_string(),
        gitee_url,
        github_url,
    })
}

#[tauri::command]
pub async fn update_check(window: tauri::WebviewWindow) -> Result<UpdateCheckResult, String> {
    if window.label() != "main" {
        return Err("仅主窗口可检查更新".into());
    }
    tauri::async_runtime::spawn_blocking(|| {
        let sources = [
            (
                "Gitee 国内镜像",
                "gitee.com",
                "/iwhat-does-jiaran-eat-today/file-flow/raw/master/update-manifest.json",
            ),
            (
                "GitHub 官方源",
                "raw.githubusercontent.com",
                "/fanfanhappy/FileFlow/master/update-manifest.json",
            ),
        ];
        let mut last_err = String::new();
        for (label, host, path) in sources {
            match winhttp_get_text(host, path).and_then(|body| parse_result(&body, label)) {
                Ok(res) => {
                    if let Ok(mut guard) = last_manifest().lock() {
                        *guard = Some(res.clone());
                    }
                    return Ok(res);
                }
                Err(err) => last_err = format!("{label}：{err}"),
            }
        }
        Err(format!(
            "暂时无法连接到更新源（已尝试 Gitee 与 GitHub 镜像），请检查网络后重试（{last_err}）"
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn update_open_download(
    channel: String,
    url: Option<String>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可打开下载页面".into());
    }
    let target = match channel.as_str() {
        "gitee" => safe_url(
            url.as_deref().unwrap_or(""),
            GITEE_PREFIX,
            DEFAULT_GITEE_RELEASES,
        ),
        "github" => safe_url(
            url.as_deref().unwrap_or(""),
            GITHUB_PREFIX,
            DEFAULT_GITHUB_RELEASES,
        ),
        _ => return Err("不支持的下载通道".into()),
    };
    #[cfg(windows)]
    {
        super::open_system_url(&target)
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("请手动访问发布页下载更新".into())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadResult {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub channel: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: u64,
    pub channel: String,
}

fn is_valid_sha256(s: &str) -> bool {
    let t = s.trim();
    t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

fn installer_url(channel: &str, version: &str) -> Result<(String, String), String> {
    let clean = version.trim().trim_start_matches(['v', 'V']);
    if parse_semver(clean).is_none() {
        return Err("版本号格式无效".into());
    }
    match channel {
        "gitee" => Ok((
            "gitee.com".into(),
            format!(
                "/iwhat-does-jiaran-eat-today/file-flow/releases/download/v{clean}/FileFlow-{clean}-x64-setup.exe"
            ),
        )),
        "github" => Ok((
            "github.com".into(),
            format!("/fanfanhappy/FileFlow/releases/download/v{clean}/FileFlow-{clean}-x64-setup.exe"),
        )),
        _ => Err("不支持的下载通道".into()),
    }
}

fn create_exclusive_temp_file(dest: &std::path::Path) -> Result<std::fs::File, String> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dest)
            .map_err(|e| format!("无法安全创建临时安装包：{e}"))
    }
    #[cfg(not(windows))]
    {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| format!("无法安全创建临时安装包：{e}"))
    }
}

#[cfg(windows)]
fn winhttp_download_to_file(
    host: &str,
    path: &str,
    dest: &std::path::Path,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(String, u64), String> {
    use sha2::{Digest, Sha256};
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let agent = wide(&format!("FileFlow/{}", env!("CARGO_PKG_VERSION")));
    let host_w = wide(host);
    let path_w = wide(path);
    let method_w = wide("GET");

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("无法初始化系统网络会话".into());
        }
        let _session = Handle(session);
        let _ = WinHttpSetTimeouts(session, 10_000, 15_000, 15_000, 60_000);
        // Never allow HTTPS -> HTTP downgrade on redirect.
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if connect.is_null() {
            return Err("无法连接到下载服务器".into());
        }
        let _connect = Handle(connect);

        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("无法创建下载请求".into());
        }
        let _request = Handle(request);

        WinHttpSendRequest(request, None, None, 0, 0, 0)
            .map_err(|_| "发送下载请求失败".to_string())?;
        WinHttpReceiveResponse(request, std::ptr::null_mut())
            .map_err(|_| "未收到下载服务器响应".to_string())?;

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|_| "无法读取下载状态码".to_string())?;
        if status_code != 200 {
            return Err(format!("安装包下载返回状态码 {status_code}"));
        }

        // Reject login/HTML redirect pages (e.g. Gitee unauthenticated redirect to HTML).
        let mut ct_buf = [0u16; 128];
        let mut ct_len = (ct_buf.len() * 2) as u32;
        if WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_TYPE,
            PCWSTR::null(),
            Some(ct_buf.as_mut_ptr().cast()),
            &mut ct_len,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            let ct = String::from_utf16_lossy(&ct_buf[..(ct_len as usize / 2)]).to_lowercase();
            if ct.contains("text/html") {
                return Err("下载源返回了网页而非安装包（可能需要浏览器登录）".into());
            }
        }

        let mut content_len: u32 = 0;
        let mut cl_len = std::mem::size_of::<u32>() as u32;
        let expected_total = if WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut content_len as *mut u32).cast()),
            &mut cl_len,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            content_len as u64
        } else {
            0
        };

        const MAX_INSTALLER_BYTES: u64 = 150 * 1024 * 1024;
        let mut out = create_exclusive_temp_file(dest)?;
        let mut hasher = Sha256::new();
        let mut total: u64 = 0;
        let mut last_report: u64 = 0;
        let mut header_checked = false;
        let mut first_bytes = Vec::with_capacity(2);
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut available: u32 = 0;
            WinHttpQueryDataAvailable(request, &mut available)
                .map_err(|_| "读取安装包数据失败".to_string())?;
            if available == 0 {
                break;
            }
            let to_read = (available as usize).min(buf.len());
            let mut downloaded: u32 = 0;
            WinHttpReadData(
                request,
                buf.as_mut_ptr().cast(),
                to_read as u32,
                &mut downloaded,
            )
            .map_err(|_| "下载安装包中断".to_string())?;
            if downloaded == 0 {
                break;
            }
            let slice = &buf[..downloaded as usize];
            if !header_checked {
                for &b in slice {
                    if first_bytes.len() < 2 {
                        first_bytes.push(b);
                    }
                }
                if first_bytes.len() >= 2 {
                    header_checked = true;
                    if first_bytes != *b"MZ" {
                        return Err(
                            "下载内容不是有效的 Windows 安装程序（可能被跳转登录页）".into()
                        );
                    }
                }
            }
            total += downloaded as u64;
            if total > MAX_INSTALLER_BYTES {
                return Err("安装包体积超出安全限制（150 MB）".into());
            }
            hasher.update(slice);
            out.write_all(slice)
                .map_err(|e| format!("写入临时安装包失败：{e}"))?;
            if total.saturating_sub(last_report) >= 128 * 1024 {
                last_report = total;
                on_progress(total, expected_total);
            }
        }
        if !header_checked {
            return Err("下载的安装包内容为空".into());
        }
        on_progress(total, expected_total.max(total));
        out.flush().map_err(|e| format!("刷新临时文件失败：{e}"))?;
        Ok((format!("{:x}", hasher.finalize()), total))
    }
}

#[cfg(not(windows))]
fn winhttp_download_to_file(
    _host: &str,
    _path: &str,
    _dest: &std::path::Path,
    _on_progress: impl FnMut(u64, u64),
) -> Result<(String, u64), String> {
    Err("应用内更新下载仅支持 Windows".into())
}

#[tauri::command]
pub async fn update_download_and_verify(
    channel: String,
    version: String,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<UpdateDownloadResult, String> {
    if window.label() != "main" {
        return Err("仅主窗口可下载更新".into());
    }
    let clean_ver = version.trim().trim_start_matches(['v', 'V']).to_string();
    // Always trust the backend-checked manifest SHA-256 rather than frontend IPC input.
    let cached = last_manifest()
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("请先点击「检查更新」获取官方校验清单后再下载")?;
    if cached.latest_version != clean_ver || !is_valid_sha256(&cached.sha256) {
        return Err(
            "更新清单版本不匹配或缺少有效 SHA-256，请重新检查更新或使用浏览器手动下载".into(),
        );
    }
    let current = env!("CARGO_PKG_VERSION");
    if !cached.has_update || !is_newer(current, &clean_ver) {
        return Err("拒绝下载同版本或更低版本的安装包（防止降级安装）".into());
    }
    let expected = cached.sha256.trim().to_ascii_lowercase();
    let channels: Vec<String> = match channel.as_str() {
        "gitee" => vec!["gitee".into(), "github".into()],
        "github" => vec!["github".into()],
        _ => return Err("不支持的下载通道".into()),
    };

    let updates_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录：{e}"))?
        .join("updates");

    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&updates_dir).map_err(|e| format!("无法创建应用更新目录：{e}"))?;
        // Keep the private updates directory pinned across the entire download and rename flow.
        let updates_guard = fileflow::secure::pin_root(&updates_dir)
            .map_err(|e| format!("更新目录安全校验失败：{e}"))?;
        let final_path = updates_guard
            .path
            .join(format!("FileFlow-{clean_ver}-x64-setup.exe"));
        let mut last_err = String::new();
        for ch in channels {
            let (host, path) = installer_url(&ch, &clean_ver)?;
            let part_path = updates_guard.path.join(format!(
                "FileFlow-{clean_ver}-{}.part",
                uuid::Uuid::new_v4()
            ));
            let ch_for_evt = ch.clone();
            let dl = winhttp_download_to_file(&host, &path, &part_path, |downloaded, total| {
                let _ = app.emit(
                    "fileflow:update-progress",
                    UpdateProgress {
                        downloaded,
                        total,
                        channel: ch_for_evt.clone(),
                    },
                );
            });
            match dl {
                Ok((actual_hash, bytes)) => {
                    if actual_hash != expected {
                        let _ = std::fs::remove_file(&part_path);
                        return Err(format!(
                            "安装包 SHA-256 校验未通过（期望 {}…，实际 {}…），已自动删除临时文件",
                            &expected[..12],
                            &actual_hash[..12]
                        ));
                    }
                    if let Ok(meta) = std::fs::symlink_metadata(&final_path) {
                        if fileflow::core::special_path(&final_path, &meta) || !meta.is_file() {
                            let _ = std::fs::remove_file(&part_path);
                            return Err(
                                "更新目标路径存在异常重解析点或非普通文件，已拒绝覆盖".into()
                            );
                        }
                        let _ = std::fs::remove_file(&final_path);
                    }
                    std::fs::rename(&part_path, &final_path)
                        .map_err(|e| format!("无法保存已校验的安装包：{e}"))?;
                    let canonical = std::fs::canonicalize(&final_path)
                        .map_err(|e| format!("无法确认已校验安装包的规范路径：{e}"))?;
                    if !canonical.starts_with(&updates_guard.path) {
                        return Err("安装包最终路径越出应用私有更新目录，已拒绝使用".into());
                    }
                    if let Ok(mut guard) = last_verified_installer().lock() {
                        *guard = Some((canonical.clone(), actual_hash.clone()));
                    }
                    return Ok(UpdateDownloadResult {
                        path: canonical.to_string_lossy().into_owned(),
                        sha256: actual_hash,
                        bytes,
                        channel: ch,
                    });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&part_path);
                    last_err = format!("{ch}：{e}");
                }
            }
        }
        Err(format!(
            "应用内下载失败，请尝试浏览器手动下载（{last_err}）"
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn update_launch_installer(
    path: String,
    confirmed: bool,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可启动安装程序".into());
    }
    if !confirmed {
        return Err("请先确认后再启动安装程序".into());
    }
    let (verified_path, expected_hash) = last_verified_installer()
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("当前会话没有已通过校验的安装包，请重新校验下载")?;
    let canonical_target =
        std::fs::canonicalize(&path).map_err(|_| "安装包文件不存在".to_string())?;
    if canonical_target != verified_path {
        return Err("拒绝启动与本次校验记录不一致的安装包".into());
    }
    // Open with FILE_SHARE_READ only (blocking write/delete) and keep the locked handle
    // alive across process spawn so the installer cannot be swapped after SHA-256 verification.
    #[cfg(windows)]
    let mut file = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&canonical_target)
            .map_err(|e| format!("无法独占锁定安装包进行校验：{e}"))?
    };
    #[cfg(not(windows))]
    let mut file =
        std::fs::File::open(&canonical_target).map_err(|e| format!("无法读取安装包：{e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("无法读取安装包属性：{e}"))?;
    #[cfg(windows)]
    let unsafe_reparse = fileflow::core::handle_is_unsafe_reparse(&file, &meta);
    #[cfg(not(windows))]
    let unsafe_reparse = fileflow::core::special(&meta);
    if unsafe_reparse || !meta.is_file() {
        return Err("安装程序为符号链接或异常重解析点，已拒绝执行".into());
    }
    let actual_hash = fileflow::secure::hash_file(&mut file)?;
    if actual_hash != expected_hash {
        return Err("安装程序在启动前检测到内容变化，已拒绝执行".into());
    }
    let launch_path = {
        let raw = canonical_target.to_string_lossy();
        if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
        }
    };
    let spawned = std::process::Command::new(&launch_path)
        .spawn()
        .map_err(|e| format!("无法启动安装程序：{e}"));
    drop(file);
    spawned?;
    // Exit cooperatively so the NSIS installer's running-instance guard does not block upgrade.
    let _ = super::desktop::begin_quit(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_and_url_allowlist_work() {
        assert!(is_newer("4.1.3", "4.1.4"));
        assert!(is_newer("4.1.3", "v4.2.0"));
        assert!(!is_newer("4.1.4", "4.1.4"));
        assert!(!is_newer("4.1.4", "4.1.3"));
        assert_eq!(
            safe_url(
                "https://evil.example.com/fileflow.exe",
                GITHUB_PREFIX,
                DEFAULT_GITHUB_RELEASES
            ),
            DEFAULT_GITHUB_RELEASES
        );
        assert_eq!(
            safe_url(
                "https://gitee.com/iwhat-does-jiaran-eat-today/file-flow/releases/tag/v4.1.4",
                GITEE_PREFIX,
                DEFAULT_GITEE_RELEASES
            ),
            "https://gitee.com/iwhat-does-jiaran-eat-today/file-flow/releases/tag/v4.1.4"
        );
        // Exclusive temp creation must refuse to overwrite an existing file.
        let dir = tempfile::tempdir().unwrap();
        let temp_file = dir.path().join("installer.part");
        let f = create_exclusive_temp_file(&temp_file).unwrap();
        drop(f);
        assert!(create_exclusive_temp_file(&temp_file).is_err());

        // Installer URL generation and SHA-256 format checks
        let (host, path) = installer_url("github", "4.4.1").unwrap();
        assert_eq!(host, "github.com");
        assert!(path.ends_with("/v4.4.1/FileFlow-4.4.1-x64-setup.exe"));
        assert!(installer_url("unknown", "4.4.1").is_err());
        assert!(installer_url("gitee", "not-semver").is_err());
        assert!(is_valid_sha256(&"a".repeat(64)));
        assert!(!is_valid_sha256("short"));
        assert!(!is_valid_sha256(&"z".repeat(64)));
    }
}
