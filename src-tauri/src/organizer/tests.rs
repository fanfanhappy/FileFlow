use super::*;
use std::fs;
fn fixture(action: &str) -> (tempfile::TempDir, tempfile::TempDir, Connection, Scan) {
    let root = tempfile::tempdir().unwrap();
    let db = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.pdf"), b"original-content").unwrap();
    let c = Connection::open(db.path().join("test.db")).unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('root',?1,'test')",
        [root.path().to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "root", "readWrite", true).unwrap();
    let r:Rule=serde_json::from_value(serde_json::json!({"id":"rule","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"docs","renameTemplate":"new_{stem}.{ext}","action":action})).unwrap();
    c.execute("INSERT INTO rules VALUES('rule',?1)", [json(&r).unwrap()])
        .unwrap();
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    (root, db, c, scan)
}
#[test]
fn selection_manifest_is_exact_bounded_and_readonly() {
    let (root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let id = p.rows[0].id.clone();
    let page = selection_page(&c, &p.batch.id, std::slice::from_ref(&id), 0).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].source, "a.pdf");
    assert_eq!(
        search_page(&c, &p.batch.id, 0, 1, "all", "A.PDF")
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        search_page(&c, &p.batch.id, 0, 1, "all", "%")
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        expand_selection(&c, &p.batch.id, std::slice::from_ref(&id)).unwrap(),
        vec![id.clone()]
    );
    assert!(selection_page(&c, &p.batch.id, &[], 0).is_err());
    assert!(selection_page(&c, &p.batch.id, &[id.clone(), id.clone()], 0).is_err());
    assert!(selection_page(&c, &p.batch.id, &["foreign-operation".into()], 0).is_err());
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"original-content"
    );
    assert!(!root.path().join("docs").exists());
    c.execute("UPDATE operations SET state='blocked' WHERE id=?1", [&id])
        .unwrap();
    assert!(selection_page(&c, &p.batch.id, std::slice::from_ref(&id), 0).is_err());
}
#[test]
fn manifest_summary_includes_risk_outside_requested_page() {
    let (_root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let mut selected = vec![p.rows[0].id.clone()];
    for i in 1..=100 {
        let mut op = p.rows[0].clone();
        op.id = format!("manifest-{i}");
        if i == 100 {
            op.action = Action::Recycle;
            op.reasons = vec!["原目标备份后替换".into()];
        }
        c.execute("INSERT INTO operations(id,batch_id,position,state,payload) VALUES(?1,?2,?3,'ready',?4)",params![op.id,p.batch.id,i,json(&op).unwrap()]).unwrap();
        selected.push(op.id);
    }
    let first = selection_page(&c, &p.batch.id, &selected, 0).unwrap();
    assert_eq!(first.rows.len(), 100);
    assert!(!first.rows.iter().any(|op| op.action == Action::Recycle));
    assert_eq!(first.counts["selectedRecycle"], 1);
    assert_eq!(first.counts["selectedBackup"], 1);
}
#[test]
fn attention_page_contains_ready_conflict_and_blocked_but_not_unmatched() {
    let (_root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let id = p.rows[0].id.clone();
    let attention = page(&c, &p.batch.id, 0, 10, "attention").unwrap();
    assert_eq!(attention.total, 1);
    assert_eq!(attention.rows.len(), 1);
    c.execute("UPDATE operations SET state='unmatched' WHERE id=?1", [&id])
        .unwrap();
    let attention = page(&c, &p.batch.id, 0, 10, "attention").unwrap();
    assert_eq!(attention.total, 0);
    assert!(attention.rows.is_empty());
    assert_eq!(page(&c, &p.batch.id, 0, 10, "all").unwrap().total, 1);
}
#[test]
fn preview_search_filters_before_pagination() {
    let (root, _db, mut c, _) = fixture("copy");
    for i in 0..5 {
        fs::write(root.path().join(format!("extra-{i}.pdf")), b"disposable").unwrap();
    }
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let found = search_page(&c, &p.batch.id, 0, 1, "attention", "extra-4").unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.rows[0].source, "extra-4.pdf");
    let second = search_page(&c, &p.batch.id, 1, 1, "attention", "extra-").unwrap();
    assert_eq!(second.total, 5);
    assert_eq!(second.rows.len(), 1);
    assert_eq!(
        search_page(&c, &p.batch.id, 0, 1, "unmatched", "extra-")
            .unwrap()
            .total,
        0
    );
}
#[test]
fn archived_flag_comes_from_record_not_the_list_filter() {
    let (_root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    assert!(!batch(&c, &p.batch.id).unwrap().archived);
    c.execute(
        "UPDATE record_meta SET archived=1 WHERE kind='batches' AND id=?1",
        [&p.batch.id],
    )
    .unwrap();
    assert!(page(&c, &p.batch.id, 0, 10, "all").unwrap().batch.archived);
}
#[test]
fn insufficient_space_pauses_before_mutation_and_failed_retry_is_preview_only() {
    let (root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let mut oversized = p.rows[0].clone();
    oversized.size = u64::MAX;
    c.execute(
        "UPDATE operations SET payload=?1 WHERE id=?2",
        params![json(&oversized).unwrap(), oversized.id],
    )
    .unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[oversized.id],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.batch.status, "paused");
    assert!(!root.path().join("docs/new_a.pdf").exists());
    let p = create_preview(&mut c, &scan, "default").unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.path().join("a.pdf"))
        .unwrap();
    let done = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(done.counts["failed"], 1);
    drop(held);
    let retry = retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).unwrap();
    assert_eq!(retry.counts["ready"], 1);
    assert!(!root.path().join("docs/new_a.pdf").exists());
}
#[test]
fn backup_replace_and_undo_preserve_both_files_and_validate_fingerprints() {
    let (root, _db, mut c, scan) = fixture("copy");
    fs::create_dir(root.path().join("docs")).unwrap();
    fs::write(root.path().join("docs/new_a.pdf"), b"old target contents").unwrap();
    c.execute(
        "UPDATE rules SET payload=json_set(payload,'$.conflict','backupReplace')",
        [],
    )
    .unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    assert_eq!(p.counts["ready"], 2);
    let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    assert!(execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids[1..],
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    let done = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(done.counts["done"], 2);
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"original-content"
    );
    let result = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    assert_eq!(result.counts["undone"], 2);
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"old target contents"
    );
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"original-content"
    );
    let p = create_preview(&mut c, &scan, "default").unwrap();
    fs::write(root.path().join("docs/new_a.pdf"), b"changed after preview").unwrap();
    let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    let done = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(done.counts["failed"], 2);
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"changed after preview"
    );
}
#[test]
fn pause_resume_only_runs_original_selection_and_retry_builds_preview() {
    let (root, _db, mut c, _) = fixture("copy");
    fs::write(root.path().join("b.pdf"), b"b").unwrap();
    fs::write(root.path().join("c.pdf"), b"c").unwrap();
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p
        .rows
        .iter()
        .take(2)
        .map(|o| o.id.clone())
        .collect::<Vec<_>>();
    let pause = AtomicBool::new(false);
    let result = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        Some(&pause),
        |_| pause.store(true, Ordering::Relaxed),
    )
    .unwrap();
    assert_eq!(result.batch.status, "paused");
    assert_eq!(result.counts["done"], 1);
    let remaining = resume_ids(&c, &p.batch.id).unwrap();
    assert_eq!(remaining, vec![ids[1].clone()]);
    let unselected = p.rows.iter().find(|o| !ids.contains(&o.id)).unwrap();
    assert!(execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        std::slice::from_ref(&unselected.id),
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    let done = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &remaining,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(done.counts["done"], 2);
    assert!(!root.path().join("docs/new_c.pdf").exists());
    assert!(retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).is_err());
    assert!(!root.path().join("docs/new_c.pdf").exists());
}
#[test]
fn profile_name_validation_distinguishes_empty_length_and_interval_without_writing() {
    let (_root, _db, c, _) = fixture("copy");
    let mut p = profiles(&c).unwrap().remove(0);
    let original = p.clone();
    p.name = " ".into();
    assert_eq!(save_profile(&c, &p).unwrap_err(), "方案名称不能为空");
    p.name = "中".repeat(51);
    assert!(save_profile(&c, &p).unwrap_err().contains("超过长度上限"));
    assert_eq!(profiles(&c).unwrap()[0].name, original.name);
    for name in [
        "中".repeat(50),
        "a".repeat(150),
        format!("{}ab", "😀".repeat(37)),
    ] {
        p.name = name;
        save_profile(&c, &p).unwrap();
    }
    p.name = "有效名称".into();
    p.interval_seconds = 29;
    assert_eq!(save_profile(&c, &p).unwrap_err(), "监听间隔应为30至86400秒");
}
#[test]
fn modified_backup_blocks_replacement_after_a_deterministic_pause() {
    let (root, _db, mut c, scan) = fixture("copy");
    fs::create_dir(root.path().join("docs")).unwrap();
    fs::write(root.path().join("docs/new_a.pdf"), b"old target").unwrap();
    c.execute(
        "UPDATE rules SET payload=json_set(payload,'$.conflict','backupReplace')",
        [],
    )
    .unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    let pause = AtomicBool::new(false);
    let paused = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        Some(&pause),
        |_| pause.store(true, Ordering::Relaxed),
    )
    .unwrap();
    assert_eq!(paused.batch.status, "paused");
    assert_eq!(paused.counts.get("done"), Some(&1));
    let backup = root
        .path()
        .join(secure::normalize_relative(&p.rows[0].target).unwrap());
    assert_eq!(fs::read(&backup).unwrap(), b"old target");
    assert!(!root.path().join("docs/new_a.pdf").exists());
    fs::write(&backup, b"modified backup").unwrap();
    let remaining = resume_ids(&c, &p.batch.id).unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &remaining,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("failed"), Some(&1));
    assert!(result
        .rows
        .iter()
        .any(|o| o.reasons.iter().any(|s| s.contains("备份文件已被修改"))));
    assert_eq!(fs::read(&backup).unwrap(), b"modified backup");
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"original-content"
    );
    assert!(!root.path().join("docs/new_a.pdf").exists());
}
#[test]
fn paused_batch_survives_database_reopen_and_keeps_the_original_selection() {
    let (root, db, mut c, _) = fixture("copy");
    for name in ["b.pdf", "c.pdf"] {
        fs::write(root.path().join(name), name.as_bytes()).unwrap();
    }
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p
        .rows
        .iter()
        .filter(|o| o.source != "c.pdf")
        .map(|o| o.id.clone())
        .collect::<Vec<_>>();
    let pause = AtomicBool::new(false);
    let paused = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        Some(&pause),
        |_| pause.store(true, Ordering::Relaxed),
    )
    .unwrap();
    assert_eq!(paused.batch.status, "paused");
    assert_eq!(paused.counts.get("done"), Some(&1));
    drop(c);
    let mut c = Connection::open(db.path().join("test.db")).unwrap();
    init(&c).unwrap();
    assert_eq!(batch(&c, &p.batch.id).unwrap().status, "paused");
    let remaining = resume_ids(&c, &p.batch.id).unwrap();
    assert_eq!(remaining.len(), 1);
    assert!(ids.contains(&remaining[0]));
    assert!(!root.path().join("docs/new_c.pdf").exists());
    let completed = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &remaining,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(completed.counts.get("done"), Some(&2));
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"original-content"
    );
    assert_eq!(
        fs::read(root.path().join("docs/new_b.pdf")).unwrap(),
        b"b.pdf"
    );
    assert_eq!(fs::read(root.path().join("c.pdf")).unwrap(), b"c.pdf");
    assert!(!root.path().join("docs/new_c.pdf").exists());
}
#[test]
fn paused_batch_refuses_changed_rules_without_executing_remaining_files() {
    let (root, _db, mut c, _) = fixture("copy");
    fs::write(root.path().join("b.pdf"), b"second").unwrap();
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    let pause = AtomicBool::new(false);
    execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        Some(&pause),
        |_| pause.store(true, Ordering::Relaxed),
    )
    .unwrap();
    let remaining = resume_ids(&c, &p.batch.id).unwrap();
    c.execute(
        "UPDATE rules SET payload=json_set(payload,'$.renameTemplate','changed_{name}')",
        [],
    )
    .unwrap();
    let error = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &remaining,
        &AtomicBool::new(false),
        |_| {},
    )
    .err()
    .expect("expected validation error");
    assert!(error.contains("规则或方案已修改"));
    assert_eq!(counts(&c, &p.batch.id).unwrap().get("done"), Some(&1));
    assert_eq!(batch(&c, &p.batch.id).unwrap().status, "paused");
    assert!(!root.path().join("docs/new_b.pdf").exists());
    assert!(!root.path().join("docs/changed_b.pdf").exists());
    assert_eq!(fs::read(root.path().join("b.pdf")).unwrap(), b"second");
}
#[test]
fn retry_replaces_paused_resume_and_refuses_journaled_uncertainty() {
    let (root, _db, mut c, _) = fixture("copy");
    fs::write(root.path().join("b.pdf"), b"b").unwrap();
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p.rows.iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    let pause = AtomicBool::new(true);
    let paused = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        Some(&pause),
        |_| {},
    )
    .unwrap();
    assert_eq!(paused.batch.status, "paused");
    // Simulate an uncertain operation with a durable but unverifiable receipt.
    let bad_receipt = Receipt {
        source: "a.pdf".into(),
        target: "missing.pdf".into(),
        source_root: root.path().to_string_lossy().into(),
        target_root: root.path().to_string_lossy().into(),
        source_root_identity: "invalid".into(),
        target_root_identity: "invalid".into(),
        hash: "invalid".into(),
        target_fingerprint: p.rows[0].fingerprint.clone().unwrap(),
        stage: "publishing".into(),
        temporary: None,
    };
    c.execute(
        "UPDATE operations SET state='failed',receipt=?1 WHERE id=?2",
        params![json(&bad_receipt).unwrap(), ids[0]],
    )
    .unwrap();
    assert!(retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).is_err());
    // Resolve the synthetic receipt, leaving only the unexecuted selection.
    c.execute(
        "UPDATE operations SET state='ready',receipt=NULL WHERE id=?1",
        [&ids[0]],
    )
    .unwrap();
    let retry = retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).unwrap();
    assert_eq!(retry.batch.status, "preview");
    assert_eq!(retry.rows.len(), 2);
    assert_eq!(batch(&c, &p.batch.id).unwrap().status, "cancelled");
    assert!(resume_ids(&c, &p.batch.id).is_err());
    assert!(retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).is_err());
}
#[test]
fn cancellation_retry_only_previews_unfinished_selected_files() {
    let (root, _db, mut c, _) = fixture("copy");
    for name in ["b.pdf", "c.pdf"] {
        fs::write(root.path().join(name), name.as_bytes()).unwrap();
    }
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = p
        .rows
        .iter()
        .filter(|o| o.source != "c.pdf")
        .map(|o| o.id.clone())
        .collect::<Vec<_>>();
    let cancel = AtomicBool::new(false);
    let cancelled = execute(&mut c, &p.batch.id, &p.batch.token, &ids, &cancel, |_| {
        cancel.store(true, Ordering::Relaxed)
    })
    .unwrap();
    assert_eq!(cancelled.batch.status, "cancelled");
    assert_eq!(cancelled.counts.get("done"), Some(&1));
    let retry = retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).unwrap();
    assert_eq!(retry.batch.status, "preview");
    assert_eq!(retry.rows.len(), 1);
    assert_eq!(retry.rows[0].source, "b.pdf");
    assert!(retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).is_err());
    let rebuilt = rebuild_preview(&mut c, &retry.batch.id, Some(&retry.batch.token)).unwrap();
    assert_eq!(batch(&c, &retry.batch.id).unwrap().status, "superseded");
    assert_eq!(rebuilt.rows.len(), 1);
    assert_eq!(rebuilt.rows[0].source, "b.pdf");
    assert!(retry_preview(&mut c, &p.batch.id, &AtomicBool::new(false)).is_err());
    assert!(!root.path().join("docs/new_b.pdf").exists());
    assert!(!root.path().join("docs/new_c.pdf").exists());
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"original-content"
    );
    assert_eq!(fs::read(root.path().join("b.pdf")).unwrap(), b"b.pdf");
    assert_eq!(fs::read(root.path().join("c.pdf")).unwrap(), b"c.pdf");
}
#[test]
fn moves_copies_and_renames_can_be_undone() {
    for action in ["move", "copy", "rename", "recycle"] {
        let (root, _db, mut c, scan) = fixture(action);
        let p = create_preview(&mut c, &scan, "default").unwrap();
        assert_eq!(p.counts["ready"], 1);
        let ids = p.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        let target = root
            .path()
            .join(secure::normalize_relative(&p.rows[0].target).unwrap());
        let result = execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &ids,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(
            result.counts.get("done"),
            Some(&1),
            "{action}: {:?}",
            result.rows
        );
        assert_eq!(
            fs::read(&target).unwrap_or_else(|e| panic!(
                "{action}: {target:?}: {e}; root={:?}",
                fs::read_dir(root.path())
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .collect::<Vec<_>>()
            )),
            b"original-content"
        );
        assert_eq!(root.path().join("a.pdf").exists(), action == "copy");
        let undo = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(
            undo.counts.get("undone"),
            Some(&1),
            "{action}: {:?}",
            undo.rows
        );
        assert_eq!(
            fs::read(root.path().join("a.pdf")).unwrap(),
            b"original-content"
        );
        assert!(!target.exists());
    }
}
#[test]
fn pending_preview_survives_restart_expires_regenerates_and_discards() {
    let (_root, db, mut c, scan) = fixture("move");
    c.execute(
        "INSERT INTO scans VALUES(?1,?2,?3,?4)",
        params![scan.id, scan.root_id, json(&scan).unwrap(), scan.timestamp],
    )
    .unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    drop(c);
    let mut c = Connection::open(db.path().join("test.db")).unwrap();
    init(&c).unwrap();
    assert_eq!(pending_previews(&c).unwrap()[0].batch.id, p.batch.id);
    assert_eq!(resume_preview(&mut c, &p.batch.id).unwrap().rows.len(), 1);
    let mut expired = p.batch.clone();
    expired.expires_at = 0;
    c.execute(
        "UPDATE batches SET payload=?1 WHERE id=?2",
        params![json(&expired).unwrap(), p.batch.id],
    )
    .unwrap();
    assert!(resume_preview(&mut c, &p.batch.id).is_err());
    let next = regenerate_preview(&mut c, &p.batch.id).unwrap();
    assert_ne!(next.batch.id, p.batch.id);
    assert_eq!(batch(&c, &p.batch.id).unwrap().status, "superseded");
    discard_preview(&c, &next.batch.id).unwrap();
    assert!(pending_previews(&c).unwrap().is_empty());
    assert!(history(&c).unwrap().is_empty());
}
#[test]
fn version_two_migration_preserves_data_and_rejects_future_schema() {
    let (_root, _db, c, _scan) = fixture("move");
    c.execute_batch("PRAGMA user_version=2;").unwrap();
    init(&c).unwrap();
    assert_eq!(roots(&c).unwrap()[0].access, "readWrite");
    assert_eq!(load_rules(&c).unwrap().len(), 1);
    assert_eq!(
        c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        10
    );
    c.execute_batch("PRAGMA user_version=99;").unwrap();
    assert!(init(&c).is_err());
    assert_eq!(
        c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        99
    );
}
#[test]
fn confirmation_and_stale_sources_are_enforced() {
    let (root, _db, mut c, scan) = fixture("move");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids = vec![p.rows[0].id.clone()];
    assert!(execute(
        &mut c,
        &p.batch.id,
        "wrong",
        &ids,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    fs::write(root.path().join("a.pdf"), b"changed-longer").unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("failed"), Some(&1));
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"changed-longer"
    );
}
#[test]
fn targets_created_after_preview_are_never_overwritten() {
    let (root, _db, mut c, scan) = fixture("move");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    fs::create_dir(root.path().join("docs")).unwrap();
    fs::write(root.path().join("docs/new_a.pdf"), b"keep-me").unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("failed"), Some(&1));
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"keep-me"
    );
    assert!(root.path().join("a.pdf").exists());
}
#[test]
fn undo_refuses_modified_or_occupied_files() {
    for occupied in [false, true] {
        let (root, _db, mut c, scan) = fixture("move");
        let p = create_preview(&mut c, &scan, "default").unwrap();
        execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        if occupied {
            fs::write(root.path().join("a.pdf"), b"other").unwrap();
        } else {
            fs::write(root.path().join("docs/new_a.pdf"), b"edited").unwrap();
        }
        let result = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(result.batch.status, "partialUndo");
        assert!(root.path().join("docs/new_a.pdf").exists());
    }
}
#[test]
fn rules_changed_and_read_only_roots_block_execution() {
    let (_root, _db, mut c, scan) = fixture("copy");
    set_access(&c, "root", "readOnly", true).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    assert_eq!(p.counts.get("blocked"), Some(&1));
    assert_eq!(blocked_write_roots(&c, &p.batch.id).unwrap(), vec!["root"]);
    set_access(&c, "root", "readWrite", true).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    c.execute(
        "UPDATE rules SET payload=json_set(payload,'$.enabled',0)",
        [],
    )
    .unwrap();
    assert!(execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
}
#[test]
fn disabled_profile_blocks_preview_and_existing_execution() {
    let (_root, _db, mut c, scan) = fixture("move");
    let preview = create_preview(&mut c, &scan, "default").unwrap();
    let mut profile = profiles(&c).unwrap().remove(0);
    profile.enabled = false;
    save_profile(&c, &profile).unwrap();
    assert!(create_preview(&mut c, &scan, "default").is_err());
    assert!(execute(
        &mut c,
        &preview.batch.id,
        &preview.batch.token,
        &[preview.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
}
#[test]
fn interrupted_atomic_move_is_reconciled_from_identity_and_hash() {
    let (root, _db, mut c, scan) = fixture("move");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let op = &p.rows[0];
    let (a, b) = current_roots(&c, op).unwrap();
    let result = secure::transfer(
        secure::Transfer {
            source_root: &a,
            target_root: &b,
            source: &op.source,
            target: &op.target,
            expected: op.fingerprint.as_ref().unwrap(),
            copy: false,
        },
        |receipt| {
            if receipt.stage == "done" {
                return Err("simulated interruption".into());
            }
            write_receipt(&c, &op.id, receipt, false)
        },
    );
    assert!(result.is_err());
    drop(a);
    drop(b);
    c.execute(
        "UPDATE batches SET status='interrupted' WHERE id=?1",
        [&p.batch.id],
    )
    .unwrap();
    let recovered = recover(&c, &p.batch.id).unwrap();
    assert_eq!(recovered.counts.get("done"), Some(&1));
    undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    assert!(root.path().join("a.pdf").exists());
}
#[test]
fn profiles_scopes_templates_and_auto_rename_are_explainable() {
    let (root, _db, mut c, scan) = fixture("copy");
    let mut r = load_rules(&c).unwrap().remove(0);
    let profile = Profile {
        id: "work".into(),
        name: "工作".into(),
        enabled: true,
        root_ids: vec!["root".into()],
        monitor_enabled: false,
        interval_seconds: 30,
    };
    save_profile(&c, &profile).unwrap();
    let mut competing = profile.clone();
    competing.id = "competing".into();
    assert!(save_profile(&c, &competing).is_err());
    assert_eq!(
        create_preview(&mut c, &scan, "work")
            .unwrap()
            .counts
            .get("unmatched"),
        Some(&1)
    );
    r.settings.profile_id = "work".into();
    r.settings.source_root_ids = vec!["root".into()];
    r.settings.conflict = Conflict::AutoRename;
    r.target_folder = "{profile}/{category}".into();
    r.rename_template = "{seq:3}_{name}".into();
    c.execute("UPDATE rules SET payload=?1", [json(&r).unwrap()])
        .unwrap();
    fs::create_dir_all(root.path().join("工作/文档")).unwrap();
    fs::write(root.path().join("工作/文档/001_a.pdf"), b"keep").unwrap();
    let p = create_preview(&mut c, &scan, "work").unwrap();
    assert_eq!(p.counts.get("ready"), Some(&1));
    assert_eq!(p.rows[0].target, "工作\\文档\\001_a (2).pdf");
    assert_eq!(p.rows[0].matched_rules, vec!["PDF"]);
    assert_eq!(
        fs::read(root.path().join("工作/文档/001_a.pdf")).unwrap(),
        b"keep"
    );
}
#[test]
fn expiration_cancellation_and_authorization_revocation_are_enforced() {
    let (root, _db, mut c, scan) = fixture("move");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let mut b = p.batch.clone();
    b.expires_at = 0;
    c.execute(
        "UPDATE batches SET payload=?1 WHERE id=?2",
        params![json(&b).unwrap(), b.id],
    )
    .unwrap();
    assert!(execute(
        &mut c,
        &b.id,
        &b.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(true),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.batch.status, "cancelled");
    assert!(root.path().join("a.pdf").exists());
    let p = create_preview(&mut c, &scan, "default").unwrap();
    set_access(&c, "root", "readOnly", true).unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("failed"), Some(&1));
    assert!(root.path().join("a.pdf").exists());
}
#[test]
fn junction_inserted_after_preview_never_receives_files() {
    let (root, _db, mut c, scan) = fixture("move");
    let outside = tempfile::tempdir().unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let result = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(root.path().join("docs"))
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(result.status.success());
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("failed"), Some(&1));
    assert!(root.path().join("a.pdf").exists());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    fs::remove_dir(root.path().join("docs")).unwrap();
}
#[test]
fn copy_undo_preserves_source_and_rejects_modified_copy() {
    let (root, _db, mut c, scan) = fixture("copy");
    let p = create_preview(&mut c, &scan, "default").unwrap();
    execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(undo(&mut c, &p.batch.id, &p.batch.token, false, |_| {}).is_err());
    fs::write(root.path().join("docs/new_a.pdf"), b"edited copy").unwrap();
    let result = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    assert_eq!(result.batch.status, "partialUndo");
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"original-content"
    );
    assert_eq!(
        fs::read(root.path().join("docs/new_a.pdf")).unwrap(),
        b"edited copy"
    );
}
#[test]
fn execute_mid_file_pause_and_resume_preserves_ready_state_and_completes_cleanly() {
    let (root, _db, mut c, _scan) = fixture("copy");
    let big = vec![0x3Cu8; 4 * 1024 * 1024]; // 4 MiB copy spans multiple 256 KiB chunks
    fs::write(root.path().join("big.pdf"), &big).unwrap();
    let scan = core::scan(root.path(), "root".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let big_op = p
        .rows
        .iter()
        .find(|r| r.source == "big.pdf")
        .unwrap()
        .id
        .clone();
    let cancel = AtomicBool::new(false);
    let pause = AtomicBool::new(false);
    let mut saw_byte_progress = false;
    let paused = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        std::slice::from_ref(&big_op),
        &cancel,
        Some(&pause),
        |prog| {
            if prog.phase == "copying" && prog.file_bytes_done > 0 {
                saw_byte_progress = true;
                pause.store(true, Ordering::Relaxed);
            }
        },
    )
    .unwrap();
    assert!(saw_byte_progress);
    assert_eq!(paused.batch.status, "paused");
    assert_eq!(paused.counts.get("failed").copied().unwrap_or(0), 0);
    assert_eq!(paused.counts.get("done").copied().unwrap_or(0), 0);
    assert!(!root.path().join("docs/new_big.pdf").exists());

    // Resume cleanly without any leftover .part or failure state.
    pause.store(false, Ordering::Relaxed);
    let ids = resume_ids(&c, &p.batch.id).unwrap();
    assert_eq!(ids, vec![big_op]);
    let done = execute_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &cancel,
        Some(&pause),
        |_| {},
    )
    .unwrap();
    assert_eq!(done.batch.status, "completed");
    assert_eq!(done.counts.get("done").copied().unwrap_or(0), 1);
    assert_eq!(
        fs::read(root.path().join("docs/new_big.pdf"))
            .unwrap()
            .len(),
        big.len()
    );
}
#[test]
#[ignore = "TEMP和项目work须位于不同卷；使用cross_volume过滤器单独运行"]
fn cross_volume_move_and_undo_preserve_content_and_modified_time() {
    let (root, _db, mut c, scan) = fixture("move");
    let work = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("work");
    fs::create_dir_all(&work).unwrap();
    let target = tempfile::tempdir_in(work).unwrap();
    let source_guard = secure::pin_root(root.path()).unwrap();
    let target_guard = secure::pin_root(target.path()).unwrap();
    assert_ne!(
        source_guard.fingerprint.id.split(':').next(),
        target_guard.fingerprint.id.split(':').next(),
        "跨卷测试前置不足：TEMP与项目work实际处于同一卷，不能记为跨卷通过"
    );
    eprintln!(
        "跨卷验证：{} -> {}",
        source_guard.fingerprint.id, target_guard.fingerprint.id
    );
    drop((source_guard, target_guard));
    c.execute(
        "INSERT INTO roots VALUES('target',?1,'target')",
        [target.path().to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "target", "readWrite", true).unwrap();
    let mut r = load_rules(&c).unwrap().remove(0);
    r.settings.target_root_id = Some("target".into());
    c.execute("UPDATE rules SET payload=?1", [json(&r).unwrap()])
        .unwrap();
    let before = fs::metadata(root.path().join("a.pdf"))
        .unwrap()
        .modified()
        .unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let result = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &[p.rows[0].id.clone()],
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.counts.get("done"), Some(&1), "{:?}", result.rows);
    assert!(!root.path().join("a.pdf").exists());
    assert_eq!(
        fs::read(target.path().join("docs/new_a.pdf")).unwrap(),
        b"original-content"
    );
    let result = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    assert_eq!(result.counts.get("undone"), Some(&1), "{:?}", result.rows);
    assert_eq!(
        fs::metadata(root.path().join("a.pdf"))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
    assert_eq!(
        fs::read(root.path().join("a.pdf")).unwrap(),
        b"original-content"
    );
    assert!(!target.path().join("docs/new_a.pdf").exists());
}

#[test]
fn bulk_1000_files_same_volume_preview_move_and_undo_is_fast_and_exact() {
    let dir = tempfile::tempdir().unwrap();
    let src_dir = dir.path().join("手机图");
    let dst_dir = dir.path().join("图片");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();
    let large_payload = vec![0x42u8; 320 * 1024]; // 320 KiB (> 256 KiB fast-hash threshold)
    for i in 0..1000 {
        let path = src_dir.join(format!("Screenshot_2026_{i:04}.jpg"));
        if i < 50 {
            fs::write(&path, &large_payload).unwrap();
        } else {
            fs::write(&path, format!("photo-{i}")).unwrap();
        }
    }
    let db_path = dir.path().join("perf.db");
    let mut c = Connection::open(&db_path).unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-16000; PRAGMA temp_store=MEMORY;",
    )
    .unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('src',?1,'手机图')",
        [src_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO roots VALUES('dst',?1,'图片')",
        [dst_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "src", "readWrite", true).unwrap();
    set_access(&c, "dst", "readWrite", true).unwrap();
    let rule = serde_json::json!({
        "id": "r-bulk",
        "name": "手机图归档",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "fileType", "value": "image"},
        "targetRootId": "dst",
        "targetFolder": ".",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "autoRename"
    });
    c.execute("INSERT INTO rules VALUES('r-bulk',?1)", [rule.to_string()])
        .unwrap();

    let scan = core::scan(&src_dir, "src".into(), &AtomicBool::new(false)).unwrap();
    let t_preview = std::time::Instant::now();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let preview_ms = t_preview.elapsed().as_millis();
    assert_eq!(p.counts.get("ready"), Some(&1000));

    let all_ids: Vec<String> = {
        let mut q = c
            .prepare(
                "SELECT id FROM operations WHERE batch_id=?1 AND state='ready' ORDER BY position",
            )
            .unwrap();
        q.query_map([&p.batch.id], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    assert_eq!(all_ids.len(), 1000);

    let t_exec = std::time::Instant::now();
    let res = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &all_ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let exec_ms = t_exec.elapsed().as_millis();
    assert_eq!(res.counts.get("done"), Some(&1000));
    assert_eq!(fs::read_dir(&src_dir).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&dst_dir).unwrap().count(), 1000);

    let t_undo = std::time::Instant::now();
    let undone = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    let undo_ms = t_undo.elapsed().as_millis();
    assert_eq!(undone.counts.get("undone"), Some(&1000));
    assert_eq!(fs::read_dir(&src_dir).unwrap().count(), 1000);
    assert_eq!(fs::read_dir(&dst_dir).unwrap().count(), 0);
    eprintln!(
        "[PERF 1000 files] preview={}ms execute={}ms undo={}ms",
        preview_ms, exec_ms, undo_ms
    );
}

#[test]
fn undo_blocks_deleted_or_recreated_source_by_default_and_rescues_when_explicitly_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let src_dir = dir.path().join("手机图");
    let dst_dir = dir.path().join("图片");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();
    fs::write(src_dir.join("a.jpg"), b"photo-a").unwrap();
    fs::write(src_dir.join("b.jpg"), b"photo-b").unwrap();

    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('src',?1,'手机图')",
        [src_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO roots VALUES('dst',?1,'图片')",
        [dst_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "src", "readWrite", true).unwrap();
    set_access(&c, "dst", "readWrite", true).unwrap();
    let rule = serde_json::json!({
        "id": "r1",
        "name": "移动图片",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "extension", "value": "jpg"},
        "targetRootId": "dst",
        "targetFolder": ".",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip"
    });
    c.execute("INSERT INTO rules VALUES('r1',?1)", [rule.to_string()])
        .unwrap();

    let scan = core::scan(&src_dir, "src".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids: Vec<String> = p.rows.iter().map(|r| r.id.clone()).collect();
    let executed = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(executed.counts.get("done"), Some(&2));
    assert_eq!(fs::read_dir(&src_dir).unwrap().count(), 0);

    // User deletes the now-empty top-level source folder `手机图`.
    fs::remove_dir(&src_dir).unwrap();
    assert!(!src_dir.exists());

    // 1. Preflight detects `missing` with `can_recreate = true` and `role == "source"`.
    let pre = undo_preflight(&c, &p.batch.id).unwrap();
    assert!(!pre.ready);
    assert_eq!(pre.issues.len(), 1);
    assert_eq!(pre.issues[0].role, "source");
    assert_eq!(pre.issues[0].kind, "missing");
    assert!(pre.issues[0].can_recreate);

    // 2. Default strict undo MUST refuse without mutating files in `图片`.
    let blocked = undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
    assert_eq!(blocked.batch.status, "partialUndo");
    assert_eq!(blocked.counts.get("done"), Some(&2));
    assert_eq!(blocked.counts.get("undone").copied().unwrap_or(0), 0);
    assert!(dst_dir.join("a.jpg").exists());
    assert!(dst_dir.join("b.jpg").exists());

    // 3. Confirmed rescue undo safely recreates `手机图` and moves the exact 2 files back.
    let rescued =
        undo_with_options(&mut c, &p.batch.id, &p.batch.token, true, true, |_| {}).unwrap();
    assert_eq!(rescued.batch.status, "undone");
    assert_eq!(rescued.counts.get("undone"), Some(&2));
    assert_eq!(fs::read(src_dir.join("a.jpg")).unwrap(), b"photo-a");
    assert_eq!(fs::read(src_dir.join("b.jpg")).unwrap(), b"photo-b");
    assert!(!dst_dir.join("a.jpg").exists());
    assert!(!dst_dir.join("b.jpg").exists());
}

#[test]
fn undo_preflight_checks_target_root_and_undo_controlled_supports_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let src_dir = dir.path().join("源目录");
    let dst_dir = dir.path().join("目标目录");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();
    fs::write(src_dir.join("1.jpg"), b"one").unwrap();
    fs::write(src_dir.join("2.jpg"), b"two").unwrap();
    fs::write(src_dir.join("3.jpg"), b"three").unwrap();

    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('src',?1,'源目录')",
        [src_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO roots VALUES('dst',?1,'目标目录')",
        [dst_dir.to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "src", "readWrite", true).unwrap();
    set_access(&c, "dst", "readWrite", true).unwrap();
    let rule = serde_json::json!({
        "id": "r1",
        "name": "移动图片",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "extension", "value": "jpg"},
        "targetRootId": "dst",
        "targetFolder": ".",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip"
    });
    c.execute("INSERT INTO rules VALUES('r1',?1)", [rule.to_string()])
        .unwrap();

    let scan = core::scan(&src_dir, "src".into(), &AtomicBool::new(false)).unwrap();
    let p = create_preview(&mut c, &scan, "default").unwrap();
    let ids: Vec<String> = p.rows.iter().map(|r| r.id.clone()).collect();
    let executed = execute(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        &ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(executed.counts.get("done"), Some(&3));

    // Downgrade target root to readOnly -> preflight must flag target readonly (cannot auto-rescue).
    set_access(&c, "dst", "readOnly", true).unwrap();
    let pre_ro = undo_preflight(&c, &p.batch.id).unwrap();
    assert!(!pre_ro.ready);
    assert_eq!(pre_ro.issues.len(), 1);
    assert_eq!(pre_ro.issues[0].role, "target");
    assert_eq!(pre_ro.issues[0].kind, "readonly");
    assert!(!pre_ro.issues[0].can_recreate);
    assert!(!pre_ro.issues[0].can_accept_replaced);

    // Restore target root write access -> preflight is ready again.
    set_access(&c, "dst", "readWrite", true).unwrap();
    let pre_ok = undo_preflight(&c, &p.batch.id).unwrap();
    assert!(pre_ok.ready);

    // Cancel after the first file starts -> partialUndo with remaining files cleanly untouched.
    let cancel = AtomicBool::new(false);
    let mut progress_events = 0usize;
    let partial = undo_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        true,
        false,
        Some(&cancel),
        |prog| {
            progress_events += 1;
            if prog.state == "undoing" {
                cancel.store(true, Ordering::SeqCst);
            }
        },
    )
    .unwrap();
    assert!(progress_events >= 1);
    assert_eq!(partial.batch.status, "partialUndo");
    assert_eq!(partial.counts.get("undone"), Some(&1));
    assert_eq!(partial.counts.get("done"), Some(&2));

    // Re-running undo finishes the remaining 2 files cleanly.
    let finished = undo_controlled(
        &mut c,
        &p.batch.id,
        &p.batch.token,
        true,
        false,
        Some(&AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(finished.batch.status, "undone");
    assert_eq!(finished.counts.get("undone"), Some(&3));
    assert_eq!(fs::read_dir(&src_dir).unwrap().count(), 3);
    assert_eq!(fs::read_dir(&dst_dir).unwrap().count(), 0);
}

#[test]
fn case_only_rename_history_filters_and_wedged_undoing_recovery() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("REPORT.PDF"), b"case-content").unwrap();
    fs::write(dir.path().join("ignore.txt"), b"other").unwrap();

    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('r',?1,'测试')",
        [dir.path().to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "r", "readWrite", true).unwrap();
    let rule = serde_json::json!({
        "id": "r-case",
        "name": "小写改名",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "extension", "value": "pdf"},
        "targetRootId": "r",
        "targetFolder": ".",
        "renameTemplate": "{filename|lower}.{extension|lower}",
        "action": "rename",
        "conflict": "skip"
    });
    c.execute("INSERT INTO rules VALUES('r-case',?1)", [rule.to_string()])
        .unwrap();

    let scan = core::scan(dir.path(), "r".into(), &AtomicBool::new(false)).unwrap();
    let preview = create_preview(&mut c, &scan, "default").unwrap();
    let pdf_op = preview
        .rows
        .iter()
        .find(|row| row.source == "REPORT.PDF")
        .expect("pdf op");
    assert_eq!(pdf_op.state, "ready");
    assert_eq!(pdf_op.target, "report.pdf");

    let exec = execute(
        &mut c,
        &preview.batch.id,
        &preview.batch.token,
        std::slice::from_ref(&pdf_op.id),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(exec.counts.get("done"), Some(&1));

    // Verify new history_* filter modes return exact subsets
    let done_page = search_page(&c, &preview.batch.id, 0, 50, "history_done", "").unwrap();
    assert_eq!(done_page.total, 1);
    assert_eq!(done_page.rows[0].state, "done");
    let unmatched_page =
        search_page(&c, &preview.batch.id, 0, 50, "history_unmatched", "").unwrap();
    assert_eq!(unmatched_page.total, 1);
    assert_eq!(unmatched_page.rows[0].state, "unmatched");
    let attention_page =
        search_page(&c, &preview.batch.id, 0, 50, "history_attention", "").unwrap();
    assert_eq!(attention_page.total, 0);

    // Simulate a wedged undo on a cross-subfolder move where reverse never landed and original receipt is intact
    let sub_dir = tempfile::tempdir().unwrap();
    let sub_root = sub_dir.path();
    fs::write(sub_root.join("doc.pdf"), b"wedged-undo").unwrap();
    c.execute(
        "INSERT INTO roots VALUES('r2',?1,'恢复测试')",
        [sub_root.to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "r2", "readWrite", true).unwrap();
    let move_rule = serde_json::json!({
        "id": "r-move",
        "name": "归档",
        "enabled": true,
        "priority": 10,
        "condition": {"type": "extension", "value": "pdf"},
        "targetRootId": "r2",
        "targetFolder": "Archive",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip"
    });
    c.execute("DELETE FROM rules", []).unwrap();
    c.execute(
        "INSERT INTO rules VALUES('r-move',?1)",
        [move_rule.to_string()],
    )
    .unwrap();
    let scan2 = core::scan(sub_root, "r2".into(), &AtomicBool::new(false)).unwrap();
    let p2 = create_preview(&mut c, &scan2, "default").unwrap();
    let id2 = p2.rows[0].id.clone();
    execute(
        &mut c,
        &p2.batch.id,
        &p2.batch.token,
        std::slice::from_ref(&id2),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let orig_receipt_json: String = c
        .query_row("SELECT receipt FROM operations WHERE id=?1", [&id2], |r| {
            r.get(0)
        })
        .unwrap();
    let mut wedged_rev: Receipt = serde_json::from_str(&orig_receipt_json).unwrap();
    std::mem::swap(&mut wedged_rev.source, &mut wedged_rev.target);
    std::mem::swap(&mut wedged_rev.source_root, &mut wedged_rev.target_root);
    wedged_rev.stage = "renaming".into();
    c.execute(
        "UPDATE operations SET state='undoing', undo_receipt=?1 WHERE id=?2",
        params![serde_json::to_string(&wedged_rev).unwrap(), id2],
    )
    .unwrap();
    c.execute(
        "UPDATE batches SET status='undoing' WHERE id=?1",
        [&p2.batch.id],
    )
    .unwrap();
    recover(&c, &p2.batch.id).unwrap();
    let recovered_state: String = c
        .query_row("SELECT state FROM operations WHERE id=?1", [&id2], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(recovered_state, "done");
}

#[cfg(windows)]
#[test]
fn subfolder_modes_protect_and_atomically_move_undo_whole_folders() {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // 1. Top-level file + unpacked portable app folder + existing target folder + nested authorized root
    fs::write(root.join("loose.pdf"), b"top-pdf").unwrap();
    let app_dir = root.join("chrome-headless-shell-win64");
    fs::create_dir_all(app_dir.join("hyphen-data")).unwrap();
    fs::write(app_dir.join("chrome.exe"), b"binary-payload").unwrap();
    fs::write(app_dir.join("hyphen-data/hyph-mn-cyrl.hyb"), b"hyphen-data").unwrap();
    fs::write(app_dir.join("hyphen-data/inside.pdf"), b"inside-pdf").unwrap();

    // Existing target directory and nested authorized root
    fs::create_dir_all(root.join("历史归档")).unwrap();
    let nested_auth = root.join("nested_auth");
    fs::create_dir_all(&nested_auth).unwrap();
    fs::write(nested_auth.join("keep.txt"), b"auth").unwrap();

    // Active project whose top-level folder is old, but a deep file was just edited now
    let active_proj = root.join("active_proj");
    fs::create_dir_all(active_proj.join("src")).unwrap();
    fs::write(active_proj.join("src/main.rs"), b"fresh").unwrap();

    // Helper to age a file or directory to 90 days ago on Windows
    let old_time = SystemTime::now() - Duration::from_secs(90 * 86400);
    let set_old = |p: &Path| {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        };
        let f = fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)
            .unwrap();
        f.set_modified(old_time).unwrap();
    };
    for p in [
        root.join("loose.pdf"),
        app_dir.join("chrome.exe"),
        app_dir.join("hyphen-data/hyph-mn-cyrl.hyb"),
        app_dir.join("hyphen-data/inside.pdf"),
        app_dir.join("hyphen-data"),
        app_dir.clone(),
        root.join("历史归档"),
        nested_auth.join("keep.txt"),
        nested_auth.clone(),
        active_proj.clone(),
    ] {
        set_old(&p);
    }
    // Re-touch deep file in active_proj so its subtree modified is fresh
    fs::write(active_proj.join("src/main.rs"), b"fresh-now").unwrap();

    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('dl',?1,'Downloads')",
        [root.to_string_lossy().as_ref()],
    )
    .unwrap();
    c.execute(
        "INSERT INTO roots VALUES('nested',?1,'NestedAuth')",
        [nested_auth.to_string_lossy().as_ref()],
    )
    .unwrap();
    set_access(&c, "dl", "readWrite", true).unwrap();
    set_access(&c, "nested", "readOnly", true).unwrap();

    // --- Part A: TopLevelOnly must NEVER touch inside.pdf inside chrome-headless-shell-win64 ---
    let top_only_rule = serde_json::json!({
        "id": "r-top",
        "name": "仅顶层PDF",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "extension", "value": "pdf"},
        "targetRootId": "dl",
        "targetFolder": "文档",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip",
        "subfolderMode": "topLevelOnly"
    });
    c.execute(
        "INSERT INTO rules VALUES('r-top',?1)",
        [top_only_rule.to_string()],
    )
    .unwrap();
    let scan = core::scan(root, "dl".into(), &AtomicBool::new(false)).unwrap();
    let p_top = create_preview(&mut c, &scan, "default").unwrap();
    let ready_top: Vec<_> = p_top.rows.iter().filter(|r| r.state == "ready").collect();
    assert_eq!(ready_top.len(), 1);
    assert_eq!(ready_top[0].source, "loose.pdf");
    assert!(!ready_top[0].directory);

    // --- Part B: TopLevelWithFolders moves whole app_dir atomically and protects boundaries ---
    c.execute("DELETE FROM rules", []).unwrap();
    let whole_folder_rule = serde_json::json!({
        "id": "r-old",
        "name": "历史旧文件归档",
        "enabled": true,
        "priority": 100,
        "condition": {"type": "olderThanDays", "value": 30},
        "targetRootId": "dl",
        "targetFolder": "历史归档/{year}",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip",
        "subfolderMode": "topLevelWithFolders"
    });
    c.execute(
        "INSERT INTO rules VALUES('r-old',?1)",
        [whole_folder_rule.to_string()],
    )
    .unwrap();
    let p_whole = create_preview(&mut c, &scan, "default").unwrap();

    // chrome-headless-shell-win64 must be ONE ready directory operation; its children must NOT appear separately
    let app_op = p_whole
        .rows
        .iter()
        .find(|r| r.source == "chrome-headless-shell-win64")
        .expect("whole folder op");
    assert!(app_op.directory);
    assert_eq!(app_op.state, "ready");
    assert!(app_op.target.starts_with("历史归档\\"));
    assert!(app_op.target.ends_with("\\chrome-headless-shell-win64"));
    assert!(!p_whole
        .rows
        .iter()
        .any(|r| r.source.contains("hyph-mn-cyrl.hyb")));

    // Existing target root `历史归档` must be skipped to prevent self-nesting
    let archive_op = p_whole
        .rows
        .iter()
        .find(|r| r.source == "历史归档")
        .expect("archive skip op");
    assert_eq!(archive_op.state, "skipped");

    // Independently authorized nested root `nested_auth` must be blocked
    let nested_op = p_whole
        .rows
        .iter()
        .find(|r| r.source == "nested_auth")
        .expect("nested auth blocked op");
    assert_eq!(nested_op.state, "blocked");

    // active_proj has a freshly modified deep file -> must NOT be archived!
    assert!(!p_whole
        .rows
        .iter()
        .any(|r| r.source == "active_proj" && r.state == "ready"));

    // Execute ready ops (loose.pdf + whole chrome-headless-shell-win64)
    let ready_ids: Vec<String> = p_whole
        .rows
        .iter()
        .filter(|r| r.state == "ready")
        .map(|r| r.id.clone())
        .collect();
    assert_eq!(ready_ids.len(), 2);
    let exec = execute(
        &mut c,
        &p_whole.batch.id,
        &p_whole.batch.token,
        &ready_ids,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(exec.counts.get("done"), Some(&2));
    assert!(!app_dir.exists());
    let moved_app = root.join(&app_op.target);
    assert_eq!(
        fs::read(moved_app.join("hyphen-data/hyph-mn-cyrl.hyb")).unwrap(),
        b"hyphen-data"
    );
    assert_eq!(
        fs::read(moved_app.join("chrome.exe")).unwrap(),
        b"binary-payload"
    );
    assert_eq!(app_op.file_count, 3);
    assert_eq!(app_op.preview_children.len(), 3);

    // Strict folder undo integrity: adding a new file inside the moved folder MUST block automatic undo!
    let extra_file = moved_app.join("user_added_later.txt");
    fs::write(&extra_file, b"keep-me").unwrap();
    let blocked_undo = undo_controlled(
        &mut c,
        &p_whole.batch.id,
        &p_whole.batch.token,
        true,
        false,
        None,
        |_| {},
    )
    .unwrap();
    assert_eq!(blocked_undo.batch.status, "partialUndo");
    // The moved folder stayed safely in place (not moved back with user's new file!)
    assert!(moved_app.exists());
    assert!(extra_file.exists());
    let undo_err: String = c
        .query_row(
            "SELECT error FROM operations WHERE id=?1",
            [&app_op.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        undo_err.contains("项目数量已变化"),
        "unexpected undo error: {undo_err}"
    );
    // Once the extra file is removed, undo succeeds cleanly and restores the entire folder!
    fs::remove_file(&extra_file).unwrap();

    // Undo restores the entire folder atomically back to Downloads!
    let pre = undo_preflight(&c, &p_whole.batch.id).unwrap();
    assert!(pre.ready);
    let undone = undo_controlled(
        &mut c,
        &p_whole.batch.id,
        &p_whole.batch.token,
        true,
        false,
        None,
        |_| {},
    )
    .unwrap();
    assert_eq!(undone.batch.status, "undone");
    assert_eq!(undone.counts.get("undone"), Some(&2));
    assert!(!moved_app.exists());
    assert_eq!(
        fs::read(app_dir.join("hyphen-data/hyph-mn-cyrl.hyb")).unwrap(),
        b"hyphen-data"
    );
    assert_eq!(
        fs::read(app_dir.join("chrome.exe")).unwrap(),
        b"binary-payload"
    );
    assert_eq!(fs::read(root.join("loose.pdf")).unwrap(), b"top-pdf");

    // --- Part C: Priority-respecting parent-child mutual exclusion ---
    // Higher-priority recursive PDF rule (200) vs lower-priority whole-folder archive rule (100):
    // whole-folder op for chrome-headless-shell-win64 MUST be marked conflict citing the higher rule!
    let hi_pdf_rule = serde_json::json!({
        "id": "r-hi-pdf",
        "name": "高优PDF递归",
        "enabled": true,
        "priority": 200,
        "condition": {"type": "extension", "value": "pdf"},
        "targetRootId": "dl",
        "targetFolder": "文档",
        "renameTemplate": "{name}",
        "action": "move",
        "conflict": "skip",
        "subfolderMode": "recursiveFiles"
    });
    c.execute(
        "INSERT INTO rules VALUES('r-hi-pdf',?1)",
        [hi_pdf_rule.to_string()],
    )
    .unwrap();
    // Re-age app_dir after creating/removing extra_file touched its directory mtime to now
    set_old(&app_dir);
    let scan_after = core::scan(root, "dl".into(), &AtomicBool::new(false)).unwrap();
    let p_conflict = create_preview(&mut c, &scan_after, "default").unwrap();
    let folder_conflict = p_conflict
        .rows
        .iter()
        .find(|r| r.source == "chrome-headless-shell-win64")
        .expect("conflicting folder op");
    assert_eq!(folder_conflict.state, "conflict");
    assert!(folder_conflict
        .reasons
        .iter()
        .any(|msg| msg.contains("高优PDF递归")));
    assert!(p_conflict
        .rows
        .iter()
        .any(|r| r.source.ends_with("inside.pdf") && r.state == "ready"));
}
