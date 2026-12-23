use super::{commands, BusyGuard, Kind, State};
use fileflow::{core, duplicates, organizer};
use rusqlite::params;
use std::{path::Path, sync::atomic::Ordering};
use tauri::Manager;
fn report(c: &rusqlite::Connection, id: &str) -> Result<duplicates::Report, String> {
    let mut stmt = c
        .prepare("SELECT payload FROM duplicate_reports WHERE id=?1")
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([id]).map_err(|e| e.to_string())?;
    let row = rows
        .next()
        .map_err(|e| e.to_string())?
        .ok_or("检测结果不存在或目录已撤销授权")?;
    fileflow::compact_json::decode_col(row, 0)
}
#[tauri::command]
pub async fn duplicates_start(
    root_id: String,
    job_id: String,
    app: tauri::AppHandle,
) -> Result<duplicates::Page, String> {
    let s = app.state::<State>();
    let task = s.tasks.start(&s.busy, Kind::Duplicates, job_id)?;
    if let Ok(mut p) = s.duplicate_progress.lock() {
        *p = Some(Default::default());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let task = task;
        let c = commands::open_db(&app)?;
        let root = organizer::roots(&c)?
            .into_iter()
            .find(|r| r.id == root_id)
            .ok_or("目录未授权")?;
        let scan = core::scan(Path::new(&root.path), root.id.clone(), &task.signals.cancel)?;
        let result = duplicates::detect(Path::new(&root.path), &scan, &task.signals.cancel, |p| {
            if let Ok(mut current) = s.duplicate_progress.lock() {
                *current = Some(p);
            }
        })?;
        let tx = c.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO scans VALUES(?1,?2,?3,?4)",
            params![
                scan.id,
                scan.root_id,
                fileflow::compact_json::encode_scan(&scan)?,
                scan.timestamp
            ],
        )
        .map_err(|e| e.to_string())?;
        fileflow::retention::tag_scan(&tx, &scan.id, "duplicates", "full")?;
        tx.execute(
            "INSERT INTO duplicate_reports VALUES(?1,?2,?3,?4)",
            params![
                result.id,
                result.root_id,
                fileflow::compact_json::encode_duplicate_report(&result)?,
                result.created_at
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        let protection = fileflow::duplicate_policy::get(&c, &root_id)?;
        Ok(duplicates::page_protected(
            &result,
            0,
            &Default::default(),
            protection,
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn duplicates_progress(job_id: String, s: tauri::State<State>) -> Option<duplicates::Progress> {
    s.tasks.read_if_active(Kind::Duplicates, &job_id, || {
        s.duplicate_progress.lock().ok()?.clone()
    })
}
#[tauri::command]
pub fn duplicates_cancel(job_id: String, s: tauri::State<State>) {
    s.tasks.signal(Kind::Duplicates, &job_id, false);
}
#[tauri::command]
pub async fn duplicates_latest(
    root_id: String,
    app: tauri::AppHandle,
) -> Result<Option<duplicates::Page>, String> {
    tauri::async_runtime::spawn_blocking(move||{let c=commands::open_db(&app)?;let id:Option<String>=c.query_row("SELECT (SELECT id FROM duplicate_reports WHERE root_id=?1 ORDER BY created DESC,rowid DESC LIMIT 1)",[&root_id],|r|r.get(0)).map_err(|e|e.to_string())?;id.map(|id| {let r=report(&c,&id)?;let p=fileflow::duplicate_policy::get(&c,&root_id)?;Ok(duplicates::page_protected(&r,0,&Default::default(),p))}).transpose()}).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn duplicates_page(
    id: String,
    offset: u64,
    min_size: Option<u64>,
    category: Option<String>,
    sort: Option<String>,
    app: tauri::AppHandle,
) -> Result<duplicates::Page, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let filter = duplicates::PageFilter {
            min_size,
            category,
            sort,
        };
        let c = commands::open_db(&app)?;
        let r = report(&c, &id)?;
        let protection = fileflow::duplicate_policy::get(&c, &r.root_id)?;
        Ok(duplicates::page_protected(&r, offset, &filter, protection))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn duplicates_preview(
    id: String,
    selected: Vec<String>,
    profile_id: String,
    app: tauri::AppHandle,
) -> Result<organizer::Page, String> {
    let s = app.state::<State>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前任务".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<State>();
        let _guard = BusyGuard(&s.busy);
        let mut c = commands::open_db(&app)?;
        let r = report(&c, &id)?;
        duplicates::isolation_preview(&mut c, &r, &selected, &profile_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn duplicate_protection_get(
    root_id: String,
    s: tauri::State<State>,
) -> Result<fileflow::duplicate_policy::Protection, String> {
    fileflow::duplicate_policy::get(&*s.db.lock().map_err(|e| e.to_string())?, &root_id)
}
#[tauri::command]
pub fn duplicate_protection_set(
    root_id: String,
    relative_dir: String,
    protected: bool,
    confirmed: bool,
    s: tauri::State<State>,
) -> Result<fileflow::duplicate_policy::Protection, String> {
    if s.busy.swap(true, Ordering::SeqCst) {
        return Err("请先结束当前文件任务".into());
    }
    let _guard = BusyGuard(&s.busy);
    fileflow::duplicate_policy::set(
        &*s.db.lock().map_err(|e| e.to_string())?,
        &root_id,
        &relative_dir,
        protected,
        confirmed,
    )
}
