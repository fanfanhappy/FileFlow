use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    time::{Instant, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchOutcome {
    Matched,
    Unmatched,
    Indeterminate,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: String,
    pub parent: String,
    #[serde(default)]
    pub parent_name: String,
    pub name: String,
    pub extension: String,
    pub directory: bool,
    pub size: u64,
    pub files: u64,
    pub modified: Option<u64>,
    #[serde(default)]
    pub modified_ns: Option<u128>,
    pub readonly: bool,
    #[serde(default)]
    pub created: Option<u64>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub system: bool,
    pub category: String,
    pub categories: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif_camera: Option<String>,
    #[serde(skip)]
    pub abs_path: Option<PathBuf>,
    #[serde(skip)]
    pub download_url_unreadable: bool,
    #[serde(skip)]
    pub content_matches: BTreeMap<String, MatchOutcome>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub id: String,
    pub root_id: String,
    pub entries: Vec<Entry>,
    pub warnings: Vec<String>,
    pub skipped: u64,
    pub cancelled: bool,
    pub timestamp: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub metadata_ms: u64,
    #[serde(default)]
    pub storage_ms: u64,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub root_id: String,
    pub entries: usize,
    pub files: u64,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub stage: &'static str,
    pub preview_entries: Vec<Entry>,
}
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[cfg(windows)]
fn is_cloud_placeholder_reparse_tag(tag: u32) -> bool {
    // Windows Cloud Filter API (OneDrive / iCloud Drive Files On-Demand):
    // IO_REPARSE_TAG_CLOUD (0x9000001A) .. IO_REPARSE_TAG_CLOUD_F (0x9000F01A)
    (tag & 0xFFFF_0FFF) == 0x9000_001A
}

/// Returns true when Windows file attributes indicate an online-only / unhydrated
/// cloud placeholder (`OFFLINE`, `RECALL_ON_OPEN`, or `RECALL_ON_DATA_ACCESS`).
/// Skipping these by default prevents silent network hydration/downloads.
pub fn is_unhydrated_cloud_placeholder(attrs: u32) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attrs
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

#[cfg(windows)]
fn path_reparse_tag(path: &Path) -> Option<u32> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW},
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let handle = unsafe { FindFirstFileW(wide.as_ptr(), &mut data) };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }
    unsafe { FindClose(handle) };
    Some(data.dwReserved0)
}

#[cfg(windows)]
pub fn handle_is_unsafe_reparse(file: &std::fs::File, m: &fs::Metadata) -> bool {
    use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_TAG_INFO,
    };
    if m.file_type().is_symlink() {
        return true;
    }
    let attrs = m.file_attributes();
    if is_unhydrated_cloud_placeholder(attrs) {
        return true;
    }
    if attrs & 0x400 == 0 {
        return false;
    }
    let mut info: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if ok == 0 {
        return true;
    }
    !is_cloud_placeholder_reparse_tag(info.ReparseTag)
}

pub fn special_path(path: &Path, m: &fs::Metadata) -> bool {
    if m.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attrs = m.file_attributes();
        if is_unhydrated_cloud_placeholder(attrs) {
            return true;
        }
        if attrs & 0x400 != 0 {
            if let Some(tag) = path_reparse_tag(path) {
                return !is_cloud_placeholder_reparse_tag(tag);
            }
            return true;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    false
}

pub fn special(m: &fs::Metadata) -> bool {
    if m.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attrs = m.file_attributes();
        if attrs & 0x400 != 0 || is_unhydrated_cloud_placeholder(attrs) {
            return true;
        }
    }
    false
}
fn hidden(p: &Path, m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 6 != 0 {
            return true;
        }
    }
    let _ = m;
    p.file_name()
        .is_some_and(|x| x.to_string_lossy().starts_with('.'))
}
fn hidden_attribute(path: &Path, m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 2 != 0 {
            return true;
        }
    }
    let _ = m;
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}
fn system(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 4 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = m;
        false
    }
}
pub fn authorized(path: &Path) -> Result<PathBuf, String> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if let Ok(m) = fs::symlink_metadata(&current) {
            if special_path(&current, &m) {
                return Err("不允许选择符号链接或重解析点".into());
            }
        }
    }
    let p = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !p.is_dir() {
        return Err("请选择文件夹".into());
    }
    Ok(p)
}
pub fn category(ext: &str) -> String {
    match ext {
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => "音乐",
        "jpg" | "jpeg" | "jfif" | "png" | "webp" | "avif" | "gif" | "svg" | "bmp" | "heic"
        | "heif" | "ico" | "tif" | "tiff" | "dng" | "raw" | "cr2" | "cr3" | "arw" | "nef" => "图片",
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "3gp" | "ts" | "mts" => {
            "视频"
        }
        "pdf" | "doc" | "docx" | "txt" | "xls" | "xlsx" | "ppt" | "pptx" | "md" | "csv" | "rtf"
        | "wps" | "et" | "dps" | "ofd" => "文档",
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" => "压缩包",
        _ => "其他",
    }
    .into()
}
pub fn scan(root: &Path, root_id: String, cancel: &AtomicBool) -> Result<Scan, String> {
    scan_with_progress(root, root_id, cancel, |_| {})
}
pub fn scan_selected(
    root: &Path,
    root_id: String,
    paths: &[PathBuf],
    cancel: &AtomicBool,
) -> Result<Scan, String> {
    let root = authorized(root)?;
    #[cfg(windows)]
    let root_guard = crate::secure::pin_root(&root)?;
    let metadata = fs::metadata(&root).map_err(|e| e.to_string())?;
    let sample = ScanSample::default();
    let mut scan = Scan {
        id: uuid::Uuid::new_v4().to_string(),
        root_id,
        entries: vec![Entry {
            path: String::new(),
            parent: String::new(),
            parent_name: root
                .parent()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            name: root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            extension: String::new(),
            directory: true,
            size: 0,
            files: 0,
            modified: metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_secs()),
            readonly: metadata.permissions().readonly(),
            created: metadata
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_secs()),
            hidden: hidden_attribute(&root, &metadata),
            system: system(&metadata),
            modified_ns: metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_nanos()),
            category: "其他".into(),
            categories: BTreeMap::new(),
            download_url: None,
            exif_date: None,
            exif_camera: None,
            abs_path: None,
            download_url_unreadable: false,
            content_matches: BTreeMap::new(),
        }],
        warnings: vec![],
        skipped: 0,
        cancelled: false,
        timestamp: now(),
        duration_ms: 0,
        metadata_ms: 0,
        storage_ms: 0,
    };
    let mut normalized = vec![];
    for path in paths {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                scan.skipped += 1;
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        if special_path(path, &metadata) {
            scan.skipped += 1;
            continue;
        }
        if metadata.is_dir() {
            authorized(path)?;
        } else {
            authorized(path.parent().ok_or("文件缺少父目录")?)?;
        }
        let p = fs::canonicalize(path).map_err(|e| e.to_string())?;
        if !p.starts_with(&root) {
            return Err("拖入文件不在授权目录内".into());
        }
        normalized.push(p);
    }
    normalized.sort();
    normalized.dedup();
    let mut selected: Vec<PathBuf> = vec![];
    for path in normalized {
        if !selected.iter().any(|p| path.starts_with(p)) {
            selected.push(path);
        }
    }
    if selected.iter().any(|p| p == &root) {
        return scan_with_progress(&root, scan.root_id, cancel, |_| {});
    }
    let started = Instant::now();
    let mut report = |_| {};
    let mut walker = Walker {
        root: &root,
        include_special: false,
        scope: None,
        cancel,
        scan: &mut scan,
        report: &mut report,
        started,
        last_report: started,
        files: 0,
        bytes: 0,
        shared_entries: None,
        shared_files: None,
        shared_bytes: None,
        sample: &sample,
    };
    for path in selected {
        #[cfg(windows)]
        let _parent_guard = crate::secure::pin_parent(
            &root_guard,
            path.strip_prefix(&root)
                .map_err(|e| e.to_string())?
                .parent()
                .unwrap_or(Path::new("")),
            false,
        )?;
        let before = walker.scan.entries.len();
        walker.visit(&path, "", 1, None)?;
        if walker.scan.entries.len() > before {
            let (parents, children) = walker.scan.entries.split_at_mut(before);
            parents[0].size += children[0].size;
            parents[0].files += children[0].files;
            for (k, v) in &children[0].categories {
                *parents[0].categories.entry(k.clone()).or_default() += v;
            }
        }
    }
    scan.cancelled = cancel.load(Ordering::Relaxed);
    scan.duration_ms = started.elapsed().as_millis() as u64;
    Ok(scan)
}
pub fn scan_with_progress(
    root: &Path,
    root_id: String,
    cancel: &AtomicBool,
    report: impl FnMut(ScanProgress),
) -> Result<Scan, String> {
    scan_with_options(root, root_id, cancel, false, report)
}
pub fn scan_with_options(
    root: &Path,
    root_id: String,
    cancel: &AtomicBool,
    include_special: bool,
    report: impl FnMut(ScanProgress),
) -> Result<Scan, String> {
    scan_scoped(root, root_id, cancel, include_special, None, report)
}
pub fn scan_monitor(
    root: &Path,
    root_id: String,
    cancel: &AtomicBool,
    recursive: bool,
    excluded: &[String],
) -> Result<Scan, String> {
    scan_scoped(
        root,
        root_id,
        cancel,
        false,
        Some((recursive, excluded.to_vec())),
        |_| {},
    )
}
fn scan_scoped(
    root: &Path,
    root_id: String,
    cancel: &AtomicBool,
    include_special: bool,
    scope: Option<(bool, Vec<String>)>,
    mut report: impl FnMut(ScanProgress),
) -> Result<Scan, String> {
    let started = Instant::now();
    let sample = ScanSample::default();
    let root = authorized(root)?;
    #[cfg(windows)]
    let _root_guard = crate::secure::pin_root(&root)?;
    let mut s = Scan {
        id: uuid::Uuid::new_v4().to_string(),
        root_id: root_id.clone(),
        entries: vec![],
        warnings: vec![],
        skipped: 0,
        cancelled: false,
        timestamp: now(),
        duration_ms: 0,
        metadata_ms: 0,
        storage_ms: 0,
    };
    let root_meta = fs::symlink_metadata(&root).map_err(|e| e.to_string())?;
    if special_path(&root, &root_meta) || !root_meta.is_dir() {
        return Err("目录不可访问或为重解析点".into());
    }
    let root_name = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let root_parent_name = root
        .parent()
        .and_then(|p| p.file_name())
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    s.entries.push(Entry {
        path: String::new(),
        parent: String::new(),
        parent_name: root_parent_name,
        name: root_name,
        extension: String::new(),
        directory: true,
        size: 0,
        files: 0,
        modified: root_meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|t| t.as_secs()),
        readonly: root_meta.permissions().readonly(),
        created: root_meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|t| t.as_secs()),
        hidden: hidden_attribute(&root, &root_meta),
        system: system(&root_meta),
        modified_ns: root_meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|t| t.as_nanos()),
        category: "其他".into(),
        categories: BTreeMap::new(),
        download_url: None,
        exif_date: None,
        exif_camera: None,
        abs_path: None,
        download_url_unreadable: false,
        content_matches: BTreeMap::new(),
    });
    report(ScanProgress {
        root_id: s.root_id.clone(),
        entries: 0,
        files: 0,
        bytes: 0,
        elapsed_ms: 0,
        stage: "scanning",
        preview_entries: vec![],
    });

    let mut top_dirs: Vec<(PathBuf, fs::Metadata)> = Vec::new();
    let mut top_files: Vec<(PathBuf, fs::Metadata)> = Vec::new();
    match fs::read_dir(&root) {
        Ok(children) => {
            for child in children {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                match child {
                    Ok(c) => {
                        let child_path = c.path();
                        match c.metadata() {
                            Ok(meta) => {
                                if meta.is_dir() {
                                    top_dirs.push((child_path, meta));
                                } else {
                                    top_files.push((child_path, meta));
                                }
                            }
                            Err(e) => {
                                if s.warnings.len() < 500 {
                                    s.warnings.push(format!("{}: {e}", child_path.display()));
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if s.warnings.len() < 500 {
                            s.warnings.push(e.to_string());
                        }
                    }
                }
            }
        }
        Err(e) => {
            if s.warnings.len() < 500 {
                s.warnings.push(format!("{}: {e}", root.display()));
            }
        }
    }

    // Visit top-level files directly on the main thread.
    if !top_files.is_empty() {
        let mut walker = Walker {
            root: &root,
            include_special,
            scope: scope.clone(),
            cancel,
            scan: &mut s,
            report: &mut report,
            started,
            last_report: started,
            files: 0,
            bytes: 0,
            shared_entries: None,
            shared_files: None,
            shared_bytes: None,
            sample: &sample,
        };
        for (child_path, meta) in top_files {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let before = walker.scan.entries.len();
            walker.visit(&child_path, "", 1, Some(meta))?;
            if walker.scan.entries.len() > before {
                let (parents, children) = walker.scan.entries.split_at_mut(before);
                let child = &children[0];
                parents[0].size += child.size;
                parents[0].files += child.files;
                for (k, v) in &child.categories {
                    *parents[0].categories.entry(k.clone()).or_default() += v;
                }
            }
        }
    }

    let allow_parallel = top_dirs.len() >= 2 && !scope.as_ref().is_some_and(|(rec, _)| !*rec);
    if !allow_parallel {
        let mut walker = Walker {
            root: &root,
            include_special,
            scope,
            cancel,
            scan: &mut s,
            report: &mut report,
            started,
            last_report: started,
            files: 0,
            bytes: 0,
            shared_entries: None,
            shared_files: None,
            shared_bytes: None,
            sample: &sample,
        };
        walker.files = walker.scan.entries[0].files;
        walker.bytes = walker.scan.entries[0].size;
        for (child_path, meta) in top_dirs {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let before = walker.scan.entries.len();
            walker.visit(&child_path, "", 1, Some(meta))?;
            if walker.scan.entries.len() > before {
                let (parents, children) = walker.scan.entries.split_at_mut(before);
                let child = &children[0];
                parents[0].size += child.size;
                parents[0].files += child.files;
                for (k, v) in &child.categories {
                    *parents[0].categories.entry(k.clone()).or_default() += v;
                }
            }
        }
    } else {
        // Bounded parallel scan across top-level subdirectories (max 4 workers).
        // Progress callbacks stay on the caller thread to avoid requiring `Send` on `report`.
        let workers = top_dirs.len().min(4);
        let cursor = AtomicUsize::new(0);
        let shared_entries = AtomicUsize::new(s.entries.len());
        let shared_files = AtomicU64::new(s.entries[0].files);
        let shared_bytes = AtomicU64::new(s.entries[0].size);
        let active_workers = AtomicUsize::new(workers);
        let chunks: std::sync::Mutex<Vec<(usize, Scan)>> = std::sync::Mutex::new(Vec::new());
        let first_err: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        let root_ref = &root;
        let scope_ref = &scope;
        let root_id_ref = &root_id;
        std::thread::scope(|th| {
            for _ in 0..workers {
                th.spawn(|| {
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if first_err.lock().is_ok_and(|g| g.is_some()) {
                            break;
                        }
                        let idx = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some((child_path, meta)) = top_dirs.get(idx) else {
                            break;
                        };
                        let mut local = Scan {
                            id: String::new(),
                            root_id: root_id_ref.clone(),
                            entries: Vec::new(),
                            warnings: Vec::new(),
                            skipped: 0,
                            cancelled: false,
                            timestamp: 0,
                            duration_ms: 0,
                            metadata_ms: 0,
                            storage_ms: 0,
                        };
                        let mut noop_report = |_: ScanProgress| {};
                        let mut walker = Walker {
                            root: root_ref,
                            include_special,
                            scope: scope_ref.clone(),
                            cancel,
                            scan: &mut local,
                            report: &mut noop_report,
                            started,
                            last_report: started,
                            files: 0,
                            bytes: 0,
                            shared_entries: Some(&shared_entries),
                            shared_files: Some(&shared_files),
                            shared_bytes: Some(&shared_bytes),
                            sample: &sample,
                        };
                        if let Err(err) = walker.visit(child_path, "", 1, Some(meta.clone())) {
                            if let Ok(mut g) = first_err.lock() {
                                if g.is_none() {
                                    *g = Some(err);
                                }
                            }
                            break;
                        }
                        if let Ok(mut out) = chunks.lock() {
                            out.push((idx, local));
                        }
                    }
                    active_workers.fetch_sub(1, Ordering::Release);
                });
            }
            while active_workers.load(Ordering::Acquire) > 0 {
                std::thread::sleep(std::time::Duration::from_millis(120));
                report(ScanProgress {
                    root_id: root_id_ref.clone(),
                    entries: shared_entries.load(Ordering::Relaxed),
                    files: shared_files.load(Ordering::Relaxed),
                    bytes: shared_bytes.load(Ordering::Relaxed),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    stage: "scanning",
                    preview_entries: sample.snapshot(),
                });
            }
        });
        if let Some(err) = first_err.into_inner().ok().flatten() {
            return Err(err);
        }
        let mut merged = chunks.into_inner().unwrap_or_default();
        merged.sort_by_key(|(idx, _)| *idx);
        for (_, chunk) in merged {
            s.skipped += chunk.skipped;
            for w in chunk.warnings {
                if s.warnings.len() < 500 {
                    s.warnings.push(w);
                }
            }
            if let Some(first) = chunk.entries.first() {
                s.entries[0].size += first.size;
                s.entries[0].files += first.files;
                if first.modified.unwrap_or(0) > s.entries[0].modified.unwrap_or(0) {
                    s.entries[0].modified = first.modified;
                }
                if first.modified_ns.unwrap_or(0) > s.entries[0].modified_ns.unwrap_or(0) {
                    s.entries[0].modified_ns = first.modified_ns;
                }
                for (k, v) in &first.categories {
                    *s.entries[0].categories.entry(k.clone()).or_default() += v;
                }
            }
            s.entries.extend(chunk.entries);
        }
    }

    report(ScanProgress {
        root_id: s.root_id.clone(),
        entries: s.entries.len(),
        files: s.entries[0].files,
        bytes: s.entries[0].size,
        elapsed_ms: started.elapsed().as_millis() as u64,
        stage: "saving",
        preview_entries: sample.snapshot(),
    });
    s.cancelled = cancel.load(Ordering::Relaxed);
    s.duration_ms = started.elapsed().as_millis() as u64;
    s.metadata_ms = s.duration_ms;
    Ok(s)
}
// Bound transfer cost during scanning: initial discovered file sample, not a complete result.
#[derive(Default)]
struct ScanSample {
    entries: std::sync::Mutex<Vec<Entry>>,
    count: AtomicUsize,
}
impl ScanSample {
    fn push(&self, e: &Entry) {
        if self.count.load(Ordering::Relaxed) >= 512 {
            return;
        }
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() < 512 {
                entries.push(e.clone());
                self.count.store(entries.len(), Ordering::Relaxed);
            }
        }
    }
    fn snapshot(&self) -> Vec<Entry> {
        self.entries.lock().map(|e| e.clone()).unwrap_or_default()
    }
}
struct Walker<'a, F> {
    root: &'a Path,
    include_special: bool,
    scope: Option<(bool, Vec<String>)>,
    cancel: &'a AtomicBool,
    scan: &'a mut Scan,
    report: &'a mut F,
    started: Instant,
    last_report: Instant,
    files: u64,
    bytes: u64,
    shared_entries: Option<&'a AtomicUsize>,
    shared_files: Option<&'a AtomicU64>,
    shared_bytes: Option<&'a AtomicU64>,
    sample: &'a ScanSample,
}
impl<F: FnMut(ScanProgress)> Walker<'_, F> {
    fn publish(&mut self, stage: &'static str) {
        (self.report)(ScanProgress {
            root_id: self.scan.root_id.clone(),
            entries: self.scan.entries.len(),
            files: self.files,
            bytes: self.bytes,
            elapsed_ms: self.started.elapsed().as_millis() as u64,
            stage,
            preview_entries: if self.shared_entries.is_none() {
                self.sample.snapshot()
            } else {
                vec![]
            },
        });
        self.last_report = Instant::now();
    }
    fn visit(
        &mut self,
        path: &Path,
        parent: &str,
        depth: usize,
        metadata: Option<fs::Metadata>,
    ) -> Result<(), String> {
        let cancel = self.cancel;
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self.last_report.elapsed().as_millis() >= 120 {
            self.publish("scanning");
        }
        let root = self.root;
        let s = &mut self.scan;
        if depth > 128 {
            return Err("超过扫描安全上限（100,000 项 / 128 层），请选择更小目录".into());
        }
        let total_count = match self.shared_entries {
            Some(counter) => counter.load(Ordering::Relaxed),
            None => s.entries.len(),
        };
        if total_count >= 100_000 {
            return Err("超过扫描安全上限（100,000 项 / 128 层），请选择更小目录".into());
        }
        // DirEntry::metadata never follows symlinks and is already cached on Windows.
        let m = match metadata
            .map(Ok)
            .unwrap_or_else(|| fs::symlink_metadata(path))
        {
            Ok(m) => m,
            Err(e) => {
                if s.warnings.len() < 500 {
                    s.warnings.push(format!("{}: {e}", path.display()));
                }
                return Ok(());
            }
        };
        if special_path(path, &m) || (!self.include_special && depth > 0 && hidden(path, &m)) {
            s.skipped += 1;
            return Ok(());
        }
        if let Some((recursive, excluded)) = &self.scope {
            let relative = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/")
                .to_lowercase();
            if depth > 0
                && ((!recursive && m.is_dir())
                    || excluded
                        .iter()
                        .any(|x| relative == *x || relative.starts_with(&format!("{x}/"))))
            {
                s.skipped += 1;
                return Ok(());
            }
        }
        #[cfg(windows)]
        let _directory_guard = if m.is_dir() {
            match crate::secure::open_directory(path) {
                Ok(handle) => Some(handle),
                Err(error) => {
                    if s.warnings.len() < 500 {
                        s.warnings.push(error);
                    }
                    s.skipped += 1;
                    return Ok(());
                }
            }
        } else {
            None
        };
        // Children come exclusively from read_dir on a checked parent. Only directories
        // need handle/path resolution before descent; regular files are metadata-only.
        // No file is opened or its contents read. Reparse points were rejected above.
        if !path.starts_with(root) {
            s.skipped += 1;
            return Ok(());
        }
        if m.is_dir() {
            #[cfg(windows)]
            let canonical = match _directory_guard
                .as_ref()
                .ok_or_else(|| "目录句柄缺失".to_string())
                .and_then(crate::secure::final_path)
            {
                Ok(p) => p,
                Err(e) => {
                    if s.warnings.len() < 500 {
                        s.warnings.push(format!("{}: {e}", path.display()));
                    }
                    return Ok(());
                }
            };
            #[cfg(not(windows))]
            let canonical = match fs::canonicalize(path) {
                Ok(p) => p,
                Err(e) => {
                    if s.warnings.len() < 500 {
                        s.warnings.push(format!("{}: {e}", path.display()));
                    }
                    return Ok(());
                }
            };
            if !canonical.starts_with(root) {
                s.skipped += 1;
                return Ok(());
            }
        }
        if !m.is_dir() && !m.is_file() {
            s.skipped += 1;
            return Ok(());
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .to_string();
        let ext = if m.is_dir() {
            String::new()
        } else {
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        };
        let cat = category(&ext);
        let mut cats = BTreeMap::new();
        if m.is_file() {
            cats.insert(cat.clone(), m.len());
            self.files += 1;
            self.bytes += m.len();
            if let Some(c) = self.shared_files {
                c.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(c) = self.shared_bytes {
                c.fetch_add(m.len(), Ordering::Relaxed);
            }
        }
        if let Some(c) = self.shared_entries {
            if c.fetch_add(1, Ordering::Relaxed) >= 100_000 {
                return Err("超过扫描安全上限（100,000 项 / 128 层），请选择更小目录".into());
            }
        }
        let idx = s.entries.len();
        s.entries.push(Entry {
            path: rel.clone(),
            parent: parent.into(),
            parent_name: path
                .parent()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            extension: ext,
            directory: m.is_dir(),
            size: if m.is_file() { m.len() } else { 0 },
            files: if m.is_file() { 1 } else { 0 },
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_secs()),
            readonly: m.permissions().readonly(),
            created: m
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_secs()),
            hidden: hidden_attribute(path, &m),
            system: system(&m),
            modified_ns: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_nanos()),
            category: cat,
            categories: cats,
            download_url: None,
            exif_date: None,
            exif_camera: None,
            abs_path: None,
            download_url_unreadable: false,
            content_matches: BTreeMap::new(),
        });
        if m.is_file() {
            self.sample.push(&s.entries[idx]);
        }
        if m.is_dir() {
            match fs::read_dir(path) {
                Ok(children) => {
                    for child in children {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        match child {
                            Ok(c) => {
                                let child_path = c.path();
                                let metadata = match c.metadata() {
                                    Ok(m) => m,
                                    Err(e) => {
                                        if self.scan.warnings.len() < 500 {
                                            self.scan
                                                .warnings
                                                .push(format!("{}: {e}", child_path.display()));
                                        }
                                        continue;
                                    }
                                };
                                let before = self.scan.entries.len();
                                self.visit(&child_path, &rel, depth + 1, Some(metadata))?;
                                let s = &mut self.scan;
                                if s.entries.len() > before {
                                    let (parents, children) = s.entries.split_at_mut(before);
                                    let child = &children[0];
                                    parents[idx].size += child.size;
                                    parents[idx].files += child.files;
                                    if child.modified.unwrap_or(0)
                                        > parents[idx].modified.unwrap_or(0)
                                    {
                                        parents[idx].modified = child.modified;
                                    }
                                    if child.modified_ns.unwrap_or(0)
                                        > parents[idx].modified_ns.unwrap_or(0)
                                    {
                                        parents[idx].modified_ns = child.modified_ns;
                                    }
                                    for (k, v) in &child.categories {
                                        *parents[idx].categories.entry(k.clone()).or_default() += v;
                                    }
                                }
                            }
                            Err(e) => {
                                if self.scan.warnings.len() < 500 {
                                    self.scan.warnings.push(e.to_string())
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    if s.warnings.len() < 500 {
                        s.warnings.push(format!("{}: {e}", path.display()))
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Condition {
    All { conditions: Vec<Condition> },
    Any { conditions: Vec<Condition> },
    Not { condition: Box<Condition> },
    NameEquals { value: String },
    NameStartsWith { value: String },
    NameEndsWith { value: String },
    PathDirectory { value: String },
    ParentDirectory { value: String },
    Subdirectory { value: String },
    SizeLess { value: u64 },
    CreatedPeriod { value: String },
    CreatedBetween { min: u64, max: u64 },
    Hidden { value: bool },
    System { value: bool },
    FileType { value: String },
    Extension { value: String },
    NameContains { value: String },
    SizeGreater { value: u64 },
    Extensions { values: Vec<String> },
    NameGlob { value: String },
    NameRegex { value: String },
    PathContains { value: String },
    SizeBetween { min: u64, max: u64 },
    ModifiedBefore { value: u64 },
    ModifiedAfter { value: u64 },
    OlderThanDays { value: u64 },
    Readonly { value: bool },
    DownloadUrl { value: String },
    ContentContains { value: String },
    Always,
}
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Recycle,
    #[default]
    Move,
    Copy,
    Rename,
    Ignore,
}
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    #[default]
    Skip,
    AutoRename,
    BackupReplace,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ActionStep {
    pub action: Action,
    #[serde(default)]
    pub target_root_id: Option<String>,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub rename_template: Option<String>,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SubfolderMode {
    #[default]
    RecursiveFiles,
    TopLevelOnly,
    TopLevelWithFolders,
}
fn default_profile() -> String {
    "default".into()
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleSettings {
    #[serde(default)]
    pub action: Action,
    #[serde(default)]
    pub actions: Vec<ActionStep>,
    #[serde(default = "default_profile")]
    pub profile_id: String,
    #[serde(default)]
    pub source_root_ids: Vec<String>,
    #[serde(default)]
    pub target_root_id: Option<String>,
    #[serde(default)]
    pub conflict: Conflict,
    #[serde(default)]
    pub preserve_structure: bool,
    #[serde(default)]
    pub subfolder_mode: SubfolderMode,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    #[serde(skip)]
    pub original_entry: Option<Entry>,
}
impl Default for RuleSettings {
    fn default() -> Self {
        Self {
            action: Action::Move,
            actions: vec![],
            profile_id: default_profile(),
            source_root_ids: vec![],
            target_root_id: None,
            conflict: Conflict::Skip,
            preserve_structure: false,
            subfolder_mode: SubfolderMode::RecursiveFiles,
            variables: BTreeMap::new(),
            original_entry: None,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub condition: Condition,
    pub target_folder: String,
    pub rename_template: String,
    #[serde(flatten)]
    pub settings: RuleSettings,
}
impl Rule {
    pub fn applies_to_entry(&self, entry: &Entry) -> bool {
        let is_top_level = entry.parent.is_empty();
        if entry.directory {
            if entry.path.is_empty() || !is_top_level || entry.name.starts_with(".FileFlow_") {
                return false;
            }
            if self.settings.subfolder_mode != SubfolderMode::TopLevelWithFolders {
                return false;
            }
            if !self.settings.actions.is_empty() {
                return false;
            }
            return matches!(
                self.settings.action,
                Action::Move | Action::Rename | Action::Ignore
            );
        }
        match self.settings.subfolder_mode {
            SubfolderMode::RecursiveFiles => true,
            SubfolderMode::TopLevelOnly | SubfolderMode::TopLevelWithFolders => is_top_level,
        }
    }
}
pub fn validate_condition(c: &Condition, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("条件嵌套最多16层".into());
    }
    match c {
        Condition::All { conditions } | Condition::Any { conditions } => {
            if conditions.is_empty() || conditions.len() > 50 {
                return Err("条件组需要1至50项".into());
            }
            for c in conditions {
                validate_condition(c, depth + 1)?;
            }
        }
        Condition::Not { condition } => validate_condition(condition, depth + 1)?,
        Condition::Extension { value } | Condition::NameContains { value }
            if value.trim().is_empty() =>
        {
            return Err("匹配值不能为空".into());
        }
        Condition::Extensions { values }
            if values.is_empty()
                || values.len() > 100
                || values.iter().any(|s| s.trim().is_empty()) =>
        {
            return Err("扩展名列表需要1至100项有效值".into())
        }
        Condition::NameRegex { value } => {
            regex::RegexBuilder::new(value)
                .case_insensitive(true)
                .size_limit(1024 * 1024)
                .build()
                .map_err(crate::rules::pattern_error)?;
        }
        Condition::NameGlob { value }
        | Condition::PathContains { value }
        | Condition::DownloadUrl { value }
        | Condition::ContentContains { value }
            if value.trim().is_empty() =>
        {
            return Err("匹配值不能为空".into())
        }
        Condition::NameEquals { value }
        | Condition::NameStartsWith { value }
        | Condition::NameEndsWith { value }
        | Condition::PathDirectory { value }
        | Condition::ParentDirectory { value }
        | Condition::Subdirectory { value }
            if value.trim().is_empty() =>
        {
            return Err("匹配值不能为空".into())
        }
        Condition::CreatedPeriod { value }
            if !["today", "week", "month"].contains(&value.as_str()) =>
        {
            return Err("创建时间周期无效".into())
        }
        Condition::FileType { value }
            if !["image", "document", "video", "audio", "archive", "other"]
                .contains(&value.as_str()) =>
        {
            return Err("文件类型无效".into())
        }
        Condition::CreatedBetween { min, max } if min > max => {
            return Err("时间区间起点不能晚于终点".into())
        }
        Condition::SizeBetween { min, max } if min > max => {
            return Err("最小大小不能超过最大大小".into())
        }
        _ => {}
    }
    Ok(())
}
pub fn safe_relative(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(['/', '\\'])
        && value.split(['/', '\\']).all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && !p.chars().any(|c| c < ' ' || "<>:\"|?*".contains(c))
                && !p.ends_with([' ', '.'])
                && p.encode_utf16().count() <= 255
                && ![
                    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
                    "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7",
                    "LPT8", "LPT9",
                ]
                .contains(
                    &p.split('.')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(' ')
                        .to_uppercase()
                        .as_str(),
                )
                && ![
                    "CONIN$", "CONOUT$", "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³",
                ]
                .contains(
                    &p.split('.')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(' ')
                        .to_uppercase()
                        .as_str(),
                )
        })
}
pub fn validate_rule(r: &Rule) -> Result<(), String> {
    if r.name.trim().is_empty() || r.id.is_empty() {
        return Err("规则名称和ID不能为空".into());
    }
    validate_condition(&r.condition, 0)?;
    if r.settings.variables.len() > 32
        || r.settings.variables.iter().any(|(k, v)| {
            k.is_empty()
                || k.len() > 64
                || !k.chars().all(|c| c.is_alphanumeric() || c == '_')
                || v.len() > 512
                || v.contains(['{', '}', '|', '\n', '\r'])
        })
    {
        return Err("自定义变量最多32项，名称只允许字母、数字、下划线；值不支持嵌套模板".into());
    }
    if r.settings.conflict == Conflict::BackupReplace && !r.settings.actions.is_empty() {
        return Err("备份后替换暂仅支持单动作规则；动作链请使用跳过或自动改名".into());
    }
    if !r.settings.actions.is_empty() {
        if r.settings.actions.len() > 12 {
            return Err("每条规则最多12个动作".into());
        }
        for (i, step) in r.settings.actions.iter().enumerate() {
            if matches!(step.action, Action::Ignore | Action::Recycle)
                && i + 1 != r.settings.actions.len()
            {
                return Err("忽略或回收暂存必须放在动作链末尾".into());
            }
            let mut leaf = r.clone();
            leaf.settings.actions.clear();
            leaf.settings.action = step.action.clone();
            leaf.target_folder = step.target_folder.clone().unwrap_or(".".into());
            leaf.rename_template = step.rename_template.clone().unwrap_or("{name}".into());
            validate_rule(&leaf)?;
        }
        return Ok(());
    }
    if matches!(r.settings.action, Action::Ignore | Action::Recycle) {
        return Ok(());
    }
    if r.settings.action != Action::Rename
        && r.target_folder != "."
        && !safe_relative(&crate::rules::template_example_with(
            &r.target_folder,
            &r.settings.variables,
        )?)
    {
        return Err("目标必须为授权目录内的相对文件夹".into());
    }
    let t = crate::rules::template_example_with(&r.rename_template, &r.settings.variables)?;
    if !safe_relative(&t) || t.contains(['{', '}', '/', '\\']) {
        return Err("命名模板必须生成单个有效文件名".into());
    }
    Ok(())
}
fn bool_outcome(matched: bool) -> MatchOutcome {
    if matched {
        MatchOutcome::Matched
    } else {
        MatchOutcome::Unmatched
    }
}

/// Evaluates a rule condition using 3-valued logic (`Matched`, `Unmatched`, `Indeterminate`).
/// Unreadable files or missing metadata yield `Indeterminate`, and `Not(Indeterminate)`
/// remains `Indeterminate` so unreadable files are never falsely matched by negated rules.
pub fn evaluate(c: &Condition, e: &Entry) -> MatchOutcome {
    match c {
        Condition::NameEquals { value } => {
            bool_outcome(e.name.to_lowercase() == value.to_lowercase())
        }
        Condition::NameStartsWith { value } => {
            bool_outcome(e.name.to_lowercase().starts_with(&value.to_lowercase()))
        }
        Condition::NameEndsWith { value } => {
            bool_outcome(e.name.to_lowercase().ends_with(&value.to_lowercase()))
        }
        Condition::PathDirectory { value } | Condition::ParentDirectory { value } => {
            let parent = e
                .path
                .replace('\\', "/")
                .rsplit_once('/')
                .map(|(p, _)| p.to_lowercase())
                .unwrap_or_default();
            bool_outcome(if matches!(c, Condition::ParentDirectory { .. }) {
                (if e.parent_name.is_empty() {
                    parent.rsplit('/').next().unwrap_or("").to_string()
                } else {
                    e.parent_name.to_lowercase()
                }) == value.to_lowercase()
            } else {
                let normalized = value
                    .replace('\\', "/")
                    .trim_matches('/')
                    .trim_start_matches("./")
                    .to_lowercase();
                parent
                    == if normalized == "." {
                        String::new()
                    } else {
                        normalized
                    }
            })
        }
        Condition::Subdirectory { value } => {
            let path = e.path.replace('\\', "/").to_lowercase();
            let prefix = value.replace('\\', "/").trim_matches('/').to_lowercase();
            bool_outcome(prefix == "." || path.starts_with(&(prefix + "/")))
        }
        Condition::SizeLess { value } => bool_outcome(e.size < *value),
        Condition::CreatedBetween { min, max } => match e.created {
            Some(t) => bool_outcome(t >= *min && t <= *max),
            None => MatchOutcome::Indeterminate,
        },
        Condition::CreatedPeriod { value } => match e.created {
            Some(_) => bool_outcome(crate::advanced::created_period(e.created, value)),
            None => MatchOutcome::Indeterminate,
        },
        Condition::Hidden { value } => bool_outcome(e.hidden == *value),
        Condition::System { value } => bool_outcome(e.system == *value),
        Condition::FileType { value } => {
            if e.directory {
                return MatchOutcome::Unmatched;
            }
            bool_outcome(crate::advanced::file_type(&e.extension) == *value)
        }
        Condition::All { conditions } => {
            let mut indeterminate = false;
            for child in conditions {
                match evaluate(child, e) {
                    MatchOutcome::Unmatched => return MatchOutcome::Unmatched,
                    MatchOutcome::Indeterminate => indeterminate = true,
                    MatchOutcome::Matched => {}
                }
            }
            if indeterminate {
                MatchOutcome::Indeterminate
            } else {
                MatchOutcome::Matched
            }
        }
        Condition::Any { conditions } => {
            let mut indeterminate = false;
            for child in conditions {
                match evaluate(child, e) {
                    MatchOutcome::Matched => return MatchOutcome::Matched,
                    MatchOutcome::Indeterminate => indeterminate = true,
                    MatchOutcome::Unmatched => {}
                }
            }
            if indeterminate {
                MatchOutcome::Indeterminate
            } else {
                MatchOutcome::Unmatched
            }
        }
        Condition::Not { condition } => match evaluate(condition, e) {
            MatchOutcome::Matched => MatchOutcome::Unmatched,
            MatchOutcome::Unmatched => MatchOutcome::Matched,
            MatchOutcome::Indeterminate => MatchOutcome::Indeterminate,
        },
        Condition::Extension { value } => {
            if e.directory {
                return MatchOutcome::Unmatched;
            }
            bool_outcome(
                e.extension
                    .eq_ignore_ascii_case(value.trim().trim_start_matches('.').trim()),
            )
        }
        Condition::NameContains { value } => {
            bool_outcome(e.name.to_lowercase().contains(&value.to_lowercase()))
        }
        Condition::SizeGreater { value } => bool_outcome(e.size > *value),
        Condition::Extensions { values } => {
            if e.directory {
                return MatchOutcome::Unmatched;
            }
            bool_outcome(values.iter().any(|v| {
                e.extension
                    .eq_ignore_ascii_case(v.trim().trim_start_matches('.').trim())
            }))
        }
        Condition::NameGlob { value } => bool_outcome(crate::rules::glob_matches(value, &e.name)),
        Condition::NameRegex { value } => bool_outcome(
            regex::RegexBuilder::new(value)
                .case_insensitive(true)
                .size_limit(1024 * 1024)
                .build()
                .is_ok_and(|r| r.is_match(&e.name)),
        ),
        Condition::PathContains { value } => bool_outcome(
            e.path
                .replace('\\', "/")
                .to_lowercase()
                .contains(&value.replace('\\', "/").to_lowercase()),
        ),
        Condition::SizeBetween { min, max } => bool_outcome(e.size >= *min && e.size <= *max),
        Condition::ModifiedBefore { value } => match e.modified {
            Some(m) => bool_outcome(m < *value),
            None => MatchOutcome::Indeterminate,
        },
        Condition::ModifiedAfter { value } => match e.modified {
            Some(m) => bool_outcome(m > *value),
            None => MatchOutcome::Indeterminate,
        },
        Condition::OlderThanDays { value } => match e.modified {
            Some(m) => bool_outcome(m < now().saturating_sub(value.saturating_mul(86400))),
            None => MatchOutcome::Indeterminate,
        },
        Condition::Readonly { value } => bool_outcome(e.readonly == *value),
        Condition::DownloadUrl { value } => {
            if e.directory || e.download_url_unreadable {
                return MatchOutcome::Indeterminate;
            }
            bool_outcome(
                e.download_url
                    .as_deref()
                    .is_some_and(|u| u.to_lowercase().contains(&value.trim().to_lowercase())),
            )
        }
        Condition::ContentContains { value } => {
            if e.directory {
                return MatchOutcome::Indeterminate;
            }
            let query = value.trim().to_lowercase();
            if query.is_empty() {
                return MatchOutcome::Unmatched;
            }
            if let Some(&outcome) = e.content_matches.get(&query) {
                return outcome;
            }
            if let Some(p) = e.abs_path.as_deref() {
                return crate::smart_meta::file_content_contains(p, &query);
            }
            MatchOutcome::Indeterminate
        }
        Condition::Always => MatchOutcome::Matched,
    }
}

pub fn matches(c: &Condition, e: &Entry) -> bool {
    evaluate(c, e) == MatchOutcome::Matched
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub source: String,
    pub target: String,
    pub rule: String,
    pub status: String,
}
pub fn plan(scan: &Scan, rules: &[Rule], root: &Path) -> Result<Vec<PlanItem>, String> {
    for r in rules {
        validate_rule(r)?;
    }
    let mut ordered: Vec<_> = rules.iter().filter(|r| r.enabled).collect();
    ordered.sort_by_key(|r| std::cmp::Reverse(r.priority));
    let mut out: Vec<PlanItem> = vec![];
    for e in scan.entries.iter().filter(|e| !e.directory) {
        if let Some(r) = ordered
            .iter()
            .find(|r| r.applies_to_entry(e) && matches(&r.condition, e))
        {
            let stem = Path::new(&e.name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let name = r
                .rename_template
                .replace("{stem}", &stem)
                .replace("{ext}", &e.extension);
            if !safe_relative(&name) {
                return Err("生成的文件名无效".into());
            }
            let target = format!("{}\\{}", r.target_folder.replace('/', "\\"), name);
            let mut status = "仅预览".to_string();
            let target_path = root.join(&r.target_folder).join(&name);
            let mut ancestor = target_path.clone();
            while ancestor.starts_with(root) {
                if let Ok(m) = fs::symlink_metadata(&ancestor) {
                    if special(&m) {
                        status = "路径含重解析点".into();
                        break;
                    }
                }
                if !ancestor.pop() {
                    break;
                }
            }
            if status == "仅预览" && target_path.exists() {
                status = "目标已存在".into();
            }
            out.push(PlanItem {
                source: e.path.clone(),
                target,
                rule: r.name.clone(),
                status,
            });
        }
    }
    let mut counts = std::collections::HashMap::new();
    for p in &out {
        *counts.entry(p.target.to_lowercase()).or_insert(0) += 1;
    }
    for p in &mut out {
        if counts[&p.target.to_lowercase()] > 1 {
            p.status = "计划内目标冲突".into();
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_scan_only_visits_requested_paths_and_rejects_escape() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("chosen")).unwrap();
        fs::write(root.path().join("chosen/a.pdf"), b"abc").unwrap();
        fs::write(root.path().join("other.pdf"), b"should not appear").unwrap();
        fs::write(outside.path().join("x.pdf"), b"outside").unwrap();
        let scan = scan_selected(
            root.path(),
            "r".into(),
            &[root.path().join("chosen"), root.path().join("chosen/a.pdf")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(scan.entries[0].files, 1);
        assert_eq!(scan.entries[0].size, 3);
        assert!(scan
            .entries
            .iter()
            .any(|e| e.path == "chosen\\a.pdf" || e.path == "chosen/a.pdf"));
        assert!(!scan.entries.iter().any(|e| e.name == "other.pdf"));
        assert!(scan_selected(
            root.path(),
            "r".into(),
            &[outside.path().join("x.pdf")],
            &AtomicBool::new(false)
        )
        .is_err());
        let cancelled = scan_selected(
            root.path(),
            "r".into(),
            &[root.path().join("chosen")],
            &AtomicBool::new(true),
        )
        .unwrap();
        assert!(cancelled.cancelled);
    }
    #[cfg(windows)]
    #[test]
    fn scanner_pins_authorized_root_during_enumeration() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a.txt"), b"data").unwrap();
        let destination = root.path().with_extension("replacement");
        let scan = scan_with_progress(root.path(), "r".into(), &AtomicBool::new(false), |_| {
            assert!(fs::rename(root.path(), &destination).is_err());
        })
        .unwrap();
        assert_eq!(scan.entries[0].files, 1);
    }
    #[test]
    fn extended_conditions_match_and_validate_boundaries() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("Invoice_报告.PDF"), b"12345").unwrap();
        let scan = scan(root.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let e = scan.entries.iter().find(|e| !e.directory).unwrap();
        let condition:Condition=serde_json::from_value(serde_json::json!({"type":"all","conditions":[{"type":"extensions","values":[". pdf ","docx"]},{"type":"nameGlob","value":"invoice_*.pdf"},{"type":"nameRegex","value":"^invoice_.*\\.pdf$"},{"type":"pathContains","value":"报告"},{"type":"sizeBetween","min":5,"max":5},{"type":"modifiedBefore","value":now()+60},{"type":"modifiedAfter","value":0},{"type":"readonly","value":false},{"type":"not","condition":{"type":"olderThanDays","value":30}}]})).unwrap();
        validate_condition(&condition, 0).unwrap();
        assert!(matches(&condition, e));
        assert!(crate::rules::Matcher::new(&condition).unwrap().matches(e));
        assert!(!matches(&Condition::SizeBetween { min: 0, max: 4 }, e));
        assert!(validate_condition(&Condition::SizeBetween { min: 10, max: 5 }, 0).is_err());
        assert!(validate_condition(&Condition::NameRegex { value: "[".into() }, 0).is_err());
    }
    #[test]
    fn progress_totals_match_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), b"123").unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        fs::write(dir.path().join("nested/b.jpg"), b"12345").unwrap();
        let mut updates = vec![];
        let s = scan_with_progress(dir.path(), "r".into(), &AtomicBool::new(false), |p| {
            updates.push(p)
        })
        .unwrap();
        assert_eq!(updates[0].entries, 0);
        let last = updates.last().unwrap();
        assert_eq!(last.stage, "saving");
        assert_eq!(last.entries, s.entries.len());
        assert_eq!(last.files, s.entries[0].files);
        assert_eq!(last.bytes, s.entries[0].size);
        assert!(updates
            .windows(2)
            .all(|p| p[1].entries >= p[0].entries && p[1].bytes >= p[0].bytes));
    }
    #[test]
    fn hidden_entries_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(".hidden"), b"secret").unwrap();
        let s = scan(d.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        assert_eq!(s.skipped, 1);
        assert_eq!(s.entries[0].files, 0);
    }
    #[cfg(windows)]
    #[test]
    fn reparse_point_cannot_escape_root() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.txt"), b"outside").unwrap();
        let link = root.path().join("linked");
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction creation failed: {:?}",
            result
        );
        assert!(authorized(&link).is_err());
        let s = scan(root.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        assert_eq!(s.skipped, 1);
        assert_eq!(s.entries.len(), 1);
        fs::remove_dir(&link).unwrap();
    }
    #[test]
    fn boolean_conditions_and_priority() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("REPORT.PDF"), b"abc").unwrap();
        let s = scan(d.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let rule = Rule {
            id: "high".into(),
            name: "High".into(),
            enabled: true,
            priority: 100,
            condition: Condition::All {
                conditions: vec![
                    Condition::Extension {
                        value: "PDF".into(),
                    },
                    Condition::Any {
                        conditions: vec![Condition::NameContains {
                            value: "report".into(),
                        }],
                    },
                    Condition::Not {
                        condition: Box::new(Condition::SizeGreater { value: 10 }),
                    },
                ],
            },
            target_folder: "docs".into(),
            rename_template: "{stem}.{ext}".into(),
            settings: RuleSettings::default(),
        };
        let low = Rule {
            id: "low".into(),
            name: "Low".into(),
            priority: 1,
            ..rule.clone()
        };
        let p = plan(&s, &[low, rule], d.path()).unwrap();
        assert_eq!(p[0].rule, "High");
    }
    #[test]
    fn recursive_metadata() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("中文")).unwrap();
        fs::write(d.path().join("中文/a.pdf"), b"12345").unwrap();
        let s = scan(d.path(), "root".into(), &AtomicBool::new(false)).unwrap();
        assert_eq!(s.entries[0].size, 5);
        assert_eq!(s.entries[0].files, 1);
        assert_eq!(s.entries[0].categories["文档"], 5);
    }
    #[test]
    fn rejects_escape() {
        for p in [
            "../outside",
            "C:\\outside",
            "a/../b",
            "\\server",
            "CON",
            "a:b",
        ] {
            assert!(!safe_relative(p), "{p}");
        }
    }
    #[test]
    fn cancellation() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            scan(d.path(), "r".into(), &AtomicBool::new(true))
                .unwrap()
                .cancelled
        );
    }
    #[test]
    fn plans_conflicts_without_mutation() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("a.pdf"), b"abc").unwrap();
        fs::write(d.path().join("b.pdf"), b"def").unwrap();
        let s = scan(d.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let r = Rule {
            id: "r".into(),
            name: "PDF".into(),
            enabled: true,
            priority: 1,
            condition: Condition::Extension {
                value: "pdf".into(),
            },
            target_folder: "docs".into(),
            rename_template: "same.pdf".into(),
            settings: RuleSettings::default(),
        };
        let p = plan(&s, &[r], d.path()).unwrap();
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|p| p.status == "计划内目标冲突"));
        assert!(d.path().join("a.pdf").exists());
        assert!(!d.path().join("docs").exists());
    }
}
