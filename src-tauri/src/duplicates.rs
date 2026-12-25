use crate::{
    core::{self, Rule, Scan},
    organizer,
    secure::{self, Fingerprint},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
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
    pub protection: crate::duplicate_policy::Protection,
    pub warnings: Vec<String>,
    pub files_hashed: u64,
    pub bytes_hashed: u64,
}
#[derive(Clone, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PageFilter {
    #[serde(default)]
    pub min_size: Option<u64>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
}

fn group_matches_category(group: &Group, category: &str) -> bool {
    if category.is_empty() || category == "all" {
        return true;
    }
    group.files.iter().any(|f| {
        let ext = Path::new(&f.path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        core::category(&ext) == category
    })
}

pub fn page(report: &Report, offset: u64) -> Page {
    page_filtered(report, offset, &PageFilter::default())
}

pub fn page_filtered(report: &Report, offset: u64, filter: &PageFilter) -> Page {
    page_protected(
        report,
        offset,
        filter,
        crate::duplicate_policy::Protection::default(),
    )
}
pub fn page_protected(
    report: &Report,
    offset: u64,
    filter: &PageFilter,
    protection: crate::duplicate_policy::Protection,
) -> Page {
    let min_size = filter.min_size.unwrap_or(0);
    let category = filter.category.as_deref().unwrap_or("");
    let mut filtered: Vec<Group> = report
        .groups
        .iter()
        .filter(|g| g.size >= min_size && group_matches_category(g, category))
        .cloned()
        .collect();
    match filter.sort.as_deref().unwrap_or("reclaimable") {
        "size" => filtered.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.hash.cmp(&b.hash))),
        "count" => filtered.sort_by(|a, b| {
            b.files
                .len()
                .cmp(&a.files.len())
                .then_with(|| b.size.cmp(&a.size))
                .then_with(|| a.hash.cmp(&b.hash))
        }),
        _ => filtered.sort_by(|a, b| {
            let ra = a.size.saturating_mul(protection.removable_count(a) as u64);
            let rb = b.size.saturating_mul(protection.removable_count(b) as u64);
            rb.cmp(&ra)
                .then_with(|| b.size.cmp(&a.size))
                .then_with(|| a.hash.cmp(&b.hash))
        }),
    }
    let reclaimable_bytes = filtered
        .iter()
        .map(|g| g.size.saturating_mul(protection.removable_count(g) as u64))
        .sum();
    let total = filtered.len() as u64;
    let groups = filtered
        .into_iter()
        .skip(offset as usize)
        .take(50)
        .collect();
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
        groups,
        total,
        offset,
        reclaimable_bytes,
        protection,
        warnings: report.warnings.clone(),
        files_hashed: report.files_hashed,
        bytes_hashed: report.bytes_hashed,
    }
}

const PREHASH_THRESHOLD: u64 = 16 * 1024;
const PREHASH_SAMPLE: usize = 4 * 1024;

fn prehash_head_tail(file: &mut std::fs::File, size: u64) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut buf = [0u8; PREHASH_SAMPLE];
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut left = PREHASH_SAMPLE;
    while left > 0 {
        let n = file.read(&mut buf[..left]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        left -= n;
    }
    file.seek(SeekFrom::Start(size.saturating_sub(PREHASH_SAMPLE as u64)))
        .map_err(|e| e.to_string())?;
    let mut left = PREHASH_SAMPLE;
    while left > 0 {
        let n = file.read(&mut buf[..left]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        left -= n;
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn detect(
    root: &Path,
    scan: &Scan,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress) + Send,
) -> Result<Report, String> {
    if scan.cancelled {
        return Err("扫描未完成，不能检测重复文件".into());
    }
    let guard = secure::pin_root(root)?;
    let mut sizes = BTreeMap::<u64, Vec<_>>::new();
    for entry in scan.entries.iter().filter(|e| !e.directory) {
        sizes.entry(entry.size).or_default().push(entry);
    }
    let candidates: u64 = sizes
        .values()
        .filter(|v| v.len() > 1)
        .map(|v| v.len() as u64)
        .sum();
    progress(Progress {
        candidates,
        ..Default::default()
    });

    // Stage 1: Validate metadata, ADS, hardlinks, and apply 4KB head+tail pre-hash for >16KB files.
    let mut identities = HashSet::new();
    let mut warnings = vec![];
    let mut full_hash_queue: Vec<(u64, String, Option<u64>, Option<u128>)> = Vec::new();
    let files_hashed = AtomicU64::new(0);
    let bytes_hashed = AtomicU64::new(0);

    type Candidate = (String, Option<u64>, Option<u128>);
    'stage1: for (&size, entries) in sizes.iter().filter(|(_, v)| v.len() > 1) {
        let mut partial_buckets: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                break 'stage1;
            }
            let check = (|| {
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
                let key = if size > PREHASH_THRESHOLD {
                    prehash_head_tail(&mut locked.file, size)?
                } else {
                    String::new()
                };
                Ok::<_, String>(key)
            })();
            match check {
                Ok(key) => {
                    partial_buckets.entry(key).or_default().push((
                        entry.path.clone(),
                        entry.modified,
                        entry.modified_ns,
                    ));
                }
                Err(error) => {
                    if warnings.len() < 500 {
                        warnings.push(format!("{}：{}", entry.path, error));
                    }
                }
            }
        }
        for bucket in partial_buckets.into_values() {
            if bucket.len() > 1 {
                for (path, modified, modified_ns) in bucket {
                    full_hash_queue.push((size, path, modified, modified_ns));
                }
            } else if size > PREHASH_THRESHOLD {
                // Eliminated by 8KB head+tail pre-hash without reading full payload.
                files_hashed.fetch_add(1, Ordering::Relaxed);
                bytes_hashed.fetch_add((PREHASH_SAMPLE * 2) as u64, Ordering::Relaxed);
            }
        }
    }

    // Stage 2: Parallel full SHA-256 hashing across up to 4 worker threads.
    let hashes = Mutex::new(BTreeMap::<(u64, String), Vec<DuplicateFile>>::new());
    let warnings_lock = Mutex::new(warnings);
    let progress_lock = Mutex::new(&mut progress);
    let next_idx = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4))
        .unwrap_or(2)
        .min(full_hash_queue.len().max(1));

    if !cancel.load(Ordering::Relaxed) && !full_hash_queue.is_empty() {
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    let mut buffer = vec![0u8; 512 * 1024];
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        let Some((size, ref path, modified, modified_ns)) =
                            full_hash_queue.get(idx)
                        else {
                            break;
                        };
                        let res = (|| {
                            let (_parent, mut locked) = secure::lock_file(&guard, path, false)?;
                            if locked.fingerprint.size != *size
                                || locked.fingerprint.modified_ns / 1_000_000_000
                                    != modified.unwrap_or(0) as u128
                                || modified_ns
                                    .is_some_and(|ns| ns != locked.fingerprint.modified_ns)
                            {
                                return Err("扫描后文件已变化".into());
                            }
                            let mut hash = Sha256::new();
                            let mut chunk_bytes = 0u64;
                            loop {
                                if cancel.load(Ordering::Relaxed) {
                                    return Ok(None);
                                }
                                let count =
                                    locked.file.read(&mut buffer).map_err(|e| e.to_string())?;
                                if count == 0 {
                                    break;
                                }
                                hash.update(&buffer[..count]);
                                chunk_bytes += count as u64;
                                if chunk_bytes >= 2 * 1024 * 1024 {
                                    let b = bytes_hashed.fetch_add(chunk_bytes, Ordering::Relaxed)
                                        + chunk_bytes;
                                    chunk_bytes = 0;
                                    if let Ok(mut cb) = progress_lock.try_lock() {
                                        cb(Progress {
                                            files_hashed: files_hashed.load(Ordering::Relaxed),
                                            candidates,
                                            bytes_hashed: b,
                                        });
                                    }
                                }
                            }
                            let b = bytes_hashed.fetch_add(chunk_bytes, Ordering::Relaxed)
                                + chunk_bytes;
                            let f = files_hashed.fetch_add(1, Ordering::Relaxed) + 1;
                            if let Ok(mut cb) = progress_lock.try_lock() {
                                cb(Progress {
                                    files_hashed: f,
                                    candidates,
                                    bytes_hashed: b,
                                });
                            }
                            Ok::<_, String>(Some((
                                format!("{:x}", hash.finalize()),
                                locked.fingerprint,
                            )))
                        })();
                        match res {
                            Ok(Some((hash, fingerprint))) => {
                                if let Ok(mut map) = hashes.lock() {
                                    map.entry((*size, hash)).or_default().push(DuplicateFile {
                                        path: path.clone(),
                                        fingerprint,
                                    });
                                }
                            }
                            Ok(None) => break,
                            Err(error) => {
                                if let Ok(mut w) = warnings_lock.lock() {
                                    if w.len() < 500 {
                                        w.push(format!("{path}：{error}"));
                                    }
                                }
                            }
                        }
                    }
                });
            }
        });
    }

    let final_files = files_hashed.load(Ordering::Relaxed);
    let final_bytes = bytes_hashed.load(Ordering::Relaxed);
    if let Ok(mut cb) = progress_lock.lock() {
        cb(Progress {
            files_hashed: final_files,
            candidates,
            bytes_hashed: final_bytes,
        });
    }
    let warnings = warnings_lock.into_inner().unwrap_or_default();
    let hashes = hashes.into_inner().unwrap_or_default();
    let mut groups: Vec<Group> = hashes
        .into_iter()
        .filter(|(_, f)| f.len() > 1)
        .map(|((size, hash), mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            Group { hash, size, files }
        })
        .collect();
    groups.sort_by(|a, b| {
        let ra = a
            .size
            .saturating_mul(a.files.len().saturating_sub(1) as u64);
        let rb = b
            .size
            .saturating_mul(b.files.len().saturating_sub(1) as u64);
        rb.cmp(&ra)
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.hash.cmp(&b.hash))
    });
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
        files_hashed: final_files,
        bytes_hashed: final_bytes,
    })
}
#[derive(Serialize, Deserialize)]
pub(crate) struct IsolationProof {
    #[serde(default)]
    pub(crate) protection_revision: u64,
    root_identity: String,
    groups: Vec<IsolationGroup>,
}
#[derive(Serialize, Deserialize)]
struct IsolationGroup {
    hash: String,
    selected: Vec<String>,
    retained: Vec<DuplicateFile>,
}
impl IsolationProof {
    pub(crate) fn lock_retained(
        &self,
        root: &secure::RootGuard,
        source: &str,
    ) -> Result<(String, secure::ParentGuard, secure::LockedFile), String> {
        if root.fingerprint.id != self.root_identity {
            return Err("重复检测目录已变化，请重新检测".into());
        }
        let group = self
            .groups
            .iter()
            .find(|g| g.selected.iter().any(|path| path == source))
            .ok_or("文件缺少重复检测凭据，请重新检测")?;
        for original in &group.retained {
            if let Ok((parent, mut file)) = secure::lock_file(root, &original.path, false) {
                if file.fingerprint == original.fingerprint
                    && secure::ensure_primary_stream_only(&file.file).is_ok()
                    && secure::hash_file(&mut file.file).is_ok_and(|hash| hash == group.hash)
                {
                    return Ok((group.hash.clone(), parent, file));
                }
            }
        }
        Err("保留原件已缺失、变化或无法验证，请重新检测，副本未隔离".into())
    }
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
    let protection = crate::duplicate_policy::get(c, &root.id)?;
    if selected.iter().any(|path| protection.contains(path)) {
        return Err("选择包含受保护原件，禁止隔离".into());
    }
    let mut verified = HashSet::new();
    let mut proof_groups = Vec::new();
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
        proof_groups.push(IsolationGroup {
            hash: group.hash.clone(),
            selected: group
                .files
                .iter()
                .filter(|f| selected.contains(&f.path))
                .map(|f| f.path.clone())
                .collect(),
            retained: group
                .files
                .iter()
                .filter(|f| !selected.contains(&f.path))
                .cloned()
                .collect(),
        });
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
    let mut scan: Scan = {
        let mut stmt = c
            .prepare("SELECT payload FROM scans WHERE id=?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([&report.scan_id]).map_err(|e| e.to_string())?;
        let row = rows
            .next()
            .map_err(|e| e.to_string())?
            .ok_or("扫描快照不存在")?;
        crate::compact_json::decode_col(row, 0)?
    };
    scan.id = uuid::Uuid::new_v4().to_string();
    scan.entries
        .retain(|e| e.path.is_empty() || selected.contains(&e.path));
    let rule:Rule=serde_json::from_value(serde_json::json!({"id":"duplicate-isolation","name":"重复文件隔离","enabled":true,"priority":100,"condition":{"type":"nameGlob","value":"*"},"profileId":profile_id,"targetFolder":".FileFlow_重复隔离/{date}","renameTemplate":"{seq:3}_{name}","action":"move","conflict":"autoRename","preserveStructure":true})).map_err(|e|e.to_string())?;
    c.execute(
        "INSERT INTO preview_snapshots VALUES(?1,?2)",
        rusqlite::params![scan.id, crate::compact_json::encode_scan(&scan)?],
    )
    .map_err(|e| e.to_string())?;
    let proof = IsolationProof {
        protection_revision: protection.revision,
        root_identity: report.root_identity.clone(),
        groups: proof_groups,
    };
    organizer::create_custom_preview_with_metadata(
        c,
        &scan,
        profile_id,
        Some(vec![rule]),
        serde_json::json!({"duplicateProof": proof}),
    )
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
    fn protected_overlap_and_changed_policy_block_isolation() {
        let (dir, mut c, _r) = fixture();
        fs::create_dir(dir.path().join("originals")).unwrap();
        fs::rename(dir.path().join("a.pdf"), dir.path().join("originals/a.pdf")).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('child',?1,'originals')",
            [dir.path().join("originals").to_string_lossy().as_ref()],
        )
        .unwrap();
        let scan = core::scan(dir.path(), "root".into(), &AtomicBool::new(false)).unwrap();
        c.execute(
            "INSERT INTO scans VALUES(?1,'root',?2,?3)",
            rusqlite::params![
                scan.id,
                serde_json::to_string(&scan).unwrap(),
                scan.timestamp
            ],
        )
        .unwrap();
        let report = detect(dir.path(), &scan, &AtomicBool::new(false), |_| {}).unwrap();
        let original = report.groups[0]
            .files
            .iter()
            .find(|f| f.path.contains("originals"))
            .unwrap()
            .path
            .clone();
        let pre =
            isolation_preview(&mut c, &report, std::slice::from_ref(&original), "default").unwrap();
        assert!(crate::duplicate_policy::set(&c, "child", "", true, false).is_err());
        crate::duplicate_policy::set(&c, "child", "", true, true).unwrap();
        let policy = crate::duplicate_policy::get(&c, "root").unwrap();
        assert!(policy.contains(&original));
        assert!(!policy.contains("originals-other/a.pdf"));
        assert!(isolation_preview(&mut c, &report, &[original], "default").is_err());
        assert!(organizer::execute(
            &mut c,
            &pre.batch.id,
            &pre.batch.token,
            &[pre.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());
        assert!(dir.path().join("originals/a.pdf").exists());
        crate::duplicate_policy::set(&c, "root", "", true, true).unwrap();
        assert!(crate::duplicate_policy::get(&c, "child")
            .unwrap()
            .contains("a.pdf"));
        assert_eq!(
            page_protected(
                &report,
                0,
                &Default::default(),
                crate::duplicate_policy::get(&c, "root").unwrap()
            )
            .reclaimable_bytes,
            0
        );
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
    fn isolation_execution_requires_unchanged_retained_original() {
        for remove in [false, true] {
            let (dir, mut c, r) = fixture();
            let p = isolation_preview(&mut c, &r, &["b.pdf".into()], "default").unwrap();
            if remove {
                fs::remove_file(dir.path().join("a.pdf")).unwrap();
            } else {
                fs::write(dir.path().join("a.pdf"), b"new!").unwrap();
            }
            let result = organizer::execute(
                &mut c,
                &p.batch.id,
                &p.batch.token,
                &[p.rows[0].id.clone()],
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap();
            assert_eq!(result.counts.get("failed"), Some(&1));
            assert_eq!(fs::read(dir.path().join("b.pdf")).unwrap(), b"same");
            assert!(!dir.path().join(&p.rows[0].target).exists());
        }
    }
    #[test]
    fn isolation_rechecks_selected_content_even_with_same_metadata() {
        let (dir, mut c, r) = fixture();
        let p = isolation_preview(&mut c, &r, &["b.pdf".into()], "default").unwrap();
        let path = dir.path().join("b.pdf");
        let mtime = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, b"evil").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(mtime))
            .unwrap();
        let guard = secure::pin_root(dir.path()).unwrap();
        let (_parent, file) = secure::lock_file(&guard, "b.pdf", false).unwrap();
        assert_eq!(file.fingerprint, p.rows[0].fingerprint.clone().unwrap());
        drop(file);
        drop(_parent);
        drop(guard);
        let result = organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(result.counts.get("failed"), Some(&1));
        assert_eq!(fs::read(&path).unwrap(), b"evil");
        assert!(!dir.path().join(&p.rows[0].target).exists());
    }
    #[test]
    fn old_isolation_preview_lacking_proof_is_rejected() {
        let (dir, mut c, r) = fixture();
        let p = isolation_preview(&mut c, &r, &["b.pdf".into()], "default").unwrap();
        c.execute(
            "UPDATE batches SET payload=json_remove(payload,'$.duplicateProof') WHERE id=?1",
            [&p.batch.id],
        )
        .unwrap();
        assert!(organizer::execute(
            &mut c,
            &p.batch.id,
            &p.batch.token,
            &[p.rows[0].id.clone()],
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());
        assert!(dir.path().join("b.pdf").exists());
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

    #[test]
    fn prehash_and_page_filter_handle_large_files_and_sorting() {
        let dir = tempfile::tempdir().unwrap();
        let mut big_a = vec![0x11u8; 32 * 1024];
        let mut big_b = big_a.clone();
        let mut big_diff_tail = big_a.clone();
        big_diff_tail[32 * 1024 - 1] = 0xFF;
        let mut big_diff_mid = big_a.clone();
        big_diff_mid[16 * 1024] = 0xEE;
        big_a[0] = 0x22;
        big_b[0] = 0x22;
        big_diff_tail[0] = 0x22;
        big_diff_mid[0] = 0x22;

        fs::write(dir.path().join("pic1.jpg"), &big_a).unwrap();
        fs::write(dir.path().join("pic2.jpg"), &big_b).unwrap();
        fs::write(dir.path().join("pic3.jpg"), &big_diff_tail).unwrap();
        fs::write(dir.path().join("pic4.jpg"), &big_diff_mid).unwrap();
        fs::write(dir.path().join("doc1.pdf"), b"small").unwrap();
        fs::write(dir.path().join("doc2.pdf"), b"small").unwrap();

        let scan = core::scan(dir.path(), "root".into(), &AtomicBool::new(false)).unwrap();
        let report = detect(dir.path(), &scan, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(report.groups.len(), 2);
        // Default sorted by reclaimable descending: 32KB group first
        assert_eq!(report.groups[0].size, 32 * 1024);
        assert_eq!(report.groups[0].files.len(), 2);

        let filtered_img = page_filtered(
            &report,
            0,
            &PageFilter {
                min_size: Some(1024),
                category: Some("图片".into()),
                sort: Some("size".into()),
            },
        );
        assert_eq!(filtered_img.total, 1);
        assert_eq!(filtered_img.groups[0].size, 32 * 1024);

        // Uppercase extensions must still match category filters
        let upper_dir = tempfile::tempdir().unwrap();
        fs::write(upper_dir.path().join("A.JPG"), b"same-img-bytes").unwrap();
        fs::write(upper_dir.path().join("B.JPG"), b"same-img-bytes").unwrap();
        let upper_scan = core::scan(upper_dir.path(), "u".into(), &AtomicBool::new(false)).unwrap();
        let upper_report = detect(
            upper_dir.path(),
            &upper_scan,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        let upper_img = page_filtered(
            &upper_report,
            0,
            &PageFilter {
                min_size: None,
                category: Some("图片".into()),
                sort: None,
            },
        );
        assert_eq!(upper_img.total, 1);
    }
}
