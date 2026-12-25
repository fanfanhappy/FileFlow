//! Common, preview-only entry points. No external input can request execution.
use crate::{core, organizer};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
pub const HELP:&str="FileFlow 中文命令行（仅预览，不执行文件整理）\n\nFileFlow-CLI.cmd preview --profile <方案ID或名称> -- <文件或目录>...\nFileFlow-CLI.cmd preview --headless --confirm-read --output <新JSON文件> --profile <方案> -- <路径>...\nFileFlow-CLI.cmd --list-profiles\nFileFlow-CLI.cmd --help\n\n路径和中文方案名含空格时请加双引号。最多1000个路径，合计100000项扫描结果。\n无界面预览必须明确确认只读访问，JSON不会覆盖已有文件。已运行时请求转交当前实例。\n退出码：0成功/已接收，2参数或处理失败，3已有实例无法接收，4等待超时。\n右键菜单由设置页安装/移除；命令行不提供自动执行开关。";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub paths: Vec<PathBuf>,
    pub profile: Option<String>,
    pub origin: String,
    pub headless: bool,
    pub confirm_read: bool,
}
#[derive(Debug)]
pub enum Invocation {
    Help,
    Profiles,
    Open {
        request: Request,
        output: Option<PathBuf>,
    },
}
pub fn parse(args: Vec<OsString>, cwd: &Path) -> Result<Invocation, String> {
    if args.len() == 1 && args[0] == "--help" {
        return Ok(Invocation::Help);
    }
    if args.len() == 1 && args[0] == "--list-profiles" {
        return Ok(Invocation::Profiles);
    }
    let mut request = Request {
        id: uuid::Uuid::new_v4().to_string(),
        paths: vec![],
        profile: None,
        origin: "commandLine".into(),
        headless: false,
        confirm_read: false,
    };
    let mut output = None;
    let mut positional = false;
    let mut iter = args.into_iter().peekable();
    if iter.peek().is_some_and(|a| a == "preview") {
        iter.next();
    }
    while let Some(arg) = iter.next() {
        if !positional {
            match arg.to_str() {
                Some("--") => {
                    positional = true;
                    continue;
                }
                Some("--context-menu") => {
                    request.origin = "contextMenu".into();
                    continue;
                }
                Some("--send-to") => {
                    request.origin = "sendTo".into();
                    continue;
                }
                Some("--modern-menu") => {
                    request.origin = "modernMenu".into();
                    continue;
                }
                Some("--headless") => {
                    request.headless = true;
                    continue;
                }
                Some("--confirm-read") => {
                    request.confirm_read = true;
                    continue;
                }
                Some("--profile") => {
                    let value = iter.next().ok_or("--profile 后需要方案ID或名称")?;
                    request.profile =
                        Some(value.into_string().map_err(|_| "方案名称不是有效Unicode")?);
                    continue;
                }
                Some("--output") => {
                    output = Some(PathBuf::from(iter.next().ok_or("--output 后需要JSON路径")?));
                    continue;
                }
                Some(x) if x.starts_with('-') => {
                    return Err(format!("不支持的参数：{x}；可运行 --help"))
                }
                _ => {}
            }
        }
        let path = PathBuf::from(arg);
        request.paths.push(if path.is_absolute() {
            path
        } else {
            cwd.join(path)
        });
    }
    if request.paths.len() > 1000 {
        return Err("最多同时提交1000个路径".into());
    }
    if request.headless && (!request.confirm_read || output.is_none() || request.paths.is_empty()) {
        return Err("无界面预览须指定 --confirm-read、--output 和至少一个路径".into());
    }
    if !request.headless && (request.confirm_read || output.is_some()) {
        return Err("--confirm-read 与 --output 仅用于 --headless 预览".into());
    }
    if request.paths.is_empty()
        && (request.profile.is_some()
            || ["contextMenu", "sendTo", "modernMenu"].contains(&request.origin.as_str()))
    {
        return Err("请选择至少一个文件或目录".into());
    }
    let output = output.map(|p| if p.is_absolute() { p } else { cwd.join(p) });
    Ok(Invocation::Open { request, output })
}
pub fn resolve_profile(c: &Connection, value: Option<&str>) -> Result<String, String> {
    let value = value.unwrap_or("default");
    let profiles = organizer::profiles(c)?;
    if let Some(p) = profiles.iter().find(|p| p.id == value) {
        return Ok(p.id.clone());
    }
    let found: Vec<_> = profiles.iter().filter(|p| p.name == value).collect();
    if found.len() != 1 {
        return Err("方案不存在或存在同名方案，请使用 --list-profiles 查看并指定唯一ID".into());
    }
    Ok(found[0].id.clone())
}
pub fn authorization_roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() || paths.len() > 1000 {
        return Err("请选择1至1000个文件或目录".into());
    }
    let mut roots = vec![];
    for path in paths {
        let metadata =
            std::fs::symlink_metadata(path).map_err(|e| format!("{}：{e}", path.display()))?;
        if core::special_path(path, &metadata) {
            return Err("不能读取符号链接或重解析点".into());
        }
        if !metadata.is_dir() && !metadata.is_file() {
            return Err("仅支持普通文件和目录".into());
        }
        let root = core::authorized(if metadata.is_dir() {
            path
        } else {
            path.parent().ok_or("文件缺少父目录")?
        })?;
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    Ok(roots)
}
pub fn prepare(
    c: &mut Connection,
    paths: &[PathBuf],
    profile: &str,
    cancel: &AtomicBool,
) -> Result<Vec<organizer::Page>, String> {
    prepare_with_access(c, paths, profile, cancel, false)
}
/// Quick intake never creates an authorization or silently switches scheme.
/// Every selected path must resolve to the same current dedicated folder.
pub fn prepare_known(
    c: &mut Connection,
    paths: &[PathBuf],
    profile: &str,
    cancel: &AtomicBool,
) -> Result<Vec<organizer::Page>, String> {
    prepare_with_access(c, paths, profile, cancel, true)
}
fn prepare_with_access(
    c: &mut Connection,
    paths: &[PathBuf],
    profile: &str,
    cancel: &AtomicBool,
    known_only: bool,
) -> Result<Vec<organizer::Page>, String> {
    let authorization = authorization_roots(paths)?;
    let id = resolve_profile(c, Some(profile))?;
    if !organizer::profiles(c)?
        .iter()
        .any(|p| p.id == id && p.enabled)
    {
        return Err("方案已停用，请检查并启用后再预览".into());
    }
    for path in authorization {
        let known = organizer::roots(c)?;
        let contained = known
            .iter()
            .any(|r| core::authorized(Path::new(&r.path)).is_ok_and(|root| path.starts_with(root)));
        if !contained {
            if known_only {
                return Err("来源授权已变化，请重新检查投递范围".into());
            }
            c.execute(
                "INSERT OR IGNORE INTO roots VALUES(?1,?2,?3)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    path.to_string_lossy(),
                    path.file_name().unwrap_or_default().to_string_lossy()
                ],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    let roots = organizer::roots(c)?;
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let authorized: Vec<_> = roots
        .iter()
        .filter_map(|r| core::authorized(Path::new(&r.path)).ok().map(|p| (r, p)))
        .collect();
    let mut normalized = paths
        .iter()
        .map(std::fs::canonicalize)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    normalized.sort();
    normalized.dedup();
    let mut selected: Vec<PathBuf> = vec![];
    for path in normalized {
        if !selected.iter().any(|p| path.starts_with(p)) {
            selected.push(path);
        }
    }
    for canonical in selected {
        let root = authorized
            .iter()
            .filter(|(_, p)| canonical.starts_with(p))
            .max_by_key(|(_, p)| p.components().count())
            .map(|(r, _)| r)
            .ok_or("路径不在授权范围内")?;
        groups.entry(root.id.clone()).or_default().push(canonical);
    }
    if known_only {
        let profile = organizer::profiles(c)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("整理规则不存在")?;
        if groups.len() != 1
            || !groups
                .keys()
                .all(|root| profile.root_ids == [root.as_str()])
        {
            return Err("来源对应的独立规则已变化，请重新检查投递".into());
        }
    }
    let mut scans = vec![];
    let mut entries = 0;
    for (root_id, paths) in groups {
        let root = roots
            .iter()
            .find(|r| r.id == root_id)
            .ok_or("授权目录不存在")?;
        let scan = core::scan_selected(Path::new(&root.path), root_id, &paths, cancel)?;
        if scan.cancelled || !scan.warnings.is_empty() {
            return Err("扫描已取消或有路径无法完整读取，未生成本次预览".into());
        }
        entries += scan.entries.len();
        if entries > 100000 {
            return Err("输入合计超过100000项，请分批处理".into());
        }
        scans.push(scan);
    }
    let mut pages = Vec::with_capacity(scans.len());
    for scan in &scans {
        crate::freshness::store(c, scan, false)?;
        pages.push(organizer::create_preview(c, scan, &id)?);
    }
    Ok(pages)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_entry_origins_preserve_selected_unicode_paths_and_cannot_execute() {
        for (flag, origin) in [("--send-to", "sendTo"), ("--modern-menu", "modernMenu")] {
            let Invocation::Open { request, .. } = parse(
                vec![
                    flag.into(),
                    "--".into(),
                    r"D:\中文 & 空格\甲.txt".into(),
                    r"D:\中文\乙.txt".into(),
                ],
                Path::new(r"D:\"),
            )
            .unwrap() else {
                panic!("expected request")
            };
            assert_eq!(request.origin, origin);
            assert_eq!(request.paths.len(), 2);
            assert!(!request.headless);
            assert!(!request.confirm_read);
            assert!(parse(vec![flag.into(), "--execute".into()], Path::new(r"D:\")).is_err());
        }
    }
    #[test]
    fn chinese_cli_quotes_paths_and_rejects_execution() {
        let cwd = std::env::current_dir().unwrap();
        let args = [
            "preview",
            "--headless",
            "--confirm-read",
            "--profile",
            "办公方案",
            "--output",
            "新预览.json",
            "--",
            "中文 目录/文件.pdf",
        ]
        .map(OsString::from)
        .to_vec();
        let Invocation::Open { request, output } = parse(args, &cwd).unwrap() else {
            panic!()
        };
        assert!(request.headless);
        assert_eq!(request.profile.as_deref(), Some("办公方案"));
        assert_eq!(request.paths[0], cwd.join("中文 目录/文件.pdf"));
        assert_eq!(output, Some(cwd.join("新预览.json")));
        assert!(parse(vec!["--execute".into()], &cwd).is_err());
        assert!(parse(
            vec!["preview".into(), "--headless".into(), "file.pdf".into()],
            &cwd
        )
        .is_err());
        assert!(parse(vec!["--profile".into()], &cwd).is_err());
    }
    #[test]
    fn known_intake_requires_current_dedicated_root_without_creating_authorizations() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("known.pdf"), b"known").unwrap();
        std::fs::write(outside.path().join("unknown.pdf"), b"outside").unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        c.execute(
            "INSERT INTO roots VALUES('r',?1,'known')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        let rule = serde_json::json!({"id":"rule","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"归档","renameTemplate":"{name}"});
        c.execute("INSERT INTO rules VALUES('rule',?1)", [rule.to_string()])
            .unwrap();
        let dedicated = crate::profiles::make_dedicated(&mut c, "r", "default", "known").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(prepare_known(
            &mut c,
            &[outside.path().join("unknown.pdf")],
            &dedicated,
            &cancel
        )
        .is_err());
        assert!(
            prepare_known(&mut c, &[dir.path().join("known.pdf")], "default", &cancel).is_err()
        );
        let pages =
            prepare_known(&mut c, &[dir.path().join("known.pdf")], &dedicated, &cancel).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].batch.profile_id, dedicated);
        assert_eq!(organizer::roots(&c).unwrap().len(), 1);
        assert!(!dir.path().join("归档").exists());
        assert_eq!(
            std::fs::read(outside.path().join("unknown.pdf")).unwrap(),
            b"outside"
        );
    }
    #[test]
    fn selected_inputs_preview_only_and_keep_unselected_siblings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("选中.pdf"), b"selected").unwrap();
        std::fs::write(dir.path().join("未选中.pdf"), b"sibling").unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT,payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        organizer::init(&c).unwrap();
        let rule = serde_json::json!({"id":"rule","name":"PDF","enabled":true,"priority":100,"condition":{"type":"extension","value":"pdf"},"targetFolder":"归档","renameTemplate":"{name}"});
        c.execute("INSERT INTO rules VALUES('rule',?1)", [rule.to_string()])
            .unwrap();
        let pages = prepare(
            &mut c,
            &[dir.path().join("选中.pdf")],
            "默认方案",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].rows.len(), 1);
        assert_eq!(pages[0].rows[0].source, "选中.pdf");
        assert_eq!(organizer::roots(&c).unwrap()[0].access, "readOnly");
        assert!(!dir.path().join("归档").exists());
        // Granting write access and rebuilding an external preview must succeed using stored snapshot.
        let root_id = pages[0].batch.root_id.clone();
        organizer::set_access(&c, &root_id, "readWrite", true).unwrap();
        let rebuilt =
            organizer::rebuild_preview(&mut c, &pages[0].batch.id, Some(&pages[0].batch.token))
                .unwrap();
        assert_eq!(rebuilt.rows.len(), 1);
        assert_eq!(rebuilt.rows[0].state, "ready");
        assert_eq!(rebuilt.rows[0].source, "选中.pdf");
        let overlapping = prepare(
            &mut c,
            &[dir.path().to_path_buf(), dir.path().join("选中.pdf")],
            "default",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(overlapping.iter().map(|p| p.rows.len()).sum::<usize>(), 2);

        assert_eq!(
            std::fs::read(dir.path().join("未选中.pdf")).unwrap(),
            b"sibling"
        );
        assert!(prepare(
            &mut c,
            &[dir.path().join("不存在")],
            "default",
            &AtomicBool::new(false)
        )
        .is_err());
    }
}
