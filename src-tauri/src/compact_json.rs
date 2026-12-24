//! Transparent DEFLATE compression for large JSON snapshots stored in SQLite.
//!
//! Version 2 (`FFZ2`) records store a compact binary BLOB:
//! `b"FFZ2\n"` + tiny UTF-8 metadata JSON (`rootId`, `scanId`, `cancelled`, `warnings`)
//! + `b"\0"` + raw DEFLATE stream (no Base64 overhead, level 6 compression).
//!
//! SQLite extracts the metadata header natively via `substr`/`instr` so `retention.rs`
//! queries work with zero custom SQL functions. Legacy plain-JSON and v1 Base64
//! (`{"_ffz":1,...}`) text records decode seamlessly without migration.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use rusqlite::types::{ToSql, ToSqlOutput, ValueRef};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{Read, Write};

const COMPRESS_THRESHOLD: usize = 4096;
pub const V2_MAGIC: &[u8] = b"FFZ2\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Encoded {
    Text(String),
    Blob(Vec<u8>),
}

impl Encoded {
    pub fn len(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::Blob(b) => b.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_v2_blob(&self) -> bool {
        matches!(self, Self::Blob(b) if b.starts_with(V2_MAGIC))
    }
}

impl ToSql for Encoded {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        match self {
            Self::Text(s) => Ok(ToSqlOutput::from(s.as_str())),
            Self::Blob(b) => Ok(ToSqlOutput::from(b.as_slice())),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanMeta<'a> {
    root_id: &'a str,
    cancelled: bool,
    warnings: Vec<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DuplicateMeta<'a> {
    root_id: &'a str,
    scan_id: &'a str,
    cancelled: bool,
}

#[derive(Deserialize)]
struct CompressedEnvelope {
    #[serde(rename = "_ffz")]
    version: u8,
    z: String,
}

fn deflate_raw(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw).map_err(|e| e.to_string())?;
    encoder.finish().map_err(|e| e.to_string())
}

fn inflate_raw(compressed: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = DeflateDecoder::new(compressed);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn inflate_b64(encoded: &str) -> Result<Vec<u8>, String> {
    let compressed = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    inflate_raw(&compressed)
}

fn pack_v2<M: Serialize>(meta: &M, raw: &[u8]) -> Result<Encoded, String> {
    let meta_json = serde_json::to_string(meta).map_err(|e| e.to_string())?;
    if meta_json.as_bytes().contains(&0) {
        return Err("压缩元数据包含非法空字节".into());
    }
    let deflated = deflate_raw(raw)?;
    let mut out = Vec::with_capacity(V2_MAGIC.len() + meta_json.len() + 1 + deflated.len());
    out.extend_from_slice(V2_MAGIC);
    out.extend_from_slice(meta_json.as_bytes());
    out.push(0);
    out.extend_from_slice(&deflated);
    Ok(Encoded::Blob(out))
}

pub fn is_compressed(payload: &str) -> bool {
    let trimmed = payload.trim_start();
    trimmed.starts_with("{\"_ffz\":")
}

pub fn encode_scan(scan: &crate::core::Scan) -> Result<Encoded, String> {
    let raw = serde_json::to_string(scan).map_err(|e| e.to_string())?;
    if raw.len() < COMPRESS_THRESHOLD {
        return Ok(Encoded::Text(raw));
    }
    let meta = ScanMeta {
        root_id: &scan.root_id,
        cancelled: scan.cancelled,
        warnings: if scan.warnings.is_empty() {
            vec![]
        } else {
            vec!["w"]
        },
    };
    pack_v2(&meta, raw.as_bytes())
}

pub fn encode_duplicate_report(report: &crate::duplicates::Report) -> Result<Encoded, String> {
    let raw = serde_json::to_string(report).map_err(|e| e.to_string())?;
    if raw.len() < COMPRESS_THRESHOLD {
        return Ok(Encoded::Text(raw));
    }
    let meta = DuplicateMeta {
        root_id: &report.root_id,
        scan_id: &report.scan_id,
        cancelled: report.cancelled,
    };
    pack_v2(&meta, raw.as_bytes())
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

pub fn decode_bytes<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    if let Some(rest) = bytes.strip_prefix(V2_MAGIC) {
        let sep = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or("压缩快照头格式无效")?;
        let raw = inflate_raw(&rest[sep + 1..])?;
        serde_json::from_slice(&raw).map_err(|e| e.to_string())
    } else {
        let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        decode(text)
    }
}

pub fn decode_value<T: DeserializeOwned>(value: ValueRef<'_>) -> Result<T, String> {
    match value {
        ValueRef::Blob(bytes) => decode_bytes(bytes),
        ValueRef::Text(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
            decode(text)
        }
        _ => Err("快照载荷格式无效".into()),
    }
}

pub fn decode_col<T: DeserializeOwned>(row: &rusqlite::Row<'_>, idx: usize) -> Result<T, String> {
    let value = row.get_ref(idx).map_err(|e| e.to_string())?;
    decode_value(value)
}

/// Inflates a stored payload straight into raw JSON text without deserializing
/// into intermediate Rust structs (avoids double JSON parse/serialize over IPC).
pub fn decode_raw_json_value(value: ValueRef<'_>) -> Result<String, String> {
    match value {
        ValueRef::Blob(bytes) => {
            if let Some(rest) = bytes.strip_prefix(V2_MAGIC) {
                let sep = rest
                    .iter()
                    .position(|&b| b == 0)
                    .ok_or("压缩快照头格式无效")?;
                let raw = inflate_raw(&rest[sep + 1..])?;
                String::from_utf8(raw).map_err(|e| e.to_string())
            } else {
                let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
                if is_compressed(text) {
                    let env: CompressedEnvelope =
                        serde_json::from_str(text).map_err(|e| e.to_string())?;
                    if env.version != 1 {
                        return Err("快照压缩格式版本不受支持，请升级软件".into());
                    }
                    let raw = inflate_b64(&env.z)?;
                    String::from_utf8(raw).map_err(|e| e.to_string())
                } else {
                    Ok(text.to_string())
                }
            }
        }
        ValueRef::Text(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
            if is_compressed(text) {
                let env: CompressedEnvelope =
                    serde_json::from_str(text).map_err(|e| e.to_string())?;
                if env.version != 1 {
                    return Err("快照压缩格式版本不受支持，请升级软件".into());
                }
                let raw = inflate_b64(&env.z)?;
                String::from_utf8(raw).map_err(|e| e.to_string())
            } else {
                Ok(text.to_string())
            }
        }
        _ => Err("快照载荷格式无效".into()),
    }
}

pub fn decode_raw_json_col(row: &rusqlite::Row<'_>, idx: usize) -> Result<String, String> {
    let value = row.get_ref(idx).map_err(|e| e.to_string())?;
    decode_raw_json_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Entry, Scan};
    use rusqlite::Connection;
    use std::collections::BTreeMap;

    #[test]
    fn scan_roundtrip_compresses_v2_blob_and_preserves_sqlite_json_metadata() {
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
        assert!(encoded.is_v2_blob());
        assert!(
            encoded.len() * 8 < raw_len,
            "expected >8x v2 binary compression: raw={raw_len}, encoded={}",
            encoded.len()
        );

        let c = Connection::open_in_memory().unwrap();
        c.execute("CREATE TABLE t(payload TEXT NOT NULL)", [])
            .unwrap();
        c.execute("INSERT INTO t VALUES(?1)", [&encoded]).unwrap();

        let decoded: Scan = c
            .query_row("SELECT payload FROM t", [], |r| {
                Ok(decode_col::<Scan>(r, 0).unwrap())
            })
            .unwrap();
        assert_eq!(decoded.id, scan.id);
        assert_eq!(decoded.root_id, scan.root_id);
        assert_eq!(decoded.entries.len(), 200);
        assert_eq!(decoded.entries[42].path, scan.entries[42].path);

        let raw_json: String = c
            .query_row("SELECT payload FROM t", [], |r| {
                Ok(decode_raw_json_col(r, 0).unwrap())
            })
            .unwrap();
        let reparsed: Scan = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(reparsed.id, scan.id);
        assert_eq!(reparsed.entries.len(), 200);

        // Verify SQLite native metadata extraction matches retention.rs queries.
        let header = "CASE WHEN typeof(payload)='blob' AND substr(payload,1,5)=X'46465A320A' AND instr(payload,X'00')>6 THEN CAST(substr(payload,6,instr(payload,X'00')-6) AS TEXT) ELSE payload END";
        let (valid, root_id, cancelled, warn_len): (i64, String, i64, i64) = c
            .query_row(
                &format!("SELECT json_valid({header}), json_extract({header},'$.rootId'), json_extract({header},'$.cancelled'), json_array_length({header},'$.warnings') FROM t"),
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(valid, 1);
        assert_eq!(root_id, "root-1");
        assert_eq!(cancelled, 0);
        assert_eq!(warn_len, 0);
    }

    #[test]
    fn legacy_plain_json_and_v1_b64_decode_directly() {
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

        // Legacy v1 base64 envelope still decodes cleanly
        let deflated = deflate_raw(raw.as_bytes()).unwrap();
        let v1 = serde_json::json!({
            "_ffz": 1,
            "rootId": "r",
            "cancelled": false,
            "warnings": ["w"],
            "z": STANDARD.encode(deflated)
        })
        .to_string();
        assert!(is_compressed(&v1));
        let decoded_v1: Scan = decode(&v1).unwrap();
        assert_eq!(decoded_v1.id, "legacy");
        assert_eq!(decoded_v1.warnings, vec!["w1"]);
    }
}
