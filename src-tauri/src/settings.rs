use crate::{core, organizer, secure};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub startup_page: String,
    #[serde(default = "legacy_close", skip_serializing_if = "is_legacy_close")]
    pub close_behavior: String,
    pub default_profile_id: String,
    pub include_special: bool,
    pub scan_page_size: u64,
    pub preview_page_size: u64,
    pub preview_ttl_minutes: u64,
    pub restore_snapshot: bool,
    pub default_conflict: String,
    pub monitor_interval_seconds: u64,
    pub monitor_stable_seconds: u64,
    pub monitor_recursive: bool,
    pub monitor_excluded: Vec<String>,
    #[serde(default = "default_notifications")]
    pub desktop_notifications: bool,
}
fn default_notifications() -> bool {
    true
}
fn legacy_close() -> String {
    "exit".into()
}
fn is_legacy_close(value: &str) -> bool {
    value == "exit"
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            startup_page: "scanner".into(),
            close_behavior: "tray".into(),
            default_profile_id: "default".into(),
            include_special: false,
            scan_page_size: 500,
            preview_page_size: 200,
            preview_ttl_minutes: 15,
            restore_snapshot: true,
            default_conflict: "skip".into(),
            monitor_interval_seconds: 60,
            monitor_stable_seconds: 30,
            monitor_recursive: true,
            monitor_excluded: vec![],
            desktop_notifications: true,
        }
    }
}
#[derive(Clone)]
pub struct Snapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub values: Settings,
    pub defaults: Settings,
}
pub fn ui_value(s: &Settings) -> serde_json::Value {
    let mut value = serde_json::to_value(s).expect("settings serialization");
    value["closeBehavior"] = s.close_behavior.clone().into();
    value
}
pub fn serialize_ui<S: serde::Serializer>(
    s: &Settings,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    ui_value(s).serialize(serializer)
}
impl Serialize for Snapshot {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serde_json::json!({"schemaVersion":self.schema_version,"revision":self.revision,"values":ui_value(&self.values),"defaults":ui_value(&self.defaults)}).serialize(serializer)
    }
}
pub fn init(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL,updated_at INTEGER NOT NULL,revision INTEGER NOT NULL);").map_err(|e|e.to_string())
}
pub fn get(c: &Connection) -> Result<Snapshot> {
    let row: Option<(String, u64)> = c
        .query_row(
            "SELECT value,revision FROM settings WHERE key='global.v1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let (values, revision) = if let Some((text, rev)) = row {
        let values: Settings = serde_json::from_str(&text)
            .map_err(|_| "全局设置格式无效，请使用配置备份恢复或联系维护")?;
        validate(&values)?;
        (values, rev)
    } else {
        (Settings::default(), 0)
    };
    Ok(Snapshot {
        schema_version: 1,
        revision,
        values,
        defaults: Settings::default(),
    })
}
pub fn validate(s: &Settings) -> Result<()> {
    if !["tray", "exit"].contains(&s.close_behavior.as_str()) {
        return Err("关闭窗口行为应为转入托盘或退出软件".into());
    }
    if ![
        "scanner",
        "rules",
        "organizer",
        "monitor",
        "tasks",
        "duplicates",
        "history",
    ]
    .contains(&s.startup_page.as_str())
    {
        return Err("请选择有效的启动页面".into());
    }
    if s.default_profile_id.is_empty() || s.default_profile_id.len() > 150 {
        return Err("请选择有效的默认方案".into());
    }
    if ![200, 500, 1000].contains(&s.scan_page_size) {
        return Err("扫描显示批量应为200、500或1000项".into());
    }
    if ![200, 500].contains(&s.preview_page_size) {
        return Err("预览每页应为200或500项".into());
    }
    if !(5..=60).contains(&s.preview_ttl_minutes) {
        return Err("新预览有效期应为5至60分钟".into());
    }
    if !["skip", "autoRename", "backupReplace"].contains(&s.default_conflict.as_str()) {
        return Err("请选择有效的新规则冲突策略".into());
    }
    if !(5..=86400).contains(&s.monitor_interval_seconds)
        || !(5..=86400).contains(&s.monitor_stable_seconds)
    {
        return Err("监控间隔与稳定时间应为5至86400秒".into());
    }
    if s.monitor_excluded.len() > 50 {
        return Err("默认排除目录最多50项".into());
    }
    let mut seen = std::collections::HashSet::new();
    for item in &s.monitor_excluded {
        if item.is_empty() || item.len() > 1024 || !seen.insert(item) {
            return Err("默认排除目录不可为空、重复或超过1024字节".into());
        }
        secure::normalize_relative(item)
            .map_err(|_| "默认排除目录必须是授权根内的相对路径，不能包含上级跳转")?;
    }
    Ok(())
}
pub fn set(c: &mut Connection, values: Settings, expected: u64) -> Result<Snapshot> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let result = set_in(&tx, values, expected)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}
pub(crate) fn set_in(c: &Connection, values: Settings, expected: u64) -> Result<Snapshot> {
    validate(&values)?;
    if get(c)?.revision != expected {
        return Err("设置已被其他操作更新，请重新加载后再保存，当前草稿仍保留".into());
    }
    if !organizer::profiles(c)?
        .iter()
        .any(|p| p.id == values.default_profile_id)
    {
        return Err("默认方案不存在，请重新选择".into());
    }
    let text = serde_json::to_string(&values).map_err(|e| e.to_string())?;
    c.execute("INSERT INTO settings VALUES('global.v1',?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=excluded.revision",params![text,core::now(),expected+1]).map_err(|e|e.to_string())?;
    get(c)
}
/// Reset is a draft transformation, never a persistence or permission operation.
pub fn reset(mut values: serde_json::Value, group: &str) -> Result<serde_json::Value> {
    let fields: &[&str] = match group {
        "general" => &[
            "startupPage",
            "defaultProfileId",
            "closeBehavior",
            "desktopNotifications",
        ],
        "behavior" => &[
            "includeSpecial",
            "scanPageSize",
            "previewPageSize",
            "previewTtlMinutes",
            "restoreSnapshot",
            "defaultConflict",
            "monitorIntervalSeconds",
            "monitorStableSeconds",
            "monitorRecursive",
            "monitorExcluded",
        ],
        "scan" => &[
            "includeSpecial",
            "scanPageSize",
            "previewPageSize",
            "previewTtlMinutes",
            "restoreSnapshot",
        ],
        "safety" => &["defaultConflict"],
        "monitor" => &[
            "monitorIntervalSeconds",
            "monitorStableSeconds",
            "monitorRecursive",
            "monitorExcluded",
        ],
        _ => return Err("本组没有可恢复默认的配置".into()),
    };
    let defaults = serde_json::to_value(Settings::default()).map_err(|e| e.to_string())?;
    let object = values.as_object_mut().ok_or("设置草稿必须是对象")?;
    for key in fields {
        object.insert((*key).into(), defaults[*key].clone());
    }
    // Preserve incomplete drafts in other groups, including negative/fractional input.
    // Only settings_set deserializes the typed model and persists validated values.
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c
    }
    #[test]
    fn persistence_validation_and_revision_conflicts_are_atomic() {
        let mut c = db();
        let initial = get(&c).unwrap();
        assert_eq!(initial.values, Settings::default());
        let mut values = initial.values;
        values.preview_ttl_minutes = 10;
        values.preview_page_size = 500;
        let saved = set(&mut c, values.clone(), 0).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(get(&c).unwrap().values, values);
        assert!(set(&mut c, Settings::default(), 0).is_err());
        let mut invalid = values.clone();
        invalid.monitor_excluded = vec!["../逃逸".into()];
        assert!(set(&mut c, invalid, 1).is_err());
        assert_eq!(get(&c).unwrap().values, values);
        let mut disabled = organizer::profiles(&c).unwrap().remove(0);
        disabled.enabled = false;
        organizer::save_profile(&c, &disabled).unwrap();
        // Preferences never require enabling an existing disabled default scheme.
        assert_eq!(set(&mut c, values, 1).unwrap().revision, 2);
        assert!(!organizer::profiles(&c).unwrap()[0].enabled);
    }
    #[test]
    fn reset_only_changes_the_requested_draft_group() {
        let c = db();
        let value = Settings {
            preview_ttl_minutes: 50,
            monitor_stable_seconds: 90,
            ..Settings::default()
        };
        let reset_draft: Settings =
            serde_json::from_value(reset(serde_json::to_value(value).unwrap(), "scan").unwrap())
                .unwrap();
        assert_eq!(reset_draft.preview_ttl_minutes, 15);
        assert_eq!(reset_draft.monitor_stable_seconds, 90);
        assert_eq!(get(&c).unwrap().revision, 0);
        assert!(reset_group_error(&c));
        let mut incomplete = serde_json::to_value(Settings::default()).unwrap();
        incomplete["previewTtlMinutes"] = serde_json::json!(-1.5);
        incomplete["monitorStableSeconds"] = serde_json::json!(-20);
        let reset_draft = reset(incomplete, "scan").unwrap();
        assert_eq!(reset_draft["previewTtlMinutes"], 15);
        assert_eq!(reset_draft["monitorStableSeconds"], -20);
        assert_eq!(get(&c).unwrap().revision, 0);
    }
    #[test]
    fn combined_preferences_reset_preserves_general_and_is_draft_only() {
        let c = db();
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value["startupPage"] = serde_json::json!("history");
        value["previewTtlMinutes"] = serde_json::json!(50);
        value["monitorStableSeconds"] = serde_json::json!(90);
        value["defaultConflict"] = serde_json::json!("autoRename");
        let next = reset(value, "behavior").unwrap();
        assert_eq!(next["startupPage"], "history");
        assert_eq!(next["previewTtlMinutes"], 15);
        assert_eq!(next["monitorStableSeconds"], 30);
        assert_eq!(next["defaultConflict"], "skip");
        assert_eq!(get(&c).unwrap().revision, 0);
    }
    fn reset_group_error(c: &Connection) -> bool {
        reset(
            serde_json::to_value(get(c).unwrap().values).unwrap(),
            "directories",
        )
        .is_err()
    }
    #[test]
    fn old_saved_close_behavior_is_preserved_and_wire_snapshots_are_explicit() {
        let c = db();
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("closeBehavior");
        c.execute(
            "INSERT INTO settings VALUES('global.v1',?1,1,1)",
            [old.to_string()],
        )
        .unwrap();
        let snap = get(&c).unwrap();
        assert_eq!(snap.values.close_behavior, "exit");
        let wire = serde_json::to_value(snap).unwrap();
        assert_eq!(wire["values"]["closeBehavior"], "exit");
        assert_eq!(wire["defaults"]["closeBehavior"], "tray");
        assert!(validate(&Settings {
            close_behavior: "destroy".into(),
            ..Settings::default()
        })
        .is_err());
    }
    #[test]
    fn invalid_values_and_unknown_fields_are_rejected_without_writes() {
        let mut c = db();
        for ttl in [0, 4, 61, 1000] {
            let value = Settings {
                preview_ttl_minutes: ttl,
                ..Settings::default()
            };
            assert!(set(&mut c, value, 0).is_err());
        }
        let value = Settings {
            default_profile_id: "not-authorized".into(),
            ..Settings::default()
        };
        assert!(set(&mut c, value, 0).is_err());
        let mut json = serde_json::to_value(Settings::default()).unwrap();
        json["disableConfirmation"] = true.into();
        assert!(serde_json::from_value::<Settings>(json).is_err());
        assert_eq!(get(&c).unwrap().revision, 0);
    }
    #[test]
    fn new_preview_uses_saved_page_size_and_ttl_without_extending_an_old_preview() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..250 {
            std::fs::write(dir.path().join(format!("{i}.pdf")), b"test").unwrap();
        }
        let mut c = db();
        c.execute(
            "INSERT INTO roots VALUES('root',?1,'测试')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        organizer::set_access(&c, "root", "readWrite", true).unwrap();
        let rule = serde_json::json!({"id":"r","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"文档","renameTemplate":"{name}"});
        c.execute("INSERT INTO rules VALUES('r',?1)", [rule.to_string()])
            .unwrap();
        let scan = core::scan(
            dir.path(),
            "root".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let old = organizer::create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(old.rows.len(), 200);
        let old_expiry = old.batch.expires_at;
        let values = Settings {
            preview_page_size: 500,
            preview_ttl_minutes: 5,
            ..Settings::default()
        };
        set(&mut c, values, 0).unwrap();
        let new = organizer::create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(new.rows.len(), 250);
        assert_eq!(new.batch.expires_at - new.batch.created_at, 300);
        assert_eq!(
            organizer::batch(&c, &old.batch.id).unwrap().expires_at,
            old_expiry
        );
    }
}
