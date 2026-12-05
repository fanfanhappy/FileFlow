//! Read-only sidebar totals. Count batches with EXISTS, never operation totals
//! or a truncated history page; monitor pauses chosen by users are not alarms.
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total: u64,
    pub urgent: u64,
    pub monitor_attention: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub revision: u64,
    pub reviewed: bool,
    pub allowed: bool,
    pub retry_of: Option<String>,
}
pub fn review_state(c: &Connection, id: &str) -> Result<Review, String> {
    c.query_row("SELECT m.revision,COALESCE(json_extract(b.payload,'$.attentionReview.revision')=m.revision,0),b.status IN ('completed','cancelled','undone') AND NOT EXISTS(SELECT 1 FROM operations o WHERE o.batch_id=b.id AND o.state IN ('running','undoing','copied')),json_extract(b.payload,'$.retryOf') FROM batches b JOIN record_meta m ON m.kind='batches' AND m.id=b.id WHERE b.id=?1",[id],|r|Ok(Review{revision:r.get(0)?,reviewed:r.get(1)?,allowed:r.get(2)?,retry_of:r.get(3)?})).map_err(|e|e.to_string())
}
pub fn review(
    c: &Connection,
    id: &str,
    revision: u64,
    reviewed: bool,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed {
        return Err("请确认只调整关注状态，文件、操作日志和撤销凭据保持原样".into());
    }
    let tx = c.unchecked_transaction().map_err(|e| e.to_string())?;
    let state = review_state(&tx, id)?;
    if state.revision != revision {
        return Err("批次已变化，请重新检查并确认".into());
    }
    if reviewed && !state.allowed {
        return Err(
            "进行中、暂停、中断或未完成恢复的批次不能标记已处理，请先继续或核对恢复状态".into(),
        );
    }
    let payload: String = tx
        .query_row("SELECT payload FROM batches WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let mut payload: serde_json::Value =
        serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    let event = serde_json::json!({"revision":if reviewed{Some(revision+1)}else{None},"reviewed":reviewed,"reviewedAt":crate::core::now(),"actor":std::env::var("USERNAME").unwrap_or_else(|_|"当前用户".into())});
    payload["attentionReview"] = event.clone();
    if payload.get("attentionEvents").is_none() {
        payload["attentionEvents"] = serde_json::json!([]);
    }
    payload["attentionEvents"]
        .as_array_mut()
        .ok_or("关注事件记录格式无效")?
        .push(event);
    tx.execute(
        "UPDATE batches SET payload=?2 WHERE id=?1",
        rusqlite::params![id, payload.to_string()],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}
pub fn summary(c: &Connection) -> Result<Summary, String> {
    let attention = crate::history_query::ATTENTION;
    let (total, urgent) = c
        .query_row(
            &format!(
                r#"SELECT COUNT(*),COALESCE(SUM(
      b.status IN ('interrupted','partialUndo') OR EXISTS(SELECT 1 FROM operations o
      WHERE o.batch_id=b.id AND o.state IN ('failed','copied'))),0)
      FROM batches b WHERE {attention}"#
            ),
            rusqlite::named_params! {":now":crate::core::now()},
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let monitor_attention = monitor_ids(c)?.len() as u64;
    Ok(Summary {
        total,
        urgent,
        monitor_attention,
    })
}

pub fn monitor_ids(c: &Connection) -> Result<Vec<String>, String> {
    let attention = crate::history_query::ATTENTION;
    let mut q=c.prepare(&format!(r#"SELECT m.id FROM folder_monitors m
      WHERE json_extract(m.payload,'$.state')='running' AND (
       (SELECT json_extract(r.payload,'$.status') FROM folder_runs r WHERE r.monitor_id=m.id ORDER BY r.created DESC,r.rowid DESC LIMIT 1)='error'
       OR EXISTS(SELECT 1 FROM folder_runs r JOIN batches b ON b.id=json_extract(r.payload,'$.batchId')
        WHERE r.monitor_id=m.id AND json_extract(r.payload,'$.status') IN ('failed','review','paused') AND ({attention})))"#)).map_err(|e|e.to_string())?;
    let rows = q
        .query_map(rusqlite::named_params! {":now":crate::core::now()}, |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use serde_json::json;
    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        crate::organizer::init(&c).unwrap();
        c
    }
    fn batch(c: &Connection, id: &str, status: &str, expiry: u64, states: &[&str]) {
        let p = json!({"id":id,"rootId":"r","profileId":"default","profileName":"测试方案","scanId":"s","createdAt":1,"expiresAt":expiry,"status":status,"token":"t","rulesHash":"h"});
        c.execute(
            "INSERT INTO batches VALUES(?1,?2,?3,1)",
            params![id, p.to_string(), status],
        )
        .unwrap();
        for (i, state) in states.iter().enumerate() {
            c.execute(
                "INSERT INTO operations VALUES(?1,?2,?3,?4,'{}',NULL,NULL,NULL)",
                params![format!("{id}-{i}"), id, i, state],
            )
            .unwrap();
        }
    }
    #[test]
    fn reviewed_attention_preserves_receipts_rejects_stale_confirmations_and_reopens_on_change() {
        let c = db();
        batch(&c, "a", "completed", crate::core::now() + 900, &["failed"]);
        let state = review_state(&c, "a").unwrap();
        assert!(state.allowed);
        assert!(review(&c, "a", state.revision, true, false).is_err());
        review(&c, "a", state.revision, true, true).unwrap();
        assert_eq!(summary(&c).unwrap().total, 0);
        assert_eq!(
            c.query_row(
                "SELECT COUNT(*) FROM operations WHERE batch_id='a' AND state='failed'",
                [],
                |r| r.get::<_, u64>(0)
            )
            .unwrap(),
            1
        );
        assert!(review(&c, "a", state.revision, false, true).is_err());
        let state = review_state(&c, "a").unwrap();
        assert!(state.reviewed);
        review(&c, "a", state.revision, false, true).unwrap();
        assert_eq!(summary(&c).unwrap().total, 1);
        let state = review_state(&c, "a").unwrap();
        review(&c, "a", state.revision, true, true).unwrap();
        c.execute(
            "UPDATE operations SET error='new evidence' WHERE batch_id='a'",
            [],
        )
        .unwrap();
        assert_eq!(summary(&c).unwrap().total, 1);
        let state = review_state(&c, "a").unwrap();
        review(&c, "a", state.revision, true, true).unwrap();
        c.execute("UPDATE batches SET status='partialUndo' WHERE id='a'", [])
            .unwrap();
        assert_eq!(summary(&c).unwrap().total, 1);
        let state = review_state(&c, "a").unwrap();
        assert!(!state.allowed);
        assert!(review(&c, "a", state.revision, true, true).is_err());
    }
    #[test]
    fn counts_batches_without_page_limits_and_clears_resolved_or_expired_records() {
        let c = db();
        let future = crate::core::now() + 900;
        for i in 0..230 {
            batch(
                &c,
                &format!("failed-{i}"),
                "completed",
                future,
                &["failed", "failed", "done"],
            );
        }
        batch(&c, "conflict", "preview", future, &["conflict", "blocked"]);
        batch(&c, "paused", "paused", future, &["ready"]);
        batch(&c, "recover", "partialUndo", future, &["done"]);
        for status in ["superseded", "discarded", "undone", "executing", "undoing"] {
            batch(&c, status, status, future, &["failed"]);
        }
        batch(&c, "expired", "preview", 1, &["blocked"]);
        batch(
            &c,
            "normal",
            "completed",
            future,
            &["done", "ignored", "unmatched", "skipped"],
        );
        batch(&c, "cancelled", "cancelled", future, &["ready"]);
        let result = summary(&c).unwrap();
        assert_eq!(result.total, 233);
        assert_eq!(result.urgent, 231);
        assert_eq!(
            crate::history_query::page(&c, &Default::default(), true)
                .unwrap()
                .total,
            result.total
        );
        c.execute("UPDATE batches SET status='undone' WHERE id='recover'", [])
            .unwrap();
        c.execute(
            "UPDATE operations SET state='done' WHERE batch_id='failed-0'",
            [],
        )
        .unwrap();
        assert_eq!(summary(&c).unwrap().total, 231);
    }
    #[test]
    fn monitor_attention_ignores_manual_pauses_and_clears_after_recovery() {
        let c = db();
        let future = crate::core::now() + 900;
        batch(&c, "p", "preview", future, &["conflict"]);
        for (id, state) in [
            ("running", "running"),
            ("paused", "paused"),
            ("stopped", "stopped"),
            ("review", "running"),
        ] {
            c.execute(
                "INSERT INTO folder_monitors VALUES(?1,?2)",
                params![id, json!({"state":state}).to_string()],
            )
            .unwrap();
            c.execute("INSERT INTO folder_runs VALUES(?1,?2,1,?3)",params![format!("run-{id}"),id,json!({"status":if id=="review"{"review"}else{"error"},"batchId":if id=="review"{Some("p")}else{None}}).to_string()]).unwrap();
        }
        assert_eq!(summary(&c).unwrap().monitor_attention, 2);
        c.execute(
            "INSERT INTO folder_runs VALUES('ok','running',2,'{\"status\":\"observing\"}')",
            [],
        )
        .unwrap();
        assert_eq!(summary(&c).unwrap().monitor_attention, 1);
        c.execute("UPDATE batches SET status='discarded' WHERE id='p'", [])
            .unwrap();
        assert_eq!(summary(&c).unwrap().monitor_attention, 0);
    }
}
