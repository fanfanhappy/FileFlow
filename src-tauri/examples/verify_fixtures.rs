//! Read-only verification of the generated fixture suite using the real scanner/planner.
use fileflow::core;

use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    scan_roots: Vec<ExpectedScan>,
    scenarios: Vec<Scenario>,
    invalid_rules: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpectedScan {
    path: String,
    files: u64,
    directories: usize,
    entries: usize,
    logical_bytes: u64,
    skipped: u64,
    categories: BTreeMap<String, u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scenario {
    name: String,
    root: String,
    rules: Vec<String>,
    expected_plan: Vec<ExpectedPlan>,
    expect_error: bool,
}
#[derive(Deserialize)]
struct ExpectedPlan {
    source: String,
    target: String,
    status: String,
}

fn relative(root: &Path, value: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = Path::new(value);
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err("fixture manifest contains an unsafe path".into());
    }
    Ok(root.join(path))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Usage: verify_fixtures <generated fixture directory>")?,
    );
    let root = core::authorized(&root)?;
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(
        root.join(".fileflow-test-support/manifest.json"),
    )?)?;
    let mut checks = 0;
    for expected in &manifest.scan_roots {
        let scan = core::scan_with_progress(
            &relative(&root, &expected.path)?,
            "fixture".into(),
            &AtomicBool::new(false),
            |_| {},
        )?;
        let total = scan.entries.first().ok_or("empty scan")?;
        assert_eq!(
            scan.entries.len(),
            expected.entries,
            "entries: {}",
            expected.path
        );
        assert_eq!(total.files, expected.files, "files: {}", expected.path);
        assert_eq!(
            total.size, expected.logical_bytes,
            "bytes: {}",
            expected.path
        );
        assert_eq!(scan.skipped, expected.skipped, "skipped: {}", expected.path);
        assert_eq!(
            scan.entries.iter().filter(|e| e.directory).count(),
            expected.directories,
            "directories: {}",
            expected.path
        );
        assert!(
            scan.warnings.is_empty(),
            "warnings in {}: {:?}",
            expected.path,
            scan.warnings
        );
        for (category, bytes) in &expected.categories {
            assert_eq!(
                total.categories.get(category).copied().unwrap_or(0),
                *bytes,
                "category: {} / {category}",
                expected.path
            );
        }
        println!(
            "PASS scan {}: {} files, {} bytes",
            expected.path, total.files, total.size
        );
        checks += 1;
    }
    for case in &manifest.scenarios {
        let folder = core::authorized(&relative(&root, &case.root)?)?;
        let scan =
            core::scan_with_progress(&folder, "fixture".into(), &AtomicBool::new(false), |_| {})?;
        let rules: Vec<core::Rule> = case
            .rules
            .iter()
            .map(|path| -> Result<_, Box<dyn std::error::Error>> {
                Ok(serde_json::from_slice(&std::fs::read(relative(
                    &root, path,
                )?)?)?)
            })
            .collect::<Result<_, _>>()?;
        let plan = core::plan(&scan, &rules, &folder);
        if case.expect_error {
            assert!(plan.is_err(), "expected planner error: {}", case.name);
        } else {
            let mut actual: Vec<_> = plan?
                .into_iter()
                .map(|p| (p.source, p.target, p.status))
                .collect();
            let mut expected: Vec<_> = case
                .expected_plan
                .iter()
                .map(|p| (p.source.clone(), p.target.clone(), p.status.clone()))
                .collect();
            actual.sort();
            expected.sort();
            assert_eq!(actual, expected, "plan: {}", case.name);
        }
        println!("PASS plan {}", case.name);
        checks += 1;
    }
    for path in &manifest.invalid_rules {
        let rule: core::Rule = serde_json::from_slice(&std::fs::read(relative(&root, path)?)?)?;
        assert!(
            core::validate_rule(&rule).is_err(),
            "invalid rule accepted: {path}"
        );
        checks += 1;
    }
    println!("PASS {checks} fixture checks (scanner + planner + invalid rules); no files mutated.");
    Ok(())
}
