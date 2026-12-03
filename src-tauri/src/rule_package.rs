use crate::{core, organizer};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
struct Package {
    #[serde(rename = "formatVersion")]
    format_version: u32,
    profile: organizer::Profile,
    rules: Vec<core::Rule>,
}
pub fn export(c: &Connection, id: &str) -> Result<Vec<u8>, String> {
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("方案不存在")?;
    let rules: Vec<_> = organizer::load_rules(c)?
        .into_iter()
        .filter(|r| r.settings.profile_id == id)
        .collect();
    if rules.len() > 500 {
        return Err("方案超过500条规则，请拆分后再导出或备份".into());
    }
    let bytes = serde_json::to_vec_pretty(&Package {
        format_version: 1,
        profile,
        rules,
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("方案超过2MB，请精简后再导出或备份".into());
    }
    Ok(bytes)
}
pub fn import(c: &mut Connection, bytes: &[u8]) -> Result<String, String> {
    import_with_suffix(c, bytes, "（导入）")
}
pub fn import_with_suffix(
    c: &mut Connection,
    bytes: &[u8],
    suffix: &str,
) -> Result<String, String> {
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("规则文件不能超过2MB".into());
    }
    let mut package: Package = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if package.format_version != 1 || package.rules.len() > 500 {
        return Err("不支持的格式或规则超过500条".into());
    }
    package.profile.id = uuid::Uuid::new_v4().to_string();
    while package.profile.name.len() + suffix.len() > 150 {
        package.profile.name.pop();
    }
    package.profile.name.push_str(suffix);
    package.profile.root_ids.clear();
    package.profile.monitor_enabled = false;
    package.profile.enabled = false;
    for rule in &mut package.rules {
        rule.id = uuid::Uuid::new_v4().to_string();
        rule.enabled = false;
        rule.settings.profile_id = package.profile.id.clone();
        rule.settings.source_root_ids.clear();
        rule.settings.target_root_id = None;
        for step in &mut rule.settings.actions {
            step.target_root_id = None;
        }
        core::validate_rule(rule)?;
    }
    let tx = c.transaction().map_err(|e| e.to_string())?;
    organizer::save_profile(&tx, &package.profile)?;
    for rule in package.rules {
        tx.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![
                rule.id,
                serde_json::to_string(&rule).map_err(|e| e.to_string())?
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(package.profile.id)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c
    }
    #[test]
    fn roundtrip_clears_bindings_disables_rules_and_does_not_overwrite() {
        let mut c = db();
        let mut profile = organizer::profiles(&c).unwrap().remove(0);
        profile.name = "长".repeat(50);
        organizer::save_profile(&c, &profile).unwrap();
        let rule = serde_json::json!({"id":"r","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"docs","renameTemplate":"{name}","sourceRootIds":["source"],"targetRootId":"target","actions":[{"action":"copy","targetRootId":"外部目录","targetFolder":"备份"}]});
        c.execute("INSERT INTO rules VALUES('r',?1)", [rule.to_string()])
            .unwrap();
        let bytes = export(&c, "default").unwrap();
        let id = import(&mut c, &bytes).unwrap();
        let profiles = organizer::profiles(&c).unwrap();
        let p = profiles.iter().find(|p| p.id == id).unwrap();
        assert!(!p.monitor_enabled);
        assert!(p.root_ids.is_empty());
        let rules = organizer::load_rules(&c).unwrap();
        assert_eq!(rules.len(), 2);
        assert!(rules[0].enabled);
        assert!(!rules[1].enabled);
        assert_ne!(rules[1].id, "r");
        assert!(rules[1].settings.source_root_ids.is_empty());
        assert!(rules[1].settings.target_root_id.is_none());
        assert!(rules[1].settings.actions[0].target_root_id.is_none());
    }
    #[test]
    fn invalid_import_is_atomic_and_bounded() {
        let mut c = db();
        let good = serde_json::json!({"id":"r","name":"PDF","enabled":true,"priority":1,"condition":{"type":"extension","value":"pdf"},"targetFolder":"docs","renameTemplate":"{name}"});
        let mut bad = good.clone();
        bad["targetFolder"] = serde_json::json!("../escape");
        let profile = organizer::profiles(&c).unwrap().remove(0);
        let data = serde_json::to_vec(
            &serde_json::json!({"formatVersion":1,"profile":profile,"rules":[good,bad]}),
        )
        .unwrap();
        assert!(import(&mut c, &data).is_err());
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
        assert!(organizer::load_rules(&c).unwrap().is_empty());
        assert!(import(&mut c, b"broken").is_err());
        assert!(import(&mut c, &vec![b' '; 2 * 1024 * 1024 + 1]).is_err());
    }
}
