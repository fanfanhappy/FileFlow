//! Safe local sandbox demo folder for zero-risk onboarding.
//!
//! Creates a dedicated `FileFlow_安全演练` folder containing harmless sample
//! files (documents, tiny valid JPEG/PNG images, a duplicate pair, an empty ZIP,
//! and a readable UTF-8 note) tagged with an internal marker file so cleanup can
//! only ever remove a verified FileFlow sandbox directory.

use super::{commands, BusyGuard, State};
use fileflow::{authorization, organizer, secure};
use rusqlite::params;
use serde::Serialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tauri::Manager;

const SANDBOX_DIR_NAME: &str = "FileFlow_安全演练";
const MARKER_FILE: &str = ".fileflow_sandbox_marker";
const MARKER_PREFIX: &str = "FILEFLOW_SANDBOX_DEMO_V1";

// Minimal valid 1x1 JPEG (160 bytes) so QuickLook renders cleanly.
const SAMPLE_JPG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x01, 0x00, 0x48,
    0x00, 0x48, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02, 0x02, 0x03,
    0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04, 0x05, 0x0A, 0x07,
    0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C, 0x0C, 0x0B, 0x0A, 0x0B, 0x0B, 0x0D, 0x0E, 0x12, 0x10, 0x0D,
    0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14, 0x15, 0x15, 0x15, 0x0C, 0x0F,
    0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0xFF, 0xC4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xD2, 0xCF, 0x20, 0xFF,
    0xD9,
];

// Minimal valid 1x1 indigo PNG (68 bytes).
const SAMPLE_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0x88, 0x9A, 0xF1, 0x0F,
    0x00, 0x02, 0xE1, 0x01, 0x5D, 0x3A, 0xDF, 0x62, 0x7C, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

// Minimal valid empty ZIP archive (End of Central Directory record, 22 bytes).
const SAMPLE_ZIP: &[u8] = &[
    0x50, 0x4B, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

const SAMPLE_PDF: &[u8] = b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxResult {
    pub root: organizer::Root,
    pub roots: Vec<organizer::Root>,
    pub created_files: usize,
    pub path: String,
}

fn sandbox_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .document_dir()
        .ok()
        .or_else(|| super::data_directory(app).ok())
        .ok_or_else(|| "无法定位文档目录，请手动选择本地文件夹".to_string())?;
    Ok(base.join(SANDBOX_DIR_NAME))
}

fn is_verified_sandbox(dir: &Path) -> bool {
    if dir.file_name().and_then(|n| n.to_str()) != Some(SANDBOX_DIR_NAME) {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return false;
    };
    if !meta.is_dir() || fileflow::core::special(&meta) {
        return false;
    }
    let Ok(root) = secure::pin_root(dir) else {
        return false;
    };
    let Ok((_parent, mut file)) = secure::lock_file(&root, MARKER_FILE, false) else {
        return false;
    };
    let mut bytes = Vec::new();
    file.fingerprint.size == (MARKER_PREFIX.len() + 1) as u64
        && file.file.read_to_end(&mut bytes).is_ok()
        && bytes == format!("{MARKER_PREFIX}\n").as_bytes()
}

fn sample_files() -> [(&'static str, &'static [u8]); 8] {
    let note = "FileFlow 安全演练示例文件\n\n\
你可以零风险体验完整闭环：\n\
1. 在「文件」页选中任意文件，按空格键快速预览\n\
2. 在「预览」页点击生成预览，确认每个文件的去向\n\
3. 点击「授予写入权限」后执行整理，文件自动归类\n\
4. 打开「历史与恢复」点「撤销本批次」，所有文件原样还原\n\
5. 打开「查重」可检测到「旅行照片_示例.jpg」与副本完全一致\n\n\
体验完成后，可在「帮助与关于 → 快速上手」中一键移除此演练目录。\n";

    [
        ("2026_12_电子发票_示例.pdf", SAMPLE_PDF),
        ("合作协议_示例.docx", b"FileFlow sandbox demo docx content"),
        (
            "月度预算表_示例.xlsx",
            b"FileFlow sandbox demo xlsx content",
        ),
        ("旅行照片_示例.jpg", SAMPLE_JPG),
        ("旅行照片_副本_示例.jpg", SAMPLE_JPG),
        ("桌面截图_示例.png", SAMPLE_PNG),
        ("项目资料包_示例.zip", SAMPLE_ZIP),
        ("会议纪要_示例.txt", note.as_bytes()),
    ]
}

fn populate_sandbox_files(dir: &Path) -> Result<usize, String> {
    let root = secure::pin_root(dir)?;
    let mut created = 0usize;
    for (name, bytes) in sample_files() {
        let target = root.path.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(mut file) => {
                file.write_all(bytes)
                    .map_err(|e| format!("写入示例文件失败：{e}"))?;
                created += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("写入示例文件失败：{e}")),
        }
    }
    Ok(created)
}

/// Never recursively remove the sandbox. Only original, unchanged samples
/// and the marker are eligible; lock and validate every candidate first.
fn remove_verified_sandbox(dir: &Path) -> Result<(), String> {
    if !is_verified_sandbox(dir) {
        return Err("演练标记无效，已拒绝移除".into());
    }
    let root = secure::pin_root(dir)?;
    let parent = secure::pin_root(dir.parent().ok_or("演练目录父路径无效")?)?;
    let id = root.fingerprint.id.clone();
    let marker = format!("{MARKER_PREFIX}\n");
    let samples = sample_files();
    let mut files = Vec::new();
    let mut marker_handle = None;
    for entry in fs::read_dir(&root.path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or("发现无法识别的文件名，已保留演练目录")?;
        let expected = if name == MARKER_FILE {
            marker.as_bytes()
        } else {
            samples.iter().find(|(n, _)| *n == name).map(|(_, data)| *data)
                .ok_or_else(|| format!("发现非原始示例内容：{name}。请先撤销演练整理、移出自带文件及子目录，再重试。"))?
        };
        let (_parent, mut locked) = secure::lock_file(&root, name, true)?;
        let mut bytes = Vec::new();
        secure::ensure_primary_stream_only(&locked.file)?;
        if locked.fingerprint.size != expected.len() as u64
            || locked.file.read_to_end(&mut bytes).is_err()
            || bytes != expected
        {
            return Err(format!("示例文件已修改：{name}，已保留全部文件"));
        }
        if name == MARKER_FILE {
            marker_handle = Some(locked);
        } else {
            files.push(locked);
        }
    }
    let marker_handle = marker_handle.ok_or("演练标记已变化，已拒绝移除")?;
    for locked in files {
        secure::delete_handle(&locked.file)?;
    }
    // If files appeared meanwhile, keep the marker and refuse removing them.
    if fs::read_dir(&root.path)
        .map_err(|e| e.to_string())?
        .any(|e| e.map_or(true, |entry| entry.file_name() != MARKER_FILE))
    {
        return Err("演练目录内容已变化，剩余文件已保留".into());
    }
    secure::delete_handle(&marker_handle.file)?;
    drop(marker_handle);
    drop(root);
    let handle = secure::open_directory_for_delete(&parent.path.join(SANDBOX_DIR_NAME))?;
    if secure::fingerprint(&handle)?.id != id {
        return Err("演练目录身份已变化，已拒绝移除".into());
    }
    secure::delete_handle(&handle)?;
    Ok(())
}

#[tauri::command]
pub async fn sandbox_create(app: tauri::AppHandle) -> Result<SandboxResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("请先等待当前任务完成".into());
        }
        let _guard = BusyGuard(&s.busy);
        let dir = sandbox_dir(&app)?;
        let parent = secure::pin_root(dir.parent().ok_or("演练目录父路径无效")?)?;
        let dir = parent.path.join(SANDBOX_DIR_NAME);
        let created = match fs::create_dir(&dir) {
            Ok(()) => true,
            Err(e)
                if e.kind() == std::io::ErrorKind::AlreadyExists && is_verified_sandbox(&dir) =>
            {
                false
            }
            Err(e) => return Err(format!("无法创建安全演练目录（已有目录不会被覆盖）：{e}")),
        };
        let guard = secure::pin_root(&dir)?;
        if created {
            let marker_path = guard.path.join(MARKER_FILE);
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&marker_path)
                .and_then(|mut f| f.write_all(format!("{MARKER_PREFIX}\n").as_bytes()))
                .map_err(|e| format!("无法写入演练标记：{e}"))?;
            #[cfg(windows)]
            {
                use std::os::windows::ffi::OsStrExt;
                let wide: Vec<u16> = marker_path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                unsafe {
                    windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(
                        wide.as_ptr(),
                        windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN,
                    );
                }
            }
        }
        let created_files = if created {
            populate_sandbox_files(&guard.path)?
        } else {
            0
        };
        let authorized = guard.path.clone();
        let auth_str = authorized.to_string_lossy().to_string();
        let name = authorized
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let new_id = uuid::Uuid::new_v4().to_string();
        let c = s.db.lock().map_err(|e| e.to_string())?;
        c.execute(
            "INSERT OR IGNORE INTO roots(id,path,name) VALUES(?1,?2,?3)",
            params![new_id, auth_str, name],
        )
        .map_err(|e| e.to_string())?;
        let id: String = c
            .query_row("SELECT id FROM roots WHERE path=?1", [&auth_str], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        // Ensure the sandbox directory immediately has a dedicated ready-to-run rule set
        // so first-time users can preview and experience real classification right away.
        let has_dedicated = organizer::profiles(&c)
            .ok()
            .is_some_and(|ps| ps.iter().any(|p| p.root_ids == [id.as_str()]));
        if !has_dedicated {
            let pid = uuid::Uuid::new_v4().to_string();
            let profile = organizer::Profile {
                id: pid.clone(),
                name: "安全演练示例规则".into(),
                enabled: true,
                root_ids: vec![id.clone()],
                monitor_enabled: false,
                interval_seconds: 60,
            };
            let _ = organizer::save_profile(&c, &profile);
            let demo_rules: [(&str, i32, serde_json::Value, &str); 4] = [
                (
                    "发票与办公文档",
                    200,
                    serde_json::json!({"type":"extensions","values":["pdf","docx","xlsx"]}),
                    "财务与办公文档",
                ),
                (
                    "旅行照片与截图",
                    190,
                    serde_json::json!({"type":"fileType","value":"image"}),
                    "照片与截图",
                ),
                (
                    "资料压缩包",
                    180,
                    serde_json::json!({"type":"fileType","value":"archive"}),
                    "资料压缩包",
                ),
                (
                    "会议与备忘笔记",
                    170,
                    serde_json::json!({"type":"extension","value":"txt"}),
                    "备忘笔记",
                ),
            ];
            for (rname, prio, cond, folder) in demo_rules {
                let rid = uuid::Uuid::new_v4().to_string();
                let payload = serde_json::json!({
                    "id": rid,
                    "name": rname,
                    "enabled": true,
                    "priority": prio,
                    "condition": cond,
                    "profileId": pid,
                    "action": "move",
                    "targetFolder": folder,
                    "renameTemplate": "{name}",
                    "conflict": "skip"
                });
                let _ = c.execute(
                    "INSERT INTO rules VALUES(?1,?2)",
                    params![rid, payload.to_string()],
                );
            }
        }
        let roots = organizer::roots(&c)?;
        let root = roots
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or("演练目录注册失败")?;
        drop(c);
        commands::configuration_changed(&app);
        Ok(SandboxResult {
            path: dir.to_string_lossy().to_string(),
            root,
            roots,
            created_files,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sandbox_cleanup(
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<Vec<organizer::Root>, String> {
    if !confirmed {
        return Err("请确认移除安全演练目录及其中示例文件".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("请先等待当前任务完成".into());
        }
        let _guard = BusyGuard(&s.busy);
        let dir = sandbox_dir(&app)?;
        let guard = secure::pin_root(&dir)?;
        let authorized_str = guard.path.to_string_lossy().to_string();
        let mut c = s.db.lock().map_err(|e| e.to_string())?;
        let selection = authorization::overview(&c)?
            .into_iter()
            .find(|item| item.root.path == authorized_str)
            .map(|item| authorization::Selection {
                id: item.root.id,
                token: item.token,
            });
        drop(guard);
        remove_verified_sandbox(&dir)?;
        let roots = if let Some(selection) = selection {
            authorization::change(&mut c, &[selection], "remove", true)?
        } else {
            organizer::roots(&c)?
        };
        drop(c);
        commands::configuration_changed(&app);
        Ok(roots)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_cleanup_preserves_unknown_and_modified_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(SANDBOX_DIR_NAME);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(MARKER_FILE), format!("{MARKER_PREFIX}\n")).unwrap();
        populate_sandbox_files(&dir).unwrap();
        fs::write(dir.join("私人文件.txt"), b"keep").unwrap();
        assert!(remove_verified_sandbox(&dir).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 10);
        fs::remove_file(dir.join("私人文件.txt")).unwrap();
        let (name, original) = sample_files()[0];
        fs::write(dir.join(name), b"modified").unwrap();
        assert!(remove_verified_sandbox(&dir).is_err());
        assert_eq!(fs::read(dir.join(name)).unwrap(), b"modified");
        fs::write(dir.join(name), original).unwrap();
        remove_verified_sandbox(&dir).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn sandbox_marker_guard_refuses_unmarked_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join(SANDBOX_DIR_NAME);
        fs::create_dir_all(&fake).unwrap();
        assert!(!is_verified_sandbox(&fake));
        fs::write(fake.join(MARKER_FILE), format!("{MARKER_PREFIX}\n")).unwrap();
        assert!(is_verified_sandbox(&fake));
        let count = populate_sandbox_files(&fake).unwrap();
        assert_eq!(count, 8);
        // Second call is idempotent and does not overwrite existing files.
        assert_eq!(populate_sandbox_files(&fake).unwrap(), 0);
        // Duplicate image pair has identical bytes.
        assert_eq!(
            fs::read(fake.join("旅行照片_示例.jpg")).unwrap(),
            fs::read(fake.join("旅行照片_副本_示例.jpg")).unwrap()
        );
    }
}
