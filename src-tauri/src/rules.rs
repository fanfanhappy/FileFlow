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
    pub fn matches(&self, entry: &Entry) -> bool {
        match self {
            Self::All(children) => children.iter().all(|c| c.matches(entry)),
            Self::Any(children) => children.iter().any(|c| c.matches(entry)),
            Self::Not(child) => !child.matches(entry),
            Self::Pattern(pattern) => pattern.is_match(&entry.name),
            Self::Leaf(condition) => crate::core::matches(condition, entry),
        }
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
pub fn sample_paths(rule: &crate::core::Rule) -> Result<Vec<String>, String> {
    use crate::core::{self, Action};
    core::validate_rule(rule)?;
    let mut entry:Entry=serde_json::from_value(serde_json::json!({"path":"示例目录/季度报告.pdf","parent":"示例目录","parentName":"示例目录","name":"季度报告.pdf","extension":"pdf","directory":false,"size":153600,"files":1,"modified":core::now(),"created":core::now(),"readonly":false,"category":"document","categories":{}})).map_err(|e|e.to_string())?;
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
        | "subdir" | "category" | "rule" | "profile" => Ok("sample".into()),
        "year" => Ok("2026".into()),
        "month" | "day" => Ok("01".into()),
        "date" => Ok("2026-01-01".into()),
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
    let stem = Path::new(&e.name)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let date = chrono::Local
        .timestamp_opt(e.modified.unwrap_or(0) as i64, 0)
        .single()
        .ok_or("修改日期无效")?;
    tokens(template, |token| {
        Ok(match token {
            "name" => e.name.clone(),
            "filename" => Path::new(&original.unwrap_or(e).name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            "stem" => stem.to_string(),
            "extension" => original.unwrap_or(e).extension.clone(),
            "ext" => e.extension.clone(),
            "created" => chrono::Local
                .timestamp_opt(e.created.ok_or("文件缺少创建时间，请重新扫描")? as i64, 0)
                .single()
                .ok_or("创建时间无效")?
                .format("%Y-%m-%d_%H-%M-%S")
                .to_string(),
            "modified" => {
                if e.modified.is_none() {
                    return Err("文件缺少修改时间，请重新扫描".into());
                }
                date.format("%Y-%m-%d_%H-%M-%S").to_string()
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
            "year" => format!("{:04}", date.year()),
            "month" => format!("{:02}", date.month()),
            "day" => format!("{:02}", date.day()),
            "date" => date.format("%Y-%m-%d").to_string(),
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
}
