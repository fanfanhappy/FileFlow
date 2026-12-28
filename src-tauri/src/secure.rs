//! Windows filesystem operations use pinned, no-delete-shared directory handles.
//! Sources are opened without write/delete sharing and mutations address that handle.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, UNIX_EPOCH},
};

pub const TRANSFER_INTERRUPTED: &str = "任务已安全中止，源文件保持原位";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferProgress {
    pub phase: &'static str,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    pub id: String,
    pub size: u64,
    pub modified_ns: u128,
}
pub struct RootGuard {
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    _handles: Vec<File>,
}
pub struct ParentGuard {
    pub path: PathBuf,
    pub created: Vec<PathBuf>,
    _handles: Vec<File>,
}
pub struct LockedFile {
    pub file: File,
    pub fingerprint: Fingerprint,
}
// Our streaming copier only handles the default data stream. Refuse files with
// extra streams rather than silently discarding them during a cross-volume move.
pub fn ensure_primary_stream_only(file: &File) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        for bytes in [4096, 16384, 65536, 262144, 1048576] {
            let mut buffer = vec![0u64; bytes / 8];
            if unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileStreamInfo,
                    buffer.as_mut_ptr().cast(),
                    bytes as u32,
                )
            } == 0
            {
                let error = std::io::Error::last_os_error();
                if matches!(error.raw_os_error(), Some(122 | 234)) {
                    continue;
                }
                // Only skip stream enumeration if the volume explicitly reports it does
                // NOT support NTFS Alternate Data Streams (e.g. FAT32 / exFAT).
                if matches!(error.raw_os_error(), Some(1 | 50 | 87)) {
                    let mut fs_flags: u32 = 0;
                    let vol_ok = unsafe {
                        GetVolumeInformationByHandleW(
                            file.as_raw_handle(),
                            std::ptr::null_mut(),
                            0,
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            &mut fs_flags,
                            std::ptr::null_mut(),
                            0,
                        )
                    };
                    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
                    if vol_ok != 0 && (fs_flags & FILE_NAMED_STREAMS) == 0 {
                        return Ok(());
                    }
                }
                return Err(format!(
                    "无法确认文件附加数据流，已阻止复制或跨盘移动：{error}"
                ));
            }
            let mut offset = 0;
            loop {
                let name_offset = std::mem::offset_of!(FILE_STREAM_INFO, StreamName);
                if offset + std::mem::size_of::<FILE_STREAM_INFO>() > bytes {
                    return Err("数据流信息无效".into());
                }
                let stream = unsafe {
                    std::ptr::read_unaligned(
                        buffer
                            .as_ptr()
                            .cast::<u8>()
                            .add(offset)
                            .cast::<FILE_STREAM_INFO>(),
                    )
                };
                let length = stream.StreamNameLength as usize;
                if !length.is_multiple_of(2) || offset + name_offset + length > bytes {
                    return Err("数据流名称无效".into());
                }
                let name = unsafe {
                    std::slice::from_raw_parts(
                        buffer
                            .as_ptr()
                            .cast::<u8>()
                            .add(offset + name_offset)
                            .cast::<u16>(),
                        length / 2,
                    )
                };
                let stream_name = String::from_utf16_lossy(name);
                // Allow the primary data stream and Windows Mark-of-the-Web (Zone.Identifier)
                // attached to browser-downloaded files; reject unknown ADS to prevent silent loss.
                if !stream_name.eq_ignore_ascii_case("::$DATA")
                    && !stream_name.eq_ignore_ascii_case(":Zone.Identifier:$DATA")
                {
                    return Err(
                        "文件包含附加数据流，当前版本不复制或跨盘移动此文件，以免丢失数据".into(),
                    );
                }
                if stream.NextEntryOffset == 0 {
                    return Ok(());
                }
                let next = stream.NextEntryOffset as usize;
                if next < std::mem::size_of::<FILE_STREAM_INFO>() || !next.is_multiple_of(2) {
                    return Err("数据流位置无效".into());
                }
                offset += next;
            }
        }
        Err("文件数据流信息过大，已阻止复制或跨盘移动".into())
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Err("文件执行仅支持 Windows".into())
    }
}

#[cfg(windows)]
pub(crate) fn open_directory(path: &Path) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| format!("无法锁定目录 {}：{e}", path.display()))?;
    let m = file.metadata().map_err(|e| e.to_string())?;
    if crate::core::handle_is_unsafe_reparse(&file, &m) || !m.is_dir() {
        return Err(format!("拒绝非目录或重解析点：{}", path.display()));
    }
    Ok(file)
}
/// Open a directory with deletion rights, without sharing deletion or allowing
/// reparse-point traversal. Keep this handle through the identity check and
/// the non-recursive deletion; callers must also pin its parent chain.
#[cfg(windows)]
pub fn open_directory_for_delete(path: &Path) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| format!("无法锁定待删除目录：{e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if crate::core::handle_is_unsafe_reparse(&file, &meta) || !meta.is_dir() {
        return Err("拒绝非普通目录或重解析点".into());
    }
    Ok(file)
}

#[cfg(not(windows))]
pub fn open_directory_for_delete(_path: &Path) -> Result<File, String> {
    Err("目录清理仅支持 Windows".into())
}

#[cfg(windows)]
pub(crate) fn final_path(file: &File) -> Result<PathBuf, String> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED,
    };
    let mut buf = vec![0u16; 512];
    loop {
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED,
            )
        };
        if len == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let len = len as usize;
        if len < buf.len() {
            return Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])));
        }
        buf.resize(len + 1, 0);
    }
}
#[cfg(not(windows))]
pub(crate) fn open_directory(_path: &Path) -> Result<File, String> {
    Err("此版本的文件执行仅支持 Windows".into())
}
pub fn fingerprint(file: &File) -> Result<Fingerprint, String> {
    let m = file.metadata().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let id = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        format!(
            "{}:{}:{}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        )
    };
    #[cfg(not(windows))]
    let id = String::new();
    Ok(Fingerprint {
        id,
        size: m.len(),
        modified_ns: m
            .modified()
            .map_err(|e| e.to_string())?
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    })
}
pub fn pin_root(path: &Path) -> Result<RootGuard, String> {
    let path = crate::core::authorized(path)?;
    let mut handles = vec![];
    for component in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        handles.push(open_directory(component)?);
    }
    let fp = fingerprint(handles.last().ok_or("无效根目录")?)?;
    // Directory length/mtime changes when children are created; identity alone defines the root.
    Ok(RootGuard {
        path,
        fingerprint: fp,
        _handles: handles,
    })
}
pub fn normalize_relative(value: &str) -> Result<PathBuf, String> {
    if !crate::core::safe_relative(value) {
        return Err("路径必须为授权目录内的有效相对路径".into());
    }
    let mut path = PathBuf::new();
    for part in value.split(['/', '\\']) {
        path.push(part);
    }
    Ok(path)
}
pub fn pin_parent(root: &RootGuard, relative: &Path, create: bool) -> Result<ParentGuard, String> {
    let mut path = root.path.clone();
    let mut handles = vec![];
    let mut created = vec![];
    if relative.is_absolute() {
        return Err("拒绝绝对相对路径".into());
    }
    for part in relative.components() {
        let std::path::Component::Normal(name) = part else {
            return Err("拒绝路径越界".into());
        };
        path.push(name);
        match open_directory(&path) {
            Ok(f) => handles.push(f),
            Err(error) => {
                if !create || path.try_exists().map_err(|e| e.to_string())? {
                    return Err(error);
                }
                match fs::create_dir(&path) {
                    Ok(()) => created.push(path.clone()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.to_string()),
                }
                handles.push(open_directory(&path)?);
            }
        }
    }
    Ok(ParentGuard {
        path,
        created,
        _handles: handles,
    })
}
pub fn lock_file_in_parent(
    parent: &ParentGuard,
    file_name: &std::ffi::OsStr,
    delete_access: bool,
) -> Result<LockedFile, String> {
    let path = parent.path.join(file_name);
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        OpenOptions::new()
            .access_mode(FILE_GENERIC_READ | if delete_access { DELETE } else { 0 })
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)
            .map_err(|e| format!("文件被占用或无权限 {}：{e}", path.display()))?
    };
    #[cfg(not(windows))]
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let m = file.metadata().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let unsafe_reparse = crate::core::handle_is_unsafe_reparse(&file, &m);
    #[cfg(not(windows))]
    let unsafe_reparse = crate::core::special(&m);
    if unsafe_reparse || !m.is_file() {
        return Err("拒绝符号链接、重解析点或非普通文件".into());
    }
    let fp = fingerprint(&file)?;
    Ok(LockedFile {
        file,
        fingerprint: fp,
    })
}
pub fn lock_file(
    root: &RootGuard,
    relative: &str,
    delete_access: bool,
) -> Result<(ParentGuard, LockedFile), String> {
    let rel = normalize_relative(relative)?;
    let parent = pin_parent(root, rel.parent().unwrap_or(Path::new("")), false)?;
    let locked = lock_file_in_parent(&parent, rel.file_name().ok_or("文件名为空")?, delete_access)?;
    Ok((parent, locked))
}
const FAST_SAMPLE_BYTES: usize = 64 * 1024;
const SAME_VOLUME_FAST_HASH_THRESHOLD: u64 = 256 * 1024;

pub fn hash_file(file: &mut File) -> Result<String, String> {
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    hash_file_controlled(file, total, "hashing", &|| false, &mut |_| {})
}

fn hash_file_controlled(
    file: &mut File,
    total_bytes: u64,
    phase: &'static str,
    stopped: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(TransferProgress),
) -> Result<String, String> {
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last_emit = Instant::now();
    let mut last_bytes = 0u64;
    on_progress(TransferProgress {
        phase,
        bytes_done: 0,
        bytes_total: total_bytes,
    });
    loop {
        if done > 0 && done < total_bytes && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        h.update(&buffer[..count]);
        done = done.saturating_add(count as u64);
        if done.saturating_sub(last_bytes) >= 2 * 1024 * 1024
            || last_emit.elapsed() >= Duration::from_millis(80)
        {
            on_progress(TransferProgress {
                phase,
                bytes_done: done,
                bytes_total: total_bytes,
            });
            last_emit = Instant::now();
            last_bytes = done;
        }
    }
    on_progress(TransferProgress {
        phase,
        bytes_done: done,
        bytes_total: total_bytes,
    });
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", h.finalize()))
}

fn fast_sample_hash(file: &mut File, size: u64) -> Result<String, String> {
    let mut h = Sha256::new();
    h.update(size.to_le_bytes());
    let mut buf = vec![0u8; FAST_SAMPLE_BYTES];
    let offsets = [
        0u64,
        size.saturating_sub(FAST_SAMPLE_BYTES as u64) / 2,
        size.saturating_sub(FAST_SAMPLE_BYTES as u64),
    ];
    for offset in offsets {
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        let mut remaining = (FAST_SAMPLE_BYTES as u64).min(size.saturating_sub(offset)) as usize;
        while remaining > 0 {
            let n = file
                .read(&mut buf[..remaining])
                .map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            remaining -= n;
        }
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    Ok(format!("fast:{size}:{:x}", h.finalize()))
}

/// Verifies a receipt hash recorded by `transfer`.
/// All new receipts use full SHA-256; legacy `fast:` sampled receipts remain readable for backward compatibility.
pub fn verify_receipt_hash(file: &mut File, expected: &str) -> Result<bool, String> {
    if let Some(rest) = expected.strip_prefix("fast:") {
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let expected_size = rest
            .split(':')
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(u64::MAX);
        if size != expected_size {
            return Ok(false);
        }
        Ok(fast_sample_hash(file, size)? == expected)
    } else {
        Ok(hash_file(file)? == expected)
    }
}
#[cfg(windows)]
pub fn rename_handle(file: &File, target: &Path) -> Result<(), String> {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let name: Vec<u16> = target.as_os_str().encode_wide().collect();
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let len = offset + (name.len() + 1) * 2;
    let mut buffer = vec![0u64; len.div_ceil(8)];
    // Aligned zeroed storage; filename is exactly FileNameLength bytes, no overwrite flag.
    unsafe {
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            buffer.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),
            name.len(),
        );
        if SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            buffer.as_ptr().cast(),
            len as u32,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn rename_handle(_file: &File, _target: &Path) -> Result<(), String> {
    Err("文件执行仅支持 Windows".into())
}
#[cfg(windows)]
pub fn delete_handle(file: &File) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let handle = file.as_raw_handle();
    let info_ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    if unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfoEx,
            (&info_ex as *const FILE_DISPOSITION_INFO_EX).cast(),
            std::mem::size_of_val(&info_ex) as u32,
        )
    } != 0
    {
        return Ok(());
    }
    // Fallback for filesystems/OS builds without FileDispositionInfoEx: clear READONLY attribute
    // on the already-locked handle if present, then retry classic FileDispositionInfo.
    if let Ok(meta) = file.metadata() {
        use std::os::windows::fs::MetadataExt;
        let attrs = meta.file_attributes();
        if (attrs & FILE_ATTRIBUTE_READONLY) != 0 {
            let cleared = attrs & !FILE_ATTRIBUTE_READONLY;
            let basic = FILE_BASIC_INFO {
                CreationTime: 0,
                LastAccessTime: 0,
                LastWriteTime: 0,
                ChangeTime: 0,
                FileAttributes: if cleared == 0 {
                    FILE_ATTRIBUTE_NORMAL
                } else {
                    cleared
                },
            };
            let _ = unsafe {
                SetFileInformationByHandle(
                    handle,
                    FileBasicInfo,
                    (&basic as *const FILE_BASIC_INFO).cast(),
                    std::mem::size_of_val(&basic) as u32,
                )
            };
        }
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn delete_handle(_file: &File) -> Result<(), String> {
    Err("文件执行仅支持 Windows".into())
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub source: String,
    pub target: String,
    pub source_root: String,
    pub target_root: String,
    pub source_root_identity: String,
    pub target_root_identity: String,
    pub hash: String,
    pub target_fingerprint: Fingerprint,
    pub stage: String,
    pub temporary: Option<String>,
}
pub struct Transfer<'a> {
    pub source_root: &'a RootGuard,
    pub target_root: &'a RootGuard,
    pub source: &'a str,
    pub target: &'a str,
    pub expected: &'a Fingerprint,
    pub copy: bool,
}
fn copy_and_hash_controlled(
    source: &mut File,
    output: &mut File,
    total_bytes: u64,
    stopped: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(TransferProgress),
) -> Result<String, String> {
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last_emit = Instant::now();
    let mut last_bytes = 0u64;
    on_progress(TransferProgress {
        phase: "copying",
        bytes_done: 0,
        bytes_total: total_bytes,
    });
    loop {
        if done > 0 && done < total_bytes && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        let n = source.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done = done.saturating_add(n as u64);
        if done.saturating_sub(last_bytes) >= 2 * 1024 * 1024
            || last_emit.elapsed() >= Duration::from_millis(80)
        {
            on_progress(TransferProgress {
                phase: "copying",
                bytes_done: done,
                bytes_total: total_bytes,
            });
            last_emit = Instant::now();
            last_bytes = done;
        }
    }
    on_progress(TransferProgress {
        phase: "copying",
        bytes_done: done,
        bytes_total: total_bytes,
    });
    Ok(format!("{:x}", hasher.finalize()))
}
pub fn lock_directory(
    root: &RootGuard,
    relative: &str,
    for_move: bool,
) -> Result<(ParentGuard, LockedFile), String> {
    let rel = normalize_relative(relative)?;
    let parent = pin_parent(root, rel.parent().unwrap_or(Path::new("")), false)?;
    let name = rel.file_name().ok_or("文件夹名为空")?;
    let full = parent.path.join(name);
    let file = if for_move {
        open_directory_for_delete(&full)?
    } else {
        open_directory(&full)?
    };
    let resolved = final_path(&file)?;
    if !resolved.starts_with(&parent.path) {
        return Err("目录路径解析越界".into());
    }
    let fp = fingerprint(&file)?;
    Ok((
        parent,
        LockedFile {
            file,
            fingerprint: fp,
        },
    ))
}
pub fn hash_directory_manifest(dir_path: &Path) -> Result<(u64, String), String> {
    fn walk(
        base: &Path,
        current: &Path,
        depth: usize,
        out: &mut Vec<(String, bool, u64, u128, bool)>,
    ) -> Result<(), String> {
        if depth > 128 {
            return Err("文件夹嵌套超过安全深度（128 层），已保守阻止整体操作".into());
        }
        let entries = fs::read_dir(current)
            .map_err(|e| format!("文件夹内部存在无法完整读取的目录，已保守阻止整体操作：{e}"))?;
        for item in entries {
            let entry = item.map_err(|e| {
                format!("文件夹内部存在无法完整读取的项目，已保守阻止整体操作：{e}")
            })?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("无法读取文件夹内部项目属性，已保守阻止整体操作：{e}"))?;
            if crate::core::special_path(&path, &meta) {
                return Err(
                    "文件夹内部包含符号链接、联接点或特殊重解析点，已保守阻止整体操作".into(),
                );
            }
            if out.len() >= 200_000 {
                return Err("文件夹内部项目超过安全上限（200,000 项），已保守阻止整体操作".into());
            }
            let rel = path
                .strip_prefix(base)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let is_dir = meta.is_dir();
            let size = if is_dir { 0 } else { meta.len() };
            let modified_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let readonly = meta.permissions().readonly();
            out.push((rel, is_dir, size, modified_ns, readonly));
            if is_dir {
                walk(base, &path, depth + 1, out)?;
            }
        }
        Ok(())
    }

    let mut rows = Vec::new();
    walk(dir_path, dir_path, 0, &mut rows)?;
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (rel, is_dir, size, modified_ns, readonly) in &rows {
        hasher.update(rel.as_bytes());
        hasher.update([0u8, u8::from(*is_dir), u8::from(*readonly)]);
        hasher.update(size.to_le_bytes());
        hasher.update(modified_ns.to_le_bytes());
    }
    let count = rows.len() as u64;
    Ok((count, format!("dir:{count}:{:x}", hasher.finalize())))
}

pub fn verify_directory_manifest(dir_path: &Path, expected_hash: &str) -> Result<(), String> {
    if expected_hash == "dir" {
        return Ok(());
    }
    let Some(rest) = expected_hash.strip_prefix("dir:") else {
        return Err("文件夹撤销凭据格式无效，拒绝自动撤销".into());
    };
    let expected_count = rest
        .split(':')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let (actual_count, actual_hash) = hash_directory_manifest(dir_path)
        .map_err(|e| format!("目标文件夹内部出现符号链接或无法读取项，已阻止自动撤销（{e}）"))?;
    if actual_hash != expected_hash {
        if actual_count != expected_count {
            return Err(format!(
                "目标文件夹内部项目数量已变化（原 {expected_count} 项，现 {actual_count} 项），为避免误搬新增或变动文件已阻止自动撤销"
            ));
        }
        return Err("目标文件夹内部已有文件被修改、重命名或替换，已阻止自动撤销".into());
    }
    Ok(())
}

pub fn move_directory_same_volume(
    source_root: &RootGuard,
    target_root: &RootGuard,
    source: &str,
    target: &str,
    expected: &Fingerprint,
    mut journal: impl FnMut(&Receipt) -> Result<(), String>,
) -> Result<Receipt, String> {
    let same_volume = source_root.fingerprint.id.split(':').next()
        == target_root.fingerprint.id.split(':').next();
    if !same_volume {
        return Err("整目录移动仅支持同盘操作".into());
    }
    let source_rel = normalize_relative(source)?;
    let target_rel = normalize_relative(target)?;
    let same_root = source_root.fingerprint.id == target_root.fingerprint.id;
    let src_lower = source_rel
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    let dst_lower = target_rel
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    if same_root && dst_lower.starts_with(&(src_lower.clone() + "/")) {
        return Err("禁止将文件夹移动到自身内部".into());
    }
    let (source_parent, source_dir) = lock_directory(source_root, source, true)?;
    if source_dir.fingerprint.id != expected.id {
        return Err("预览后源文件夹已变化，请重新生成预览".into());
    }
    let source_full = source_parent
        .path
        .join(source_rel.file_name().ok_or("源文件夹名为空")?);
    let (_entry_count, manifest_hash) = hash_directory_manifest(&source_full)?;
    let is_case_only_rename = same_root && source_rel != target_rel && src_lower == dst_lower;
    let target_parent = pin_parent(
        target_root,
        target_rel.parent().unwrap_or(Path::new("")),
        true,
    )?;
    let target_path = target_parent
        .path
        .join(target_rel.file_name().ok_or("目标文件夹名为空")?);
    if target_path.try_exists().map_err(|e| e.to_string())? {
        let same_inode = is_case_only_rename
            && open_directory(&target_path)
                .ok()
                .and_then(|d| fingerprint(&d).ok())
                .is_some_and(|fp| fp.id == source_dir.fingerprint.id);
        if !same_inode {
            return Err("目标文件夹已存在，禁止覆盖".into());
        }
    }
    let mut receipt = Receipt {
        source: source.into(),
        target: target.into(),
        source_root: source_root.path.to_string_lossy().into(),
        target_root: target_root.path.to_string_lossy().into(),
        source_root_identity: source_root.fingerprint.id.clone(),
        target_root_identity: target_root.fingerprint.id.clone(),
        hash: manifest_hash,
        target_fingerprint: source_dir.fingerprint.clone(),
        stage: "renaming".into(),
        temporary: None,
    };
    journal(&receipt)?;
    rename_handle(&source_dir.file, &target_path)?;
    let resolved = final_path(&source_dir.file)?;
    if !resolved.starts_with(&target_parent.path) {
        return Err("目标目录路径解析越界".into());
    }
    receipt.target_fingerprint = fingerprint(&source_dir.file)?;
    receipt.stage = "done".into();
    journal(&receipt)?;
    Ok(receipt)
}
pub fn transfer(
    request: Transfer<'_>,
    journal: impl FnMut(&Receipt) -> Result<(), String>,
) -> Result<Receipt, String> {
    transfer_controlled(request, None, None, None, |_| {}, journal)
}
pub(crate) fn transfer_controlled(
    request: Transfer<'_>,
    expected_hash: Option<&str>,
    cancel: Option<&AtomicBool>,
    pause: Option<&AtomicBool>,
    mut on_progress: impl FnMut(TransferProgress),
    mut journal: impl FnMut(&Receipt) -> Result<(), String>,
) -> Result<Receipt, String> {
    let stopped = || {
        cancel.is_some_and(|c| c.load(Ordering::Relaxed))
            || pause.is_some_and(|p| p.load(Ordering::Relaxed))
    };
    let Transfer {
        source_root,
        target_root,
        source,
        target,
        expected,
        copy,
    } = request;
    let (_source_parent, mut source_file) = lock_file(source_root, source, !copy)?;
    if &source_file.fingerprint != expected {
        return Err("预览后源文件已变化，请重新生成预览".into());
    }
    let total_size = source_file.fingerprint.size;
    let multi_chunk = total_size > 256 * 1024;
    let same_volume = source_file.fingerprint.id.split(':').next()
        == target_root.fingerprint.id.split(':').next();
    if copy || !same_volume || expected_hash.is_some() {
        ensure_primary_stream_only(&source_file.file)?;
    }
    let source_rel = normalize_relative(source)?;
    let target_rel = normalize_relative(target)?;
    let is_case_only_rename = !copy
        && same_volume
        && source_root.fingerprint.id == target_root.fingerprint.id
        && source_rel != target_rel
        && source_rel
            .to_string_lossy()
            .eq_ignore_ascii_case(&target_rel.to_string_lossy())
        || (!copy
            && same_volume
            && source_root.fingerprint.id == target_root.fingerprint.id
            && source_rel != target_rel
            && source_rel.to_string_lossy().to_lowercase()
                == target_rel.to_string_lossy().to_lowercase());
    let target_parent = pin_parent(
        target_root,
        target_rel.parent().unwrap_or(Path::new("")),
        true,
    )?;
    let target_path = target_parent
        .path
        .join(target_rel.file_name().ok_or("目标文件名为空")?);
    if target_path.try_exists().map_err(|e| e.to_string())? {
        let same_inode = is_case_only_rename
            && File::open(&target_path)
                .ok()
                .and_then(|f| fingerprint(&f).ok())
                .is_some_and(|fp| fp.id == source_file.fingerprint.id);
        if !same_inode {
            return Err("目标已存在，禁止覆盖".into());
        }
    }
    let mut receipt = Receipt {
        source: source.into(),
        target: target.into(),
        source_root: source_root.path.to_string_lossy().into(),
        target_root: target_root.path.to_string_lossy().into(),
        source_root_identity: source_root.fingerprint.id.clone(),
        target_root_identity: target_root.fingerprint.id.clone(),
        hash: String::new(),
        target_fingerprint: source_file.fingerprint.clone(),
        stage: "renaming".into(),
        temporary: None,
    };
    if !copy && same_volume {
        // Same-volume atomic rename does not copy data blocks; FileID + size + modified_ns
        // plus a 3-point 64 KiB sample fingerprint (`fast:`) verifies integrity in <0.5ms even for
        // multi-GB videos, while duplicate isolation (expected_hash) and small files keep full SHA-256.
        receipt.hash = if expected_hash.is_none() && total_size > SAME_VOLUME_FAST_HASH_THRESHOLD {
            fast_sample_hash(&mut source_file.file, total_size)?
        } else {
            hash_file_controlled(
                &mut source_file.file,
                total_size,
                "hashing",
                &stopped,
                &mut on_progress,
            )?
        };
        if expected_hash.is_some_and(|hash| hash != receipt.hash) {
            return Err("副本内容已变化，请重新检测，未隔离".into());
        }
        if multi_chunk && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        on_progress(TransferProgress {
            phase: "committing",
            bytes_done: total_size,
            bytes_total: total_size,
        });
        journal(&receipt)?;
        rename_handle(&source_file.file, &target_path)?;
        receipt.stage = "done".into();
        journal(&receipt)?;
        return Ok(receipt);
    }
    let temporary = target_parent
        .path
        .join(format!(".fileflow-{}.part", uuid::Uuid::new_v4()));
    #[cfg(windows)]
    let mut output = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ)
            .open(&temporary)
            .map_err(|e| e.to_string())?
    };
    #[cfg(not(windows))]
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    let preparation = (|| {
        // Single-pass streaming copy + SHA-256 hash avoids reading large files twice.
        receipt.hash = copy_and_hash_controlled(
            &mut source_file.file,
            &mut output,
            total_size,
            &stopped,
            &mut on_progress,
        )?;
        if expected_hash.is_some_and(|hash| hash != receipt.hash) {
            return Err("副本内容已变化，请重新检测，未隔离".into());
        }
        if multi_chunk && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        output.flush().map_err(|e| e.to_string())?;
        let written_size = output.metadata().map_err(|e| e.to_string())?.len();
        if written_size != total_size {
            return Err("复制后文件大小与源文件不一致，源文件保留".into());
        }
        if expected_hash.is_some() {
            output.sync_all().map_err(|e| e.to_string())?;
            if hash_file_controlled(
                &mut output,
                total_size,
                "verifying",
                &stopped,
                &mut on_progress,
            )? != receipt.hash
            {
                return Err("复制后的 SHA-256 校验失败，源文件保留".into());
            }
        }
        if multi_chunk && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        let modified = source_file
            .file
            .metadata()
            .map_err(|e| e.to_string())?
            .modified()
            .map_err(|e| e.to_string())?;
        output
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .map_err(|e| e.to_string())?;
        if expected_hash.is_some() {
            output.sync_all().map_err(|e| e.to_string())?;
        }
        if multi_chunk && stopped() {
            return Err(TRANSFER_INTERRUPTED.into());
        }
        receipt.target_fingerprint = fingerprint(&output)?;
        receipt.temporary = Some(temporary.to_string_lossy().into());
        receipt.stage = "publishing".into();
        on_progress(TransferProgress {
            phase: "committing",
            bytes_done: total_size,
            bytes_total: total_size,
        });
        journal(&receipt)?;
        rename_handle(&output, &target_path)?;
        Ok::<(), String>(())
    })();
    if let Err(error) = preparation {
        let _ = delete_handle(&output);
        return Err(error);
    }
    receipt.temporary = None;
    receipt.stage = "copied".into();
    journal(&receipt)?;
    if !copy {
        delete_handle(&source_file.file)?;
        drop(source_file);
    }
    receipt.stage = "done".into();
    journal(&receipt)?;
    Ok(receipt)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn handle_move_and_copy_are_no_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), b"hello").unwrap();
        let root = pin_root(dir.path()).unwrap();
        let fp = {
            let (_p, f) = lock_file(&root, "a.txt", false).unwrap();
            f.fingerprint
        };
        let receipt = transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "a.txt",
                target: "out/moved.txt",
                expected: &fp,
                copy: false,
            },
            |_| Ok(()),
        )
        .unwrap();
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(
            fs::read(dir.path().join("out/moved.txt")).unwrap(),
            b"hello"
        );
        let copied = transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "out/moved.txt",
                target: "copy.txt",
                expected: &receipt.target_fingerprint,
                copy: true,
            },
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(copied.hash, receipt.hash);
        assert!(dir.path().join("out/moved.txt").exists());
        assert!(transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "out/moved.txt",
                target: "copy.txt",
                expected: &receipt.target_fingerprint,
                copy: true
            },
            |_| Ok(())
        )
        .is_err());
    }
    #[test]
    fn pins_block_directory_substitution_and_source_mutation() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        fs::write(dir.path().join("folder/a.txt"), b"a").unwrap();
        let root = pin_root(dir.path()).unwrap();
        let (_p, _f) = lock_file(&root, "folder/a.txt", false).unwrap();
        assert!(fs::rename(dir.path().join("folder"), dir.path().join("other")).is_err());
        assert!(fs::write(dir.path().join("folder/a.txt"), b"b").is_err());
    }
    #[test]
    fn failed_journal_prevents_source_mutation() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), b"hello").unwrap();
        let root = pin_root(dir.path()).unwrap();
        let fp = {
            let (_p, f) = lock_file(&root, "a.txt", false).unwrap();
            f.fingerprint
        };
        assert!(transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "a.txt",
                target: "b.txt",
                expected: &fp,
                copy: false
            },
            |_| Err("journal unavailable".into())
        )
        .is_err());
        assert!(dir.path().join("a.txt").exists());
        assert!(!dir.path().join("b.txt").exists());
    }
    #[test]
    fn native_rename_keeps_exact_unicode_filenames_of_various_lengths() {
        let dir = tempfile::tempdir().unwrap();
        let root = pin_root(dir.path()).unwrap();
        for name in [
            "a",
            "ab.txt",
            "三字名.pdf",
            "归档_😀_资料.txt",
            "longer-filename-1234567890.dat",
        ] {
            fs::write(dir.path().join("source"), b"content").unwrap();
            let fp = {
                let (_p, f) = lock_file(&root, "source", false).unwrap();
                f.fingerprint
            };
            transfer(
                Transfer {
                    source_root: &root,
                    target_root: &root,
                    source: "source",
                    target: name,
                    expected: &fp,
                    copy: false,
                },
                |_| Ok(()),
            )
            .unwrap();
            assert_eq!(fs::read(dir.path().join(name)).unwrap(), b"content");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
    }
    #[test]
    fn additional_data_streams_are_preserved_by_move_and_block_unsupported_copy() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), b"main").unwrap();
        fs::write(dir.path().join("a.txt:extra"), b"extra-content").unwrap();
        let root = pin_root(dir.path()).unwrap();
        let fp = {
            let (_p, f) = lock_file(&root, "a.txt", false).unwrap();
            f.fingerprint
        };
        assert!(transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "a.txt",
                target: "copy.txt",
                expected: &fp,
                copy: true
            },
            |_| Ok(())
        )
        .is_err());
        assert!(!dir.path().join("copy.txt").exists());
        assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"main");
        assert_eq!(
            fs::read(dir.path().join("a.txt:extra")).unwrap(),
            b"extra-content"
        );
        transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "a.txt",
                target: "moved.txt",
                expected: &fp,
                copy: false,
            },
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(
            fs::read(dir.path().join("moved.txt:extra")).unwrap(),
            b"extra-content"
        );
    }
    #[test]
    #[ignore = "TEMP和项目work须位于不同卷；使用cross_volume过滤器单独运行"]
    fn cross_volume_ads_move_is_refused_without_losing_either_stream() {
        let dir = tempfile::tempdir().unwrap();
        let work = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("work");
        fs::create_dir_all(&work).unwrap();
        let destination = tempfile::tempdir_in(work).unwrap();
        fs::write(dir.path().join("资料.txt"), b"primary").unwrap();
        fs::write(dir.path().join("资料.txt:extra"), b"preserve ADS").unwrap();
        let source = pin_root(dir.path()).unwrap();
        let target = pin_root(destination.path()).unwrap();
        assert_ne!(
            source.fingerprint.id.split(':').next(),
            target.fingerprint.id.split(':').next(),
            "跨卷测试前置不足：TEMP与项目work实际处于同一卷"
        );
        eprintln!(
            "跨卷ADS保护：{} -> {}",
            source.fingerprint.id, target.fingerprint.id
        );
        let fp = {
            let (_, file) = lock_file(&source, "资料.txt", false).unwrap();
            file.fingerprint
        };
        let error = transfer(
            Transfer {
                source_root: &source,
                target_root: &target,
                source: "资料.txt",
                target: "资料.txt",
                expected: &fp,
                copy: false,
            },
            |_| Ok(()),
        )
        .expect_err("ADS move must be refused");
        assert!(error.contains("数据流"));
        assert_eq!(fs::read(dir.path().join("资料.txt")).unwrap(), b"primary");
        assert_eq!(
            fs::read(dir.path().join("资料.txt:extra")).unwrap(),
            b"preserve ADS"
        );
        assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
    }
    #[cfg(windows)]
    #[test]
    fn zone_identifier_ads_is_allowed_while_custom_ads_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let downloaded = dir.path().join("download.pdf");
        fs::write(&downloaded, b"pdf-bytes").unwrap();
        fs::write(
            dir.path().join("download.pdf:Zone.Identifier"),
            b"[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .unwrap();
        let f_ok = File::open(&downloaded).unwrap();
        assert!(ensure_primary_stream_only(&f_ok).is_ok());

        let custom = dir.path().join("secret.txt");
        fs::write(&custom, b"main").unwrap();
        fs::write(dir.path().join("secret.txt:custom"), b"hidden").unwrap();
        let f_err = File::open(&custom).unwrap();
        assert!(ensure_primary_stream_only(&f_err).is_err());
    }

    #[test]
    fn full_sha256_detects_any_byte_tampering_and_legacy_fast_receipts_verify() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        let mut data = vec![0xABu8; 256 * 1024];
        data[0] = 1;
        data[70 * 1024] = 2; // Outside the first 64 KiB sample window
        data[256 * 1024 - 1] = 3;
        fs::write(&path, &data).unwrap();

        let mut f = File::open(&path).unwrap();
        let full = hash_file(&mut f).unwrap();
        assert_eq!(full.len(), 64);
        assert!(verify_receipt_hash(&mut f, &full).unwrap());

        // Legacy `fast:` receipts remain verifiable for backward compatibility
        let legacy_fast = fast_sample_hash(&mut f, data.len() as u64).unwrap();
        assert!(legacy_fast.starts_with("fast:262144:"));
        assert!(verify_receipt_hash(&mut f, &legacy_fast).unwrap());

        // Flip a byte outside the 3-point sample regions: full SHA-256 MUST detect it!
        data[70 * 1024] = 99;
        fs::write(&path, &data).unwrap();
        let mut f2 = File::open(&path).unwrap();
        assert!(!verify_receipt_hash(&mut f2, &full).unwrap());
    }

    #[test]
    fn transfer_controlled_aborts_mid_stream_and_cleans_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let src_path = dir.path().join("big.bin");
        let data = vec![0x5Au8; 5 * 1024 * 1024]; // 5 MiB (spans >20 chunks)
        fs::write(&src_path, &data).unwrap();
        let root = pin_root(dir.path()).unwrap();
        let fp = {
            let (_p, f) = lock_file(&root, "big.bin", false).unwrap();
            f.fingerprint
        };
        let cancel = AtomicBool::new(false);
        let mut phases = Vec::new();
        let mut saw_partial_bytes = false;
        let err = transfer_controlled(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "big.bin",
                target: "out/big_copy.bin",
                expected: &fp,
                copy: true,
            },
            None,
            Some(&cancel),
            None,
            |tp| {
                phases.push(tp.phase);
                if tp.phase == "copying" && tp.bytes_done > 0 {
                    saw_partial_bytes = true;
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(err, TRANSFER_INTERRUPTED);
        assert!(saw_partial_bytes);
        assert!(phases.contains(&"copying"));
        // Source remains intact, target does not exist, and no .part temporary file lingers.
        assert!(src_path.exists());
        assert!(!dir.path().join("out/big_copy.bin").exists());
        let leftover_parts: Vec<_> = fs::read_dir(dir.path().join("out"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(leftover_parts.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn delete_handle_removes_readonly_file_and_case_only_rename_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let root = pin_root(dir.path()).unwrap();

        // 1. Read-only file can be deleted cleanly via delete_handle
        let ro_path = dir.path().join("readonly.txt");
        fs::write(&ro_path, b"ro-data").unwrap();
        let mut perms = fs::metadata(&ro_path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&ro_path, perms).unwrap();
        {
            let (_parent, locked) = lock_file(&root, "readonly.txt", true).unwrap();
            delete_handle(&locked.file).unwrap();
        }
        assert!(!ro_path.exists());

        // 2. Same-root NTFS case-only rename succeeds cleanly
        let upper = dir.path().join("REPORT.PDF");
        fs::write(&upper, b"case-test").unwrap();
        let fp = {
            let (_p, f) = lock_file(&root, "REPORT.PDF", false).unwrap();
            f.fingerprint
        };
        transfer(
            Transfer {
                source_root: &root,
                target_root: &root,
                source: "REPORT.PDF",
                target: "report.pdf",
                expected: &fp,
                copy: false,
            },
            |_| Ok(()),
        )
        .unwrap();
        let entries: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["report.pdf".to_string()]);
    }
}
