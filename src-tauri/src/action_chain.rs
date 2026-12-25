use crate::{
    core::{self, Action, Entry, Rule, Scan},
    organizer::{self, Operation, Profile},
    secure,
};
use std::{collections::HashMap, path::Path};
fn sequence(template: &str, n: usize) -> String {
    let mut value = template
        .replace("{seq}", &n.to_string())
        .replace("{counter}", &format!("{n:03}"));
    for width in 1..=9 {
        value = value.replace(&format!("{{seq:{width}}}"), &format!("{n:0width$}"));
        value = value.replace(&format!("{{counter:{width}}}"), &format!("{n:0width$}"));
    }
    value
}
pub fn plan(
    c: &rusqlite::Connection,
    scan: &Scan,
    entry: &Entry,
    profile: &Profile,
    rule: &Rule,
    n: usize,
    used: &mut std::collections::HashSet<String>,
) -> Result<Vec<Operation>, String> {
    let roots = organizer::roots(c)?;
    let source = roots
        .iter()
        .find(|r| r.id == scan.root_id)
        .ok_or("源目录未授权")?;
    let guard = secure::pin_root(Path::new(&source.path))?;
    let (_parent, file) = secure::lock_file(&guard, &entry.path, false)?;
    let mut virtual_files = HashMap::new();
    let mut current = entry.clone();
    let mut root_id = source.id.clone();
    let mut dependency = None;
    let chain_id = uuid::Uuid::new_v4().to_string();
    let mut out = vec![];
    let steps = if rule.settings.actions.is_empty() {
        vec![core::ActionStep {
            action: rule.settings.action.clone(),
            target_folder: None,
            target_root_id: None,
            rename_template: None,
        }]
    } else {
        rule.settings.actions.clone()
    };
    let mut leaf_profile = profile.clone();
    for step in &steps {
        if step.action == Action::Copy {
            secure::ensure_primary_stream_only(&file.file)?;
        }
        if let Some(id) = &step.target_root_id {
            let target = roots
                .iter()
                .find(|r| &r.id == id)
                .ok_or("动作目标目录未授权")?;
            let target = secure::pin_root(Path::new(&target.path))?;
            if target.fingerprint.id.split(':').next() != guard.fingerprint.id.split(':').next() {
                secure::ensure_primary_stream_only(&file.file)?;
            }
        }
    }
    leaf_profile.root_ids.clear();
    for (index, step) in steps.iter().enumerate() {
        let mut leaf = rule.clone();
        leaf.settings.original_entry = Some(entry.clone());
        leaf.condition = core::Condition::NameGlob { value: "*".into() };
        leaf.settings.actions.clear();
        leaf.settings.source_root_ids.clear();
        leaf.settings.action = step.action.clone();
        leaf.settings.target_root_id = step.target_root_id.clone();
        leaf.target_folder = sequence(step.target_folder.as_deref().unwrap_or("."), n);
        leaf.rename_template = sequence(step.rename_template.as_deref().unwrap_or("{name}"), n);
        if step.action == Action::Recycle {
            leaf.settings.action = Action::Move;
            leaf.settings.target_root_id = Some(root_id.clone());
            leaf.target_folder = format!(".FileFlow_回收暂存/{chain_id}");
            leaf.rename_template = "{name}".into();
            leaf.settings.preserve_structure = true;
        }
        let virtual_scan = Scan {
            id: scan.id.clone(),
            root_id: root_id.clone(),
            entries: vec![current.clone()],
            warnings: vec![],
            skipped: 0,
            cancelled: false,
            timestamp: scan.timestamp,
            duration_ms: 0,
            metadata_ms: 0,
            storage_ms: 0,
        };
        let mut op = organizer::build_leaf_operations_with_used(
            c,
            &virtual_scan,
            &leaf_profile,
            Some(vec![leaf]),
            Some(&virtual_files),
            used,
        )?
        .into_iter()
        .next()
        .ok_or("动作预览为空")?;
        op.chain_id = Some(chain_id.clone());
        op.original_source = entry.path.clone();
        op.step_index = index + 1;
        op.depends_on = dependency.clone();
        op.reasons.push(format!(
            "第{}步，共{}步；后续步骤处理本步的结果文件",
            index + 1,
            steps.len()
        ));
        if step.action == Action::Recycle {
            op.action = Action::Recycle;
            op.reasons
                .push("应用内可撤销暂存，位于授权目录内；不是Windows系统回收站，不永久删除".into());
        }
        if op.state == "ready" {
            virtual_files.insert(
                format!("{}:{}", op.target_root_id, op.target),
                file.fingerprint.clone(),
            );
            current.path = op.target.clone();
            current.name = Path::new(&current.path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
            current.extension = Path::new(&current.name)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            current.category = core::category(&current.extension);
            current.parent = Path::new(&current.path)
                .parent()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .into();
            root_id = op.target_root_id.clone();
            dependency = Some(op.id.clone());
        }
        let stop = !["ready", "skipped"].contains(&op.state.as_str());
        out.push(op);
        if stop {
            break;
        }
    }
    if out
        .iter()
        .any(|op| !["ready", "skipped", "ignored"].contains(&op.state.as_str()))
    {
        for op in &mut out {
            if op.state == "ready" {
                op.state = "blocked".into();
                op.reasons
                    .push("动作链存在冲突或被阻止的步骤，整条链暂不执行".into());
            }
        }
    }
    Ok(out)
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::AtomicBool};
    fn fixture(steps: serde_json::Value) -> (tempfile::TempDir, rusqlite::Connection, Scan) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("中文资料.pdf"), b"data").unwrap();
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r',?1,'测试')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        organizer::set_access(&c, "r", "readWrite", true).unwrap();
        let rule = serde_json::json!({"id":"rule","name":"中文动作链","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"归档","renameTemplate":"{name}","actions":steps});
        c.execute("INSERT INTO rules VALUES('rule',?1)", [rule.to_string()])
            .unwrap();
        let scan = core::scan(dir.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        (dir, c, scan)
    }
    #[test]
    fn chinese_rename_copy_move_recycle_and_reverse() {
        let (dir, mut c, scan) = fixture(
            serde_json::json!([{"action":"rename","renameTemplate":"日期_{name}"},{"action":"copy","targetFolder":"备份"},{"action":"move","targetFolder":"归档/{year}"},{"action":"recycle"}]),
        );
        c.execute(
            "UPDATE rules SET payload=json_set(payload,'$.condition',json(?1))",
            [serde_json::json!({"type":"nameStartsWith","value":"中文"}).to_string()],
        )
        .unwrap();
        let p = organizer::create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(p.counts.get("ready"), Some(&4), "{:?}", p.rows);
        let mut ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
        ids.reverse();
        let done = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &ids,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(done.counts.get("done"), Some(&4), "{:?}", done.rows);
        assert!(dir.path().join("日期_中文资料.pdf").exists());
        let undo = organizer::undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(undo.counts.get("undone"), Some(&4), "{:?}", undo.rows);
        assert_eq!(fs::read(dir.path().join("中文资料.pdf")).unwrap(), b"data");
        assert!(!dir.path().join("日期_中文资料.pdf").exists());
    }
    #[test]
    fn partial_selection_is_refused_and_later_failure_is_undoable() {
        let (dir, mut c, scan) = fixture(
            serde_json::json!([{"action":"rename","renameTemplate":"新_{name}"},{"action":"move","targetFolder":"归档"},{"action":"recycle"}]),
        );
        let p = organizer::create_preview(&mut c, &scan, "default").unwrap();
        let expanded =
            organizer::expand_selection(&c, &p.batch.id, &[p.rows[0].id.clone()]).unwrap();
        assert_eq!(
            expanded,
            p.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>()
        );
        assert!(organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());
        fs::create_dir(dir.path().join("归档")).unwrap();
        fs::write(dir.path().join("归档/新_中文资料.pdf"), b"other").unwrap();
        let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
        let done = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &ids,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(done.counts.get("done"), Some(&1));
        assert_eq!(done.counts.get("failed"), Some(&2));
        let retry = organizer::retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false))
            .err()
            .expect("expected validation error");
        assert!(retry.contains("先撤销已成功步骤"));
        assert_eq!(
            organizer::page(&c, &p.batch.id, 0, 200, "all")
                .unwrap()
                .counts
                .get("done"),
            Some(&1)
        );
        assert_eq!(
            fs::read(dir.path().join("新_中文资料.pdf")).unwrap(),
            b"data"
        );
        assert!(!dir.path().join("新_新_中文资料.pdf").exists());
        let undo = organizer::undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(undo.counts.get("undone"), Some(&1));
        assert!(dir.path().join("中文资料.pdf").exists());
        assert_eq!(
            fs::read(dir.path().join("归档/新_中文资料.pdf")).unwrap(),
            b"other"
        );
    }
    #[test]
    fn terminal_order_and_cross_file_collisions_are_blocked() {
        let (dir, mut c, scan) =
            fixture(serde_json::json!([{"action":"recycle"},{"action":"move"}]));
        assert!(organizer::create_preview(&mut c, &scan, "default").is_err());
        c.execute(
            "UPDATE rules SET payload=json_set(payload,'$.actions',json(?1))",
            [serde_json::json!([{"action":"rename","renameTemplate":"相同.pdf"}]).to_string()],
        )
        .unwrap();
        fs::write(dir.path().join("另一份.pdf"), b"data").unwrap();
        let scan = core::scan(dir.path(), scan.root_id, &AtomicBool::new(false)).unwrap();
        let p = organizer::create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(p.counts.get("ready"), Some(&1));
        assert_eq!(p.counts.get("conflict"), Some(&1));
    }
    #[test]
    #[ignore = "TEMP和项目work须位于不同卷；使用cross_volume过滤器单独运行"]
    fn cross_volume_chain_undo_tracks_restored_identity() {
        let (dir, mut c, scan) = fixture(
            serde_json::json!([{"action":"rename","renameTemplate":"改名_{name}"},{"action":"copy","targetRootId":"other","targetFolder":"备份"},{"action":"move","targetRootId":"r","targetFolder":"返回"}]),
        );
        let work = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("work");
        fs::create_dir_all(&work).unwrap();
        let other = tempfile::tempdir_in(work).unwrap();
        let source_guard = crate::secure::pin_root(dir.path()).unwrap();
        let target_guard = crate::secure::pin_root(other.path()).unwrap();
        assert_ne!(
            source_guard.fingerprint.id.split(':').next(),
            target_guard.fingerprint.id.split(':').next(),
            "跨卷测试前置不足：TEMP与项目work实际处于同一卷"
        );
        eprintln!(
            "跨卷动作链：{} -> {}",
            source_guard.fingerprint.id, target_guard.fingerprint.id
        );
        drop((source_guard, target_guard));
        c.execute(
            "INSERT INTO roots VALUES('other',?1,'跨盘测试')",
            [other.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        organizer::set_access(&c, "other", "readWrite", true).unwrap();
        let p = organizer::create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(p.counts.get("ready"), Some(&3));
        let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
        let done = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &ids,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(done.counts.get("done"), Some(&3), "{:?}", done.rows);
        let undo = organizer::undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(undo.counts.get("undone"), Some(&3), "{:?}", undo.rows);
        assert_eq!(fs::read(dir.path().join("中文资料.pdf")).unwrap(), b"data");
    }
}
