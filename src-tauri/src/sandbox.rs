//! Safe local sandbox demo folder for zero-risk onboarding.
//!
//! Creates a dedicated `FileFlow_安全演练` folder containing harmless sample
//! files (documents, tiny valid JPEG/PNG images, a duplicate pair, an empty ZIP,
//! and a readable UTF-8 note) tagged with an internal marker file so cleanup can
//! only ever remove a verified FileFlow sandbox directory.

use super::{commands, BusyGuard, State};
use fileflow::{core, organizer};
use rusqlite::params;
use serde::Serialize;
use std::{
    fs,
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
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    fs::read_to_string(dir.join(MARKER_FILE))
        .map(|s| s.starts_with(MARKER_PREFIX))
        .unwrap_or(false)
}

fn populate_sandbox_files(dir: &Path) -> Result<usize, String> {
    let note = "FileFlow 安全演练示例文件\n\n\
你可以零风险体验完整闭环：\n\
1. 在「文件」页选中任意文件，按空格键快速预览\n\
2. 在「预览」页点击生成预览，确认每个文件的去向\n\
3. 点击「授予写入权限」后执行整理，文件自动归类\n\
4. 打开「历史与恢复」点「撤销本批次」，所有文件原样还原\n\
5. 打开「查重」可检测到「旅行照片_示例.jpg」与副本完全一致\n\n\
体验完成后，可在「帮助与关于 → 快速上手」中一键移除此演练目录。\n";

    let files: [(&str, &[u8]); 8] = [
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
    ];

    let mut created = 0usize;
    for (name, bytes) in files {
        let target = dir.join(name);
        if !target.exists() {
            fs::write(&target, bytes).map_err(|e| format!("写入示例文件失败：{e}"))?;
            created += 1;
        }
    }
    Ok(created)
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
        if dir.exists() && !is_verified_sandbox(&dir) {
            return Err(format!(
                "目录 {} 已存在且非 FileFlow 演练目录，已中止以保护原有文件",
                dir.display()
            ));
        }
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建演练目录：{e}"))?;
        let marker_path = dir.join(MARKER_FILE);
        if !marker_path.exists() {
            fs::write(&marker_path, format!("{MARKER_PREFIX}\n"))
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
        let created_files = populate_sandbox_files(&dir)?;
        let authorized = core::authorized(&dir)?;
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
        if dir.exists() && !is_verified_sandbox(&dir) {
            return Err("目标目录缺少演练标记，已拒绝删除以保护文件".into());
        }
        let authorized_str = core::authorized(&dir)
            .ok()
            .map(|p| p.to_string_lossy().to_string());
        let mut c = s.db.lock().map_err(|e| e.to_string())?;
        if let Some(auth_path) = authorized_str {
            let root_id: Option<String> = c
                .query_row("SELECT id FROM roots WHERE path=?1", [&auth_path], |r| {
                    r.get(0)
                })
                .ok();
            if let Some(id) = root_id {
                let tx = c.transaction().map_err(|e| e.to_string())?;
                let _ = tx.execute(
                    "UPDATE batches SET status='discarded' WHERE status='preview' AND json_extract(payload,'$.rootId')=?1",
                    [&id],
                );
                let _ = tx.execute(
                    "DELETE FROM operations WHERE state='unmatched' AND batch_id IN (SELECT id FROM batches WHERE status IN ('discarded','superseded'))",
                    [],
                );
                tx.execute("DELETE FROM roots WHERE id=?1", [&id])
                    .map_err(|e| e.to_string())?;
                tx.commit().map_err(|e| e.to_string())?;
            }
        }
        let roots = organizer::roots(&c)?;
        drop(c);
        if dir.exists() && is_verified_sandbox(&dir) {
            fs::remove_dir_all(&dir).map_err(|e| format!("移除演练目录失败：{e}"))?;
        }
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
