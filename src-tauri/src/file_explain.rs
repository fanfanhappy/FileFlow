use crate::{advanced, core, organizer, rules, secure, smart_meta};
use rusqlite::Connection;
use serde::Serialize;
use std::{path::Path, sync::atomic::AtomicBool};
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleDecision {
    pub id: String,
    pub name: String,
    pub state: &'static str,
    pub explanation: advanced::Explanation,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDecision {
    pub path: String,
    pub profile_name: String,
    pub rules: Vec<RuleDecision>,
    pub operations: Vec<organizer::Operation>,
}
pub fn inspect(
    c: &Connection,
    root_id: &str,
    profile_id: &str,
    relative_path: &str,
) -> Result<FileDecision, String> {
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权")?;
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or("当前目录尚未绑定规则方案")?;
    if !profile.enabled {
        return Err("当前规则方案已停用".into());
    }
    let root_guard = secure::pin_root(Path::new(&root.path))?;
    let rel = secure::normalize_relative(relative_path)?;
    let (parent, _guard) = secure::lock_file(&root_guard, relative_path, false)?;
    let full = parent.path.join(rel.file_name().ok_or("文件名无效")?);
    let scan = core::scan_selected(
        &root_guard.path,
        root.id.clone(),
        &[full],
        &AtomicBool::new(false),
    )?;
    crate::freshness::complete(&scan)?;
    let applicable = organizer::applicable_rules(c, &profile, root_id, None)?;
    // Do not hold the file handle while the plan checks permissions and targets.
    drop(_guard);
    let mut entries = scan
        .entries
        .iter()
        .filter(|e| !e.directory)
        .cloned()
        .collect::<Vec<_>>();
    smart_meta::enrich_entries_for_rules(&root_guard.path, &mut entries, &applicable);
    let entry = entries.first().ok_or("当前文件无法读取或已变化")?;
    let operations = organizer::build_operations(c, &scan, &profile, None)?;
    let mut chosen = false;
    let mut decisions = Vec::new();
    for rule in applicable {
        let applies = rule.applies_to_entry(entry);
        let outcome = if applies {
            rules::Matcher::new(&rule.condition)?.evaluate(entry)
        } else {
            core::MatchOutcome::Unmatched
        };
        let state = match outcome {
            core::MatchOutcome::Matched if !chosen => {
                chosen = true;
                "adopted"
            }
            core::MatchOutcome::Matched => "shadowed",
            core::MatchOutcome::Unmatched => "unmatched",
            core::MatchOutcome::Indeterminate => "indeterminate",
        };
        let mut explanation = advanced::explain(&rule.condition, entry);
        if !applies {
            explanation.matched = false;
            explanation.outcome = "unmatched";
            explanation.hint = "该文件位于子文件夹内，当前规则设置为不拆散子文件夹".into();
        }
        decisions.push(RuleDecision {
            id: rule.id,
            name: rule.name,
            state,
            explanation,
        });
    }
    let adopted = decisions
        .iter()
        .find(|r| r.state == "adopted")
        .map(|r| r.id.as_str())
        .unwrap_or("");
    let planned = operations
        .first()
        .map(|op| op.rule_id.as_str())
        .unwrap_or("");
    if adopted != planned {
        return Err("文件或规则读取状态在试算中发生变化，请重新查看".into());
    }
    Ok(FileDecision {
        path: entry.path.clone(),
        profile_name: profile.name,
        rules: decisions,
        operations,
    })
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn explanation_agrees_with_plan_and_exposes_shadowed_rule() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("sample.pdf"), b"sample").unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('root',?1,'test')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        organizer::set_access(&c, "root", "readWrite", true).unwrap();
        for (id, priority, ext) in [
            ("first", 100, "pdf"),
            ("second", 50, "pdf"),
            ("third", 10, "jpg"),
        ] {
            let r:core::Rule=serde_json::from_value(serde_json::json!({"id":id,"name":id,"enabled":true,"priority":priority,"condition":{"type":"extension","value":ext},"targetFolder":id,"renameTemplate":"{name}","action":"move"})).unwrap();
            c.execute(
                "INSERT INTO rules VALUES(?1,?2)",
                rusqlite::params![id, serde_json::to_string(&r).unwrap()],
            )
            .unwrap();
        }
        let decision = inspect(&c, "root", "default", "sample.pdf").unwrap();
        assert_eq!(
            decision.rules.iter().map(|r| r.state).collect::<Vec<_>>(),
            vec!["adopted", "shadowed", "unmatched"]
        );
        assert_eq!(decision.operations[0].rule_id, "first");
        assert!(dir.path().join("sample.pdf").exists());
        assert!(!dir.path().join("first").exists());
    }
}
