#![cfg(windows)]
use fileflow::{core, freshness, organizer, retention, rule_testing};
use rusqlite::{params, Connection};
use std::{fs, sync::atomic::AtomicBool};

fn fixture() -> (tempfile::TempDir, Connection, core::Rule) {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("原件.pdf"), b"old").unwrap();
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON;CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id) ON DELETE CASCADE,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    organizer::init(&c).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('r',?1,'测试')",
        [root.path().to_string_lossy().as_ref()],
    )
    .unwrap();
    let rule = serde_json::from_value(serde_json::json!({"id":"draft","name":"未保存草稿","enabled":false,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"归档","renameTemplate":"{stem}.{ext}","action":"copy"})).unwrap();
    (root, c, rule)
}
fn store_full(c: &Connection, root: &std::path::Path) -> core::Scan {
    let scan = core::scan(root, "r".into(), &AtomicBool::new(false)).unwrap();
    c.execute(
        "INSERT INTO scans VALUES(?1,'r',?2,?3)",
        params![
            scan.id,
            serde_json::to_string(&scan).unwrap(),
            scan.timestamp
        ],
    )
    .unwrap();
    retention::tag_scan(c, &scan.id, "full", "regular").unwrap();
    scan
}
#[test]
fn draft_test_reads_new_modified_deleted_files_without_saving_or_mutating() {
    let (root, c, rule) = fixture();
    store_full(&c, root.path());
    fs::remove_file(root.path().join("原件.pdf")).unwrap();
    fs::write(root.path().join("新增.pdf"), b"new data").unwrap();
    let mut cache = rule_testing::Sessions::default();
    let id = cache.insert(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).unwrap());
    let p = cache.page(&c, "r", &rule, &id, 0, "all").unwrap();
    assert_eq!(p.matched, 1);
    assert_eq!(p.rows[0].operation.source, "新增.pdf");
    assert_eq!(p.rows[0].operation.size, 8);
    assert_eq!(p.rows[0].operation.state, "blocked"); // read-only root stays read-only
    assert_eq!(
        c.query_row("SELECT count(*) FROM rules", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        c.query_row("SELECT count(*) FROM scans", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        1
    );
    assert!(!root.path().join("归档").exists());
    fs::write(root.path().join("新增.pdf"), b"changed").unwrap();
    let id = cache.insert(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).unwrap());
    assert_eq!(
        cache.page(&c, "r", &rule, &id, 0, "all").unwrap().rows[0]
            .operation
            .size,
        7
    );
}
#[test]
fn rule_paging_and_filtering_keep_one_result_until_explicit_refresh() {
    let (root, c, rule) = fixture();
    for i in 0..110 {
        fs::write(root.path().join(format!("{i:03}.pdf")), b"a").unwrap();
    }
    fs::write(root.path().join("非匹配.txt"), b"b").unwrap();
    let mut cache = rule_testing::Sessions::default();
    let id = cache.insert(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).unwrap());
    let first = cache.page(&c, "r", &rule, &id, 0, "all").unwrap();
    assert_eq!(first.total, 112);
    fs::write(root.path().join("后来.pdf"), b"late").unwrap();
    fs::remove_file(root.path().join("原件.pdf")).unwrap();
    let second = cache.page(&c, "r", &rule, &id, 100, "all").unwrap();
    assert_eq!(second.total, 112);
    assert_eq!(second.rows.len(), 12);
    assert_eq!(second.test_id, first.test_id);
    assert!(!second.rows.iter().any(|r| r.operation.source == "后来.pdf"));
    assert_eq!(
        cache
            .page(&c, "r", &rule, &id, 0, "unmatched")
            .unwrap()
            .total,
        1
    );
    assert!(cache.page(&c, "r", &rule, "bad-id", 0, "all").is_err());
    let mut changed = rule.clone();
    changed.name = "改动草稿".into();
    assert!(cache.page(&c, "r", &changed, &id, 0, "all").is_err());
    organizer::set_access(&c, "r", "readWrite", true).unwrap();
    assert!(cache.page(&c, "r", &rule, &id, 0, "all").is_err());
}
#[test]
fn manual_preview_regeneration_refreshes_full_directory_and_keeps_old_batch_immutable() {
    let (root, mut c, mut rule) = fixture();
    rule.enabled = true;
    c.execute(
        "INSERT INTO rules VALUES('draft',?1)",
        [serde_json::to_string(&rule).unwrap()],
    )
    .unwrap();
    let old = store_full(&c, root.path());
    let first = organizer::create_preview(&mut c, &old, "default").unwrap();
    fs::remove_file(root.path().join("原件.pdf")).unwrap();
    fs::write(root.path().join("后来.pdf"), b"new").unwrap();
    let next = organizer::regenerate_preview(&mut c, &first.batch.id).unwrap();
    assert_eq!(next.rows.len(), 1);
    assert_eq!(next.rows[0].source, "后来.pdf");
    assert_eq!(
        organizer::batch(&c, &first.batch.id).unwrap().status,
        "superseded"
    );
    assert_eq!(
        organizer::page(&c, &first.batch.id, 0, 100, "all")
            .unwrap()
            .rows[0]
            .source,
        "原件.pdf"
    );
    assert!(!root.path().join("归档").exists());
}
#[test]
fn selected_and_unknown_refresh_never_expand_to_other_files_or_new_unstable_files() {
    let (root, mut c, mut rule) = fixture();
    rule.enabled = true;
    c.execute(
        "INSERT INTO rules VALUES('draft',?1)",
        [serde_json::to_string(&rule).unwrap()],
    )
    .unwrap();
    let scan = core::scan_selected(
        root.path(),
        "r".into(),
        &[root.path().join("原件.pdf")],
        &AtomicBool::new(false),
    )
    .unwrap();
    freshness::store(&c, &scan, false).unwrap();
    let first = organizer::create_preview(&mut c, &scan, "default").unwrap();
    fs::write(root.path().join("不在投递范围.pdf"), b"other").unwrap();
    fs::write(root.path().join("原件.pdf"), b"updated").unwrap();
    let next = organizer::regenerate_preview(&mut c, &first.batch.id).unwrap();
    assert_eq!(next.rows.len(), 1);
    assert_eq!(next.rows[0].source, "原件.pdf");
    assert_eq!(next.rows[0].size, 7);
    fs::remove_file(root.path().join("原件.pdf")).unwrap();
    let empty = organizer::regenerate_preview(&mut c, &next.batch.id).unwrap();
    assert_eq!(empty.rows.len(), 0);
}
#[test]
fn refresh_requires_authorization_rejects_cancelled_and_does_not_follow_junctions() {
    let (root, c, rule) = fixture();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("外部.pdf"), b"private").unwrap();
    let link = root.path().join("链接");
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(status.status.success());
    let scan = freshness::full_scan(&c, "r", &AtomicBool::new(false)).unwrap();
    assert!(!scan.entries.iter().any(|e| e.name == "外部.pdf"));
    assert!(scan.skipped > 0);
    assert!(rule_testing::start(&c, "r", &rule, &AtomicBool::new(true)).is_err());
    assert!(freshness::full_scan(&c, "unauthorized", &AtomicBool::new(false)).is_err());
    fs::remove_dir(link).unwrap();
    c.execute("DELETE FROM roots WHERE id='r'", []).unwrap();
    assert!(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).is_err());
}

#[test]
fn execution_keeps_the_confirmed_file_set_and_rejects_changed_sources() {
    let (root, mut c, mut rule) = fixture();
    rule.enabled = true;
    organizer::set_access(&c, "r", "readWrite", true).unwrap();
    c.execute(
        "INSERT INTO rules VALUES('draft',?1)",
        [serde_json::to_string(&rule).unwrap()],
    )
    .unwrap();
    let scan = store_full(&c, root.path());
    let preview = organizer::create_preview(&mut c, &scan, "default").unwrap();
    let selected = vec![preview.rows[0].id.clone()];
    assert!(organizer::execute(
        &mut c,
        &preview.batch.id,
        "invalid-confirmation-token",
        &selected,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    fs::write(root.path().join("新增.pdf"), b"not confirmed").unwrap();
    fs::write(root.path().join("原件.pdf"), b"changed after preview").unwrap();
    let _ = organizer::execute(
        &mut c,
        &preview.batch.id,
        &preview.batch.token,
        &selected,
        &AtomicBool::new(false),
        |_| {},
    );
    assert_eq!(
        fs::read(root.path().join("原件.pdf")).unwrap(),
        b"changed after preview"
    );
    assert_eq!(
        fs::read(root.path().join("新增.pdf")).unwrap(),
        b"not confirmed"
    );
    assert!(!root.path().join("归档/原件.pdf").exists());
    assert!(!root.path().join("归档/新增.pdf").exists());
}

#[test]
fn refresh_preserves_explicit_hidden_scope_and_evicts_old_sessions_at_capacity() {
    let (root, c, rule) = fixture();
    fs::write(root.path().join(".隐藏.pdf"), b"hidden").unwrap();
    let old = store_full(&c, root.path());
    let ordinary = freshness::full_scan(&c, "r", &AtomicBool::new(false)).unwrap();
    assert!(!ordinary.entries.iter().any(|e| e.name == ".隐藏.pdf"));
    retention::tag_scan(&c, &old.id, "full", "include-special").unwrap();
    let special = freshness::full_scan(&c, "r", &AtomicBool::new(false)).unwrap();
    assert!(special.entries.iter().any(|e| e.name == ".隐藏.pdf"));
    freshness::store(&c, &special, true).unwrap();
    assert!(freshness::full_scan(&c, "r", &AtomicBool::new(false))
        .unwrap()
        .entries
        .iter()
        .any(|e| e.name == ".隐藏.pdf"));
    let mut cache = rule_testing::Sessions::default();
    let first = cache.insert(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).unwrap());
    for _ in 0..4 {
        cache.insert(rule_testing::start(&c, "r", &rule, &AtomicBool::new(false)).unwrap());
    }
    assert!(cache.page(&c, "r", &rule, &first, 0, "all").is_err());
}
