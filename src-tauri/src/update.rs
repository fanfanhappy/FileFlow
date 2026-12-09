//! Read-only update manifest checker with Gitee -> GitHub failover and strict domain allowlisting.
use serde::{Deserialize, Serialize};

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
                Ok(res) => return Ok(res),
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
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .arg(&target)
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| format!("无法打开浏览器：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("请手动访问发布页下载更新".into())
    }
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
    }
}
