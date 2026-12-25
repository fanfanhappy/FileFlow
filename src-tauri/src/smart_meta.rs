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

/// Parses a TIFF IFD block (`II\x2a\x00` or `MM\x00\x2a`) for EXIF `Model` (0x0110),
/// `DateTime` (0x0132), and ExifIFD `DateTimeOriginal` (0x9003).
pub fn parse_tiff_exif(tiff: &[u8]) -> Option<ExifInfo> {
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
        Some(info)
    } else {
        None
    }
}

/// Pure-Rust JPEG EXIF parser reading APP1 (`Exif\0\0`) IFD0 and ExifIFD tags.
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
            return parse_tiff_exif(&bytes[i + 8..seg_end]);
        }
        if i + seg_len > bytes.len() {
            break;
        }
        i += seg_len;
    }
    None
}

/// Pure-Rust PNG `eXIf` chunk parser.
pub fn parse_png_exif(bytes: &[u8]) -> Option<ExifInfo> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut i = 8usize;
    while i + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let kind = &bytes[i + 4..i + 8];
        let data_start = i + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end > bytes.len() {
            break;
        }
        if kind == b"eXIf" {
            return parse_tiff_exif(&bytes[data_start..data_end]);
        }
        if kind == b"IEND" {
            break;
        }
        i = data_end.checked_add(4)?;
    }
    None
}

/// Pure-Rust HEIC/HEIF EXIF parser scanning the bounded header for an `Exif\0\0` TIFF payload.
pub fn parse_heif_exif(bytes: &[u8]) -> Option<ExifInfo> {
    if bytes.len() < 24 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let marker = b"Exif\0\0";
    let mut pos = 0usize;
    while pos + marker.len() + 8 <= bytes.len() {
        if let Some(rel) = bytes[pos..].windows(marker.len()).position(|w| w == marker) {
            let tiff_start = pos + rel + marker.len();
            if let Some(info) = parse_tiff_exif(&bytes[tiff_start..]) {
                return Some(info);
            }
            pos = tiff_start;
        } else {
            break;
        }
    }
    None
}

pub fn is_supported_exif_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "heic" | "heif" | "tif" | "tiff" | "png"
    )
}

pub fn read_exif_info(path: &Path) -> Option<ExifInfo> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !is_supported_exif_ext(&ext) {
        return None;
    }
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
    let slice = &buf[..read];
    match ext.as_str() {
        "jpg" | "jpeg" => parse_jpeg_exif(slice),
        "tif" | "tiff" => parse_tiff_exif(slice),
        "png" => parse_png_exif(slice),
        "heic" | "heif" => parse_heif_exif(slice),
        _ => None,
    }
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

pub fn is_supported_content_ext(ext: &str) -> bool {
    is_supported_text_ext(ext)
        || matches!(
            ext.to_ascii_lowercase().as_str(),
            "pdf" | "docx" | "xlsx" | "pptx" | "ofd"
        )
}

fn strip_xml_text(xml: &str, out: &mut String, cap: usize) {
    let mut in_tag = false;
    let mut last_space = true;
    let mut chars = xml.chars().peekable();
    while let Some(ch) = chars.next() {
        if out.len() >= cap {
            break;
        }
        if ch == '<' {
            in_tag = true;
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if ch == '>' {
            in_tag = false;
            continue;
        }
        if in_tag {
            continue;
        }
        if ch == '&' {
            let mut entity = String::new();
            for _ in 0..8 {
                if let Some(&next) = chars.peek() {
                    chars.next();
                    if next == ';' {
                        break;
                    }
                    entity.push(next);
                } else {
                    break;
                }
            }
            match entity.as_str() {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ => out.push(' '),
            }
            last_space = false;
        } else if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
}

/// Bounded pure-Rust ZIP XML extractor for `.docx`, `.xlsx`, `.pptx`, and `.ofd`
/// (capped at 4 MiB archive read & 512 KiB inflated text to block zip-bombs).
fn read_zip_xml_snippet_lower(path: &Path, ext: &str) -> Result<(String, bool), ()> {
    const MAX_ARCHIVE_BYTES: usize = 4 * 1024 * 1024;
    let mut f = open_regular_readonly(path)?;
    let mut data = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    let mut truncated = false;
    loop {
        match f.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if data.len() + n > MAX_ARCHIVE_BYTES {
                    truncated = true;
                    break;
                }
                data.extend_from_slice(&chunk[..n]);
            }
            Err(_) => return Err(()),
        }
    }
    if data.len() < 30 || &data[0..4] != b"PK\x03\x04" {
        return Err(());
    }
    let want_entry = |name: &str| -> bool {
        let lower = name.to_ascii_lowercase();
        match ext {
            "docx" => {
                lower == "word/document.xml"
                    || (lower.starts_with("word/header") && lower.ends_with(".xml"))
            }
            "xlsx" => {
                lower == "xl/sharedstrings.xml"
                    || (lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml"))
            }
            "pptx" => lower.starts_with("ppt/slides/slide") && lower.ends_with(".xml"),
            "ofd" => lower.ends_with(".xml"),
            _ => false,
        }
    };
    let mut text = String::new();
    let mut complete = !truncated;
    let mut pos = 0usize;
    let mut entries_checked = 0usize;
    while pos + 30 <= data.len() && entries_checked < 512 && text.len() < MAX_CONTENT_SCAN_BYTES {
        if &data[pos..pos + 4] != b"PK\x03\x04" {
            if let Some(rel) = data[pos + 1..].windows(4).position(|w| w == b"PK\x03\x04") {
                pos += 1 + rel;
                continue;
            }
            break;
        }
        entries_checked += 1;
        let flags = u16::from_le_bytes([data[pos + 6], data[pos + 7]]);
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let comp_size = u32::from_le_bytes([
            data[pos + 18],
            data[pos + 19],
            data[pos + 20],
            data[pos + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        let data_start = name_start
            .saturating_add(name_len)
            .saturating_add(extra_len);
        if data_start > data.len() {
            complete = false;
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_start + name_len]);
        let has_data_descriptor = (flags & 0x0008) != 0 && comp_size == 0;
        let payload_end = if has_data_descriptor {
            data[data_start..]
                .windows(4)
                .position(|w| w == b"PK\x03\x04" || w == b"PK\x01\x02")
                .map(|r| data_start + r)
                .unwrap_or(data.len())
        } else {
            data_start.saturating_add(comp_size)
        };
        if payload_end > data.len() {
            complete = false;
            break;
        }
        if want_entry(&name) {
            let payload = &data[data_start..payload_end];
            let decoded: Option<Vec<u8>> = if method == 0 {
                Some(payload[..payload.len().min(MAX_CONTENT_SCAN_BYTES)].to_vec())
            } else if method == 8 {
                let mut decoder = flate2::read::DeflateDecoder::new(payload);
                let mut out = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    match decoder.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let take = n.min(MAX_CONTENT_SCAN_BYTES.saturating_sub(out.len()));
                            out.extend_from_slice(&buf[..take]);
                            if out.len() >= MAX_CONTENT_SCAN_BYTES {
                                complete = false;
                                break;
                            }
                        }
                        Err(_) => {
                            complete = false;
                            break;
                        }
                    }
                }
                if out.is_empty() {
                    None
                } else {
                    Some(out)
                }
            } else {
                complete = false;
                None
            };
            if let Some(raw_xml) = decoded {
                let xml_str = decode_text_lossy(&raw_xml);
                strip_xml_text(&xml_str, &mut text, MAX_CONTENT_SCAN_BYTES);
                if text.len() >= MAX_CONTENT_SCAN_BYTES {
                    complete = false;
                }
            }
        }
        pos = payload_end;
    }
    if text.is_empty() {
        complete = false;
    }
    Ok((text.to_lowercase(), complete))
}

fn extract_pdf_text_operators(stream: &[u8], out: &mut String, cap: usize) {
    let mut i = 0usize;
    while i < stream.len() && out.len() < cap {
        match stream[i] {
            b'(' => {
                i += 1;
                let mut depth = 1usize;
                let mut buf = Vec::new();
                while i < stream.len() && depth > 0 && buf.len() < 4096 {
                    let b = stream[i];
                    if b == b'\\' && i + 1 < stream.len() {
                        i += 1;
                        let esc = stream[i];
                        match esc {
                            b'n' => buf.push(b'\n'),
                            b'r' => buf.push(b'\r'),
                            b't' => buf.push(b'\t'),
                            b'(' | b')' | b'\\' => buf.push(esc),
                            _ => {}
                        }
                    } else if b == b'(' {
                        depth += 1;
                        buf.push(b);
                    } else if b == b')' {
                        depth -= 1;
                        if depth > 0 {
                            buf.push(b);
                        }
                    } else {
                        buf.push(b);
                    }
                    i += 1;
                }
                let look = &stream[i..(i + 24).min(stream.len())];
                let looks_like_text_op =
                    look.windows(2).any(|w| w == b"Tj" || w == b"TJ") || look.contains(&b']');
                if looks_like_text_op && !buf.is_empty() {
                    let s = decode_text_lossy(&buf);
                    if s.chars().any(|c| !c.is_control()) {
                        out.push_str(&s);
                        out.push(' ');
                    }
                }
            }
            b'<' if i + 5 < stream.len() && stream[i + 1] != b'<' => {
                if let Some(end_rel) = stream[i + 1..].iter().position(|&b| b == b'>') {
                    let hex_slice = &stream[i + 1..i + 1 + end_rel];
                    i = i + 2 + end_rel;
                    let hex: Vec<u8> = hex_slice
                        .iter()
                        .copied()
                        .filter(|b| !b.is_ascii_whitespace())
                        .collect();
                    if hex.len() >= 4 && hex.len() <= 4096 && hex.len().is_multiple_of(2) {
                        let mut bytes = Vec::with_capacity(hex.len() / 2);
                        let mut ok = true;
                        for pair in hex.as_chunks::<2>().0 {
                            let Ok(s) = std::str::from_utf8(pair) else {
                                ok = false;
                                break;
                            };
                            let Ok(v) = u8::from_str_radix(s, 16) else {
                                ok = false;
                                break;
                            };
                            bytes.push(v);
                        }
                        if ok && bytes.len() >= 4 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                            let units: Vec<u16> = bytes[2..]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                                .collect();
                            let s = String::from_utf16_lossy(&units);
                            out.push_str(&s);
                            out.push(' ');
                        }
                    }
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
}

/// Bounded pure-Rust PDF text extractor (supports plain & FlateDecode text streams).
/// Always returns `complete = false` on non-match so scanned/subset-font PDFs remain
/// three-valued `Indeterminate` (never falsely matched by `Not(ContentContains)`).
fn read_pdf_snippet_lower(path: &Path) -> Result<(String, bool), ()> {
    const MAX_PDF_BYTES: usize = 2 * 1024 * 1024;
    let mut f = open_regular_readonly(path)?;
    let mut data = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    loop {
        match f.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_PDF_BYTES.saturating_sub(data.len()));
                data.extend_from_slice(&chunk[..take]);
                if data.len() >= MAX_PDF_BYTES {
                    break;
                }
            }
            Err(_) => return Err(()),
        }
    }
    if !data.starts_with(b"%PDF-") {
        return Err(());
    }
    let mut out = String::new();
    let mut pos = 0usize;
    let mut streams_seen = 0usize;
    while pos + 6 < data.len() && streams_seen < 128 && out.len() < MAX_CONTENT_SCAN_BYTES {
        let Some(rel) = data[pos..].windows(6).position(|w| w == b"stream") else {
            break;
        };
        let mut s_start = pos + rel + 6;
        if data.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if data.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let Some(end_rel) = data[s_start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let s_end = s_start + end_rel;
        streams_seen += 1;
        let raw_stream = &data[s_start..s_end];
        let dict_start = (pos + rel).saturating_sub(256);
        let dict_slice = &data[dict_start..pos + rel];
        let is_flate = dict_slice.windows(11).any(|w| w == b"FlateDecode");
        if is_flate {
            let mut decoder = flate2::read::ZlibDecoder::new(raw_stream);
            let mut inflated = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                match decoder.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let take = n.min(256 * 1024 - inflated.len());
                        inflated.extend_from_slice(&buf[..take]);
                        if inflated.len() >= 256 * 1024 {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            if !inflated.is_empty() {
                extract_pdf_text_operators(&inflated, &mut out, MAX_CONTENT_SCAN_BYTES);
            }
        } else {
            extract_pdf_text_operators(raw_stream, &mut out, MAX_CONTENT_SCAN_BYTES);
        }
        pos = s_end + 9;
    }
    if out.is_empty() {
        extract_pdf_text_operators(&data, &mut out, MAX_CONTENT_SCAN_BYTES);
    }
    Ok((out.to_lowercase(), false))
}

fn read_text_snippet_lower(path: &Path) -> Result<(String, bool), ()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "ofd") {
        return read_zip_xml_snippet_lower(path, &ext);
    }
    if ext == "pdf" {
        return read_pdf_snippet_lower(path);
    }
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

/// Checks whether a supported text/document file contains `needle` (case-insensitive, bounded to 512 KiB).
/// Unsupported, unreadable or incompletely scanned content without a match is indeterminate.
pub fn file_content_contains(path: &Path, needle: &str) -> core::MatchOutcome {
    let query = needle.trim().to_lowercase();
    if query.is_empty() {
        return core::MatchOutcome::Unmatched;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !is_supported_content_ext(ext) {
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
    tpl.contains("{exif_") || tpl.contains("{photo_")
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
                if !is_supported_content_ext(&entry.extension) {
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
            if needs.exif && entry.exif_date.is_none() && is_supported_exif_ext(&entry.extension) {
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
    #[cfg(windows)]
    let unsafe_reparse = core::handle_is_unsafe_reparse(&handle, &meta);
    #[cfg(not(windows))]
    let unsafe_reparse = core::special(&meta);
    if unsafe_reparse || !meta.is_dir() {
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
        let child_path = child.path();
        if core::special_path(&child_path, &meta) {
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
        let child_path = child.path();
        if core::special_path(&child_path, &meta) || !meta.is_dir() {
            continue;
        }
        let name = child.file_name().to_string_lossy().into_owned();
        if is_hidden_or_protected_dir(&name, &meta) {
            continue;
        }
        top_dirs.push((child_path, name));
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

/// Safely removes empty ancestor subdirectories that were emptied by moving/recycling
/// the given relative file paths inside `root_path`. Never removes `root_path` itself,
/// nor hidden/system/protected directories or symlinks/junctions.
pub fn clean_emptied_ancestors(
    root_path: &Path,
    moved_rel_paths: &[String],
    authorized_roots: &[PathBuf],
) -> usize {
    let Ok(root_guard) = secure::pin_root(root_path) else {
        return 0;
    };
    let protected_norms: Vec<String> = authorized_roots
        .iter()
        .filter_map(|p| core::authorized(p).ok())
        .map(|p| {
            p.to_string_lossy()
                .to_lowercase()
                .trim_end_matches(['\\', '/'])
                .to_string()
        })
        .collect();
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for rel in moved_rel_paths {
        let Ok(norm) = secure::normalize_relative(rel) else {
            continue;
        };
        let mut cur = norm.parent();
        while let Some(p) = cur {
            if p.as_os_str().is_empty() {
                break;
            }
            let s = p.to_string_lossy().replace('\\', "/");
            if !s.is_empty() {
                dirs.insert(s);
            }
            cur = p.parent();
        }
    }
    let mut sorted: Vec<String> = dirs.into_iter().collect();
    sorted.sort_by(|a, b| {
        b.matches('/')
            .count()
            .cmp(&a.matches('/').count())
            .then_with(|| b.len().cmp(&a.len()))
    });
    let mut removed = 0usize;
    for rel in sorted {
        let Ok(norm) = secure::normalize_relative(&rel) else {
            continue;
        };
        if norm.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            is_protected_dir_name(&s) || s.starts_with('.')
        }) {
            continue;
        }
        let full = root_guard.path.join(&norm);
        let full_norm = full
            .to_string_lossy()
            .to_lowercase()
            .trim_end_matches(['\\', '/'])
            .to_string();
        if protected_norms.iter().any(|p| {
            p == &full_norm
                || p.strip_prefix(&full_norm)
                    .is_some_and(|rest| rest.starts_with('\\') || rest.starts_with('/'))
        }) {
            continue;
        }
        let parent_rel = norm.parent().unwrap_or(Path::new(""));
        let Ok(_parent_guard) = secure::pin_parent(&root_guard, parent_rel, false) else {
            continue;
        };
        let Ok(del_handle) = secure::open_directory_for_delete(&full) else {
            continue;
        };
        let Ok(meta) = del_handle.metadata() else {
            continue;
        };
        let name = norm
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_hidden_or_protected_dir(&name, &meta) {
            continue;
        }
        if fs::read_dir(&full).is_ok_and(|mut it| it.next().is_none())
            && secure::delete_handle(&del_handle).is_ok()
        {
            removed += 1;
        }
    }
    removed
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

    #[test]
    fn parses_heif_png_tiff_exif_pdf_docx_content_and_cleans_emptied_ancestors() {
        let dir = tempfile::tempdir().unwrap();
        // 1. Reuse minimal TIFF block from JPEG helper to test TIFF, PNG eXIf, and HEIC Exif\0\0
        let jpg = build_minimal_exif_jpeg("2026:03:15 09:00:00", "Apple iPhone 16 Pro");
        let exif_marker = b"Exif\0\0";
        let exif_pos = jpg
            .windows(exif_marker.len())
            .position(|w| w == exif_marker)
            .unwrap();
        let tiff = &jpg[exif_pos + exif_marker.len()..jpg.len() - 2];

        let tif_path = dir.path().join("photo.tiff");
        fs::write(&tif_path, tiff).unwrap();
        let tif_info = read_exif_info(&tif_path).unwrap();
        assert_eq!(tif_info.date.as_deref(), Some("2026-03-15"));
        assert_eq!(tif_info.camera.as_deref(), Some("Apple iPhone 16 Pro"));

        let mut heic = Vec::new();
        heic.extend_from_slice(&[0, 0, 0, 24]);
        heic.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
        heic.extend_from_slice(b"Exif\0\0");
        heic.extend_from_slice(tiff);
        let heic_path = dir.path().join("IMG_1001.heic");
        fs::write(&heic_path, &heic).unwrap();
        let heic_info = read_exif_info(&heic_path).unwrap();
        assert_eq!(heic_info.date.as_deref(), Some("2026-03-15"));
        assert_eq!(heic_info.camera.as_deref(), Some("Apple iPhone 16 Pro"));

        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&(tiff.len() as u32).to_be_bytes());
        png.extend_from_slice(b"eXIf");
        png.extend_from_slice(tiff);
        png.extend_from_slice(&0u32.to_be_bytes());
        png.extend_from_slice(&0u32.to_be_bytes());
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&0u32.to_be_bytes());
        let png_path = dir.path().join("shot.png");
        fs::write(&png_path, &png).unwrap();
        assert_eq!(
            read_exif_info(&png_path).and_then(|i| i.date).as_deref(),
            Some("2026-03-15")
        );

        // 2. Real PDF with FlateDecode text stream matches keyword, while unmatched stays Indeterminate
        use flate2::{write::ZlibEncoder, Compression};
        use std::io::Write;
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"BT (Electronic Invoice 2026) Tj ET")
            .unwrap();
        let compressed = enc.finish().unwrap();
        let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".to_vec();
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
        let pdf_path = dir.path().join("011002300111.pdf");
        fs::write(&pdf_path, &pdf).unwrap();
        assert_eq!(
            file_content_contains(&pdf_path, "invoice 2026"),
            core::MatchOutcome::Matched
        );
        assert_eq!(
            file_content_contains(&pdf_path, "not-present"),
            core::MatchOutcome::Indeterminate
        );

        // 3. Stored-entry DOCX ZIP XML extraction
        let xml = b"<w:document><w:body><w:p><w:t>\xe7\x94\xb5\xe5\xad\x90\xe5\x8f\x91\xe7\xa5\xa8\xe6\x8a\xa5\xe9\x94\x80</w:t></w:p></w:body></w:document>";
        let entry_name = b"word/document.xml";
        let mut docx = Vec::new();
        docx.extend_from_slice(b"PK\x03\x04");
        docx.extend_from_slice(&20u16.to_le_bytes()); // version
        docx.extend_from_slice(&0u16.to_le_bytes()); // flags
        docx.extend_from_slice(&0u16.to_le_bytes()); // method = store
        docx.extend_from_slice(&0u32.to_le_bytes()); // mtime/date
        docx.extend_from_slice(&0u32.to_le_bytes()); // crc
        docx.extend_from_slice(&(xml.len() as u32).to_le_bytes()); // comp
        docx.extend_from_slice(&(xml.len() as u32).to_le_bytes()); // uncomp
        docx.extend_from_slice(&(entry_name.len() as u16).to_le_bytes());
        docx.extend_from_slice(&0u16.to_le_bytes()); // extra
        docx.extend_from_slice(entry_name);
        docx.extend_from_slice(xml);
        let docx_path = dir.path().join("claim.docx");
        fs::write(&docx_path, &docx).unwrap();
        assert_eq!(
            file_content_contains(&docx_path, "电子发票"),
            core::MatchOutcome::Matched
        );
        assert_eq!(
            file_content_contains(&docx_path, "不存在关键词"),
            core::MatchOutcome::Unmatched
        );

        // 4. Clean emptied ancestors after file move (preserves non-empty sibling and hidden dirs)
        fs::create_dir_all(dir.path().join("2026-01/sub")).unwrap();
        fs::create_dir_all(dir.path().join("keep-dir")).unwrap();
        fs::write(dir.path().join("keep-dir/stay.txt"), b"x").unwrap();
        let cleaned = clean_emptied_ancestors(
            dir.path(),
            &["2026-01/sub/moved.pdf".into(), "keep-dir/moved.pdf".into()],
            &[],
        );
        assert_eq!(cleaned, 2);
        assert!(!dir.path().join("2026-01").exists());
        assert!(dir.path().join("keep-dir/stay.txt").exists());

        // 5. Independently authorized nested root must NEVER be removed as an emptied ancestor
        let nested_auth = dir.path().join("projects/subroot");
        fs::create_dir_all(nested_auth.join("leaf")).unwrap();
        let cleaned_nested = clean_emptied_ancestors(
            dir.path(),
            &["projects/subroot/leaf/moved.pdf".into()],
            std::slice::from_ref(&nested_auth),
        );
        assert_eq!(cleaned_nested, 1); // only `leaf` is removed
        assert!(nested_auth.exists());
        assert!(!nested_auth.join("leaf").exists());
    }
}
