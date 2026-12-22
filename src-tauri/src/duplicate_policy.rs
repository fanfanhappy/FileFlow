//! Original protection is a duplicate-isolation constraint, not a write grant.
use crate::{organizer, secure};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Protection {
    pub revision: u64,
    pub managed: Vec<String>,
    pub prefixes: Vec<String>,
}
pub fn init(c: &Connection) -> Result<(), String> {
    c.execute_batch("
      CREATE TABLE IF NOT EXISTS duplicate_protection(root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE, path TEXT NOT NULL, PRIMARY KEY(root_id,path));
      CREATE TABLE IF NOT EXISTS duplicate_policy_revision(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL);
      INSERT OR IGNORE INTO duplicate_policy_revision VALUES(1,0);
      CREATE TRIGGER IF NOT EXISTS duplicate_protection_insert AFTER INSERT ON duplicate_protection BEGIN UPDATE duplicate_policy_revision SET revision=revision+1 WHERE id=1; END;
      CREATE TRIGGER IF NOT EXISTS duplicate_protection_delete AFTER DELETE ON duplicate_protection BEGIN UPDATE duplicate_policy_revision SET revision=revision+1 WHERE id=1; END;
    ").map_err(|e| e.to_string())
}
fn key(s: &str) -> String {
    let s = s.replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_owned()
    }
}
fn root_key(s: &str) -> String {
    let value = key(s);
    if cfg!(windows) {
        if let Some(unc) = value.strip_prefix("//?/unc/") {
            return format!("//{unc}");
        }
        if let Some(drive) = value.strip_prefix("//?/") {
            return drive.to_owned();
        }
    }
    value
}
fn relative(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    Ok(key(&secure::normalize_relative(s)?.to_string_lossy()))
}
fn underneath(path: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}
impl Protection {
    pub fn contains(&self, file: &str) -> bool {
        let file = key(file);
        self.prefixes.iter().any(|p| underneath(&file, p))
    }
    pub fn removable_count(&self, group: &crate::duplicates::Group) -> usize {
        let protected = group
            .files
            .iter()
            .filter(|f| self.contains(&f.path))
            .count();
        group.files.len().saturating_sub(protected.max(1))
    }
}
pub fn get(c: &Connection, root_id: &str) -> Result<Protection, String> {
    let roots = organizer::roots(c)?;
    let root = roots.iter().find(|r| r.id == root_id).ok_or("目录未授权")?;
    let base = root_key(&root.path);
    let revision = c
        .query_row(
            "SELECT revision FROM duplicate_policy_revision WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut p = Protection {
        revision,
        ..Default::default()
    };
    let mut q = c
        .prepare("SELECT root_id,path FROM duplicate_protection ORDER BY path")
        .map_err(|e| e.to_string())?;
    let entries = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    for row in entries {
        let (id, path) = row.map_err(|e| e.to_string())?;
        let Some(owner) = roots.iter().find(|r| r.id == id) else {
            continue;
        };
        if id == root_id {
            p.managed.push(path.clone());
        }
        let owner_base = root_key(&owner.path);
        let absolute = if path.is_empty() {
            owner_base
        } else {
            format!("{owner_base}/{path}")
        };
        // Respect overlapping authorizations, including separately authorized children.
        if underneath(&base, &absolute) {
            p.prefixes.push(String::new());
        } else if underneath(&absolute, &base) {
            p.prefixes
                .push(absolute[base.len()..].trim_start_matches('/').to_owned());
        }
    }
    p.prefixes.sort();
    p.prefixes.dedup();
    Ok(p)
}
pub fn set(
    c: &Connection,
    root_id: &str,
    dir: &str,
    protected: bool,
    confirmed: bool,
) -> Result<Protection, String> {
    if !confirmed {
        return Err("请明确确认查重原件保护的变更".into());
    }
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == root_id)
        .ok_or("目录未授权")?;
    let rel = relative(dir)?;
    if protected {
        let guard = secure::pin_root(Path::new(&root.path))?;
        let actual = if dir.is_empty() {
            std::path::PathBuf::new()
        } else {
            secure::normalize_relative(dir)?
        };
        let _parent = secure::pin_parent(&guard, &actual, false)?;
        c.execute(
            "INSERT OR IGNORE INTO duplicate_protection VALUES(?1,?2)",
            params![root_id, rel],
        )
        .map_err(|e| e.to_string())?;
    } else {
        c.execute(
            "DELETE FROM duplicate_protection WHERE root_id=?1 AND path=?2",
            params![root_id, rel],
        )
        .map_err(|e| e.to_string())?;
    }
    get(c, root_id)
}
