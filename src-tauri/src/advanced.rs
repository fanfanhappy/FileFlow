use crate::core::{Condition, Entry};
use chrono::{Datelike, TimeZone};
use serde::Serialize;
pub fn file_type(ext: &str) -> String {
    match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "webp" | "avif" | "svg" | "bmp" | "ico"
        | "tif" | "tiff" | "heic" | "heif" | "dng" | "raw" | "cr2" | "cr3" | "arw" | "nef" => {
            "image"
        }
        "pdf" | "doc" | "docx" | "txt" | "md" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "rtf"
        | "wps" | "et" | "dps" | "ofd" => "document",
        "mp4" | "mov" | "m4v" | "3gp" | "avi" | "mkv" | "webm" | "wmv" | "flv" | "ts" | "mts" => {
            "video"
        }
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" => "audio",
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" => "archive",
        _ => "other",
    }
    .into()
}
pub fn created_period(time: Option<u64>, period: &str) -> bool {
    let Some(time) = time else { return false };
    let Some(date) = chrono::Local.timestamp_opt(time as i64, 0).earliest() else {
        return false;
    };
    let now = chrono::Local::now();
    (match period {
        "today" => date.date_naive() == now.date_naive(),
        "week" => date.iso_week() == now.iso_week(),
        "month" => date.year() == now.year() && date.month() == now.month(),
        _ => false,
    }) && time <= crate::core::now()
}
#[derive(Clone, Serialize)]
pub struct Explanation {
    pub condition: String,
    pub matched: bool,
    pub outcome: &'static str,
    pub hint: String,
    pub actual: String,
    pub children: Vec<Explanation>,
}
fn format_bytes_short(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1_048_576 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1_073_741_824 {
        format!("{:.2} MB", n as f64 / 1_048_576.0)
    } else {
        format!("{:.2} GB", n as f64 / 1_073_741_824.0)
    }
}
fn file_type_zh(ext: &str) -> &'static str {
    match file_type(ext).as_str() {
        "image" => "图片",
        "document" => "文档",
        "video" => "视频",
        "audio" => "音频",
        "archive" => "压缩包",
        _ => "其他",
    }
}
fn leaf_hint(c: &Condition, e: &Entry, outcome: crate::core::MatchOutcome) -> String {
    match c {
        Condition::Extension { .. } | Condition::Extensions { .. } => {
            if e.extension.is_empty() {
                "无扩展名".into()
            } else {
                format!(".{}", e.extension.to_lowercase())
            }
        }
        Condition::FileType { .. } => file_type_zh(&e.extension).into(),
        Condition::NameEquals { .. }
        | Condition::NameStartsWith { .. }
        | Condition::NameEndsWith { .. }
        | Condition::NameContains { .. }
        | Condition::NameGlob { .. }
        | Condition::NameRegex { .. } => e.name.clone(),
        Condition::PathContains { .. }
        | Condition::PathDirectory { .. }
        | Condition::ParentDirectory { .. }
        | Condition::Subdirectory { .. } => {
            if e.parent.is_empty() {
                "根目录".into()
            } else {
                e.parent.clone()
            }
        }
        Condition::SizeGreater { .. }
        | Condition::SizeLess { .. }
        | Condition::SizeBetween { .. } => format_bytes_short(e.size),
        Condition::OlderThanDays { .. }
        | Condition::ModifiedBefore { .. }
        | Condition::ModifiedAfter { .. } => date_label(e.modified),
        Condition::CreatedPeriod { .. } | Condition::CreatedBetween { .. } => date_label(e.created),
        Condition::Readonly { .. } => if e.readonly { "只读" } else { "可写" }.into(),
        Condition::Hidden { .. } => if e.hidden { "隐藏" } else { "普通" }.into(),
        Condition::System { .. } => if e.system { "系统" } else { "普通" }.into(),
        Condition::DownloadUrl { .. } => {
            if outcome == crate::core::MatchOutcome::Indeterminate {
                "无法读取来源".into()
            } else {
                e.download_url
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "无来源标记".into())
            }
        }
        Condition::ContentContains { .. } => match outcome {
            crate::core::MatchOutcome::Matched => "正文已命中".into(),
            crate::core::MatchOutcome::Indeterminate => "无法读取正文".into(),
            crate::core::MatchOutcome::Unmatched => "正文未包含".into(),
        },
        Condition::Always
        | Condition::All { .. }
        | Condition::Any { .. }
        | Condition::Not { .. } => String::new(),
    }
}
fn date_label(time: Option<u64>) -> String {
    time.and_then(|t| chrono::Local.timestamp_opt(t as i64, 0).earliest())
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or("未记录，请重新扫描".into())
}
pub fn explain(c: &Condition, e: &Entry) -> Explanation {
    let children = match c {
        Condition::All { conditions } | Condition::Any { conditions } => {
            conditions.iter().map(|c| explain(c, e)).collect()
        }
        Condition::Not { condition } => vec![explain(condition, e)],
        _ => vec![],
    };
    let outcome = crate::core::evaluate(c, e);
    let mut actual = format!(
        "名称={}；路径={}；大小={} B；创建={}；修改={}；隐藏={}；系统={}；只读={}；类型={}",
        e.name,
        e.path,
        e.size,
        date_label(e.created),
        date_label(e.modified),
        e.hidden,
        e.system,
        e.readonly,
        file_type(&e.extension)
    );
    if outcome == crate::core::MatchOutcome::Indeterminate {
        actual
            .push_str("；状态=文件无法读取或所需元数据缺失（按无法判断处理，不会触发否定误命中）");
    }
    let outcome_str = match outcome {
        crate::core::MatchOutcome::Matched => "matched",
        crate::core::MatchOutcome::Unmatched => "unmatched",
        crate::core::MatchOutcome::Indeterminate => "indeterminate",
    };
    Explanation {
        condition: serde_json::to_string(c).unwrap_or_default(),
        matched: outcome == crate::core::MatchOutcome::Matched,
        outcome: outcome_str,
        hint: leaf_hint(c, e, outcome),
        actual,
        children,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn advanced_conditions_and_explanations() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/Invoice.PDF"), vec![0u8; 102401]).unwrap();
        let scan = crate::core::scan(
            dir.path(),
            "r".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let e = scan.entries.iter().find(|e| !e.directory).unwrap();
        for condition in [
            Condition::NameEquals {
                value: "invoice.pdf".into(),
            },
            Condition::NameStartsWith {
                value: "Invoice".into(),
            },
            Condition::NameEndsWith {
                value: ".pdf".into(),
            },
            Condition::PathDirectory {
                value: "docs".into(),
            },
            Condition::ParentDirectory {
                value: "docs".into(),
            },
            Condition::Subdirectory {
                value: "docs".into(),
            },
            Condition::SizeLess { value: 200000 },
            Condition::CreatedPeriod {
                value: "today".into(),
            },
            Condition::FileType {
                value: "document".into(),
            },
        ] {
            crate::core::validate_condition(&condition, 0).unwrap();
            assert!(crate::core::matches(&condition, e), "{condition:?}");
        }
        let condition = Condition::All {
            conditions: vec![
                Condition::Extension {
                    value: "pdf".into(),
                },
                Condition::SizeGreater { value: 102400 },
                Condition::OlderThanDays { value: 30 },
            ],
        };
        let result = explain(&condition, e);
        assert!(!result.matched);
        assert!(result.children[0].matched);
        assert!(result.children[1].matched);
        assert!(!result.children[2].matched);
    }
    #[test]
    fn hidden_scan_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".secret.txt"), b"test").unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(
            crate::core::scan(dir.path(), "r".into(), &cancel)
                .unwrap()
                .entries[0]
                .files,
            0
        );
        let full =
            crate::core::scan_with_options(dir.path(), "r".into(), &cancel, true, |_| {}).unwrap();
        assert_eq!(full.entries[0].files, 1);
        assert!(full.entries[1].hidden);
    }
}
