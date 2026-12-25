use crate::{core, organizer};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path, sync::atomic::AtomicBool};
type Result<T> = std::result::Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
fn json<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: String,
    pub root_id: String,
    pub profile_id: String,
    pub state: String,
    pub interval_seconds: u64,
    pub stable_seconds: u64,
    pub recursive: bool,
    pub excluded: Vec<String>,
    pub automatic: bool,
    #[serde(default)]
    pub approval: String,
    #[serde(default)]
    pub clean_empty_folders: bool,
}
pub fn reset_unhandled_observations_on_startup(c: &Connection) -> Result<()> {
    let has_unhandled: bool = sql(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM folder_observations WHERE handled=0)",
        [],
        |r| r.get(0),
    ))?;
    if has_unhandled {
        sql(c.execute(
            "UPDATE folder_observations SET since=?1 WHERE handled=0",
            [core::now()],
        ))?;
    }
    Ok(())
}
pub fn has_any_monitor(c: &Connection) -> bool {
    c.query_row("SELECT EXISTS(SELECT 1 FROM folder_monitors)", [], |r| {
        r.get::<_, bool>(0)
    })
    .unwrap_or(false)
}
pub fn record_executed_output(c: &Connection, target_root: &Path, target_rel: &str) -> Result<()> {
    let Ok(root_auth) = core::authorized(target_root) else {
        return Ok(());
    };
    let full = root_auth.join(target_rel);
    let Ok(meta) = std::fs::symlink_metadata(&full) else {
        return Ok(());
    };
    if !meta.is_file() {
        return Ok(());
    }
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos());
    let sig = json(&(meta.len(), modified_ns))?;
    let key = path_key(&full);
    sql(c.execute(
        "INSERT INTO folder_outputs VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET signature=excluded.signature",
        params![key, sig],
    ))?;
    Ok(())
}
pub fn cleanup_stale_outputs(c: &Connection, limit: usize) -> Result<u64> {
    let mut q = sql(c.prepare("SELECT path FROM folder_outputs LIMIT ?1"))?;
    let paths: Vec<String> = sql(q.query_map([limit as i64], |r| r.get(0)))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let mut removed = 0u64;
    for path in paths {
        if !Path::new(&path).exists() {
            removed += sql(c.execute("DELETE FROM folder_outputs WHERE path=?1", [&path]))? as u64;
        }
    }
    Ok(removed)
}
pub fn init(c: &Connection) -> Result<()> {
    sql(c.execute_batch("CREATE TABLE IF NOT EXISTS folder_monitors(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS folder_observations(monitor_id TEXT NOT NULL REFERENCES folder_monitors(id) ON DELETE CASCADE,path TEXT NOT NULL,signature TEXT NOT NULL,since INTEGER NOT NULL,handled INTEGER NOT NULL,PRIMARY KEY(monitor_id,path));
    CREATE TABLE IF NOT EXISTS folder_outputs(path TEXT PRIMARY KEY,signature TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS folder_runs(id TEXT PRIMARY KEY,monitor_id TEXT NOT NULL,created INTEGER NOT NULL,payload TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS monitor_record_state(monitor_id TEXT PRIMARY KEY,signature TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS monitor_important(monitor_id TEXT PRIMARY KEY,run_id TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS folder_runs_time ON folder_runs(created DESC);
    CREATE INDEX IF NOT EXISTS folder_runs_monitor_time ON folder_runs(monitor_id,created DESC);"))?;
    sql(c.execute_batch("INSERT OR IGNORE INTO monitor_important SELECT monitor_id,id FROM (SELECT monitor_id,id,ROW_NUMBER() OVER(PARTITION BY monitor_id ORDER BY created DESC,id DESC) AS n FROM folder_runs WHERE NOT EXISTS(SELECT 1 FROM monitor_important i WHERE i.monitor_id=folder_runs.monitor_id) AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.status') NOT IN ('observing','fallback') ELSE 0 END) WHERE n=1;INSERT OR IGNORE INTO monitor_important SELECT DISTINCT monitor_id,'' FROM folder_runs;"))?;
    // A process restart must observe a complete stability window again.
    sql(c.execute(
        "UPDATE folder_observations SET since=?1 WHERE handled=0",
        [core::now()],
    ))?;
    Ok(())
}
pub fn list(c: &Connection) -> Result<Vec<Monitor>> {
    let mut q = sql(c.prepare("SELECT payload FROM folder_monitors ORDER BY rowid"))?;
    let payloads = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    payloads
        .map(|p| serde_json::from_str(&sql(p)?).map_err(|e| e.to_string()))
        .collect()
}
pub fn approval(c: &Connection, m: &Monitor) -> Result<String> {
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == m.profile_id)
        .ok_or("方案不存在")?;
    let mut rules: Vec<_> = organizer::load_rules(c)?
        .into_iter()
        .filter(|r| r.settings.profile_id == m.profile_id)
        .collect();
    rules.sort_by(|a, b| a.id.cmp(&b.id));
    let payload = if m.clean_empty_folders {
        json(&(
            profile,
            rules,
            &m.root_id,
            m.interval_seconds,
            m.stable_seconds,
            m.recursive,
            &m.excluded,
            m.clean_empty_folders,
        ))?
    } else {
        json(&(
            profile,
            rules,
            &m.root_id,
            m.interval_seconds,
            m.stable_seconds,
            m.recursive,
            &m.excluded,
        ))?
    };
    Ok(format!("{:x}", Sha256::digest(payload.as_bytes())))
}
/// A dedicated folder profile supersedes legacy shared/default bindings.
fn require_current_profile(c: &Connection, m: &Monitor) -> Result<()> {
    let profiles = organizer::profiles(c)?;
    if profiles.iter().any(|p| p.root_ids == [m.root_id.as_str()])
        && !profiles
            .iter()
            .any(|p| p.id == m.profile_id && p.root_ids == [m.root_id.as_str()])
    {
        return Err("此目录已有独立规则，请重新确认监控所用规则".into());
    }
    Ok(())
}

/// Called in the same configuration transaction as creation of a dedicated scheme.
/// Never carry over an automatic approval to a new profile.
pub fn rebind_dedicated(c: &Connection, root_id: &str, profile_id: &str) -> Result<()> {
    for mut monitor in list(c)?
        .into_iter()
        .filter(|m| m.root_id == root_id && m.profile_id != profile_id)
    {
        monitor.profile_id = profile_id.into();
        if monitor.state == "running" {
            monitor.state = "paused".into();
        }
        monitor.approval.clear();
        sql(c.execute(
            "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
            params![json(&monitor)?, monitor.id],
        ))?;
        sql(c.execute(
            "DELETE FROM folder_observations WHERE monitor_id=?1",
            [&monitor.id],
        ))?;
    }
    Ok(())
}

pub fn save(c: &mut Connection, mut m: Monitor, confirmed: bool) -> Result<()> {
    if m.id.is_empty()
        || m.id.len() > 100
        || !["running", "paused", "stopped"].contains(&m.state.as_str())
        || !(5..=86400).contains(&m.interval_seconds)
        || !(5..=86400).contains(&m.stable_seconds)
        || m.excluded.len() > 100
    {
        return Err("监控参数无效：扫描间隔与稳定时间均须为5至86400秒".into());
    }
    for x in &mut m.excluded {
        *x = x
            .trim()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase();
        if x.is_empty()
            || x.len() > 1000
            || x.split('/').any(|v| {
                v.is_empty()
                    || v == "."
                    || v == ".."
                    || v.contains(':')
                    || v.contains('*')
                    || v.contains('?')
            })
            || x.starts_with('/')
        {
            return Err("排除目录须为根目录内的相对路径，每行一项，不支持通配符".into());
        }
    }
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == m.root_id)
        .ok_or("监控目录未授权")?;
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == m.profile_id)
        .ok_or("绑定方案已删除")?;
    if !profile.root_ids.is_empty() && !profile.root_ids.contains(&m.root_id) {
        return Err("绑定方案不适用于此监控目录".into());
    }
    if m.state == "running" && !profile.enabled {
        return Err("绑定方案已停用，请启用后再运行监控".into());
    }
    if list(c)?
        .iter()
        .any(|x| x.id != m.id && x.root_id == m.root_id)
    {
        return Err("同一授权目录只能配置一项独立监控，请编辑已有监控".into());
    }
    if m.automatic {
        if !confirmed {
            return Err("请明确确认自动整理授权，保存后将无需逐次确认".into());
        }
        if root.access != "readWrite" {
            return Err("自动整理前请在设置中授予来源目录读写权限".into());
        }
    }
    require_current_profile(c, &m)?;
    let hash = approval(c, &m)?;
    m.approval = if m.automatic { hash } else { String::new() };
    let tx = sql(c.transaction())?;
    sql(tx.execute("INSERT INTO folder_monitors VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",params![m.id,json(&m)?]))?;
    sql(tx.execute(
        "DELETE FROM folder_observations WHERE monitor_id=?1",
        [&m.id],
    ))?;
    sql(tx.commit())?;
    Ok(())
}
pub fn control(c: &mut Connection, id: &str, state: &str) -> Result<()> {
    if !["running", "paused", "stopped"].contains(&state) {
        return Err("监控状态无效".into());
    }
    let mut m = list(c)?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or("监控不存在")?;
    if state == "running" && m.automatic && approval(c, &m)? != m.approval {
        return Err("规则或方案已变化，请重新编辑并确认自动整理授权".into());
    }
    if state == "running" {
        require_current_profile(c, &m)?;
        let profile = organizer::profiles(c)?
            .into_iter()
            .find(|p| p.id == m.profile_id)
            .ok_or("绑定方案已删除")?;
        if !profile.enabled
            || (!profile.root_ids.is_empty() && !profile.root_ids.contains(&m.root_id))
        {
            return Err("绑定方案已停用或不适用于此监控目录".into());
        }
        if !organizer::roots(c)?.iter().any(|r| r.id == m.root_id) {
            return Err("目录授权已撤销".into());
        }
    }
    m.state = state.into();
    let tx = sql(c.transaction())?;
    sql(tx.execute(
        "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
        params![json(&m)?, id],
    ))?;
    // Pauses and downtime never count toward the observation window.
    sql(tx.execute(
        "UPDATE folder_observations SET since=?1 WHERE monitor_id=?2 AND handled=0",
        params![core::now(), id],
    ))?;
    sql(tx.commit())?;
    Ok(())
}
pub fn bulk_stop(c: &mut Connection, ids: &[String], state: &str, confirmed: bool) -> Result<()> {
    if !confirmed || !["paused", "stopped"].contains(&state) || ids.is_empty() || ids.len() > 1000 {
        return Err("请确认1至1000个监控的暂停或关闭范围；此入口不能启用监控".into());
    }
    let chosen: HashSet<_> = ids.iter().collect();
    if chosen.len() != ids.len() {
        return Err("监控选择存在重复".into());
    }
    let tx = sql(c.transaction())?;
    let selected: Vec<_> = list(&tx)?
        .into_iter()
        .filter(|m| chosen.contains(&m.id))
        .collect();
    if selected.len() != ids.len() {
        return Err("监控列表已变化，请刷新并重新确认".into());
    }
    for mut m in selected {
        m.state = state.into();
        sql(tx.execute(
            "UPDATE folder_monitors SET payload=?1 WHERE id=?2",
            params![json(&m)?, m.id],
        ))?;
        sql(tx.execute(
            "UPDATE folder_observations SET since=?1 WHERE monitor_id=?2 AND handled=0",
            params![core::now(), m.id],
        ))?;
    }
    sql(tx.commit())?;
    Ok(())
}
pub fn delete(c: &Connection, id: &str, confirmed: bool) -> Result<()> {
    if !confirmed {
        return Err("请确认移除监控配置，不会删除文件".into());
    }
    sql(c.execute("DELETE FROM folder_monitors WHERE id=?1", [id]))?;
    sql(c.execute("DELETE FROM monitor_record_state WHERE monitor_id=?1", [id]))?;
    Ok(())
}
pub fn fingerprint(e: &core::Entry) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(
            json(&(
                e.size,
                e.modified,
                e.modified_ns,
                e.created,
                e.readonly,
                e.hidden,
                e.system
            ))?
            .as_bytes()
        )
    ))
}
pub fn is_temporary_name(raw_name: &str) -> bool {
    let name = raw_name.to_lowercase();
    if name.starts_with("~$") || name.starts_with(".fileflow-") {
        return true;
    }
    if name.starts_with('~')
        && (name.ends_with(".wps") || name.ends_with(".et") || name.ends_with(".dps"))
    {
        return true;
    }
    [
        ".crdownload",
        ".part",
        ".partial",
        ".download",
        ".opdownload",
        ".tmp",
        ".temp",
        ".filepart",
        ".!ut",
        ".!qb",
        ".bc!",
        ".xltd",
        ".td",
        ".td.cfg",
        ".aria2",
        ".fdmdownload",
        ".downloading",
        ".swp",
        ".swx",
    ]
    .iter()
    .any(|s| name.ends_with(s))
}
fn temporary(e: &core::Entry) -> bool {
    is_temporary_name(&e.name)
}
pub fn observe(c: &mut Connection, m: &Monitor, scan: &core::Scan, now: u64) -> Result<core::Scan> {
    observe_inner(c, m, scan, now, None)
}
pub fn observe_incremental(
    c: &mut Connection,
    m: &Monitor,
    scan: &core::Scan,
    checked_paths: &[String],
    now: u64,
) -> Result<core::Scan> {
    observe_inner(c, m, scan, now, Some(checked_paths))
}
fn observe_inner(
    c: &mut Connection,
    m: &Monitor,
    scan: &core::Scan,
    now: u64,
    incremental_checked: Option<&[String]>,
) -> Result<core::Scan> {
    let mut eligible = scan.clone();
    eligible.entries.clear();
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == m.root_id)
        .ok_or("目录授权已撤销")?;
    let root_path = core::authorized(Path::new(&root.path))?;
    let tx = sql(c.transaction())?;
    let mut seen = HashSet::new();
    for e in scan.entries.iter().filter(|e| !e.directory) {
        seen.insert(e.path.clone());
        let signature = fingerprint(e)?;
        let previous:Option<(String,u64,bool)>=sql(tx.query_row("SELECT signature,since,handled FROM folder_observations WHERE monitor_id=?1 AND path=?2",params![m.id,e.path],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional())?;
        let absolute = path_key(&root_path.join(&e.path));
        let generated: Option<String> = sql(tx
            .query_row(
                "SELECT signature FROM folder_outputs WHERE path=?1",
                [absolute],
                |r| r.get(0),
            )
            .optional())?;
        let (since, handled) = match previous {
            Some((old, since, handled)) if old == signature => (since, handled),
            _ => (now, false),
        };
        let handled =
            handled || temporary(e) || generated.as_ref() == Some(&output_fingerprint(e)?);
        sql(tx.execute("INSERT INTO folder_observations VALUES(?1,?2,?3,?4,?5) ON CONFLICT(monitor_id,path) DO UPDATE SET signature=excluded.signature,since=excluded.since,handled=excluded.handled",params![m.id,e.path,signature,since,handled]))?;
        if !handled
            && !temporary(e)
            && now.saturating_sub(since) >= m.stable_seconds
            && e.modified
                .is_some_and(|modified| modified <= now && now - modified >= m.stable_seconds)
        {
            eligible.entries.push(e.clone());
        }
    }
    match incremental_checked {
        None => {
            let paths = {
                let mut q =
                    sql(tx.prepare("SELECT path FROM folder_observations WHERE monitor_id=?1"))?;
                let rows = sql(q.query_map([&m.id], |r| r.get::<_, String>(0)))?;
                sql(rows.collect::<rusqlite::Result<Vec<_>>>())?
            };
            for path in paths {
                if !seen.contains(&path) {
                    sql(tx.execute(
                        "DELETE FROM folder_observations WHERE monitor_id=?1 AND path=?2",
                        params![m.id, path],
                    ))?;
                }
            }
        }
        Some(checked) => {
            for rel in checked {
                if !seen.contains(rel) {
                    sql(tx.execute(
                        "DELETE FROM folder_observations WHERE monitor_id=?1 AND path=?2",
                        params![m.id, rel],
                    ))?;
                }
            }
        }
    }
    sql(tx.commit())?;
    Ok(eligible)
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub monitor_id: String,
    pub created_at: u64,
    #[serde(default)]
    pub first_at: u64,
    #[serde(default)]
    pub last_at: u64,
    #[serde(default)]
    pub observations: u64,
    pub status: String,
    pub message: String,
    pub stable_files: usize,
    pub batch_id: Option<String>,
    #[serde(default)]
    pub root_name: String,
    #[serde(default)]
    pub root_path: String,
    #[serde(default)]
    pub profile_name: String,
}
pub fn record(
    c: &Connection,
    m: &Monitor,
    status: &str,
    message: &str,
    count: usize,
    batch: Option<String>,
) -> Result<()> {
    let now = core::now();
    let signature = format!(
        "{:x}",
        Sha256::digest(json(&(m, status, message, count, &batch))?.as_bytes())
    );
    if matches!(status, "observing" | "error") && batch.is_none() {
        let previous:Option<(String,String)>=sql(c.query_row("SELECT r.payload,s.signature FROM folder_runs r JOIN monitor_record_state s ON s.monitor_id=r.monitor_id WHERE r.monitor_id=?1 ORDER BY r.created DESC,r.rowid DESC LIMIT 1",[&m.id],|r|Ok((r.get(0)?,r.get(1)?))).optional())?;
        if let Some((payload, old_signature)) = previous {
            if signature == old_signature {
                if let Ok(mut run) = serde_json::from_str::<Run>(&payload) {
                    if run.status == status && run.created_at <= now && now - run.created_at < 86400
                    {
                        run.first_at = if run.first_at == 0 {
                            run.created_at
                        } else {
                            run.first_at
                        };
                        run.last_at = now;
                        run.created_at = now;
                        run.observations = run.observations.max(1).saturating_add(1);
                        sql(c.execute(
                            "UPDATE folder_runs SET created=?1,payload=?2 WHERE id=?3",
                            params![now, json(&run)?, run.id],
                        ))?;
                        return Ok(());
                    }
                }
            }
        }
    }
    sql(c.execute("INSERT INTO monitor_record_state VALUES(?1,?2) ON CONFLICT(monitor_id) DO UPDATE SET signature=excluded.signature",params![m.id,signature]))?;
    let root = organizer::roots(c)?.into_iter().find(|r| r.id == m.root_id);
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == m.profile_id);
    let run = Run {
        root_name: root
            .as_ref()
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "已撤销目录".into()),
        root_path: root.map(|r| r.path).unwrap_or_default(),
        profile_name: profile
            .map(|p| p.name)
            .unwrap_or_else(|| "已删除方案".into()),
        id: uuid::Uuid::new_v4().to_string(),
        monitor_id: m.id.clone(),
        created_at: now,
        first_at: now,
        last_at: now,
        observations: 1,
        status: status.into(),
        message: message.into(),
        stable_files: count,
        batch_id: batch,
    };
    sql(c.execute(
        "INSERT INTO folder_runs VALUES(?1,?2,?3,?4)",
        params![run.id, m.id, run.created_at, json(&run)?],
    ))?;
    if !matches!(status, "observing" | "fallback") {
        sql(c.execute("INSERT INTO monitor_important VALUES(?1,?2) ON CONFLICT(monitor_id) DO UPDATE SET run_id=excluded.run_id",params![m.id,run.id]))?;
    }
    Ok(())
}
pub fn runs(c: &Connection) -> Result<Vec<Run>> {
    let mut q = sql(
        c.prepare("SELECT payload FROM folder_runs ORDER BY created DESC,rowid DESC LIMIT 200")
    )?;
    let rows = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    rows.map(|r| serde_json::from_str(&sql(r)?).map_err(|e| e.to_string()))
        .collect()
}
pub fn runs_for(c: &Connection, monitor_id: &str) -> Result<Vec<Run>> {
    let mut q = sql(c.prepare("SELECT payload FROM folder_runs WHERE monitor_id=?1 ORDER BY created DESC,rowid DESC LIMIT 200"))?;
    let rows = sql(q.query_map([monitor_id], |r| r.get::<_, String>(0)))?;
    rows.map(|r| serde_json::from_str(&sql(r)?).map_err(|e| e.to_string()))
        .collect()
}
pub fn latest_runs(c: &Connection) -> Result<Vec<Run>> {
    let mut q = sql(c.prepare("SELECT r.payload FROM folder_monitors m JOIN folder_runs r ON r.rowid=(SELECT rowid FROM folder_runs WHERE monitor_id=m.id ORDER BY created DESC,rowid DESC LIMIT 1) ORDER BY r.created DESC,r.rowid DESC"))?;
    let rows = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    rows.map(|r| serde_json::from_str(&sql(r)?).map_err(|e| e.to_string()))
        .collect()
}
pub fn archives(c: &Connection) -> Result<Vec<Run>> {
    let mut q = sql(c.prepare("SELECT r.payload FROM (SELECT DISTINCT monitor_id FROM folder_runs) ids JOIN folder_runs r ON r.rowid=(SELECT rowid FROM folder_runs WHERE monitor_id=ids.monitor_id ORDER BY created DESC,rowid DESC LIMIT 1) WHERE NOT EXISTS(SELECT 1 FROM folder_monitors m WHERE m.id=ids.monitor_id) ORDER BY r.created DESC,r.rowid DESC"))?;
    let rows = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    rows.map(|r| serde_json::from_str(&sql(r)?).map_err(|e| e.to_string()))
        .collect()
}
fn mark_handled(c: &Connection, m: &Monitor, scan: &core::Scan) -> Result<()> {
    for e in &scan.entries {
        sql(c.execute("UPDATE folder_observations SET handled=1 WHERE monitor_id=?1 AND path=?2 AND signature=?3",params![m.id,e.path,fingerprint(e)?]))?;
    }
    Ok(())
}
fn validate_monitor_run(c: &Connection, m: &Monitor) -> Result<organizer::Root> {
    let current = list(c)?
        .into_iter()
        .find(|v| v.id == m.id)
        .ok_or("监控已移除")?;
    if current.state != "running" || json(&current)? != json(m)? {
        return Err("监控配置已变化".into());
    }
    require_current_profile(c, m)?;
    if m.automatic && (m.approval.is_empty() || approval(c, m)? != m.approval) {
        return Err("规则或方案已变化，自动整理授权已失效，请重新编辑并确认".into());
    }
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == m.profile_id)
        .ok_or("绑定方案已删除")?;
    if !profile.enabled {
        return Err("绑定方案已停用".into());
    }
    if !profile.root_ids.is_empty() && !profile.root_ids.contains(&m.root_id) {
        return Err("绑定方案不适用于此监控目录".into());
    }
    organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == m.root_id)
        .ok_or_else(|| "目录授权已撤销".into())
}
fn rel_excluded(rel: &str, recursive: bool, excluded: &[String]) -> bool {
    let norm = rel.replace('\\', "/");
    if norm.is_empty()
        || norm.starts_with('/')
        || norm
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains(':'))
    {
        return true;
    }
    if !recursive && norm.contains('/') {
        return true;
    }
    let lower = norm.to_lowercase();
    if lower
        .split('/')
        .any(|seg| seg.starts_with(".fileflow_") || seg == ".git")
    {
        return true;
    }
    excluded
        .iter()
        .any(|ex| lower == *ex || lower.starts_with(&format!("{ex}/")))
}
// Uses the ordinary durable preview/execution engine; automatic authority is checked anew on every run.
pub fn process(c: &mut Connection, m: &Monitor, cancel: &AtomicBool) -> Result<()> {
    let root = validate_monitor_run(c, m)?;
    let scan = core::scan_monitor(
        Path::new(&root.path),
        m.root_id.clone(),
        cancel,
        m.recursive,
        &m.excluded,
    )?;
    if scan.cancelled || !scan.warnings.is_empty() {
        return Err("扫描被取消或部分目录无法读取，本轮不处理文件".into());
    }
    let eligible = observe(c, m, &scan, core::now())?;
    finish_eligible(c, m, eligible, cancel)
}
/// Incremental monitor pass: inspects only concrete changed relative paths plus pending observations,
/// preserving identical stability, authorization, and preview/execution safety guarantees.
pub fn process_incremental(
    c: &mut Connection,
    m: &Monitor,
    candidate_paths: &[String],
    cancel: &AtomicBool,
) -> Result<()> {
    let root = validate_monitor_run(c, m)?;
    let root_path = core::authorized(Path::new(&root.path))?;
    let mut checked_rel: Vec<String> = candidate_paths
        .iter()
        .map(|p| p.trim().replace('\\', "/"))
        .filter(|p| !rel_excluded(p, m.recursive, &m.excluded))
        .collect();
    checked_rel.sort();
    checked_rel.dedup();
    if checked_rel.is_empty() {
        return Ok(());
    }
    let abs_paths: Vec<std::path::PathBuf> = checked_rel
        .iter()
        .map(|rel| {
            let mut full = root_path.clone();
            for seg in rel.split('/') {
                full.push(seg);
            }
            full
        })
        .collect();
    let mut scan = core::scan_selected(&root_path, m.root_id.clone(), &abs_paths, cancel)?;
    if scan.cancelled || !scan.warnings.is_empty() {
        return Err("增量检查被取消或部分路径无法读取，本轮不处理文件".into());
    }
    // Enforce recursive & excluded scope on any expanded subdirectories.
    scan.entries
        .retain(|e| e.directory || !rel_excluded(&e.path, m.recursive, &m.excluded));
    let eligible = observe_incremental(c, m, &scan, &checked_rel, core::now())?;
    finish_eligible(c, m, eligible, cancel)
}
fn finish_eligible(
    c: &mut Connection,
    m: &Monitor,
    eligible: core::Scan,
    cancel: &AtomicBool,
) -> Result<()> {
    if eligible.entries.is_empty() {
        return record(c, m, "observing", "未发现新的稳定文件，继续观察", 0, None);
    }
    let dedup_key = if !m.automatic {
        let rules_hash = approval(c, m).unwrap_or_default();
        let mut items: Vec<(String, String)> = eligible
            .entries
            .iter()
            .map(|e| Ok((e.path.clone(), fingerprint(e)?)))
            .collect::<Result<_>>()?;
        items.sort();
        let key = format!(
            "{:x}",
            Sha256::digest(json(&(&m.id, &rules_hash, &items))?.as_bytes())
        );
        let setting_key = format!("monitor.preview-dedup.{}", m.id);
        let existing: Option<String> = sql(c
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                params![setting_key],
                |r| r.get(0),
            )
            .optional())?;
        if let Some(raw) = existing {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let same_key = val.get("key").and_then(|v| v.as_str()) == Some(key.as_str());
                let prev_batch = val.get("batchId").and_then(|v| v.as_str());
                if same_key {
                    if let Some(bid) = prev_batch {
                        let active: bool = sql(c
                            .query_row(
                                "SELECT 1 FROM batches WHERE id=?1 AND status='preview' AND COALESCE(json_extract(payload,'$.expiresAt'),0)>?2",
                                params![bid, core::now()],
                                |_| Ok(true),
                            )
                            .optional())?
                        .unwrap_or(false);
                        if active {
                            mark_handled(c, m, &eligible)?;
                            return Ok(());
                        }
                    }
                }
            }
        }
        Some(key)
    } else {
        None
    };
    let page = organizer::create_preview(c, &eligible, &m.profile_id)?;
    let batch_id = page.batch.id.clone();
    let ready_count = page.counts.get("ready").copied().unwrap_or(0);
    let blocked_count = page.counts.get("blocked").copied().unwrap_or(0);
    let conflict_count = page.counts.get("conflict").copied().unwrap_or(0);
    if !m.automatic {
        if ready_count + blocked_count + conflict_count == 0 {
            organizer::discard_preview(c, &batch_id)?;
            mark_handled(c, m, &eligible)?;
            return record(
                c,
                m,
                "unmatched",
                "稳定文件无需处理或未匹配规则",
                eligible.entries.len(),
                Some(batch_id),
            );
        }
        // Discard stale expired preview from this monitor so unviewed folders don't pile up dead previews.
        let setting_key = format!("monitor.preview-dedup.{}", m.id);
        if let Ok(Some(raw)) = c
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                params![&setting_key],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(prev_bid) = val.get("batchId").and_then(|v| v.as_str()) {
                    if prev_bid != batch_id {
                        let is_expired: bool = c
                            .query_row(
                                "SELECT 1 FROM batches WHERE id=?1 AND status='preview' AND COALESCE(json_extract(payload,'$.expiresAt'),0)>0 AND COALESCE(json_extract(payload,'$.expiresAt'),0)<=?2",
                                params![prev_bid, core::now()],
                                |_| Ok(true),
                            )
                            .optional()
                            .ok()
                            .flatten()
                            .unwrap_or(false);
                        if is_expired {
                            let _ = organizer::discard_preview(c, prev_bid);
                        }
                    }
                }
            }
        }
        mark_handled(c, m, &eligible)?;
        if let Some(key) = dedup_key {
            let payload = json(&serde_json::json!({"key": key, "batchId": &batch_id}))?;
            let _ = c.execute(
                "INSERT INTO settings VALUES(?1,?2,?3,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1",
                params![setting_key, payload, core::now()],
            );
        }
        return record(
            c,
            m,
            "preview",
            "已生成待确认预览",
            eligible.entries.len(),
            Some(batch_id),
        );
    }
    let mut transiently_locked: HashSet<String> = HashSet::new();
    let mut has_permanent_block = false;
    if blocked_count > 0 && conflict_count == 0 && ready_count <= 10000 {
        let mut offset = 0u64;
        loop {
            let part = organizer::page(c, &batch_id, offset, 500, "blocked")?;
            let count = part.rows.len();
            for op in &part.rows {
                let is_locked = op.reasons.iter().any(|r| is_transient_lock_message(r));
                if is_locked {
                    transiently_locked.insert(op.original_source.clone());
                    transiently_locked.insert(op.source.clone());
                } else {
                    has_permanent_block = true;
                }
            }
            offset += count as u64;
            if count == 0 || offset >= part.total {
                break;
            }
        }
    } else if blocked_count > 0 {
        has_permanent_block = true;
    }
    if has_permanent_block || conflict_count > 0 || ready_count > 10000 {
        mark_handled(c, m, &eligible)?;
        return record(
            c,
            m,
            "review",
            "存在冲突、权限问题或超过批量上限，请到待确认任务检查",
            eligible.entries.len(),
            Some(batch_id),
        );
    }
    let mut rows = vec![];
    let mut offset = 0;
    loop {
        let part = organizer::page(c, &batch_id, offset, 500, "ready")?;
        let count = part.rows.len();
        rows.extend(part.rows);
        offset += count as u64;
        if count == 0 || offset >= part.total {
            break;
        }
    }
    let ids: Vec<_> = rows
        .iter()
        .filter(|r| r.state == "ready")
        .map(|r| r.id.clone())
        .collect();
    if ids.is_empty() {
        organizer::discard_preview(c, &batch_id)?;
        if !transiently_locked.is_empty() {
            reset_observation_window(c, m, &eligible, &transiently_locked)?;
            mark_handled_except(c, m, &eligible, &transiently_locked)?;
            return record(
                c,
                m,
                "observing",
                "检测到稳定文件正被其他程序占用，已延后等待释放后自动重试",
                0,
                None,
            );
        }
        mark_handled(c, m, &eligible)?;
        return record(
            c,
            m,
            "unmatched",
            "稳定文件无需处理或未匹配规则",
            eligible.entries.len(),
            Some(batch_id),
        );
    }
    // Persist an attempt before the first mutation. A crash cannot silently retry it on restart.
    // Files that were only transiently locked remain unhandled so they retry after unlock.
    mark_handled_except(c, m, &eligible, &transiently_locked)?;
    if !transiently_locked.is_empty() {
        reset_observation_window(c, m, &eligible, &transiently_locked)?;
    }
    record(
        c,
        m,
        "executing",
        "已按预先确认的监控授权开始整理",
        eligible.entries.len(),
        Some(batch_id.clone()),
    )?;
    // Reserve generated paths before mutation to prevent copy/rename feedback loops, including after a crash.
    for op in &rows {
        if let Some(e) = eligible
            .entries
            .iter()
            .find(|e| e.path == op.original_source || e.path == op.source)
        {
            if let Some(target) = organizer::roots(c)?
                .iter()
                .find(|r| r.id == op.target_root_id)
            {
                let path = path_key(&core::authorized(Path::new(&target.path))?.join(&op.target));
                sql(c.execute("INSERT INTO folder_outputs VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET signature=excluded.signature",params![path,output_fingerprint(e)?]))?;
            }
        }
    }
    let result = organizer::execute(c, &batch_id, &page.batch.token, &ids, cancel, |_| {})?;
    suppress_outputs(c, &rows, cancel)?;
    let done = result.counts.get("done").copied().unwrap_or(0);
    let mut cleaned_empty = 0usize;
    if m.clean_empty_folders && done > 0 && m.recursive {
        if let Ok(all_roots) = organizer::roots(c) {
            if let Some(root) = all_roots.iter().find(|r| r.id == m.root_id) {
                let mut done_ids = HashSet::new();
                if let Ok(mut stmt) =
                    c.prepare("SELECT id FROM operations WHERE batch_id=?1 AND state='done'")
                {
                    if let Ok(iter) = stmt.query_map([&batch_id], |r| r.get::<_, String>(0)) {
                        for id in iter.flatten() {
                            done_ids.insert(id);
                        }
                    }
                }
                let moved_sources: Vec<String> = rows
                    .iter()
                    .filter(|op| {
                        op.source_root_id == m.root_id
                            && done_ids.contains(&op.id)
                            && matches!(op.action, core::Action::Move | core::Action::Recycle)
                    })
                    .map(|op| op.source.clone())
                    .collect();
                let auth_paths: Vec<std::path::PathBuf> = all_roots
                    .iter()
                    .map(|r| std::path::PathBuf::from(&r.path))
                    .collect();
                cleaned_empty = crate::smart_meta::clean_emptied_ancestors(
                    Path::new(&root.path),
                    &moved_sources,
                    &auth_paths,
                );
            }
        }
    }
    let failed = result.counts.get("failed").copied().unwrap_or(0)
        + result.counts.get("copied").copied().unwrap_or(0);
    let mut summary_msg = format!("成功 {done} 步，失败 {failed} 步；可在历史记录撤销");
    if cleaned_empty > 0 {
        summary_msg.push_str(&format!("；已顺手清理 {cleaned_empty} 个残留空文件夹"));
    }
    if !transiently_locked.is_empty() {
        summary_msg.push_str("；另有被占用文件已延后重试");
    }
    record(
        c,
        m,
        if result.batch.status == "paused" {
            "paused"
        } else if result.batch.status == "cancelled" {
            "cancelled"
        } else if failed > 0 {
            "failed"
        } else {
            "completed"
        },
        &summary_msg,
        eligible.entries.len(),
        Some(batch_id),
    )
}
fn is_transient_lock_message(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    msg.contains("占用")
        || msg.contains("正在使用")
        || lower.contains("os error 32")
        || lower.contains("os error 33")
        || lower.contains("sharing violation")
        || lower.contains("lock violation")
}
fn mark_handled_except(
    c: &Connection,
    m: &Monitor,
    scan: &core::Scan,
    skip: &HashSet<String>,
) -> Result<()> {
    for e in &scan.entries {
        if skip.contains(&e.path) {
            continue;
        }
        sql(c.execute(
            "UPDATE folder_observations SET handled=1 WHERE monitor_id=?1 AND path=?2 AND signature=?3",
            params![m.id, e.path, fingerprint(e)?],
        ))?;
    }
    Ok(())
}
fn reset_observation_window(
    c: &Connection,
    m: &Monitor,
    scan: &core::Scan,
    targets: &HashSet<String>,
) -> Result<()> {
    let now = core::now();
    for e in &scan.entries {
        if targets.contains(&e.path) {
            sql(c.execute(
                "UPDATE folder_observations SET since=?1, handled=0 WHERE monitor_id=?2 AND path=?3",
                params![now, m.id, e.path],
            ))?;
        }
    }
    Ok(())
}
fn suppress_outputs(
    c: &Connection,
    ops: &[organizer::Operation],
    cancel: &AtomicBool,
) -> Result<()> {
    let roots = organizer::roots(c)?;
    for op in ops {
        let state: Option<String> = sql(c
            .query_row("SELECT state FROM operations WHERE id=?1", [&op.id], |r| {
                r.get(0)
            })
            .optional())?;
        if state.as_deref() != Some("done") {
            continue;
        }
        if let Some(root) = roots.iter().find(|r| r.id == op.target_root_id) {
            let path = Path::new(&root.path).join(&op.target);
            if let Ok(scan) =
                core::scan_selected(Path::new(&root.path), root.id.clone(), &[path], cancel)
            {
                for e in scan.entries.iter().filter(|e| !e.directory) {
                    let absolute =
                        path_key(&core::authorized(Path::new(&root.path))?.join(&e.path));
                    sql(c.execute("INSERT INTO folder_outputs VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET signature=excluded.signature",params![absolute,output_fingerprint(e)?]))?;
                }
            }
        }
    }
    Ok(())
}

fn output_fingerprint(e: &core::Entry) -> Result<String> {
    json(&(e.size, e.modified_ns))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn bulk_stop_is_confirmed_atomic_and_cannot_enable_or_erase_monitor_data() {
        let (_dir, mut c, m) = fixture();
        save(&mut c, m.clone(), false).unwrap();
        record(&c, &m, "error", "保留历史", 0, None).unwrap();
        assert!(bulk_stop(&mut c, std::slice::from_ref(&m.id), "paused", false).is_err());
        assert!(bulk_stop(&mut c, std::slice::from_ref(&m.id), "running", true).is_err());
        assert!(bulk_stop(&mut c, &[m.id.clone(), "missing".into()], "stopped", true).is_err());
        assert_eq!(list(&c).unwrap()[0].state, "running");
        bulk_stop(&mut c, std::slice::from_ref(&m.id), "paused", true).unwrap();
        assert_eq!(list(&c).unwrap()[0].state, "paused");
        assert_eq!(runs_for(&c, &m.id).unwrap().len(), 1);
    }
    use std::{
        fs,
        time::{Duration, SystemTime},
    };
    fn fixture() -> (tempfile::TempDir, Connection, Monitor) {
        let dir = tempfile::tempdir().unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r',?1,'中文目录')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        let rule = serde_json::json!({"id":"rule","name":"复制PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"action":"copy","targetFolder":"备份","renameTemplate":"{name}"});
        c.execute("INSERT INTO rules VALUES('rule',?1)", [rule.to_string()])
            .unwrap();
        let m = Monitor {
            id: "monitor".into(),
            root_id: "r".into(),
            profile_id: "default".into(),
            state: "running".into(),
            interval_seconds: 60,
            stable_seconds: 5,
            recursive: true,
            excluded: vec![],
            automatic: false,
            approval: String::new(),
            clean_empty_folders: false,
        };
        (dir, c, m)
    }
    fn old_file(path: &Path) {
        fs::write(path, b"disposable").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(3600)),
            )
            .unwrap();
    }
    fn age(c: &Connection) {
        c.execute(
            "UPDATE folder_observations SET since=?1",
            [core::now() - 10],
        )
        .unwrap();
    }
    #[test]
    fn dedicated_conversion_pauses_old_automatic_monitor_and_requires_new_authority() {
        let (_dir, mut c, mut m) = fixture();
        c.execute("INSERT INTO root_permissions VALUES('r','readWrite')", [])
            .unwrap();
        m.automatic = true;
        save(&mut c, m.clone(), true).unwrap();
        let id = crate::profiles::make_dedicated(&mut c, "r", "default", "独立规则").unwrap();
        let rebound = list(&c).unwrap().remove(0);
        assert_eq!(rebound.profile_id, id);
        assert_eq!(rebound.state, "paused");
        assert!(rebound.approval.is_empty());
        assert!(control(&mut c, &m.id, "running").is_err());
        assert!(save(&mut c, m, true).is_err());
        let mut confirmed = rebound;
        confirmed.state = "running".into();
        assert!(save(&mut c, confirmed.clone(), false).is_err());
        save(&mut c, confirmed, true).unwrap();
        assert_eq!(list(&c).unwrap()[0].state, "running");
    }
    #[test]
    fn monitor_refuses_disabled_or_foreign_profile() {
        let (_dir, mut c, m) = fixture();
        save(&mut c, m.clone(), false).unwrap();
        control(&mut c, &m.id, "paused").unwrap();
        let mut p = organizer::profiles(&c)
            .unwrap()
            .into_iter()
            .find(|p| p.id == m.profile_id)
            .unwrap();
        p.enabled = false;
        organizer::save_profile(&c, &p).unwrap();
        assert!(control(&mut c, &m.id, "running").is_err());
        assert!(save(&mut c, m.clone(), false).is_err());
        p.enabled = true;
        c.execute(
            "INSERT INTO roots VALUES('foreign','foreign','foreign')",
            [],
        )
        .unwrap();
        p.root_ids = vec!["foreign".into()];
        organizer::save_profile(&c, &p).unwrap();
        assert!(control(&mut c, &m.id, "running").is_err());
        assert!(save(&mut c, m, false).is_err());
    }
    #[test]
    fn repeated_observation_is_one_span_and_errors_and_recovery_stay_separate() {
        let (_dir, mut c, m) = fixture();
        save(&mut c, m.clone(), false).unwrap();
        for _ in 0..1000 {
            record(&c, &m, "observing", "没有新文件", 0, None).unwrap();
        }
        assert_eq!(runs_for(&c, &m.id).unwrap().len(), 1);
        assert_eq!(runs_for(&c, &m.id).unwrap()[0].observations, 1000);
        record(&c, &m, "error", "权限不足", 0, None).unwrap();
        record(&c, &m, "completed", "恢复检查", 0, None).unwrap();
        record(&c, &m, "observing", "没有新文件", 0, None).unwrap();
        let latest = crate::run_query::latest(&c).unwrap();
        assert_eq!(latest[0].important.as_ref().unwrap().message, "恢复检查");
        let page = crate::run_query::page(
            &c,
            &m.id,
            &crate::run_query::Query {
                filter: "attention".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].status, "error");
        assert_eq!(runs_for(&c, &m.id).unwrap().len(), 4);
    }
    #[test]
    fn directory_records_have_independent_limits_summaries_and_removed_archives() {
        let (_dir, mut c, quiet) = fixture();
        save(&mut c, quiet.clone(), false).unwrap();
        record(
            &c,
            &quiet,
            "preview",
            "quiet directory",
            1,
            Some("quiet-preview".into()),
        )
        .unwrap();
        let other = tempfile::tempdir().unwrap();
        c.execute(
            "INSERT INTO roots VALUES('other',?1,'繁忙目录')",
            [other.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        let busy = Monitor {
            id: "busy".into(),
            root_id: "other".into(),
            ..quiet.clone()
        };
        save(&mut c, busy.clone(), false).unwrap();
        for i in 0..206 {
            record(&c, &busy, "observing", &format!("busy {i}"), 0, None).unwrap();
        }
        assert!(runs(&c).unwrap().iter().all(|r| r.monitor_id == "busy"));
        let summaries = latest_runs(&c).unwrap();
        assert_eq!(summaries.len(), 2);
        assert!(summaries
            .iter()
            .any(|r| r.monitor_id == quiet.id && r.message == "quiet directory"));
        let scoped = runs_for(&c, &quiet.id).unwrap();
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].batch_id.as_deref(), Some("quiet-preview"));
        let scoped = runs_for(&c, &busy.id).unwrap();
        assert_eq!(scoped.len(), 200);
        assert_eq!(scoped[0].message, "busy 205");
        assert_eq!(scoped[199].message, "busy 6");
        assert!(runs_for(&c, "missing").unwrap().is_empty());
        assert!(archives(&c).unwrap().is_empty());
        delete(&c, &quiet.id, true).unwrap();
        assert_eq!(latest_runs(&c).unwrap().len(), 1);
        let archived = archives(&c).unwrap();
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].monitor_id, quiet.id);
        assert_eq!(archived[0].root_name, "中文目录");
        assert_eq!(runs_for(&c, &quiet.id).unwrap().len(), 1);
        init(&c).unwrap();
        assert_eq!(runs_for(&c, &quiet.id).unwrap().len(), 1);
    }
    #[test]
    fn stability_resets_on_changes_missing_files_and_restart() {
        let (dir, mut c, m) = fixture();
        old_file(&dir.path().join("视频.pdf"));
        old_file(&dir.path().join("下载.pdf.crdownload"));
        save(&mut c, m.clone(), false).unwrap();
        let scan = core::scan(dir.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let now = core::now();
        assert!(observe(&mut c, &m, &scan, now).unwrap().entries.is_empty());
        assert_eq!(
            observe(&mut c, &m, &scan, now + 6).unwrap().entries.len(),
            1
        );
        let mut changed = scan.clone();
        let e = changed
            .entries
            .iter_mut()
            .find(|e| e.name == "视频.pdf")
            .unwrap();
        e.size += 1;
        assert!(observe(&mut c, &m, &changed, now + 7)
            .unwrap()
            .entries
            .is_empty());
        age(&c);
        init(&c).unwrap();
        assert!(observe(&mut c, &m, &changed, core::now())
            .unwrap()
            .entries
            .is_empty());
        let mut empty = changed;
        empty.entries.retain(|e| e.directory);
        observe(&mut c, &m, &empty, now + 9).unwrap();
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM folder_observations", [], |r| r
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn scope_prunes_exclusions_and_optional_subfolders() {
        let (dir, mut c, mut m) = fixture();
        old_file(&dir.path().join("根.pdf"));
        fs::create_dir(dir.path().join("排除")).unwrap();
        old_file(&dir.path().join("排除/秘密.pdf"));
        fs::create_dir(dir.path().join("包含")).unwrap();
        old_file(&dir.path().join("包含/文件.pdf"));
        m.excluded = vec!["排除".into()];
        save(&mut c, m.clone(), false).unwrap();
        let scan = core::scan_monitor(
            dir.path(),
            "r".into(),
            &AtomicBool::new(false),
            true,
            &m.excluded,
        )
        .unwrap();
        assert!(!scan.entries.iter().any(|e| e.path.contains("排除")));
        assert!(scan.entries.iter().any(|e| e.name == "文件.pdf"));
        let shallow =
            core::scan_monitor(dir.path(), "r".into(), &AtomicBool::new(false), false, &[])
                .unwrap();
        assert_eq!(shallow.entries.iter().filter(|e| !e.directory).count(), 1);
        m.excluded = vec!["../越界".into()];
        assert!(save(&mut c, m, false).is_err());
    }
    #[test]
    fn automatic_requires_explicit_authority_and_rule_changes_revoke_it() {
        let (dir, mut c, mut m) = fixture();
        old_file(&dir.path().join("文件.pdf"));
        m.automatic = true;
        assert!(save(&mut c, m.clone(), false).is_err());
        assert!(save(&mut c, m.clone(), true).is_err());
        organizer::set_access(&c, "r", "readWrite", true).unwrap();
        save(&mut c, m, true).unwrap();
        let m = list(&c).unwrap().remove(0);
        c.execute(
            "UPDATE rules SET payload=json_set(payload,'$.name','修改规则')",
            [],
        )
        .unwrap();
        assert!(process(&mut c, &m, &AtomicBool::new(false))
            .unwrap_err()
            .contains("授权已失效"));
        assert!(control(&mut c, &m.id, "running").is_err());
        assert!(dir.path().join("文件.pdf").exists());
        assert!(delete(&c, &m.id, false).is_err());
        delete(&c, &m.id, true).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }
    #[test]
    fn automatic_copy_paginates_all_operations_suppresses_feedback_and_is_undoable() {
        let (dir, mut c, mut m) = fixture();
        for i in 0..503 {
            old_file(&dir.path().join(format!("中文{i}.pdf")));
        }
        organizer::set_access(&c, "r", "readWrite", true).unwrap();
        m.automatic = true;
        save(&mut c, m, true).unwrap();
        let m = list(&c).unwrap().remove(0);
        let cancel = AtomicBool::new(false);
        process(&mut c, &m, &cancel).unwrap();
        assert!(!dir.path().join("备份").exists());
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert_eq!(fs::read_dir(dir.path().join("备份")).unwrap().count(), 503);
        let history = organizer::history(&c).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].counts.get("done"), Some(&503));
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert!(!dir.path().join("备份/备份").exists());
        assert_eq!(organizer::history(&c).unwrap().len(), 1);
        let batch = &history[0].batch;
        organizer::undo(&mut c, &batch.id, &batch.token, true, |_| {}).unwrap();
        assert_eq!(fs::read_dir(dir.path().join("备份")).unwrap().count(), 0);
        assert!(dir.path().join("中文0.pdf").exists());
    }
    #[test]
    fn preview_only_pause_resume_and_conflicts_never_mutate_files() {
        let (dir, mut c, m) = fixture();
        old_file(&dir.path().join("文件.pdf"));
        save(&mut c, m.clone(), false).unwrap();
        let cancel = AtomicBool::new(false);
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        control(&mut c, &m.id, "paused").unwrap();
        assert!(process(&mut c, &m, &cancel).is_err());
        control(&mut c, &m.id, "running").unwrap();
        process(&mut c, &m, &cancel).unwrap();
        assert!(organizer::pending_previews(&c).unwrap().is_empty());
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert_eq!(organizer::pending_previews(&c).unwrap().len(), 1);
        assert!(!dir.path().join("备份").exists());
        let mut automatic = m;
        automatic.automatic = true;
        organizer::set_access(&c, "r", "readWrite", true).unwrap();
        save(&mut c, automatic, true).unwrap();
        let m = list(&c).unwrap().remove(0);
        fs::create_dir(dir.path().join("备份")).unwrap();
        fs::write(dir.path().join("备份/文件.pdf"), b"existing unrelated data").unwrap();
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert_eq!(
            fs::read(dir.path().join("备份/文件.pdf")).unwrap(),
            b"existing unrelated data"
        );
        assert!(runs(&c).unwrap().iter().any(|r| r.status == "review"));
    }
    #[test]
    fn undone_moves_are_not_immediately_organized_again() {
        let (dir, mut c, mut m) = fixture();
        old_file(&dir.path().join("恢复.pdf"));
        c.execute(
            "UPDATE rules SET payload=json_set(payload,'$.action','move')",
            [],
        )
        .unwrap();
        organizer::set_access(&c, "r", "readWrite", true).unwrap();
        m.automatic = true;
        save(&mut c, m, true).unwrap();
        let m = list(&c).unwrap().remove(0);
        let cancel = AtomicBool::new(false);
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert!(!dir.path().join("恢复.pdf").exists());
        process(&mut c, &m, &cancel).unwrap(); // Removes the vanished original from observations.
        let batch = organizer::history(&c).unwrap().remove(0).batch;
        let undone = organizer::undo(&mut c, &batch.id, &batch.token, true, |_| {}).unwrap();
        assert_eq!(undone.counts.get("undone"), Some(&1), "{:?}", undone.counts);
        assert!(dir.path().join("恢复.pdf").exists());
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        assert!(dir.path().join("恢复.pdf").exists());
        assert_eq!(organizer::history(&c).unwrap().len(), 1);
    }
    #[test]
    fn incremental_processing_handles_only_changed_paths_and_preserves_siblings() {
        let (dir, mut c, m) = fixture();
        save(&mut c, m, false).unwrap();
        let m = list(&c).unwrap().remove(0);
        old_file(&dir.path().join("已有.pdf"));
        let cancel = AtomicBool::new(false);
        // Baseline full pass records 已有.pdf and marks it handled after stability.
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        let preview_count = |conn: &Connection| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM batches WHERE status='preview'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(preview_count(&c), 1);

        // Add a brand-new file and run incremental pass ONLY for that path.
        old_file(&dir.path().join("新增.pdf"));
        process_incremental(&mut c, &m, &["新增.pdf".into()], &cancel).unwrap();
        // Existing observation for 已有.pdf must remain intact (not deleted).
        let obs_count: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM folder_observations WHERE monitor_id=?1",
                [&m.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(obs_count, 2);

        // After stability window, incremental pass creates preview only for 新增.pdf.
        age(&c);
        process_incremental(&mut c, &m, &["新增.pdf".into()], &cancel).unwrap();
        assert_eq!(preview_count(&c), 2);

        // Removing a tracked file and checking it incrementally clears its observation cleanly.
        fs::remove_file(dir.path().join("新增.pdf")).unwrap();
        process_incremental(&mut c, &m, &["新增.pdf".into()], &cancel).unwrap();
        let obs_after_del: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM folder_observations WHERE monitor_id=?1",
                [&m.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(obs_after_del, 1);
    }

    #[test]
    fn repeated_same_errors_coalesce_preview_skips_unmatched_and_fast_init_resets_since() {
        let (dir, mut c, m) = fixture();
        save(&mut c, m.clone(), false).unwrap();

        // 1. Repeated identical errors coalesce into 1 row with stable run id
        for _ in 0..10 {
            record(&c, &m, "error", "目录不存在", 0, None).unwrap();
        }
        let err_runs = runs_for(&c, &m.id).unwrap();
        assert_eq!(err_runs.len(), 1);
        assert_eq!(err_runs[0].observations, 10);

        // 2. Domestic downloader temp extensions are filtered
        for name in [
            "movie.xltd",
            "video.td",
            "clip.td.cfg",
            "iso.!ut",
            "game.!qb",
            "file.downloading",
            "archive.aria2",
            "~lock.wps",
            "report.opdownload",
            "draft.temp",
        ] {
            assert!(is_temporary_name(name), "expected temporary: {name}");
        }
        assert!(!is_temporary_name("report.pdf"));

        // 3. Preview mode skips 0-match files instead of emitting empty preview batches
        old_file(&dir.path().join("unmatched.txt"));
        let cancel = AtomicBool::new(false);
        process(&mut c, &m, &cancel).unwrap();
        age(&c);
        process(&mut c, &m, &cancel).unwrap();
        let latest = runs_for(&c, &m.id).unwrap();
        assert_eq!(latest[0].status, "unmatched");
        let active_previews: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM batches WHERE status='preview'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_previews, 0);

        // 4. Fast-init startup helper resets unhandled observations' `since` timestamp
        old_file(&dir.path().join("waiting.pdf"));
        process(&mut c, &m, &cancel).unwrap();
        c.execute(
            "UPDATE folder_observations SET since=100 WHERE path='waiting.pdf'",
            [],
        )
        .unwrap();
        reset_unhandled_observations_on_startup(&c).unwrap();
        let since: u64 = c
            .query_row(
                "SELECT since FROM folder_observations WHERE path='waiting.pdf'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(since > 100);
    }

    #[test]
    fn record_executed_output_matches_output_fingerprint_full_nanos() {
        let (dir, c, _m) = fixture();
        let file = dir.path().join("organized.pdf");
        fs::write(&file, b"hello-monitor").unwrap();
        let scan = core::scan(dir.path(), "r".into(), &AtomicBool::new(false)).unwrap();
        let entry = scan
            .entries
            .iter()
            .find(|e| e.path == "organized.pdf")
            .expect("entry");
        let fp = output_fingerprint(entry).expect("output_fingerprint should succeed");
        record_executed_output(&c, dir.path(), "organized.pdf")
            .expect("record_executed_output should succeed");
        let auth_file = core::authorized(dir.path()).unwrap().join("organized.pdf");
        let saved: String = c
            .query_row(
                "SELECT signature FROM folder_outputs WHERE path=?1",
                [path_key(&auth_file)],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(saved, fp);
    }
}

pub fn reserve_restored(
    c: &Connection,
    root: &Path,
    path: &str,
    fingerprint: &crate::secure::Fingerprint,
) -> Result<()> {
    let absolute = path_key(&root.join(path));
    sql(c.execute("INSERT INTO folder_outputs VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET signature=excluded.signature",params![absolute,json(&(fingerprint.size,Some(fingerprint.modified_ns)))?]))?;
    Ok(())
}

fn path_key(path: &Path) -> String {
    let value = path.to_string_lossy().replace('/', "\\");
    if let Some(rest) = value.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}").to_lowercase()
    } else {
        value
            .strip_prefix("\\\\?\\")
            .unwrap_or(&value)
            .to_lowercase()
    }
}
