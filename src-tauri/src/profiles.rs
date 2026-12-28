use crate::{core, organizer, rule_package};
use rusqlite::{params, Connection};
use serde::Serialize;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleOrderItem {
    pub id: String,
    pub priority: i32,
}
/// Apply a complete ordering without overwriting rule drafts or other fields.
/// Expected priorities detect concurrent reorder/save/delete operations.
pub fn reorder_rules(
    c: &mut Connection,
    profile_id: &str,
    items: &[RuleOrderItem],
    expected: &[RuleOrderItem],
) -> Result<(), String> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !organizer::profiles(&tx)?.iter().any(|p| p.id == profile_id) {
        return Err("规则方案不存在".into());
    }
    let rules: Vec<_> = organizer::load_rules(&tx)?
        .into_iter()
        .filter(|r| r.settings.profile_id == profile_id)
        .collect();
    if items.len() > 10000 || items.len() != rules.len() || expected.len() != rules.len() {
        return Err("规则列表已变化，请刷新后重试".into());
    }
    let ids: std::collections::HashSet<_> = items.iter().map(|r| &r.id).collect();
    let expected_ranks: std::collections::HashMap<_, _> =
        expected.iter().map(|r| (&r.id, r.priority)).collect();
    let new_ranks: std::collections::HashMap<_, _> =
        items.iter().map(|r| (&r.id, r.priority)).collect();
    let ranks: std::collections::HashSet<_> = items.iter().map(|r| r.priority).collect();
    if ids.len() != items.len()
        || expected_ranks.len() != expected.len()
        || ranks.len() != items.len()
        || !items.windows(2).all(|w| w[0].priority > w[1].priority)
    {
        return Err("排序包含重复或无效项目".into());
    }
    for rule in &rules {
        if !ids.contains(&rule.id) || expected_ranks.get(&rule.id) != Some(&rule.priority) {
            return Err("规则顺序已被修改，请刷新后重试".into());
        }
    }
    for rule in rules {
        let priority = *new_ranks.get(&rule.id).ok_or("规则列表已变化")?;
        tx.execute(
            "UPDATE rules SET payload=json_set(payload,'$.priority',?1) WHERE id=?2",
            params![priority, rule.id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub fn duplicate(c: &mut Connection, id: &str) -> Result<String, String> {
    let mut profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("方案不存在")?;
    let rules = organizer::load_rules(c)?;
    profile.id = uuid::Uuid::new_v4().to_string();
    while profile.name.len() + "（副本）".len() > 150 {
        profile.name.pop();
    }
    profile.name.push_str("（副本）");
    profile.enabled = false;
    profile.monitor_enabled = false;
    profile.root_ids.clear();
    let tx = c.transaction().map_err(|e| e.to_string())?;
    organizer::save_profile(&tx, &profile)?;
    for mut rule in rules.into_iter().filter(|r| r.settings.profile_id == id) {
        rule.id = uuid::Uuid::new_v4().to_string();
        rule.settings.profile_id = profile.id.clone();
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
    Ok(profile.id)
}
/// Convert a legacy/shared scheme to a dedicated folder scheme without
/// modifying the original. Only rules that actually applied to this folder
/// are inherited; explicit target paths keep their existing meaning.
pub fn make_dedicated(
    c: &mut Connection,
    root_id: &str,
    source_id: &str,
    name: &str,
) -> Result<String, String> {
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let profiles = organizer::profiles(&tx)?;
    if let Some(existing) = profiles.iter().find(|p| p.root_ids == [root_id]) {
        let id = existing.id.clone();
        crate::folder_monitor::rebind_dedicated(&tx, root_id, &id)?;
        tx.commit().map_err(|e| e.to_string())?;
        return Ok(id);
    }
    let source = profiles
        .iter()
        .find(|p| p.id == source_id)
        .ok_or("原方案不存在")?;
    if !source.root_ids.is_empty() && !source.root_ids.iter().any(|id| id == root_id) {
        return Err("原方案不适用于当前目录，请使用复制规则".into());
    }
    let mut profile = source.clone();
    profile.id = uuid::Uuid::new_v4().to_string();
    profile.name = name.into();
    profile.root_ids = vec![root_id.into()];
    profile.monitor_enabled = false;
    organizer::save_profile(&tx, &profile)?;
    for mut rule in organizer::load_rules(&tx)?.into_iter().filter(|r| {
        r.settings.profile_id == source_id
            && (r.settings.source_root_ids.is_empty()
                || r.settings.source_root_ids.iter().any(|id| id == root_id))
    }) {
        rule.id = uuid::Uuid::new_v4().to_string();
        rule.settings.profile_id = profile.id.clone();
        rule.settings.source_root_ids.clear();
        organizer::validate_rule_scope(&tx, &rule)?;
        tx.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![
                rule.id,
                serde_json::to_string(&rule).map_err(|e| e.to_string())?
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    crate::folder_monitor::rebind_dedicated(&tx, root_id, &profile.id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(profile.id)
}

/// Copy portable rules only. External target and source directory references
/// are deliberately reset to the receiving folder; the original is untouched.
pub fn copy_folder_rules(
    c: &mut Connection,
    source_id: &str,
    target_id: &str,
    root_id: &str,
) -> Result<usize, String> {
    if source_id == target_id {
        return Err("不能将规则复制到原方案".into());
    }
    let profiles = organizer::profiles(c)?;
    if !profiles.iter().any(|p| p.id == source_id) {
        return Err("来源方案不存在".into());
    }
    if !profiles
        .iter()
        .any(|p| p.id == target_id && p.root_ids == [root_id])
    {
        return Err("目标必须为当前目录的独立方案".into());
    }
    let mut rules = organizer::load_rules(c)?
        .into_iter()
        .filter(|r| r.settings.profile_id == source_id)
        .collect::<Vec<_>>();
    rules.sort_by_key(|r| std::cmp::Reverse(r.priority));
    for rule in &mut rules {
        rule.id = uuid::Uuid::new_v4().to_string();
        rule.settings.profile_id = target_id.into();
        rule.settings.source_root_ids.clear();
        rule.settings.target_root_id = None;
        for step in &mut rule.settings.actions {
            step.target_root_id = None;
        }
    }
    append_unique_rules(c, target_id, rules)
}

fn rule_signature(rule: &core::Rule) -> Result<serde_json::Value, String> {
    let mut value = serde_json::to_value(rule).map_err(|e| e.to_string())?;
    if let Some(object) = value.as_object_mut() {
        object.remove("id");
        object.remove("priority");
    }
    Ok(value)
}

fn append_unique_rules(
    c: &mut Connection,
    target: &str,
    rules: Vec<core::Rule>,
) -> Result<usize, String> {
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let existing: Vec<_> = organizer::load_rules(&tx)?
        .into_iter()
        .filter(|r| r.settings.profile_id == target)
        .collect();
    let mut signatures = existing
        .iter()
        .map(rule_signature)
        .collect::<Result<Vec<_>, _>>()?;
    let catch_all = existing
        .iter()
        .filter(|r| matches!(r.condition, core::Condition::Always))
        .map(|r| r.priority)
        .max();
    let specific = existing
        .iter()
        .filter(|r| !matches!(r.condition, core::Condition::Always))
        .map(|r| r.priority)
        .min();
    let mut tail = existing.iter().map(|r| r.priority).min();
    let mut rules = rules;
    // Stable sort: keep incoming specific rules ahead of any fallback rule.
    rules.sort_by_key(|r| {
        (
            matches!(r.condition, core::Condition::Always),
            std::cmp::Reverse(r.priority),
        )
    });
    let mut count = 0usize;
    for mut rule in rules {
        let signature = rule_signature(&rule)?;
        if signatures.contains(&signature) {
            continue;
        }
        if !existing.is_empty() {
            rule.priority = if matches!(rule.condition, core::Condition::Always) {
                tail.unwrap_or(rule.priority)
                    .checked_sub(1)
                    .ok_or("规则优先级已达下限，请先调整顺序")?
            } else {
                match (specific, catch_all) {
                    (Some(s), Some(f)) if s <= f => {
                        return Err("请先将总是匹配规则移至具体规则之后，再导入规则".into())
                    }
                    (Some(s), _) => s,
                    (None, Some(f)) => {
                        f.checked_add(1).ok_or("规则优先级已达上限，请先调整顺序")?
                    }
                    _ => rule.priority,
                }
            };
        }
        tail = Some(tail.map_or(rule.priority, |p| p.min(rule.priority)));
        organizer::validate_rule_scope(&tx, &rule)?;
        tx.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![
                rule.id,
                serde_json::to_string(&rule).map_err(|e| e.to_string())?
            ],
        )
        .map_err(|e| e.to_string())?;
        signatures.push(signature);
        count += 1;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(count)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    pub name: String,
    pub created_at: u64,
}
pub fn backup(c: &Connection, id: &str) -> Result<String, String> {
    let bytes = rule_package::export(c, id)?;
    let name = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("方案不存在")?
        .name;
    let id = uuid::Uuid::new_v4().to_string();
    c.execute(
        "INSERT INTO profile_backups VALUES(?1,?2,?3,?4)",
        params![id, name, core::now(), bytes],
    )
    .map_err(|e| e.to_string())?;
    Ok(id)
}
pub fn backups(c: &Connection) -> Result<Vec<Backup>, String> {
    Ok(backups_page(c, 0)?.items)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPage {
    pub items: Vec<Backup>,
    pub total: u64,
    pub offset: u64,
}
pub fn backups_page(c: &Connection, offset: u64) -> Result<BackupPage, String> {
    let total: u64 = c
        .query_row("SELECT COUNT(*) FROM profile_backups", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let offset = offset.min(total.saturating_sub(1) / 50 * 50);
    let mut q=c.prepare("SELECT id,name,created FROM profile_backups ORDER BY created DESC,rowid DESC LIMIT 50 OFFSET ?1").map_err(|e|e.to_string())?;
    let result = q
        .query_map([offset], |r| {
            Ok(Backup {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string());
    Ok(BackupPage {
        items: result?,
        total,
        offset,
    })
}
pub fn restore(c: &mut Connection, id: &str) -> Result<String, String> {
    let bytes: Vec<u8> = c
        .query_row(
            "SELECT payload FROM profile_backups WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(|_| "备份不存在")?;
    rule_package::import_with_suffix(c, &bytes, "（恢复）")
}
pub fn delete(c: &mut Connection, id: &str, confirmed: bool) -> Result<(), String> {
    if id == "default" {
        return Err("默认方案不能删除".into());
    }
    if !confirmed {
        return Err("请明确确认删除方案及其规则".into());
    }
    backup(c, id)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    for r in organizer::load_rules(&tx)?
        .into_iter()
        .filter(|r| r.settings.profile_id == id)
    {
        tx.execute("DELETE FROM rules WHERE id=?1", [r.id])
            .map_err(|e| e.to_string())?;
    }
    tx.execute("UPDATE batches SET status='discarded',payload=CASE WHEN json_valid(payload) THEN json_set(payload,'$.status','discarded') ELSE payload END WHERE status='preview' AND json_valid(payload) AND json_extract(payload,'$.profileId')=?1",[id]).map_err(|e|e.to_string())?;
    organizer::prune_all_inactive_preview_operations(&tx);
    tx.execute("UPDATE folder_monitors SET payload=json_set(payload,'$.state','stopped','$.automatic',json('false')) WHERE json_valid(payload) AND json_extract(payload,'$.profileId')=?1",[id]).map_err(|e|e.to_string())?;
    if tx
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='settings'",
            [],
            |_| Ok(()),
        )
        .is_ok()
    {
        tx.execute("UPDATE settings SET value=json_set(value,'$.defaultProfileId','default'),revision=revision+1 WHERE key='global.v1' AND json_valid(value) AND json_extract(value,'$.defaultProfileId')=?1",[id]).map_err(|e|e.to_string())?;
    }
    for table in ["queue", "monitor_state"] {
        tx.execute(&format!("DELETE FROM {table} WHERE profile_id=?1"), [id])
            .map_err(|e| e.to_string())?;
    }
    tx.execute("DELETE FROM profiles WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}
#[derive(Serialize)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}
pub fn templates() -> Vec<Template> {
    vec![
        Template {
            id: "downloads",
            name: "下载目录整理",
            description: "图片、文档、安装包、压缩包与影音自动分类",
        },
        Template {
            id: "photos",
            name: "照片整理",
            description:
                "优先按拍摄年月分类（支持 JPEG/HEIC/TIFF/PNG EXIF，无 EXIF 时自动按修改年月归档）",
        },
        Template {
            id: "office",
            name: "办公文件整理",
            description: "Word/WPS、Excel、PPT 与 PDF/OFD 分别归档",
        },
        Template {
            id: "archive",
            name: "归档与备份",
            description: "30天未修改的文档归档并复制备份；不含压缩",
        },
        Template {
            id: "wechat",
            name: "微信 / QQ 文件按月归档",
            description: "图片、文档、视频、压缩包按年月分类，其余文件走兜底归档",
        },
        Template {
            id: "invoices",
            name: "发票、合同与报销汇总",
            description: "按文件名关键词将发票、合同、报销单分别归档到对应年月目录",
        },
    ]
}
pub fn from_template(c: &mut Connection, id: &str) -> Result<String, String> {
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let result = insert_template(&tx, id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}
pub fn import_template_rules(
    c: &mut Connection,
    template_id: &str,
    target_profile_id: &str,
) -> Result<usize, String> {
    let exists: bool = c
        .query_row(
            "SELECT 1 FROM profiles WHERE id=?1",
            [target_profile_id],
            |_| Ok(true),
        )
        .unwrap_or(false);
    if !exists {
        return Err("目标规则方案不存在".into());
    }
    let rules = build_template_rules(template_id, target_profile_id)?;
    append_unique_rules(c, target_profile_id, rules)
}
pub(crate) fn insert_template(c: &Connection, id: &str) -> Result<String, String> {
    let template = templates()
        .into_iter()
        .find(|t| t.id == id)
        .ok_or("模板不存在")?;
    let profile = organizer::Profile {
        id: uuid::Uuid::new_v4().to_string(),
        name: template.name.into(),
        enabled: false,
        root_ids: vec![],
        monitor_enabled: false,
        interval_seconds: 60,
    };
    let rules = build_template_rules(id, &profile.id)?;
    organizer::save_profile(c, &profile)?;
    for rule in rules {
        c.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![
                rule.id,
                serde_json::to_string(&rule).map_err(|e| e.to_string())?
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(profile.id)
}
fn build_template_rules(id: &str, target_profile_id: &str) -> Result<Vec<core::Rule>, String> {
    if !templates().iter().any(|t| t.id == id) {
        return Err("模板不存在".into());
    }
    let specifications: Vec<(&str, serde_json::Value, &str)> = match id {
        "downloads" => vec![
            (
                "图片分类",
                serde_json::json!({"type":"fileType","value":"image"}),
                "图片",
            ),
            (
                "文档分类",
                serde_json::json!({"type":"fileType","value":"document"}),
                "文档",
            ),
            (
                "安装包与镜像",
                serde_json::json!({"type":"extensions","values":["exe","msi","msix","dmg","iso"]}),
                "安装包",
            ),
            (
                "压缩包分类",
                serde_json::json!({"type":"fileType","value":"archive"}),
                "压缩包",
            ),
            (
                "影音媒体",
                serde_json::json!({"type":"any","conditions":[{"type":"fileType","value":"video"},{"type":"fileType","value":"audio"}]}),
                "影音媒体",
            ),
        ],
        "photos" => vec![(
            "照片按年月分类",
            serde_json::json!({"type":"fileType","value":"image"}),
            "照片/{photo_year}/{photo_month}",
        )],
        "office" => vec![
            (
                "Word / WPS 文档",
                serde_json::json!({"type":"extensions","values":["doc","docx","wps"]}),
                "办公/Word",
            ),
            (
                "Excel 表格",
                serde_json::json!({"type":"extensions","values":["xls","xlsx","csv","et"]}),
                "办公/Excel",
            ),
            (
                "PPT 演示",
                serde_json::json!({"type":"extensions","values":["ppt","pptx","dps"]}),
                "办公/PPT",
            ),
            (
                "PDF / OFD 文档",
                serde_json::json!({"type":"extensions","values":["pdf","ofd"]}),
                "办公/PDF",
            ),
        ],
        "wechat" => vec![
            (
                "图片按月归档",
                serde_json::json!({"type":"fileType","value":"image"}),
                "图片/{year}/{month}",
            ),
            (
                "文档按月归档",
                serde_json::json!({"type":"fileType","value":"document"}),
                "文档/{year}/{month}",
            ),
            (
                "视频按月归档",
                serde_json::json!({"type":"fileType","value":"video"}),
                "视频/{year}/{month}",
            ),
            (
                "压缩包按月归档",
                serde_json::json!({"type":"fileType","value":"archive"}),
                "压缩包/{year}/{month}",
            ),
            (
                "其余文件兜底归档",
                serde_json::json!({"type":"always"}),
                "其他/{year}/{month}",
            ),
        ],
        "invoices" => vec![
            (
                "电子发票归档",
                serde_json::json!({"type":"any","conditions":[{"type":"nameContains","value":"发票"},{"type":"nameContains","value":"invoice"},{"type":"all","conditions":[{"type":"extensions","values":["pdf","ofd","docx"]},{"type":"contentContains","value":"发票"}]}]}),
                "财务/发票/{year}/{month}",
            ),
            (
                "合同协议归档",
                serde_json::json!({"type":"any","conditions":[{"type":"nameContains","value":"合同"},{"type":"nameContains","value":"协议"}]}),
                "财务/合同/{year}",
            ),
            (
                "报销与收据归档",
                serde_json::json!({"type":"any","conditions":[{"type":"nameContains","value":"报销"},{"type":"nameContains","value":"收据"}]}),
                "财务/报销/{year}/{month}",
            ),
        ],
        _ => vec![(
            "旧文档归档与备份",
            serde_json::json!({"type":"all","conditions":[{"type":"fileType","value":"document"},{"type":"olderThanDays","value":30}]}),
            "归档/{year}",
        )],
    };
    let mut out = Vec::with_capacity(specifications.len());
    for (idx, (name, condition, folder)) in specifications.into_iter().enumerate() {
        // Backend sorts rules by priority descending (higher number wins first);
        // catch-all ("always") gets the lowest priority (1) so specific rules always match first.
        let priority = if condition["type"] == "always" {
            1
        } else {
            200 - (idx as i32) * 10
        };
        let subfolder_mode = if id == "downloads" {
            "topLevelOnly"
        } else {
            "recursiveFiles"
        };
        let mut value = serde_json::json!({"id":uuid::Uuid::new_v4().to_string(),"name":name,"enabled":true,"priority":priority,"condition":condition,"profileId":target_profile_id,"action":"move","targetFolder":folder,"renameTemplate":"{name}","conflict":"skip","subfolderMode":subfolder_mode});
        if id == "archive" {
            value["actions"] = serde_json::json!([{"action":"move","targetFolder":folder},{"action":"copy","targetFolder":"备份/{year}/{month}"}]);
            value["name"] = serde_json::json!("旧文档归档并备份");
            value["condition"] = serde_json::json!({"type":"all","conditions":[value["condition"].clone(),{"type":"not","condition":{"type":"any","conditions":[{"type":"subdirectory","value":"归档"},{"type":"subdirectory","value":"备份"}]}}]});
        }
        let rule: core::Rule = serde_json::from_value(value).map_err(|e| e.to_string())?;
        core::validate_rule(&rule)?;
        out.push(rule);
    }
    Ok(out)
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
    fn order(c: &Connection, profile_id: &str) -> Vec<RuleOrderItem> {
        let mut rules: Vec<_> = organizer::load_rules(c)
            .unwrap()
            .into_iter()
            .filter(|r| r.settings.profile_id == profile_id)
            .collect();
        rules.sort_by_key(|r| std::cmp::Reverse(r.priority));
        rules
            .into_iter()
            .map(|r| RuleOrderItem {
                id: r.id,
                priority: r.priority,
            })
            .collect()
    }
    fn payloads(c: &Connection) -> Vec<(String, String)> {
        c.prepare("SELECT id,payload FROM rules ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    #[test]
    fn reorder_is_profile_scoped_and_only_changes_priority() {
        let mut c = db();
        let id = from_template(&mut c, "downloads").unwrap();
        from_template(&mut c, "office").unwrap();
        c.execute(
            "UPDATE rules SET payload=json_set(payload,'$.futureField','保留扩展数据')",
            [],
        )
        .unwrap();
        let before = payloads(&c);
        let expected = order(&c, &id);
        let mut items = expected.clone();
        items.reverse();
        for (i, r) in items.iter_mut().enumerate() {
            r.priority = 100 - i as i32 * 10;
        }
        reorder_rules(&mut c, &id, &items, &expected).unwrap();
        assert_eq!(
            order(&c, &id).iter().map(|r| &r.id).collect::<Vec<_>>(),
            items.iter().map(|r| &r.id).collect::<Vec<_>>()
        );
        for ((id, old), (_, new)) in before.iter().zip(payloads(&c)) {
            let mut old: serde_json::Value = serde_json::from_str(old).unwrap();
            let new: serde_json::Value = serde_json::from_str(&new).unwrap();
            if let Some(r) = items.iter().find(|r| &r.id == id) {
                old["priority"] = serde_json::json!(r.priority);
            }
            assert_eq!(old, new);
        }
    }
    #[test]
    fn reorder_rejects_stale_incomplete_duplicate_and_foreign_lists() {
        let mut c = db();
        let id = from_template(&mut c, "downloads").unwrap();
        let other = from_template(&mut c, "office").unwrap();
        let expected = order(&c, &id);
        let before = payloads(&c);
        let mut items = expected.clone();
        items[0].priority += 1;
        let mut stale = expected.clone();
        stale[0].priority -= 1;
        assert!(reorder_rules(&mut c, &id, &items, &stale).is_err());
        assert!(reorder_rules(&mut c, &id, &items[1..], &expected).is_err());
        let mut duplicate = items.clone();
        duplicate[1].id = duplicate[0].id.clone();
        assert!(reorder_rules(&mut c, &id, &duplicate, &expected).is_err());
        let mut foreign = items.clone();
        foreign[0].id = order(&c, &other)[0].id.clone();
        assert!(reorder_rules(&mut c, &id, &foreign, &expected).is_err());
        let mut invalid = items.clone();
        invalid[1].priority = invalid[0].priority;
        assert!(reorder_rules(&mut c, &id, &invalid, &expected).is_err());
        items.reverse();
        assert!(reorder_rules(&mut c, &id, &items, &expected).is_err());
        assert!(reorder_rules(&mut c, "missing", &[], &[]).is_err());
        assert_eq!(before, payloads(&c));
    }
    #[test]
    fn reorder_rolls_back_every_update_when_database_write_fails() {
        let mut c = db();
        let id = from_template(&mut c, "downloads").unwrap();
        let before = payloads(&c);
        let expected = order(&c, &id);
        let mut items = expected.clone();
        items.reverse();
        for (i, r) in items.iter_mut().enumerate() {
            r.priority = 500 - i as i32 * 10;
        }
        c.execute_batch("CREATE TEMP TABLE reorder_writes(n INTEGER);INSERT INTO reorder_writes VALUES(0);CREATE TEMP TRIGGER reject_second_update BEFORE UPDATE ON rules BEGIN UPDATE reorder_writes SET n=n+1;SELECT CASE WHEN (SELECT n FROM reorder_writes)>1 THEN RAISE(ABORT,'owned injected failure') END;END;").unwrap();
        assert!(reorder_rules(&mut c, &id, &items, &expected).is_err());
        assert_eq!(before, payloads(&c));
        assert_eq!(
            c.query_row("SELECT n FROM reorder_writes", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn templates_duplicate_delete_and_backup_restore_are_isolated() {
        let mut c = db();
        let id = from_template(&mut c, "downloads").unwrap();
        let source = organizer::profiles(&c)
            .unwrap()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap();
        assert!(!source.enabled);
        assert_eq!(organizer::load_rules(&c).unwrap().len(), 5);
        let copy = duplicate(&mut c, &id).unwrap();
        let rules = organizer::load_rules(&c).unwrap();
        assert_eq!(rules.len(), 10);
        assert_eq!(
            rules
                .iter()
                .filter(|r| r.settings.profile_id == copy)
                .count(),
            5
        );
        assert!(delete(&mut c, &id, false).is_err());
        delete(&mut c, &id, true).unwrap();
        assert_eq!(organizer::load_rules(&c).unwrap().len(), 5);
        let backups = backups(&c).unwrap();
        assert_eq!(backups.len(), 1);
        let restored = restore(&mut c, &backups[0].id).unwrap();
        let profile = organizer::profiles(&c)
            .unwrap()
            .into_iter()
            .find(|p| p.id == restored)
            .unwrap();
        assert!(!profile.enabled);
        assert!(profile.root_ids.is_empty());
        assert!(organizer::load_rules(&c)
            .unwrap()
            .iter()
            .filter(|r| r.settings.profile_id == restored)
            .all(|r| !r.enabled));
        assert!(delete(&mut c, "default", true).is_err());
    }
    #[test]
    fn all_templates_validate_and_shared_chains_drop_directory_ids() {
        let mut c = db();
        for template in templates() {
            let id = from_template(&mut c, template.id).unwrap();
            for r in organizer::load_rules(&c)
                .unwrap()
                .iter()
                .filter(|r| r.settings.profile_id == id)
            {
                organizer::validate_rule_scope(&c, r).unwrap();
            }
            let data = rule_package::export(&c, &id).unwrap();
            let restored = rule_package::import(&mut c, &data).unwrap();
            assert!(
                !organizer::profiles(&c)
                    .unwrap()
                    .into_iter()
                    .find(|p| p.id == restored)
                    .unwrap()
                    .enabled
            );
        }
    }
    #[test]
    fn dedicated_profile_is_idempotent_and_portable_copy_resets_bindings() {
        let mut c = db();
        for id in ["a", "b"] {
            c.execute("INSERT INTO roots(id,path,name) VALUES(?1,?1,?1)", [id])
                .unwrap();
        }
        let source = from_template(&mut c, "archive").unwrap();
        let a = make_dedicated(&mut c, "a", &source, "目录A").unwrap();
        assert_eq!(make_dedicated(&mut c, "a", &source, "重复").unwrap(), a);
        let b = make_dedicated(&mut c, "b", "default", "目录B").unwrap();
        let mut rule = organizer::load_rules(&c)
            .unwrap()
            .into_iter()
            .find(|r| r.settings.profile_id == a)
            .unwrap();
        rule.settings.source_root_ids = vec!["a".into()];
        rule.settings.actions[0].target_root_id = Some("a".into());
        c.execute(
            "UPDATE rules SET payload=?1 WHERE id=?2",
            params![serde_json::to_string(&rule).unwrap(), rule.id],
        )
        .unwrap();
        assert_eq!(copy_folder_rules(&mut c, &a, &b, "b").unwrap(), 1);
        assert_eq!(copy_folder_rules(&mut c, &a, &b, "b").unwrap(), 0);
        let copied = organizer::load_rules(&c)
            .unwrap()
            .into_iter()
            .find(|r| r.settings.profile_id == b)
            .unwrap();
        assert!(copied.settings.source_root_ids.is_empty());
        assert!(copied
            .settings
            .actions
            .iter()
            .all(|s| s.target_root_id.is_none()));
        assert_ne!(copied.id, rule.id);
    }
    #[test]
    fn import_template_rules_appends_to_target_profile_without_creating_extra_profile() {
        let mut c = db();
        let before_profiles = organizer::profiles(&c).unwrap().len();
        let count = import_template_rules(&mut c, "wechat", "default").unwrap();
        assert_eq!(count, 5);
        assert_eq!(organizer::profiles(&c).unwrap().len(), before_profiles);
        let default_rules: Vec<_> = organizer::load_rules(&c)
            .unwrap()
            .into_iter()
            .filter(|r| r.settings.profile_id == "default")
            .collect();
        assert_eq!(default_rules.len(), 5);
        assert_eq!(
            import_template_rules(&mut c, "wechat", "default").unwrap(),
            0
        );
        assert_eq!(organizer::load_rules(&c).unwrap().len(), 5);
        assert!(import_template_rules(&mut c, "wechat", "missing-id").is_err());
    }
    #[test]
    fn import_specific_rules_keeps_existing_fallback_last() {
        let mut c = db();
        let fallback: core::Rule = serde_json::from_value(serde_json::json!({"id":"fallback","name":"其他文件","enabled":true,"priority":1,"condition":{"type":"always"},"targetFolder":"其他","renameTemplate":"{name}"})).unwrap();
        c.execute(
            "INSERT INTO rules VALUES(?1,?2)",
            params![fallback.id, serde_json::to_string(&fallback).unwrap()],
        )
        .unwrap();
        assert_eq!(
            import_template_rules(&mut c, "downloads", "default").unwrap(),
            5
        );
        assert!(organizer::load_rules(&c)
            .unwrap()
            .iter()
            .filter(|r| r.id != "fallback")
            .all(|r| r.priority > fallback.priority));
    }
}
