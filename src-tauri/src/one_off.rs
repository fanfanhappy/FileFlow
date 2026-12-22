//! One-time operations reuse the preview/receipt engine without saving a rule or monitor.
use crate::{core, freshness, organizer, secure};
use rusqlite::Connection;
use serde::Deserialize;
use std::{path::Path, sync::atomic::AtomicBool};

pub const PROFILE: &str = "__fileflow_one_off__";
pub(crate) fn profile(root_id: &str) -> organizer::Profile {
    organizer::Profile {
        id: PROFILE.into(),
        name: "一次性整理".into(),
        enabled: true,
        root_ids: vec![root_id.into()],
        monitor_enabled: false,
        interval_seconds: 60,
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub root_id: String,
    // Explicitly choose either the whole authorized root or captured files/subdirectories.
    pub scope: String,
    #[serde(default)]
    pub paths: Vec<String>,
    pub kind: String,
    #[serde(default)]
    pub target_root_id: Option<String>,
    #[serde(default)]
    pub target_folder: String,
    #[serde(default)]
    pub rename_template: String,
}
fn rule(request: &Request) -> Result<core::Rule, String> {
    let (name, action) = match request.kind.as_str() {
        "move" => ("移动文件", core::Action::Move),
        "copy" => ("复制文件", core::Action::Copy),
        "category" => ("按类型整理", core::Action::Move),
        "date" => ("按修改月份整理", core::Action::Move),
        "rename" => ("批量重命名", core::Action::Rename),
        _ => return Err("不支持的一次性操作".into()),
    };
    let folder = request.target_folder.trim();
    if !folder.is_empty()
        && folder != "."
        && (!core::safe_relative(folder) || folder.contains(['{', '}']))
    {
        return Err("请输入授权目标内的相对文件夹路径，不能含模板变量".into());
    }
    let folder = if folder == "." { "" } else { folder };
    let suffix = match request.kind.as_str() {
        "category" => "{category}",
        "date" => "{year}/{month}",
        _ => "",
    };
    let destination = match (folder.is_empty(), suffix.is_empty()) {
        (true, true) => ".".into(),
        (true, false) => suffix.into(),
        (false, true) => folder.into(),
        (false, false) => format!("{folder}/{suffix}"),
    };
    let target_root_id = if action == core::Action::Rename {
        None
    } else {
        request.target_root_id.clone()
    };
    let rename_template = if action == core::Action::Rename {
        if request.rename_template.trim().is_empty() {
            return Err("请输入命名模板".into());
        }
        request.rename_template.trim().into()
    } else {
        "{name}".into()
    };
    let rule = core::Rule {
        id: "one-off".into(),
        name: name.into(),
        enabled: true,
        priority: 100,
        condition: core::Condition::Always,
        target_folder: destination,
        rename_template,
        settings: core::RuleSettings {
            action,
            profile_id: PROFILE.into(),
            target_root_id,
            conflict: core::Conflict::Skip,
            ..Default::default()
        },
    };
    core::validate_rule(&rule)?;
    Ok(rule)
}
pub fn create(
    c: &mut Connection,
    request: &Request,
    cancel: &AtomicBool,
) -> Result<organizer::Page, String> {
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == request.root_id)
        .ok_or("来源目录未授权")?;
    let rule = rule(request)?;
    if rule
        .settings
        .target_root_id
        .as_ref()
        .is_some_and(|id| !roots.iter().any(|r| &r.id == id))
    {
        return Err("目标目录未授权".into());
    }
    let guard = secure::pin_root(Path::new(&root.path))?;
    let scan = match request.scope.as_str() {
        "root" if request.paths.is_empty() => core::scan(&guard.path, root.id.clone(), cancel)?,
        "selected" if !request.paths.is_empty() && request.paths.len() <= 10000 => {
            let mut paths = Vec::new();
            // Pin the containing directory before examining any selected entry.
            for name in &request.paths {
                let rel = secure::normalize_relative(name)?;
                let parent =
                    secure::pin_parent(&guard, rel.parent().unwrap_or(Path::new("")), false)?;
                let path = parent.path.join(rel.file_name().ok_or("选择路径无效")?);
                let metadata =
                    std::fs::symlink_metadata(&path).map_err(|e| format!("选择文件已变化：{e}"))?;
                if core::special_path(&path, &metadata) {
                    return Err("选择包含重解析点或特殊文件，请重新选择".into());
                }
                paths.push(path);
            }
            core::scan_selected(&guard.path, root.id.clone(), &paths, cancel)?
        }
        _ => return Err("请选择明确的整理范围（最多10000个选中路径）".into()),
    };
    freshness::complete(&scan)?;
    if !scan.entries.iter().any(|e| !e.directory) {
        return Err("该范围内没有可整理的文件".into());
    }
    // Capture the exact files; regenerating or retrying may never expand to newly arrived files.
    freshness::store(c, &scan, false)?;
    organizer::create_custom_preview_with_metadata(
        c,
        &scan,
        PROFILE,
        Some(vec![rule]),
        serde_json::json!({"oneOff": true}),
    )
}
pub fn draft(c: &Connection, id: &str) -> Result<core::Rule, String> {
    let batch = organizer::batch(c, id)?;
    if !batch.one_off || !["completed", "cancelled", "paused"].contains(&batch.status.as_str()) {
        return Err("只能从已处理的一次性任务创建规则草稿".into());
    }
    let payload: String = c
        .query_row(
            "SELECT rules FROM preview_sources WHERE batch_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut rules: Vec<core::Rule> = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    let mut rule = rules.pop().ok_or("原任务规则不存在")?;
    let source: String = c.query_row("SELECT json_extract(payload,'$.originalSource') FROM operations WHERE batch_id=?1 AND state='done' ORDER BY position LIMIT 1", [id], |r| r.get(0)).map_err(|_| "没有成功操作可转换为规则")?;
    let name = source.rsplit(['/', '\\']).next().unwrap_or(&source);
    // Start conservatively with the successful file type/name; the user edits the scope.
    rule.condition = match Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
    {
        Some(ext) => core::Condition::Extension { value: ext.into() },
        None => core::Condition::NameEquals { value: name.into() },
    };
    rule.id = uuid::Uuid::new_v4().to_string();
    rule.name = format!("{}（待确认条件）", rule.name);
    rule.enabled = false;
    rule.settings.profile_id = "default".into();
    rule.settings.source_root_ids.clear();
    Ok(rule)
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn one_off_is_restricted_and_draft_is_disabled() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), b"first").unwrap();
        fs::write(dir.path().join("b.pdf"), b"second").unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('root',?1,'test')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        organizer::set_access(&c, "root", "readWrite", true).unwrap();
        let req = Request {
            root_id: "root".into(),
            scope: "selected".into(),
            paths: vec!["a.pdf".into()],
            kind: "category".into(),
            target_root_id: Some("root".into()),
            target_folder: String::new(),
            rename_template: String::new(),
        };
        let p = create(&mut c, &req, &AtomicBool::new(false)).unwrap();
        assert!(p.batch.one_off);
        assert_eq!(p.total, 1);
        assert_eq!(p.rows[0].source, "a.pdf");
        assert_eq!(p.rows[0].state, "ready");
        assert!(
            organizer::resume_preview(&mut c, &p.batch.id)
                .unwrap()
                .batch
                .one_off
        );
        assert!(!dir.path().join("文档").exists());
        fs::write(dir.path().join("new.pdf"), b"new").unwrap();
        let p = organizer::rebuild_preview(&mut c, &p.batch.id, Some(&p.batch.token)).unwrap();
        assert!(p.batch.one_off);
        assert_eq!(p.total, 1);
        let result = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(result.counts.get("done"), Some(&1));
        assert!(dir.path().join("b.pdf").exists() && dir.path().join("new.pdf").exists());
        let rule = draft(&c, &result.batch.id).unwrap();
        assert!(!rule.enabled);
        assert!(matches!(rule.condition,core::Condition::Extension{ref value} if value=="pdf"));
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM rules", [], |r| r.get::<_, u64>(0))
                .unwrap(),
            0
        );
        assert_eq!(organizer::profiles(&c).unwrap().len(), 1);
    }
}
