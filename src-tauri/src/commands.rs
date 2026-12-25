use super::{BusyGuard, Kind, State};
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
    c.execute_batch(
        "PRAGMA foreign_keys=ON;PRAGMA synchronous=NORMAL;PRAGMA cache_size=-16000;PRAGMA temp_store=MEMORY;PRAGMA journal_size_limit=16777216;",
    )
    .map_err(|e| e.to_string())?;
    Ok(c)
}
#[tauri::command]
pub fn rules_reorder(
    profile_id: String,
    items: Vec<fileflow::profiles::RuleOrderItem>,
    expected: Vec<fileflow::profiles::RuleOrderItem>,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前文件任务，再调整规则顺序".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    fileflow::profiles::reorder_rules(&mut c, &profile_id, &items, &expected)?;
    drop(c);
    configuration_changed(&app);
    Ok(())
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
    if !matches!(access.as_str(), "readOnly" | "readWrite") {
        return Err("仅支持切换只读或读写权限".into());
    }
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
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先完成当前文件任务，再保存规则方案".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    organizer::save_profile(&tx, &profile)?;
    if let [root_id] = profile.root_ids.as_slice() {
        fileflow::folder_monitor::rebind_dedicated(&tx, root_id, &profile.id)?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    configuration_changed(&app);
    let _ = app.emit("fileflow:queue-updated", ());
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
pub fn profile_make_dedicated(
    root_id: String,
    source_id: String,
    name: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先完成当前文件任务，再转换独立规则".into());
    }
    let _guard = BusyGuard(&s.busy);
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let id = fileflow::profiles::make_dedicated(&mut c, &root_id, &source_id, &name)?;
    configuration_changed(&app);
    let _ = app.emit("fileflow:queue-updated", ());
    Ok(id)
}
#[tauri::command]
pub fn profile_copy_folder_rules(
    root_id: String,
    source_id: String,
    target_id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<usize, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    let count = fileflow::profiles::copy_folder_rules(&mut c, &source_id, &target_id, &root_id)?;
    configuration_changed(&app);
    Ok(count)
}
#[tauri::command]
pub fn profile_import_template_rules(
    template_id: String,
    profile_id: String,
    root_id: String,
    s: tauri::State<State>,
    app: tauri::AppHandle,
) -> Result<usize, String> {
    let mut c = s.db.lock().map_err(|e| e.to_string())?;
    if !organizer::profiles(&c)?
        .iter()
        .any(|p| p.id == profile_id && p.root_ids == [root_id.as_str()])
    {
        return Err("请先为当前目录创建独立方案，再导入模板规则".into());
    }
    let count = fileflow::profiles::import_template_rules(&mut c, &template_id, &profile_id)?;
    configuration_changed(&app);
    Ok(count)
}
#[tauri::command]
pub async fn preview_create(
    root_id: String,
    profile_id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = open_db(&app)?;
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后生成预览".into());
        }
        let _guard = BusyGuard(&s.busy);
        s.cancel.store(false, Ordering::SeqCst);
        let scan = fileflow::freshness::full_scan(&c, &root_id, &s.cancel)?;
        fileflow::freshness::complete(&scan)?;
        fileflow::freshness::store(&c, &scan, true)?;
        organizer::create_preview(&mut c, &scan, &profile_id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_expand_selection(
    id: String,
    selected: Vec<String>,
    app: tauri::AppHandle,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        organizer::expand_selection(&open_db(&app)?, &id, &selected)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_blocked_write_roots(
    id: String,
    app: tauri::AppHandle,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        organizer::blocked_write_roots(&open_db(&app)?, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_page(
    id: String,
    offset: u64,
    filter: String,
    search: Option<String>,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        let size = fileflow::settings::get(&c)?.values.preview_page_size;
        organizer::search_page(
            &c,
            &id,
            offset,
            size,
            &filter,
            search.as_deref().unwrap_or(""),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_selection(
    id: String,
    selected: Vec<String>,
    offset: u64,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        organizer::selection_page(&open_db(&app)?, &id, &selected, offset)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn rule_test(
    root_id: String,
    rule: core::Rule,
    test_id: Option<String>,
    job_id: String,
    offset: Option<u64>,
    filter: Option<String>,
    app: tauri::AppHandle,
) -> Result<fileflow::rule_testing::Page, String> {
    let task = if test_id.is_none() {
        let s = app.state::<State>();
        Some(s.tasks.start(&s.busy, Kind::RuleTest, job_id)?)
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        let c = open_db(&app)?;
        let s = app.state::<State>();
        let id = if let Some(id) = test_id {
            id
        } else {
            let task = task.as_ref().ok_or("试算任务未启动")?;
            let session = fileflow::rule_testing::start(&c, &root_id, &rule, &task.signals.cancel)?;
            s.rule_tests
                .lock()
                .map_err(|e| e.to_string())?
                .insert(session)
        };
        let result = s.rule_tests.lock().map_err(|e| e.to_string())?.page(
            &c,
            &root_id,
            &rule,
            &id,
            offset.unwrap_or(0),
            filter.as_deref().unwrap_or("all"),
        );
        result
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn rule_test_cancel(job_id: String, s: tauri::State<State>) {
    s.tasks.signal(Kind::RuleTest, &job_id, false);
}
#[tauri::command]
pub async fn rule_sample_files(
    root_id: String,
    limit: Option<usize>,
    app: tauri::AppHandle,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        fileflow::rule_testing::sample_files(&open_db(&app)?, &root_id, limit.unwrap_or(40))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn rule_inspect_sample(
    root_id: String,
    relative_path: String,
    rule: core::Rule,
    app: tauri::AppHandle,
) -> Result<fileflow::advanced::Explanation, String> {
    tauri::async_runtime::spawn_blocking(move || {
        fileflow::rule_testing::inspect_sample(&open_db(&app)?, &root_id, &relative_path, &rule)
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
    job_id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    if !confirmed {
        return Err("请先明确确认本次文件操作".into());
    }
    let s = app.state::<State>();
    let task = s.tasks.start(&s.busy, Kind::Execute, job_id)?;
    if let Ok(mut p) = s.operation_progress.lock() {
        *p = None;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let task = task;
        let mut c = open_db(&app)?;
        organizer::execute_controlled(
            &mut c,
            &id,
            &token,
            &selected,
            &task.signals.cancel,
            Some(&task.signals.pause),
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
pub fn operation_progress(job_id: String, s: tauri::State<State>) -> Option<organizer::Progress> {
    s.tasks.read_if_active(Kind::Execute, &job_id, || {
        s.operation_progress.lock().ok()?.clone()
    })
}
#[tauri::command]
pub fn operation_cancel(job_id: String, s: tauri::State<State>) {
    s.tasks.signal(Kind::Execute, &job_id, false);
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
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后重新生成".into());
        }
        let _guard = BusyGuard(&s.busy);
        organizer::regenerate_preview(&mut open_db(&app)?, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn preview_rebuild(
    id: String,
    token: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        if s.busy.swap(true, Ordering::SeqCst) {
            return Err("已有任务进行中，请稍后重新生成".into());
        }
        let _guard = BusyGuard(&s.busy);
        organizer::rebuild_preview(&mut open_db(&app)?, &id, Some(&token))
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
pub fn batch_undo_preflight(
    id: String,
    s: tauri::State<State>,
) -> Result<organizer::UndoPreflight, String> {
    let c = s.db.lock().map_err(|e| e.to_string())?;
    organizer::undo_preflight(&c, &id)
}
#[tauri::command]
pub async fn batch_undo(
    id: String,
    token: String,
    confirmed: bool,
    allow_recreate_source: Option<bool>,
    job_id: Option<String>,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    if !confirmed {
        return Err("请明确确认撤销".into());
    }
    let allow_rescue = allow_recreate_source.unwrap_or(false);
    let s = app.state::<State>();
    let job_id = job_id
        .filter(|j| !j.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let task = s.tasks.start(&s.busy, Kind::Execute, job_id)?;
    if let Ok(mut p) = s.operation_progress.lock() {
        *p = None;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let task = task;
        organizer::undo_controlled(
            &mut open_db(&app)?,
            &id,
            &token,
            confirmed,
            allow_rescue,
            Some(&task.signals.cancel),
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
        fileflow::maintenance::write_new(&path, &bytes)?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn rules_import(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("规则方案", &["json"])
            .pick_file()
        else {
            return Ok(None);
        };
        let bytes = fileflow::maintenance::read_selected(&path)?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err("规则方案文件不能超过 2MB".into());
        }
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
        upgrade_mode: "从系统托盘完全退出后运行新版安装程序覆盖升级；配置与历史保存在独立数据目录"
            .into(),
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
pub fn operation_pause(job_id: String, s: tauri::State<State>) {
    s.tasks.signal(Kind::Execute, &job_id, true);
}
#[tauri::command]
pub async fn plan_resume(
    id: String,
    token: String,
    confirmed: bool,
    job_id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    let selected = organizer::resume_ids(&open_db(&app)?, &id)?;
    plan_execute(id, token, selected, confirmed, job_id, app).await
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
