//! Application records only. This module never opens, renames or removes user files.
use crate::core;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
type Result<T> = std::result::Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub automatic: bool,
    pub snapshot_keep: u64,
    pub snapshot_days: u64,
    pub preview_days: u64,
    pub observing_limit: u64,
    pub observing_days: u64,
    pub archive_days: u64,
    pub warning_mb: u64,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            automatic: true,
            snapshot_keep: 1,
            snapshot_days: 14,
            preview_days: 1,
            observing_limit: 500,
            observing_days: 30,
            archive_days: 90,
            warning_mb: 500,
        }
    }
}
fn meta_json(col: &str) -> String {
    format!(
        "CASE WHEN typeof({col})='blob' AND substr({col},1,5)=X'46465A320A' AND instr({col},X'00')>6 THEN CAST(substr({col},6,instr({col},X'00')-6) AS TEXT) ELSE {col} END"
    )
}
pub fn init(c: &Connection) -> Result<()> {
    let tx = sql(c.unchecked_transaction())?;
    sql(tx.execute_batch("CREATE TABLE IF NOT EXISTS record_meta(kind TEXT NOT NULL,id TEXT NOT NULL,created INTEGER NOT NULL,changed INTEGER NOT NULL,revision INTEGER NOT NULL DEFAULT 1,pinned INTEGER NOT NULL DEFAULT 0,archived INTEGER NOT NULL DEFAULT 0,purpose TEXT NOT NULL DEFAULT 'unknown',scope TEXT NOT NULL DEFAULT '',PRIMARY KEY(kind,id));
    CREATE INDEX IF NOT EXISTS record_meta_age ON record_meta(kind,created,id);
    CREATE TABLE IF NOT EXISTS record_leases(owner TEXT NOT NULL,kind TEXT NOT NULL,id TEXT NOT NULL,expires INTEGER NOT NULL,PRIMARY KEY(owner,kind,id));
    CREATE INDEX IF NOT EXISTS record_leases_expiry ON record_leases(expires);
    CREATE TABLE IF NOT EXISTS maintenance_runs(id TEXT PRIMARY KEY,created INTEGER NOT NULL,payload TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS batches_created_id ON batches(created DESC,id DESC);
    CREATE INDEX IF NOT EXISTS batches_status_time ON batches(status,created DESC,id DESC);
    CREATE INDEX IF NOT EXISTS operations_state_batch ON operations(state,batch_id);
    CREATE INDEX IF NOT EXISTS queue_state_time ON queue(state,created,id);"))?;
    for (table, created) in [
        ("scans", "timestamp"),
        ("duplicate_reports", "created"),
        ("preview_snapshots", "CAST(strftime('%s','now') AS INTEGER)"),
        ("batches", "created"),
        ("queue", "created"),
        ("folder_runs", "created"),
    ] {
        sql(tx.execute_batch(&format!("INSERT OR IGNORE INTO record_meta(kind,id,created,changed) SELECT '{table}',id,{created},CAST(strftime('%s','now') AS INTEGER) FROM {table};
        CREATE TRIGGER IF NOT EXISTS retention_{table}_insert AFTER INSERT ON {table} BEGIN INSERT OR REPLACE INTO record_meta(kind,id,created,changed) VALUES('{table}',NEW.id,{},CAST(strftime('%s','now') AS INTEGER));END;
        CREATE TRIGGER IF NOT EXISTS retention_{table}_update AFTER UPDATE ON {table} BEGIN UPDATE record_meta SET changed=CAST(strftime('%s','now') AS INTEGER),revision=revision+1 WHERE kind='{table}' AND id=NEW.id;END;
        CREATE TRIGGER IF NOT EXISTS retention_{table}_delete AFTER DELETE ON {table} BEGIN DELETE FROM record_meta WHERE kind='{table}' AND id=OLD.id;DELETE FROM record_leases WHERE kind='{table}' AND id=OLD.id;END;",if created.starts_with("CAST"){created.into()}else{format!("NEW.{created}")})))?;
    }
    // An acknowledged batch must reappear when its operation evidence changes.
    for (event, row) in [("INSERT", "NEW"), ("UPDATE", "NEW"), ("DELETE", "OLD")] {
        sql(tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS attention_operation_{} AFTER {event} ON operations BEGIN UPDATE record_meta SET revision=revision+1 WHERE kind='batches' AND id={row}.batch_id AND EXISTS(SELECT 1 FROM batches b WHERE b.id={row}.batch_id AND json_extract(b.payload,'$.attentionReview') IS NOT NULL);END;",event.to_lowercase())))?;
    }
    // Existing timestamps are preserved. Unknown scope is deliberately not guessed.
    let dup_meta = meta_json("payload");
    sql(tx.execute_batch(&format!(
        "UPDATE record_meta SET purpose='duplicates',scope='full' WHERE kind='scans' AND purpose='unknown' AND id IN(SELECT CASE WHEN json_valid({dup_meta}) THEN json_extract({dup_meta},'$.scanId') END FROM duplicate_reports);
      DELETE FROM operations WHERE receipt IS NULL AND undo_receipt IS NULL AND state IN ('unmatched','ready','blocked','conflict') AND batch_id IN (SELECT id FROM batches WHERE status='discarded');
      DELETE FROM operations WHERE state='unmatched' AND batch_id IN (SELECT id FROM batches WHERE status='superseded');
      CREATE TABLE IF NOT EXISTS monitor_record_state(monitor_id TEXT PRIMARY KEY,signature TEXT NOT NULL);"
    )))?;
    sql(tx.commit())
}
pub fn tag_scan(c: &Connection, id: &str, purpose: &str, scope: &str) -> Result<()> {
    sql(c.execute(
        "UPDATE record_meta SET purpose=?1,scope=?2 WHERE kind='scans' AND id=?3",
        params![purpose, scope, id],
    ))?;
    Ok(())
}
pub fn policy(c: &Connection) -> Result<Policy> {
    let value: Option<String> = sql(c
        .query_row(
            "SELECT value FROM settings WHERE key='maintenance.retention'",
            [],
            |r| r.get(0),
        )
        .optional())?;
    let p = value.map_or(Ok(Policy::default()), |v| {
        serde_json::from_str(&v).map_err(|_| "保留策略无效，请重新保存".to_string())
    })?;
    validate_policy(&p)?;
    Ok(p)
}
fn validate_policy(p: &Policy) -> Result<()> {
    if !(1..=20).contains(&p.snapshot_keep)
        || !(1..=365).contains(&p.snapshot_days)
        || !(0..=90).contains(&p.preview_days)
        || !(100..=10_000).contains(&p.observing_limit)
        || !(7..=365).contains(&p.observing_days)
        || !(30..=3650).contains(&p.archive_days)
        || !(50..=10_000).contains(&p.warning_mb)
    {
        return Err("保留数量、期限或预警值超出范围".into());
    }
    Ok(())
}

pub fn set_policy(c: &Connection, p: &Policy, confirmed: bool) -> Result<()> {
    validate_policy(p)?;
    let current_auto = policy(c).map(|cur| cur.automatic).unwrap_or(false);
    if p.automatic && !current_auto && !confirmed {
        return Err("启用自动记录维护前必须明确确认范围".into());
    }
    sql(c.execute("INSERT INTO settings VALUES('maintenance.retention',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",params![serde_json::to_string(p).map_err(|e|e.to_string())?,core::now()]))?;
    Ok(())
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub kind: String,
    pub id: String,
    pub revision: u64,
    pub bytes: u64,
    pub action: String,
    pub reason: String,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub kind: String,
    pub label: String,
    pub records: u64,
    pub bytes: u64,
    pub reclaimable_records: u64,
    pub reclaimable_bytes: u64,
    pub protected_records: u64,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Protection {
    pub reason: String,
    pub records: u64,
    pub bytes: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub policy: Policy,
    pub groups: Vec<Group>,
    pub protections: Vec<Protection>,
    pub candidates: Vec<Candidate>,
    pub reclaimable_bytes: u64,
    pub reclaimable_records: u64,
    pub archive_records: u64,
    pub protected_bytes: u64,
    pub logical_bytes: u64,
    pub reusable_bytes: u64,
    pub database_bytes: u64,
    #[serde(default)]
    pub wal_bytes: u64,
    #[serde(default)]
    pub migration_backup_bytes: u64,
    #[serde(default)]
    pub migration_backup_count: u64,
    pub warning: bool,
    pub recovery_review: u64,
    pub limited: bool,
    pub has_more: bool,
    pub checked_at: u64,
    #[serde(default)]
    pub last_auto_run: Option<Outcome>,
}
struct Row {
    kind: String,
    id: String,
    created: u64,
    changed: u64,
    revision: u64,
    pinned: bool,
    archived: bool,
    purpose: String,
    scope: String,
    bytes: u64,
    root: String,
    status: String,
    valid: bool,
    expires: u64,
}
fn string_set(c: &Connection, query: &str) -> Result<HashSet<String>> {
    let mut q = sql(c.prepare(query))?;
    let values = sql(q.query_map([], |r| r.get::<_, Option<String>>(0)))?
        .filter_map(|r| match r {
            Ok(Some(v)) => Some(Ok(v)),
            Ok(None) => None,
            Err(e) => Some(Err(e.to_string())),
        })
        .collect();
    values
}
fn refs(c: &Connection, table: &str, key: &str, skip: &HashSet<String>) -> Result<HashSet<String>> {
    let mj = meta_json("payload");
    let mut q = sql(c.prepare(&format!(
        "SELECT id,CASE WHEN json_valid({mj}) THEN json_extract({mj},'$.{key}') END FROM {table}"
    )))?;
    let rows = sql(q.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    }))?;
    let mut result = HashSet::new();
    for row in rows {
        let (id, value) = sql(row)?;
        if !skip.contains(&format!("{table}:{id}")) {
            if let Some(v) = value {
                result.insert(v);
            }
        }
    }
    Ok(result)
}
fn active_batch_refs(c: &Connection, skip: &HashSet<String>) -> Result<HashSet<String>> {
    let mut q = sql(c.prepare(
        "SELECT id,CASE WHEN json_valid(payload) THEN json_extract(payload,'$.scanId') END FROM batches WHERE status IN ('preview','discarded','superseded')",
    ))?;
    let rows = sql(q.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    }))?;
    let mut result = HashSet::new();
    for row in rows {
        let (id, value) = sql(row)?;
        if !skip.contains(&format!("batches:{id}")) {
            if let Some(v) = value {
                result.insert(v);
            }
        }
    }
    Ok(result)
}
fn rows(c: &Connection, table: &str, now: u64) -> Result<(Vec<Row>, bool)> {
    let mj = meta_json("t.payload");
    let (root, status, expires): (String, String, String) = match table {
        "scans" => (
            "t.root_id".into(),
            format!("CASE WHEN NOT json_valid({mj}) THEN 'incomplete' WHEN COALESCE(json_extract({mj},'$.cancelled'),1)=0 AND COALESCE(json_array_length({mj},'$.warnings'),0)=0 THEN 'complete' ELSE 'incomplete' END"),
            "0".into(),
        ),
        "duplicate_reports" => (
            "t.root_id".into(),
            format!("CASE WHEN NOT json_valid({mj}) THEN 'incomplete' WHEN COALESCE(json_extract({mj},'$.cancelled'),1)=0 THEN 'complete' ELSE 'incomplete' END"),
            "0".into(),
        ),
        "queue" => ("t.root_id".into(), "t.state".into(), "0".into()),
        "batches" => (
            "CASE WHEN json_valid(t.payload) THEN COALESCE(json_extract(t.payload,'$.rootId'),'') ELSE '' END".into(),
            "t.status".into(),
            "CASE WHEN json_valid(t.payload) THEN COALESCE(json_extract(t.payload,'$.expiresAt'),0) ELSE 0 END".into(),
        ),
        "folder_runs" => (
            "t.monitor_id".into(),
            "CASE WHEN json_valid(t.payload) THEN COALESCE(json_extract(t.payload,'$.status'),'') ELSE '' END".into(),
            "0".into(),
        ),
        _ => (
            format!("CASE WHEN json_valid({mj}) THEN COALESCE(json_extract({mj},'$.rootId'),'') ELSE '' END"),
            "''".into(),
            "0".into(),
        ),
    };
    let size = if table == "batches" {
        "length(CAST(t.payload AS BLOB))+COALESCE((SELECT SUM(length(CAST(o.payload AS BLOB))+COALESCE(length(CAST(o.receipt AS BLOB)),0)+COALESCE(length(CAST(o.undo_receipt AS BLOB)),0)+COALESCE(length(CAST(o.error AS BLOB)),0)) FROM operations o WHERE o.batch_id=t.id),0)"
    } else if table == "queue" {
        "length(root_id)+length(profile_id)+length(scan_id)+length(state)"
    } else {
        "length(CAST(t.payload AS BLOB))"
    };
    let valid: String = if table == "queue" {
        "1".into()
    } else if matches!(table, "scans" | "duplicate_reports" | "preview_snapshots") {
        format!("json_valid({mj})")
    } else {
        "json_valid(t.payload)".into()
    };
    let created = if table == "folder_runs" {
        "t.created"
    } else {
        "m.created"
    };
    let mut q=sql(c.prepare(&format!("SELECT t.id,{created},m.changed,m.revision,m.pinned,m.archived,m.purpose,m.scope,{size},{root},{status},{valid},{expires} FROM {table} t JOIN record_meta m ON m.kind='{table}' AND m.id=t.id ORDER BY {created} DESC,t.id DESC LIMIT 200001")))?;
    let mut values = sql(q.query_map([], |r| {
        Ok(Row {
            kind: table.into(),
            id: r.get(0)?,
            created: r.get(1)?,
            changed: r.get(2)?,
            revision: r.get(3)?,
            pinned: r.get(4)?,
            archived: r.get(5)?,
            purpose: r.get(6)?,
            scope: r.get(7)?,
            bytes: r.get(8)?,
            root: r.get(9)?,
            status: r.get(10)?,
            valid: r.get(11)?,
            expires: r.get(12)?,
        })
    }))?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(|e| e.to_string())?;
    let limited = values.len() > 200000;
    values.truncate(200000);
    // Missing legacy age is represented by migration time, never by an invented old date.
    for r in &mut values {
        if r.created > now {
            r.valid = false;
        }
    }
    Ok((values, limited))
}
pub fn inventory(c: &Connection, now: u64) -> Result<Inventory> {
    inventory_for_mode(c, now, false)
}
pub fn inventory_for_mode(c: &Connection, now: u64, automatic: bool) -> Result<Inventory> {
    let p = policy(c)?;
    let mut all = vec![];
    let mut limited = false;
    for kind in [
        "batches",
        "queue",
        "duplicate_reports",
        "scans",
        "preview_snapshots",
        "folder_runs",
    ] {
        let (r, l) = rows(c, kind, now)?;
        all.extend(r);
        limited |= l;
    }
    let leases = string_set(
        c,
        &format!("SELECT kind||':'||id FROM record_leases WHERE expires>={now}"),
    )?;
    let receipts=string_set(c,"SELECT DISTINCT batch_id FROM operations WHERE receipt IS NOT NULL OR undo_receipt IS NOT NULL OR state IN ('running','done','copied','failed','undoing','undone')")?;
    let issues = string_set(
        c,
        "SELECT DISTINCT batch_id FROM operations WHERE state IN ('blocked','conflict','failed','copied')",
    )?;
    let linked = string_set(
        c,
        &format!(
            "SELECT CASE WHEN json_valid(r.payload) THEN json_extract(r.payload,'$.batchId') END \
             FROM folder_runs r \
             LEFT JOIN batches b ON b.id=json_extract(r.payload,'$.batchId') \
             WHERE CASE WHEN json_valid(r.payload) THEN json_extract(r.payload,'$.status') NOT IN ('observing','unmatched','fallback') ELSE 1 END \
             AND (b.id IS NULL OR (b.status != 'discarded' AND NOT (b.status='preview' AND COALESCE(json_extract(b.payload,'$.expiresAt'),0)>0 AND COALESCE(json_extract(b.payload,'$.expiresAt'),0)<{now})))"
        ),
    )?;
    let recent: HashSet<String> = HashSet::new();
    let mut protect: BTreeMap<String, Protection> = BTreeMap::new();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut candidates = vec![];
    let mut has_more = false;
    let mut planned = HashSet::new();
    let mut ranks: HashMap<String, u64> = HashMap::new();
    let dup_meta = meta_json("payload");
    let unknown_refs: bool = sql(c.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM batches WHERE NOT json_valid(payload) OR (CASE WHEN json_valid(payload) THEN json_extract(payload,'$.scanId') IS NULL ELSE 1 END)) OR EXISTS(SELECT 1 FROM duplicate_reports WHERE NOT json_valid({dup_meta}) OR (CASE WHEN json_valid({dup_meta}) THEN json_extract({dup_meta},'$.scanId') IS NULL ELSE 1 END))"
        ),
        [],
        |r| r.get(0),
    ))?;
    let mut batch_refs = HashSet::new();
    let mut active_scan_batch_refs = HashSet::new();
    let mut queue_refs = HashSet::new();
    let mut report_refs = HashSet::new();
    let full_complete_roots: HashSet<String> = all
        .iter()
        .filter(|r| r.kind == "scans" && r.purpose == "full" && r.status == "complete" && r.valid)
        .map(|r| r.root.clone())
        .collect();
    let mut recovery_review = 0;
    let mut archive_records = 0;
    let mut previous_kind = String::new();
    for row in &all {
        if matches!(
            row.kind.as_str(),
            "duplicate_reports" | "scans" | "preview_snapshots"
        ) && previous_kind != row.kind
        {
            batch_refs = refs(c, "batches", "scanId", &planned)?;
            active_scan_batch_refs = active_batch_refs(c, &planned)?;
            queue_refs.clear();
            let mut q = sql(c.prepare("SELECT id,scan_id FROM queue"))?;
            for r in sql(q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))))?
            {
                let (id, s) = sql(r)?;
                if !planned.contains(&format!("queue:{id}")) {
                    queue_refs.insert(s);
                }
            }
            report_refs = refs(c, "duplicate_reports", "scanId", &planned)?;
        }
        previous_kind = row.kind.clone();
        let key = format!("{}:{}", row.kind, row.id);
        let counter = ranks
            .entry(format!(
                "{}:{}:{}:{}:{}",
                row.kind,
                row.root,
                row.purpose,
                row.scope,
                if row.kind == "folder_runs" && row.status == "observing" {
                    "observing"
                } else {
                    "other"
                }
            ))
            .or_default();
        let rank = if row.status == "incomplete" {
            u64::MAX
        } else {
            *counter += 1;
            *counter
        };
        let old = |days: u64| {
            (if row.kind == "folder_runs" {
                row.changed
            } else {
                row.created
            })
            .saturating_add(days * 86400)
                < now
        };
        let mut reason = None;
        let mut action = None;
        if !row.valid {
            reason = Some("格式、时间或关联不明");
        } else if unknown_refs
            && matches!(
                row.kind.as_str(),
                "scans" | "preview_snapshots" | "duplicate_reports"
            )
        {
            reason = Some("存在无法解析的恢复引用，保守保留");
        } else if row.pinned {
            reason = Some("用户固定保留");
        } else if leases.contains(&key)
            || (row.kind == "folder_runs" && leases.contains(&format!("monitor:{}", row.root)))
        {
            reason = Some("当前页面或确认流程正在使用");
        } else {
            match row.kind.as_str() {
                "batches" => {
                    if receipts.contains(&row.id)
                        || !matches!(row.status.as_str(), "preview" | "discarded" | "superseded")
                    {
                        if old(180) {
                            recovery_review += 1;
                        }
                        reason = Some("执行历史与恢复凭据保留");
                        if !row.archived
                            && old(p.archive_days)
                            && matches!(row.status.as_str(), "completed" | "cancelled" | "undone")
                            && !issues.contains(&row.id)
                        {
                            action = Some(("archive", "归档展示，保留全部恢复凭据"));
                        }
                    } else if recent.contains(&row.id) || linked.contains(&row.id) {
                        reason = Some("仍有任务或最近预览入口引用");
                    } else if row.status == "preview" && (row.expires >= now || row.expires == 0) {
                        reason = Some("有效预览或有效期不明");
                    } else if row.status == "preview" && issues.contains(&row.id) {
                        reason = Some("尚有未处理冲突或阻止项");
                    } else if row
                        .changed
                        .max(if row.status == "preview" {
                            row.expires
                        } else {
                            0
                        })
                        .saturating_add(p.preview_days * 86400)
                        < now
                    {
                        action = Some(("delete", "未执行终态或失效预览已过诊断期"));
                    }
                }
                "queue" => {
                    if row.status == "pending" {
                        reason = Some("待处理任务");
                    } else if !matches!(row.status.as_str(), "dismissed" | "reviewed") {
                        reason = Some("任务状态不明");
                    } else if row.changed.saturating_add(p.preview_days * 86400) < now {
                        action = Some(("delete", "终态待办已过诊断期"));
                    }
                }
                "duplicate_reports" => {
                    let scan: Option<String> = sql(c.query_row(
                        &format!("SELECT json_extract({dup_meta},'$.scanId') FROM duplicate_reports WHERE id=?1"),
                        [&row.id],
                        |r| r.get(0),
                    ))?;
                    if scan.as_ref().is_some_and(|id| {
                        active_scan_batch_refs.contains(id) || queue_refs.contains(id)
                    }) {
                        reason = Some("查重结果仍被计划引用");
                    } else if row.status == "incomplete" && !old(p.preview_days) {
                        reason = Some("未完成检测结果诊断期");
                    } else if rank == 1 {
                        reason = Some("最新可用检测结果");
                    } else if old(p.snapshot_days) || rank > 1 {
                        action = Some(("delete", "已有更新的查重结果，旧查重缓存可回收"));
                    }
                }
                "scans" | "preview_snapshots" => {
                    let scan_batch_refs = if row.kind == "preview_snapshots" {
                        &batch_refs
                    } else {
                        &active_scan_batch_refs
                    };
                    let effective_keep = if row.kind == "scans" && row.purpose == "duplicates" {
                        1
                    } else {
                        p.snapshot_keep
                    };
                    if row.purpose == "unknown"
                        && row.kind == "scans"
                        && (row.status != "complete" || !full_complete_roots.contains(&row.root))
                    {
                        reason = Some("旧版或未知扫描范围，保守保留");
                    } else if scan_batch_refs.contains(&row.id)
                        || queue_refs.contains(&row.id)
                        || report_refs.contains(&row.id)
                    {
                        reason = Some("扫描仍被预览、待办或查重引用");
                    } else if row.status == "incomplete" && !old(p.preview_days) {
                        reason = Some("未完成扫描结果诊断期");
                    } else if row.kind == "scans"
                        && row.purpose != "unknown"
                        && rank == 1
                        && row.purpose != "selected"
                    {
                        reason = Some("本范围最新可用快照");
                    } else if row.kind == "scans"
                        && row.purpose == "unknown"
                        && full_complete_roots.contains(&row.root)
                    {
                        action = Some(("delete", "旧版扫描已被新版完整扫描替代"));
                    } else if old(if row.kind == "preview_snapshots" {
                        p.preview_days
                    } else {
                        p.snapshot_days
                    }) || (row.kind == "scans" && rank > effective_keep)
                    {
                        action = Some(("delete", "无引用缓存超过保留期限或份数"));
                    }
                }
                "folder_runs" => {
                    if row.status == "observing" {
                        if old(p.observing_days) || rank > p.observing_limit {
                            action = Some(("delete", "普通观察超过保留期限或数量"));
                        }
                    } else if matches!(row.status.as_str(), "unmatched" | "fallback") {
                        if old(p.observing_days) {
                            action = Some(("delete", "无命中或降级观察记录超过保留期限"));
                        }
                    } else if row.status == "preview" && old(p.preview_days) {
                        let still_live: bool = c
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM folder_runs r JOIN batches b ON b.id=json_extract(r.payload,'$.batchId') WHERE r.id=?1 AND b.status='preview' AND (COALESCE(json_extract(b.payload,'$.expiresAt'),0)=0 OR COALESCE(json_extract(b.payload,'$.expiresAt'),0)>?2))",
                                params![&row.id, now],
                                |r| r.get(0),
                            )
                            .unwrap_or(true);
                        if !still_live {
                            action = Some(("delete", "已过期或已丢弃的监控预览记录超过保留期限"));
                        } else {
                            reason = Some("重要监控事件或未解决异常");
                        }
                    } else {
                        reason = Some("重要监控事件或未解决异常");
                        if !row.archived
                            && old(p.archive_days)
                            && matches!(row.status.as_str(), "completed" | "unmatched")
                        {
                            action = Some(("archive", "归档重要事件，保留详情及恢复引用"));
                        }
                    }
                }
                _ => {}
            }
        }
        let label = match row.kind.as_str() {
            "batches" => "预览与执行批次",
            "queue" => "待办记录",
            "duplicate_reports" => "查重缓存",
            "scans" => "扫描快照",
            "preview_snapshots" => "任务专用快照",
            _ => "监控运行记录",
        };
        let g = groups.entry(row.kind.clone()).or_insert_with(|| Group {
            kind: row.kind.clone(),
            label: label.into(),
            ..Group::default()
        });
        g.records += 1;
        g.bytes += row.bytes;
        if let Some((operation, why)) = action {
            if candidates.len() < 5000 {
                if operation == "delete" {
                    planned.insert(format!("{}:{}", row.kind, row.id));
                    g.reclaimable_records += 1;
                    g.reclaimable_bytes += row.bytes;
                } else {
                    archive_records += 1;
                }
                candidates.push(Candidate {
                    kind: row.kind.clone(),
                    id: row.id.clone(),
                    revision: row.revision,
                    bytes: if operation == "delete" { row.bytes } else { 0 },
                    action: operation.into(),
                    reason: why.into(),
                });
            } else {
                has_more = true;
            }
        } else if let Some(reason) = reason {
            g.protected_records += 1;
            let p = protect.entry(reason.into()).or_insert_with(|| Protection {
                reason: reason.into(),
                ..Protection::default()
            });
            p.records += 1;
            p.bytes += row.bytes;
        }
    }
    // Derived per-root search index: disposable cache that rebuilds on next scan.
    let has_search_index: bool = sql(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='scan_search_meta')",
        [],
        |r| r.get(0),
    ))?;
    if has_search_index {
        let mut q = sql(c.prepare(
            "SELECT m.root_id, m.scan_id, COUNT(e.rowid), COALESCE(SUM(length(CAST(e.path AS BLOB))+length(CAST(e.name_key AS BLOB))+length(CAST(e.category AS BLOB))+48),0), COALESCE(rm.revision,1), COALESCE(s.timestamp,0) \
             FROM scan_search_meta m \
             LEFT JOIN scan_search_entries e ON e.root_id=m.root_id \
             LEFT JOIN record_meta rm ON rm.kind='scans' AND rm.id=m.scan_id \
             LEFT JOIN scans s ON s.id=m.scan_id \
             GROUP BY m.root_id, m.scan_id \
             ORDER BY COALESCE(s.timestamp,0) DESC, m.root_id ASC",
        ))?;
        let index_rows = sql(q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, u64>(2)?,
                r.get::<_, u64>(3)?,
                r.get::<_, u64>(4)?,
                r.get::<_, u64>(5)?,
            ))
        }))?;
        let mut active_auto_kept = 0u64;
        for row in index_rows {
            let (root_id, scan_id, entry_count, est_bytes, scan_rev, scan_ts) = sql(row)?;
            let g = groups
                .entry("scan_search_meta".into())
                .or_insert_with(|| Group {
                    kind: "scan_search_meta".into(),
                    label: "目录搜索索引".into(),
                    ..Group::default()
                });
            g.records += 1;
            g.bytes += est_bytes;
            let recent_for_auto = automatic
                && active_auto_kept < 2
                && scan_ts > 0
                && scan_ts.saturating_add(3 * 86400) >= now;
            if leases.contains(&format!("scans:{scan_id}")) {
                g.protected_records += 1;
                let pr = protect
                    .entry("当前页面正在使用目录搜索索引".into())
                    .or_insert_with(|| Protection {
                        reason: "当前页面正在使用目录搜索索引".into(),
                        ..Protection::default()
                    });
                pr.records += 1;
                pr.bytes += est_bytes;
            } else if recent_for_auto {
                active_auto_kept += 1;
                g.protected_records += 1;
                let pr = protect
                    .entry("近期活跃目录搜索索引保留".into())
                    .or_insert_with(|| Protection {
                        reason: "近期活跃目录搜索索引保留".into(),
                        ..Protection::default()
                    });
                pr.records += 1;
                pr.bytes += est_bytes;
            } else if candidates.len() < 5000 {
                g.reclaimable_records += 1;
                g.reclaimable_bytes += est_bytes;
                candidates.push(Candidate {
                    kind: "scan_search_meta".into(),
                    id: root_id,
                    revision: scan_rev.saturating_add(entry_count),
                    bytes: est_bytes,
                    action: "delete".into(),
                    reason: "派生目录检索索引，下次扫描自动重建".into(),
                });
            } else {
                has_more = true;
            }
        }
    }
    // These tables are counted but never offered as cache candidates.
    for (table, label, bytes_column) in [
        (
            "folder_outputs",
            "防循环输出标记",
            "length(path)+length(signature)",
        ),
        (
            "folder_observations",
            "文件稳定性状态",
            "length(path)+length(signature)",
        ),
        ("profile_backups", "方案恢复备份", "length(payload)"),
        ("authorization_audit", "授权审计", "length(actor)+length(action)+length(root_name)+length(root_path)+length(before_access)+length(after_access)"),
    ] {
        let size_query = format!("SELECT COUNT(*),COALESCE(SUM({bytes_column}),0) FROM {table}");
        let (records, bytes): (u64, u64) =
            sql(c.query_row(&size_query, [], |r| Ok((r.get(0)?, r.get(1)?))))?;
        groups.insert(
            table.into(),
            Group {
                kind: table.into(),
                label: label.into(),
                records,
                bytes,
                protected_records: records,
                ..Group::default()
            },
        );
        if records > 0 {
            let reason = "防循环、稳定性、备份与审计保留";
            let p = protect.entry(reason.into()).or_insert_with(|| Protection {
                reason: reason.into(),
                ..Protection::default()
            });
            p.records += records;
            p.bytes += bytes;
        }
    }
    let groups: Vec<_> = groups.into_values().collect();
    let protections: Vec<_> = protect.into_values().collect();
    let logical_bytes = groups.iter().map(|g| g.bytes).sum();
    let reclaimable_bytes = groups.iter().map(|g| g.reclaimable_bytes).sum();
    let reclaimable_records = groups.iter().map(|g| g.reclaimable_records).sum();
    let page_size: u64 = sql(c.query_row("PRAGMA page_size", [], |r| r.get(0)))?;
    let page_count: u64 = sql(c.query_row("PRAGMA page_count", [], |r| r.get(0)))?;
    let free: u64 = sql(c.query_row("PRAGMA freelist_count", [], |r| r.get(0)))?;
    let last_auto_run: Option<Outcome> = c
        .query_row(
            "SELECT payload FROM maintenance_runs WHERE json_valid(payload) AND json_extract(payload,'$.automatic')=1 ORDER BY created DESC,id DESC LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Outcome>(&s).ok());
    Ok(Inventory {
        warning: logical_bytes > p.warning_mb * 1024 * 1024,
        policy: p,
        protected_bytes: protections.iter().map(|p| p.bytes).sum(),
        groups,
        protections,
        candidates,
        reclaimable_bytes,
        reclaimable_records,
        archive_records,
        logical_bytes,
        reusable_bytes: free * page_size,
        database_bytes: page_count * page_size,
        wal_bytes: 0,
        migration_backup_bytes: 0,
        migration_backup_count: 0,
        recovery_review,
        limited,
        has_more,
        checked_at: now,
        last_auto_run,
    })
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub id: String,
    pub deleted: u64,
    pub archived: u64,
    pub estimated_bytes: u64,
    pub completed_at: u64,
    pub automatic: bool,
    #[serde(default)]
    pub compacted: bool,
    #[serde(default)]
    pub disk_freed_bytes: u64,
}
pub fn execute(
    c: &mut Connection,
    id: &str,
    expected: &[Candidate],
    expected_policy: &Policy,
    confirmed: bool,
    automatic: bool,
    now: u64,
) -> Result<Outcome> {
    if !confirmed {
        return Err("请明确确认仅维护应用记录和缓存".into());
    }
    if let Some(text) = sql(c
        .query_row(
            "SELECT payload FROM maintenance_runs WHERE id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional())?
    {
        return serde_json::from_str(&text).map_err(|e| e.to_string());
    }
    let tx = sql(c.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let current = inventory_for_mode(&tx, now, automatic)?;
    if &current.policy != expected_policy {
        return Err("保留策略已变化，请重新生成清理预览".into());
    }
    // Validate the whole dependency plan, not just its old subset: a newly eligible
    // parent may still reference a cache and must not be silently omitted.
    if current.candidates != expected {
        return Err("记录、引用或保护状态已变化，未执行清理，请重新预览".into());
    }
    let mut result = Outcome {
        id: id.into(),
        deleted: 0,
        archived: 0,
        estimated_bytes: 0,
        completed_at: now,
        automatic,
        compacted: false,
        disk_freed_bytes: 0,
    };
    for row in expected {
        if row.action == "archive" {
            sql(tx.execute(
                "UPDATE record_meta SET archived=1,revision=revision+1 WHERE kind=?1 AND id=?2",
                params![row.kind, row.id],
            ))?;
            result.archived += 1;
        } else if row.kind == "scan_search_meta" {
            let _ = sql(tx.execute(
                "DELETE FROM scan_search_entries WHERE root_id=?1",
                [&row.id],
            ))?;
            let n = sql(tx.execute("DELETE FROM scan_search_meta WHERE root_id=?1", [&row.id]))?;
            result.deleted += n as u64;
            result.estimated_bytes += row.bytes;
        } else if matches!(
            row.kind.as_str(),
            "batches"
                | "queue"
                | "duplicate_reports"
                | "scans"
                | "preview_snapshots"
                | "folder_runs"
        ) {
            let n = sql(tx.execute(&format!("DELETE FROM {} WHERE id=?1", row.kind), [&row.id]))?;
            result.deleted += n as u64;
            result.estimated_bytes += row.bytes;
        } else {
            return Err("清理类别不在允许范围内".into());
        }
    }
    sql(tx.execute("DELETE FROM record_leases WHERE expires<?1", [now]))?;
    let _ = crate::folder_monitor::cleanup_stale_outputs(&tx, 500);
    sql(tx.execute(
        "INSERT INTO maintenance_runs VALUES(?1,?2,?3)",
        params![
            id,
            now,
            serde_json::to_string(&result).map_err(|e| e.to_string())?
        ],
    ))?;
    sql(tx.execute("DELETE FROM maintenance_runs WHERE id NOT IN(SELECT id FROM maintenance_runs ORDER BY created DESC,id DESC LIMIT 100)",[]))?;
    sql(tx.commit())?;
    Ok(result)
}
pub fn hold(c: &Connection, owner: &str, items: &[(String, String)], now: u64) -> Result<()> {
    if uuid::Uuid::parse_str(owner).is_err() || items.len() > 8 {
        return Err("页面保护标识无效".into());
    }
    let tx = sql(c.unchecked_transaction())?;
    sql(tx.execute("DELETE FROM record_leases WHERE owner=?1", [owner]))?;
    for (kind, id) in items {
        if !matches!(
            kind.as_str(),
            "scans" | "batches" | "duplicate_reports" | "preview_snapshots" | "monitor"
        ) {
            return Err("页面保护类别无效".into());
        }
        sql(tx.execute(
            "INSERT INTO record_leases VALUES(?1,?2,?3,?4)",
            params![owner, kind, id, now + 300],
        ))?;
    }
    sql(tx.commit())
}
pub fn pin(c: &Connection, kind: &str, id: &str, value: bool) -> Result<()> {
    if !matches!(kind, "scans" | "duplicate_reports" | "batches") {
        return Err("此类别不支持固定".into());
    }
    if sql(c.execute(
        "UPDATE record_meta SET pinned=?1,revision=revision+1 WHERE kind=?2 AND id=?3",
        params![value, kind, id],
    ))? != 1
    {
        return Err("记录不存在".into());
    }
    Ok(())
}

/// Transparently upgrades legacy plain-JSON and v1 Base64 scan & duplicate
/// payloads into compact v2 binary DEFLATE blobs before VACUUM.
pub fn shrink_legacy_payloads(c: &mut Connection) -> Result<u64> {
    let mut updated = 0u64;
    let tx = sql(c.transaction_with_behavior(TransactionBehavior::Immediate))?;
    for table in ["scans", "preview_snapshots", "duplicate_reports"] {
        let mut last = i64::MIN;
        loop {
            // Bound memory to one large legacy text payload instead of reading the whole table.
            let mut q = sql(tx.prepare(&format!(
                "SELECT rowid, payload FROM {table} WHERE rowid>?1 AND typeof(payload)='text' AND length(CAST(payload AS BLOB)) > 4096 ORDER BY rowid LIMIT 1"
            )))?;
            let mut rows = sql(q.query([last]))?;
            let Some(row) = sql(rows.next())? else { break };
            let rowid: i64 = sql(row.get(0))?;
            let payload: String = sql(row.get(1))?;
            drop(rows);
            drop(q);
            last = rowid;
            let encoded = if table == "duplicate_reports" {
                crate::compact_json::decode::<crate::duplicates::Report>(&payload)
                    .and_then(|report| crate::compact_json::encode_duplicate_report(&report))
            } else {
                crate::compact_json::decode::<core::Scan>(&payload)
                    .and_then(|scan| crate::compact_json::encode_scan(&scan))
            };
            if let Ok(encoded) = encoded {
                if encoded.is_v2_blob() && encoded.len() + 256 < payload.len() {
                    sql(tx.execute(
                        &format!("UPDATE {table} SET payload=?1 WHERE rowid=?2"),
                        params![encoded, rowid],
                    ))?;
                    updated += 1;
                }
            }
        }
    }

    sql(tx.commit())?;
    Ok(updated)
}

#[cfg(windows)]
pub fn available_disk_bytes(dir: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0u64;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Some(available)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn available_disk_bytes(_dir: &std::path::Path) -> Option<u64> {
    None
}

/// Decides whether background auto-compaction is worthwhile (avoids unnecessary SSD wear).
pub fn needs_compaction(c: &Connection, wal_bytes: u64, min_reusable_bytes: u64) -> Result<bool> {
    let page_size: u64 = sql(c.query_row("PRAGMA page_size", [], |r| r.get(0)))?;
    let page_count: u64 = sql(c.query_row("PRAGMA page_count", [], |r| r.get(0)))?;
    let free: u64 = sql(c.query_row("PRAGMA freelist_count", [], |r| r.get(0)))?;
    let db_bytes = page_count.saturating_mul(page_size);
    let reusable = free.saturating_mul(page_size);
    if reusable >= min_reusable_bytes {
        return Ok(true);
    }
    if db_bytes >= 8 * 1024 * 1024 && reusable.saturating_mul(4) >= db_bytes {
        return Ok(true);
    }
    if wal_bytes >= 16 * 1024 * 1024 {
        return Ok(true);
    }
    for table in ["scans", "preview_snapshots", "duplicate_reports"] {
        let has_legacy: bool = sql(c.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM {table} WHERE typeof(payload)='text' AND length(CAST(payload AS BLOB)) > 4096)"
            ),
            [],
            |r| r.get(0),
        ))?;
        if has_legacy {
            return Ok(true);
        }
    }
    Ok(false)
}

fn db_and_wal_bytes(dir: &std::path::Path) -> u64 {
    ["fileflow.db", "fileflow.db-wal"]
        .iter()
        .filter_map(|name| std::fs::metadata(dir.join(name)).ok().map(|m| m.len()))
        .sum()
}

/// Safely upgrades legacy text snapshots, checks disk headroom, runs VACUUM,
/// and truncates WAL. Returns `(compacted, bytes_freed)`.
pub fn compact_database(c: &mut Connection, data_dir: &std::path::Path) -> Result<(bool, u64)> {
    let before = db_and_wal_bytes(data_dir);
    let db_only = std::fs::metadata(data_dir.join("fileflow.db"))
        .map(|m| m.len())
        .unwrap_or(0);
    if let Some(avail) = available_disk_bytes(data_dir) {
        let required = db_only.saturating_mul(2).saturating_add(100 * 1024 * 1024);
        if avail < required {
            return Err("应用数据所在磁盘剩余空间不足，已跳过数据库空间优化".into());
        }
    }
    shrink_legacy_payloads(c)?;
    let mut busy = 1i64;
    for attempt in 0..8 {
        let (b, _log, _remaining): (i64, i64, i64) =
            sql(c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            }))?;
        busy = b;
        if busy == 0 {
            break;
        }
        if attempt < 7 {
            std::thread::sleep(std::time::Duration::from_millis(120 * (attempt + 1)));
        }
    }
    if busy != 0 {
        return Err("仍有数据库读写连接占用，请稍后重试".into());
    }
    c.execute_batch("VACUUM;PRAGMA optimize;")
        .map_err(|e| format!("数据库未能完成收缩，请检查磁盘余量并稍后重试：{e}"))?;
    let mut busy2 = 1i64;
    for attempt in 0..6 {
        busy2 = sql(c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0)))?;
        if busy2 == 0 {
            break;
        }
        if attempt < 5 {
            std::thread::sleep(std::time::Duration::from_millis(100 * (attempt + 1)));
        }
    }
    if busy2 != 0 {
        return Err("数据库已重建，但日志文件仍被占用，请稍后重试收缩".into());
    }
    let after = db_and_wal_bytes(data_dir);
    Ok((true, before.saturating_sub(after)))
}

pub fn record_outcome(c: &Connection, outcome: &Outcome) -> Result<()> {
    sql(c.execute(
        "INSERT OR REPLACE INTO maintenance_runs VALUES(?1,?2,?3)",
        params![
            outcome.id,
            outcome.completed_at,
            serde_json::to_string(outcome).map_err(|e| e.to_string())?
        ],
    ))?;
    sql(c.execute(
        "DELETE FROM maintenance_runs WHERE id NOT IN(SELECT id FROM maintenance_runs ORDER BY created DESC,id DESC LIMIT 100)",
        [],
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        crate::organizer::init(&c).unwrap();
        c.execute("INSERT INTO roots VALUES('r','owned','样本')", [])
            .unwrap();
        c
    }
    fn scan(c: &Connection, id: &str, time: u64) {
        c.execute("INSERT INTO scans VALUES(?1,'r',?2,?3)",params![id,json!({"id":id,"rootId":"r","entries":[],"warnings":[],"cancelled":false,"timestamp":time}).to_string(),time]).unwrap();
        tag_scan(c, id, "full", "regular").unwrap();
    }
    fn batch(c: &Connection, id: &str, s: &str, state: &str, time: u64) {
        let payload = json!({"id":id,"rootId":"r","profileId":"default","profileName":"中文方案","scanId":s,"createdAt":time,"expiresAt":time+900,"status":state,"token":"t","rulesHash":"h"});
        c.execute(
            "INSERT INTO batches VALUES(?1,?2,?3,?4)",
            params![id, payload.to_string(), state, time],
        )
        .unwrap();
        c.execute(
            "UPDATE record_meta SET changed=?1 WHERE kind='batches' AND id=?2",
            params![time, id],
        )
        .unwrap();
    }
    #[test]
    fn shrink_only_compresses_and_keeps_discarded_preview_rows() {
        let mut c = db();
        let now = core::now();
        for id in ["s1", "s2"] {
            let large = json!({"id":id,"rootId":"r","entries":[],"warnings":["sample warning".repeat(4000)],"cancelled":false,"skipped":0,"timestamp":now}).to_string();
            c.execute(
                "INSERT INTO scans VALUES(?1,'r',?2,?3)",
                params![id, large, now],
            )
            .unwrap();
        }
        batch(&c, "discarded", "s1", "discarded", now);
        c.execute(
            "INSERT INTO operations VALUES('unused','discarded',0,'unmatched','{}',NULL,NULL,NULL)",
            [],
        )
        .unwrap();
        assert_eq!(shrink_legacy_payloads(&mut c).unwrap(), 2);
        assert_eq!(
            c.query_row(
                "SELECT COUNT(*) FROM operations WHERE id='unused'",
                [],
                |r| r.get::<_, u64>(0)
            )
            .unwrap(),
            1
        );
        let decoded: core::Scan = c
            .query_row("SELECT payload FROM scans WHERE id='s2'", [], |r| {
                Ok(crate::compact_json::decode_col::<core::Scan>(r, 0).unwrap())
            })
            .unwrap();
        assert_eq!(decoded.warnings, vec!["sample warning".repeat(4000)]);
        assert_eq!(shrink_legacy_payloads(&mut c).unwrap(), 0);
    }
    #[test]
    fn completed_history_does_not_pin_full_scans_and_duplicate_reports_keep_latest_one() {
        let c = db();
        let now = core::now();
        let p = Policy {
            snapshot_keep: 3,
            ..Policy::default()
        };
        set_policy(&c, &p, false).unwrap();
        // Completed history batch pointing at old full scan s_old must NOT pin s_old once s_new exists.
        scan(&c, "s_old", now - 2 * 86400);
        scan(&c, "s_mid1", now - 3600);
        scan(&c, "s_mid2", now - 1800);
        scan(&c, "s_new", now);
        batch(&c, "done_hist", "s_old", "completed", now - 2 * 86400);
        c.execute(
            "INSERT INTO operations VALUES('op1','done_hist',0,'done','{}','receipt',NULL,NULL)",
            [],
        )
        .unwrap();
        // Two duplicate reports + two duplicates scans: only latest 1 should stay even when snapshot_keep=3.
        scan(&c, "d_scan_old", now - 300);
        tag_scan(&c, "d_scan_old", "duplicates", "full").unwrap();
        scan(&c, "d_scan_new", now - 100);
        tag_scan(&c, "d_scan_new", "duplicates", "full").unwrap();
        c.execute(
            "INSERT INTO duplicate_reports VALUES('dr_old','r',?1,?2)",
            params![
                json!({"rootId":"r","scanId":"d_scan_old","cancelled":false}).to_string(),
                now - 300
            ],
        )
        .unwrap();
        c.execute(
            "INSERT INTO duplicate_reports VALUES('dr_new','r',?1,?2)",
            params![
                json!({"rootId":"r","scanId":"d_scan_new","cancelled":false}).to_string(),
                now - 100
            ],
        )
        .unwrap();

        let inv = inventory(&c, now).unwrap();
        assert!(inv
            .candidates
            .iter()
            .any(|r| r.kind == "scans" && r.id == "s_old"));
        assert!(inv
            .candidates
            .iter()
            .any(|r| r.kind == "duplicate_reports" && r.id == "dr_old"));
        assert!(inv
            .candidates
            .iter()
            .any(|r| r.kind == "scans" && r.id == "d_scan_old"));
        assert!(!inv
            .candidates
            .iter()
            .any(|r| r.id == "dr_new" || r.id == "d_scan_new" || r.id == "done_hist"));
    }
    #[test]
    fn search_index_is_reported_leased_and_cleanable_via_retention() {
        let mut c = db();
        c.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        crate::scan_index::init(&c).unwrap();
        let now = core::now();
        scan(&c, "s1", now);
        c.execute("INSERT INTO scan_search_meta VALUES('r','s1')", [])
            .unwrap();
        c.execute(
            "INSERT INTO scan_search_entries(root_id,path,name_key,directory,category,size,files,modified) VALUES('r','docs/a.pdf','a.pdf',0,'document',120,0,?1)",
            [now],
        )
        .unwrap();
        // While leased, index is protected.
        let owner = uuid::Uuid::new_v4().to_string();
        hold(&c, &owner, &[("scans".into(), "s1".into())], now).unwrap();
        let leased = inventory(&c, now).unwrap();
        assert!(leased
            .groups
            .iter()
            .any(|g| g.kind == "scan_search_meta" && g.protected_records == 1));
        assert!(!leased
            .candidates
            .iter()
            .any(|r| r.kind == "scan_search_meta"));
        // Once unleased, index becomes cleanable and execute cascades cleanly.
        hold(&c, &owner, &[], now).unwrap();
        let inv = inventory(&c, now).unwrap();
        assert!(inv
            .candidates
            .iter()
            .any(|r| r.kind == "scan_search_meta" && r.id == "r"));
        let outcome = execute(
            &mut c,
            "clean-idx",
            &inv.candidates,
            &inv.policy,
            true,
            false,
            now,
        )
        .unwrap();
        assert!(outcome.deleted >= 1);
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scan_search_entries", [], |r| r
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn inventory_counts_actual_schema_and_keeps_latest_scope_and_unknown_legacy() {
        let c = db();
        let now = core::now();
        for i in 0..10 {
            scan(&c, &format!("s{i}"), now - i * 60);
        }
        c.execute("INSERT INTO scans VALUES('legacy','r','{}',1)", [])
            .unwrap();
        let result = inventory(&c, now).unwrap();
        assert_eq!(
            result
                .candidates
                .iter()
                .filter(|r| r.kind == "scans")
                .count(),
            9
        );
        assert!(!result
            .candidates
            .iter()
            .any(|r| r.id == "legacy" || r.id == "s0"));
        assert!(result.database_bytes > 0);
        assert!(result.protected_bytes > 0);
    }
    #[test]
    fn shared_recovery_refs_and_special_snapshots_survive_without_any_regular_scan() {
        let c = db();
        let now = core::now();
        let old = now - 100 * 86400;
        c.execute(
            "INSERT INTO preview_snapshots VALUES('special',?1)",
            [json!({"rootId":"r"}).to_string()],
        )
        .unwrap();
        c.execute(
            "UPDATE record_meta SET created=?1 WHERE kind='preview_snapshots'",
            [old],
        )
        .unwrap();
        batch(&c, "executed", "special", "completed", old);
        c.execute(
            "INSERT INTO operations VALUES('op','executed',0,'done','{}','receipt',NULL,NULL)",
            [],
        )
        .unwrap();
        batch(&c, "stale", "special", "discarded", old);
        let result = inventory(&c, now).unwrap();
        assert!(result
            .candidates
            .iter()
            .any(|r| r.id == "stale" && r.action == "delete"));
        assert!(!result
            .candidates
            .iter()
            .any(|r| r.id == "special" || r.id == "executed" && r.action == "delete"));
    }
    #[test]
    fn clean_preview_cascades_only_after_diagnostic_age_and_is_idempotent() {
        let mut c = db();
        let now = core::now();
        let old = now - 40 * 86400;
        scan(&c, "old", old);
        scan(&c, "new", now);
        batch(&c, "expired", "old", "preview", old);
        let result = inventory(&c, now).unwrap();
        assert!(result.candidates.iter().any(|r| r.id == "expired"));
        assert!(result.candidates.iter().any(|r| r.id == "old"));
        assert!(execute(
            &mut c,
            "ticket",
            &result.candidates,
            &result.policy,
            false,
            false,
            now
        )
        .is_err());
        let done = execute(
            &mut c,
            "ticket",
            &result.candidates,
            &result.policy,
            true,
            false,
            now,
        )
        .unwrap();
        assert_eq!(done.deleted, 2);
        let repeated = execute(
            &mut c,
            "ticket",
            &result.candidates,
            &result.policy,
            true,
            false,
            now,
        )
        .unwrap();
        assert_eq!(done.deleted, repeated.deleted);
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scans", [], |r| r.get::<_, u64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn pin_live_lease_new_reference_and_changed_policy_reject_a_stale_plan() {
        for mode in 0..5 {
            let mut c = db();
            let now = core::now();
            scan(&c, "old", now - 40 * 86400);
            scan(&c, "new", now);
            let result = inventory(&c, now).unwrap();
            assert!(!result.candidates.is_empty());
            match mode {
                0 => pin(&c, "scans", "old", true).unwrap(),
                1 => hold(
                    &c,
                    &uuid::Uuid::new_v4().to_string(),
                    &[("scans".into(), "old".into())],
                    now,
                )
                .unwrap(),
                2 => batch(&c, "active", "old", "preview", now),
                3 => batch(
                    &c,
                    "newly-eligible-parent",
                    "old",
                    "discarded",
                    now - 40 * 86400,
                ),
                _ => {
                    let mut p = result.policy.clone();
                    p.snapshot_keep = 4;
                    set_policy(&c, &p, false).unwrap();
                }
            }
            assert!(execute(
                &mut c,
                "ticket",
                &result.candidates,
                &result.policy,
                true,
                false,
                now
            )
            .is_err());
            assert_eq!(
                c.query_row("SELECT COUNT(*) FROM scans", [], |r| r.get::<_, u64>(0))
                    .unwrap(),
                2
            );
        }
    }
    #[test]
    fn terminal_age_is_not_creation_age_and_output_suppression_never_expires() {
        let c = db();
        let now = core::now();
        let old = now - 1000 * 86400;
        scan(&c, "s", old);
        c.execute(
            "INSERT INTO queue VALUES('q','r','default','s',?1,'reviewed')",
            [old],
        )
        .unwrap();
        c.execute(
            "INSERT INTO folder_outputs VALUES('still-present','signature')",
            [],
        )
        .unwrap();
        batch(&c, "newly-discarded", "s", "discarded", old);
        c.execute(
            "UPDATE record_meta SET changed=?1 WHERE id IN ('q','newly-discarded')",
            [now],
        )
        .unwrap();
        let result = inventory(&c, now).unwrap();
        assert!(!result
            .candidates
            .iter()
            .any(|r| r.id == "q" || r.id == "newly-discarded" || r.kind == "folder_outputs"));
    }
    #[test]
    fn archive_keeps_recovery_rows_and_unresolved_monitor_events() {
        let mut c = db();
        let now = core::now();
        let old = now - 200 * 86400;
        batch(&c, "done", "s", "completed", old);
        c.execute(
            "INSERT INTO operations VALUES('op','done',0,'done','{}','receipt',NULL,NULL)",
            [],
        )
        .unwrap();
        for (id, status) in [("error", "error"), ("important", "completed")] {
            c.execute(
                "INSERT INTO folder_runs VALUES(?1,'m',?2,?3)",
                params![id, old, json!({"status":status}).to_string()],
            )
            .unwrap();
            c.execute(
                "UPDATE record_meta SET changed=?1 WHERE kind='folder_runs' AND id=?2",
                params![old, id],
            )
            .unwrap();
        }
        let result = inventory(&c, now).unwrap();
        assert!(!result.candidates.iter().any(|r| r.id == "error"));
        assert!(result
            .candidates
            .iter()
            .any(|r| r.id == "done" && r.action == "archive"));
        let done = execute(
            &mut c,
            "archive",
            &result.candidates,
            &result.policy,
            true,
            false,
            now,
        )
        .unwrap();
        assert_eq!(done.deleted, 0);
        assert!(done.archived >= 2);
        assert_eq!(
            c.query_row("SELECT receipt FROM operations WHERE id='op'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "receipt"
        );
    }
    #[test]
    fn migration_is_repeatable_and_automatic_requires_consent() {
        let c = db();
        init(&c).unwrap();
        let off = Policy {
            automatic: false,
            ..Policy::default()
        };
        set_policy(&c, &off, false).unwrap();
        let p = Policy {
            automatic: true,
            ..Policy::default()
        };
        assert!(set_policy(&c, &p, false).is_err());
        set_policy(&c, &p, true).unwrap();
        assert_eq!(policy(&c).unwrap(), p);
    }
    #[test]
    fn automatic_mode_protects_recent_active_indexes_and_checks_compaction_thresholds() {
        let c = db();
        c.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        crate::scan_index::init(&c).unwrap();
        let now = core::now();
        for (rid, sid, ts) in [
            ("r", "s_recent1", now - 60),
            ("r2", "s_recent2", now - 3600),
            ("r3", "s_recent3", now - 7200),
            ("r4", "s_old", now - 5 * 86400),
        ] {
            c.execute(
                "INSERT OR IGNORE INTO roots VALUES(?1,?2,?1)",
                params![rid, format!("path_{rid}")],
            )
            .unwrap();
            c.execute(
                "INSERT INTO scans VALUES(?1,?2,?3,?4)",
                params![
                    sid,
                    rid,
                    json!({"id":sid,"rootId":rid,"entries":[],"warnings":[],"cancelled":false,"timestamp":ts}).to_string(),
                    ts
                ],
            )
            .unwrap();
            c.execute(
                "INSERT INTO scan_search_meta VALUES(?1,?2)",
                params![rid, sid],
            )
            .unwrap();
            c.execute(
                "INSERT INTO scan_search_entries(root_id,path,name_key,directory,category,size,files,modified) VALUES(?1,'a.pdf','a.pdf',0,'document',100,0,?2)",
                params![rid, ts],
            )
            .unwrap();
        }
        // In automatic mode, top 2 recent (<3d) roots are protected; 3rd recent and 5d-old are reclaimable.
        let auto_inv = inventory_for_mode(&c, now, true).unwrap();
        let auto_idx: HashSet<String> = auto_inv
            .candidates
            .iter()
            .filter(|cand| cand.kind == "scan_search_meta")
            .map(|cand| cand.id.clone())
            .collect();
        assert!(!auto_idx.contains("r"));
        assert!(!auto_idx.contains("r2"));
        assert!(auto_idx.contains("r3"));
        assert!(auto_idx.contains("r4"));
        // In manual mode, all 4 non-leased indexes are reclaimable on demand.
        let manual_inv = inventory(&c, now).unwrap();
        assert_eq!(
            manual_inv
                .candidates
                .iter()
                .filter(|cand| cand.kind == "scan_search_meta")
                .count(),
            4
        );
        // needs_compaction stays false on clean small DB, true when WAL >= 16MB or large text payload exists.
        assert!(!needs_compaction(&c, 0, 4 * 1024 * 1024).unwrap());
        assert!(needs_compaction(&c, 16 * 1024 * 1024, 4 * 1024 * 1024).unwrap());
        c.execute(
            "INSERT INTO scans VALUES('big_text','r',?1,?2)",
            params![
                json!({"id":"big_text","rootId":"r","entries":[],"warnings":["x".repeat(5000)],"cancelled":false,"timestamp":now}).to_string(),
                now
            ],
        )
        .unwrap();
        assert!(needs_compaction(&c, 0, 4 * 1024 * 1024).unwrap());
    }
}
