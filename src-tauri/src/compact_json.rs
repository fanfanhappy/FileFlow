//! Transparent DEFLATE compression for large JSON snapshots stored in SQLite.
//!
//! Compressed records remain valid JSON objects carrying the top-level metadata
//! fields (`rootId`, `scanId`, `cancelled`, `warnings`) queried by SQLite
//! `json_extract` / `json_valid` in `retention.rs`, while the bulky payload is
//! deflated and base64-encoded under `"z"`. Legacy plain-JSON records decode
//! seamlessly without migration.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{Read, Write};

const COMPRESS_THRESHOLD: usize = 4096;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanEnvelope<'a> {
    #[serde(rename = "_ffz")]
    version: u8,
    root_id: &'a str,
    cancelled: bool,
    warnings: Vec<&'static str>,
    z: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DuplicateEnvelope<'a> {
    #[serde(rename = "_ffz")]
    version: u8,
    root_id: &'a str,
    scan_id: &'a str,
    cancelled: bool,
    z: String,
}

#[derive(Deserialize)]
struct CompressedEnvelope {
    #[serde(rename = "_ffz")]
    version: u8,
    z: String,
}

fn deflate_b64(raw: &[u8]) -> Result<String, String> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(raw).map_err(|e| e.to_string())?;
    let compressed = encoder.finish().map_err(|e| e.to_string())?;
    Ok(STANDARD.encode(compressed))
}

fn inflate_b64(encoded: &str) -> Result<Vec<u8>, String> {
    let compressed = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    let mut decoder = DeflateDecoder::new(&compressed[..]);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn is_compressed(payload: &str) -> bool {
    let trimmed = payload.trim_start();
    trimmed.starts_with("{\"_ffz\":")
}

pub fn encode_scan(scan: &crate::core::Scan) -> Result<String, String> {
    let raw = serde_json::to_string(scan).map_err(|e| e.to_string())?;
    if raw.len() < COMPRESS_THRESHOLD {
        return Ok(raw);
    }
    let env = ScanEnvelope {
        version: 1,
        root_id: &scan.root_id,
        cancelled: scan.cancelled,
        warnings: if scan.warnings.is_empty() {
            vec![]
        } else {
            vec!["w"]
        },
        z: deflate_b64(raw.as_bytes())?,
    };
    serde_json::to_string(&env).map_err(|e| e.to_string())
}

pub fn encode_duplicate_report(report: &crate::duplicates::Report) -> Result<String, String> {
    let raw = serde_json::to_string(report).map_err(|e| e.to_string())?;
    if raw.len() < COMPRESS_THRESHOLD {
        return Ok(raw);
    }
    let env = DuplicateEnvelope {
        version: 1,
        root_id: &report.root_id,
        scan_id: &report.scan_id,
        cancelled: report.cancelled,
        z: deflate_b64(raw.as_bytes())?,
    };
    serde_json::to_string(&env).map_err(|e| e.to_string())
}

pub fn decode<T: DeserializeOwned>(payload: &str) -> Result<T, String> {
    if is_compressed(payload) {
        let env: CompressedEnvelope = serde_json::from_str(payload).map_err(|e| e.to_string())?;
        if env.version != 1 {
            return Err("快照压缩格式版本不受支持，请升级软件".into());
        }
        let raw = inflate_b64(&env.z)?;
        serde_json::from_slice(&raw).map_err(|e| e.to_string())
    } else {
        serde_json::from_str(payload).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Entry, Scan};
    use rusqlite::Connection;
    use std::collections::BTreeMap;

    #[test]
    fn scan_roundtrip_compresses_and_preserves_sqlite_json_metadata() {
        let mut entries = Vec::new();
        for i in 0..200 {
            entries.push(Entry {
                path: format!("Documents/Archive/2026/Project_{i}/report_{i}.pdf"),
                parent: format!("Documents/Archive/2026/Project_{i}"),
                parent_name: format!("Project_{i}"),
                name: format!("report_{i}.pdf"),
                extension: "pdf".into(),
                directory: false,
                size: 12345 + i,
                files: 0,
                modified: Some(1700000000 + i),
                modified_ns: None,
                readonly: false,
                created: Some(1700000000),
                hidden: false,
                system: false,
                category: "document".into(),
                categories: BTreeMap::new(),
                download_url: None,
                exif_date: None,
                exif_camera: None,
                abs_path: None,
                download_url_unreadable: false,
                content_matches: BTreeMap::new(),
            });
        }
        let scan = Scan {
            id: "scan-1".into(),
            root_id: "root-1".into(),
            entries,
            warnings: vec![],
            skipped: 0,
            cancelled: false,
            timestamp: 1700000999,
            duration_ms: 10,
            metadata_ms: 0,
            storage_ms: 0,
        };
        let raw_len = serde_json::to_string(&scan).unwrap().len();
        let encoded = encode_scan(&scan).unwrap();
        assert!(is_compressed(&encoded));
        assert!(
            encoded.len() * 4 < raw_len,
            "expected >4x compression: raw={raw_len}, encoded={}",
            encoded.len()
        );

        let decoded: Scan = decode(&encoded).unwrap();
        assert_eq!(decoded.id, scan.id);
        assert_eq!(decoded.root_id, scan.root_id);
        assert_eq!(decoded.entries.len(), 200);
        assert_eq!(decoded.entries[42].path, scan.entries[42].path);

        // Verify SQLite json_valid and json_extract match retention.rs queries.
        let c = Connection::open_in_memory().unwrap();
        let (valid, root_id, cancelled, warn_len): (i64, String, i64, i64) = c
            .query_row(
                "SELECT json_valid(?1), json_extract(?1,'$.rootId'), json_extract(?1,'$.cancelled'), json_array_length(?1,'$.warnings')",
                [&encoded],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(valid, 1);
        assert_eq!(root_id, "root-1");
        assert_eq!(cancelled, 0);
        assert_eq!(warn_len, 0);
    }

    #[test]
    fn legacy_plain_json_decodes_directly() {
        let scan = Scan {
            id: "legacy".into(),
            root_id: "r".into(),
            entries: vec![],
            warnings: vec!["w1".into()],
            skipped: 0,
            cancelled: false,
            timestamp: 123,
            duration_ms: 0,
            metadata_ms: 0,
            storage_ms: 0,
        };
        let raw = serde_json::to_string(&scan).unwrap();
        assert!(!is_compressed(&raw));
        let decoded: Scan = decode(&raw).unwrap();
        assert_eq!(decoded.id, "legacy");
        assert_eq!(decoded.warnings, vec!["w1"]);
    }
}
