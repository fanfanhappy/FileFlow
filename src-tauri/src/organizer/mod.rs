use crate::{
    core::{self, Action, Conflict, Rule, Scan},
    rules,
    secure::{self, Fingerprint, Receipt},
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
type Result<T> = std::result::Result<T, String>;
fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
fn json<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}
fn decode<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default = "profile_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub root_ids: Vec<String>,
    #[serde(default)]
    pub monitor_enabled: bool,
    #[serde(default = "monitor_interval")]
    pub interval_seconds: u64,
}
fn profile_enabled() -> bool {
    true
}
fn monitor_interval() -> u64 {
    60
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: String,
    pub path: String,
    pub name: String,
    pub access: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub original_source: String,
    pub target: String,
    pub source_root_id: String,
    pub target_root_id: String,
    pub target_root_name: String,
    pub source_identity: String,
    pub target_identity: String,
    pub rule: String,
    #[serde(default)]
    pub rule_id: String,
    pub matched_rules: Vec<String>,
    pub action: Action,
    pub size: u64,
    pub fingerprint: Option<Fingerprint>,
    pub state: String,
    pub reasons: Vec<String>,
    #[serde(default)]
    pub depends_on: Option<String>,
    #[serde(default)]
    pub chain_id: Option<String>,
    #[serde(default)]
    pub step_index: usize,
    #[serde(default)]
    pub backup_id: Option<String>,
    #[serde(default)]
    pub directory: bool,
    #[serde(default)]
    pub file_count: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_children: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub id: String,
    pub root_id: String,
    pub profile_id: String,
    pub profile_name: String,
    pub scan_id: String,
    pub created_at: u64,
    pub expires_at: u64,
    pub status: String,
    pub token: String,
    pub rules_hash: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub one_off: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub batch: Batch,
    pub rows: Vec<Operation>,
    pub counts: BTreeMap<String, u64>,
    pub total: u64,
    pub offset: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub batch: Batch,
    pub counts: BTreeMap<String, u64>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub batch_id: String,
    pub done: u64,
    pub total: u64,
    pub state: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub current_file: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub phase: String,
    #[serde(default)]
    pub file_bytes_done: u64,
    #[serde(default)]
    pub file_bytes_total: u64,
    #[serde(default)]
    pub cancelling: bool,
    #[serde(default)]
    pub pausing: bool,
}

pub fn init(c: &Connection) -> Result<()> {
    let schema: u32 = sql(c.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
    if schema > 10 {
        return Err("数据库由更新版本创建，请使用更新版本的软件".into());
    }
    sql(c.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA journal_size_limit=16777216; PRAGMA synchronous=FULL; PRAGMA busy_timeout=5000;
 CREATE TABLE IF NOT EXISTS profiles(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS root_permissions(root_id TEXT PRIMARY KEY REFERENCES roots(id) ON DELETE CASCADE,access TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS batches(id TEXT PRIMARY KEY,payload TEXT NOT NULL,status TEXT NOT NULL,created INTEGER NOT NULL);
 CREATE TABLE IF NOT EXISTS operations(id TEXT PRIMARY KEY,batch_id TEXT NOT NULL REFERENCES batches(id) ON DELETE CASCADE,position INTEGER NOT NULL,state TEXT NOT NULL,payload TEXT NOT NULL,receipt TEXT,undo_receipt TEXT,error TEXT);
 CREATE INDEX IF NOT EXISTS operations_batch_state ON operations(batch_id,state,position);
 CREATE INDEX IF NOT EXISTS scans_root_timestamp ON scans(root_id,timestamp DESC);
 CREATE TABLE IF NOT EXISTS queue(id TEXT PRIMARY KEY,root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,profile_id TEXT NOT NULL,scan_id TEXT NOT NULL,created INTEGER NOT NULL,state TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS monitor_state(root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,profile_id TEXT NOT NULL,checked INTEGER NOT NULL,signature TEXT NOT NULL,error TEXT,PRIMARY KEY(root_id,profile_id));
 CREATE TABLE IF NOT EXISTS profile_backups(id TEXT PRIMARY KEY,name TEXT NOT NULL,created INTEGER NOT NULL,payload BLOB NOT NULL);
 CREATE TABLE IF NOT EXISTS preview_sources(batch_id TEXT PRIMARY KEY REFERENCES batches(id) ON DELETE CASCADE,rules TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS preview_snapshots(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS duplicate_reports(id TEXT PRIMARY KEY,root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,payload TEXT NOT NULL,created INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS duplicate_reports_root_time ON duplicate_reports(root_id,created DESC);
 "))?;
    crate::duplicate_policy::init(c)?;
    crate::folder_monitor::init(c)?;
    crate::authorization::init(c)?;
    crate::settings::init(c)?;
    crate::retention::init(c)?;
    crate::onboarding::init(c, schema)?;
    sql(c.execute_batch("PRAGMA user_version=10;"))?;
    let profile = Profile {
        id: "default".into(),
        name: "默认方案".into(),
        enabled: true,
        root_ids: vec![],
        monitor_enabled: false,
        interval_seconds: 60,
    };
    sql(c.execute(
        "INSERT OR IGNORE INTO profiles VALUES(?1,?2)",
        params![profile.id, json(&profile)?],
    ))?;
    // An interrupted operation is never retried automatically.
    recover_interrupted_on_startup(c)?;
    Ok(())
}

pub const FAST_INIT_MARKER: &str = "v4.4.0-lean";

pub fn is_fast_init_ready(c: &Connection) -> bool {
    let schema: u32 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if schema != 10 {
        return false;
    }
    let marker: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='schema.init.ready'",
            [],
            |r| r.get(0),
        )
        .ok();
    marker.as_deref() == Some(FAST_INIT_MARKER)
}

pub fn mark_fast_init_ready(c: &Connection) -> Result<()> {
    sql(c.execute(
        "INSERT INTO settings VALUES('schema.init.ready',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
        params![FAST_INIT_MARKER, core::now()],
    ))?;
    Ok(())
}

pub fn recover_interrupted_on_startup(c: &Connection) -> Result<()> {
    let has_interrupted: bool = sql(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM batches WHERE status IN ('executing','undoing'))",
        [],
        |r| r.get(0),
    ))?;
    if has_interrupted {
        sql(c.execute(
            "UPDATE batches SET status='interrupted' WHERE status IN ('executing','undoing')",
            [],
        ))?;
    }
    Ok(())
}
pub fn roots(c: &Connection) -> Result<Vec<Root>> {
    let mut q=sql(c.prepare("SELECT r.id,r.path,r.name,COALESCE(p.access,'readOnly') FROM roots r LEFT JOIN root_permissions p ON p.root_id=r.id ORDER BY r.rowid"))?;
    let rows = sql(q.query_map([], |r| {
        Ok(Root {
            id: r.get(0)?,
            path: r.get(1)?,
            name: r.get(2)?,
            access: r.get(3)?,
        })
    }))?;
    sql(rows.collect())
}
pub fn profiles(c: &Connection) -> Result<Vec<Profile>> {
    let mut q = sql(c.prepare("SELECT payload FROM profiles ORDER BY rowid"))?;
    let rows = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    rows.map(|s| decode(&sql(s)?)).collect()
}
pub fn load_rules(c: &Connection) -> Result<Vec<Rule>> {
    let mut q = sql(c.prepare("SELECT payload FROM rules ORDER BY rowid"))?;
    let rows = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    rows.map(|s| decode(&sql(s)?)).collect()
}
pub(crate) fn validate_profile_fields(p: &Profile) -> Result<()> {
    if p.id.trim().is_empty() {
        return Err("方案标识不能为空".into());
    }
    if p.name.trim().is_empty() {
        return Err("方案名称不能为空".into());
    }
    if p.name.len() > 150 {
        return Err("方案名称超过长度上限（最多150字节，通常为50个汉字）".into());
    }
    if !(30..=86400).contains(&p.interval_seconds) {
        return Err("监听间隔应为30至86400秒".into());
    }
    Ok(())
}
pub fn save_profile(c: &Connection, p: &Profile) -> Result<()> {
    validate_profile_fields(p)?;
    if p.monitor_enabled && p.root_ids.is_empty() {
        return Err("启用监听前请选择适用目录".into());
    }
    let roots = roots(c)?;
    if p.root_ids
        .iter()
        .any(|id| !roots.iter().any(|r| &r.id == id))
    {
        return Err("方案包含未授权目录".into());
    }
    if p.root_ids.len() == 1 {
        let existing = profiles(c)?;
        // Keep existing legacy configurations editable, but never create an
        // additional dedicated scheme for a directory that already owns one.
        let unchanged_scope = existing
            .iter()
            .any(|v| v.id == p.id && v.root_ids == p.root_ids);
        if !unchanged_scope
            && existing
                .iter()
                .any(|v| v.id != p.id && v.root_ids == p.root_ids)
        {
            return Err("当前目录已有独立方案，请编辑该方案或复制规则，不重复绑定".into());
        }
    }
    sql(c.execute(
        "INSERT INTO profiles VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",
        params![p.id, json(p)?],
    ))?;
    Ok(())
}
pub fn validate_rule_scope(c: &Connection, r: &Rule) -> Result<()> {
    core::validate_rule(r)?;
    if !profiles(c)?.iter().any(|p| p.id == r.settings.profile_id) {
        return Err("规则方案不存在".into());
    }
    let roots = roots(c)?;
    for id in r
        .settings
        .source_root_ids
        .iter()
        .chain(r.settings.target_root_id.iter())
        .chain(
            r.settings
                .actions
                .iter()
                .filter_map(|step| step.target_root_id.as_ref()),
        )
    {
        if !roots.iter().any(|r| &r.id == id) {
            return Err("规则引用了未授权目录".into());
        }
    }
    Ok(())
}
pub fn set_access(c: &Connection, id: &str, access: &str, confirmed: bool) -> Result<()> {
    if !["readOnly", "readWrite"].contains(&access) || !confirmed {
        return Err("请明确确认目录权限变更".into());
    }
    if !roots(c)?.iter().any(|r| r.id == id) {
        return Err("目录未授权".into());
    }
    sql(c.execute("INSERT INTO root_permissions VALUES(?1,?2) ON CONFLICT(root_id) DO UPDATE SET access=excluded.access",params![id,access]))?;
    Ok(())
}
fn rules_hash(c: &Connection, profile: &Profile) -> Result<String> {
    let bytes = json(&(profile, load_rules(c)?))?;
    Ok(format!("{:x}", Sha256::digest(bytes.as_bytes())))
}
fn preview_rules_hash(c: &Connection, profile: &Profile, one_off: bool) -> Result<String> {
    if one_off {
        Ok(format!("{:x}", Sha256::digest(json(profile)?.as_bytes())))
    } else {
        rules_hash(c, profile)
    }
}
fn batch_profile(c: &Connection, b: &Batch) -> Result<Profile> {
    if b.one_off {
        Ok(crate::one_off::profile(&b.root_id))
    } else {
        profiles(c)?
            .into_iter()
            .find(|p| p.id == b.profile_id)
            .ok_or("方案已删除，请重新生成预览".into())
    }
}
enum CachedTargetDir {
    Absent,
    Entries {
        names: HashSet<String>,
        specials: HashSet<String>,
    },
}

fn target_check_cached(
    root: &secure::RootGuard,
    relative: &Path,
    cache: &mut HashMap<(String, PathBuf), CachedTargetDir>,
) -> Result<bool> {
    let Some(file_name) = relative.file_name() else {
        return target_check(root, relative);
    };
    let parent_rel = relative.parent().unwrap_or(Path::new("")).to_path_buf();
    let key = (root.fingerprint.id.clone(), parent_rel.clone());
    if !cache.contains_key(&key) {
        // Bound cache size on extreme directory fan-out
        if cache.len() >= 2048 {
            cache.clear();
        }
        // Walk ancestors once for this parent directory
        let mut current = root.path.clone();
        let mut handles = vec![];
        let mut absent = false;
        for part in parent_rel.components() {
            current.push(part);
            match secure::open_directory(&current) {
                Ok(h) => handles.push(h),
                Err(error) => match std::fs::symlink_metadata(&current) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        absent = true;
                        break;
                    }
                    _ => return Err(error),
                },
            }
        }
        let state = if absent {
            CachedTargetDir::Absent
        } else {
            let mut names = HashSet::new();
            let mut specials = HashSet::new();
            match std::fs::read_dir(&current) {
                Ok(rd) => {
                    for entry in rd.flatten() {
                        let lower = entry.file_name().to_string_lossy().to_lowercase();
                        if entry
                            .metadata()
                            .ok()
                            .is_some_and(|m| core::special_path(&entry.path(), &m))
                        {
                            specials.insert(lower.clone());
                        }
                        names.insert(lower);
                    }
                }
                Err(_) => return target_check(root, relative),
            }
            CachedTargetDir::Entries { names, specials }
        };
        drop(handles);
        cache.insert(key.clone(), state);
    }
    let lower_name = file_name.to_string_lossy().to_lowercase();
    match cache.get(&key) {
        Some(CachedTargetDir::Absent) => Ok(false),
        Some(CachedTargetDir::Entries { names, specials }) => {
            if specials.contains(&lower_name) {
                return Err("路径含重解析点".into());
            }
            Ok(names.contains(&lower_name))
        }
        None => target_check(root, relative),
    }
}

fn target_check(root: &secure::RootGuard, relative: &Path) -> Result<bool> {
    let mut current = root.path.clone();
    let mut handles = vec![];
    let parts = relative.components().collect::<Vec<_>>();
    for (i, part) in parts.iter().enumerate() {
        current.push(part);
        if i + 1 < parts.len() {
            match secure::open_directory(&current) {
                Ok(handle) => {
                    handles.push(handle);
                    continue;
                }
                Err(error) => {
                    return match std::fs::symlink_metadata(&current) {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                        _ => Err(error),
                    };
                }
            }
        }
        match std::fs::symlink_metadata(&current) {
            Ok(m) => {
                if core::special_path(&current, &m) {
                    return Err("路径含重解析点".into());
                }
                if i + 1 < parts.len() && !m.is_dir() {
                    return Err("目标祖先不是目录".into());
                }
                if i + 1 == parts.len() {
                    return Ok(true);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(true)
}
fn folder_path(value: &str) -> Result<PathBuf> {
    if value.is_empty() || value == "." {
        Ok(PathBuf::new())
    } else {
        secure::normalize_relative(value)
    }
}
fn path_key(identity: &str, path: &Path) -> String {
    format!(
        "{}:{}",
        identity,
        path.to_string_lossy().replace('/', "\\").to_lowercase()
    )
}

pub fn build_operations(
    c: &Connection,
    scan: &Scan,
    profile: &Profile,
    override_rules: Option<Vec<Rule>>,
) -> Result<Vec<Operation>> {
    let ops = build_leaf_operations(c, scan, profile, override_rules, None)?;
    let mut expanded = vec![];
    for mut op in ops {
        if op.state == "conflict"
            && op.reasons.iter().any(|r| r == "请求备份后替换")
            && op.chain_id.is_none()
        {
            let guard = secure::pin_root(Path::new(
                &roots(c)?
                    .into_iter()
                    .find(|r| r.id == op.target_root_id)
                    .ok_or("目标目录不存在")?
                    .path,
            ))?;
            match secure::lock_file(&guard, &op.target, false) {
                Ok((_parent, file)) => {
                    let chain = uuid::Uuid::new_v4().to_string();
                    let mut backup = op.clone();
                    backup.id = uuid::Uuid::new_v4().to_string();
                    backup.source = op.target.clone();
                    backup.source_root_id = op.target_root_id.clone();
                    backup.source_identity = op.target_identity.clone();
                    backup.size = file.fingerprint.size;
                    backup.fingerprint = Some(file.fingerprint);
                    backup.target = format!(
                        ".FileFlow_覆盖备份/{chain}/{}",
                        Path::new(&op.target)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    );
                    backup.action = Action::Move;
                    backup.state = "ready".into();
                    backup.chain_id = Some(chain.clone());
                    backup.step_index = 1;
                    backup.reasons =
                        vec!["替换前先移动原目标到可撤销备份；必须与后续步骤完整选择".into()];
                    op.state = "ready".into();
                    op.chain_id = Some(chain);
                    op.step_index = 2;
                    op.backup_id = Some(backup.id.clone());
                    op.reasons = vec!["仅在原目标成功备份后写入；目标再次出现将拒绝执行".into()];
                    expanded.push(backup);
                }
                Err(error) => {
                    op.state = "blocked".into();
                    op.reasons.push(error);
                }
            }
        }
        expanded.push(op);
    }
    if expanded.len() > 100000 {
        return Err("含覆盖备份的计划超过100000步，请缩小扫描范围".into());
    }
    let mut ops = expanded;
    let mut seen = HashSet::new();
    let mut bad = HashSet::new();
    for op in &mut ops {
        if op.state == "ready" && !seen.insert(path_key(&op.target_identity, Path::new(&op.target)))
        {
            op.state = "conflict".into();
            op.reasons.push("计划内目标冲突".into());
            if let Some(id) = &op.chain_id {
                bad.insert(id.clone());
            }
        }
    }
    for op in &mut ops {
        if op.chain_id.as_ref().is_some_and(|id| bad.contains(id)) && op.state == "ready" {
            op.state = "blocked".into();
            op.reasons.push("同一动作链存在目标冲突".into());
        }
    }
    Ok(ops)
}
pub(crate) fn applicable_rules(
    c: &Connection,
    profile: &Profile,
    root_id: &str,
    override_rules: Option<Vec<Rule>>,
) -> Result<Vec<Rule>> {
    let mut selected = match override_rules {
        Some(rules) => rules,
        None => load_rules(c)?,
    };
    selected.retain(|r| {
        r.enabled
            && r.settings.profile_id == profile.id
            && (r.settings.source_root_ids.is_empty()
                || r.settings.source_root_ids.iter().any(|id| id == root_id))
            && (profile.root_ids.is_empty() || profile.root_ids.iter().any(|id| id == root_id))
    });
    for r in &selected {
        core::validate_rule(r)?;
    }
    selected.sort_by_key(|r| std::cmp::Reverse(r.priority));
    Ok(selected)
}
pub(crate) fn build_leaf_operations(
    c: &Connection,
    scan: &Scan,
    profile: &Profile,
    override_rules: Option<Vec<Rule>>,
    virtual_files: Option<&HashMap<String, Fingerprint>>,
) -> Result<Vec<Operation>> {
    let mut used = HashSet::new();
    build_leaf_operations_with_used(c, scan, profile, override_rules, virtual_files, &mut used)
}
pub(crate) fn build_leaf_operations_with_used(
    c: &Connection,
    scan: &Scan,
    profile: &Profile,
    override_rules: Option<Vec<Rule>>,
    virtual_files: Option<&HashMap<String, Fingerprint>>,
    used: &mut HashSet<String>,
) -> Result<Vec<Operation>> {
    if !profile.enabled {
        return Err("该配置方案已停用，请先启用方案".into());
    }
    if scan.cancelled {
        return Err("扫描未完成，请重新扫描".into());
    }
    let roots = roots(c)?;
    let source = roots
        .iter()
        .find(|r| r.id == scan.root_id)
        .ok_or("源目录已撤销授权")?;
    let source_guard = secure::pin_root(Path::new(&source.path))?;
    let selected = applicable_rules(c, profile, &scan.root_id, override_rules)?;
    let matchers = selected
        .iter()
        .map(|r| rules::Matcher::new(&r.condition))
        .collect::<Result<Vec<_>>>()?;
    let mut entries: Vec<core::Entry> = scan
        .entries
        .iter()
        .filter(|e| !e.directory)
        .cloned()
        .collect();
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    crate::smart_meta::enrich_entries_for_rules(&source_guard.path, &mut entries, &selected);
    let mut out = vec![];
    let mut target_guards = HashMap::new();
    let mut source_parents: HashMap<PathBuf, secure::ParentGuard> = HashMap::new();
    let mut target_dir_cache: HashMap<(String, PathBuf), CachedTargetDir> = HashMap::new();
    let mut sequence = 0;

    // Collect static top-level target folder names targeting the same root so whole-folder rules
    // never try to move their own output folder (e.g., moving `历史归档` into `历史归档/2025/历史归档`).
    let mut same_root_target_prefixes: HashSet<String> = HashSet::new();
    for r in &selected {
        let tgt_id = r.settings.target_root_id.as_deref().unwrap_or(&source.id);
        if tgt_id == source.id {
            let trimmed = r
                .target_folder
                .replace('\\', "/")
                .trim_matches('/')
                .to_string();
            if let Some(first) = trimmed.split('/').next() {
                if !first.is_empty() && first != "." && !first.contains('{') {
                    same_root_target_prefixes.insert(first.to_lowercase());
                }
            }
        }
    }
    let other_root_paths: Vec<String> = roots
        .iter()
        .filter(|r| r.id != source.id)
        .filter_map(|r| core::authorized(Path::new(&r.path)).ok())
        .map(|p| {
            let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
            s.strip_prefix("\\\\?\\")
                .unwrap_or(&s)
                .trim_end_matches('\\')
                .to_string()
        })
        .collect();
    let source_root_norm = {
        let s = source_guard
            .path
            .to_string_lossy()
            .replace('/', "\\")
            .to_lowercase();
        s.strip_prefix("\\\\?\\")
            .unwrap_or(&s)
            .trim_end_matches('\\')
            .to_string()
    };

    let has_folder_rules = selected
        .iter()
        .any(|r| r.settings.subfolder_mode == core::SubfolderMode::TopLevelWithFolders);
    let mut claimed_folders: HashSet<String> = HashSet::new();
    if has_folder_rules {
        let mut dir_children: HashMap<String, Vec<&core::Entry>> = HashMap::new();
        for file_entry in &entries {
            let norm = file_entry.path.replace('\\', "/");
            if let Some((top, _)) = norm.split_once('/') {
                dir_children
                    .entry(top.to_lowercase())
                    .or_default()
                    .push(file_entry);
            }
        }
        let mut top_dirs: Vec<core::Entry> = scan
            .entries
            .iter()
            .filter(|e| {
                e.directory
                    && !e.path.is_empty()
                    && e.parent.is_empty()
                    && !e.name.starts_with(".FileFlow_")
            })
            .cloned()
            .collect();
        top_dirs.sort_by(|a, b| a.path.cmp(&b.path));
        for e in &top_dirs {
            let matching = selected
                .iter()
                .enumerate()
                .zip(&matchers)
                .filter(|((_, rule), matcher)| rule.applies_to_entry(e) && matcher.matches(e))
                .map(|((idx, rule), _)| (idx, rule))
                .collect::<Vec<_>>();
            let Some(&(folder_rule_idx, rule)) = matching.first() else {
                continue;
            };
            let dir_key = e.path.replace('\\', "/").to_lowercase();
            let children_for_dir = dir_children
                .get(&dir_key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let prefix_strip = format!("{}/", e.path.replace('\\', "/"));
            let preview_children: Vec<String> = children_for_dir
                .iter()
                .take(50)
                .map(|c| {
                    let norm = c.path.replace('\\', "/");
                    norm.strip_prefix(&prefix_strip)
                        .unwrap_or(&norm)
                        .to_string()
                })
                .collect();
            let higher_conflict_rule: Option<&str> = if folder_rule_idx > 0 {
                let mut found = None;
                'outer: for (hi_idx, hi_rule) in selected.iter().take(folder_rule_idx).enumerate() {
                    if hi_rule.settings.subfolder_mode != core::SubfolderMode::RecursiveFiles {
                        continue;
                    }
                    let hi_matcher = &matchers[hi_idx];
                    for child in children_for_dir {
                        if hi_rule.applies_to_entry(child) && hi_matcher.matches(child) {
                            found = Some(hi_rule.name.as_str());
                            break 'outer;
                        }
                    }
                }
                found
            } else {
                None
            };
            sequence += 1;
            let mut op = Operation {
                id: uuid::Uuid::new_v4().to_string(),
                source: e.path.clone(),
                original_source: e.path.clone(),
                target: String::new(),
                source_root_id: source.id.clone(),
                target_root_id: source.id.clone(),
                target_root_name: source.name.clone(),
                source_identity: source_guard.fingerprint.id.clone(),
                target_identity: source_guard.fingerprint.id.clone(),
                rule: rule.name.clone(),
                rule_id: rule.id.clone(),
                matched_rules: matching.iter().map(|(_, r)| r.name.clone()).collect(),
                action: rule.settings.action.clone(),
                size: e.size,
                fingerprint: None,
                state: "unmatched".into(),
                reasons: vec![],
                depends_on: None,
                chain_id: None,
                step_index: 0,
                backup_id: None,
                directory: true,
                file_count: e.files,
                preview_children,
            };
            let result = (|| -> Result<()> {
                if op.action == Action::Ignore {
                    op.state = "ignored".into();
                    return Ok(());
                }
                if same_root_target_prefixes.contains(&e.name.to_lowercase()) {
                    op.state = "skipped".into();
                    op.reasons.push("该文件夹是整理目标目录，已自动跳过".into());
                    op.target = e.path.clone();
                    return Ok(());
                }
                let target_id = if op.action == Action::Rename {
                    &source.id
                } else {
                    rule.settings.target_root_id.as_ref().unwrap_or(&source.id)
                };
                let target = roots
                    .iter()
                    .find(|r| &r.id == target_id)
                    .ok_or("目标目录已撤销授权")?;
                if !target_guards.contains_key(target_id) {
                    target_guards.insert(
                        target_id.clone(),
                        secure::pin_root(Path::new(&target.path))?,
                    );
                }
                let target_guard = &target_guards[target_id];
                op.target_root_id = target.id.clone();
                op.target_root_name = target.name.clone();
                op.target_identity = target_guard.fingerprint.id.clone();
                let name = rules::render_context(
                    &rule.rename_template,
                    e,
                    sequence,
                    &rule.name,
                    &profile.name,
                    &rule.settings.variables,
                    rule.settings.original_entry.as_ref(),
                )?;
                if !core::safe_relative(&name) || name.contains(['/', '\\']) {
                    return Err("生成的文件夹名无效".into());
                }
                let normalized_source = secure::normalize_relative(&e.path)?;
                let mut relative = if op.action == Action::Rename {
                    PathBuf::new()
                } else {
                    folder_path(&rules::render_context(
                        &rule.target_folder,
                        e,
                        sequence,
                        &rule.name,
                        &profile.name,
                        &rule.settings.variables,
                        rule.settings.original_entry.as_ref(),
                    )?)?
                };
                relative.push(&name);
                let planned_target = relative.to_string_lossy().into_owned();
                if let Some(hi_name) = higher_conflict_rule {
                    op.target = planned_target;
                    op.state = "conflict".into();
                    op.reasons.push(format!(
                        "更高优先级规则「{hi_name}」已单独匹配内部文件，与整体移动冲突；请调整规则顺序或整理范围"
                    ));
                    return Ok(());
                }
                let same_root = source_guard.fingerprint.id == target_guard.fingerprint.id;
                let src_norm_lower = normalized_source
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase();
                let dst_norm_lower = planned_target.replace('\\', "/").to_lowercase();
                if same_root && normalized_source == relative {
                    op.state = "skipped".into();
                    op.reasons.push("无需更改，源与目标相同".into());
                    op.target = planned_target;
                    return Ok(());
                }
                if same_root && dst_norm_lower.starts_with(&(src_norm_lower.clone() + "/")) {
                    op.state = "skipped".into();
                    op.reasons
                        .push("目标位于源文件夹内部，已自动跳过以防循环嵌套".into());
                    op.target = planned_target;
                    return Ok(());
                }
                let dir_abs_lower = format!("{source_root_norm}\\{}", e.name.to_lowercase());
                if other_root_paths.iter().any(|other| {
                    other == &dir_abs_lower || other.starts_with(&(dir_abs_lower.clone() + "\\"))
                }) {
                    op.target = planned_target;
                    op.state = "blocked".into();
                    op.reasons.push("包含独立授权子目录，禁止整体移动".into());
                    return Ok(());
                }
                let (locked_parent, locked_dir) =
                    match secure::lock_directory(&source_guard, &e.path, false) {
                        Ok(pair) => pair,
                        Err(err) => {
                            op.target = planned_target;
                            op.state = "blocked".into();
                            op.reasons.push(err);
                            if source.access != "readWrite" {
                                op.reasons.push("源目录只有读取权限".into());
                            }
                            if target.access != "readWrite" {
                                op.reasons.push("目标目录只有读取权限".into());
                            }
                            return Ok(());
                        }
                    };
                op.fingerprint = Some(locked_dir.fingerprint.clone());
                let dir_full = locked_parent
                    .path
                    .join(normalized_source.file_name().ok_or("文件夹名为空")?);
                if let Err(err) = secure::hash_directory_manifest(&dir_full) {
                    op.target = planned_target;
                    op.state = "blocked".into();
                    op.reasons.push(err);
                    return Ok(());
                }
                let same_volume = locked_dir.fingerprint.id.split(':').next()
                    == target_guard.fingerprint.id.split(':').next();
                if !same_volume {
                    op.target = planned_target;
                    op.state = "blocked".into();
                    op.reasons.push(
                        "整目录移动目前仅支持同盘操作；跨盘归档请将规则改为「深入子目录」并勾选「保留源目录层级」"
                            .into(),
                    );
                    return Ok(());
                }
                let is_case_only_rename = same_root && src_norm_lower == dst_norm_lower;
                let exists = if is_case_only_rename {
                    false
                } else {
                    target_check_cached(target_guard, &relative, &mut target_dir_cache)?
                };
                let key = path_key(&target_guard.fingerprint.id, &relative);
                if exists || used.contains(&key) {
                    if rule.settings.conflict == Conflict::AutoRename {
                        let parent = relative.parent().unwrap_or(Path::new("")).to_path_buf();
                        let mut found = false;
                        for n in 2..10002 {
                            let suffix = format!(" ({n})");
                            let suffix_u16 = suffix.encode_utf16().count();
                            let max_stem_u16 = 255usize.saturating_sub(suffix_u16);
                            let mut truncated_stem = String::new();
                            let mut u16_len = 0usize;
                            for ch in name.chars() {
                                let w = ch.len_utf16();
                                if u16_len + w > max_stem_u16 {
                                    break;
                                }
                                truncated_stem.push(ch);
                                u16_len += w;
                            }
                            let candidate_name = format!("{truncated_stem}{suffix}");
                            if !core::safe_relative(&candidate_name) {
                                continue;
                            }
                            let candidate = parent.join(&candidate_name);
                            if !used.contains(&path_key(&target_guard.fingerprint.id, &candidate))
                                && !target_check_cached(
                                    target_guard,
                                    &candidate,
                                    &mut target_dir_cache,
                                )?
                            {
                                relative = candidate;
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            return Err("无法生成无冲突文件夹名".into());
                        }
                    } else {
                        op.state = "conflict".into();
                        if exists && rule.settings.conflict == Conflict::BackupReplace {
                            op.reasons
                                .push("整目录移动暂不支持备份替换，请改用跳过或自动加序号".into());
                        } else {
                            op.reasons.push(
                                if exists {
                                    "目标文件夹已存在"
                                } else {
                                    "计划内目标冲突"
                                }
                                .into(),
                            );
                        }
                    }
                }
                op.target = relative.to_string_lossy().into();
                used.insert(path_key(&target_guard.fingerprint.id, &relative));
                if op.state != "conflict" {
                    op.state = "ready".into();
                }
                if source.access != "readWrite" {
                    op.state = "blocked".into();
                    op.reasons.push("源目录只有读取权限".into());
                }
                if target.access != "readWrite" {
                    op.state = "blocked".into();
                    op.reasons.push("目标目录只有读取权限".into());
                }
                Ok(())
            })();
            if let Err(error) = result {
                op.state = "blocked".into();
                op.reasons.push(error);
            }
            if higher_conflict_rule.is_none()
                && matches!(
                    op.state.as_str(),
                    "ready" | "conflict" | "blocked" | "ignored"
                )
            {
                claimed_folders.insert(dir_key);
            }
            out.push(op);
        }
    }

    for e in &entries {
        if !claimed_folders.is_empty() {
            let norm = e.path.replace('\\', "/").to_lowercase();
            if let Some(top) = norm.split('/').next() {
                if norm.contains('/') && claimed_folders.contains(top) {
                    continue;
                }
            }
        }
        let matching = selected
            .iter()
            .zip(&matchers)
            .filter(|(rule, matcher)| rule.applies_to_entry(e) && matcher.matches(e))
            .map(|(rule, _)| rule)
            .collect::<Vec<_>>();
        let mut op = Operation {
            id: uuid::Uuid::new_v4().to_string(),
            source: e.path.clone(),
            original_source: e.path.clone(),
            target: String::new(),
            source_root_id: source.id.clone(),
            target_root_id: source.id.clone(),
            target_root_name: source.name.clone(),
            source_identity: source_guard.fingerprint.id.clone(),
            target_identity: source_guard.fingerprint.id.clone(),
            rule: String::new(),
            rule_id: String::new(),
            matched_rules: matching.iter().map(|r| r.name.clone()).collect(),
            action: Action::Ignore,
            size: e.size,
            fingerprint: None,
            state: "unmatched".into(),
            reasons: vec![],
            depends_on: None,
            chain_id: None,
            step_index: 0,
            backup_id: None,
            directory: false,
            file_count: 0,
            preview_children: vec![],
        };
        if let Some(rule) = matching.first() {
            sequence += 1;
            if !rule.settings.actions.is_empty() || rule.settings.action == Action::Recycle {
                match crate::action_chain::plan(c, scan, e, profile, rule, sequence, used) {
                    Ok(chain) => {
                        if out.len() + chain.len() > 100000 {
                            return Err("预览动作超过100000步，请选择更小的目录".into());
                        }
                        out.extend(chain);
                    }
                    Err(err) => {
                        op.rule = rule.name.clone();
                        op.rule_id = rule.id.clone();
                        op.action = rule.settings.action.clone();
                        op.state = "blocked".into();
                        op.reasons.push(err);
                        if op.action != Action::Copy && source.access != "readWrite" {
                            op.reasons.push("源目录只有读取权限".into());
                        }
                        out.push(op);
                    }
                }
                continue;
            }
            op.rule = rule.name.clone();
            op.rule_id = rule.id.clone();
            op.action = rule.settings.action.clone();
            let result = (|| -> Result<()> {
                if op.action == Action::Ignore {
                    op.state = "ignored".into();
                    return Ok(());
                }
                let target_id = if op.action == Action::Rename {
                    &source.id
                } else {
                    rule.settings.target_root_id.as_ref().unwrap_or(&source.id)
                };
                let target = roots
                    .iter()
                    .find(|r| &r.id == target_id)
                    .ok_or("目标目录已撤销授权")?;
                if !target_guards.contains_key(target_id) {
                    target_guards.insert(
                        target_id.clone(),
                        secure::pin_root(Path::new(&target.path))?,
                    );
                }
                let target_guard = &target_guards[target_id];
                op.target_root_id = target.id.clone();
                op.target_root_name = target.name.clone();
                op.target_identity = target_guard.fingerprint.id.clone();
                let name = rules::render_context(
                    &rule.rename_template,
                    e,
                    sequence,
                    &rule.name,
                    &profile.name,
                    &rule.settings.variables,
                    rule.settings.original_entry.as_ref(),
                )?;
                if !core::safe_relative(&name) || name.contains(['/', '\\']) {
                    return Err("生成的文件名无效".into());
                }
                let normalized_source = secure::normalize_relative(&e.path)?;
                let mut relative = if op.action == Action::Rename {
                    normalized_source
                        .parent()
                        .unwrap_or(Path::new(""))
                        .to_path_buf()
                } else {
                    folder_path(&rules::render_context(
                        &rule.target_folder,
                        e,
                        sequence,
                        &rule.name,
                        &profile.name,
                        &rule.settings.variables,
                        rule.settings.original_entry.as_ref(),
                    )?)?
                };
                if rule.settings.preserve_structure && op.action != Action::Rename {
                    relative.push(normalized_source.parent().unwrap_or(Path::new("")));
                }
                relative.push(&name);
                let planned_target = relative.to_string_lossy().into_owned();
                let virtual_key = format!("{}:{}", source.id, e.path);
                if let Some(fp) = virtual_files.and_then(|v| v.get(&virtual_key)) {
                    op.fingerprint = Some(fp.clone());
                } else {
                    let parent_rel = normalized_source
                        .parent()
                        .unwrap_or(Path::new(""))
                        .to_path_buf();
                    let file_name = normalized_source.file_name().ok_or("文件名为空")?;
                    if source_parents.len() >= 128 && !source_parents.contains_key(&parent_rel) {
                        source_parents.clear();
                    }
                    let source_file = match (|| -> Result<secure::LockedFile> {
                        if !source_parents.contains_key(&parent_rel) {
                            let guard = secure::pin_parent(&source_guard, &parent_rel, false)?;
                            source_parents.insert(parent_rel.clone(), guard);
                        }
                        let parent_guard = &source_parents[&parent_rel];
                        secure::lock_file_in_parent(parent_guard, file_name, false)
                    })() {
                        Ok(locked) => locked,
                        Err(err) => {
                            op.target = planned_target;
                            op.state = "blocked".into();
                            op.reasons.push(err);
                            if op.action != Action::Copy && source.access != "readWrite" {
                                op.reasons.push("源目录只有读取权限".into());
                            }
                            if target.access != "readWrite" {
                                op.reasons.push("目标目录只有读取权限".into());
                            }
                            return Ok(());
                        }
                    };
                    let same_volume = source_file.fingerprint.id.split(':').next()
                        == target_guard.fingerprint.id.split(':').next();
                    if op.action == Action::Copy || !same_volume {
                        secure::ensure_primary_stream_only(&source_file.file)?;
                    }
                    if source_file.fingerprint.size != e.size
                        || source_file.fingerprint.modified_ns / 1_000_000_000
                            != e.modified.unwrap_or(0) as u128
                        || e.modified_ns
                            .is_some_and(|ns| ns != source_file.fingerprint.modified_ns)
                        || source_file
                            .file
                            .metadata()
                            .map_err(|e| e.to_string())?
                            .permissions()
                            .readonly()
                            != e.readonly
                    {
                        return Err("扫描后源文件已变化，请重新扫描".into());
                    }
                    op.fingerprint = Some(source_file.fingerprint);
                }
                let same_exact_path = source_guard.fingerprint.id == target_guard.fingerprint.id
                    && normalized_source == relative;
                let same_case_insensitive_path =
                    path_key(&source_guard.fingerprint.id, &normalized_source)
                        == path_key(&target_guard.fingerprint.id, &relative);
                if same_exact_path {
                    op.state = "skipped".into();
                    op.reasons.push("无需更改，源与目标相同".into());
                    op.target = relative.to_string_lossy().into();
                    return Ok(());
                }
                let is_case_only_rename = same_case_insensitive_path && op.action != Action::Copy;
                let exists = if is_case_only_rename {
                    false
                } else {
                    target_check_cached(target_guard, &relative, &mut target_dir_cache)?
                };
                let key = path_key(&target_guard.fingerprint.id, &relative);
                if exists || used.contains(&key) {
                    if rule.settings.conflict == Conflict::AutoRename {
                        let stem = Path::new(&name)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let ext = Path::new(&name)
                            .extension()
                            .map(|s| format!(".{}", s.to_string_lossy()))
                            .unwrap_or_default();
                        let parent = relative.parent().unwrap_or(Path::new("")).to_path_buf();
                        let mut found = false;
                        for n in 2..10002 {
                            let suffix = format!(" ({n}){ext}");
                            let suffix_u16 = suffix.encode_utf16().count();
                            let max_stem_u16 = 255usize.saturating_sub(suffix_u16);
                            let mut truncated_stem = String::new();
                            let mut u16_len = 0usize;
                            for ch in stem.chars() {
                                let w = ch.len_utf16();
                                if u16_len + w > max_stem_u16 {
                                    break;
                                }
                                truncated_stem.push(ch);
                                u16_len += w;
                            }
                            let candidate_name = format!("{truncated_stem}{suffix}");
                            if !core::safe_relative(&candidate_name) {
                                continue;
                            }
                            let candidate = parent.join(&candidate_name);
                            if !used.contains(&path_key(&target_guard.fingerprint.id, &candidate))
                                && !target_check_cached(
                                    target_guard,
                                    &candidate,
                                    &mut target_dir_cache,
                                )?
                            {
                                relative = candidate;
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            return Err("无法生成无冲突文件名".into());
                        }
                    } else {
                        op.state = "conflict".into();
                        if exists && rule.settings.conflict == Conflict::BackupReplace {
                            op.reasons.push("请求备份后替换".into());
                        }
                        op.reasons.push(
                            if exists {
                                "目标已存在"
                            } else {
                                "计划内目标冲突"
                            }
                            .into(),
                        );
                    }
                }
                op.target = relative.to_string_lossy().into();
                used.insert(path_key(&target_guard.fingerprint.id, &relative));
                if op.state != "conflict" {
                    op.state = "ready".into();
                }
                if op.action != Action::Copy && source.access != "readWrite" {
                    op.state = "blocked".into();
                    op.reasons.push("源目录只有读取权限".into());
                }
                if target.access != "readWrite" {
                    op.state = "blocked".into();
                    op.reasons.push("目标目录只有读取权限".into());
                }
                Ok(())
            })();
            if let Err(error) = result {
                op.state = "blocked".into();
                op.reasons.push(error);
            }
        }
        out.push(op);
    }
    Ok(out)
}
pub fn create_preview(c: &mut Connection, scan: &Scan, profile_id: &str) -> Result<Page> {
    create_custom_preview(c, scan, profile_id, None)
}
pub fn create_custom_preview(
    c: &mut Connection,
    scan: &Scan,
    profile_id: &str,
    rules: Option<Vec<Rule>>,
) -> Result<Page> {
    create_custom_preview_with_metadata(c, scan, profile_id, rules, serde_json::json!({}))
}
pub(crate) fn create_custom_preview_with_metadata(
    c: &mut Connection,
    scan: &Scan,
    profile_id: &str,
    rules: Option<Vec<Rule>>,
    metadata: serde_json::Value,
) -> Result<Page> {
    let custom_rules = rules.as_ref().map(json).transpose()?;
    let one_off = metadata
        .get("oneOff")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let duplicate_isolation = metadata.get("duplicateProof").is_some();
    let profile = if one_off {
        if rules.is_none() || profile_id != crate::one_off::PROFILE {
            return Err("一次性任务凭据无效".into());
        }
        crate::one_off::profile(&scan.root_id)
    } else {
        profiles(c)?
            .into_iter()
            .find(|p| p.id == profile_id)
            .ok_or("方案不存在")?
    };
    let operations = build_operations(c, scan, &profile, rules)?;
    let batch = Batch {
        archived: false,
        one_off,
        id: uuid::Uuid::new_v4().to_string(),
        root_id: scan.root_id.clone(),
        profile_id: profile.id.clone(),
        profile_name: if duplicate_isolation {
            "重复文件隔离".into()
        } else {
            profile.name.clone()
        },
        scan_id: scan.id.clone(),
        created_at: core::now(),
        expires_at: core::now() + crate::settings::get(c)?.values.preview_ttl_minutes * 60,
        status: "preview".into(),
        token: uuid::Uuid::new_v4().to_string(),
        rules_hash: preview_rules_hash(c, &profile, one_off)?,
    };
    let tx = sql(c.transaction())?;
    if let Some(original) = metadata.get("retryOf").and_then(|v| v.as_str()) {
        let replaced = metadata
            .get("supersedes")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let other: bool = sql(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM batches WHERE id<>?1 AND json_extract(payload,'$.retryOf')=?2 AND status NOT IN ('discarded','superseded'))",
            params![replaced, original], |r| r.get(0),
        ))?;
        if other {
            return Err("该批次已有其他重试记录，请从最新记录继续".into());
        }
    }
    sql(tx.execute(
        "INSERT INTO batches VALUES(?1,json_patch(?2,?4),'preview',?3)",
        params![batch.id, json(&batch)?, batch.created_at, json(&metadata)?],
    ))?;
    if let Some(custom) = custom_rules {
        sql(tx.execute(
            "INSERT INTO preview_sources VALUES(?1,?2)",
            params![batch.id, custom],
        ))?;
    }
    {
        let mut q = sql(tx.prepare(
            "INSERT INTO operations(id,batch_id,position,state,payload) VALUES(?1,?2,?3,?4,?5)",
        ))?;
        for (i, op) in operations.iter().enumerate() {
            sql(q.execute(params![op.id, batch.id, i as i64, op.state, json(op)?]))?;
        }
    }
    // Creating a retry replaces the ability to resume a paused original.
    if let Some(original) = metadata.get("retryOf").and_then(|v| v.as_str()) {
        sql(tx.execute(
            "UPDATE batches SET status='cancelled' WHERE id=?1 AND status='paused'",
            [original],
        ))?;
    }
    if let Some(old) = metadata.get("supersedes").and_then(|v| v.as_str()) {
        sql(tx.execute(
            "UPDATE batches SET status='superseded' WHERE id=?1 AND status='preview'",
            [old],
        ))?;
        let _ = tx.execute(
            "DELETE FROM operations WHERE batch_id=?1 AND state='unmatched'",
            [old],
        );
    }
    sql(tx.commit())?;
    page(
        c,
        &batch.id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}
pub fn batch(c: &Connection, id: &str) -> Result<Batch> {
    let (payload, status): (String, String) = sql(c.query_row(
        "SELECT payload,status FROM batches WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    let mut b: Batch = decode(&payload)?;
    b.status = status;
    b.archived = c
        .query_row(
            "SELECT archived FROM record_meta WHERE kind='batches' AND id=?1",
            [id],
            |r| r.get(0),
        )
        .unwrap_or(false);
    Ok(b)
}
fn counts(c: &Connection, id: &str) -> Result<BTreeMap<String, u64>> {
    let mut q =
        sql(c.prepare("SELECT state,COUNT(*) FROM operations WHERE batch_id=?1 GROUP BY state"))?;
    let rows = sql(q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))))?;
    sql(rows.collect())
}
pub fn page(c: &Connection, id: &str, offset: u64, limit: u64, filter: &str) -> Result<Page> {
    let batch = batch(c, id)?;
    let counts = counts(c, id)?;
    let total = if filter == "all" {
        counts.values().sum()
    } else if filter == "attention" {
        ["ready", "conflict", "blocked"]
            .iter()
            .map(|state| counts.get(*state).copied().unwrap_or(0))
            .sum()
    } else if filter == "history_attention" {
        ["failed", "conflict", "blocked", "copied"]
            .iter()
            .map(|state| counts.get(*state).copied().unwrap_or(0))
            .sum()
    } else if filter == "history_done" {
        ["done", "undone"]
            .iter()
            .map(|state| counts.get(*state).copied().unwrap_or(0))
            .sum()
    } else if filter == "history_unmatched" {
        ["unmatched", "ignored", "skipped"]
            .iter()
            .map(|state| counts.get(*state).copied().unwrap_or(0))
            .sum()
    } else {
        *counts.get(filter).unwrap_or(&0)
    };
    let mut q = sql(c.prepare(
        "SELECT payload,state,error FROM operations WHERE batch_id=?1 AND (\
         ?2='all' OR \
         (?2='attention' AND state IN ('ready','conflict','blocked')) OR \
         (?2='history_attention' AND state IN ('failed','conflict','blocked','copied')) OR \
         (?2='history_done' AND state IN ('done','undone')) OR \
         (?2='history_unmatched' AND state IN ('unmatched','ignored','skipped')) OR \
         state=?2\
        ) ORDER BY position LIMIT ?3 OFFSET ?4",
    ))?;
    let rows = sql(
        q.query_map(params![id, filter, limit.min(500), offset], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        }),
    )?;
    let rows = rows
        .map(|row| {
            let (payload, state, error) = sql(row)?;
            let mut op: Operation = decode(&payload)?;
            op.state = state;
            if let Some(error) = error {
                op.reasons.push(error);
            }
            Ok(op)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Page {
        batch,
        rows,
        counts,
        total,
        offset,
    })
}
/// Expand selected operation IDs to complete ready action chains, including
/// steps outside the current page. Reject stale or foreign IDs.
pub fn expand_selection(c: &Connection, id: &str, selected: &[String]) -> Result<Vec<String>> {
    let b = batch(c, id)?;
    if b.status != "preview" || b.expires_at < core::now() {
        return Err("预览已失效，请重新生成".into());
    }
    if selected.is_empty() || selected.len() > 10000 {
        return Err("请选择1至10000项操作".into());
    }
    let selected_json = json(selected)?;
    let n:u64=sql(c.query_row("SELECT COUNT(*) FROM operations WHERE batch_id=?1 AND state='ready' AND id IN (SELECT value FROM json_each(?2))",params![id,selected_json],|r|r.get(0)))?;
    if n != selected.len() as u64 {
        return Err("选择含非就绪或其他批次的操作".into());
    }
    let mut q=sql(c.prepare("WITH chains AS (SELECT json_extract(payload,'$.chainId') AS chain FROM operations WHERE batch_id=?1 AND id IN (SELECT value FROM json_each(?2))) SELECT id FROM operations WHERE batch_id=?1 AND state='ready' AND (id IN (SELECT value FROM json_each(?2)) OR json_extract(payload,'$.chainId') IN (SELECT chain FROM chains WHERE chain IS NOT NULL)) ORDER BY position LIMIT 10001"))?;
    let rows = sql(q.query_map(params![id, selected_json], |r| r.get::<_, String>(0)))?;
    let ids = sql(rows.collect::<rusqlite::Result<Vec<_>>>())?;
    if ids.len() > 10000 {
        return Err("完整动作链超过单批10000步，请减少选择".into());
    }
    Ok(ids)
}

/// Search the entire immutable preview, rather than only the loaded page.
pub fn search_page(
    c: &Connection,
    id: &str,
    offset: u64,
    limit: u64,
    filter: &str,
    search: &str,
) -> Result<Page> {
    let search = search.trim().to_lowercase();
    if search.is_empty() {
        return page(c, id, offset, limit, filter);
    }
    if search.len() > 1000 {
        return Err("搜索词过长".into());
    }
    const WHERE:&str=" FROM operations WHERE batch_id=?1 AND (\
        ?2='all' OR \
        (?2='attention' AND state IN ('ready','conflict','blocked')) OR \
        (?2='history_attention' AND state IN ('failed','conflict','blocked','copied')) OR \
        (?2='history_done' AND state IN ('done','undone')) OR \
        (?2='history_unmatched' AND state IN ('unmatched','ignored','skipped')) OR \
        state=?2\
    ) AND (instr(lower(json_extract(payload,'$.source')),?3)>0 OR instr(lower(json_extract(payload,'$.target')),?3)>0 OR instr(lower(json_extract(payload,'$.rule')),?3)>0)";
    let total = sql(c.query_row(
        &format!("SELECT COUNT(*){WHERE}"),
        params![id, filter, search],
        |r| r.get(0),
    ))?;
    let mut q = sql(c.prepare(&format!(
        "SELECT payload,state,error{WHERE} ORDER BY position LIMIT ?4 OFFSET ?5"
    )))?;
    let rows = sql(
        q.query_map(params![id, filter, search, limit.min(500), offset], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        }),
    )?
    .map(|row| {
        let (payload, state, error) = sql(row)?;
        let mut op: Operation = decode(&payload)?;
        op.state = state;
        if let Some(error) = error {
            op.reasons.push(error);
        }
        Ok(op)
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(Page {
        batch: batch(c, id)?,
        rows,
        counts: counts(c, id)?,
        total,
        offset,
    })
}

/// Only report directories whose missing write grant blocked an actual
/// operation, across every page of this preview.
pub fn blocked_write_roots(c: &Connection, id: &str) -> Result<Vec<String>> {
    let b = batch(c, id)?;
    if b.status != "preview" {
        return Ok(vec![]);
    }
    let roots = roots(c)?;
    let read_only = roots
        .iter()
        .filter(|r| r.access != "readWrite")
        .map(|r| r.id.as_str())
        .collect::<HashSet<_>>();
    let mut q =
        sql(c.prepare("SELECT payload FROM operations WHERE batch_id=?1 AND state='blocked'"))?;
    let mut needed = HashSet::new();
    for row in sql(q.query_map([id], |r| r.get::<_, String>(0)))? {
        let op: Operation = decode(&sql(row)?)?;
        if op.action != Action::Copy
            && read_only.contains(op.source_root_id.as_str())
            && op.reasons.iter().any(|r| r == "源目录只有读取权限")
        {
            needed.insert(op.source_root_id);
        }
        if read_only.contains(op.target_root_id.as_str())
            && op.reasons.iter().any(|r| r == "目标目录只有读取权限")
        {
            needed.insert(op.target_root_id);
        }
    }
    let mut ids = needed.into_iter().collect::<Vec<_>>();
    ids.sort();
    Ok(ids)
}

/// A bounded, read-only manifest of the exact selection shown at confirmation.
pub fn selection_page(c: &Connection, id: &str, selected: &[String], offset: u64) -> Result<Page> {
    let unique: HashSet<_> = selected.iter().collect();
    if selected.is_empty()
        || selected.len() > 10000
        || unique.len() != selected.len()
        || offset > 10000
    {
        return Err("请选择1至10000项独立操作".into());
    }
    let batch = batch(c, id)?;
    if batch.status != "preview" || batch.expires_at < core::now() {
        return Err("预览已失效，请重新生成并检查".into());
    }
    if expand_selection(c, id, selected)?.len() != selected.len() {
        return Err("请选择完整动作链后再确认".into());
    }
    let selection = json(selected)?;
    let total:u64=sql(c.query_row("SELECT COUNT(*) FROM operations WHERE batch_id=?1 AND state='ready' AND id IN (SELECT value FROM json_each(?2))",params![id,selection],|r|r.get(0)))?;
    if total != selected.len() as u64 {
        return Err("所选操作已变化或不属于此预览，请重新检查".into());
    }
    let mut q=sql(c.prepare("SELECT payload FROM operations WHERE batch_id=?1 AND id IN (SELECT value FROM json_each(?2)) ORDER BY position LIMIT 100 OFFSET ?3"))?;
    let rows = sql(q.query_map(params![id, selection, offset], |r| r.get::<_, String>(0)))?
        .map(|r| decode(&sql(r)?))
        .collect::<Result<Vec<Operation>>>()?;
    // Selection-wide risk summary; never infer it from whichever page happens to be visible.
    let (recycle, backup): (u64,u64) = sql(c.query_row(
        "SELECT COALESCE(SUM(CASE WHEN json_extract(payload,'$.action')='recycle' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN json_extract(payload,'$.backupId') IS NOT NULL OR EXISTS(SELECT 1 FROM json_each(operations.payload,'$.reasons') WHERE value LIKE '%替换%' OR value LIKE '%覆盖%') THEN 1 ELSE 0 END),0) FROM operations WHERE batch_id=?1 AND id IN (SELECT value FROM json_each(?2))",
        params![id, selection], |r| Ok((r.get(0)?,r.get(1)?)),
    ))?;
    let mut summary = counts(c, id)?;
    summary.insert("selectedRecycle".into(), recycle);
    summary.insert("selectedBackup".into(), backup);
    Ok(Page {
        batch,
        rows,
        counts: summary,
        total,
        offset,
    })
}
pub fn history(c: &Connection) -> Result<Vec<History>> {
    let mut q = sql(c.prepare(
        "SELECT id FROM batches WHERE status NOT IN ('preview','superseded','discarded') ORDER BY created DESC,rowid DESC LIMIT 100",
    ))?;
    let ids = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    ids.map(|id| {
        let id = sql(id)?;
        Ok(History {
            batch: batch(c, &id)?,
            counts: counts(c, &id)?,
        })
    })
    .collect()
}
pub fn pending_previews(c: &Connection) -> Result<Vec<History>> {
    let mut q = sql(c.prepare(
        "SELECT id FROM batches WHERE status='preview' ORDER BY created DESC,rowid DESC LIMIT 100",
    ))?;
    let ids = sql(q.query_map([], |r| r.get::<_, String>(0)))?;
    ids.map(|id| {
        let id = sql(id)?;
        Ok(History {
            batch: batch(c, &id)?,
            counts: counts(c, &id)?,
        })
    })
    .collect()
}
pub fn resume_preview(c: &mut Connection, id: &str) -> Result<Page> {
    let b = batch(c, id)?;
    if b.status != "preview" {
        return Err("预览已经执行或已丢弃".into());
    }
    let profile = batch_profile(c, &b)?;
    if !profile.enabled {
        return Err("配置方案已停用，请启用后重新生成预览".into());
    }
    if b.expires_at < core::now() || b.rules_hash != preview_rules_hash(c, &profile, b.one_off)? {
        return Err("预览已过期或规则已变化；请点击重新生成，重新检查后再确认".into());
    }
    if !roots(c)?.iter().any(|r| r.id == b.root_id) {
        return Err("来源目录已撤销授权".into());
    }
    let proof: Option<String> = sql(c.query_row(
        "SELECT json_extract(payload,'$.duplicateProof') FROM batches WHERE id=?1",
        [id],
        |r| r.get(0),
    ))?;
    if let Some(proof) = proof {
        let proof = decode::<crate::duplicates::IsolationProof>(&proof)?;
        if proof.protection_revision != crate::duplicate_policy::get(c, &b.root_id)?.revision {
            return Err("查重原件保护已变化，请返回查重重新选择副本".into());
        }
    }
    page(
        c,
        id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}
/// Clears unexecuted preview operation rows from discarded/superseded batches.
/// Never touches any row with execution/undo receipts or active/completed states.
pub fn prune_unexecuted_operations(c: &Connection, batch_id: &str) {
    let _ = c.execute(
        "DELETE FROM operations WHERE batch_id=?1 AND receipt IS NULL AND undo_receipt IS NULL AND state IN ('unmatched','ready','blocked','conflict')",
        [batch_id],
    );
}
pub fn prune_all_inactive_preview_operations(c: &Connection) {
    let _ = c.execute(
        "DELETE FROM operations WHERE receipt IS NULL AND undo_receipt IS NULL AND state IN ('unmatched','ready','blocked','conflict') AND batch_id IN (SELECT id FROM batches WHERE status='discarded')",
        [],
    );
    let _ = c.execute(
        "DELETE FROM operations WHERE state='unmatched' AND batch_id IN (SELECT id FROM batches WHERE status='superseded')",
        [],
    );
}
pub fn discard_preview(c: &Connection, id: &str) -> Result<()> {
    if sql(c.execute(
        "UPDATE batches SET status='discarded' WHERE id=?1 AND status='preview'",
        [id],
    ))? != 1
    {
        return Err("任务已执行或不再是待确认预览".into());
    }
    prune_unexecuted_operations(c, id);
    Ok(())
}
pub fn regenerate_preview(c: &mut Connection, id: &str) -> Result<Page> {
    rebuild_preview(c, id, None)
}
pub fn rebuild_preview(c: &mut Connection, id: &str, token: Option<&str>) -> Result<Page> {
    let b = batch(c, id)?;
    if let Some(token) = token {
        if token != b.token || !["preview", "discarded", "superseded"].contains(&b.status.as_str())
        {
            return Err("原任务已执行或确认凭据失效，请重新选择来源生成预览".into());
        }
    } else if b.status != "preview" {
        return Err("只能重新生成尚未执行的预览".into());
    }
    let old: Scan = {
        let mut stmt = sql(c.prepare(
            "SELECT payload FROM scans WHERE id=?1 UNION ALL SELECT payload FROM preview_snapshots WHERE id=?1 LIMIT 1",
        ))?;
        let mut rows = sql(stmt.query([&b.scan_id]))?;
        let row = sql(rows.next())?.ok_or("原扫描快照已清理，请重新扫描后生成预览")?;
        crate::compact_json::decode_col(row, 0)?
    };
    let custom: Option<String> = sql(c.query_row(
        "SELECT (SELECT rules FROM preview_sources WHERE batch_id=?1)",
        [id],
        |r| r.get(0),
    ))?;
    let custom = custom.map(|s| decode::<Vec<Rule>>(&s)).transpose()?;
    if custom
        .as_ref()
        .is_some_and(|rules| rules.iter().any(|r| r.id == "duplicate-isolation"))
    {
        return Err("重复文件隔离预览需重新检测内容并选择副本，不能直接重新生成".into());
    }
    let (scan, full) = crate::freshness::refresh(c, &old, &AtomicBool::new(false))?;
    crate::freshness::complete(&scan)?;
    crate::freshness::store(c, &scan, full)?;
    let retry_of: Option<String> = sql(c.query_row(
        "SELECT json_extract(payload,'$.retryOf') FROM batches WHERE id=?1",
        [id],
        |r| r.get(0),
    ))?;
    let metadata = serde_json::json!({"retryOf": retry_of, "supersedes": id, "oneOff": b.one_off});
    let result = create_custom_preview_with_metadata(c, &scan, &b.profile_id, custom, metadata)?;
    sql(c.execute(
        "UPDATE batches SET status='superseded' WHERE id=?1 AND status='preview'",
        [id],
    ))?;
    let _ = c.execute(
        "DELETE FROM operations WHERE batch_id=?1 AND state='unmatched'",
        [id],
    );
    Ok(result)
}
fn write_receipt(c: &Connection, id: &str, receipt: &Receipt, undo: bool) -> Result<()> {
    let column = if undo { "undo_receipt" } else { "receipt" };
    let next_state = if undo {
        "undoing"
    } else if receipt.stage == "done" {
        "done"
    } else {
        "running"
    };
    sql(c.execute(
        &format!("UPDATE operations SET {column}=?1,state=?2 WHERE id=?3"),
        params![json(receipt)?, next_state, id],
    ))?;
    Ok(())
}
struct RootGuardCache {
    roots: HashMap<String, Root>,
    guards: HashMap<String, secure::RootGuard>,
    free_space: HashMap<String, u64>,
}
impl RootGuardCache {
    fn load(c: &Connection) -> Result<Self> {
        let map = roots(c)?.into_iter().map(|r| (r.id.clone(), r)).collect();
        Ok(Self {
            roots: map,
            guards: HashMap::new(),
            free_space: HashMap::new(),
        })
    }
    fn ensure_root_with_options(
        &mut self,
        root_id: &str,
        expected_identity: &str,
        need_write: bool,
        allow_recreate_or_replaced: bool,
    ) -> Result<()> {
        let root = self.roots.get(root_id).ok_or("目录已撤销授权")?;
        if need_write && root.access != "readWrite" {
            return Err("目录未获写入授权".into());
        }
        if !self.guards.contains_key(root_id) {
            let root_path = Path::new(&root.path);
            let exists = match std::fs::symlink_metadata(root_path) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => return Err(format!("无法访问目录：{e}")),
            };
            if !exists {
                if !allow_recreate_or_replaced {
                    return Err(
                        "原目录已不存在，文件仍完好保留在目标目录；可从回收站还原原目录，或在撤销弹窗确认重建原目录后移回"
                            .into(),
                    );
                }
                let parent = root_path.parent().ok_or("原目录父路径无效，无法安全重建")?;
                // Verify parent chain is an authorized non-symlink directory before creating the leaf folder.
                let parent_auth = core::authorized(parent)
                    .map_err(|e| format!("原目录所在上级目录不可访问，无法重建：{e}"))?;
                let leaf = root_path.file_name().ok_or("原目录名称无效")?;
                let create_target = parent_auth.join(leaf);
                match std::fs::create_dir(&create_target) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("重建原目录失败：{e}")),
                }
            }
            let guard = secure::pin_root(root_path)?;
            self.guards.insert(root_id.into(), guard);
        }
        let guard = &self.guards[root_id];
        if !allow_recreate_or_replaced && guard.fingerprint.id != expected_identity {
            return Err(
                "原目录已被删除并重建（系统身份已变化），文件仍完好保留在目标目录；可在撤销弹窗核对路径后确认还原"
                    .into(),
            );
        }
        Ok(())
    }
    fn ensure_root(
        &mut self,
        root_id: &str,
        expected_identity: &str,
        need_write: bool,
    ) -> Result<()> {
        self.ensure_root_with_options(root_id, expected_identity, need_write, false)
    }
    fn get_pair(&mut self, op: &Operation) -> Result<(&secure::RootGuard, &secure::RootGuard)> {
        self.ensure_root(
            &op.source_root_id,
            &op.source_identity,
            op.action != Action::Copy,
        )?;
        self.ensure_root(&op.target_root_id, &op.target_identity, true)?;
        let source = self.guards.get(&op.source_root_id).ok_or("源目录未锁定")?;
        let target = self
            .guards
            .get(&op.target_root_id)
            .ok_or("目标目录未锁定")?;
        Ok((source, target))
    }
    fn get_undo_pair(
        &mut self,
        op: &Operation,
        allow_recreate_or_replaced: bool,
    ) -> Result<(&secure::RootGuard, &secure::RootGuard)> {
        self.ensure_root_with_options(
            &op.source_root_id,
            &op.source_identity,
            op.action != Action::Copy,
            allow_recreate_or_replaced,
        )?;
        // Target directory (where the moved files currently live) ALWAYS requires strict identity match.
        self.ensure_root(&op.target_root_id, &op.target_identity, true)?;
        let source = self.guards.get(&op.source_root_id).ok_or("源目录未锁定")?;
        let target = self
            .guards
            .get(&op.target_root_id)
            .ok_or("目标目录未锁定")?;
        Ok((source, target))
    }
    fn check_space(&mut self, op: &Operation) -> Result<bool> {
        if op.action != Action::Copy
            && op.source_identity.split(':').next() == op.target_identity.split(':').next()
        {
            return Ok(true);
        }
        if let Some(rem) = self.free_space.get_mut(&op.target_root_id) {
            if *rem >= op.size.saturating_add(64 * 1024 * 1024) {
                *rem = rem.saturating_sub(op.size);
                return Ok(true);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let root = self.roots.get(&op.target_root_id).ok_or("目标未授权")?;
            let path = core::authorized(Path::new(&root.path))?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut available = 0u64;
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut available,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err("无法读取目标磁盘可用空间，本次未执行".into());
            }
            if available < op.size {
                self.free_space.insert(op.target_root_id.clone(), available);
                return Ok(false);
            }
            self.free_space
                .insert(op.target_root_id.clone(), available.saturating_sub(op.size));
            Ok(true)
        }
        #[cfg(not(windows))]
        {
            let _ = op;
            Ok(true)
        }
    }
}
#[allow(dead_code)]
fn current_roots(c: &Connection, op: &Operation) -> Result<(secure::RootGuard, secure::RootGuard)> {
    let roots = roots(c)?;
    let source = roots
        .iter()
        .find(|r| r.id == op.source_root_id)
        .ok_or("源目录已撤销授权")?;
    let target = roots
        .iter()
        .find(|r| r.id == op.target_root_id)
        .ok_or("目标目录已撤销授权")?;
    if target.access != "readWrite" || (op.action != Action::Copy && source.access != "readWrite") {
        return Err("目录未获写入授权".into());
    }
    let a = secure::pin_root(Path::new(&source.path))?;
    let b = secure::pin_root(Path::new(&target.path))?;
    if a.fingerprint.id != op.source_identity || b.fingerprint.id != op.target_identity {
        return Err("授权目录已被替换，请重新授权和预览".into());
    }
    Ok((a, b))
}

pub fn execute(
    c: &mut Connection,
    id: &str,
    token: &str,
    selected: &[String],
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<Page> {
    execute_controlled(c, id, token, selected, cancel, None, progress)
}
pub fn execute_controlled(
    c: &mut Connection,
    id: &str,
    token: &str,
    selected: &[String],
    cancel: &AtomicBool,
    pause: Option<&AtomicBool>,
    mut progress: impl FnMut(Progress),
) -> Result<Page> {
    let b = batch(c, id)?;
    if !["preview", "paused"].contains(&b.status.as_str())
        || b.token != token
        || (b.status != "paused" && b.expires_at < core::now())
    {
        return Err("预览已过期或已执行，请重新生成".into());
    }
    let profile = batch_profile(c, &b)?;
    if !profile.enabled {
        return Err("配置方案已停用，不能执行".into());
    }
    if preview_rules_hash(c, &profile, b.one_off)? != b.rules_hash {
        return Err("规则或方案已修改，请重新生成预览".into());
    }
    if selected.is_empty() || selected.len() > 10000 {
        return Err("每批请选择1至10000项操作".into());
    }
    let unique = selected.iter().collect::<HashSet<_>>();
    if b.status == "paused" {
        let remaining = resume_ids(c, id)?;
        if remaining.iter().collect::<HashSet<_>>() != unique {
            return Err("继续任务只能执行原确认范围内尚未完成的操作".into());
        }
    }
    // A retry preview is invalid if its source batch has another live retry.
    let retry_of: Option<String> = sql(c.query_row(
        "SELECT json_extract(payload,'$.retryOf') FROM batches WHERE id=?1",
        [id],
        |r| r.get(0),
    ))?;
    if let Some(original) = retry_of {
        let other: bool = sql(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM batches WHERE id<>?1 AND json_extract(payload,'$.retryOf')=?2 AND status NOT IN ('discarded','superseded'))",
            params![id, original], |r| r.get(0),
        ))?;
        if other {
            return Err("该批次已有其他重试记录，请从最新记录继续".into());
        }
    }
    if unique.len() != selected.len() {
        return Err("选择包含重复项".into());
    }
    // Single-pass load ordered by position: eliminates N+1 SELECTs and double JSON decoding.
    let mut ops = Vec::with_capacity(selected.len());
    let mut selected_chains = HashSet::new();
    let mut unselected_ready_chains = HashSet::new();
    {
        let mut q = sql(c.prepare(
            "SELECT id,payload,state FROM operations WHERE batch_id=?1 ORDER BY position",
        ))?;
        let rows = sql(q.query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }))?;
        for row in rows {
            let (op_id, payload, state) = sql(row)?;
            let is_selected = unique.contains(&op_id);
            if !is_selected && state != "ready" {
                continue;
            }
            if is_selected {
                if state != "ready" {
                    return Err("选择含非就绪操作".into());
                }
                let op: Operation = decode(&payload)?;
                if let Some(chain) = &op.chain_id {
                    selected_chains.insert(chain.clone());
                }
                ops.push(op);
            } else if payload.contains("\"chainId\"") {
                let op: Operation = decode(&payload)?;
                if let Some(chain) = op.chain_id {
                    unselected_ready_chains.insert(chain);
                }
            }
        }
    }
    if ops.len() != unique.len() {
        return Err("选择含非就绪操作".into());
    }
    if selected_chains
        .iter()
        .any(|chain| unselected_ready_chains.contains(chain))
    {
        return Err("请完整选择同一文件的动作链；跨页时可使用选择全部就绪项".into());
    }
    let isolation_proof = if ops
        .iter()
        .any(|op| op.rule_id == "duplicate-isolation" || op.rule == "重复文件隔离")
    {
        let proof: Option<String> = sql(c.query_row(
            "SELECT json_extract(payload,'$.duplicateProof') FROM batches WHERE id=?1",
            [id],
            |r| r.get(0),
        ))?;
        let proof = decode::<crate::duplicates::IsolationProof>(
            &proof.ok_or("预览缺少重复文件校验凭据，请重新检测内容并选择副本")?,
        )?;
        let protection = crate::duplicate_policy::get(c, &b.root_id)?;
        if proof.protection_revision != protection.revision
            || ops.iter().any(|op| protection.contains(&op.source))
        {
            return Err("查重原件保护已变化，请返回查重重新选择副本".into());
        }
        Some(proof)
    } else {
        None
    };
    if b.status == "preview" {
        sql(c.execute(
            "UPDATE batches SET payload=json_set(payload,'$.selected',json(?1)) WHERE id=?2",
            params![json(selected)?, id],
        ))?;
    }
    if sql(c.execute(
        "UPDATE batches SET status='executing' WHERE id=?1 AND status IN ('preview','paused')",
        [id],
    ))? != 1
    {
        return Err("任务已在执行".into());
    }
    let mut root_cache = RootGuardCache::load(c)?;
    let has_monitors = crate::folder_monitor::has_any_monitor(c);
    let mut last_progress_emit = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let mut processed = 0;
    let mut space_paused = false;
    for (i, op) in ops.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) || pause.is_some_and(|p| p.load(Ordering::Relaxed)) {
            break;
        }
        let space_problem = match root_cache.check_space(op) {
            Ok(true) => None,
            Ok(false) => Some("目标磁盘空间不足，任务暂停；释放空间后继续".to_string()),
            Err(error) => Some(format!("目标空间预检失败，任务暂停：{error}")),
        };
        if let Some(error) = space_problem {
            space_paused = true;
            sql(c.execute(
                "UPDATE operations SET error=?1 WHERE id=?2",
                params![error, op.id],
            ))?;
            break;
        }
        let display_name = Path::new(&op.source)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&op.source)
            .to_string();
        if i == 0 || op.size >= 1024 * 1024 || last_progress_emit.elapsed().as_millis() >= 60 {
            last_progress_emit = std::time::Instant::now();
            progress(Progress {
                batch_id: id.into(),
                done: i as u64,
                total: ops.len() as u64,
                state: "executing".into(),
                current_file: display_name.clone(),
                phase: String::new(),
                file_bytes_done: 0,
                file_bytes_total: op.size,
                cancelling: cancel.load(Ordering::Relaxed),
                pausing: pause.is_some_and(|p| p.load(Ordering::Relaxed)),
            });
        }
        let result = (|| {
            let _backup_guard = if let Some(backup) = &op.backup_id {
                let (state, payload): (String, Option<String>) = sql(c.query_row(
                    "SELECT state,receipt FROM operations WHERE id=?1 AND batch_id=?2",
                    params![backup, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ))?;
                if state != "done" {
                    return Err("原目标未成功备份，拒绝替换".into());
                }
                let receipt: Receipt = decode(&payload.ok_or("缺少备份日志")?)?;
                let root = secure::pin_root(Path::new(&receipt.target_root))?;
                if root.fingerprint.id != receipt.target_root_identity {
                    return Err("备份目录身份已变化".into());
                }
                let (parent, mut file) = secure::lock_file(&root, &receipt.target, false)?;
                if file.fingerprint != receipt.target_fingerprint
                    || !secure::verify_receipt_hash(&mut file.file, &receipt.hash)?
                {
                    return Err("备份文件已被修改，拒绝替换".into());
                }
                Some((root, parent, file))
            } else {
                None
            };
            let (source, target) = root_cache.get_pair(op)?;
            let mut expected = op.fingerprint.clone().ok_or("缺少文件指纹")?;
            if let Some(previous) = &op.depends_on {
                let (state, payload): (String, Option<String>) = sql(c.query_row(
                    "SELECT state,receipt FROM operations WHERE id=?1 AND batch_id=?2",
                    params![previous, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ))?;
                if state != "done" {
                    return Err("前一步未完成，已停止该文件的后续动作".into());
                }
                let receipt: Receipt = decode(&payload.ok_or("前一步缺少执行记录")?)?;
                expected = receipt.target_fingerprint;
            }
            if op.directory {
                if op.action == Action::Copy || op.backup_id.is_some() {
                    return Err("整目录操作仅支持移动或重命名".into());
                }
                secure::move_directory_same_volume(
                    source,
                    target,
                    &op.source,
                    &op.target,
                    &expected,
                    |receipt| write_receipt(c, &op.id, receipt, false),
                )?;
                return Ok::<(), String>(());
            }
            // Hold a verified original open until the isolated copy finishes.
            let retained = isolation_proof
                .as_ref()
                .map(|proof| proof.lock_retained(source, &op.source))
                .transpose()?;
            let expected_hash = retained.as_ref().map(|(hash, _, _)| hash.as_str());
            secure::transfer_controlled(
                secure::Transfer {
                    source_root: source,
                    target_root: target,
                    source: &op.source,
                    target: &op.target,
                    expected: &expected,
                    copy: op.action == Action::Copy,
                },
                expected_hash,
                Some(cancel),
                pause,
                |tp| {
                    if tp.bytes_total >= 1024 * 1024
                        || last_progress_emit.elapsed().as_millis() >= 60
                    {
                        last_progress_emit = std::time::Instant::now();
                        progress(Progress {
                            batch_id: id.into(),
                            done: i as u64,
                            total: ops.len() as u64,
                            state: "executing".into(),
                            current_file: display_name.clone(),
                            phase: tp.phase.into(),
                            file_bytes_done: tp.bytes_done,
                            file_bytes_total: tp.bytes_total,
                            cancelling: cancel.load(Ordering::Relaxed),
                            pausing: pause.is_some_and(|p| p.load(Ordering::Relaxed)),
                        });
                    }
                },
                |receipt| write_receipt(c, &op.id, receipt, false),
            )?;
            if has_monitors {
                let _ = crate::folder_monitor::record_executed_output(c, &target.path, &op.target);
            }
            Ok::<(), String>(())
        })();
        if result
            .as_ref()
            .err()
            .is_some_and(|e| e == secure::TRANSFER_INTERRUPTED)
        {
            let uncommitted: bool = sql(c.query_row(
                "SELECT receipt IS NULL FROM operations WHERE id=?1",
                [&op.id],
                |r| r.get(0),
            ))?;
            if uncommitted {
                // Cleanly aborted before commit: keep operation ready so pause/resume stays lossless.
                sql(c.execute(
                    "UPDATE operations SET state='ready',error=NULL WHERE id=?1",
                    [&op.id],
                ))?;
                break;
            }
        }
        if let Err(err) = result {
            sql(c.execute(
                "UPDATE operations SET state='failed',error=?1 WHERE id=?2",
                params![err, op.id],
            ))?;
        }
        processed += 1;
    }
    let state = if space_paused
        || (processed < ops.len() && pause.is_some_and(|p| p.load(Ordering::Relaxed)))
    {
        "paused"
    } else if cancel.load(Ordering::Relaxed) {
        "cancelled"
    } else {
        "completed"
    };
    sql(c.execute(
        "UPDATE batches SET status=?1 WHERE id=?2",
        params![state, id],
    ))?;
    progress(Progress {
        batch_id: id.into(),
        done: processed as u64,
        total: ops.len() as u64,
        state: state.into(),
        current_file: String::new(),
        phase: String::new(),
        file_bytes_done: 0,
        file_bytes_total: 0,
        cancelling: false,
        pausing: false,
    });
    page(
        c,
        id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}
fn receipt_state(receipt: &Receipt) -> Result<&'static str> {
    let a = secure::pin_root(Path::new(&receipt.source_root))?;
    let b = secure::pin_root(Path::new(&receipt.target_root))?;
    if a.fingerprint.id != receipt.source_root_identity
        || b.fingerprint.id != receipt.target_root_identity
    {
        return Err("任务目录身份已变化".into());
    }
    if receipt.hash == "dir" || receipt.hash.starts_with("dir:") {
        let (target_parent, dir) = secure::lock_directory(&b, &receipt.target, false)?;
        if dir.fingerprint.id != receipt.target_fingerprint.id {
            return Err("目标文件夹缺失或已被替换，请人工检查".into());
        }
        let target_rel = secure::normalize_relative(&receipt.target)?;
        let target_full = target_parent
            .path
            .join(target_rel.file_name().ok_or("目标文件夹名无效")?);
        secure::verify_directory_manifest(&target_full, &receipt.hash)?;
    } else {
        let (_p, mut file) = secure::lock_file(&b, &receipt.target, false)?;
        if file.fingerprint.id != receipt.target_fingerprint.id
            || file.fingerprint.size != receipt.target_fingerprint.size
            || (receipt.hash.starts_with("fast:")
                && file.fingerprint.modified_ns != receipt.target_fingerprint.modified_ns)
            || !secure::verify_receipt_hash(&mut file.file, &receipt.hash)?
        {
            return Err("目标文件缺失、被替换或内容已变化，请人工检查".into());
        }
    }
    let relative = secure::normalize_relative(&receipt.source)?;
    let parent = secure::pin_parent(&a, relative.parent().unwrap_or(Path::new("")), false)?;
    match std::fs::symlink_metadata(
        parent
            .path
            .join(relative.file_name().ok_or("源文件名无效")?),
    ) {
        Ok(_) => Ok("copied"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("done"),
        Err(e) => Err(e.to_string()),
    }
}
fn restore_predecessor_identity(c: &Connection, op: &Operation, fp: &Fingerprint) -> Result<()> {
    if let Some(previous) = &op.depends_on {
        let payload: Option<String> = sql(c.query_row(
            "SELECT receipt FROM operations WHERE id=?1",
            [previous],
            |r| r.get(0),
        ))?;
        if let Some(payload) = payload {
            let mut receipt: Receipt = decode(&payload)?;
            receipt.target_fingerprint = fp.clone();
            sql(c.execute(
                "UPDATE operations SET receipt=?1 WHERE id=?2",
                params![json(&receipt)?, previous],
            ))?;
        }
    }
    Ok(())
}
pub fn recover(c: &Connection, id: &str) -> Result<Page> {
    let mut q=sql(c.prepare("SELECT id,receipt,undo_receipt,payload FROM operations WHERE batch_id=?1 AND state IN ('running','failed','undoing')"))?;
    let rows = sql(q.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
        ))
    }))?
    .collect::<rusqlite::Result<Vec<_>>>();
    for (op, receipt, undo_receipt, payload) in sql(rows)? {
        let operation: Operation = decode(&payload)?;
        if let Err(error) = current_roots(c, &operation) {
            sql(c.execute(
                "UPDATE operations SET error=?1 WHERE id=?2",
                params![error, op],
            ))?;
            continue;
        }
        if let Some(undo) = undo_receipt {
            let reverse: Receipt = decode(&undo)?;
            match receipt_state(&reverse) {
                Ok("done") => {
                    restore_predecessor_identity(c, &operation, &reverse.target_fingerprint)?;
                    sql(c.execute(
                        "UPDATE operations SET state='undone',error=NULL WHERE id=?1",
                        [op],
                    ))?;
                }
                _ => {
                    // If the reverse move never landed at reverse.target and the original target file
                    // is still intact with a valid original receipt, safely roll back the wedged
                    // 'undoing' marker so the user can retry undo instead of getting permanently stuck.
                    let reverse_absent = Path::new(&reverse.target_root)
                        .join(&reverse.target)
                        .try_exists()
                        .map(|exists| !exists)
                        .unwrap_or(false);
                    let recovered_pre_undo =
                        if matches!(reverse.stage.as_str(), "renaming" | "publishing")
                            && reverse_absent
                        {
                            receipt
                                .as_deref()
                                .and_then(|r| decode::<Receipt>(r).ok())
                                .and_then(|orig| receipt_state(&orig).ok())
                                .filter(|st| matches!(*st, "done" | "copied"))
                        } else {
                            None
                        };
                    if let Some(orig_state) = recovered_pre_undo {
                        sql(c.execute(
                            "UPDATE operations SET state=?1,undo_receipt=NULL,error=NULL WHERE id=?2",
                            params![orig_state, op],
                        ))?;
                    } else {
                        sql(c.execute("UPDATE operations SET error='撤销未完成，需人工核对，禁止自动重试' WHERE id=?1",[op]))?;
                    }
                }
            }
        } else if let Some(receipt) = receipt {
            match receipt_state(&decode::<Receipt>(&receipt)?) {
                Ok(state) => {
                    sql(c.execute(
                        "UPDATE operations SET state=?1,error=NULL WHERE id=?2",
                        params![state, op],
                    ))?;
                }
                Err(error) => {
                    sql(c.execute(
                        "UPDATE operations SET error=?1 WHERE id=?2",
                        params![error, op],
                    ))?;
                }
            }
        }
    }
    page(
        c,
        id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}
#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UndoSourceIssue {
    pub root_id: String,
    pub role: String,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub can_recreate: bool,
    pub can_accept_replaced: bool,
    pub item_count: usize,
}
#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UndoPreflight {
    pub ready: bool,
    pub total_items: usize,
    pub issues: Vec<UndoSourceIssue>,
}
/// Read-only pre-check before opening the undo confirmation dialog.
/// Detects missing, recreated, read-only, or revoked source and target root folders
/// so the UI can show clear, accurate guidance before starting undo.
pub fn undo_preflight(c: &Connection, id: &str) -> Result<UndoPreflight> {
    let all_roots: HashMap<String, Root> =
        roots(c)?.into_iter().map(|r| (r.id.clone(), r)).collect();
    let mut q = sql(c.prepare(
        "SELECT payload FROM operations WHERE batch_id=?1 AND state IN ('done','copied')",
    ))?;
    let rows = sql(q.query_map([id], |r| r.get::<_, String>(0)))?;
    // Track per root_id: (expected_identity, item_count, need_write, is_source, is_target)
    let mut by_root: BTreeMap<String, (String, usize, bool, bool, bool)> = BTreeMap::new();
    let mut total_items = 0usize;
    for row in rows {
        let op: Operation = decode(&sql(row)?)?;
        total_items += 1;
        if op.source_root_id == op.target_root_id {
            let entry = by_root
                .entry(op.source_root_id.clone())
                .or_insert_with(|| (op.source_identity.clone(), 0, false, false, false));
            entry.1 += 1;
            entry.2 = true;
            entry.3 = true;
            entry.4 = true;
        } else {
            let src_entry = by_root
                .entry(op.source_root_id.clone())
                .or_insert_with(|| (op.source_identity.clone(), 0, false, false, false));
            src_entry.1 += 1;
            if op.action != Action::Copy {
                src_entry.2 = true;
            }
            src_entry.3 = true;

            let dst_entry = by_root
                .entry(op.target_root_id.clone())
                .or_insert_with(|| (op.target_identity.clone(), 0, false, false, false));
            dst_entry.1 += 1;
            dst_entry.2 = true;
            dst_entry.4 = true;
        }
    }
    let mut issues = Vec::new();
    for (root_id, (expected_identity, item_count, need_write, is_source, is_target)) in by_root {
        let role = match (is_source, is_target) {
            (true, true) => "both",
            (true, false) => "source",
            _ => "target",
        };
        let source_only = role == "source";
        let Some(root) = all_roots.get(&root_id) else {
            issues.push(UndoSourceIssue {
                root_id,
                role: role.into(),
                name: "已移除目录".into(),
                path: String::new(),
                kind: "revoked".into(),
                can_recreate: false,
                can_accept_replaced: false,
                item_count,
            });
            continue;
        };
        if need_write && root.access != "readWrite" {
            issues.push(UndoSourceIssue {
                root_id,
                role: role.into(),
                name: root.name.clone(),
                path: root.path.clone(),
                kind: "readonly".into(),
                can_recreate: false,
                can_accept_replaced: false,
                item_count,
            });
            continue;
        }
        let p = Path::new(&root.path);
        match std::fs::symlink_metadata(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let parent_ok = source_only
                    && p.parent()
                        .and_then(|parent| core::authorized(parent).ok())
                        .is_some();
                issues.push(UndoSourceIssue {
                    root_id,
                    role: role.into(),
                    name: root.name.clone(),
                    path: root.path.clone(),
                    kind: "missing".into(),
                    can_recreate: parent_ok && (!need_write || root.access == "readWrite"),
                    can_accept_replaced: false,
                    item_count,
                });
            }
            Err(_) => {
                issues.push(UndoSourceIssue {
                    root_id,
                    role: role.into(),
                    name: root.name.clone(),
                    path: root.path.clone(),
                    kind: "missing".into(),
                    can_recreate: false,
                    can_accept_replaced: false,
                    item_count,
                });
            }
            Ok(_) => match secure::pin_root(p) {
                Ok(guard) => {
                    if guard.fingerprint.id != expected_identity {
                        issues.push(UndoSourceIssue {
                            root_id,
                            role: role.into(),
                            name: root.name.clone(),
                            path: root.path.clone(),
                            kind: "replaced".into(),
                            can_recreate: false,
                            can_accept_replaced: source_only
                                && (!need_write || root.access == "readWrite"),
                            item_count,
                        });
                    }
                }
                Err(_) => {
                    issues.push(UndoSourceIssue {
                        root_id,
                        role: role.into(),
                        name: root.name.clone(),
                        path: root.path.clone(),
                        kind: "revoked".into(),
                        can_recreate: false,
                        can_accept_replaced: false,
                        item_count,
                    });
                }
            },
        }
    }
    Ok(UndoPreflight {
        ready: issues.is_empty(),
        total_items,
        issues,
    })
}
pub fn undo(
    c: &mut Connection,
    id: &str,
    token: &str,
    confirmed: bool,
    progress: impl FnMut(Progress),
) -> Result<Page> {
    undo_controlled(c, id, token, confirmed, false, None, progress)
}
pub fn undo_with_options(
    c: &mut Connection,
    id: &str,
    token: &str,
    confirmed: bool,
    allow_recreate_or_replaced: bool,
    progress: impl FnMut(Progress),
) -> Result<Page> {
    undo_controlled(
        c,
        id,
        token,
        confirmed,
        allow_recreate_or_replaced,
        None,
        progress,
    )
}
pub fn undo_controlled(
    c: &mut Connection,
    id: &str,
    token: &str,
    confirmed: bool,
    allow_recreate_or_replaced: bool,
    cancel: Option<&AtomicBool>,
    mut progress: impl FnMut(Progress),
) -> Result<Page> {
    let b = batch(c, id)?;
    if !confirmed
        || b.token != token
        || ![
            "completed",
            "cancelled",
            "paused",
            "interrupted",
            "partialUndo",
        ]
        .contains(&b.status.as_str())
    {
        return Err("请先查看历史并明确确认撤销".into());
    }
    recover(c, id)?;
    let mut q=sql(c.prepare("SELECT id,payload,receipt,state FROM operations WHERE batch_id=?1 AND state IN ('done','copied') ORDER BY position DESC"))?;
    let rows = sql(q.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    }))?
    .collect::<rusqlite::Result<Vec<_>>>();
    let rows = sql(rows)?;
    drop(q);
    sql(c.execute("UPDATE batches SET status='undoing' WHERE id=?1", [id]))?;
    let mut root_cache = RootGuardCache::load(c)?;
    let has_monitors = crate::folder_monitor::has_any_monitor(c);
    let mut last_progress_emit = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let mut failed = false;
    let mut cancelled = false;
    let mut processed = 0usize;
    for (i, (op_id, payload, old_receipt, state)) in rows.iter().enumerate() {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            cancelled = true;
            break;
        }
        let op: Operation = decode(payload)?;
        let display_name = Path::new(&op.target)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&op.target)
            .to_string();
        if i == 0 || op.size >= 1024 * 1024 || last_progress_emit.elapsed().as_millis() >= 60 {
            last_progress_emit = std::time::Instant::now();
            progress(Progress {
                batch_id: id.into(),
                done: i as u64,
                total: rows.len() as u64,
                state: "undoing".into(),
                current_file: display_name.clone(),
                phase: String::new(),
                file_bytes_done: 0,
                file_bytes_total: op.size,
                cancelling: cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)),
                pausing: false,
            });
        }
        let receipt: Receipt = if op.chain_id.is_some() {
            let current_receipt: String = sql(c.query_row(
                "SELECT receipt FROM operations WHERE id=?1",
                [op_id],
                |r| r.get(0),
            ))?;
            decode(&current_receipt)?
        } else {
            decode(old_receipt)?
        };
        let result = (|| {
            let (source, target) = root_cache.get_undo_pair(&op, allow_recreate_or_replaced)?;
            if op.directory || receipt.hash == "dir" || receipt.hash.starts_with("dir:") {
                let (target_parent, dir) = secure::lock_directory(target, &op.target, false)?;
                if dir.fingerprint.id != receipt.target_fingerprint.id {
                    return Err("目标文件夹身份已变化，拒绝撤销".into());
                }
                let target_rel = secure::normalize_relative(&op.target)?;
                let target_full = target_parent
                    .path
                    .join(target_rel.file_name().ok_or("目标文件夹名无效")?);
                secure::verify_directory_manifest(&target_full, &receipt.hash)?;
                let verified_fp = dir.fingerprint.clone();
                drop(dir);
                drop(target_parent);
                let reverse_receipt = secure::move_directory_same_volume(
                    target,
                    source,
                    &op.target,
                    &op.source,
                    &verified_fp,
                    |reverse| write_receipt(c, op_id, reverse, true),
                )?;
                restore_predecessor_identity(c, &op, &reverse_receipt.target_fingerprint)?;
                return Ok::<(), String>(());
            }
            let (_parent, mut file) = secure::lock_file(target, &op.target, true)?;
            if file.fingerprint.id != receipt.target_fingerprint.id
                || file.fingerprint.size != receipt.target_fingerprint.size
                || (receipt.hash.starts_with("fast:")
                    && file.fingerprint.modified_ns != receipt.target_fingerprint.modified_ns)
                || !secure::verify_receipt_hash(&mut file.file, &receipt.hash)?
            {
                return Err("目标内容或身份已变化，拒绝撤销".into());
            }
            if op.action == Action::Copy || state == "copied" {
                if state == "copied" && op.action != Action::Copy {
                    let (_src_parent, mut src_file) = secure::lock_file(source, &op.source, false)
                        .map_err(|_| {
                            "跨卷中断记录的源文件已不存在或不可访问，拒绝删除目标副本以防数据丢失"
                        })?;
                    if !secure::verify_receipt_hash(&mut src_file.file, &receipt.hash)? {
                        return Err(
                            "跨卷中断记录的源文件内容已变化，拒绝删除目标副本以防数据丢失".into(),
                        );
                    }
                }
                sql(c.execute("UPDATE operations SET state='undoing' WHERE id=?1", [op_id]))?;
                secure::delete_handle(&file.file)?;
                drop(file);
            } else {
                let verified_fp = file.fingerprint.clone();
                if has_monitors {
                    crate::folder_monitor::reserve_restored(
                        c,
                        &source.path,
                        &op.source,
                        &verified_fp,
                    )?;
                }
                drop(file);
                let reverse_receipt = secure::transfer_controlled(
                    secure::Transfer {
                        source_root: target,
                        target_root: source,
                        source: &op.target,
                        target: &op.source,
                        expected: &verified_fp,
                        copy: false,
                    },
                    None,
                    cancel,
                    None,
                    |tp| {
                        if tp.bytes_total >= 1024 * 1024
                            || last_progress_emit.elapsed().as_millis() >= 60
                        {
                            last_progress_emit = std::time::Instant::now();
                            progress(Progress {
                                batch_id: id.into(),
                                done: i as u64,
                                total: rows.len() as u64,
                                state: "undoing".into(),
                                current_file: display_name.clone(),
                                phase: tp.phase.into(),
                                file_bytes_done: tp.bytes_done,
                                file_bytes_total: tp.bytes_total,
                                cancelling: cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)),
                                pausing: false,
                            });
                        }
                    },
                    |reverse| write_receipt(c, op_id, reverse, true),
                )?;
                restore_predecessor_identity(c, &op, &reverse_receipt.target_fingerprint)?;
            }
            Ok::<(), String>(())
        })();
        if result
            .as_ref()
            .err()
            .is_some_and(|e| e == secure::TRANSFER_INTERRUPTED)
        {
            let uncommitted: bool = sql(c.query_row(
                "SELECT undo_receipt IS NULL FROM operations WHERE id=?1",
                [op_id],
                |r| r.get(0),
            ))?;
            if uncommitted {
                sql(c.execute(
                    "UPDATE operations SET state=?1,error=NULL WHERE id=?2",
                    params![state, op_id],
                ))?;
            }
            cancelled = true;
            break;
        }
        processed += 1;
        if result.is_err() {
            failed = true;
            sql(c.execute(
                "UPDATE operations SET error=?1 WHERE id=?2",
                params![result.err(), op_id],
            ))?;
        } else {
            sql(c.execute(
                "UPDATE operations SET state='undone',error=NULL WHERE id=?1",
                [op_id],
            ))?;
        }
    }
    let final_status = if failed || cancelled {
        "partialUndo"
    } else {
        "undone"
    };
    progress(Progress {
        batch_id: id.into(),
        done: processed as u64,
        total: rows.len() as u64,
        state: final_status.into(),
        current_file: String::new(),
        phase: String::new(),
        file_bytes_done: 0,
        file_bytes_total: 0,
        cancelling: cancelled,
        pausing: false,
    });
    sql(c.execute(
        "UPDATE batches SET status=?1 WHERE id=?2",
        params![final_status, id],
    ))?;
    page(
        c,
        id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}

pub fn resume_ids(c: &Connection, id: &str) -> Result<Vec<String>> {
    if batch(c, id)?.status != "paused" {
        return Err("任务不处于暂停状态".into());
    }
    let payload: String = sql(c.query_row(
        "SELECT json_extract(payload,'$.selected') FROM batches WHERE id=?1",
        [id],
        |r| r.get(0),
    ))?;
    let ids: Vec<String> = decode(&payload)?;
    ids.into_iter()
        .filter_map(|id| {
            match c.query_row("SELECT state FROM operations WHERE id=?1", [&id], |r| {
                r.get::<_, String>(0)
            }) {
                Ok(s) if s == "ready" => Some(Ok(id)),
                Ok(_) => None,
                Err(e) => Some(Err(e.to_string())),
            }
        })
        .collect()
}
pub fn retry_preview(c: &mut Connection, id: &str, cancel: &AtomicBool) -> Result<Page> {
    let b = batch(c, id)?;
    if !["completed", "cancelled", "paused", "partialUndo"].contains(&b.status.as_str()) {
        return Err("当前状态不能重试".into());
    }
    let child: bool = sql(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM batches WHERE json_extract(payload,'$.retryOf')=?1 AND status NOT IN ('discarded','superseded'))",
        [id], |r| r.get(0),
    ))?;
    if child {
        return Err("该批次已有重试记录，请从最新记录继续，避免重复执行".into());
    }
    // Reconcile journaled mutations first; never replay ambiguous file operations.
    recover(c, id)?;
    let selected: Option<String> = sql(c.query_row(
        "SELECT json_extract(payload,'$.selected') FROM batches WHERE id=?1",
        [id],
        |r| r.get(0),
    ))?;
    let selected: Vec<String> = selected
        .map(|v| decode(&v))
        .transpose()?
        .unwrap_or_default();
    let ambiguous: bool = sql(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM operations WHERE batch_id=?1 AND state IN ('running','failed','undoing') AND (receipt IS NOT NULL OR undo_receipt IS NOT NULL))",
        [id], |r| r.get(0),
    ))?;
    if ambiguous {
        return Err("部分操作可能已写入文件，请先核对历史和执行记录，禁止直接重试".into());
    }
    let mut q = sql(c.prepare(
        "SELECT payload FROM operations WHERE batch_id=?1 AND state IN ('failed','ready') AND receipt IS NULL AND undo_receipt IS NULL",
    ))?;
    let rows = sql(q.query_map([id], |r| r.get::<_, String>(0)))?;
    let mut ops = rows
        .map(|v| decode::<Operation>(&sql(v)?))
        .collect::<Result<Vec<_>>>()?;
    drop(q);
    ops.retain(|o| selected.contains(&o.id));
    if ops.is_empty() {
        return Err("没有失败或未执行的文件".into());
    }
    if ops.iter().any(|o| o.chain_id.is_some()) {
        return Err("动作链或覆盖备份请先撤销已成功步骤，再重新扫描，避免重复执行".into());
    }
    let root = roots(c)?
        .into_iter()
        .find(|r| r.id == b.root_id)
        .ok_or("来源目录已撤销")?;
    let paths = ops
        .iter()
        .map(|o| Path::new(&root.path).join(&o.original_source))
        .collect::<Vec<_>>();
    let scan = core::scan_selected(Path::new(&root.path), root.id, &paths, cancel)?;
    let custom: Option<String> = sql(c.query_row(
        "SELECT (SELECT rules FROM preview_sources WHERE batch_id=?1)",
        [id],
        |r| r.get(0),
    ))?;
    let custom = custom.map(|p| decode::<Vec<Rule>>(&p)).transpose()?;
    if custom
        .as_ref()
        .is_some_and(|rules| rules.iter().any(|r| r.id == "duplicate-isolation"))
    {
        return Err("重复文件隔离重试需重新检测内容并选择副本".into());
    }
    crate::freshness::complete(&scan)?;
    crate::freshness::store(c, &scan, false)?;
    create_custom_preview_with_metadata(
        c,
        &scan,
        &b.profile_id,
        custom,
        serde_json::json!({"retryOf": id, "oneOff": b.one_off}),
    )
}

#[allow(dead_code)]
fn space_available(c: &Connection, op: &Operation) -> Result<bool> {
    if op.action != Action::Copy
        && op.source_identity.split(':').next() == op.target_identity.split(':').next()
    {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let root = roots(c)?
            .into_iter()
            .find(|r| r.id == op.target_root_id)
            .ok_or("目标未授权")?;
        let root = core::authorized(Path::new(&root.path))?;
        let wide: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut available = 0u64;
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err("无法读取目标磁盘可用空间，本次未执行".into());
        }
        Ok(available >= op.size)
    }
    #[cfg(not(windows))]
    {
        let _ = c;
        Ok(true)
    }
}

#[cfg(all(test, windows))]
mod tests;
