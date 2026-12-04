use crate::folder_monitor::{self, Run};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub archive: String,
    #[serde(default)]
    pub offset: u64,
    pub limit: Option<u64>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub items: Vec<Run>,
    pub total: u64,
    pub counts: BTreeMap<String, u64>,
    pub offset: u64,
    pub limit: u64,
}
pub fn page(c: &Connection, id: &str, q: &Query) -> Result<Page, String> {
    if q.offset > 10_000_000 {
        return Err("记录页码超出范围".into());
    }
    let predicate = match q.filter.as_str() {
        "attention" => "status IN ('error','failed','review')",
        "pending" => "status='preview'",
        "completed" => "status='completed'",
        "observing" => "status IN ('observing','unmatched','fallback')",
        _ => "1",
    };
    let base = r#"WITH rows AS(SELECT r.*,CASE WHEN json_valid(r.payload) THEN json_extract(r.payload,'$.status') ELSE 'error' END AS status FROM folder_runs r
 LEFT JOIN record_meta m ON m.kind='folder_runs' AND m.id=r.id
 WHERE r.monitor_id=:monitor AND (:archive='all' OR (:archive='archived' AND COALESCE(m.archived,0)=1) OR (:archive NOT IN ('all','archived') AND COALESCE(m.archived,0)=0)))"#;
    let args = rusqlite::named_params! {":monitor":id,":archive":q.archive};
    let total = c
        .query_row(
            &format!("{base} SELECT COUNT(*) FROM rows WHERE {predicate}"),
            args,
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut stmt = c
        .prepare(&format!(
            "{base} SELECT status,COUNT(*) FROM rows GROUP BY status"
        ))
        .map_err(|e| e.to_string())?;
    let counts = stmt
        .query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())?;
    let limit = q.limit.unwrap_or(50).clamp(10, 200);
    let mut stmt=c.prepare(&format!("{base} SELECT payload FROM rows WHERE {predicate} ORDER BY created DESC,id DESC LIMIT {limit} OFFSET {}",q.offset)).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(args, |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let items = rows
        .map(|r| serde_json::from_str(&r.map_err(|e| e.to_string())?).map_err(|e| e.to_string()))
        .collect::<Result<_, String>>()?;
    Ok(Page {
        items,
        total,
        counts,
        offset: q.offset,
        limit,
    })
}
#[derive(Serialize)]
pub struct Latest {
    #[serde(flatten)]
    pub run: Run,
    pub important: Option<Run>,
}
pub fn latest(c: &Connection) -> Result<Vec<Latest>, String> {
    folder_monitor::latest_runs(c)?.into_iter().map(|run|{
  use rusqlite::OptionalExtension;
  let value:Option<String>=c.query_row("SELECT r.payload FROM monitor_important i JOIN folder_runs r ON r.id=i.run_id WHERE i.monitor_id=?1",[&run.monitor_id],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
  let important=value.map(|v|serde_json::from_str(&v).map_err(|e|e.to_string())).transpose()?;
  Ok(Latest{run,important})
 }).collect()
}
