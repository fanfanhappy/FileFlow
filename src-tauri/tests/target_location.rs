#![cfg(windows)]
use fileflow::{authorization, core, freshness, organizer, target_location};
use rusqlite::{params, Connection};
use std::{fs, sync::atomic::AtomicBool};
fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
    organizer::init(&c).unwrap();
    let path = core::authorized(dir.path()).unwrap();
    c.execute(
        "INSERT INTO roots VALUES('source',?1,'来源')",
        [path.to_str().unwrap()],
    )
    .unwrap();
    (dir, c)
}
#[test]
fn unscanned_child_resolves_without_new_authorization_and_prefers_nested_root() {
    let (dir, mut c) = fixture();
    // Older imported databases may store the same root without a long-path prefix.
    c.execute(
        "UPDATE roots SET path=?1 WHERE id='source'",
        [dir.path().to_str().unwrap()],
    )
    .unwrap();
    let child = dir.path().join("中文子目录");
    fs::create_dir(&child).unwrap();
    let mut picks = target_location::Picks::default();
    let choice = picks.prepare(&c, &child).unwrap();
    assert_eq!(choice.root_id.as_deref(), Some("source"));
    assert_eq!(choice.folder, "中文子目录");
    assert_eq!(choice.access.as_deref(), Some("readOnly"));
    let existing = picks.authorize(&mut c, &choice.ticket, true).unwrap();
    assert_eq!(existing.root_id.as_deref(), Some("source"));
    assert_eq!(organizer::roots(&c).unwrap().len(), 1);
    assert_eq!(
        c.query_row("SELECT count(*) FROM scans", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        0
    );
    c.execute(
        "INSERT INTO roots VALUES('nested',?1,'嵌套')",
        [core::authorized(&child).unwrap().to_str().unwrap()],
    )
    .unwrap();
    let choice = picks.prepare(&c, &child).unwrap();
    assert_eq!(choice.root_id.as_deref(), Some("nested"));
    assert_eq!(choice.folder, ".");
}
#[test]
fn new_target_requires_consent_stays_readonly_and_cancelled_ticket_cannot_authorize() {
    let (_dir, mut c) = fixture();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("原文件.txt"), b"unchanged").unwrap();
    let mut picks = target_location::Picks::default();
    let choice = picks.prepare(&c, outside.path()).unwrap();
    assert!(choice.root_id.is_none());
    assert!(picks.authorize(&mut c, &choice.ticket, false).is_err());
    assert_eq!(organizer::roots(&c).unwrap().len(), 1);
    picks.discard(&choice.ticket);
    assert!(picks.authorize(&mut c, &choice.ticket, true).is_err());
    let choice = picks.prepare(&c, outside.path()).unwrap();
    let added = picks.authorize(&mut c, &choice.ticket, true).unwrap();
    assert_eq!(added.access.as_deref(), Some("readOnly"));
    assert_eq!(organizer::roots(&c).unwrap().len(), 2);
    assert!(picks.authorize(&mut c, &choice.ticket, true).is_err());
    assert_eq!(authorization::audit(&c).unwrap()[0].action, "add");
    assert_eq!(
        fs::read(outside.path().join("原文件.txt")).unwrap(),
        b"unchanged"
    );
}
#[test]
fn selected_directory_replacement_and_junction_are_rejected() {
    let (_dir, mut c) = fixture();
    let outside = tempfile::tempdir().unwrap();
    let chosen = outside.path().join("目标");
    fs::create_dir(&chosen).unwrap();
    let mut picks = target_location::Picks::default();
    let choice = picks.prepare(&c, &chosen).unwrap();
    fs::rename(&chosen, outside.path().join("原目录")).unwrap();
    fs::create_dir(&chosen).unwrap();
    assert!(picks.authorize(&mut c, &choice.ticket, true).is_err());
    assert_eq!(organizer::roots(&c).unwrap().len(), 1);
    let link = outside.path().join("链接");
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&chosen)
        .output()
        .unwrap();
    assert!(status.status.success());
    assert!(picks.prepare(&c, &link).is_err());
    fs::remove_dir(link).unwrap();
}
#[test]
fn grant_invalidates_preview_and_rebuild_preserves_original_selected_scope() {
    let (dir, mut c) = fixture();
    let outside = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("投递.pdf"), b"selected").unwrap();
    fs::write(dir.path().join("其他.pdf"), b"excluded").unwrap();
    let mut picks = target_location::Picks::default();
    let picked = picks.prepare(&c, outside.path()).unwrap();
    let added = picks.authorize(&mut c, &picked.ticket, true).unwrap();
    let target_id = added.root_id.unwrap();
    let rule = serde_json::json!({"id":"rule-stable-id","name":"中文规则","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"action":"copy","targetRootId":target_id,"targetFolder":"归档","renameTemplate":"{stem}.{ext}"});
    c.execute(
        "INSERT INTO rules VALUES('rule-stable-id',?1)",
        [rule.to_string()],
    )
    .unwrap();
    let scan = core::scan_selected(
        dir.path(),
        "source".into(),
        &[dir.path().join("投递.pdf")],
        &AtomicBool::new(false),
    )
    .unwrap();
    freshness::store(&c, &scan, false).unwrap();
    let first = organizer::create_preview(&mut c, &scan, "default").unwrap();
    assert_eq!(first.rows.len(), 1);
    assert_eq!(first.rows[0].state, "blocked");
    assert_eq!(first.rows[0].rule_id, "rule-stable-id");
    let review = authorization::overview(&c)
        .unwrap()
        .into_iter()
        .find(|r| r.root.id == target_id)
        .unwrap();
    let selection = authorization::Selection {
        id: target_id.clone(),
        token: review.token,
    };
    assert!(target_location::grant(&mut c, &selection, false).is_err());
    assert!(target_location::grant(
        &mut c,
        &authorization::Selection {
            id: target_id,
            token: "stale".into()
        },
        true
    )
    .is_err());
    let changed = target_location::grant(&mut c, &selection, true).unwrap();
    assert!(changed.invalidated_batches.contains(&first.batch.id));
    assert_eq!(
        organizer::batch(&c, &first.batch.id).unwrap().status,
        "discarded"
    );
    assert!(organizer::rebuild_preview(&mut c, &first.batch.id, Some("wrong")).is_err());
    let next =
        organizer::rebuild_preview(&mut c, &first.batch.id, Some(&first.batch.token)).unwrap();
    assert_eq!(next.rows.len(), 1);
    assert_eq!(next.rows[0].source, "投递.pdf");
    assert_eq!(next.rows[0].state, "ready");
    assert_ne!(next.batch.token, first.batch.token);
    assert!(!outside.path().join("归档").exists());
    assert_eq!(fs::read(dir.path().join("投递.pdf")).unwrap(), b"selected");
    c.execute(
        "UPDATE batches SET status='completed' WHERE id=?1",
        params![next.batch.id],
    )
    .unwrap();
    assert!(organizer::rebuild_preview(&mut c, &next.batch.id, Some(&next.batch.token)).is_err());
}
