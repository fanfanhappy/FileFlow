//! First-use configuration changes only. Never starts monitoring or mutates files.
use crate::{core, organizer, profiles, settings};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;
const KEY: &str = "onboarding.v1";
const NEWS: &str = env!("CARGO_PKG_VERSION");
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    completed: bool,
    existing: bool,
    news_seen: bool,
    #[serde(default)]
    last_request: String,
    #[serde(default)]
    profile_id: String,
    #[serde(default)]
    input_hash: String,
    #[serde(default)]
    root_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub needs_setup: bool,
    pub show_upgrade: bool,
    pub revision: u64,
    pub version: &'static str,
}
pub fn init(c: &Connection, old_schema: u32) -> Result<()> {
    let used:bool=c.query_row("SELECT (SELECT COUNT(*) FROM roots)+(SELECT COUNT(*) FROM rules)+(SELECT COUNT(*) FROM scans)+(SELECT COUNT(*) FROM settings WHERE key='global.v1')>0",[],|r|r.get(0)).map_err(|e|e.to_string())?;
    let existing = old_schema > 0 || used;
    let value = serde_json::to_string(&Saved {
        completed: existing,
        existing,
        news_seen: false,
        last_request: String::new(),
        profile_id: String::new(),
        input_hash: String::new(),
        root_id: None,
    })
    .map_err(|e| e.to_string())?;
    c.execute(
        "INSERT OR IGNORE INTO settings VALUES(?1,?2,?3,0)",
        params![KEY, value, core::now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn saved(c: &Connection) -> Result<(Saved, u64)> {
    let (value, revision): (String, u64) = c
        .query_row(
            "SELECT value,revision FROM settings WHERE key=?1",
            [KEY],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("首次使用状态未初始化，请重新打开软件")?;
    Ok((
        serde_json::from_str(&value).map_err(|_| "首次使用状态格式无效")?,
        revision,
    ))
}
fn write(c: &Connection, value: &Saved, revision: u64) -> Result<()> {
    let rows=c.execute("UPDATE settings SET value=?1,updated_at=?2,revision=revision+1 WHERE key=?3 AND revision=?4",params![serde_json::to_string(value).map_err(|e|e.to_string())?,core::now(),KEY,revision]).map_err(|e|e.to_string())?;
    if rows != 1 {
        return Err("引导状态已变化，请重新打开引导".into());
    }
    Ok(())
}
pub fn status(c: &Connection) -> Result<Status> {
    let (s, revision) = saved(c)?;
    Ok(Status {
        needs_setup: !s.completed,
        show_upgrade: s.existing && !s.news_seen,
        revision,
        version: NEWS,
    })
}
pub fn dismiss(c: &mut Connection, revision: u64) -> Result<Status> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let (mut s, current) = saved(&tx)?;
    if current != revision {
        return Err("引导状态已变化，请重新载入".into());
    }
    s.completed = true;
    s.news_seen = true;
    write(&tx, &s, current)?;
    tx.commit().map_err(|e| e.to_string())?;
    status(c)
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configure {
    pub request_id: String,
    pub revision: u64,
    pub settings_revision: u64,
    pub template: Option<String>,
    pub profile_id: String,
    pub root_ids: Vec<String>,
    pub close_behavior: String,
    pub confirmed: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completed {
    pub settings: settings::Snapshot,
    pub profile_id: String,
    pub root_id: Option<String>,
}
pub fn configure(c: &mut Connection, input: Configure) -> Result<Completed> {
    if !input.confirmed {
        return Err("请核对配置并确认保存；此操作不会整理文件".into());
    }
    uuid::Uuid::parse_str(&input.request_id).map_err(|_| "引导请求标识无效")?;
    if input.root_ids.len() > 100 || !matches!(input.close_behavior.as_str(), "tray" | "exit") {
        return Err("目录数量或关闭行为无效".into());
    }
    use sha2::{Digest, Sha256};
    let input_hash = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&input).map_err(|e| e.to_string())?)
    );
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let (mut state, revision) = saved(&tx)?;
    if state.last_request == input.request_id {
        if state.input_hash != input_hash {
            return Err("重复引导请求的配置已变化，请重新载入".into());
        }
        return Ok(Completed {
            settings: settings::get(&tx)?,
            profile_id: state.profile_id,
            root_id: state.root_id,
        });
    }
    if revision != input.revision {
        return Err("引导状态已变化，请重新载入后检查".into());
    }
    let roots = organizer::roots(&tx)?;
    let unique: std::collections::HashSet<_> = input.root_ids.iter().collect();
    if unique.len() != input.root_ids.len()
        || input
            .root_ids
            .iter()
            .any(|id| !roots.iter().any(|r| r.id == *id))
    {
        return Err("所选目录已变化，请重新选择；未保存配置".into());
    }
    let mut values = settings::get(&tx)?.values;
    let profile_id = if let Some(template) = input.template {
        let id = profiles::insert_template(&tx, &template)?;
        let mut profile = organizer::profiles(&tx)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("新方案不存在")?;
        profile.root_ids = input.root_ids.first().cloned().into_iter().collect();
        profile.enabled = true;
        profile.monitor_enabled = false;
        organizer::save_profile(&tx, &profile)?;
        id
    } else {
        if !organizer::profiles(&tx)?
            .iter()
            .any(|p| p.id == input.profile_id && p.enabled)
        {
            return Err("请选择可用方案；引导不会自动启用已有停用方案".into());
        }
        input.profile_id
    };
    values.default_profile_id = profile_id.clone();
    values.close_behavior = input.close_behavior;
    let snapshot = settings::set_in(&tx, values, input.settings_revision)?;
    state.completed = true;
    state.news_seen = true;
    state.last_request = input.request_id;
    state.profile_id = profile_id.clone();
    state.input_hash = input_hash;
    state.root_id = input.root_ids.first().cloned();
    write(&tx, &state, revision)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Completed {
        settings: snapshot,
        profile_id,
        root_id: input.root_ids.first().cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn database() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c
    }
    fn input() -> Configure {
        Configure {
            request_id: uuid::Uuid::new_v4().to_string(),
            revision: 0,
            settings_revision: 0,
            template: Some("office".into()),
            profile_id: "default".into(),
            root_ids: vec![],
            close_behavior: "exit".into(),
            confirmed: true,
        }
    }
    #[test]
    fn fresh_skip_and_reopen_preserve_first_use_state_without_creating_config() {
        let mut c = database();
        assert!(status(&c).unwrap().needs_setup);
        organizer::init(&c).unwrap();
        assert!(status(&c).unwrap().needs_setup);
        dismiss(&mut c, 0).unwrap();
        assert!(!status(&c).unwrap().needs_setup);
        assert!(!status(&c).unwrap().show_upgrade);
        assert_eq!(settings::get(&c).unwrap().revision, 0);
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
    }
    #[test]
    fn upgrade_does_not_reset_preferences_or_request_first_use() {
        let mut c = database();
        let mut values = settings::get(&c).unwrap().values;
        values.close_behavior = "exit".into();
        values.preview_ttl_minutes = 37;
        settings::set(&mut c, values.clone(), 0).unwrap();
        c.execute("DELETE FROM settings WHERE key=?1", [KEY])
            .unwrap();
        init(&c, 10).unwrap();
        let s = status(&c).unwrap();
        assert!(!s.needs_setup && s.show_upgrade);
        dismiss(&mut c, s.revision).unwrap();
        assert_eq!(settings::get(&c).unwrap().values, values);
    }
    #[test]
    fn confirmed_configuration_is_atomic_idempotent_and_keeps_roots_readonly() {
        let mut c = database();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("保留.txt"), b"keep").unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r',?1,'中文样本')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        let mut request = input();
        request.root_ids = vec!["r".into()];
        let result = configure(&mut c, request.clone()).unwrap();
        let profile = organizer::profiles(&c)
            .unwrap()
            .into_iter()
            .find(|p| p.id == result.profile_id)
            .unwrap();
        assert!(profile.enabled);
        assert!(!profile.monitor_enabled);
        assert_eq!(profile.root_ids, vec!["r"]);
        assert_eq!(organizer::roots(&c).unwrap()[0].access, "readOnly");
        assert!(crate::folder_monitor::list(&c).unwrap().is_empty());
        let again = configure(&mut c, request.clone()).unwrap();
        assert_eq!(again.profile_id, result.profile_id);
        assert_eq!(organizer::profiles(&c).unwrap().len(), 2);
        assert_eq!(settings::get(&c).unwrap().revision, 1);
        assert_eq!(std::fs::read(dir.path().join("保留.txt")).unwrap(), b"keep");
        request.close_behavior = "tray".into();
        assert!(configure(&mut c, request).is_err());
    }
    #[test]
    fn stale_settings_missing_roots_and_failed_completion_roll_back_new_templates() {
        let mut c = database();
        let mut request = input();
        request.confirmed = false;
        assert!(configure(&mut c, request.clone()).is_err());
        request.confirmed = true;
        request.root_ids = vec!["missing".into()];
        assert!(configure(&mut c, request.clone()).is_err());
        request.root_ids.clear();
        request.settings_revision = 99;
        assert!(configure(&mut c, request.clone()).is_err());
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
        assert!(organizer::load_rules(&c).unwrap().is_empty());
        request.settings_revision = 0;
        c.execute_batch("CREATE TRIGGER fail_setup BEFORE UPDATE ON settings WHEN NEW.key='onboarding.v1' BEGIN SELECT RAISE(ABORT,'rollback');END;").unwrap();
        assert!(configure(&mut c, request).is_err());
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
        assert_eq!(settings::get(&c).unwrap().revision, 0);
        assert!(status(&c).unwrap().needs_setup);
    }
}
