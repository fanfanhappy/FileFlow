//! Authorization inventory and transactional changes; never changes user files.
use crate::{core, folder_monitor, organizer};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

type Result<T> = std::result::Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
fn json<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub root: organizer::Root,
    pub profiles: Vec<Reference>,
    pub monitors: Vec<Reference>,
    pub rules: Vec<Reference>,
    pub pending_batches: u64,
    pub history_batches: u64,
    pub queued_tasks: u64,
    pub scan_count: u64,
    pub last_scan_at: Option<u64>,
    pub unused: bool,
    pub token: String,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub id: String,
    pub token: String,
}
#[derive(Default)]
pub struct InventoryCache {
    revision: Option<(u64, u64)>,
    rows: Vec<Summary>,
}
pub fn cached_overview(c: &Connection, cache: &mut InventoryCache) -> Result<Vec<Summary>> {
    let revision = (
        sql(c.query_row("PRAGMA data_version", [], |r| r.get::<_, u64>(0)))?,
        c.total_changes(),
    );
    if cache.revision != Some(revision) {
        cache.rows = overview(c)?;
        cache.revision = Some(revision);
    }
    Ok(cache.rows.clone())
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audit {
    pub id: i64,
    pub created_at: u64,
    pub actor: String,
    pub action: String,
    pub root_name: String,
    pub root_path: String,
    pub before: String,
    pub after: String,
}

pub fn init(c: &Connection) -> Result<()> {
    sql(c.execute_batch("CREATE TABLE IF NOT EXISTS authorization_audit(id INTEGER PRIMARY KEY,created INTEGER NOT NULL,actor TEXT NOT NULL,action TEXT NOT NULL,root_id TEXT NOT NULL,root_name TEXT NOT NULL,root_path TEXT NOT NULL,before_access TEXT NOT NULL,after_access TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS authorization_audit_time ON authorization_audit(created DESC,id DESC);"))
}
pub fn record(c: &Connection, root: &organizer::Root, action: &str, after: &str) -> Result<()> {
    let actor = std::env::var("USERNAME").unwrap_or_else(|_| "当前用户".into());
    sql(c.execute("INSERT INTO authorization_audit(created,actor,action,root_id,root_name,root_path,before_access,after_access) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![core::now(),actor,action,root.id,root.name,root.path,root.access,after]))?;
    Ok(())
}
pub fn audit(c: &Connection) -> Result<Vec<Audit>> {
    let mut q=sql(c.prepare("SELECT id,created,actor,action,root_name,root_path,before_access,after_access FROM authorization_audit ORDER BY created DESC,id DESC LIMIT 100"))?;
    let rows = sql(q.query_map([], |r| {
        Ok(Audit {
            id: r.get(0)?,
            created_at: r.get(1)?,
            actor: r.get(2)?,
            action: r.get(3)?,
            root_name: r.get(4)?,
            root_path: r.get(5)?,
            before: r.get(6)?,
            after: r.get(7)?,
        })
    }))?;
    sql(rows.collect())
}
fn rule_references(rule: &core::Rule, id: &str) -> bool {
    rule.settings.source_root_ids.iter().any(|r| r == id)
        || rule.settings.target_root_id.as_deref() == Some(id)
        || rule
            .settings
            .actions
            .iter()
            .any(|s| s.target_root_id.as_deref() == Some(id))
}
pub fn overview(c: &Connection) -> Result<Vec<Summary>> {
    let roots = organizer::roots(c)?;
    let profiles = organizer::profiles(c)?;
    let rules = organizer::load_rules(c)?;
    let monitors = folder_monitor::list(c)?;
    // One aggregate query across operations, rather than one scan per authorized root.
    let mut counts = BTreeMap::<String, (u64, u64)>::new();
    let mut q=sql(c.prepare("WITH refs AS (
      SELECT json_extract(payload,'$.rootId') root_id,id batch_id FROM batches
      UNION SELECT json_extract(payload,'$.sourceRootId'),batch_id FROM operations
      UNION SELECT json_extract(payload,'$.targetRootId'),batch_id FROM operations)
      SELECT refs.root_id,SUM(CASE WHEN b.status IN ('preview','executing','paused','interrupted','undoing') THEN 1 ELSE 0 END),SUM(CASE WHEN b.status NOT IN ('preview','superseded','discarded') THEN 1 ELSE 0 END)
      FROM refs JOIN batches b ON b.id=refs.batch_id WHERE refs.root_id IS NOT NULL GROUP BY refs.root_id"))?;
    for row in sql(q.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, u64>(1)?,
            r.get::<_, u64>(2)?,
        ))
    }))? {
        let (id, p, h) = sql(row)?;
        counts.insert(id, (p, h));
    }
    let mut scans = BTreeMap::<String, (u64, Option<u64>)>::new();
    let mut q =
        sql(c.prepare("SELECT root_id,COUNT(*),MAX(timestamp) FROM scans GROUP BY root_id"))?;
    for row in sql(q.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, u64>(1)?,
            r.get::<_, Option<u64>>(2)?,
        ))
    }))? {
        let (id, n, t) = sql(row)?;
        scans.insert(id, (n, t));
    }
    let mut queues = BTreeMap::<String, u64>::new();
    let mut q = sql(c.prepare("SELECT root_id,COUNT(*) FROM queue GROUP BY root_id"))?;
    for row in sql(q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?))))? {
        let (id, n) = sql(row)?;
        queues.insert(id, n);
    }
    let mut digest = Sha256::new();
    digest.update(json(&(&roots, &profiles, &rules, &monitors))?);
    // IDs, not just counts: replacing a pending task must invalidate a review token.
    for query in [
        "SELECT id,status FROM batches ORDER BY id",
        "SELECT id,root_id FROM queue ORDER BY id",
    ] {
        let mut q = sql(c.prepare(query))?;
        for row in sql(q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))))? {
            digest.update(json(&sql(row)?)?);
        }
    }
    let revision = format!("{:x}", digest.finalize());
    let mut out = Vec::new();
    for root in roots {
        let p = profiles
            .iter()
            .filter(|p| p.root_ids.contains(&root.id))
            .map(|p| Reference {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect::<Vec<_>>();
        let m = monitors
            .iter()
            .filter(|m| m.root_id == root.id)
            .map(|m| Reference {
                id: m.id.clone(),
                name: profiles
                    .iter()
                    .find(|p| p.id == m.profile_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "方案已移除".into()),
            })
            .collect::<Vec<_>>();
        let r = rules
            .iter()
            .filter(|r| rule_references(r, &root.id))
            .map(|r| Reference {
                id: r.id.clone(),
                name: r.name.clone(),
            })
            .collect::<Vec<_>>();
        let (pending, history) = counts.get(&root.id).copied().unwrap_or_default();
        let queued = queues.get(&root.id).copied().unwrap_or(0);
        let (scan_count, last_scan_at) = scans.get(&root.id).copied().unwrap_or_default();
        let unused = p.is_empty()
            && m.is_empty()
            && r.is_empty()
            && pending == 0
            && history == 0
            && queued == 0;
        let mut summary = Summary {
            root,
            profiles: p,
            monitors: m,
            rules: r,
            pending_batches: pending,
            history_batches: history,
            queued_tasks: queued,
            scan_count,
            last_scan_at,
            unused,
            token: String::new(),
        };
        summary.token = format!(
            "{:x}",
            Sha256::digest(format!("{revision}{}", json(&summary)?))
        );
        out.push(summary);
    }
    Ok(out)
}
pub fn revoke_automatic(c: &Connection, ids: &HashSet<String>) -> Result<()> {
    let rules = organizer::load_rules(c)?;
    for mut monitor in folder_monitor::list(c)? {
        if monitor.automatic
            && (ids.contains(&monitor.root_id)
                || rules.iter().any(|r| {
                    r.settings.profile_id == monitor.profile_id
                        && ids.iter().any(|id| rule_references(r, id))
                }))
        {
            monitor.state = "paused".into();
            monitor.automatic = false;
            monitor.approval.clear();
            sql(c.execute(
                "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
                params![json(&monitor)?, monitor.id],
            ))?;
            let _ = folder_monitor::record(
                c,
                &monitor,
                "review",
                "关联目录权限已变更，已自动暂停并撤销自动整理授权，请核对后重新启用",
                0,
                None,
            );
        }
    }
    Ok(())
}
pub fn change(
    c: &mut Connection,
    selections: &[Selection],
    action: &str,
    confirmed: bool,
) -> Result<Vec<organizer::Root>> {
    if !confirmed {
        return Err("请明确确认本次目录权限或授权变更".into());
    }
    if selections.is_empty() || selections.len() > 1000 {
        return Err("请选择1至1000个授权目录".into());
    }
    if !["readOnly", "readWrite", "remove", "removeUnused"].contains(&action) {
        return Err("不支持的授权操作".into());
    }
    if ["readWrite", "remove"].contains(&action) && selections.len() != 1 {
        return Err("授予写入或移除已使用目录须逐个确认".into());
    }
    let tx = sql(c.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let current = overview(&tx)?;
    let mut ids = HashSet::new();
    let mut chosen = Vec::new();
    for selected in selections {
        if !ids.insert(selected.id.clone()) {
            return Err("所选目录重复，请重新选择".into());
        }
        let item = current
            .iter()
            .find(|r| r.root.id == selected.id)
            .ok_or("目录授权已变化，请刷新后重新确认")?;
        if item.token != selected.token {
            return Err("目录引用或任务已变化，请刷新后重新确认".into());
        }
        if action == "removeUnused" && !item.unused {
            return Err("所选目录仍有关联配置或任务，未移除任何目录".into());
        }
        chosen.push(item);
    }
    if action != "readWrite" {
        revoke_automatic(&tx, &ids)?;
    }
    for item in chosen {
        let root = &item.root;
        if action.starts_with("remove") {
            record(&tx, root, "remove", "removed")?;
            // Keep profile/rule references and all operation receipts. Never broaden their scopes.
            for mut monitor in folder_monitor::list(&tx)?
                .into_iter()
                .filter(|m| m.root_id == root.id)
            {
                monitor.state = "stopped".into();
                monitor.automatic = false;
                monitor.approval.clear();
                sql(tx.execute(
                    "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
                    params![json(&monitor)?, monitor.id],
                ))?;
            }
            sql(tx.execute("UPDATE batches SET status='discarded' WHERE status='preview' AND (json_extract(payload,'$.rootId')=?1 OR id IN (SELECT batch_id FROM operations WHERE json_extract(payload,'$.sourceRootId')=?1 OR json_extract(payload,'$.targetRootId')=?1))",[&root.id]))?;
            organizer::prune_all_inactive_preview_operations(&tx);
            sql(tx.execute("DELETE FROM roots WHERE id=?1", [&root.id]))?;
        } else if root.access != action {
            organizer::set_access(&tx, &root.id, action, true)?;
            record(&tx, root, "permission", action)?;
            sql(tx.execute("UPDATE batches SET status='discarded' WHERE status='preview' AND (json_extract(payload,'$.rootId')=?1 OR id IN (SELECT batch_id FROM operations WHERE json_extract(payload,'$.sourceRootId')=?1 OR json_extract(payload,'$.targetRootId')=?1))",[&root.id]))?;
            organizer::prune_all_inactive_preview_operations(&tx);
        }
    }
    sql(tx.commit())?;
    organizer::roots(c)
}

// A relocated folder gets a new identity. Historical operation paths and receipts
// must never be redirected to a different physical directory.
pub fn relocate(
    c: &mut Connection,
    selected: &Selection,
    path: &std::path::Path,
    confirmed: bool,
) -> Result<Vec<organizer::Root>> {
    if !confirmed {
        return Err("请确认迁移配置绑定；原历史与文件保持原位".into());
    }
    let destination = core::authorized(path)?;
    let _guard = crate::secure::pin_root(&destination)?;
    let tx = sql(c.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let current = overview(&tx)?
        .into_iter()
        .find(|s| s.root.id == selected.id)
        .ok_or("原授权不存在")?;
    if current.token != selected.token {
        return Err("目录绑定已变化，请刷新后重新定位".into());
    }
    if organizer::roots(&tx)?
        .iter()
        .any(|r| r.path.eq_ignore_ascii_case(&destination.to_string_lossy()))
    {
        return Err("目标已在授权列表，请直接在方案或监控中选择该目录".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    sql(tx.execute(
        "INSERT INTO roots(id,path,name) VALUES(?1,?2,?3)",
        params![
            id,
            destination.to_string_lossy(),
            destination
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        ],
    ))?;
    revoke_automatic(&tx, &HashSet::from([selected.id.clone()]))?;
    for mut profile in organizer::profiles(&tx)?
        .into_iter()
        .filter(|p| p.root_ids.contains(&selected.id))
    {
        for root in &mut profile.root_ids {
            if *root == selected.id {
                *root = id.clone();
            }
        }
        profile.monitor_enabled = false;
        sql(tx.execute(
            "UPDATE profiles SET payload=?1 WHERE id=?2",
            params![json(&profile)?, profile.id],
        ))?;
    }
    for mut rule in organizer::load_rules(&tx)?
        .into_iter()
        .filter(|r| rule_references(r, &selected.id))
    {
        for root in &mut rule.settings.source_root_ids {
            if *root == selected.id {
                *root = id.clone();
            }
        }
        if rule.settings.target_root_id.as_deref() == Some(&selected.id) {
            rule.settings.target_root_id = Some(id.clone());
        }
        for step in &mut rule.settings.actions {
            if step.target_root_id.as_deref() == Some(&selected.id) {
                step.target_root_id = Some(id.clone());
            }
        }
        sql(tx.execute(
            "UPDATE rules SET payload=?1 WHERE id=?2",
            params![json(&rule)?, rule.id],
        ))?;
    }
    for mut monitor in folder_monitor::list(&tx)?
        .into_iter()
        .filter(|m| m.root_id == selected.id)
    {
        monitor.root_id = id.clone();
        monitor.state = "paused".into();
        monitor.automatic = false;
        monitor.approval.clear();
        sql(tx.execute(
            "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
            params![json(&monitor)?, monitor.id],
        ))?;
        sql(tx.execute(
            "DELETE FROM folder_observations WHERE monitor_id=?1",
            [&monitor.id],
        ))?;
    }
    organizer::set_access(&tx, &selected.id, "readOnly", true)?;
    sql(tx.execute("UPDATE batches SET status='discarded' WHERE status='preview' AND (json_extract(payload,'$.rootId')=?1 OR id IN(SELECT batch_id FROM operations WHERE json_extract(payload,'$.sourceRootId')=?1 OR json_extract(payload,'$.targetRootId')=?1))",[&selected.id]))?;
    organizer::prune_all_inactive_preview_operations(&tx);
    record(
        &tx,
        &current.root,
        "relocate",
        &destination.to_string_lossy(),
    )?;
    sql(tx.commit())?;
    organizer::roots(c)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub state: String,
    pub message: String,
    pub drive_type: String,
    pub available_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub checked_at: u64,
}
pub fn probe(root: &organizer::Root) -> Health {
    let mut h = Health {
        state: "unavailable".into(),
        message: "目录暂不可访问，请检查连接或权限".into(),
        drive_type: "unknown".into(),
        available_bytes: None,
        total_bytes: None,
        checked_at: core::now(),
    };
    let path = std::path::Path::new(&root.path);
    if let Err(error) = core::authorized(path) {
        if error.contains("重解析点") || error == "请选择文件夹" {
            h.state = "blocked".into();
            h.message = "目录已变为链接、重解析点或非目录，已阻止访问".into();
        }
        return h;
    }
    if crate::secure::pin_root(path).is_err() {
        return h;
    }
    h.state = "available".into();
    h.message = "目录可访问".into();
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let mut available = 0;
        let mut total = 0;
        unsafe {
            if windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                &mut total,
                std::ptr::null_mut(),
            ) != 0
            {
                h.available_bytes = Some(available);
                h.total_bytes = Some(total);
            }
            let mut volume = vec![0u16; 32768];
            if windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW(
                wide.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            ) != 0
            {
                h.drive_type =
                    match windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(volume.as_ptr()) {
                        2 => "removable",
                        3 => "local",
                        4 => "network",
                        5 => "optical",
                        6 => "ram",
                        _ => "unknown",
                    }
                    .into();
            }
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relocation_keeps_historical_identity_rebinds_only_configuration_and_rolls_back_on_audit_failure(
    ) {
        let (dir, mut c) = fixture();
        add_rule(&c);
        add_monitor(&c);
        let mut profile = organizer::profiles(&c).unwrap().remove(0);
        profile.root_ids = vec!["a".into()];
        profile.monitor_enabled = true;
        organizer::save_profile(&c, &profile).unwrap();
        c.execute(
            "INSERT INTO batches VALUES('h',?1,'completed',1)",
            [r#"{"rootId":"a"}"#],
        )
        .unwrap();
        c.execute(
            "INSERT INTO operations VALUES('op','h',0,'done',?1,'keep-receipt',NULL,NULL)",
            [r#"{"sourceRootId":"a","source":"保留.txt"}"#],
        )
        .unwrap();
        let destination = dir.path().join("新位置");
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(destination.join("另一个文件.txt"), b"keep").unwrap();
        let selection = selected(&c).into_iter().find(|s| s.id == "a").unwrap();
        assert!(relocate(&mut c, &selection, &destination, false).is_err());
        c.execute_batch("CREATE TRIGGER reject_relocation BEFORE INSERT ON authorization_audit BEGIN SELECT RAISE(ABORT,'rollback');END;").unwrap();
        assert!(relocate(&mut c, &selection, &destination, true).is_err());
        assert_eq!(organizer::roots(&c).unwrap().len(), 2);
        assert_eq!(folder_monitor::list(&c).unwrap()[0].root_id, "a");
        c.execute_batch("DROP TRIGGER reject_relocation").unwrap();
        let roots = relocate(&mut c, &selection, &destination, true).unwrap();
        let new = roots.iter().find(|r| r.id != "a" && r.id != "b").unwrap();
        assert_eq!(new.access, "readOnly");
        let old = roots.iter().find(|r| r.id == "a").unwrap();
        assert!(old.path.ends_with('a'));
        assert_eq!(old.access, "readOnly");
        let profile = organizer::profiles(&c).unwrap().remove(0);
        assert_eq!(profile.root_ids, vec![new.id.clone()]);
        assert!(!profile.monitor_enabled);
        let monitor = folder_monitor::list(&c).unwrap().remove(0);
        assert_eq!(monitor.root_id, new.id);
        assert_eq!(monitor.state, "paused");
        assert!(!monitor.automatic);
        assert!(monitor.approval.is_empty());
        let rule = organizer::load_rules(&c).unwrap().remove(0);
        assert_eq!(rule.settings.source_root_ids, vec![new.id.clone()]);
        assert_eq!(
            rule.settings.actions[0].target_root_id.as_deref(),
            Some("b")
        );
        let receipt: String = c
            .query_row("SELECT receipt FROM operations WHERE id='op'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(receipt, "keep-receipt");
        assert_eq!(
            std::fs::read(dir.path().join("a/保留.txt")).unwrap(),
            b"original"
        );
        assert_eq!(
            std::fs::read(destination.join("另一个文件.txt")).unwrap(),
            b"keep"
        );
        assert!(relocate(&mut c, &selection, &destination, true).is_err());
    }
    fn fixture() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id) ON DELETE CASCADE,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        for id in ["a", "b"] {
            let path = dir.path().join(id);
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("保留.txt"), b"original").unwrap();
            c.execute(
                "INSERT INTO roots VALUES(?1,?2,?1)",
                params![id, path.to_string_lossy()],
            )
            .unwrap();
            organizer::set_access(&c, id, "readWrite", true).unwrap();
        }
        (dir, c)
    }
    fn selected(c: &Connection) -> Vec<Selection> {
        overview(c)
            .unwrap()
            .into_iter()
            .map(|r| Selection {
                id: r.root.id,
                token: r.token,
            })
            .collect()
    }
    fn add_rule(c: &Connection) {
        let rule = serde_json::json!({"id":"rule","name":"跨目录动作链","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"归档","renameTemplate":"{name}","sourceRootIds":["a"],"actions":[{"action":"copy","targetRootId":"b"}]});
        c.execute("INSERT INTO rules VALUES('rule',?1)", [rule.to_string()])
            .unwrap();
    }
    fn add_monitor(c: &Connection) {
        let monitor = folder_monitor::Monitor {
            id: "m".into(),
            root_id: "a".into(),
            profile_id: "default".into(),
            state: "running".into(),
            interval_seconds: 60,
            stable_seconds: 30,
            recursive: true,
            excluded: vec![],
            automatic: true,
            approval: "old-confirmation".into(),
            clean_empty_folders: false,
        };
        c.execute(
            "INSERT INTO folder_monitors VALUES('m',?1)",
            [json(&monitor).unwrap()],
        )
        .unwrap();
    }
    #[test]
    fn inventory_counts_explicit_chain_bindings_and_historical_target_roots() {
        let (_dir, c) = fixture();
        add_rule(&c);
        add_monitor(&c);
        let mut p = organizer::profiles(&c).unwrap().remove(0);
        p.root_ids = vec!["a".into()];
        organizer::save_profile(&c, &p).unwrap();
        c.execute(
            "INSERT INTO batches VALUES('h',?1,'completed',1)",
            [r#"{"rootId":"a"}"#],
        )
        .unwrap();
        c.execute("INSERT INTO operations(id,batch_id,position,state,payload,receipt) VALUES('op','h',0,'done',?1,'keep-receipt')",[r#"{"sourceRootId":"a","targetRootId":"b"}"#]).unwrap();
        let rows = overview(&c).unwrap();
        assert_eq!(rows[0].profiles.len(), 1);
        assert_eq!(rows[0].monitors.len(), 1);
        assert_eq!(rows[1].rules.len(), 1);
        assert_eq!(rows[1].history_batches, 1);
        assert!(!rows[1].unused);
    }
    #[test]
    fn explicit_confirmation_stale_review_and_duplicate_selections_leave_everything_unchanged() {
        let (_dir, mut c) = fixture();
        let original = selected(&c);
        assert!(change(&mut c, &original, "readOnly", false).is_err());
        let duplicate = vec![original[0].clone(), original[0].clone()];
        assert!(change(&mut c, &duplicate, "readOnly", true).is_err());
        add_rule(&c);
        assert!(change(&mut c, &original, "readOnly", true)
            .unwrap_err()
            .contains("重新确认"));
        assert!(organizer::roots(&c)
            .unwrap()
            .iter()
            .all(|r| r.access == "readWrite"));
        assert!(audit(&c).unwrap().is_empty());
    }
    #[test]
    fn batch_readonly_revokes_source_and_target_automatic_authority_and_audits() {
        let (_dir, mut c) = fixture();
        add_rule(&c);
        add_monitor(&c);
        c.execute(
            "INSERT INTO batches VALUES('pending',?1,'preview',1)",
            [r#"{"rootId":"b"}"#],
        )
        .unwrap();
        let selection = selected(&c);
        let result = change(&mut c, &selection, "readOnly", true).unwrap();
        assert!(result.iter().all(|r| r.access == "readOnly"));
        let monitor = folder_monitor::list(&c).unwrap().remove(0);
        assert_eq!(monitor.state, "paused");
        assert!(!monitor.automatic);
        assert!(monitor.approval.is_empty());
        assert_eq!(
            c.query_row("SELECT status FROM batches WHERE id='pending'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "discarded"
        );
        assert_eq!(audit(&c).unwrap().len(), 2);
        organizer::init(&c).unwrap();
        assert_eq!(audit(&c).unwrap().len(), 2);
    }
    #[test]
    fn failed_audit_rolls_back_permissions_and_monitor_authority() {
        let (_dir, mut c) = fixture();
        add_monitor(&c);
        let selection = selected(&c);
        c.execute_batch("CREATE TRIGGER reject_audit BEFORE INSERT ON authorization_audit BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        assert!(change(&mut c, &selection, "readOnly", true).is_err());
        assert!(organizer::roots(&c)
            .unwrap()
            .iter()
            .all(|r| r.access == "readWrite"));
        assert!(folder_monitor::list(&c).unwrap()[0].automatic);
    }
    #[test]
    fn unused_removal_is_atomic_and_does_not_touch_user_files() {
        let (dir, mut c) = fixture();
        let stale = selected(&c);
        add_rule(&c);
        assert!(change(&mut c, &stale, "removeUnused", true).is_err());
        let current = selected(&c);
        assert!(change(&mut c, &current, "removeUnused", true).is_err());
        assert_eq!(organizer::roots(&c).unwrap().len(), 2);
        c.execute("DELETE FROM rules", []).unwrap();
        let current = selected(&c);
        assert!(change(&mut c, &current, "removeUnused", true)
            .unwrap()
            .is_empty());
        for id in ["a", "b"] {
            assert_eq!(
                std::fs::read(dir.path().join(id).join("保留.txt")).unwrap(),
                b"original"
            );
        }
        assert_eq!(audit(&c).unwrap().len(), 2);
    }
    #[test]
    fn confirmed_removal_keeps_history_and_dangling_scope_without_broadening() {
        let (dir, mut c) = fixture();
        add_rule(&c);
        add_monitor(&c);
        let mut p = organizer::profiles(&c).unwrap().remove(0);
        p.root_ids = vec!["a".into()];
        organizer::save_profile(&c, &p).unwrap();
        c.execute(
            "INSERT INTO batches VALUES('h',?1,'completed',1)",
            [r#"{"rootId":"a"}"#],
        )
        .unwrap();
        c.execute("INSERT INTO operations(id,batch_id,position,state,payload,receipt) VALUES('op','h',0,'done',?1,'keep-receipt')",[r#"{"sourceRootId":"a","targetRootId":"b"}"#]).unwrap();
        let selection = selected(&c).remove(0);
        change(&mut c, &[selection], "remove", true).unwrap();
        assert_eq!(organizer::profiles(&c).unwrap()[0].root_ids, vec!["a"]);
        assert_eq!(
            organizer::load_rules(&c).unwrap()[0]
                .settings
                .source_root_ids,
            vec!["a"]
        );
        assert_eq!(folder_monitor::list(&c).unwrap()[0].state, "stopped");
        assert_eq!(
            c.query_row("SELECT receipt FROM operations", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "keep-receipt"
        );
        assert!(dir.path().join("a/保留.txt").is_file());
        assert_eq!(audit(&c).unwrap()[0].after, "removed");
    }
    #[test]
    fn cached_inventory_refreshes_after_local_and_other_connection_changes() {
        let (dir, seed) = fixture();
        let db = dir.path().join("cache-test.db");
        seed.execute("VACUUM INTO ?1", [db.to_string_lossy().as_ref()])
            .unwrap();
        let c = Connection::open(&db).unwrap();
        let other = Connection::open(&db).unwrap();
        let mut cache = InventoryCache::default();
        assert!(cached_overview(&c, &mut cache).unwrap()[0]
            .profiles
            .is_empty());
        let mut p = organizer::profiles(&other).unwrap().remove(0);
        p.root_ids = vec!["a".into()];
        organizer::save_profile(&other, &p).unwrap();
        assert_eq!(
            cached_overview(&c, &mut cache).unwrap()[0].profiles.len(),
            1
        );
        organizer::set_access(&c, "a", "readOnly", true).unwrap();
        assert_eq!(
            cached_overview(&c, &mut cache).unwrap()[0].root.access,
            "readOnly"
        );
    }
    #[test]
    fn read_only_health_reports_do_not_follow_non_directories() {
        let (_dir, c) = fixture();
        let mut root = organizer::roots(&c).unwrap().remove(0);
        assert_eq!(probe(&root).state, "available");
        root.path = std::path::Path::new(&root.path)
            .join("保留.txt")
            .to_string_lossy()
            .into();
        assert_eq!(probe(&root).state, "blocked");
    }
}
