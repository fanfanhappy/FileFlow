use crate::core::Entry;
use chrono::{Datelike, TimeZone};
use std::path::Path;

pub fn pattern_error(error: regex::Error) -> String {
    let detail = error.to_string();
    let reason = if detail.contains("unclosed character class") {
        "字符组缺少右方括号 ]"
    } else if detail.contains("unclosed group") {
        "分组缺少右括号 )"
    } else if detail.contains("unopened group") {
        "存在多余的右括号 )"
    } else if detail.contains("unrecognized escape") || detail.contains("incomplete escape") {
        "转义符无效或不完整，请检查反斜杠后的字符"
    } else if detail.contains("repetition") {
        "重复次数或量词格式无效"
    } else if detail.contains("look-around") || detail.contains("backreferences") {
        "暂不支持前后查找或反向引用，请改写匹配条件"
    } else if matches!(error, regex::Error::CompiledTooBig(_)) {
        "表达式过于复杂，请缩短或拆分条件"
    } else {
        "表达式语法无效，请检查括号、字符组和转义符"
    };
    format!("正则表达式无效：{reason}")
}

pub fn glob_matches(pattern: &str, value: &str) -> bool {
    glob_regex(pattern).is_ok_and(|r| r.is_match(value))
}
fn glob_regex(pattern: &str) -> Result<regex::Regex, String> {
    let mut expression = String::from("(?i)^");
    for c in pattern.chars() {
        match c {
            '*' => expression.push_str(".*"),
            '?' => expression.push('.'),
            _ => expression.push_str(&regex::escape(&c.to_string())),
        }
    }
    expression.push('$');
    regex::RegexBuilder::new(&expression)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|e| e.to_string())
}
// Compile expensive patterns once per preview, including inside compound conditions.
pub enum Matcher<'a> {
    All(Vec<Matcher<'a>>),
    Any(Vec<Matcher<'a>>),
    Not(Box<Matcher<'a>>),
    Pattern(regex::Regex),
    Leaf(&'a crate::core::Condition),
}
impl<'a> Matcher<'a> {
    pub fn new(condition: &'a crate::core::Condition) -> Result<Self, String> {
        use crate::core::Condition::*;
        Ok(match condition {
            All { conditions } => {
                Self::All(conditions.iter().map(Self::new).collect::<Result<_, _>>()?)
            }
            Any { conditions } => {
                Self::Any(conditions.iter().map(Self::new).collect::<Result<_, _>>()?)
            }
            Not { condition } => Self::Not(Box::new(Self::new(condition)?)),
            NameGlob { value } => Self::Pattern(glob_regex(value)?),
            NameRegex { value } => Self::Pattern(
                regex::RegexBuilder::new(value)
                    .case_insensitive(true)
                    .size_limit(1024 * 1024)
                    .build()
                    .map_err(pattern_error)?,
            ),
            _ => Self::Leaf(condition),
        })
    }
    pub fn evaluate(&self, entry: &Entry) -> crate::core::MatchOutcome {
        use crate::core::MatchOutcome;
        match self {
            Self::All(children) => {
                let mut indeterminate = false;
                for child in children {
                    match child.evaluate(entry) {
                        MatchOutcome::Unmatched => return MatchOutcome::Unmatched,
                        MatchOutcome::Indeterminate => indeterminate = true,
                        MatchOutcome::Matched => {}
                    }
                }
                if indeterminate {
                    MatchOutcome::Indeterminate
                } else {
                    MatchOutcome::Matched
                }
            }
            Self::Any(children) => {
                let mut indeterminate = false;
                for child in children {
                    match child.evaluate(entry) {
                        MatchOutcome::Matched => return MatchOutcome::Matched,
                        MatchOutcome::Indeterminate => indeterminate = true,
                        MatchOutcome::Unmatched => {}
                    }
                }
                if indeterminate {
                    MatchOutcome::Indeterminate
                } else {
                    MatchOutcome::Unmatched
                }
            }
            Self::Not(child) => match child.evaluate(entry) {
                MatchOutcome::Matched => MatchOutcome::Unmatched,
                MatchOutcome::Unmatched => MatchOutcome::Matched,
                MatchOutcome::Indeterminate => MatchOutcome::Indeterminate,
            },
            Self::Pattern(pattern) => {
                if pattern.is_match(&entry.name) {
                    MatchOutcome::Matched
                } else {
                    MatchOutcome::Unmatched
                }
            }
            Self::Leaf(condition) => crate::core::evaluate(condition, entry),
        }
    }
    pub fn matches(&self, entry: &Entry) -> bool {
        self.evaluate(entry) == crate::core::MatchOutcome::Matched
    }
}
fn tokens(
    template: &str,
    mut resolve: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let prefix = &rest[..start];
        if prefix.contains('}') {
            return Err("模板括号不匹配".into());
        }
        output.push_str(prefix);
        let tail = &rest[start + 1..];
        let end = tail.find('}').ok_or("模板缺少右括号")?;
        let mut parts = tail[..end].split('|');
        let key = parts.next().unwrap_or_default();
        if (key == "counter"
            || key == "seq"
            || key.starts_with("counter:")
            || key.starts_with("seq:"))
            && tail[..end].contains('|')
        {
            return Err("序号请使用 {counter:3} 格式，不支持附加修饰符".into());
        }
        let mut value = resolve(key)?;
        for modifier in parts {
            value = modify(value, modifier)?;
        }
        output.push_str(&value);
        rest = &tail[end + 1..];
    }
    if rest.contains('}') {
        return Err("模板括号不匹配".into());
    }
    output.push_str(rest);
    Ok(output)
}
pub fn template_example(template: &str) -> Result<String, String> {
    template_example_with(template, &std::collections::BTreeMap::new())
}
fn extract_sample_hints(
    c: &crate::core::Condition,
    ext: &mut Option<String>,
    file_type: &mut Option<String>,
    keyword: &mut Option<String>,
) {
    use crate::core::Condition;
    match c {
        Condition::Extension { value } => {
            if ext.is_none() {
                let clean = value.trim().trim_start_matches('.').to_ascii_lowercase();
                if !clean.is_empty() && clean.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                    *ext = Some(clean);
                }
            }
        }
        Condition::Extensions { values } => {
            if ext.is_none() {
                if let Some(first) = values
                    .iter()
                    .map(|v| v.trim().trim_start_matches('.').to_ascii_lowercase())
                    .find(|v| !v.is_empty() && v.chars().all(|ch| ch.is_ascii_alphanumeric()))
                {
                    *ext = Some(first);
                }
            }
        }
        Condition::FileType { value } => {
            if file_type.is_none() {
                *file_type = Some(value.clone());
            }
        }
        Condition::NameContains { value }
        | Condition::NameStartsWith { value }
        | Condition::NameEndsWith { value } => {
            if keyword.is_none() {
                let clean: String = value
                    .trim()
                    .chars()
                    .filter(|ch| {
                        !matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                    })
                    .take(16)
                    .collect();
                if !clean.is_empty() {
                    *keyword = Some(clean);
                }
            }
        }
        Condition::All { conditions } | Condition::Any { conditions } => {
            for item in conditions {
                extract_sample_hints(item, ext, file_type, keyword);
            }
        }
        _ => {}
    }
}

fn sample_entry_for_rule(rule: &crate::core::Rule) -> Result<Entry, String> {
    use crate::core;
    let mut hint_ext = None;
    let mut hint_type = None;
    let mut hint_kw = None;
    extract_sample_hints(&rule.condition, &mut hint_ext, &mut hint_type, &mut hint_kw);
    let uses_exif = rule.target_folder.contains("{exif_")
        || rule.rename_template.contains("{exif_")
        || rule.settings.actions.iter().any(|s| {
            s.target_folder
                .as_deref()
                .is_some_and(|t| t.contains("{exif_"))
                || s.rename_template
                    .as_deref()
                    .is_some_and(|t| t.contains("{exif_"))
        });

    let (folder, base_stem, ext, exif_date, exif_camera) = if uses_exif
        || hint_type.as_deref() == Some("image")
        || matches!(
            hint_ext.as_deref(),
            Some("jpg" | "jpeg" | "png" | "webp" | "heic")
        ) {
        let e = hint_ext.unwrap_or_else(|| "jpg".into());
        (
            "示例相册",
            "IMG_20260819",
            e,
            Some("2026-08-19".to_string()),
            Some("Sony A7M4".to_string()),
        )
    } else if hint_type.as_deref() == Some("video")
        || matches!(hint_ext.as_deref(), Some("mp4" | "mov" | "mkv" | "avi"))
    {
        (
            "示例视频",
            "项目录像",
            hint_ext.unwrap_or_else(|| "mp4".into()),
            None,
            None,
        )
    } else if hint_type.as_deref() == Some("audio")
        || matches!(hint_ext.as_deref(), Some("mp3" | "wav" | "flac" | "m4a"))
    {
        (
            "示例音乐",
            "会议录音",
            hint_ext.unwrap_or_else(|| "mp3".into()),
            None,
            None,
        )
    } else if hint_type.as_deref() == Some("archive")
        || matches!(hint_ext.as_deref(), Some("zip" | "7z" | "rar" | "tar"))
    {
        (
            "示例下载",
            "项目资料包",
            hint_ext.unwrap_or_else(|| "zip".into()),
            None,
            None,
        )
    } else if matches!(hint_ext.as_deref(), Some("exe" | "msi" | "dmg" | "iso")) {
        (
            "示例下载",
            "工具安装包",
            hint_ext.unwrap_or_else(|| "exe".into()),
            None,
            None,
        )
    } else if matches!(hint_ext.as_deref(), Some("xls" | "xlsx" | "csv")) {
        (
            "示例目录",
            "财务统计表",
            hint_ext.unwrap_or_else(|| "xlsx".into()),
            None,
            None,
        )
    } else {
        (
            "示例目录",
            "季度报告",
            hint_ext.unwrap_or_else(|| "pdf".into()),
            None,
            None,
        )
    };

    let stem = match hint_kw {
        Some(kw) if !kw.contains('.') => format!("{kw}_2026"),
        Some(kw) => kw.trim_end_matches(&format!(".{ext}")).to_string(),
        None => base_stem.to_string(),
    };
    let stem = if stem.is_empty() {
        base_stem.to_string()
    } else {
        stem
    };
    let name = format!("{stem}.{ext}");
    let path = format!("{folder}/{name}");
    let category = core::category(&ext);
    let mut entry: Entry = serde_json::from_value(serde_json::json!({
        "path": path,
        "parent": folder,
        "parentName": folder,
        "name": name,
        "extension": ext,
        "directory": false,
        "size": 153600,
        "files": 1,
        "modified": core::now(),
        "created": core::now(),
        "readonly": false,
        "category": category,
        "categories": {}
    }))
    .map_err(|e| e.to_string())?;
    entry.exif_date = exif_date;
    entry.exif_camera = exif_camera;
    Ok(entry)
}

#[derive(Clone, serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleHitSummary {
    pub rule_id: String,
    pub rule_name: String,
    pub enabled: bool,
    pub matched: usize,
    pub sample_files: Vec<String>,
}

#[derive(Clone, serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSimulation {
    pub root_id: String,
    pub root_name: String,
    pub total_files: usize,
    pub matched_files: usize,
    pub unmatched_files: usize,
    pub skipped: u64,
    pub scanned_at: u64,
    pub by_rule: Vec<RuleHitSummary>,
    pub unmatched_samples: Vec<String>,
}

/// Runs a pure read-only whole-profile dry-run against an authorized directory,
/// returning exact per-rule hit counts (following first-match-wins priority order)
/// and real unmatched file samples without mutating files or database state.
pub fn simulate_profile(
    root_path: &Path,
    root_id: &str,
    root_name: &str,
    rules: &[crate::core::Rule],
    include_special: bool,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<ProfileSimulation, String> {
    let mut scan =
        crate::core::scan_with_options(root_path, root_id.into(), cancel, include_special, |_| {})?;
    let mut active_rules: Vec<&crate::core::Rule> = rules
        .iter()
        .filter(|r| {
            r.enabled
                && (r.settings.source_root_ids.is_empty()
                    || r.settings.source_root_ids.iter().any(|id| id == root_id))
        })
        .collect();
    active_rules.sort_by_key(|r| std::cmp::Reverse(r.priority));
    let owned_active: Vec<crate::core::Rule> = active_rules.iter().map(|r| (*r).clone()).collect();
    crate::smart_meta::enrich_entries_for_rules(root_path, &mut scan.entries, &owned_active);

    let mut compiled = Vec::with_capacity(active_rules.len());
    for r in &active_rules {
        compiled.push((*r, Matcher::new(&r.condition)?));
    }

    let mut counts: std::collections::HashMap<String, (usize, Vec<String>)> =
        std::collections::HashMap::new();
    let mut total_files = 0usize;
    let mut matched_files = 0usize;
    let mut unmatched_files = 0usize;
    let mut unmatched_samples = Vec::new();

    let has_folder_rules = active_rules
        .iter()
        .any(|r| r.settings.subfolder_mode == crate::core::SubfolderMode::TopLevelWithFolders);
    let mut claimed_folders: std::collections::HashSet<String> = std::collections::HashSet::new();
    if has_folder_rules {
        for entry in scan
            .entries
            .iter()
            .filter(|e| e.directory && !e.path.is_empty() && e.parent.is_empty())
        {
            for (rule, matcher) in &compiled {
                if rule.applies_to_entry(entry) && matcher.matches(entry) {
                    total_files += 1;
                    matched_files += 1;
                    let slot = counts
                        .entry(rule.id.clone())
                        .or_insert_with(|| (0, Vec::new()));
                    slot.0 += 1;
                    if slot.1.len() < 5 {
                        slot.1.push(format!("{}/", entry.path));
                    }
                    claimed_folders.insert(entry.path.replace('\\', "/").to_lowercase());
                    break;
                }
            }
        }
    }

    for entry in scan.entries.iter().filter(|e| !e.directory) {
        if !claimed_folders.is_empty() {
            let norm = entry.path.replace('\\', "/").to_lowercase();
            if let Some(top) = norm.split('/').next() {
                if norm.contains('/') && claimed_folders.contains(top) {
                    continue;
                }
            }
        }
        total_files += 1;
        let mut hit = false;
        for (rule, matcher) in &compiled {
            if rule.applies_to_entry(entry) && matcher.matches(entry) {
                matched_files += 1;
                let slot = counts
                    .entry(rule.id.clone())
                    .or_insert_with(|| (0, Vec::new()));
                slot.0 += 1;
                if slot.1.len() < 5 {
                    slot.1.push(entry.path.clone());
                }
                hit = true;
                break;
            }
        }
        if !hit {
            unmatched_files += 1;
            if unmatched_samples.len() < 30 {
                unmatched_samples.push(entry.path.clone());
            }
        }
    }

    let mut ordered_all: Vec<&crate::core::Rule> = rules.iter().collect();
    ordered_all.sort_by_key(|r| std::cmp::Reverse(r.priority));
    let by_rule = ordered_all
        .into_iter()
        .map(|r| {
            let (matched, sample_files) = counts.remove(&r.id).unwrap_or_default();
            RuleHitSummary {
                rule_id: r.id.clone(),
                rule_name: r.name.clone(),
                enabled: r.enabled,
                matched,
                sample_files,
            }
        })
        .collect();

    Ok(ProfileSimulation {
        root_id: root_id.into(),
        root_name: root_name.into(),
        total_files,
        matched_files,
        unmatched_files,
        skipped: scan.skipped,
        scanned_at: scan.timestamp,
        by_rule,
        unmatched_samples,
    })
}

pub fn sample_paths(rule: &crate::core::Rule) -> Result<Vec<String>, String> {
    use crate::core::{self, Action};
    core::validate_rule(rule)?;
    let mut entry = sample_entry_for_rule(rule)?;
    let original = entry.clone();
    let steps = if rule.settings.actions.is_empty() {
        vec![crate::core::ActionStep {
            action: rule.settings.action.clone(),
            target_root_id: rule.settings.target_root_id.clone(),
            target_folder: Some(rule.target_folder.clone()),
            rename_template: Some(rule.rename_template.clone()),
        }]
    } else {
        rule.settings.actions.clone()
    };
    let mut result = vec![];
    for step in steps {
        if step.action == Action::Ignore {
            result.push("忽略后续处理".into());
            break;
        }
        if step.action == Action::Recycle {
            result.push("回收暂存 / 当前文件（执行后可撤销）".into());
            break;
        }
        let name = render_context(
            step.rename_template.as_deref().unwrap_or("{name}"),
            &entry,
            1,
            &rule.name,
            "示例方案",
            &rule.settings.variables,
            Some(&original),
        )?;
        let folder = if step.action == Action::Rename {
            entry.parent.clone()
        } else {
            render_context(
                step.target_folder.as_deref().unwrap_or("."),
                &entry,
                1,
                &rule.name,
                "示例方案",
                &rule.settings.variables,
                Some(&original),
            )?
        };
        let folder = if rule.settings.preserve_structure && step.action != Action::Rename {
            format!("{folder}/示例目录")
        } else {
            folder
        };
        entry.path = format!("{folder}/{name}");
        entry.parent = folder;
        entry.name = name;
        entry.extension = std::path::Path::new(&entry.name)
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        result.push(entry.path.clone());
    }
    Ok(result)
}
pub fn template_example_with(
    template: &str,
    variables: &std::collections::BTreeMap<String, String>,
) -> Result<String, String> {
    tokens(template, |token| match token {
        "filename" | "extension" | "created" | "modified" | "name" | "stem" | "ext" | "parent"
        | "subdir" | "category" | "rule" | "profile" | "exif_camera" => Ok("sample".into()),
        "year" | "exif_year" | "photo_year" => Ok("2026".into()),
        "month" | "day" | "exif_month" | "exif_day" | "photo_month" | "photo_day" => {
            Ok("01".into())
        }
        "date" | "exif_date" | "photo_date" => Ok("2026-01-01".into()),
        "counter" => Ok("001".into()),
        "seq" => Ok("1".into()),
        _ if token.starts_with("env:") => variables
            .get(&token[4..])
            .cloned()
            .ok_or_else(|| format!("未定义自定义变量：{}", &token[4..])),
        _ if token.starts_with("counter:") => {
            let width = token[8..].parse::<usize>().map_err(|_| "序号格式无效")?;
            if !(1..=9).contains(&width) {
                return Err("序号位数应为1至9".into());
            }
            Ok(format!("{:0width$}", 1))
        }
        _ if token.starts_with("seq:") => {
            let digits = token[4..]
                .parse::<usize>()
                .map_err(|_| "序号格式应为 {seq:3}")?;
            if !(1..=9).contains(&digits) {
                return Err("序号位数应为1至9".into());
            }
            Ok("1".repeat(digits))
        }
        _ => Err(format!("不支持模板变量 {{{token}}}")),
    })
}
pub fn render(
    template: &str,
    e: &Entry,
    sequence: usize,
    rule: &str,
    profile: &str,
) -> Result<String, String> {
    render_with(
        template,
        e,
        sequence,
        rule,
        profile,
        &std::collections::BTreeMap::new(),
    )
}
pub fn render_with(
    template: &str,
    e: &Entry,
    sequence: usize,
    rule: &str,
    profile: &str,
    variables: &std::collections::BTreeMap<String, String>,
) -> Result<String, String> {
    render_context(template, e, sequence, rule, profile, variables, None)
}
#[allow(clippy::too_many_arguments)]
pub fn render_context(
    template: &str,
    e: &Entry,
    sequence: usize,
    rule: &str,
    profile: &str,
    variables: &std::collections::BTreeMap<String, String>,
    original: Option<&Entry>,
) -> Result<String, String> {
    let normalized = e.path.replace('\\', "/");
    let path = Path::new(&normalized);
    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = if e.directory {
        std::borrow::Cow::Borrowed(e.name.as_str())
    } else {
        Path::new(&e.name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
    };
    let modified_date = || -> Result<chrono::DateTime<chrono::Local>, String> {
        chrono::Local
            .timestamp_opt(e.modified.unwrap_or(0) as i64, 0)
            .earliest()
            .ok_or_else(|| "修改日期无效".into())
    };
    tokens(template, |token| {
        Ok(match token {
            "name" => e.name.clone(),
            "filename" => {
                let target_entry = original.unwrap_or(e);
                if target_entry.directory {
                    target_entry.name.clone()
                } else {
                    Path::new(&target_entry.name)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                }
            }
            "stem" => stem.to_string(),
            "extension" => original.unwrap_or(e).extension.clone(),
            "ext" => e.extension.clone(),
            "created" => chrono::Local
                .timestamp_opt(e.created.ok_or("文件缺少创建时间，请重新扫描")? as i64, 0)
                .earliest()
                .ok_or("创建时间无效")?
                .format("%Y-%m-%d_%H-%M-%S")
                .to_string(),
            "modified" => {
                if e.modified.is_none() {
                    return Err("文件缺少修改时间，请重新扫描".into());
                }
                modified_date()?.format("%Y-%m-%d_%H-%M-%S").to_string()
            }
            "counter" => format!("{sequence:03}"),
            _ if token.starts_with("counter:") => {
                let width = token[8..].parse::<usize>().map_err(|_| "序号位数无效")?;
                if !(1..=9).contains(&width) {
                    return Err("序号位数应为1至9".into());
                }
                format!("{sequence:0width$}")
            }
            _ if token.starts_with("env:") => variables
                .get(&token[4..])
                .cloned()
                .ok_or("未定义自定义变量")?,
            "parent" if original.is_some() => original.unwrap().parent_name.clone(),
            "parent" if parent.as_os_str().is_empty() => e.parent_name.clone(),
            "parent" => parent
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            "subdir" => parent.to_string_lossy().to_string(),
            "category" => e.category.clone(),
            "rule" => rule.into(),
            "profile" => profile.into(),
            "year" => format!("{:04}", modified_date()?.year()),
            "month" => format!("{:02}", modified_date()?.month()),
            "day" => format!("{:02}", modified_date()?.day()),
            "date" => modified_date()?.format("%Y-%m-%d").to_string(),
            "exif_year" => e
                .exif_date
                .as_deref()
                .and_then(|d| d.get(0..4))
                .map(str::to_string)
                .unwrap_or_else(|| "未知年份".into()),
            "exif_month" => e
                .exif_date
                .as_deref()
                .and_then(|d| d.get(5..7))
                .map(str::to_string)
                .unwrap_or_else(|| "未知月份".into()),
            "exif_day" => e
                .exif_date
                .as_deref()
                .and_then(|d| d.get(8..10))
                .map(str::to_string)
                .unwrap_or_else(|| "未知日期".into()),
            "exif_date" => e.exif_date.clone().unwrap_or_else(|| "未知日期".into()),
            "exif_camera" => e.exif_camera.clone().unwrap_or_else(|| "未知相机".into()),
            "photo_year" => match e.exif_date.as_deref().and_then(|d| d.get(0..4)) {
                Some(v) => v.to_string(),
                None => format!("{:04}", modified_date()?.year()),
            },
            "photo_month" => match e.exif_date.as_deref().and_then(|d| d.get(5..7)) {
                Some(v) => v.to_string(),
                None => format!("{:02}", modified_date()?.month()),
            },
            "photo_day" => match e.exif_date.as_deref().and_then(|d| d.get(8..10)) {
                Some(v) => v.to_string(),
                None => format!("{:02}", modified_date()?.day()),
            },
            "photo_date" => match e.exif_date.clone() {
                Some(v) => v,
                None => modified_date()?.format("%Y-%m-%d").to_string(),
            },
            "seq" => sequence.to_string(),
            _ if token.starts_with("seq:") => {
                let width = token[4..].parse::<usize>().map_err(|_| "序号位数无效")?;
                if !(1..=9).contains(&width) {
                    return Err("序号位数应为1至9".into());
                }
                format!("{sequence:0width$}")
            }
            _ => return Err(format!("不支持变量 {{{token}}}")),
        })
    })
}

fn modify(value: String, modifier: &str) -> Result<String, String> {
    match modifier {
        "lower" => Ok(value.to_lowercase()),
        "upper" => Ok(value.to_uppercase()),
        "trim" => Ok(value.trim().to_string()),
        _ if modifier.starts_with("replace:") => {
            let (from, to) = modifier[8..]
                .split_once(':')
                .ok_or("替换格式应为 |replace:原字符:新字符")?;
            if from.is_empty() {
                return Err("替换原字符不能为空".into());
            }
            Ok(value.replace(from, to))
        }
        _ => Err(format!("不支持修饰符：{modifier}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_variables_modifiers_and_counter_validate() {
        let mut vars = std::collections::BTreeMap::new();
        vars.insert("项目".into(), "客户甲".into());
        assert_eq!(
            template_example_with(
                "{env:项目}/{filename|upper|replace:S:X}_{counter}.{extension}",
                &vars
            )
            .unwrap(),
            "客户甲/XAMPLE_001.sample"
        );
        assert!(template_example("{filename|replace::x}").is_err());
        assert!(template_example("{counter:10}").is_err());
        assert!(template_example("{env:UNKNOWN}").is_err());
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("IMG_20260812.jpg"), b"x").unwrap();
        let scan = crate::core::scan(
            root.path(),
            "root".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let e = scan.entries.iter().find(|e| !e.directory).unwrap();
        assert_eq!(
            render("{filename}_{counter}.{extension}", e, 1, "规则", "方案").unwrap(),
            "IMG_20260812_001.jpg"
        );
        let mut current = e.clone();
        current.name = "临时名.jpg".into();
        assert_eq!(
            render_context(
                "{filename}.{extension}",
                &current,
                1,
                "规则",
                "方案",
                &vars,
                Some(e)
            )
            .unwrap(),
            "IMG_20260812.jpg"
        );
    }
    #[test]
    fn globs_and_templates() {
        assert!(glob_matches("*.PDF", "file.pdf"));
        assert!(!glob_matches("a?.pdf", "a.pdf"));
        assert!(template_example("{year}/{month}/{seq:3}_{stem}.{ext}").is_ok());
        assert!(template_example("{unknown}").is_err());
        assert!(template_example("{seq:100}").is_err());
    }

    #[test]
    fn matcher_preserves_three_valued_logic_in_not_and_organizer_preview() {
        use crate::core::{Action, Condition, MatchOutcome, Rule};
        let dir = tempfile::tempdir().unwrap();
        let readable_miss = dir.path().join("normal.txt");
        let readable_hit = dir.path().join("invoice.txt");
        let unreadable = dir.path().join("locked.txt");
        std::fs::write(&readable_miss, "普通会议纪要").unwrap();
        std::fs::write(&readable_hit, "电子发票 2026").unwrap();
        std::fs::write(&unreadable, "机密发票").unwrap();

        let cond = Condition::Not {
            condition: Box::new(Condition::ContentContains {
                value: "发票".into(),
            }),
        };
        let matcher = Matcher::new(&cond).unwrap();

        let mut scan = crate::core::scan(
            dir.path(),
            "r1".into(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();

        // Remove `locked.txt` right after scan to simulate unreadable/vanished file during enrichment
        std::fs::remove_file(&unreadable).unwrap();

        let rule = Rule {
            id: "r_not_inv".into(),
            name: "非发票文本归档".into(),
            enabled: true,
            priority: 100,
            condition: cond.clone(),
            target_folder: "非发票".into(),
            rename_template: "{name}".into(),
            settings: crate::core::RuleSettings {
                profile_id: "default".into(),
                action: Action::Move,
                ..Default::default()
            },
        };
        crate::smart_meta::enrich_entries_for_rules(
            dir.path(),
            &mut scan.entries,
            std::slice::from_ref(&rule),
        );

        let e_miss = scan
            .entries
            .iter()
            .find(|e| e.name == "normal.txt")
            .unwrap();
        let e_hit = scan
            .entries
            .iter()
            .find(|e| e.name == "invoice.txt")
            .unwrap();
        let e_unreadable = scan
            .entries
            .iter()
            .find(|e| e.name == "locked.txt")
            .unwrap();

        // 1. Direct Matcher vs core::evaluate MUST agree 100%
        assert_eq!(matcher.evaluate(e_miss), MatchOutcome::Matched);
        assert!(matcher.matches(e_miss));
        assert_eq!(matcher.evaluate(e_hit), MatchOutcome::Unmatched);
        assert!(!matcher.matches(e_hit));
        assert_eq!(matcher.evaluate(e_unreadable), MatchOutcome::Indeterminate);
        assert!(!matcher.matches(e_unreadable));

        // 2. Compound All([Pattern, Not(ContentContains)]) MUST ALSO stay Indeterminate
        let compound = Condition::All {
            conditions: vec![
                Condition::NameGlob {
                    value: "*.txt".into(),
                },
                cond,
            ],
        };
        let compound_matcher = Matcher::new(&compound).unwrap();
        assert_eq!(
            compound_matcher.evaluate(e_unreadable),
            MatchOutcome::Indeterminate
        );
        assert!(!compound_matcher.matches(e_unreadable));
        assert!(compound_matcher.matches(e_miss));
        assert!(!compound_matcher.matches(e_hit));

        // 3. End-to-end organizer::create_preview MUST NOT select the unreadable file!
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);").unwrap();
        crate::organizer::init(&db).unwrap();
        db.execute(
            "INSERT INTO roots VALUES('r1',?1,'test')",
            [dir.path().to_string_lossy().as_ref()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO rules VALUES('r_not_inv',?1)",
            [serde_json::to_string(&rule).unwrap()],
        )
        .unwrap();
        let preview = crate::organizer::create_preview(&mut db, &scan, "default").unwrap();
        let matched_sources: Vec<&str> = preview
            .rows
            .iter()
            .filter(|op| op.rule == "非发票文本归档")
            .map(|op| op.source.as_str())
            .collect();
        assert_eq!(matched_sources, vec!["normal.txt"]);
    }

    #[test]
    fn sample_paths_adapts_to_rule_and_profile_simulate_tracks_first_match_precedence() {
        use crate::core::{Action, Condition, Rule, RuleSettings};
        let photo_rule = Rule {
            id: "r_photo".into(),
            name: "照片归档".into(),
            enabled: true,
            priority: 200,
            condition: Condition::FileType {
                value: "image".into(),
            },
            target_folder: "照片/{exif_year}/{exif_month}".into(),
            rename_template: "{name}".into(),
            settings: RuleSettings {
                profile_id: "default".into(),
                action: Action::Move,
                ..Default::default()
            },
        };
        let samples = sample_paths(&photo_rule).unwrap();
        assert_eq!(samples, vec!["照片/2026/08/IMG_20260819.jpg"]);

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.jpg"), b"img").unwrap();
        std::fs::write(dir.path().join("b.pdf"), b"pdf").unwrap();
        std::fs::write(dir.path().join("c.xyz"), b"other").unwrap();
        let pdf_rule = Rule {
            id: "r_pdf".into(),
            name: "PDF".into(),
            enabled: true,
            priority: 100,
            condition: Condition::Extension {
                value: "pdf".into(),
            },
            target_folder: "文档".into(),
            rename_template: "{name}".into(),
            settings: RuleSettings {
                profile_id: "default".into(),
                action: Action::Move,
                ..Default::default()
            },
        };
        let disabled_catchall = Rule {
            id: "r_off".into(),
            name: "已停用兜底".into(),
            enabled: false,
            priority: 500,
            condition: Condition::Always,
            target_folder: "其他".into(),
            rename_template: "{name}".into(),
            settings: RuleSettings {
                profile_id: "default".into(),
                action: Action::Move,
                ..Default::default()
            },
        };
        let sim = simulate_profile(
            dir.path(),
            "r1",
            "测试目录",
            &[photo_rule, pdf_rule, disabled_catchall],
            false,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(sim.total_files, 3);
        assert_eq!(sim.matched_files, 2);
        assert_eq!(sim.unmatched_files, 1);
        assert_eq!(sim.unmatched_samples, vec!["c.xyz"]);
        let pdf_hit = sim.by_rule.iter().find(|r| r.rule_id == "r_pdf").unwrap();
        assert_eq!(pdf_hit.matched, 1);
        assert_eq!(pdf_hit.sample_files, vec!["b.pdf"]);
    }

    #[test]
    fn exif_template_uses_explicit_unknown_placeholders_when_exif_missing() {
        use crate::core::Entry;
        let entry = Entry {
            path: "无EXIF截图.jpg".into(),
            parent: String::new(),
            parent_name: "图库".into(),
            name: "无EXIF截图.jpg".into(),
            extension: "jpg".into(),
            directory: false,
            size: 1024,
            files: 0,
            modified: Some(1_766_102_400), // 2025-12-19
            modified_ns: None,
            readonly: false,
            created: Some(1_766_102_400),
            hidden: false,
            system: false,
            category: "图片".into(),
            categories: Default::default(),
            download_url: None,
            exif_date: None,
            exif_camera: None,
            abs_path: None,
            download_url_unreadable: false,
            content_matches: Default::default(),
        };
        let target = render(
            "照片/{exif_year}/{exif_month}/{exif_day}/{exif_date}/{exif_camera}",
            &entry,
            1,
            "默认方案",
            "照片归档",
        )
        .unwrap();
        assert_eq!(target, "照片/未知年份/未知月份/未知日期/未知日期/未知相机");
    }
}
