use crate::{advanced, core, freshness, organizer, secure};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::atomic::AtomicBool,
};

#[derive(Clone, Serialize)]
pub struct Row {
    pub operation: organizer::Operation,
    pub explanation: advanced::Explanation,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub test_id: String,
    pub scanned_at: u64,
    pub skipped: u64,
    pub matched: u64,
    pub total: u64,
    pub offset: u64,
    pub rows: Vec<Row>,
}
pub struct Session {
    id: String,
    created: std::time::Instant,
    context: String,
    root_identity: String,
    scanned_at: u64,
    skipped: u64,
    matched: u64,
    rows: Vec<Row>,
}
#[derive(Default)]
pub struct Sessions(VecDeque<Session>);
impl Sessions {
    pub fn insert(&mut self, session: Session) -> String {
        self.0.retain(|s| s.created.elapsed().as_secs() < 900);
        while self.0.len() >= 4
            || self.0.iter().map(|s| s.rows.len()).sum::<usize>() + session.rows.len() > 200_000
        {
            self.0.pop_front();
        }
        let id = session.id.clone();
        self.0.push_back(session);
        id
    }
    pub fn page(
        &mut self,
        c: &Connection,
        root_id: &str,
        rule: &core::Rule,
        id: &str,
        offset: u64,
        filter: &str,
    ) -> Result<Page, String> {
        self.0.retain(|s| s.created.elapsed().as_secs() < 900);
        let session = self
            .0
            .iter()
            .find(|s| s.id == id)
            .ok_or("试算结果已过期或已释放，请重新试算")?;
        let (context, identity) = context(c, root_id, rule)?;
        if session.context != context || session.root_identity != identity {
            return Err("规则、方案或目录权限已变化，请重新试算".into());
        }
        if !["all", "matched", "unmatched"].contains(&filter) || offset > 200_000 {
            return Err("试算筛选或页码无效".into());
        }
        let filtered = session.rows.iter().filter(|r| {
            filter == "all" || (filter == "matched") == (r.operation.state != "unmatched")
        });
        Ok(Page {
            test_id: session.id.clone(),
            scanned_at: session.scanned_at,
            skipped: session.skipped,
            matched: session.matched,
            total: filtered.clone().count() as u64,
            offset,
            rows: filtered.skip(offset as usize).take(100).cloned().collect(),
        })
    }
}
fn context(c: &Connection, root_id: &str, rule: &core::Rule) -> Result<(String, String), String> {
    organizer::validate_rule_scope(c, rule)?;
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权或已撤销授权")?;
    let guard = secure::pin_root(Path::new(&root.path))?;
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == rule.settings.profile_id)
        .ok_or("方案不存在")?;
    let value = serde_json::to_string(&(
        root_id,
        rule,
        roots,
        profile,
        crate::settings::get(c)?.revision,
    ))
    .map_err(|e| e.to_string())?;
    Ok((value, guard.fingerprint.id))
}
pub fn start(
    c: &Connection,
    root_id: &str,
    rule: &core::Rule,
    cancel: &AtomicBool,
) -> Result<Session, String> {
    let (context, root_identity) = context(c, root_id, rule)?;
    let mut scan = freshness::full_scan(c, root_id, cancel)?;
    freshness::complete(&scan)?;
    let (current_context, current_identity) = self::context(c, root_id, rule)?;
    if current_context != context || current_identity != root_identity {
        return Err("刷新期间规则、方案或目录权限已变化，请重新试算".into());
    }
    let mut rule = rule.clone();
    rule.enabled = true;
    if let Some(root) = organizer::roots(c)?.into_iter().find(|r| r.id == root_id) {
        if let Ok(guard) = secure::pin_root(Path::new(&root.path)) {
            crate::smart_meta::enrich_entries_for_rules(
                &guard.path,
                &mut scan.entries,
                std::slice::from_ref(&rule),
            );
        }
    }
    let mut profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == rule.settings.profile_id)
        .ok_or("方案不存在")?;
    profile.enabled = true;
    let ops = organizer::build_operations(c, &scan, &profile, Some(vec![rule.clone()]))?;
    let matched = ops
        .iter()
        .filter(|o| o.state != "unmatched")
        .map(|o| o.chain_id.clone().unwrap_or(o.id.clone()))
        .collect::<HashSet<_>>()
        .len() as u64;
    let entries = scan
        .entries
        .iter()
        .map(|e| (&e.path, e))
        .collect::<std::collections::HashMap<_, _>>();
    let rows = ops
        .into_iter()
        .map(|mut op| {
            let explanation = advanced::explain(
                &rule.condition,
                entries[if op.original_source.is_empty() {
                    &op.source
                } else {
                    &op.original_source
                }],
            );
            if op.state == "unmatched" {
                if explanation.matched {
                    let excluded_by_rule = !rule.settings.source_root_ids.is_empty()
                        && !rule
                            .settings
                            .source_root_ids
                            .iter()
                            .any(|id| id == root_id);
                    let excluded_by_profile = !profile.root_ids.is_empty()
                        && !profile.root_ids.iter().any(|id| id == root_id);
                    op.reasons.push(if excluded_by_rule {
                        "条件已满足，但当前试算目录不在本规则的适用源目录范围内".into()
                    } else if excluded_by_profile {
                        "条件已满足，但当前试算目录不在所属方案的适用目录范围内".into()
                    } else {
                        "条件已满足，但未在当前来源范围内生效".into()
                    });
                } else {
                    op.reasons.push("未满足规则匹配条件".into());
                }
            }
            Row {
                operation: op,
                explanation,
            }
        })
        .collect();
    Ok(Session {
        id: uuid::Uuid::new_v4().to_string(),
        created: std::time::Instant::now(),
        context,
        root_identity,
        scanned_at: scan.timestamp,
        skipped: scan.skipped,
        matched,
        rows,
    })
}

pub fn sample_files(c: &Connection, root_id: &str, limit: usize) -> Result<Vec<String>, String> {
    let cap = limit.clamp(1, 60);
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权或已撤销授权")?;
    let latest_payload: Option<String> = c
        .query_row(
            "SELECT payload FROM scans WHERE root_id=?1 ORDER BY timestamp DESC,rowid DESC LIMIT 1",
            [root_id],
            |r| r.get(0),
        )
        .ok();
    if let Some(payload) = latest_payload {
        if let Ok(scan) = crate::compact_json::decode::<core::Scan>(&payload) {
            let mut files: Vec<String> = scan
                .entries
                .into_iter()
                .filter(|e| !e.directory && !e.path.is_empty())
                .take(cap)
                .map(|e| e.path)
                .collect();
            if !files.is_empty() {
                files.sort();
                return Ok(files);
            }
        }
    }
    let guard = secure::pin_root(Path::new(&root.path))?;
    let mut out = Vec::new();
    let entries = std::fs::read_dir(&guard.path).map_err(|e| e.to_string())?;
    for item in entries.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(item.path()) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            let attrs = meta.file_attributes();
            if (attrs & 0x400) != 0 || core::is_unhydrated_cloud_placeholder(attrs) {
                continue;
            }
        }
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with("~$") {
            continue;
        }
        out.push(name);
        if out.len() >= cap {
            break;
        }
    }
    out.sort();
    Ok(out)
}

pub fn inspect_sample(
    c: &Connection,
    root_id: &str,
    relative_path: &str,
    rule: &core::Rule,
) -> Result<advanced::Explanation, String> {
    core::validate_condition(&rule.condition, 0)?;
    let norm = relative_path.trim().replace('\\', "/");
    if norm.is_empty()
        || norm.starts_with('/')
        || norm
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains(':'))
    {
        return Err("样本路径无效".into());
    }
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权或已撤销授权")?;
    let guard = secure::pin_root(Path::new(&root.path))?;
    let mut full = guard.path.clone();
    for seg in norm.split('/') {
        full.push(seg);
    }
    let cancel = AtomicBool::new(false);
    let mut scan = core::scan_selected(&guard.path, root_id.into(), &[full], &cancel)?;
    let Some(mut entry) = scan.entries.drain(..).find(|e| !e.directory) else {
        return Err("所选样本文件不存在、已移除或属于跳过项".into());
    };
    let mut effective_rule = rule.clone();
    effective_rule.enabled = true;
    crate::smart_meta::enrich_entries_for_rules(
        &guard.path,
        std::slice::from_mut(&mut entry),
        std::slice::from_ref(&effective_rule),
    );
    Ok(advanced::explain(&effective_rule.condition, &entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer;

    #[test]
    fn sample_files_and_live_inspect_report_nested_outcomes_and_hints() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("合同_2026.pdf"), b"pdf-bytes").unwrap();
        std::fs::write(dir.path().join("photo.jpg"), b"jpg-bytes").unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        let root_path = core::authorized(dir.path()).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r1',?1,'测试')",
            [root_path.to_string_lossy().as_ref()],
        )
        .unwrap();

        let samples = sample_files(&c, "r1", 10).unwrap();
        assert_eq!(samples.len(), 2);

        let rule: core::Rule = serde_json::from_value(serde_json::json!({
            "id": "rule1",
            "name": "嵌套测试",
            "enabled": true,
            "priority": 100,
            "condition": {
                "type": "all",
                "conditions": [
                    { "type": "extension", "value": "pdf" },
                    { "type": "any", "conditions": [
                        { "type": "nameContains", "value": "发票" },
                        { "type": "nameContains", "value": "合同" }
                    ]}
                ]
            },
            "targetFolder": "财务",
            "renameTemplate": "{stem}.{ext}"
        }))
        .unwrap();

        let hit = inspect_sample(&c, "r1", "合同_2026.pdf", &rule).unwrap();
        assert!(hit.matched);
        assert_eq!(hit.outcome, "matched");
        assert_eq!(hit.children.len(), 2);
        assert_eq!(hit.children[0].outcome, "matched");
        assert_eq!(hit.children[0].hint, ".pdf");
        assert_eq!(hit.children[1].outcome, "matched");
        assert_eq!(hit.children[1].children[0].outcome, "unmatched");
        assert_eq!(hit.children[1].children[1].outcome, "matched");

        let miss = inspect_sample(&c, "r1", "photo.jpg", &rule).unwrap();
        assert!(!miss.matched);
        assert_eq!(miss.outcome, "unmatched");
        assert_eq!(miss.children[0].hint, ".jpg");

        // Reject path traversal
        assert!(inspect_sample(&c, "r1", "../outside.pdf", &rule).is_err());
    }

    #[test]
    fn draft_test_distinguishes_condition_matched_but_out_of_root_scope() {
        let dir1 = tempfile::tempdir().unwrap();
        let dir2 = tempfile::tempdir().unwrap();
        std::fs::write(dir1.path().join("report.pdf"), b"pdf-bytes").unwrap();
        std::fs::write(dir1.path().join("note.txt"), b"txt-bytes").unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        let p1 = core::authorized(dir1.path()).unwrap();
        let p2 = core::authorized(dir2.path()).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r1',?1,'输入')",
            [p1.to_string_lossy().as_ref()],
        )
        .unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r2',?1,'输入')",
            [p2.to_string_lossy().as_ref()],
        )
        .unwrap();
        let rule: core::Rule = serde_json::from_value(serde_json::json!({
            "id": "rule-scope",
            "name": "仅限 r2 的 PDF",
            "enabled": true,
            "priority": 100,
            "condition": { "type": "extension", "value": "pdf" },
            "targetFolder": "PDF归档",
            "renameTemplate": "{stem}.{ext}",
            "sourceRootIds": ["r2"]
        }))
        .unwrap();
        let cancel = AtomicBool::new(false);
        let session = start(&c, "r1", &rule, &cancel).unwrap();
        assert_eq!(session.matched, 0);
        let pdf_row = session
            .rows
            .iter()
            .find(|r| r.operation.source == "report.pdf")
            .unwrap();
        assert_eq!(pdf_row.operation.state, "unmatched");
        assert!(pdf_row.explanation.matched);
        assert!(pdf_row
            .operation
            .reasons
            .iter()
            .any(|msg| msg.contains("不在本规则的适用源目录范围内")));

        let txt_row = session
            .rows
            .iter()
            .find(|r| r.operation.source == "note.txt")
            .unwrap();
        assert_eq!(txt_row.operation.state, "unmatched");
        assert!(!txt_row.explanation.matched);
        assert!(txt_row
            .operation
            .reasons
            .iter()
            .any(|msg| msg.contains("未满足规则匹配条件")));
    }
}
