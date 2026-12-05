// SPDX-License-Identifier: GPL-3.0-only
//! Directory selection is read-only; authorization and write permission are separate decisions.
use crate::{authorization, core, organizer, secure};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub ticket: String,
    pub path: String,
    pub root_id: Option<String>,
    pub folder: String,
    pub access: Option<String>,
}
pub struct Prepared {
    path: PathBuf,
    identity: String,
    created: Instant,
}
#[derive(Default)]
pub struct Picks(HashMap<String, Prepared>);
impl Picks {
    pub fn prepare(&mut self, c: &Connection, path: &Path) -> Result<Choice, String> {
        self.0.retain(|_, p| p.created.elapsed().as_secs() < 600);
        if self.0.len() >= 16 {
            self.0.clear();
        }
        let path = core::authorized(path)?;
        let guard = secure::pin_root(&path)?;
        let ticket = uuid::Uuid::new_v4().to_string();
        let choice = resolve(c, &path, &ticket)?;
        self.0.insert(
            ticket,
            Prepared {
                path,
                identity: guard.fingerprint.id,
                created: Instant::now(),
            },
        );
        Ok(choice)
    }
    pub fn authorize(
        &mut self,
        c: &mut Connection,
        ticket: &str,
        confirmed: bool,
    ) -> Result<Choice, String> {
        if !confirmed {
            return Err("请确认只读访问所选目标目录".into());
        }
        let picked = self.0.get(ticket).ok_or("目录选择已过期，请重新选择")?;
        if picked.created.elapsed().as_secs() >= 600 {
            return Err("目录选择已过期，请重新选择".into());
        }
        let path = core::authorized(&picked.path)?;
        let guard = secure::pin_root(&path)?;
        if guard.fingerprint.id != picked.identity {
            return Err("所选目录身份已变化，请重新选择".into());
        }
        let resolved = resolve(c, &path, ticket)?;
        let result = if resolved.root_id.is_some() {
            resolved
        } else {
            let tx = c.transaction().map_err(|e| e.to_string())?;
            let root = organizer::Root {
                id: uuid::Uuid::new_v4().to_string(),
                path: path.to_string_lossy().into(),
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                access: "readOnly".into(),
            };
            tx.execute(
                "INSERT INTO roots(id,path,name) VALUES(?1,?2,?3)",
                params![root.id, root.path, root.name],
            )
            .map_err(|e| e.to_string())?;
            authorization::record(&tx, &root, "add", "readOnly")?;
            tx.commit().map_err(|e| e.to_string())?;
            resolve(c, &path, ticket)?
        };
        self.0.remove(ticket);
        Ok(result)
    }
    pub fn discard(&mut self, ticket: &str) {
        self.0.remove(ticket);
    }
}
fn resolve(c: &Connection, path: &Path, ticket: &str) -> Result<Choice, String> {
    let root = organizer::roots(c)?
        .into_iter()
        .filter_map(|r| core::authorized(Path::new(&r.path)).ok().map(|p| (r, p)))
        .filter(|(_, p)| path.starts_with(p))
        .max_by_key(|(_, p)| p.as_os_str().len());
    if let Some((root, root_path)) = root {
        let guard = secure::pin_root(&root_path)?;
        let relative = path.strip_prefix(&root_path).map_err(|e| e.to_string())?;
        let _parent = secure::pin_parent(&guard, relative, false)?;
        let folder = if relative.as_os_str().is_empty() {
            ".".into()
        } else {
            relative.to_string_lossy().replace('\\', "/")
        };
        Ok(Choice {
            ticket: ticket.into(),
            path: path.to_string_lossy().into(),
            root_id: Some(root.id),
            folder,
            access: Some(root.access),
        })
    } else {
        Ok(Choice {
            ticket: ticket.into(),
            path: path.to_string_lossy().into(),
            root_id: None,
            folder: ".".into(),
            access: None,
        })
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub roots: Vec<organizer::Root>,
    pub invalidated_batches: Vec<String>,
}
pub fn grant(
    c: &mut Connection,
    selection: &authorization::Selection,
    confirmed: bool,
) -> Result<Changed, String> {
    if !confirmed {
        return Err("请明确确认目标目录的写入权限范围".into());
    }
    let root = organizer::roots(c)?
        .into_iter()
        .find(|r| r.id == selection.id)
        .ok_or("目录授权已失效")?;
    let _guard = secure::pin_root(Path::new(&root.path))?;
    if root.access == "readWrite" {
        return Ok(Changed {
            roots: organizer::roots(c)?,
            invalidated_batches: vec![],
        });
    }
    let invalidated = {
        let mut q=c.prepare("SELECT id FROM batches WHERE status='preview' AND (json_extract(payload,'$.rootId')=?1 OR id IN(SELECT batch_id FROM operations WHERE json_extract(payload,'$.sourceRootId')=?1 OR json_extract(payload,'$.targetRootId')=?1))").map_err(|e|e.to_string())?;
        let rows = q
            .query_map([&root.id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?
    };
    let roots = authorization::change(c, std::slice::from_ref(selection), "readWrite", true)?;
    Ok(Changed {
        roots,
        invalidated_batches: invalidated,
    })
}
