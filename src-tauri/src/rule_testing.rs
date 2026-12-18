use crate::{advanced, core, freshness, organizer, secure};
use rusqlite::Connection;
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::atomic::AtomicBool,
};

#[derive(Clone, Serialize)]
pub struct Row {
    pub operation: organizer::Operation,
    pub explanation: advanced::Explanation,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub test_id: String,
    pub scanned_at: u64,
    pub skipped: u64,
    pub matched: u64,
    pub total: u64,
    pub offset: u64,
    pub rows: Vec<Row>,
}
pub struct Session {
    id: String,
    created: std::time::Instant,
    context: String,
    root_identity: String,
    scanned_at: u64,
    skipped: u64,
    matched: u64,
    rows: Vec<Row>,
}
#[derive(Default)]
pub struct Sessions(VecDeque<Session>);
impl Sessions {
    pub fn insert(&mut self, session: Session) -> String {
        self.0.retain(|s| s.created.elapsed().as_secs() < 900);
        while self.0.len() >= 4
            || self.0.iter().map(|s| s.rows.len()).sum::<usize>() + session.rows.len() > 200_000
        {
            self.0.pop_front();
        }
        let id = session.id.clone();
        self.0.push_back(session);
        id
    }
    pub fn page(
        &mut self,
        c: &Connection,
        root_id: &str,
        rule: &core::Rule,
        id: &str,
        offset: u64,
        filter: &str,
    ) -> Result<Page, String> {
        self.0.retain(|s| s.created.elapsed().as_secs() < 900);
        let session = self
            .0
            .iter()
            .find(|s| s.id == id)
            .ok_or("试算结果已过期或已释放，请重新试算")?;
        let (context, identity) = context(c, root_id, rule)?;
        if session.context != context || session.root_identity != identity {
            return Err("规则、方案或目录权限已变化，请重新试算".into());
        }
        if !["all", "matched", "unmatched"].contains(&filter) || offset > 200_000 {
            return Err("试算筛选或页码无效".into());
        }
        let filtered = session.rows.iter().filter(|r| {
            filter == "all" || (filter == "matched") == (r.operation.state != "unmatched")
        });
        Ok(Page {
            test_id: session.id.clone(),
            scanned_at: session.scanned_at,
            skipped: session.skipped,
            matched: session.matched,
            total: filtered.clone().count() as u64,
            offset,
            rows: filtered.skip(offset as usize).take(100).cloned().collect(),
        })
    }
}
fn context(c: &Connection, root_id: &str, rule: &core::Rule) -> Result<(String, String), String> {
    organizer::validate_rule_scope(c, rule)?;
    let roots = organizer::roots(c)?;
    let root = roots
        .iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权或已撤销授权")?;
    let guard = secure::pin_root(Path::new(&root.path))?;
    let profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == rule.settings.profile_id)
        .ok_or("方案不存在")?;
    let value = serde_json::to_string(&(
        root_id,
        rule,
        roots,
        profile,
        crate::settings::get(c)?.revision,
    ))
    .map_err(|e| e.to_string())?;
    Ok((value, guard.fingerprint.id))
}
pub fn start(
    c: &Connection,
    root_id: &str,
    rule: &core::Rule,
    cancel: &AtomicBool,
) -> Result<Session, String> {
    let (context, root_identity) = context(c, root_id, rule)?;
    let mut scan = freshness::full_scan(c, root_id, cancel)?;
    freshness::complete(&scan)?;
    let (current_context, current_identity) = self::context(c, root_id, rule)?;
    if current_context != context || current_identity != root_identity {
        return Err("刷新期间规则、方案或目录权限已变化，请重新试算".into());
    }
    let mut rule = rule.clone();
    rule.enabled = true;
    if let Some(root) = organizer::roots(c)?.into_iter().find(|r| r.id == root_id) {
        if let Ok(guard) = secure::pin_root(Path::new(&root.path)) {
            crate::smart_meta::enrich_entries_for_rules(
                &guard.path,
                &mut scan.entries,
                std::slice::from_ref(&rule),
            );
        }
    }
    let mut profile = organizer::profiles(c)?
        .into_iter()
        .find(|p| p.id == rule.settings.profile_id)
        .ok_or("方案不存在")?;
    profile.enabled = true;
    let ops = organizer::build_operations(c, &scan, &profile, Some(vec![rule.clone()]))?;
    let matched = ops
        .iter()
        .filter(|o| o.state != "unmatched")
        .map(|o| o.chain_id.clone().unwrap_or(o.id.clone()))
        .collect::<HashSet<_>>()
        .len() as u64;
    let entries = scan
        .entries
        .iter()
        .map(|e| (&e.path, e))
        .collect::<std::collections::HashMap<_, _>>();
    let rows = ops
        .into_iter()
        .map(|mut op| {
            if op.state == "unmatched" {
                op.reasons
                    .push("条件不满足，或不在方案/规则的来源范围内".into());
            }
            let explanation = advanced::explain(
                &rule.condition,
                entries[if op.original_source.is_empty() {
                    &op.source
                } else {
                    &op.original_source
                }],
            );
            Row {
                operation: op,
                explanation,
            }
        })
        .collect();
    Ok(Session {
        id: uuid::Uuid::new_v4().to_string(),
        created: std::time::Instant::now(),
        context,
        root_identity,
        scanned_at: scan.timestamp,
        skipped: scan.skipped,
        matched,
        rows,
    })
}
