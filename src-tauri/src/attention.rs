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
    let monitor_attention = c.query_row(&format!(r#"SELECT COUNT(*) FROM folder_monitors m
      WHERE json_extract(m.payload,'$.state')='running' AND (
       (SELECT json_extract(r.payload,'$.status') FROM folder_runs r WHERE r.monitor_id=m.id ORDER BY r.created DESC,r.rowid DESC LIMIT 1)='error'
       OR EXISTS(SELECT 1 FROM folder_runs r JOIN batches b ON b.id=json_extract(r.payload,'$.batchId')
        WHERE r.monitor_id=m.id AND json_extract(r.payload,'$.status') IN ('failed','review','paused') AND ({attention})))"#),rusqlite::named_params!{":now":crate::core::now()},|r|r.get(0)).map_err(|e|e.to_string())?;
    Ok(Summary {
        total,
        urgent,
        monitor_attention,
    })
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
