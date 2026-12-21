use crate::{core, secure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_CONTENT_SCAN_BYTES: usize = 512 * 1024;
const MAX_EXIF_HEADER_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifInfo {
    pub date: Option<String>,   // "YYYY-MM-DD"
    pub camera: Option<String>, // sanitized camera model
}

/// Reads Windows Mark-of-the-Web (`:Zone.Identifier`) NTFS Alternate Data Stream
/// to extract the browser/app download source URL (`HostUrl` or `ReferrerUrl`).
/// Returns `Err(())` if the target file itself cannot be safely opened/verified.
fn read_download_url_checked(path: &Path) -> Result<Option<String>, ()> {
    // Verify the primary file first via a safe non-reparse handle so symlinks,
    // junctions, and online-only cloud placeholders are never touched.
    let _base = open_regular_readonly(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let mut ads = path.as_os_str().to_os_string();
        ads.push(":Zone.Identifier");
        let mut f = match fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(PathBuf::from(ads))
        {
            Ok(file) => file,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    || matches!(e.raw_os_error(), Some(2 | 3)) =>
            {
                return Ok(None);
            }
            Err(_) => return Err(()),
        };
        let mut buf = vec![0u8; 8192 + 1];
        let mut read = 0usize;
        while read < buf.len() {
            match f.read(&mut buf[read..]) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(_) => return Err(()),
            }
        }
        // Reject oversized/truncated ADS so incomplete reads never masquerade as unmatched.
        if read > 8192 {
            return Err(());
        }
        let text = String::from_utf8_lossy(&buf[..read]);
        let mut referrer = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(url) = trimmed.strip_prefix("HostUrl=") {
                let u = url.trim();
                if !u.is_empty() {
                    return Ok(Some(u.to_string()));
                }
            }
            if let Some(url) = trimmed.strip_prefix("ReferrerUrl=") {
                let u = url.trim();
                if !u.is_empty() {
                    referrer = Some(u.to_string());
                }
            }
        }
        Ok(referrer)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(None)
    }
}

pub fn read_download_url(path: &Path) -> Option<String> {
    read_download_url_checked(path).ok().flatten()
}

fn sanitize_exif_camera(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .chars()
        .map(|c| {
            if c < ' ' || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(64).collect())
    }
}

fn parse_exif_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    let b = trimmed.as_bytes();
    if b.len() < 10 {
        return None;
    }
    if b[4] == b':' && b[7] == b':' && b[0..10].iter().all(|ch| ch.is_ascii_digit() || *ch == b':')
    {
        let year = std::str::from_utf8(&b[0..4]).ok()?;
        let month = std::str::from_utf8(&b[5..7]).ok()?;
        let day = std::str::from_utf8(&b[8..10]).ok()?;
        if year.bytes().all(|c| c.is_ascii_digit())
            && month.bytes().all(|c| c.is_ascii_digit())
            && day.bytes().all(|c| c.is_ascii_digit())
        {
            return Some(format!("{year}-{month}-{day}"));
        }
    }
    None
}

fn read_u16(data: &[u8], off: usize, le: bool) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([s[0], s[1]])
    } else {
        u16::from_be_bytes([s[0], s[1]])
    })
}

fn read_u32(data: &[u8], off: usize, le: bool) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([s[0], s[1], s[2], s[3]])
    } else {
        u32::from_be_bytes([s[0], s[1], s[2], s[3]])
    })
}

fn read_ascii_tag(tiff: &[u8], entry_off: usize, le: bool) -> Option<String> {
    let count = read_u32(tiff, entry_off + 4, le)? as usize;
    if count == 0 || count > 256 {
        return None;
    }
    let slice = if count <= 4 {
        tiff.get(entry_off + 8..entry_off + 8 + count)?
    } else {
        let val_off = read_u32(tiff, entry_off + 8, le)? as usize;
        tiff.get(val_off..val_off.checked_add(count)?)?
    };
    Some(String::from_utf8_lossy(slice).into_owned())
}

/// Pure-Rust JPEG EXIF parser reading APP1 (`Exif\0\0`) IFD0 and ExifIFD tags
/// (`Model` 0x0110, `DateTime` 0x0132, `DateTimeOriginal` 0x9003).
pub fn parse_jpeg_exif(bytes: &[u8]) -> Option<ExifInfo> {
    if bytes.len() < 16 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 4 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 {
            break;
        }
        let seg_end = (i + seg_len).min(bytes.len());
        if marker == 0xE1 && seg_end >= i + 16 && &bytes[i + 2..i + 8] == b"Exif\0\0" {
            let tiff = &bytes[i + 8..seg_end];
            let le = match tiff.get(0..2)? {
                b"II" => true,
                b"MM" => false,
                _ => return None,
            };
            if read_u16(tiff, 2, le)? != 42 {
                return None;
            }
            let ifd0_off = read_u32(tiff, 4, le)? as usize;
            let count = read_u16(tiff, ifd0_off, le)? as usize;
            let mut info = ExifInfo::default();
            let mut exif_ifd_off: Option<usize> = None;
            for idx in 0..count.min(128) {
                let entry_off = ifd0_off + 2 + idx * 12;
                if entry_off + 12 > tiff.len() {
                    break;
                }
                let tag = read_u16(tiff, entry_off, le)?;
                let kind = read_u16(tiff, entry_off + 2, le)?;
                match tag {
                    0x0110 if kind == 2 => {
                        if let Some(raw) = read_ascii_tag(tiff, entry_off, le) {
                            info.camera = sanitize_exif_camera(&raw);
                        }
                    }
                    0x0132 if kind == 2 && info.date.is_none() => {
                        if let Some(raw) = read_ascii_tag(tiff, entry_off, le) {
                            info.date = parse_exif_date(&raw);
                        }
                    }
                    0x8769 => {
                        exif_ifd_off = read_u32(tiff, entry_off + 8, le).map(|v| v as usize);
                    }
                    _ => {}
                }
            }
            if let Some(sub_off) = exif_ifd_off {
                if let Some(sub_count) = read_u16(tiff, sub_off, le) {
                    for idx in 0..(sub_count as usize).min(128) {
                        let entry_off = sub_off + 2 + idx * 12;
                        if entry_off + 12 > tiff.len() {
                            break;
                        }
                        let tag = read_u16(tiff, entry_off, le)?;
                        let kind = read_u16(tiff, entry_off + 2, le)?;
                        if tag == 0x9003 && kind == 2 {
                            if let Some(raw) = read_ascii_tag(tiff, entry_off, le) {
                                if let Some(d) = parse_exif_date(&raw) {
                                    info.date = Some(d);
                                }
                            }
                        }
                    }
                }
            }
            if info.date.is_some() || info.camera.is_some() {
                return Some(info);
            }
            return None;
        }
        if i + seg_len > bytes.len() {
            break;
        }
        i += seg_len;
    }
    None
}

pub fn read_exif_info(path: &Path) -> Option<ExifInfo> {
    let mut f = open_regular_readonly(path).ok()?;
    let mut buf = vec![0u8; MAX_EXIF_HEADER_BYTES];
    let mut read = 0usize;
    while read < buf.len() {
        let n = f.read(&mut buf[read..]).ok()?;
        if n == 0 {
            break;
        }
        read += n;
    }
    parse_jpeg_exif(&buf[..read])
}

/// Decodes UTF-8, UTF-16 LE/BE (with BOM), or Windows ANSI/GBK-fallback text safely.
pub fn decode_text_lossy(raw: &[u8]) -> String {
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_be_bytes(c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    if let Ok(utf8) = std::str::from_utf8(slice) {
        return utf8.to_string();
    }
    // Truncate incomplete trailing UTF-8 sequence before checking if valid UTF-8.
    let valid_end = (0..=3)
        .find_map(|back| {
            let end = slice.len().saturating_sub(back);
            std::str::from_utf8(&slice[..end]).ok().map(|_| end)
        })
        .unwrap_or(0);
    if valid_end > 0 && valid_end >= slice.len().saturating_sub(3) {
        return String::from_utf8_lossy(&slice[..valid_end]).into_owned();
    }
    #[cfg(windows)]
    {
        // Decode legacy Windows GBK / GB18030 (CP936) or system ACP via MultiByteToWideChar!
        if let Some(decoded) = win_decode_cp(slice, 936) {
            return decoded;
        }
    }
    String::from_utf8_lossy(slice).into_owned()
}

#[cfg(windows)]
fn win_decode_cp(bytes: &[u8], cp: u32) -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            multi_byte_str: *const u8,
            cb_multi_byte: i32,
            wide_char_str: *mut u16,
            cch_wide_char: i32,
        ) -> i32;
    }
    if bytes.is_empty() || bytes.len() > i32::MAX as usize {
        return None;
    }
    let needed = unsafe {
        MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        )
    };
    if needed <= 0 {
        return None;
    }
    let mut wide = vec![0u16; needed as usize];
    let written = unsafe {
        MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&wide[..written as usize]))
}

fn open_regular_readonly(path: &Path) -> Result<File, ()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| ())?;
        let meta = file.metadata().map_err(|_| ())?;
        if core::handle_is_unsafe_reparse(&file, &meta) || !meta.is_file() {
            return Err(());
        }
        Ok(file)
    }
    #[cfg(not(windows))]
    {
        let file = File::open(path).map_err(|_| ())?;
        let meta = file.metadata().map_err(|_| ())?;
        if core::special(&meta) || !meta.is_file() {
            return Err(());
        }
        Ok(file)
    }
}

pub fn is_supported_text_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "json"
            | "csv"
            | "tsv"
            | "log"
            | "xml"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "rs"
            | "py"
            | "java"
            | "c"
            | "cpp"
            | "h"
            | "go"
            | "sql"
            | "rtf"
    )
}

fn read_text_snippet_lower(path: &Path) -> Result<(String, bool), ()> {
    let mut f = open_regular_readonly(path)?;
    let mut buf = vec![0u8; MAX_CONTENT_SCAN_BYTES + 1];
    let mut read = 0usize;
    while read < buf.len() {
        match f.read(&mut buf[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return Err(()),
        }
    }
    let complete = read <= MAX_CONTENT_SCAN_BYTES;
    let text = decode_text_lossy(&buf[..read.min(MAX_CONTENT_SCAN_BYTES)]).to_lowercase();
    Ok((text, complete))
}

fn content_outcome(text: &str, complete: bool, needle: &str) -> core::MatchOutcome {
    if text.contains(needle) {
        core::MatchOutcome::Matched
    } else if complete {
        core::MatchOutcome::Unmatched
    } else {
        core::MatchOutcome::Indeterminate
    }
}

/// Checks whether a supported plain-text file contains `needle` (case-insensitive, bounded to 512 KiB).
/// Unsupported, unreadable or incompletely scanned content without a match is indeterminate.
pub fn file_content_contains(path: &Path, needle: &str) -> core::MatchOutcome {
    let query = needle.trim().to_lowercase();
    if query.is_empty() {
        return core::MatchOutcome::Unmatched;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !is_supported_text_ext(ext) {
        return core::MatchOutcome::Indeterminate;
    }
    match read_text_snippet_lower(path) {
        Ok((text, complete)) => content_outcome(&text, complete, &query),
        Err(()) => core::MatchOutcome::Indeterminate,
    }
}

#[derive(Default)]
struct SmartNeeds {
    download_url: bool,
    content_needles: BTreeSet<String>,
    exif: bool,
}

fn inspect_condition(c: &core::Condition, needs: &mut SmartNeeds) {
    match c {
        core::Condition::All { conditions } | core::Condition::Any { conditions } => {
            for item in conditions {
                inspect_condition(item, needs);
            }
        }
        core::Condition::Not { condition } => inspect_condition(condition, needs),
        core::Condition::DownloadUrl { .. } => needs.download_url = true,
        core::Condition::ContentContains { value } => {
            let needle = value.trim().to_lowercase();
            if !needle.is_empty() {
                needs.content_needles.insert(needle);
            }
        }
        _ => {}
    }
}

fn template_uses_exif(tpl: &str) -> bool {
    tpl.contains("{exif_")
}

fn inspect_rules(rules: &[core::Rule]) -> SmartNeeds {
    let mut needs = SmartNeeds::default();
    for r in rules {
        inspect_condition(&r.condition, &mut needs);
        if template_uses_exif(&r.target_folder) || template_uses_exif(&r.rename_template) {
            needs.exif = true;
        }
        for step in &r.settings.actions {
            if step
                .target_folder
                .as_deref()
                .is_some_and(template_uses_exif)
                || step
                    .rename_template
                    .as_deref()
                    .is_some_and(template_uses_exif)
            {
                needs.exif = true;
            }
        }
    }
    needs
}

/// Lazily enriches scan entries ONLY when active rules actually use smart metadata
/// (`DownloadUrl`, `ContentContains`, or `{exif_*}` templates), strictly within a
/// pinned authorized root and pinned parent directory handles (blocking intermediate junctions).
pub fn enrich_entries_for_rules(
    root_path: &Path,
    entries: &mut [core::Entry],
    rules: &[core::Rule],
) {
    let needs = inspect_rules(rules);
    if !needs.download_url && needs.content_needles.is_empty() && !needs.exif {
        return;
    }
    let Ok(root_guard) = secure::pin_root(root_path) else {
        for entry in entries.iter_mut().filter(|e| !e.directory) {
            if needs.download_url {
                entry.download_url_unreadable = true;
            }
            for needle in &needs.content_needles {
                entry
                    .content_matches
                    .insert(needle.clone(), core::MatchOutcome::Indeterminate);
            }
        }
        return;
    };
    // Group entries by parent directory so we hold at most ONE pinned parent handle
    // at any moment (O(1) kernel handles even for trees with tens of thousands of folders).
    let mut by_parent: BTreeMap<PathBuf, Vec<(usize, OsString)>> = BTreeMap::new();
    for (idx, entry) in entries.iter_mut().enumerate() {
        if entry.directory {
            continue;
        }
        let Ok(rel) = secure::normalize_relative(&entry.path) else {
            if needs.download_url {
                entry.download_url_unreadable = true;
            }
            for needle in &needs.content_needles {
                entry
                    .content_matches
                    .insert(needle.clone(), core::MatchOutcome::Indeterminate);
            }
            continue;
        };
        let parent_rel = rel.parent().unwrap_or(Path::new("")).to_path_buf();
        let Some(file_name) = rel.file_name() else {
            continue;
        };
        by_parent
            .entry(parent_rel)
            .or_default()
            .push((idx, file_name.to_os_string()));
    }
    for (parent_rel, items) in by_parent {
        let Ok(parent_guard) = secure::pin_parent(&root_guard, &parent_rel, false) else {
            for (idx, _) in items {
                let entry = &mut entries[idx];
                if needs.download_url {
                    entry.download_url_unreadable = true;
                }
                for needle in &needs.content_needles {
                    entry
                        .content_matches
                        .insert(needle.clone(), core::MatchOutcome::Indeterminate);
                }
            }
            continue;
        };
        for (idx, file_name) in items {
            let entry = &mut entries[idx];
            let full = parent_guard.path.join(&file_name);
            if needs.download_url && entry.download_url.is_none() {
                match read_download_url_checked(&full) {
                    Ok(url) => {
                        entry.download_url = url;
                        entry.download_url_unreadable = false;
                    }
                    Err(()) => {
                        entry.download_url_unreadable = true;
                    }
                }
            }
            if !needs.content_needles.is_empty() {
                if !is_supported_text_ext(&entry.extension) {
                    for needle in &needs.content_needles {
                        entry
                            .content_matches
                            .insert(needle.clone(), core::MatchOutcome::Indeterminate);
                    }
                } else {
                    match read_text_snippet_lower(&full) {
                        Ok((text, complete)) => {
                            for needle in &needs.content_needles {
                                let outcome = content_outcome(&text, complete, needle);
                                entry.content_matches.insert(needle.clone(), outcome);
                            }
                        }
                        Err(()) => {
                            for needle in &needs.content_needles {
                                entry
                                    .content_matches
                                    .insert(needle.clone(), core::MatchOutcome::Indeterminate);
                            }
                        }
                    }
                }
            }
            if needs.exif
                && entry.exif_date.is_none()
                && matches!(entry.extension.to_lowercase().as_str(), "jpg" | "jpeg")
            {
                if let Some(info) = read_exif_info(&full) {
                    entry.exif_date = info.date;
                    entry.exif_camera = info.camera;
                }
            }
        }
    }
}

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EmptyFolderItem {
    pub path: String,
    pub direct_empty: bool,
    #[serde(skip_serializing)]
    pub fingerprint: String,
}

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CleanEmptyResult {
    pub removed: Vec<String>,
    pub skipped: Vec<String>,
}

fn open_safe_directory(path: &Path) -> Result<(File, fs::Metadata, String), String> {
    #[cfg(windows)]
    let handle = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|e| format!("无法安全打开目录：{e}"))?
    };
    #[cfg(not(windows))]
    let handle = File::open(path).map_err(|e| format!("无法打开目录：{e}"))?;
    let meta = handle
        .metadata()
        .map_err(|e| format!("无法读取目录属性：{e}"))?;
    if core::special(&meta) || !meta.is_dir() {
        return Err("非普通目录或为符号链接/重解析点".into());
    }
    let fp = secure::fingerprint(&handle)?.id;
    Ok((handle, meta, fp))
}

fn is_protected_dir_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with(".fileflow_")
        || lower == ".git"
        || lower == "system volume information"
        || lower == "$recycle.bin"
}

fn is_hidden_or_protected_dir(name: &str, meta: &fs::Metadata) -> bool {
    if is_protected_dir_name(name) || name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Skip Windows HIDDEN (0x2) and SYSTEM (0x4) directories consistently in both scan and clean.
        if meta.file_attributes() & 6 != 0 {
            return true;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
    }
    false
}

fn collect_empty_recursive(
    dir: &Path,
    rel: &str,
    depth: usize,
    cancel: &std::sync::atomic::AtomicBool,
    out: &mut Vec<EmptyFolderItem>,
    incomplete: &std::sync::atomic::AtomicUsize,
) -> Result<(bool, bool), String> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消空目录检测".into());
    }
    if depth > 128 {
        incomplete.fetch_add(1, Ordering::Relaxed);
        return Ok((false, false));
    }
    // Hold the current directory while traversing descendants, so a concurrent
    // rename or reparse-point substitution cannot redirect the enumeration.
    let Ok((_guard, meta, _)) = open_safe_directory(dir) else {
        incomplete.fetch_add(1, Ordering::Relaxed);
        return Ok((false, false));
    };
    if is_hidden_or_protected_dir(
        dir.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        &meta,
    ) {
        return Ok((false, false));
    }
    let mut is_empty_tree = true;
    let mut has_any_child = false;
    let Ok(entries) = fs::read_dir(dir) else {
        // Never treat an unreadable directory as empty.
        incomplete.fetch_add(1, Ordering::Relaxed);
        return Ok((false, true));
    };
    for child in entries {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消空目录检测".into());
        }
        has_any_child = true;
        let Ok(child) = child else {
            incomplete.fetch_add(1, Ordering::Relaxed);
            is_empty_tree = false;
            continue;
        };
        // DirEntry::metadata never follows symlinks on Windows and reuses FindNextFileW data
        // without opening a separate kernel handle for every file.
        let Ok(meta) = child.metadata() else {
            incomplete.fetch_add(1, Ordering::Relaxed);
            is_empty_tree = false;
            continue;
        };
        if core::special(&meta) {
            is_empty_tree = false;
            continue;
        }
        if !meta.is_dir() {
            is_empty_tree = false;
            continue;
        }
        let name = child.file_name().to_string_lossy().into_owned();
        if is_hidden_or_protected_dir(&name, &meta) {
            is_empty_tree = false;
            continue;
        }
        let child_path = child.path();
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let (child_empty, child_direct_empty) =
            collect_empty_recursive(&child_path, &child_rel, depth + 1, cancel, out, incomplete)?;
        if child_empty {
            // Only open a pinned directory handle & capture OS fingerprint for actual empty candidates.
            let Ok((_dir_guard, dir_meta, fp)) = open_safe_directory(&child_path) else {
                incomplete.fetch_add(1, Ordering::Relaxed);
                is_empty_tree = false;
                continue;
            };
            if is_hidden_or_protected_dir(&name, &dir_meta) {
                is_empty_tree = false;
                continue;
            }
            out.push(EmptyFolderItem {
                path: child_rel,
                direct_empty: child_direct_empty,
                fingerprint: fp,
            });
        } else {
            is_empty_tree = false;
        }
    }
    Ok((is_empty_tree, !has_any_child))
}

/// Scans an authorized root for empty subdirectories (including nested empty trees),
/// returning relative paths ordered deepest-first so safe removal works bottom-up.
pub fn scan_empty_folders(root_path: &Path) -> Result<Vec<EmptyFolderItem>, String> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    scan_empty_folders_cancellable(root_path, &cancel)
}

/// Cancellable, top-level parallel empty folder scan with identical security guarantees.
pub fn scan_empty_folders_cancellable(
    root_path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<EmptyFolderItem>, String> {
    scan_empty_folders_report(root_path, cancel).map(|(items, _)| items)
}
pub fn scan_empty_folders_report(
    root_path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(Vec<EmptyFolderItem>, usize), String> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };
    let guard = secure::pin_root(root_path)?;
    let entries = fs::read_dir(&guard.path)
        .map_err(|e| format!("读取目录失败 {}：{e}", guard.path.display()))?;
    let mut top_dirs = Vec::new();
    let incomplete = AtomicUsize::new(0);
    for child in entries {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消空目录检测".into());
        }
        let Ok(child) = child else {
            incomplete.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let Ok(meta) = child.metadata() else {
            incomplete.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if core::special(&meta) || !meta.is_dir() {
            continue;
        }
        let name = child.file_name().to_string_lossy().into_owned();
        if is_hidden_or_protected_dir(&name, &meta) {
            continue;
        }
        top_dirs.push((child.path(), name));
    }

    let mut out = Vec::new();
    if top_dirs.len() <= 1 {
        for (child_path, name) in top_dirs {
            let (child_empty, child_direct_empty) =
                collect_empty_recursive(&child_path, &name, 1, cancel, &mut out, &incomplete)?;
            if child_empty {
                if let Ok((_dir_guard, dir_meta, fp)) = open_safe_directory(&child_path) {
                    if !is_hidden_or_protected_dir(&name, &dir_meta) {
                        out.push(EmptyFolderItem {
                            path: name,
                            direct_empty: child_direct_empty,
                            fingerprint: fp,
                        });
                    }
                } else {
                    incomplete.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    } else {
        let workers = top_dirs.len().min(4);
        let cursor = AtomicUsize::new(0);
        let collected: Mutex<Vec<EmptyFolderItem>> = Mutex::new(Vec::new());
        let first_err: Mutex<Option<String>> = Mutex::new(None);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    let mut local = Vec::new();
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            if let Ok(mut e) = first_err.lock() {
                                if e.is_none() {
                                    *e = Some("已取消空目录检测".into());
                                }
                            }
                            break;
                        }
                        let idx = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some((child_path, name)) = top_dirs.get(idx) else {
                            break;
                        };
                        match collect_empty_recursive(
                            child_path,
                            name,
                            1,
                            cancel,
                            &mut local,
                            &incomplete,
                        ) {
                            Ok((true, direct_empty)) => {
                                if let Ok((_dir_guard, dir_meta, fp)) =
                                    open_safe_directory(child_path)
                                {
                                    if !is_hidden_or_protected_dir(name, &dir_meta) {
                                        local.push(EmptyFolderItem {
                                            path: name.clone(),
                                            direct_empty,
                                            fingerprint: fp,
                                        });
                                    }
                                } else {
                                    incomplete.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            Ok((false, _)) => {}
                            Err(err) => {
                                if let Ok(mut e) = first_err.lock() {
                                    if e.is_none() {
                                        *e = Some(err);
                                    }
                                }
                                break;
                            }
                        }
                    }
                    if !local.is_empty() {
                        if let Ok(mut all) = collected.lock() {
                            all.extend(local);
                        }
                    }
                });
            }
        });
        if let Some(err) = first_err.into_inner().ok().flatten() {
            return Err(err);
        }
        out = collected.into_inner().unwrap_or_default();
    }

    // Already post-order (deepest first); sort ties deterministically by depth desc then path asc.
    out.sort_by(|a, b| {
        b.path
            .matches('/')
            .count()
            .cmp(&a.path.matches('/').count())
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok((out, incomplete.load(Ordering::Relaxed)))
}

/// Safely removes only explicitly confirmed, currently-empty subdirectories inside an authorized root.
/// Verifies per-directory identity fingerprints when provided, and never removes files,
/// symlinks/reparse points, hidden/system/dot directories, or `.FileFlow_*` protected directories.
pub fn clean_empty_folders(
    root_path: &Path,
    folders: &[String],
    expected_fingerprints: Option<&HashMap<String, String>>,
) -> Result<CleanEmptyResult, String> {
    let guard = secure::pin_root(root_path)?;
    let mut sorted = folders.to_vec();
    sorted.sort_by(|a, b| {
        b.matches('/')
            .count()
            .cmp(&a.matches('/').count())
            .then_with(|| a.cmp(b))
    });
    sorted.dedup();
    let mut removed = Vec::new();
    let mut skipped = Vec::new();
    for rel_str in sorted {
        if rel_str
            .split(['/', '\\'])
            .any(|seg| is_protected_dir_name(seg) || seg.starts_with('.'))
        {
            skipped.push(format!("{rel_str}（系统、隐藏或受保护目录）"));
            continue;
        }
        let Ok(rel) = secure::normalize_relative(&rel_str) else {
            skipped.push(format!("{rel_str}（路径无效）"));
            continue;
        };
        let Ok(parent) = secure::pin_parent(&guard, rel.parent().unwrap_or(Path::new("")), false)
        else {
            skipped.push(format!("{rel_str}（父目录不可访问）"));
            continue;
        };
        let Some(name) = rel.file_name() else {
            skipped.push(format!("{rel_str}（目录名为空）"));
            continue;
        };
        let name_str = name.to_string_lossy();
        let full = parent.path.join(name);
        let Ok(dir_handle) = secure::open_directory_for_delete(&full) else {
            skipped.push(format!("{rel_str}（不存在、非普通目录或为重解析点）"));
            continue;
        };
        let Ok(meta) = dir_handle.metadata() else {
            skipped.push(format!("{rel_str}（无法读取目录属性）"));
            continue;
        };
        let Ok(actual_fp) = secure::fingerprint(&dir_handle).map(|fp| fp.id) else {
            skipped.push(format!("{rel_str}（无法验证目录身份）"));
            continue;
        };
        if is_hidden_or_protected_dir(&name_str, &meta) {
            skipped.push(format!("{rel_str}（隐藏或系统属性目录，已保护）"));
            continue;
        }
        if let Some(expected_map) = expected_fingerprints {
            let Some(expected_fp) = expected_map.get(&rel_str) else {
                skipped.push(format!("{rel_str}（未在扫描凭据清单中，已跳过）"));
                continue;
            };
            if expected_fp != &actual_fp {
                skipped.push(format!("{rel_str}（目录身份在扫描后已变化，已跳过）"));
                continue;
            }
        }
        let is_still_empty = fs::read_dir(&full)
            .map(|mut rd| rd.next().is_none())
            .unwrap_or(false);
        if !is_still_empty {
            skipped.push(format!("{rel_str}（目录已非空，已跳过）"));
            continue;
        }
        // The OS rejects nonempty directories. The same verified handle is
        // used for deletion, even if another process changes the path.
        match secure::delete_handle(&dir_handle) {
            Ok(()) => {
                drop(dir_handle);
                removed.push(rel_str);
            }
            Err(e) => skipped.push(format!("{rel_str}（删除失败：{e}）")),
        }
    }
    Ok(CleanEmptyResult { removed, skipped })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn build_minimal_exif_jpeg(date: &str, camera: &str) -> Vec<u8> {
        let mut tiff = Vec::new();
        // Little-endian TIFF header: "II", 42, IFD0 at offset 8
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());

        // IFD0: 2 entries (Model=0x0110, ExifIFD=0x8769)
        let ifd0_count: u16 = 2;
        tiff.extend_from_slice(&ifd0_count.to_le_bytes());
        let cam_bytes = format!("{camera}\0");
        let date_bytes = format!("{date}\0");
        let cam_off: u32 = 8 + 2 + 2 * 12 + 4; // after IFD0
        let exif_ifd_off: u32 = cam_off + cam_bytes.len() as u32;
        let date_off: u32 = exif_ifd_off + 2 + 12 + 4;

        // Entry 1: Model (0x0110), ASCII (2)
        tiff.extend_from_slice(&0x0110u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&(cam_bytes.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&cam_off.to_le_bytes());

        // Entry 2: ExifIFDPointer (0x8769), LONG (4)
        tiff.extend_from_slice(&0x8769u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&exif_ifd_off.to_le_bytes());
        // Next IFD = 0
        tiff.extend_from_slice(&0u32.to_le_bytes());

        // Camera string
        tiff.extend_from_slice(cam_bytes.as_bytes());

        // ExifIFD: 1 entry (DateTimeOriginal=0x9003)
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x9003u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&(date_bytes.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&date_off.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());

        // Date string
        tiff.extend_from_slice(date_bytes.as_bytes());

        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let seg_len = (2 + 6 + tiff.len()) as u16;
        jpg.extend_from_slice(&seg_len.to_be_bytes());
        jpg.extend_from_slice(b"Exif\0\0");
        jpg.extend_from_slice(&tiff);
        jpg.extend_from_slice(&[0xFF, 0xD9]);
        jpg
    }

    #[test]
    fn parses_jpeg_exif_zone_identifier_and_content_match() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("IMG_001.jpg");
        fs::write(
            &photo,
            build_minimal_exif_jpeg("2025:08:19 14:30:00", "Sony A7M4"),
        )
        .unwrap();
        let info = read_exif_info(&photo).unwrap();
        assert_eq!(info.date.as_deref(), Some("2025-08-19"));
        assert_eq!(info.camera.as_deref(), Some("Sony A7M4"));

        let invoice = dir.path().join("bill.txt");
        fs::write(&invoice, "电子发票 报销单号 INV-2026-88").unwrap();
        fs::write(
            dir.path().join("bill.txt:Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://mail.example.com/invoice.txt\r\n",
        )
        .unwrap();
        assert_eq!(
            read_download_url(&invoice).as_deref(),
            Some("https://mail.example.com/invoice.txt")
        );
        assert_eq!(
            file_content_contains(&invoice, "电子发票"),
            core::MatchOutcome::Matched
        );
        assert_eq!(
            file_content_contains(&invoice, "合同附件"),
            core::MatchOutcome::Unmatched
        );
        // Missing/unreadable text file yields Indeterminate, so Not(ContentContains) MUST NOT match!
        let missing = dir.path().join("missing.txt");
        assert_eq!(
            file_content_contains(&missing, "发票"),
            core::MatchOutcome::Indeterminate
        );
        // PDF is not in plain-text allowlist
        let pdf = dir.path().join("report.pdf");
        fs::write(&pdf, b"%PDF-1.7 fake").unwrap();
        assert_eq!(
            file_content_contains(&pdf, "PDF"),
            core::MatchOutcome::Indeterminate
        );

        // 3-valued Not(Indeterminate) test: must NOT falsely match!
        let scan = core::scan(
            dir.path(),
            "r1".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let mut entry = scan
            .entries
            .into_iter()
            .find(|e| e.name == "bill.txt")
            .unwrap();
        entry.abs_path = Some(missing);
        let not_cond = core::Condition::Not {
            condition: Box::new(core::Condition::ContentContains {
                value: "发票".into(),
            }),
        };
        assert_eq!(
            core::evaluate(&not_cond, &entry),
            core::MatchOutcome::Indeterminate
        );
        assert!(!core::matches(&not_cond, &entry));
        entry.abs_path = Some(pdf);
        assert_eq!(
            core::evaluate(&not_cond, &entry),
            core::MatchOutcome::Indeterminate
        );
        let long = dir.path().join("long.txt");
        let mut content = vec![b'x'; MAX_CONTENT_SCAN_BYTES];
        content.extend_from_slice("发票".as_bytes());
        fs::write(&long, &content).unwrap();
        assert_eq!(
            file_content_contains(&long, "发票"),
            core::MatchOutcome::Indeterminate
        );
        assert_eq!(
            file_content_contains(&long, "xxx"),
            core::MatchOutcome::Matched
        );
        entry.abs_path = Some(long);
        assert!(!core::matches(&not_cond, &entry));
        let exact = dir.path().join("exact.txt");
        fs::write(&exact, &content[..MAX_CONTENT_SCAN_BYTES]).unwrap();
        assert_eq!(
            file_content_contains(&exact, "发票"),
            core::MatchOutcome::Unmatched
        );
        // The batch/monitor path precomputes outcomes; it must use the same three-valued logic.
        let rule: core::Rule = serde_json::from_value(serde_json::json!({
            "id":"content-test","name":"正文测试","enabled":true,"priority":100,
            "condition": not_cond, "targetFolder":"docs","renameTemplate":"{name}",
            "action":"move","conflict":"skip","preserveStructure":true
        }))
        .unwrap();
        let mut scan = core::scan(
            dir.path(),
            "r1".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        enrich_entries_for_rules(dir.path(), &mut scan.entries, std::slice::from_ref(&rule));
        for name in ["report.pdf", "long.txt"] {
            let item = scan.entries.iter().find(|e| e.name == name).unwrap();
            assert_eq!(
                item.content_matches.get("发票"),
                Some(&core::MatchOutcome::Indeterminate)
            );
            assert!(!core::matches(&rule.condition, item));
        }
        let item = scan.entries.iter().find(|e| e.name == "exact.txt").unwrap();
        assert!(core::matches(&rule.condition, item));

        // Online-only cloud placeholder attributes MUST be rejected by default
        assert!(core::is_unhydrated_cloud_placeholder(0x1000));
        assert!(core::is_unhydrated_cloud_placeholder(0x0040_0000));
        assert!(!core::is_unhydrated_cloud_placeholder(0x20));

        // Non-ASCII corrupt EXIF date must never panic
        assert_eq!(parse_exif_date("2025:08:1\u{FFFD}"), None);
        // UTF-16 LE BOM text decoding
        let mut utf16 = vec![0xFFu8, 0xFE];
        for unit in "报销合同".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_text_lossy(&utf16), "报销合同");
    }

    #[test]
    fn empty_folder_scan_and_clean_protects_non_empty_hidden_and_internal_dirs() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b/c")).unwrap();
        fs::create_dir_all(dir.path().join("keep")).unwrap();
        fs::write(dir.path().join("keep/file.txt"), b"ok").unwrap();
        fs::create_dir_all(dir.path().join(".FileFlow_回收暂存")).unwrap();
        fs::create_dir_all(dir.path().join(".hidden_empty")).unwrap();

        let found = scan_empty_folders(dir.path()).unwrap();
        let summary: Vec<(&str, bool)> = found
            .iter()
            .map(|i| (i.path.as_str(), i.direct_empty))
            .collect();
        assert_eq!(summary, vec![("a/b/c", true), ("a/b", false), ("a", false)]);
        assert!(found.iter().all(|i| !i.fingerprint.is_empty()));

        let mut fps: HashMap<String, String> = found
            .iter()
            .map(|i| (i.path.clone(), i.fingerprint.clone()))
            .collect();
        // Verify identity mismatch detection: corrupt fingerprint for "a/b/c" so it must be skipped!
        let real_abc_fp = fps.insert("a/b/c".into(), "stale-identity".into()).unwrap();
        let mismatch_res = clean_empty_folders(dir.path(), &["a/b/c".into()], Some(&fps)).unwrap();
        assert!(mismatch_res.removed.is_empty());
        assert_eq!(mismatch_res.skipped.len(), 1);
        assert!(mismatch_res.skipped[0].contains("身份"));
        assert!(dir.path().join("a/b/c").exists());

        // Restore real fingerprint; even if `.hidden_empty` is injected, it MUST be rejected!
        fps.insert("a/b/c".into(), real_abc_fp);
        let mut targets: Vec<String> = found.iter().map(|i| i.path.clone()).collect();
        targets.push(".hidden_empty".into());
        let res = clean_empty_folders(dir.path(), &targets, Some(&fps)).unwrap();
        assert_eq!(res.removed.len(), 3);
        assert_eq!(res.skipped.len(), 1);
        assert!(res.skipped[0].contains(".hidden_empty"));
        assert!(!dir.path().join("a").exists());
        assert!(dir.path().join("keep/file.txt").exists());
        assert!(dir.path().join(".FileFlow_回收暂存").exists());
        assert!(dir.path().join(".hidden_empty").exists());
    }
}
