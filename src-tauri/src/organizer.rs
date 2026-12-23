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
    sql(c.execute(
        "UPDATE batches SET status='interrupted' WHERE status IN ('executing','undoing')",
        [],
    ))?;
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
                if core::special(&m) {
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
    let mut used = HashSet::new();
    let mut target_guards = HashMap::new();
    let mut sequence = 0;
    for e in &entries {
        let matching = selected
            .iter()
            .zip(&matchers)
            .filter(|(_, matcher)| matcher.matches(e))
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
        };
        if let Some(rule) = matching.first() {
            sequence += 1;
            if !rule.settings.actions.is_empty() || rule.settings.action == Action::Recycle {
                let chain = crate::action_chain::plan(c, scan, e, profile, rule, sequence)?;
                if out.len() + chain.len() > 100000 {
                    return Err("预览动作超过100000步，请选择更小的目录".into());
                }
                out.extend(chain);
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
                    let (_parent, source_file) = match secure::lock_file(&source_guard, &e.path, false) {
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
                if path_key(&source_guard.fingerprint.id, &normalized_source)
                    == path_key(&target_guard.fingerprint.id, &relative)
                {
                    op.state = "skipped".into();
                    op.reasons.push("无需更改，源与目标相同".into());
                    op.target = relative.to_string_lossy().into();
                    return Ok(());
                }
                let exists = target_check(target_guard, &relative)?;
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
                            let candidate = parent.join(format!("{stem} ({n}){ext}"));
                            if !used.contains(&path_key(&target_guard.fingerprint.id, &candidate))
                                && !target_check(target_guard, &candidate)?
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
        prune_unexecuted_operations(&tx, old);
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
    const WHERE:&str=" FROM operations WHERE batch_id=?1 AND (?2='all' OR (?2='attention' AND state IN ('ready','conflict','blocked')) OR state=?2) AND (instr(lower(json_extract(payload,'$.source')),?3)>0 OR instr(lower(json_extract(payload,'$.target')),?3)>0 OR instr(lower(json_extract(payload,'$.rule')),?3)>0)";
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
        "DELETE FROM operations WHERE receipt IS NULL AND undo_receipt IS NULL AND state IN ('unmatched','ready','blocked','conflict') AND batch_id IN (SELECT id FROM batches WHERE status IN ('discarded','superseded'))",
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
    prune_unexecuted_operations(c, id);
    Ok(result)
}
fn write_receipt(c: &Connection, id: &str, receipt: &Receipt, undo: bool) -> Result<()> {
    let column = if undo { "undo_receipt" } else { "receipt" };
    sql(c.execute(
        &format!("UPDATE operations SET {column}=?1,state=?2 WHERE id=?3"),
        params![json(receipt)?, if undo { "undoing" } else { "running" }, id],
    ))?;
    Ok(())
}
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
    let mut ops = vec![];
    for item in selected {
        let payload: String = sql(c.query_row(
            "SELECT payload FROM operations WHERE id=?1 AND batch_id=?2 AND state='ready'",
            params![item, id],
            |r| r.get(0),
        ))
        .map_err(|_| "选择含非就绪操作")?;
        ops.push(decode::<Operation>(&payload)?);
    }
    let mut positions = HashMap::new();
    let mut q =
        sql(c.prepare("SELECT id,position,payload,state FROM operations WHERE batch_id=?1"))?;
    let rows = sql(q.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    }))?;
    let selected_chains = ops
        .iter()
        .filter_map(|op: &Operation| op.chain_id.clone())
        .collect::<HashSet<_>>();
    for row in rows {
        let (op_id, position, payload, state) = sql(row)?;
        positions.insert(op_id.clone(), position);
        let op: Operation = decode(&payload)?;
        if state == "ready"
            && op
                .chain_id
                .as_ref()
                .is_some_and(|chain| selected_chains.contains(chain))
            && !unique.contains(&op_id)
        {
            return Err("请完整选择同一文件的动作链；跨页时可使用选择全部就绪项".into());
        }
    }
    drop(q);
    ops.sort_by_key(|op: &Operation| positions[&op.id]);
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
    let mut processed = 0;
    let mut space_paused = false;
    for (i, op) in ops.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) || pause.is_some_and(|p| p.load(Ordering::Relaxed)) {
            break;
        }
        let space_problem = match space_available(c, op) {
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
        progress(Progress {
            batch_id: id.into(),
            done: i as u64,
            total: ops.len() as u64,
            state: "executing".into(),
        });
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
            let (source, target) = current_roots(c, op)?;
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
            // Hold a verified original open until the isolated copy finishes.
            let retained = isolation_proof
                .as_ref()
                .map(|proof| proof.lock_retained(&source, &op.source))
                .transpose()?;
            let expected_hash = retained.as_ref().map(|(hash, _, _)| hash.as_str());
            secure::transfer_verified(
                secure::Transfer {
                    source_root: &source,
                    target_root: &target,
                    source: &op.source,
                    target: &op.target,
                    expected: &expected,
                    copy: op.action == Action::Copy,
                },
                expected_hash,
                |receipt| write_receipt(c, &op.id, receipt, false),
            )?;
            Ok::<(), String>(())
        })();
        sql(c.execute(
            "UPDATE operations SET state=?1,error=?2 WHERE id=?3",
            params![
                if result.is_ok() { "done" } else { "failed" },
                result.err(),
                op.id
            ],
        ))?;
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
    let (_p, mut file) = secure::lock_file(&b, &receipt.target, false)?;
    if file.fingerprint.id != receipt.target_fingerprint.id
        || file.fingerprint.size != receipt.target_fingerprint.size
        || (receipt.hash.starts_with("fast:")
            && file.fingerprint.modified_ns != receipt.target_fingerprint.modified_ns)
        || !secure::verify_receipt_hash(&mut file.file, &receipt.hash)?
    {
        return Err("目标文件缺失、被替换或内容已变化，请人工检查".into());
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
                    sql(c.execute("UPDATE operations SET error='撤销未完成，需人工核对，禁止自动重试' WHERE id=?1",[op]))?;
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
pub fn undo(
    c: &mut Connection,
    id: &str,
    token: &str,
    confirmed: bool,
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
    let mut failed = false;
    for (i, (op_id, payload, _old_receipt, state)) in rows.iter().enumerate() {
        progress(Progress {
            batch_id: id.into(),
            done: i as u64,
            total: rows.len() as u64,
            state: "undoing".into(),
        });
        let op: Operation = decode(payload)?;
        let current_receipt: String = sql(c.query_row(
            "SELECT receipt FROM operations WHERE id=?1",
            [op_id],
            |r| r.get(0),
        ))?;
        let receipt: Receipt = decode(&current_receipt)?;
        let result = (|| {
            let (source, target) = current_roots(c, &op)?;
            let (_parent, mut file) = secure::lock_file(&target, &op.target, true)?;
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
                    let (_src_parent, mut src_file) = secure::lock_file(&source, &op.source, false)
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
                crate::folder_monitor::reserve_restored(
                    c,
                    &source.path,
                    &op.source,
                    &receipt.target_fingerprint,
                )?;
                drop(file);
                let reverse_receipt = secure::transfer(
                    secure::Transfer {
                        source_root: &target,
                        target_root: &source,
                        source: &op.target,
                        target: &op.source,
                        expected: &receipt.target_fingerprint,
                        copy: false,
                    },
                    |reverse| write_receipt(c, op_id, reverse, true),
                )?;
                restore_predecessor_identity(c, &op, &reverse_receipt.target_fingerprint)?;
            }
            Ok::<(), String>(())
        })();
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
    sql(c.execute(
        "UPDATE batches SET status=?1 WHERE id=?2",
        params![if failed { "partialUndo" } else { "undone" }, id],
    ))?;
    page(
        c,
        id,
        0,
        crate::settings::get(c)?.values.preview_page_size,
        "all",
    )
}

#[cfg(all(test, windows))]
mod tests {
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
