//! Explicit refreshes read the filesystem; paging keeps an immutable result.
use crate::{core, organizer, retention};
use rusqlite::{params, Connection, OptionalExtension};
use std::{path::Path, sync::atomic::AtomicBool};

pub fn full_scan(c: &Connection, root_id: &str, cancel: &AtomicBool) -> Result<core::Scan, String> {
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权或已撤销授权")?;
    let scope: Option<String> = c.query_row("SELECT m.scope FROM scans s JOIN record_meta m ON m.kind='scans' AND m.id=s.id WHERE s.root_id=?1 AND m.purpose='full' ORDER BY s.timestamp DESC,s.rowid DESC LIMIT 1", [root_id], |r| r.get(0)).optional().map_err(|e|e.to_string())?;
    let include_special = match scope.as_deref() {
        Some("include-special") => true,
        Some("regular") => false,
        _ => crate::settings::get(c)?.values.include_special,
    };
    core::scan_with_options(
        Path::new(&root.path),
        root.id,
        cancel,
        include_special,
        |_| {},
    )
}

pub fn store(c: &Connection, scan: &core::Scan, full: bool) -> Result<(), String> {
    let payload = serde_json::to_string(scan).map_err(|e| e.to_string())?;
    if full {
        c.execute(
            "INSERT INTO scans VALUES(?1,?2,?3,?4)",
            params![scan.id, scan.root_id, payload, scan.timestamp],
        )
        .map_err(|e| e.to_string())?;
        // Keep the scan option used by this refresh, rather than changing a user default.
        let scope: Option<String> = c.query_row("SELECT m.scope FROM scans s JOIN record_meta m ON m.kind='scans' AND m.id=s.id WHERE s.root_id=?1 AND m.purpose='full' ORDER BY s.timestamp DESC,s.rowid DESC LIMIT 1", [&scan.root_id], |r|r.get(0)).optional().map_err(|e|e.to_string())?;
        let scope = scope.unwrap_or(
            if crate::settings::get(c)?.values.include_special {
                "include-special"
            } else {
                "regular"
            }
            .into(),
        );
        retention::tag_scan(c, &scan.id, "full", &scope)?;
    } else {
        c.execute(
            "INSERT INTO preview_snapshots VALUES(?1,?2)",
            params![scan.id, payload],
        )
        .map_err(|e| e.to_string())?;
        c.execute("UPDATE record_meta SET purpose='restricted-refresh',scope=?1 WHERE kind='preview_snapshots' AND id=?1", [&scan.id]).map_err(|e|e.to_string())?;
    }
    Ok(())
}

/// Refresh full manual scans fully; all other/legacy origins stay restricted to
/// their captured files. A monitor's stable-file subset must never expand here.
pub fn refresh(
    c: &Connection,
    old: &core::Scan,
    cancel: &AtomicBool,
) -> Result<(core::Scan, bool), String> {
    let full: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM record_meta WHERE kind='scans' AND id=?1 AND purpose='full')", [&old.id], |r|r.get(0)).map_err(|e|e.to_string())?;
    if full {
        return full_scan(c, &old.root_id, cancel).map(|s| (s, true));
    }
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == old.root_id)
        .ok_or("来源目录已撤销授权")?;
    let paths = old
        .entries
        .iter()
        .filter(|e| !e.directory)
        .map(|e| crate::secure::normalize_relative(&e.path).map(|p| Path::new(&root.path).join(p)))
        .collect::<Result<Vec<_>, _>>()?;
    core::scan_selected(Path::new(&root.path), root.id, &paths, cancel).map(|s| (s, false))
}

pub fn complete(scan: &core::Scan) -> Result<(), String> {
    if scan.cancelled {
        return Err("目录刷新已取消，请重新试算或生成预览".into());
    }
    if !scan.warnings.is_empty() {
        return Err(format!(
            "目录刷新不完整，未生成新结果：{}",
            scan.warnings.join("；")
        ));
    }
    Ok(())
}
