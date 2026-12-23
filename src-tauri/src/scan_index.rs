//! Derived, disposable search index of the most recent complete interactive scan.
//! It is never an authorization or execution source.
use crate::core::Scan;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub fn init(c: &Connection) -> Result<(), String> {
    // Migrate away from legacy wide schema that stored duplicate search_key + composite path PK index.
    let legacy: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('scan_search_entries') WHERE name='search_key')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if legacy {
        c.execute_batch(
            "DROP TABLE IF EXISTS scan_search_entries; DROP TABLE IF EXISTS scan_search_meta;",
        )
        .map_err(|e| e.to_string())?;
    }
    c.execute_batch("
      CREATE TABLE IF NOT EXISTS scan_search_meta(root_id TEXT PRIMARY KEY REFERENCES roots(id) ON DELETE CASCADE, scan_id TEXT NOT NULL REFERENCES scans(id) ON DELETE CASCADE);
      CREATE TABLE IF NOT EXISTS scan_search_entries(id INTEGER PRIMARY KEY, root_id TEXT NOT NULL REFERENCES scan_search_meta(root_id) ON DELETE CASCADE, path TEXT NOT NULL, name_key TEXT NOT NULL, directory INTEGER NOT NULL, category TEXT NOT NULL, size INTEGER NOT NULL, files INTEGER NOT NULL, modified INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS scan_search_size ON scan_search_entries(root_id,directory,size);
    ").map_err(|e|e.to_string())
}
/// Call within the same transaction that stores the scan.
pub fn sync(c: &Connection, scan: &Scan) -> Result<(), String> {
    if scan.cancelled || !scan.warnings.is_empty() {
        return Ok(());
    }
    let current: Option<String> = c
        .query_row(
            "SELECT scan_id FROM scan_search_meta WHERE root_id=?1",
            [&scan.root_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if current.as_deref() == Some(scan.id.as_str()) {
        return Ok(());
    }
    c.execute(
        "INSERT INTO scan_search_meta VALUES(?1,?2) ON CONFLICT(root_id) DO UPDATE SET scan_id=excluded.scan_id",
        params![scan.root_id, scan.id],
    )
    .map_err(|e| e.to_string())?;
    c.execute(
        "DELETE FROM scan_search_entries WHERE root_id=?1",
        [&scan.root_id],
    )
    .map_err(|e| e.to_string())?;
    let mut insert = c
        .prepare_cached(
            "INSERT INTO scan_search_entries(root_id,path,name_key,directory,category,size,files,modified) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        )
        .map_err(|e| e.to_string())?;
    for e in scan.entries.iter().filter(|e| !e.path.is_empty()) {
        insert
            .execute(params![
                scan.root_id,
                e.path,
                e.name.to_lowercase(),
                e.directory,
                e.category,
                e.size.min(i64::MAX as u64),
                e.files,
                e.modified.unwrap_or(0)
            ])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub root_id: String,
    pub scan_id: String,
    pub query: String,
    pub category: String,
    pub files_only: bool,
    pub sort: String,
    pub direction: String,
    pub offset: u64,
    pub limit: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub paths: Vec<String>,
    pub total: u64,
    pub offset: u64,
}
pub fn page(c: &Connection, q: &Query) -> Result<Option<Page>, String> {
    let active: Option<String> = c
        .query_row(
            "SELECT scan_id FROM scan_search_meta WHERE root_id=?1",
            [&q.root_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if active.as_deref() != Some(&q.scan_id) {
        return Ok(None);
    }
    let sort = match q.sort.as_str() {
        "name" => "name_key",
        "files" => "files",
        "modified" => "modified",
        _ => "size",
    };
    let direction = if q.direction == "asc" { "ASC" } else { "DESC" };
    let filter=" FROM scan_search_entries WHERE root_id=?1 AND (?2='' OR instr(lower(path),?2)>0) AND (?3='' OR category=?3) AND (NOT ?4 OR NOT directory)";
    let needle = q.query.to_ascii_lowercase();
    let total: u64 = c
        .query_row(
            &format!("SELECT count(*){filter}"),
            params![q.root_id, needle, q.category, q.files_only],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let limit = q.limit.clamp(1, 1000);
    let offset = q.offset.min(total.saturating_sub(1) / limit * limit);
    let mut stmt=c.prepare(&format!("SELECT path{filter} ORDER BY directory DESC,{sort} {direction},name_key ASC,path ASC LIMIT ?5 OFFSET ?6")).map_err(|e|e.to_string())?;
    let paths = stmt
        .query_map(
            params![q.root_id, needle, q.category, q.files_only, limit, offset],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(Some(Page {
        paths,
        total,
        offset,
    }))
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::core;
    use std::{fs, sync::atomic::AtomicBool};
    #[test]
    fn search_index_updates_only_complete_snapshots_and_removes_missing_paths() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("ABC.pdf"), b"abc").unwrap();
        fs::write(dir.path().join("other.txt"), b"other").unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON;CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);INSERT INTO roots VALUES('root','unused','root');").unwrap();
        init(&c).unwrap();
        let cancel = AtomicBool::new(false);
        let old = core::scan(dir.path(), "root".into(), &cancel).unwrap();
        c.execute("INSERT INTO scans VALUES(?1,'root','',0)", [&old.id])
            .unwrap();
        sync(&c, &old).unwrap();
        let mut q = Query {
            root_id: "root".into(),
            scan_id: old.id.clone(),
            query: "abc".into(),
            category: String::new(),
            files_only: true,
            sort: "size".into(),
            direction: "desc".into(),
            offset: 0,
            limit: 100,
        };
        assert_eq!(page(&c, &q).unwrap().unwrap().paths, vec!["ABC.pdf"]);
        fs::remove_file(dir.path().join("ABC.pdf")).unwrap();
        fs::write(dir.path().join("abc-new.pdf"), b"new").unwrap();
        let next = core::scan(dir.path(), "root".into(), &cancel).unwrap();
        c.execute("INSERT INTO scans VALUES(?1,'root','',0)", [&next.id])
            .unwrap();
        sync(&c, &next).unwrap();
        assert!(page(&c, &q).unwrap().is_none());
        q.scan_id = next.id.clone();
        assert_eq!(page(&c, &q).unwrap().unwrap().paths, vec!["abc-new.pdf"]);
        let mut partial = next.clone();
        partial.id = "incomplete".into();
        partial.cancelled = true;
        sync(&c, &partial).unwrap();
        assert_eq!(page(&c, &q).unwrap().unwrap().total, 1);
        c.execute("DELETE FROM scans WHERE id=?1", [&next.id])
            .unwrap();
        assert!(page(&c, &q).unwrap().is_none());
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scan_search_entries", [], |r| r
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
    }
}
