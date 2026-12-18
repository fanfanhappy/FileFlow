use crate::secure;
use serde::Serialize;
use std::{io::Read, path::Path};

const MAX_IMAGE_BYTES: u64 = 15 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 8 * 1024;

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MediaPreview {
    pub kind: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<u64>,
    pub mime: Option<String>,
    pub data_uri: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub text: Option<String>,
    pub truncated: bool,
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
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
            | "jsx"
            | "ts"
            | "tsx"
            | "rs"
            | "py"
            | "java"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "go"
            | "sh"
            | "ps1"
            | "bat"
            | "cmd"
            | "sql"
    )
}

pub fn parse_image_dimensions(bytes: &[u8], ext: &str) -> Option<(u32, u32)> {
    match ext {
        "png" if bytes.len() >= 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" => {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            Some((w, h))
        }
        "gif" if bytes.len() >= 10 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") => {
            let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
            let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
            Some((w, h))
        }
        "bmp" if bytes.len() >= 26 && &bytes[0..2] == b"BM" => {
            let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
            let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
            Some((w, h))
        }
        "jpg" | "jpeg" if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 => {
            let mut i = 2usize;
            while i + 9 < bytes.len() {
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
                if matches!(marker, 0xD8 | 0xD9 | 0x01) || (0xD0..=0xD7).contains(&marker) {
                    continue;
                }
                if i + 2 > bytes.len() {
                    break;
                }
                let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
                if seg_len < 2 || i + seg_len > bytes.len() {
                    break;
                }
                if matches!(
                    marker,
                    0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB
                ) && seg_len >= 7
                {
                    let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                    let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                    return Some((w, h));
                }
                i += seg_len;
            }
            None
        }
        "webp" if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" => {
            if &bytes[12..16] == b"VP8X" {
                let w =
                    1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
                let h =
                    1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
                return Some((w, h));
            }
            if &bytes[12..16] == b"VP8 " && bytes.len() >= 30 {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
                return Some((w, h));
            }
            if &bytes[12..16] == b"VP8L" && bytes.len() >= 25 && bytes[20] == 0x2F {
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (bits & 0x3FFF) + 1;
                let h = ((bits >> 14) & 0x3FFF) + 1;
                return Some((w, h));
            }
            None
        }
        _ => None,
    }
}

pub fn read_preview(root_path: &Path, relative_path: &str) -> Result<MediaPreview, String> {
    let guard = secure::pin_root(root_path)?;
    let (_parent, mut locked) = secure::lock_file(&guard, relative_path, false)?;
    let size = locked.fingerprint.size;
    let modified = if locked.fingerprint.modified_ns > 0 {
        Some((locked.fingerprint.modified_ns / 1_000_000_000) as u64)
    } else {
        None
    };
    let ext = Path::new(relative_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(mime) = image_mime(&ext) {
        if size <= MAX_IMAGE_BYTES {
            let mut bytes = Vec::with_capacity(size.min(MAX_IMAGE_BYTES) as usize);
            locked
                .file
                .read_to_end(&mut bytes)
                .map_err(|e| format!("读取图片预览失败：{e}"))?;
            let dims = parse_image_dimensions(&bytes, &ext);
            let data_uri = format!("data:{mime};base64,{}", base64_encode(&bytes));
            return Ok(MediaPreview {
                kind: "image".into(),
                path: relative_path.into(),
                size,
                modified,
                mime: Some(mime.into()),
                data_uri: Some(data_uri),
                width: dims.map(|d| d.0),
                height: dims.map(|d| d.1),
                text: None,
                truncated: false,
            });
        }
    }

    if is_text_ext(&ext) {
        let mut buf = vec![0u8; MAX_TEXT_BYTES + 1];
        let mut read = 0usize;
        while read < buf.len() {
            let n = locked
                .file
                .read(&mut buf[read..])
                .map_err(|e| format!("读取文本预览失败：{e}"))?;
            if n == 0 {
                break;
            }
            read += n;
        }
        let truncated = read > MAX_TEXT_BYTES;
        let slice = &buf[..read.min(MAX_TEXT_BYTES)];
        let text = crate::smart_meta::decode_text_lossy(slice);
        return Ok(MediaPreview {
            kind: "text".into(),
            path: relative_path.into(),
            size,
            modified,
            mime: Some("text/plain".into()),
            data_uri: None,
            width: None,
            height: None,
            text: Some(text),
            truncated,
        });
    }

    Ok(MediaPreview {
        kind: "meta".into(),
        path: relative_path.into(),
        size,
        modified,
        mime: None,
        data_uri: None,
        width: None,
        height: None,
        text: None,
        truncated: false,
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_png_dimensions_text_preview_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        // Minimal valid 2x3 PNG header bytes
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&2u32.to_be_bytes());
        png.extend_from_slice(&3u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        fs::write(dir.path().join("photo.png"), &png).unwrap();
        fs::write(dir.path().join("note.txt"), "第一行\n第二行").unwrap();

        let img = read_preview(dir.path(), "photo.png").unwrap();
        assert_eq!(img.kind, "image");
        assert_eq!(img.width, Some(2));
        assert_eq!(img.height, Some(3));
        assert!(img.data_uri.unwrap().starts_with("data:image/png;base64,"));

        let txt = read_preview(dir.path(), "note.txt").unwrap();
        assert_eq!(txt.kind, "text");
        assert_eq!(txt.text.as_deref(), Some("第一行\n第二行"));
        assert!(!txt.truncated);

        assert!(read_preview(dir.path(), "../escape.txt").is_err());
    }
}
