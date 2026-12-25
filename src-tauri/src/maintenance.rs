//! Read-only maintenance inventory and configuration-only backup/restore.
use crate::{core, organizer, rule_package, secure, settings};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
type Result<T> = std::result::Result<T, String>;
pub const MAX_BACKUP: u64 = 10 * 1024 * 1024;
pub const BACKUP_FOLDER: &str = "configuration-backups";
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Content {
    pub created_at: u64,
    pub version: String,
    pub settings: settings::Settings,
    pub packages: Vec<serde_json::Value>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bundle {
    pub format_version: u32,
    pub checksum: String,
    pub content: Content,
}
fn checksum(content: &Content) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(content).map_err(|e| e.to_string())?)
    ))
}
pub fn create(c: &Connection) -> Result<Vec<u8>> {
    let tx = c.unchecked_transaction().map_err(|e| e.to_string())?;
    let profiles = organizer::profiles(&tx)?;
    if profiles.len() > 100 {
        return Err("配置备份最多100个方案，请分别导出方案".into());
    }
    let mut packages = vec![];
    for profile in profiles {
        packages.push(
            serde_json::from_slice(&rule_package::export(&tx, &profile.id)?)
                .map_err(|e| e.to_string())?,
        );
    }
    let content = Content {
        created_at: core::now(),
        version: env!("CARGO_PKG_VERSION").into(),
        settings: settings::get(&tx)?.values,
        packages,
    };
    let bundle = Bundle {
        format_version: 1,
        checksum: checksum(&content)?,
        content,
    };
    let bytes = serde_json::to_vec_pretty(&bundle).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BACKUP {
        return Err("全部配置超过10MB，请分别导出方案".into());
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(bytes)
}
pub fn parse(bytes: &[u8]) -> Result<Bundle> {
    if bytes.len() as u64 > MAX_BACKUP {
        return Err("配置备份不能超过10MB".into());
    }
    let bundle: Bundle = serde_json::from_slice(bytes).map_err(|e| {
        format!(
            "配置备份格式无效，请选择FileFlow配置备份（第{}行）",
            e.line()
        )
    })?;
    if bundle.format_version != 1
        || bundle.content.packages.is_empty()
        || bundle.content.packages.len() > 100
    {
        return Err("备份格式版本不支持或方案数量无效".into());
    }
    if checksum(&bundle.content)? != bundle.checksum {
        return Err("配置备份校验失败，文件可能已损坏或被修改".into());
    }
    settings::validate(&bundle.content.settings)?;
    let mut ids = std::collections::HashSet::new();
    for package in &bundle.content.packages {
        let p = rule_package::prepare_import(
            &serde_json::to_vec(package).map_err(|e| e.to_string())?,
            "（恢复）",
        )?;
        let original = package
            .get("profile")
            .and_then(|p| p.get("id"))
            .and_then(|id| id.as_str())
            .ok_or("备份缺少方案标识")?;
        if !ids.insert(original) {
            return Err("备份包含重复方案标识".into());
        }
        drop(p);
    }
    Ok(bundle)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub profile_ids: Vec<String>,
    #[serde(serialize_with = "settings::serialize_ui")]
    pub suggested_settings: settings::Settings,
}
pub fn restore(c: &mut Connection, bundle: &Bundle, confirmed: bool) -> Result<RestoreResult> {
    if !confirmed {
        return Err("请明确确认恢复为停用的新方案".into());
    }
    // Revalidate even if called without the desktop's prepare ticket.
    let bundle = parse(&serde_json::to_vec(bundle).map_err(|e| e.to_string())?)?;
    let prepared = bundle
        .content
        .packages
        .iter()
        .map(|p| {
            rule_package::prepare_import(
                &serde_json::to_vec(p).map_err(|e| e.to_string())?,
                "（恢复）",
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let mut ids = vec![];
    for package in prepared {
        rule_package::insert_package(&tx, &package)?;
        ids.push(package.profile.id);
    }
    tx.commit().map_err(|e| e.to_string())?;
    let mut suggested_settings = bundle.content.settings;
    suggested_settings.default_profile_id = "default".into();
    Ok(RestoreResult {
        profile_ids: ids,
        suggested_settings,
    })
}
/// The caller must obtain this path from a native file picker or a managed UUID.
pub fn read_selected(path: &Path) -> Result<Vec<u8>> {
    let parent = path.parent().ok_or("文件位置无效")?;
    core::authorized(parent)?;
    let guard = secure::pin_root(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("文件名称无效")?;
    let (_parent, file) = secure::lock_file(&guard, name, false)?;
    secure::ensure_primary_stream_only(&file.file)?;
    let mut bytes = vec![];
    file.file
        .take(MAX_BACKUP + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BACKUP {
        return Err("配置文件不能超过10MB".into());
    }
    Ok(bytes)
}
/// Never overwrites a file, follows a reparse point, or deletes an existing file.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("保存位置无效")?;
    core::authorized(parent)?;
    let _guard = secure::pin_root(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("文件名称无效")?;
    secure::normalize_relative(name)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .share_mode(0)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let pinned_target = _guard.path.join(name);
    let mut file = options.open(&pinned_target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "目标文件已存在，请使用新文件名，原文件未覆盖".into()
        } else {
            format!("无法创建导出文件：{e}")
        }
    })?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("导出目标不是普通文件".into());
    }
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("写入未完成，请另存为新文件：{e}"))
}
pub fn backup_dir(data: &Path, create: bool) -> Result<secure::ParentGuard> {
    core::authorized(data)?;
    let guard = secure::pin_root(data)?;
    secure::pin_parent(&guard, Path::new(BACKUP_FOLDER), create)
}
pub fn backup_path(data: &Path, id: &str) -> Result<PathBuf> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err("备份标识无效".into());
    }
    let guard = backup_dir(data, false)?;
    Ok(guard.path.join(format!("{id}.fileflow.json")))
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub created_at: u64,
    pub bytes: u64,
    pub profiles: usize,
    pub rules: usize,
    pub validated: bool,
}
#[derive(Default)]
pub struct BackupListing {
    pub items: Vec<BackupInfo>,
    pub issues: u64,
    pub limited: bool,
}
pub fn list_backups(data: &Path) -> Result<BackupListing> {
    let root = secure::pin_root(&core::authorized(data)?)?;
    let folder = root.path.join(BACKUP_FOLDER);
    match fs::symlink_metadata(&folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BackupListing::default()),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    let guard = backup_dir(data, false)?;
    let mut files = vec![];
    let mut listing = BackupListing::default();
    let mut checked = 0;
    for entry in fs::read_dir(&guard.path)
        .map_err(|e| e.to_string())?
        .take(1001)
    {
        checked += 1;
        if checked > 1000 {
            listing.limited = true;
            break;
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".fileflow.json") {
            if uuid::Uuid::parse_str(id).is_ok() {
                let metadata = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
                if metadata.is_file() && !core::special(&metadata) {
                    files.push((metadata.modified().ok(), id.to_string(), entry.path()));
                }
            }
        }
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    listing.limited |= files.len() > 100;
    for (_, id, path) in files.into_iter().take(100) {
        if listing.items.len() >= 50 {
            listing.limited = true;
            break;
        }
        let bytes = match read_selected(&path) {
            Ok(b) => b,
            Err(_) => {
                listing.issues += 1;
                continue;
            }
        };
        let b = match parse(&bytes) {
            Ok(b) => b,
            Err(_) => {
                listing.issues += 1;
                continue;
            }
        };
        let rules = b
            .content
            .packages
            .iter()
            .map(|p| {
                p.get("rules")
                    .and_then(|r| r.as_array())
                    .map_or(0, Vec::len)
            })
            .sum();
        listing.items.push(BackupInfo {
            id,
            created_at: b.content.created_at,
            bytes: bytes.len() as u64,
            profiles: b.content.packages.len(),
            rules,
            validated: true,
        });
    }
    Ok(listing)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPage {
    pub items: Vec<BackupInfo>,
    pub total: usize,
    pub offset: usize,
    pub limited: bool,
}
pub fn backup_page(data: &Path, offset: usize) -> Result<BackupPage> {
    let root = secure::pin_root(&core::authorized(data)?)?;
    let folder = root.path.join(BACKUP_FOLDER);
    if !folder.try_exists().map_err(|e| e.to_string())? {
        return Ok(BackupPage {
            items: vec![],
            total: 0,
            offset: 0,
            limited: false,
        });
    }
    let guard = backup_dir(data, false)?;
    let mut files = Vec::new();
    let mut limited = false;
    for (index, entry) in fs::read_dir(&guard.path)
        .map_err(|e| e.to_string())?
        .enumerate()
    {
        if index >= 20000 {
            limited = true;
            break;
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name
            .strip_suffix(".fileflow.json")
            .filter(|id| uuid::Uuid::parse_str(id).is_ok())
        {
            let m = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if m.is_file() && !core::special(&m) {
                files.push(BackupInfo {
                    id: id.into(),
                    created_at: m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                    bytes: m.len(),
                    profiles: 0,
                    rules: 0,
                    validated: false,
                });
            }
        }
    }
    files.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    let total = files.len();
    let offset = offset.min(total.saturating_sub(1) / 20 * 20);
    Ok(BackupPage {
        items: files.into_iter().skip(offset).take(20).collect(),
        total,
        offset,
        limited,
    })
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub database_bytes: u64,
    pub database_wal_bytes: u64,
    pub schema_version: u32,
    pub history_batches: u64,
    pub pending_previews: u64,
    pub scan_snapshots: u64,
    pub profiles: u64,
    pub rules: u64,
    pub profile_backups: u64,
    pub monitors: u64,
    pub backups: Vec<BackupInfo>,
    pub backup_issues: u64,
    pub backup_list_limited: bool,
    pub backup_total: usize,
    pub checked_at: u64,
}
pub fn overview(c: &Connection, data: &Path) -> Result<Overview> {
    let data = core::authorized(data)?;
    let _guard = secure::pin_root(&data)?;
    let backups = backup_page(&data, 0)?;
    overview_with_backups(c, &data, backups)
}
pub fn overview_with_backups(c: &Connection, data: &Path, backups: BackupPage) -> Result<Overview> {
    let data = core::authorized(data)?;
    let _guard = secure::pin_root(&data)?;
    fn size(path: PathBuf) -> Result<u64> {
        match fs::symlink_metadata(&path) {
            Ok(m) if !core::special_path(&path, &m) && m.is_file() => Ok(m.len()),
            Ok(_) => Err("数据文件不是普通文件，已停止统计".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(e.to_string()),
        }
    }
    fn count(c: &Connection, query: &str) -> Result<u64> {
        c.query_row(query, [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }
    Ok(Overview {
        database_bytes: size(data.join("fileflow.db"))?,
        database_wal_bytes: size(data.join("fileflow.db-wal"))?,
        schema_version: c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|e| e.to_string())?,
        history_batches: count(
            c,
            "SELECT COUNT(*) FROM batches WHERE status NOT IN ('preview','superseded','discarded')",
        )?,
        pending_previews: count(c, "SELECT COUNT(*) FROM batches WHERE status='preview'")?,
        scan_snapshots: count(
            c,
            "SELECT (SELECT COUNT(*) FROM scans)+(SELECT COUNT(*) FROM preview_snapshots)",
        )?,
        profiles: count(c, "SELECT COUNT(*) FROM profiles")?,
        rules: count(c, "SELECT COUNT(*) FROM rules")?,
        profile_backups: count(c, "SELECT COUNT(*) FROM profile_backups")?,
        monitors: count(c, "SELECT COUNT(*) FROM folder_monitors")?,
        backups: backups.items,
        backup_issues: 0,
        backup_list_limited: backups.limited,
        backup_total: backups.total,
        checked_at: core::now(),
    })
}
pub fn area_name(area: &str) -> Result<&'static str> {
    match area {
        "overwrite" => Ok(".FileFlow_覆盖备份"),
        "recycle" => Ok(".FileFlow_回收暂存"),
        "duplicates" => Ok(".FileFlow_重复隔离"),
        _ => Err("不支持的暂存区域".into()),
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub kind: String,
    pub state: String,
    pub bytes: Option<u64>,
    pub files: Option<u64>,
    pub message: String,
}
pub fn areas(root: &organizer::Root) -> Result<Vec<Area>> {
    let base = core::authorized(Path::new(&root.path))?;
    let guard = secure::pin_root(&base)?;
    let mut out = vec![];
    for kind in ["overwrite", "recycle", "duplicates"] {
        let path = guard.path.join(area_name(kind)?);
        let mut area = Area {
            kind: kind.into(),
            state: "unavailable".into(),
            bytes: None,
            files: None,
            message: "统计未完成".into(),
        };
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                area.state = "absent".into();
                area.bytes = Some(0);
                area.files = Some(0);
                area.message = "尚未创建".into();
            }
            Err(_) => area.message = "无法访问，请检查目录连接与权限".into(),
            Ok(m) if core::special_path(&path, &m) || !m.is_dir() => {
                area.message = "不是普通目录，已跳过链接或重解析点".into()
            }
            Ok(_) => {
                match core::scan_with_options(
                    &path,
                    root.id.clone(),
                    &AtomicBool::new(false),
                    true,
                    |_| {},
                ) {
                    Ok(scan) => {
                        area.state = if scan.warnings.is_empty() {
                            "ready"
                        } else {
                            "partial"
                        }
                        .into();
                        area.bytes = scan.entries.first().map(|e| e.size);
                        area.files = scan.entries.first().map(|e| e.files);
                        area.message = if scan.warnings.is_empty() {
                            "只读统计，不提供清空操作".into()
                        } else {
                            format!("存在{}条跳过提示，容量为已统计部分", scan.warnings.len())
                        };
                    }
                    Err(_) => {
                        area.message = "统计受限或目录变化，请稍后重试；未修改任何文件".into()
                    }
                }
            }
        }
        out.push(area);
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashAreaResult {
    pub kind: String,
    pub moved_entries: usize,
}

#[cfg(windows)]
fn strip_win_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(plain) = raw.strip_prefix(r"\\?\") {
        plain.to_string()
    } else {
        raw.into_owned()
    }
}

/// Sends validated filesystem paths to the real Windows Recycle Bin via `IFileOperation`
/// (`FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NO_UI`). Unlike `SHFileOperationW`,
/// `FOFX_RECYCLEONDELETE` refuses silent permanent deletion when the Recycle Bin is unavailable
/// (e.g., removable/network volumes or quota exceeded) and supports long paths cleanly.
#[cfg(windows)]
pub fn send_to_windows_recycle_bin(paths: &[std::path::PathBuf]) -> Result<usize> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL,
                COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{
                FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
                FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NO_UI,
            },
        },
    };
    if paths.is_empty() {
        return Ok(0);
    }
    unsafe {
        let hr_com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Result<usize> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)
                .map_err(|e| format!("无法初始化系统回收站接口：{e}"))?;
            let flags = FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE;
            op.SetOperationFlags(flags)
                .map_err(|e| format!("配置系统回收站参数失败：{e}"))?;
            for p in paths {
                let s = strip_win_extended_prefix(p);
                let wide: Vec<u16> = std::ffi::OsStr::new(&s)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                    .map_err(|e| format!("无法解析待回收路径（可能超出系统路径限制）：{e}"))?;
                op.DeleteItem(&item, None)
                    .map_err(|e| format!("无法加入系统回收站队列：{e}"))?;
            }
            op.PerformOperations().map_err(|e| {
                format!("移入 Windows 系统回收站失败（可能该磁盘不支持回收站或空间超限，未执行永久删除）：{e}")
            })?;
            if op
                .GetAnyOperationsAborted()
                .map(|b| b.as_bool())
                .unwrap_or(false)
            {
                return Err("移入系统回收站已中止，部分项目未移动".into());
            }
            Ok(paths.len())
        })();
        if hr_com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

fn verify_tree_no_unsafe_reparse(path: &Path, depth: usize) -> Result<()> {
    if depth > 128 {
        return Err("暂存区目录层级过深，已安全中止".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|e| format!("读取暂存项属性失败：{e}"))?;
    if core::special_path(path, &meta) {
        return Err("暂存区内包含链接或重解析点，已安全中止，请手动核查".into());
    }
    if meta.is_dir() {
        for item in fs::read_dir(path).map_err(|e| format!("读取暂存子目录失败：{e}"))? {
            let entry = item.map_err(|e| format!("读取暂存项失败：{e}"))?;
            verify_tree_no_unsafe_reparse(&entry.path(), depth + 1)?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn send_to_windows_recycle_bin(_paths: &[std::path::PathBuf]) -> Result<usize> {
    Err("当前平台暂不支持移入系统回收站".into())
}

/// Moves the direct contents of a FileFlow staging area (`recycle` / `duplicates` / `overwrite`)
/// inside an authorized read-write root into the Windows Recycle Bin so users can reclaim space safely.
pub fn trash_staging_area(
    root: &organizer::Root,
    kind: &str,
    confirmed: bool,
) -> Result<TrashAreaResult> {
    if !confirmed {
        return Err("请先勾选确认再将暂存区文件移入系统回收站".into());
    }
    if root.access != "readWrite" {
        return Err("当前目录仅有读取权限，请先授予写入权限后再清理暂存区".into());
    }
    let base = core::authorized(Path::new(&root.path))?;
    let guard = secure::pin_root(&base)?;
    let dir = guard.path.join(area_name(kind)?);
    let meta = match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TrashAreaResult {
                kind: kind.into(),
                moved_entries: 0,
            });
        }
        Err(e) => return Err(format!("无法访问暂存目录：{e}")),
        Ok(m) => m,
    };
    if core::special_path(&dir, &meta) || !meta.is_dir() {
        return Err("暂存区不是普通目录，已拒绝操作".into());
    }
    let mut targets = Vec::new();
    for item in fs::read_dir(&dir).map_err(|e| format!("读取暂存目录失败：{e}"))? {
        let entry = item.map_err(|e| format!("读取暂存项失败：{e}"))?;
        let p = entry.path();
        verify_tree_no_unsafe_reparse(&p, 0)?;
        targets.push(p);
    }
    let moved_entries = send_to_windows_recycle_bin(&targets)?;
    Ok(TrashAreaResult {
        kind: kind.into(),
        moved_entries,
    })
}
pub fn diagnostics(c: &Connection, build: &str) -> Result<Vec<u8>> {
    fn safe_access(value: &str) -> &str {
        match value {
            "readOnly" | "readWrite" | "removed" => value,
            _ => "unknown",
        }
    }
    let roots = organizer::roots(c)?;
    let profiles = organizer::profiles(c)?;
    let rules = organizer::load_rules(c)?;
    let monitors = crate::folder_monitor::list(c)?;
    let mut q=c.prepare("SELECT b.created,o.state,COALESCE(o.error,'') FROM operations o JOIN batches b ON b.id=o.batch_id WHERE o.state IN ('failed','blocked','conflict') ORDER BY b.created DESC LIMIT 30").map_err(|e|e.to_string())?;
    let mut errors = vec![];
    for row in q
        .query_map([], |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
    {
        let (at, state, error) = row.map_err(|e| e.to_string())?;
        let category = if error.contains("空间") {
            "空间不足"
        } else if error.contains("权限") {
            "权限受限"
        } else if error.contains("冲突") || error.contains("存在") {
            "目标冲突"
        } else if error.contains("变化") || error.contains("修改") {
            "文件或配置变化"
        } else {
            "其他异常"
        };
        errors.push(serde_json::json!({"at":at,"state":state,"category":category}));
    }
    let audit = crate::authorization::audit(c)?;
    let audit=audit.iter().map(|a|serde_json::json!({"at":a.created_at,"action":if ["remove","permission"].contains(&a.action.as_str()){a.action.as_str()}else{"unknown"},"before":safe_access(&a.before),"after":safe_access(&a.after)})).collect::<Vec<_>>();
    let data = serde_json::json!({"formatVersion":1,"createdAt":core::now(),"version":env!("CARGO_PKG_VERSION"),"buildTimestamp":build,"databaseSchema":c.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).map_err(|e|e.to_string())?,"dataDirectory":"<本地应用数据目录>","executable":"<FileFlow程序>","roots":roots.iter().enumerate().map(|(i,r)|serde_json::json!({"label":format!("授权目录{}",i+1),"access":safe_access(&r.access)})).collect::<Vec<_>>(),"profileCount":profiles.len(),"ruleCount":rules.len(),"monitorCount":monitors.len(),"recentErrors":errors,"recentAuthorizationChanges":audit,"privacy":"不含正文、文件名、完整路径、账户名、自定义变量或原始日志"});
    serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        let rule = serde_json::json!({"id":"r","name":"私密规则名_SENTINEL","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"文档","renameTemplate":"{name}","sourceRootIds":["private-root"],"targetRootId":"private-root","variables":{"TOKEN":"PRIVATE_VARIABLE_SENTINEL"}});
        c.execute("INSERT INTO rules VALUES('r',?1)", [rule.to_string()])
            .unwrap();
        c
    }
    #[test]
    fn previous_version_backup_checksum_survives_the_close_preference_extension() {
        let content = Content {
            created_at: 1,
            version: "1.8.8".into(),
            settings: settings::Settings {
                close_behavior: "exit".into(),
                ..settings::Settings::default()
            },
            packages: vec![],
        };
        let c = db();
        let mut content = content;
        content
            .packages
            .push(serde_json::from_slice(&rule_package::export(&c, "default").unwrap()).unwrap());
        let bundle = Bundle {
            format_version: 1,
            checksum: checksum(&content).unwrap(),
            content,
        };
        let old_bytes = serde_json::to_vec(&bundle).unwrap();
        assert!(!String::from_utf8_lossy(&old_bytes).contains("closeBehavior"));
        assert_eq!(
            parse(&old_bytes).unwrap().content.settings.close_behavior,
            "exit"
        );
    }
    #[test]
    fn bundle_restore_is_disabled_unbound_and_does_not_overwrite_current_settings() {
        let mut c = db();
        let bytes = create(&c).unwrap();
        let bundle = parse(&bytes).unwrap();
        assert!(restore(&mut c, &bundle, false).is_err());
        let result = restore(&mut c, &bundle, true).unwrap();
        assert_eq!(result.profile_ids.len(), 1);
        let p = organizer::profiles(&c)
            .unwrap()
            .into_iter()
            .find(|p| p.id == result.profile_ids[0])
            .unwrap();
        assert!(!p.enabled && !p.monitor_enabled && p.root_ids.is_empty());
        let rules = organizer::load_rules(&c).unwrap();
        assert_eq!(rules.len(), 2);
        let imported = rules.iter().find(|r| r.id != "r").unwrap();
        assert!(
            !imported.enabled
                && imported.settings.source_root_ids.is_empty()
                && imported.settings.target_root_id.is_none()
        );
        assert_eq!(settings::get(&c).unwrap().revision, 0);
    }
    #[test]
    fn corrupted_or_invalid_late_packages_do_not_partially_restore() {
        let mut c = db();
        let original = create(&c).unwrap();
        let mut bundle = parse(&original).unwrap();
        bundle.content.settings.preview_ttl_minutes = 6;
        assert!(parse(&serde_json::to_vec(&bundle).unwrap()).is_err());
        let mut bad = bundle.content.packages[0].clone();
        bad["profile"]["id"] = "another".into();
        bad["rules"][0]["condition"] = serde_json::json!({"type":"nameRegex","value":"["});
        bundle.content.packages.push(bad);
        bundle.checksum = checksum(&bundle.content).unwrap();
        assert!(restore(&mut c, &bundle, true).is_err());
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
        assert_eq!(organizer::load_rules(&c).unwrap().len(), 1);
        bundle.content.packages[1]["profile"]["name"] = "事务回滚测试".into();
        bundle.content.packages[1]["rules"][0]["condition"] =
            serde_json::json!({"type":"extension","value":"pdf"});
        bundle.checksum = checksum(&bundle.content).unwrap();
        c.execute_batch("CREATE TRIGGER fail_last_restore BEFORE INSERT ON profiles WHEN json_extract(NEW.payload,'$.name') LIKE '%事务回滚测试%' BEGIN SELECT RAISE(ABORT,'test rollback'); END;").unwrap();
        assert!(restore(&mut c, &bundle, true).is_err());
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
        assert_eq!(organizer::load_rules(&c).unwrap().len(), 1);
    }
    #[test]
    fn writes_never_overwrite_and_reads_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("已有文件.json");
        fs::write(&path, b"original").unwrap();
        assert!(write_new(&path, b"replace").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        let new = dir.path().join("新备份.json");
        write_new(&new, b"hello").unwrap();
        assert_eq!(read_selected(&new).unwrap(), b"hello");
        let large = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.path().join("large.json"))
            .unwrap();
        large.set_len(MAX_BACKUP + 1).unwrap();
        drop(large);
        assert!(read_selected(&dir.path().join("large.json")).is_err());
        assert!(backup_path(dir.path(), "../outside").is_err());
    }
    #[test]
    fn invalid_local_backup_does_not_hide_other_valid_backups() {
        let c = db();
        let data = tempfile::tempdir().unwrap();
        let folder = backup_dir(data.path(), true).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        write_new(
            &folder.path.join(format!("{id}.fileflow.json")),
            &create(&c).unwrap(),
        )
        .unwrap();
        let bad = uuid::Uuid::new_v4().to_string();
        write_new(&folder.path.join(format!("{bad}.fileflow.json")), b"broken").unwrap();
        let listing = list_backups(data.path()).unwrap();
        assert_eq!(listing.items.len(), 1);
        assert_eq!(listing.issues, 1);
        assert_eq!(listing.items[0].id, id);
        let metadata = backup_page(data.path(), 0).unwrap();
        assert_eq!(metadata.total, 2);
        assert!(metadata.items.iter().all(|b| !b.validated));
        // Corruption is retained in the light listing and rejected when restoring.
        assert!(parse(&read_selected(&backup_path(data.path(), &bad).unwrap()).unwrap()).is_err());
    }
    #[test]
    fn metadata_backup_pages_include_old_entries_without_parsing_file_contents() {
        let data = tempfile::tempdir().unwrap();
        let folder = backup_dir(data.path(), true).unwrap();
        for _ in 0..45 {
            write_new(
                &folder
                    .path
                    .join(format!("{}.fileflow.json", uuid::Uuid::new_v4())),
                b"not read until restore",
            )
            .unwrap();
        }
        let first = backup_page(data.path(), 0).unwrap();
        let second = backup_page(data.path(), 20).unwrap();
        let last = backup_page(data.path(), 40).unwrap();
        assert_eq!(first.total, 45);
        assert_eq!(first.items.len(), 20);
        assert_eq!(last.items.len(), 5);
        assert!(!first
            .items
            .iter()
            .any(|a| second.items.iter().any(|b| a.id == b.id)));
    }
    #[test]
    fn area_statistics_do_not_create_or_delete_user_data() {
        let dir = tempfile::tempdir().unwrap();
        let root = organizer::Root {
            id: "r".into(),
            name: "测试".into(),
            path: dir.path().to_string_lossy().into(),
            access: "readOnly".into(),
        };
        let empty = areas(&root).unwrap();
        assert!(empty.iter().all(|a| a.state == "absent"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let folder = dir.path().join(area_name("recycle").unwrap());
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("原文件.txt"), b"keep original").unwrap();
        let result = areas(&root).unwrap();
        let recycle = result.iter().find(|r| r.kind == "recycle").unwrap();
        assert_eq!(recycle.bytes, Some(13));
        assert_eq!(recycle.files, Some(1));
        assert_eq!(
            fs::read(folder.join("原文件.txt")).unwrap(),
            b"keep original"
        );
        assert!(area_name("../escape").is_err());
    }
    #[test]
    fn diagnostics_excludes_names_paths_accounts_and_variables() {
        let c = db();
        c.execute("INSERT INTO roots VALUES('private-root','D:\\PRIVATE_PATH_SENTINEL','PRIVATE_NAME_SENTINEL')",[]).unwrap();
        let root = organizer::roots(&c).unwrap().remove(0);
        crate::authorization::record(&c, &root, "permission", "readOnly").unwrap();
        let text = String::from_utf8(diagnostics(&c, "build-test").unwrap()).unwrap();
        for secret in [
            "PRIVATE_PATH_SENTINEL",
            "PRIVATE_NAME_SENTINEL",
            "PRIVATE_VARIABLE_SENTINEL",
            "私密规则名_SENTINEL",
        ] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains("授权目录1"));
    }
}
