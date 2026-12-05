use super::{BusyGuard, State};
use fileflow::{core, organizer};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{sync::atomic::Ordering, time::Duration};
use tauri::{Emitter, Manager};
pub(super) fn configuration_changed(app: &tauri::AppHandle) {
    let _ = app.emit("fileflow:configuration-changed", ());
}
pub(super) fn open_db(app: &tauri::AppHandle) -> Result<Connection, String> {
    let path = super::data_directory(app)?.join("fileflow.db");
    let c = Connection::open(path).map_err(|e| e.to_string())?;
    c.busy_timeout(Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    c.execute_batch("PRAGMA foreign_keys=ON;PRAGMA synchronous=FULL;")
        .map_err(|e| e.to_string())?;
    Ok(c)
}
fn snapshot(c: &Connection, root_id: &str) -> Result<core::Scan, String> {
    let payload: String = c
        .query_row(
            "SELECT payload FROM scans WHERE root_id=?1 ORDER BY timestamp DESC,rowid DESC LIMIT 1",
            [root_id],
            |r| r.get(0),
        )
        .map_err(|_| "请先完成目录扫描")?;
    serde_json::from_str(&payload).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn preview_ready_ids(id: String, s: tauri::State<State>) -> Result<Vec<String>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let b = organizer::batch(&c, &id)?;
    if b.status != "preview" {
        return Err("该任务不再是待确认预览".into());
    }
    let mut q=c.prepare("SELECT id,payload FROM operations WHERE batch_id=?1 AND state='ready' ORDER BY position LIMIT 10012").map_err(|e|e.to_string())?;
    let rows = q
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for row in rows {
        let (id, payload) = row.map_err(|e| e.to_string())?;
        let op: organizer::Operation = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        let key = op.chain_id.unwrap_or(id.clone());
        if groups.last().is_some_and(|g| g.0 == key) {
            groups.last_mut().unwrap().1.push(id);
        } else {
            groups.push((key, vec![id]));
        }
    }
    let mut selected = vec![];
    for (_, group) in groups {
        if selected.len() + group.len() > 10000 {
            break;
        }
        selected.extend(group);
    }
    Ok(selected)
}
#[tauri::command]
pub fn root_permissions(
    id: String,
    access: String,
    confirmed: bool,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<Vec<organizer::Root>, String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束正在执行的任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let item = fileflow::authorization::overview(&c)?
        .into_iter()
        .find(|r| r.root.id == id)
        .ok_or("目录未授权")?;
    let roots = fileflow::authorization::change(
        &mut c,
        &[fileflow::authorization::Selection {
            id,
            token: item.token,
        }],
        &access,
        confirmed,
    )?;
    configuration_changed(&app);
    Ok(roots)
}
#[tauri::command]
pub fn profiles_list(s: tauri::State<State>) -> Result<Vec<organizer::Profile>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    organizer::profiles(&c)
}
#[tauri::command]
pub fn profile_save(
    profile: organizer::Profile,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    organizer::save_profile(&c, &profile)?;
    configuration_changed(&app);
    Ok(())
}
#[tauri::command]
pub fn profile_delete(
    id: String,
    confirmed: Option<bool>,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::profiles::delete(&mut c, &id, confirmed.unwrap_or(false))?;
    configuration_changed(&app);
    Ok(())
}
#[tauri::command]
pub fn profile_duplicate(
    id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let id = fileflow::profiles::duplicate(&mut c, &id)?;
    configuration_changed(&app);
    Ok(id)
}
#[tauri::command]
pub fn profile_backup(id: String, s: tauri::State<State>) -> Result<String, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::profiles::backup(&c, &id)
}
#[tauri::command]
pub fn profile_backups(s: tauri::State<State>) -> Result<Vec<fileflow::profiles::Backup>, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::profiles::backups(&c)
}
#[tauri::command]
pub fn profile_restore(
    id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let id = fileflow::profiles::restore(&mut c, &id)?;
    configuration_changed(&app);
    Ok(id)
}
#[tauri::command]
pub fn profile_templates() -> Vec<fileflow::profiles::Template> {
    fileflow::profiles::templates()
}
#[tauri::command]
pub fn profile_from_template(
    id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let id = fileflow::profiles::from_template(&mut c, &id)?;
    configuration_changed(&app);
    Ok(id)
}
#[tauri::command]
pub async fn preview_create(
    root_id: String,
    profile_id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = open_db(&app)?;
        let scan = snapshot(&c, &root_id)?;
        organizer::create_preview(&mut c, &scan, &profile_id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_page(
    id: String,
    offset: u64,
    filter: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        let size = fileflow::settings::get(&c)?.values.preview_page_size;
        organizer::page(&c, &id, offset, size, &filter)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTest {
    pub matched: u64,
    pub total: u64,
    pub offset: u64,
    pub rows: Vec<TestRow>,
}
#[derive(Serialize)]
pub struct TestRow {
    pub operation: organizer::Operation,
    pub explanation: fileflow::advanced::Explanation,
}
#[tauri::command]
pub async fn rule_test(
    root_id: String,
    mut rule: core::Rule,
    offset: Option<u64>,
    filter: Option<String>,
    app: tauri::AppHandle,
) -> Result<RuleTest, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        organizer::validate_rule_scope(&c, &rule)?;
        let mut profile = organizer::profiles(&c)?
            .into_iter()
            .find(|p| p.id == rule.settings.profile_id)
            .ok_or("方案不存在")?;
        let scan = snapshot(&c, &root_id)?;
        rule.enabled = true;
        profile.enabled = true;
        let ops = organizer::build_operations(&c, &scan, &profile, Some(vec![rule.clone()]))?;
        let matched = ops
            .iter()
            .filter(|o| o.state != "unmatched")
            .map(|o| o.chain_id.clone().unwrap_or(o.id.clone()))
            .collect::<std::collections::HashSet<_>>()
            .len() as u64;
        let filter = filter.unwrap_or("all".into());
        let offset = offset.unwrap_or(0);
        let entries = scan
            .entries
            .iter()
            .map(|e| (&e.path, e))
            .collect::<std::collections::HashMap<_, _>>();
        let filtered = ops
            .into_iter()
            .filter(|o| {
                filter == "all"
                    || (filter == "matched" && o.state != "unmatched")
                    || (filter == "unmatched" && o.state == "unmatched")
            })
            .collect::<Vec<_>>();
        let total = filtered.len() as u64;
        let rows = filtered
            .into_iter()
            .skip(offset as usize)
            .take(100)
            .map(|mut op| {
                if op.state == "unmatched" {
                    op.reasons
                        .push("条件不满足，或不在方案/规则的来源范围内".into());
                }
                let explanation = fileflow::advanced::explain(
                    &rule.condition,
                    entries[if op.original_source.is_empty() {
                        &op.source
                    } else {
                        &op.original_source
                    }],
                );
                TestRow {
                    operation: op,
                    explanation,
                }
            })
            .collect();
        Ok(RuleTest {
            matched,
            total,
            offset,
            rows,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn plan_execute(
    id: String,
    token: String,
    selected: Vec<String>,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    if !confirmed {
        return Err("请先明确确认本次文件操作".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("已有任务进行中".into());
    }
    s.cancel.store(false, Ordering::SeqCst);
    s.pause.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        let mut c = open_db(&app)?;
        organizer::execute_controlled(
            &mut c,
            &id,
            &token,
            &selected,
            &s.cancel,
            Some(&s.pause),
            |p| {
                if let Ok(mut current) = s.operation_progress.lock() {
                    *current = Some(p);
                }
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn operation_progress(s: tauri::State<State>) -> Option<organizer::Progress> {
    s.operation_progress.lock().ok()?.clone()
}
#[tauri::command]
pub fn operation_cancel(s: tauri::State<State>) {
    s.cancel.store(true, Ordering::SeqCst);
}
#[tauri::command]
pub async fn history_list(
    query: Option<fileflow::history_query::Query>,
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        if let Some(q) = query {
            serde_json::to_value(fileflow::history_query::page(&c, &q, false)?)
                .map_err(|e| e.to_string())
        } else {
            serde_json::to_value(organizer::history(&c)?).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_list(
    query: Option<fileflow::history_query::Query>,
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        if let Some(q) = query {
            serde_json::to_value(fileflow::history_query::previews(&c, &q)?)
                .map_err(|e| e.to_string())
        } else {
            serde_json::to_value(organizer::pending_previews(&c)?).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_resume(id: String, app: tauri::AppHandle) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        organizer::resume_preview(&mut open_db(&app)?, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_regenerate(
    id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        organizer::regenerate_preview(&mut open_db(&app)?, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn preview_discard(id: String, s: tauri::State<State>) -> Result<(), String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    organizer::discard_preview(&c, &id)
}
#[tauri::command]
pub async fn batch_recover(id: String, app: tauri::AppHandle) -> Result<organizer::Page, String> {
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        organizer::recover(&open_db(&app)?, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn batch_undo(
    id: String,
    token: String,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    if !confirmed {
        return Err("请明确确认撤销".into());
    }
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("已有任务进行中".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        organizer::undo(&mut open_db(&app)?, &id, &token, confirmed, |p| {
            if let Ok(mut current) = s.operation_progress.lock() {
                *current = Some(p);
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn rule_duplicate(
    id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let mut rule = organizer::load_rules(&c)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("规则不存在")?;
    rule.id = uuid::Uuid::new_v4().to_string();
    rule.name = format!("{}（副本）", rule.name);
    rule.enabled = false;
    c.execute(
        "INSERT INTO rules VALUES(?1,?2)",
        params![
            rule.id,
            serde_json::to_string(&rule).map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    configuration_changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn rules_export(profile_id: String, app: tauri::AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = fileflow::rule_package::export(&open_db(&app)?, &profile_id)?;
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("FileFlow-rules.json")
            .add_filter("规则方案", &["json"])
            .save_file()
        else {
            return Ok(false);
        };
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn rules_import(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use std::io::Read;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("规则方案", &["json"])
            .pick_file()
        else {
            return Ok(None);
        };
        let mut bytes = vec![];
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(2 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let id = fileflow::rule_package::import(&mut open_db(&app)?, &bytes)?;
        configuration_changed(&app);
        Ok(Some(id))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub build_timestamp: String,
    pub executable: String,
    pub data_directory: String,
    pub upgrade_mode: String,
}
#[tauri::command]
pub fn app_info(app: tauri::AppHandle) -> Result<AppInfo, String> {
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        build_timestamp: env!("FILEFLOW_BUILD_TIMESTAMP").into(),
        executable: std::env::current_exe()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into(),
        data_directory: super::data_directory(&app)?.to_string_lossy().into(),
        upgrade_mode: "关闭软件后替换发布包中的 FileFlow.exe；配置和历史保存在独立数据目录".into(),
    })
}

#[tauri::command]
pub fn attention_summary(s: tauri::State<State>) -> Result<fileflow::attention::Summary, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::attention::summary(&c)
}
#[tauri::command]
pub fn attention_review_state(
    id: String,
    s: tauri::State<State>,
) -> Result<fileflow::attention::Review, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::attention::review_state(&c, &id)
}
#[tauri::command]
pub fn attention_review(
    id: String,
    revision: u64,
    reviewed: bool,
    confirmed: bool,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前文件操作".into());
    }
    let _guard = BusyGuard(&s.busy);
    let c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::attention::review(&c, &id, revision, reviewed, confirmed)?;
    let _ = app.emit("fileflow:queue-updated", ());
    Ok(())
}

#[tauri::command]
pub fn operation_pause(s: tauri::State<State>) {
    s.pause.store(true, Ordering::SeqCst);
}
#[tauri::command]
pub async fn plan_resume(
    id: String,
    token: String,
    confirmed: bool,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    let selected = organizer::resume_ids(&open_db(&app)?, &id)?;
    plan_execute(id, token, selected, confirmed, app).await
}
#[tauri::command]
pub async fn batch_retry(id: String, app: tauri::AppHandle) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中".into());
        }
        let _guard = BusyGuard(&s.busy);
        s.cancel.store(false, Ordering::SeqCst);
        organizer::retry_preview(&mut open_db(&app)?, &id, &s.cancel)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn exception_list(
    query: Option<fileflow::history_query::Query>,
    s: tauri::State<State>,
) -> Result<serde_json::Value, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    let legacy = query.is_none();
    let q = query.unwrap_or_default();
    let page = fileflow::history_query::page(&c, &q, true)?;
    (if legacy {
        serde_json::to_value(page.items)
    } else {
        serde_json::to_value(page)
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn profile_backups_page(
    offset: u64,
    s: tauri::State<State>,
) -> Result<fileflow::profiles::BackupPage, String> {
    fileflow::profiles::backups_page(&*s.db.lock().map_err(|e| e.to_string())?, offset)
}

#[tauri::command]
pub fn rule_template_preview(rule: core::Rule) -> Result<Vec<String>, String> {
    fileflow::rules::sample_paths(&rule)
}
