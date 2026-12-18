use crate::core::{Condition, Entry};
use chrono::{Datelike, TimeZone};
use serde::Serialize;
pub fn file_type(ext: &str) -> String {
    match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "bmp" | "tif" | "tiff" | "heic" => {
            "image"
        }
        "pdf" | "doc" | "docx" | "txt" | "md" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "rtf" => {
            "document"
        }
        "mp4" | "mov" | "avi" | "mkv" | "webm" => "video",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" => "audio",
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" => "archive",
        _ => "other",
    }
    .into()
}
pub fn created_period(time: Option<u64>, period: &str) -> bool {
    let Some(time) = time else { return false };
    let Some(date) = chrono::Local.timestamp_opt(time as i64, 0).single() else {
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
    pub actual: String,
    pub children: Vec<Explanation>,
}
fn date_label(time: Option<u64>) -> String {
    time.and_then(|t| chrono::Local.timestamp_opt(t as i64, 0).single())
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
    Explanation {
        condition: serde_json::to_string(c).unwrap_or_default(),
        matched: outcome == crate::core::MatchOutcome::Matched,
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
