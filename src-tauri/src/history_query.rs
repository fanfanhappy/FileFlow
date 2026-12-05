//! SQL-filtered history. Pagination never truncates the input before applying exceptions.
use crate::organizer::{self, History};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
// Shared by the exception list and sidebar counts. Never count stale previews
// or resolved history merely because old operation payloads still mention errors.
pub const ATTENTION: &str = r#"b.status NOT IN ('superseded','discarded','undone','executing','undoing')
 AND NOT EXISTS(SELECT 1 FROM record_meta reviewed WHERE reviewed.kind='batches' AND reviewed.id=b.id
 AND reviewed.revision=CAST(json_extract(b.payload,'$.attentionReview.revision') AS INTEGER))
 AND (b.status<>'preview' OR COALESCE(json_extract(b.payload,'$.expiresAt'),0)>=:now)
 AND (b.status IN ('paused','interrupted','partialUndo')
 OR EXISTS(SELECT 1 FROM operations o WHERE o.batch_id=b.id AND o.state IN ('failed','blocked','conflict','copied')))"#;
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub profile_id: String,
    pub after: Option<u64>,
    pub before: Option<u64>,
    #[serde(default)]
    pub archive: String,
    #[serde(default)]
    pub offset: u64,
    pub limit: Option<u64>,
    pub ids: Option<Vec<String>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub items: Vec<History>,
    pub total: u64,
    pub offset: u64,
    pub limit: u64,
}
pub fn page(c: &Connection, q: &Query, exceptions: bool) -> Result<Page, String> {
    query(c, q, exceptions, false)
}
pub fn previews(c: &Connection, q: &Query) -> Result<Page, String> {
    query(c, q, false, true)
}
fn query(c: &Connection, q: &Query, exceptions: bool, previews: bool) -> Result<Page, String> {
    if q.search.chars().count() > 200
        || q.offset > 10_000_000
        || q.after.zip(q.before).is_some_and(|(a, b)| a > b)
    {
        return Err("搜索条件或时间区间无效".into());
    }
    let limit = q.limit.unwrap_or(50).clamp(10, 200);
    let escaped = q
        .search
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("%{escaped}%");
    let where_sql = format!(
        r#"FROM batches b
     LEFT JOIN record_meta m ON m.kind='batches' AND m.id=b.id
     WHERE ((:previews=1 AND b.status='preview') OR (:previews=0 AND (:exceptions=1 OR b.status NOT IN ('preview','superseded','discarded'))))
       AND (:ids IS NULL OR b.id IN (SELECT value FROM json_each(:ids)))
       AND (:exceptions=0 OR ({ATTENTION}))
       AND (:status='' OR (:previews=1 AND :status='expired' AND COALESCE(json_extract(b.payload,'$.expiresAt'),0)<:now) OR (:previews=1 AND :status='pending' AND COALESCE(json_extract(b.payload,'$.expiresAt'),0)>=:now) OR b.status=:status OR EXISTS(SELECT 1 FROM operations o WHERE o.batch_id=b.id AND o.state=:status))
       AND (:profile='' OR CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.profileId') END=:profile)
       AND (:after IS NULL OR b.created>=:after) AND (:before IS NULL OR b.created<=:before)
       AND (:archive='all' OR (:archive='archived' AND COALESCE(m.archived,0)=1) OR (:archive NOT IN ('all','archived') AND COALESCE(m.archived,0)=0) OR :exceptions=1)
       AND (:search='%%' OR b.id LIKE :search ESCAPE '\'
         OR (CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.profileName') END) LIKE :search ESCAPE '\'
         OR EXISTS(SELECT 1 FROM operations o WHERE o.batch_id=b.id AND (
           (CASE WHEN json_valid(o.payload) THEN json_extract(o.payload,'$.source') END) LIKE :search ESCAPE '\'
           OR (CASE WHEN json_valid(o.payload) THEN json_extract(o.payload,'$.target') END) LIKE :search ESCAPE '\'
           OR o.error LIKE :search ESCAPE '\')))"#
    );
    let ids = q
        .ids
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| e.to_string())?;
    let bindings = rusqlite::named_params! {":ids":ids,":previews":previews,":now":crate::core::now(),":exceptions":exceptions,":status":q.status,":profile":q.profile_id,":after":q.after,":before":q.before,":archive":q.archive,":search":pattern};
    let total = c
        .query_row(&format!("SELECT COUNT(*) {where_sql}"), bindings, |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let mut query = c
        .prepare(&format!(
            "SELECT b.id {where_sql} ORDER BY b.created DESC,b.id DESC LIMIT {limit} OFFSET {}",
            q.offset
        ))
        .map_err(|e| e.to_string())?;
    let ids = query
        .query_map(bindings, |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let mut items = vec![];
    for id in ids {
        let batch = organizer::batch(c, &id)?;
        let mut stmt = c
            .prepare("SELECT state,COUNT(*) FROM operations WHERE batch_id=?1 GROUP BY state")
            .map_err(|e| e.to_string())?;
        let counts: BTreeMap<String, u64> = stmt
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())?;
        items.push(History { batch, counts });
    }
    Ok(Page {
        items,
        total,
        offset: q.offset,
        limit,
    })
}
pub fn archive(c: &Connection, id: &str, archived: bool, confirmed: bool) -> Result<(), String> {
    if !confirmed {
        return Err("请确认仅归档记录，恢复凭据继续保留".into());
    }
    let b = organizer::batch(c, id)?;
    if matches!(
        b.status.as_str(),
        "preview" | "executing" | "undoing" | "interrupted" | "partialUndo" | "paused"
    ) {
        return Err("进行中、未完成或待恢复的批次不能归档".into());
    }
    if archived&&c.query_row("SELECT EXISTS(SELECT 1 FROM operations WHERE batch_id=?1 AND state IN ('blocked','conflict','failed','copied'))",[id],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())? {return Err("此批次仍有未解决异常，请先处理后归档".into());}
    c.execute(
        "UPDATE record_meta SET archived=?1,revision=revision+1 WHERE kind='batches' AND id=?2",
        params![archived, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c
    }
    fn add(c: &Connection, id: &str, status: &str, created: u64) {
        let p = json!({"id":id,"rootId":"r","profileId":"default","profileName":"中文办公方案","scanId":"s","createdAt":created,"expiresAt":created+900,"status":status,"token":"t","rulesHash":"h"});
        c.execute(
            "INSERT INTO batches VALUES(?1,?2,?3,?4)",
            params![id, p.to_string(), status, created],
        )
        .unwrap();
    }
    #[test]
    fn older_exceptions_are_filtered_before_pagination_and_literal_search_does_not_become_a_wildcard(
    ) {
        let c = db();
        for i in 0..220 {
            add(&c, &format!("b{i:04}"), "completed", 1000 + i);
        }
        c.execute("INSERT INTO operations VALUES('exception','b0000',0,'blocked',?1,NULL,NULL,'权限不足')",[r#"{"source":"文档/百分之%_报表.pdf","target":"归档/报表.pdf"}"#]).unwrap();
        let exception = page(&c, &Query::default(), true).unwrap();
        assert_eq!(exception.total, 1);
        assert_eq!(exception.items[0].batch.id, "b0000");
        let second = page(
            &c,
            &Query {
                offset: 200,
                limit: Some(50),
                ..Query::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(second.total, 220);
        assert_eq!(second.items.len(), 20);
        let found = page(
            &c,
            &Query {
                search: "%_".into(),
                ..Query::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(found.total, 1);
        let empty = page(
            &c,
            &Query {
                search: "不存在".into(),
                ..Query::default()
            },
            true,
        )
        .unwrap();
        assert_eq!(empty.total, 0);
    }
    #[test]
    fn archived_history_remains_searchable_and_preview_stages_have_complete_totals() {
        let c = db();
        add(&c, "old", "completed", 1);
        archive(&c, "old", true, true).unwrap();
        assert_eq!(page(&c, &Query::default(), false).unwrap().total, 0);
        assert_eq!(
            page(
                &c,
                &Query {
                    archive: "archived".into(),
                    ..Query::default()
                },
                false
            )
            .unwrap()
            .total,
            1
        );
        add(&c, "expired", "preview", 1);
        add(&c, "fresh", "preview", crate::core::now());
        assert_eq!(
            previews(
                &c,
                &Query {
                    status: "expired".into(),
                    ..Query::default()
                }
            )
            .unwrap()
            .total,
            1
        );
        assert_eq!(
            previews(
                &c,
                &Query {
                    status: "pending".into(),
                    ..Query::default()
                }
            )
            .unwrap()
            .total,
            1
        );
        assert!(archive(&c, "fresh", true, true).is_err());
    }
}
