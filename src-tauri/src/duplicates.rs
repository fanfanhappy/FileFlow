use crate::{
    core::{self, Rule, Scan},
    organizer,
    secure::{self, Fingerprint},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFile {
    pub path: String,
    pub fingerprint: Fingerprint,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub hash: String,
    pub size: u64,
    pub files: Vec<DuplicateFile>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct NameFile {
    pub path: String,
    pub size: u64,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct NameGroup {
    pub name: String,
    pub files: Vec<NameFile>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub root_id: String,
    pub root_identity: String,
    #[serde(default)]
    pub name_groups: Vec<NameGroup>,
    pub scan_id: String,
    pub created_at: u64,
    pub cancelled: bool,
    pub groups: Vec<Group>,
    pub warnings: Vec<String>,
    pub files_hashed: u64,
    pub bytes_hashed: u64,
}
#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub files_hashed: u64,
    pub candidates: u64,
    pub bytes_hashed: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub name_groups: Vec<NameGroup>,
    pub name_group_count: usize,
    pub id: String,
    pub root_id: String,
    pub created_at: u64,
    pub cancelled: bool,
    pub groups: Vec<Group>,
    pub total: u64,
    pub offset: u64,
    pub reclaimable_bytes: u64,
    pub warnings: Vec<String>,
    pub files_hashed: u64,
    pub bytes_hashed: u64,
}
pub fn page(report: &Report, offset: u64) -> Page {
    Page {
        name_groups: report
            .name_groups
            .iter()
            .skip(offset as usize)
            .take(50)
            .cloned()
            .collect(),
        name_group_count: report.name_groups.len(),
        id: report.id.clone(),
        root_id: report.root_id.clone(),
        created_at: report.created_at,
        cancelled: report.cancelled,
        groups: report
            .groups
            .iter()
            .skip(offset as usize)
            .take(50)
            .cloned()
            .collect(),
        total: report.groups.len() as u64,
        offset,
        reclaimable_bytes: report
            .groups
            .iter()
            .map(|g| {
                g.size
                    .saturating_mul(g.files.len().saturating_sub(1) as u64)
            })
            .sum(),
        warnings: report.warnings.clone(),
        files_hashed: report.files_hashed,
        bytes_hashed: report.bytes_hashed,
    }
}
pub fn detect(
    root: &Path,
    scan: &Scan,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<Report, String> {
    if scan.cancelled {
        return Err("扫描未完成，不能检测重复文件".into());
    }
    let guard = secure::pin_root(root)?;
    let mut sizes = BTreeMap::<u64, Vec<_>>::new();
    for entry in scan.entries.iter().filter(|e| !e.directory) {
        sizes.entry(entry.size).or_default().push(entry);
    }
    let candidates = sizes
        .values()
        .filter(|v| v.len() > 1)
        .map(|v| v.len() as u64)
        .sum();
    let mut status = Progress {
        candidates,
        ..Default::default()
    };
    progress(status.clone());
    let mut hashes = BTreeMap::<(u64, String), Vec<DuplicateFile>>::new();
    let mut identities = HashSet::new();
    let mut warnings = vec![];
    let mut buffer = vec![0u8; 1024 * 1024];
    'outer: for entries in sizes.values().filter(|v| v.len() > 1) {
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                break 'outer;
            }
            let result = (|| {
                let (_parent, mut locked) = secure::lock_file(&guard, &entry.path, false)?;
                if locked.fingerprint.size != entry.size
                    || locked.fingerprint.modified_ns / 1_000_000_000
                        != entry.modified.unwrap_or(0) as u128
                    || entry
                        .modified_ns
                        .is_some_and(|ns| ns != locked.fingerprint.modified_ns)
                {
                    return Err("扫描后文件已变化".into());
                }
                secure::ensure_primary_stream_only(&locked.file)?;
                if !identities.insert(locked.fingerprint.id.clone()) {
                    return Err("同一文件的硬链接不计为独立副本".into());
                }
                let mut hash = Sha256::new();
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Ok(None);
                    }
                    let count = locked.file.read(&mut buffer).map_err(|e| e.to_string())?;
                    if count == 0 {
                        break;
                    }
                    hash.update(&buffer[..count]);
                    status.bytes_hashed += count as u64;
                    progress(status.clone());
                }
                status.files_hashed += 1;
                progress(status.clone());
                Ok::<_, String>(Some((format!("{:x}", hash.finalize()), locked.fingerprint)))
            })();
            match result {
                Ok(Some((hash, fingerprint))) => hashes
                    .entry((entry.size, hash))
                    .or_default()
                    .push(DuplicateFile {
                        path: entry.path.clone(),
                        fingerprint,
                    }),
                Ok(None) => break 'outer,
                Err(error) => {
                    if warnings.len() < 500 {
                        warnings.push(format!("{}：{}", entry.path, error));
                    }
                }
            }
        }
    }
    let groups = hashes
        .into_iter()
        .filter(|(_, f)| f.len() > 1)
        .map(|((size, hash), mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            Group { hash, size, files }
        })
        .collect();
    let mut names: BTreeMap<String, Vec<NameFile>> = BTreeMap::new();
    for e in scan.entries.iter().filter(|e| !e.directory) {
        names
            .entry(e.name.to_lowercase())
            .or_default()
            .push(NameFile {
                path: e.path.clone(),
                size: e.size,
            });
    }
    let name_groups = names
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(name, files)| NameGroup { name, files })
        .collect();
    Ok(Report {
        name_groups,
        id: uuid::Uuid::new_v4().to_string(),
        root_id: scan.root_id.clone(),
        root_identity: guard.fingerprint.id,
        scan_id: scan.id.clone(),
        created_at: core::now(),
        cancelled: cancel.load(Ordering::Relaxed),
        groups,
        warnings,
        files_hashed: status.files_hashed,
        bytes_hashed: status.bytes_hashed,
    })
}
pub fn isolation_preview(
    c: &mut rusqlite::Connection,
    report: &Report,
    selected: &[String],
    profile_id: &str,
) -> Result<organizer::Page, String> {
    if report.cancelled {
        return Err("检测已取消，结果不完整，不能生成隔离预览".into());
    }
    if selected.is_empty() || selected.len() > 10000 {
        return Err("请从完整检测结果中选择1至10000个副本".into());
    }
    let selected: HashSet<_> = selected.iter().cloned().collect();
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == report.root_id)
        .ok_or("来源目录已撤销授权")?;
    let guard = secure::pin_root(Path::new(&root.path))?;
    if guard.fingerprint.id != report.root_identity {
        return Err("根目录已被替换，请重新检测".into());
    }
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or("方案不存在")?;
    if !profile.root_ids.is_empty() && !profile.root_ids.contains(&root.id) {
        return Err("当前方案不包含此目录，请切换适用方案".into());
    }
    let mut verified = HashSet::new();
    for group in &report.groups {
        let moving = group
            .files
            .iter()
            .filter(|f| selected.contains(&f.path))
            .count();
        if moving == 0 {
            continue;
        }
        if moving >= group.files.len() {
            return Err("每组必须至少保留一份原件，不能全部隔离".into());
        }
        // Recheck both retained originals and selected copies before creating any plan.
        for file in &group.files {
            let (_parent, mut current) = secure::lock_file(&guard, &file.path, false)?;
            if current.fingerprint != file.fingerprint
                || secure::hash_file(&mut current.file)? != group.hash
            {
                return Err(format!("文件已变化，请重新检测：{}", file.path));
            }
            secure::ensure_primary_stream_only(&current.file)?;
            if selected.contains(&file.path) {
                verified.insert(file.path.clone());
            }
        }
    }
    if verified != selected {
        return Err("选择包含检测结果之外的文件".into());
    }
    let payload: String = c
        .query_row(
            "SELECT payload FROM scans WHERE id=?1",
            [&report.scan_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut scan: Scan = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    scan.id = uuid::Uuid::new_v4().to_string();
    scan.entries
        .retain(|e| e.path.is_empty() || selected.contains(&e.path));
    let rule:Rule=serde_json::from_value(serde_json::json!({"id":"duplicate-isolation","name":"重复文件隔离","enabled":true,"priority":100,"condition":{"type":"nameGlob","value":"*"},"profileId":profile_id,"targetFolder":".FileFlow_重复隔离/{date}","renameTemplate":"{seq:3}_{name}","action":"move","conflict":"autoRename","preserveStructure":true})).map_err(|e|e.to_string())?;
    c.execute(
        "INSERT INTO preview_snapshots VALUES(?1,?2)",
        rusqlite::params![
            scan.id,
            serde_json::to_string(&scan).map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    organizer::create_custom_preview(c, &scan, profile_id, Some(vec![rule]))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    fn fixture() -> (tempfile::TempDir, rusqlite::Connection, Report) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), b"same").unwrap();
        fs::write(dir.path().join("b.pdf"), b"same").unwrap();
        fs::write(dir.path().join("c.pdf"), b"else").unwrap();
        let scan = core::scan(dir.path(), "root".into(), &AtomicBool::new(false)).unwrap();
        let report = detect(dir.path(), &scan, &AtomicBool::new(false), |_| {}).unwrap();
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('root',?1,'test')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        c.execute(
            "INSERT INTO scans VALUES(?1,'root',?2,?3)",
            rusqlite::params![
                scan.id,
                serde_json::to_string(&scan).unwrap(),
                scan.timestamp
            ],
        )
        .unwrap();
        organizer::set_access(&c, "root", "readWrite", true).unwrap();
        (dir, c, report)
    }
    #[test]
    fn detects_content_not_names_or_only_size() {
        let (_d, _c, r) = fixture();
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].files.len(), 2);
        assert_eq!(r.groups[0].size, 4);
        assert_eq!(r.files_hashed, 3);
        assert_eq!(page(&r, 0).reclaimable_bytes, 4);
        assert!(r.warnings.is_empty());
    }
    #[test]
    fn isolation_requires_retained_original_and_is_undoable() {
        let (dir, mut c, r) = fixture();
        assert!(
            isolation_preview(&mut c, &r, &["a.pdf".into(), "b.pdf".into()], "default").is_err()
        );
        assert!(isolation_preview(&mut c, &r, &["c.pdf".into()], "default").is_err());
        let p = isolation_preview(&mut c, &r, &["b.pdf".into()], "default").unwrap();
        assert_eq!(p.counts.get("ready"), Some(&1));
        assert!(organizer::regenerate_preview(&mut c, &p.batch.id)
            .err()
            .is_some_and(|e| e.contains("重新检测内容")));
        assert!(p.rows[0].target.starts_with(".FileFlow_重复隔离"));
        assert_eq!(p.rows[0].source, "b.pdf");
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scans", [], |r| r.get::<_, u64>(0))
                .unwrap(),
            1
        );
        assert!(dir.path().join("b.pdf").exists());
        let completed = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(completed.counts.get("done"), Some(&1));
        assert!(dir.path().join("a.pdf").exists());
        assert!(!dir.path().join("b.pdf").exists());
        let undone = organizer::undo(&mut c, &p.batch.id, &p.batch.token, true, |_| {}).unwrap();
        assert_eq!(undone.counts.get("undone"), Some(&1));
        assert_eq!(fs::read(dir.path().join("b.pdf")).unwrap(), b"same");
    }
    #[test]
    fn stale_files_and_readonly_permissions_are_enforced() {
        let (dir, mut c, r) = fixture();
        organizer::set_access(&c, "root", "readOnly", true).unwrap();
        let p = isolation_preview(&mut c, &r, &["b.pdf".into()], "default").unwrap();
        assert_eq!(p.counts.get("blocked"), Some(&1));
        fs::write(dir.path().join("a.pdf"), b"changed").unwrap();
        assert!(isolation_preview(&mut c, &r, &["b.pdf".into()], "default").is_err());
    }
    #[test]
    fn excludes_hardlinks_and_handles_empty_files_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), b"").unwrap();
        fs::write(dir.path().join("b"), b"").unwrap();
        fs::hard_link(dir.path().join("a"), dir.path().join("link")).unwrap();
        let scan = core::scan(dir.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let r = detect(dir.path(), &scan, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].files.len(), 2);
        assert_eq!(r.warnings.len(), 1);
        let r = detect(dir.path(), &scan, &AtomicBool::new(true), |_| {}).unwrap();
        assert!(r.cancelled);
        assert!(r.groups.is_empty());
    }
    #[test]
    fn incomplete_report_never_allows_isolation_even_if_it_contains_a_valid_group() {
        let (dir, mut c, mut r) = fixture();
        r.cancelled = true;
        assert!(isolation_preview(&mut c, &r, &["b.pdf".into()], "default")
            .err()
            .expect("expected validation error")
            .contains("结果不完整"));
        assert_eq!(fs::read(dir.path().join("a.pdf")).unwrap(), b"same");
        assert_eq!(fs::read(dir.path().join("b.pdf")).unwrap(), b"same");
        assert_eq!(organizer::pending_previews(&c).unwrap().len(), 0);
    }
    #[cfg(windows)]
    #[test]
    fn ads_files_with_identical_primary_content_are_explicitly_excluded() {
        let (dir, _c, _) = fixture();
        fs::write(dir.path().join("a.pdf:说明"), b"must preserve this stream").unwrap();
        assert_eq!(
            fs::read(dir.path().join("a.pdf:说明")).unwrap(),
            b"must preserve this stream"
        );
        let scan = core::scan(dir.path(), "root".into(), &AtomicBool::new(false)).unwrap();
        let report = detect(dir.path(), &scan, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(report
            .groups
            .iter()
            .all(|g| g.files.iter().all(|f| f.path != "a.pdf")));
        assert!(report
            .warnings
            .iter()
            .any(|s| s.contains("a.pdf") && s.contains("数据流")));
        assert_eq!(fs::read(dir.path().join("a.pdf")).unwrap(), b"same");
        assert_eq!(
            fs::read(dir.path().join("a.pdf:说明")).unwrap(),
            b"must preserve this stream"
        );
    }
}
