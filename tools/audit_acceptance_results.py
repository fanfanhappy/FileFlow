"""Read-only acceptance-record audit. Never changes the tester's verdicts or evidence."""
from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path


def cases_by_id(document: dict) -> dict:
    cases = document["cases"]
    if isinstance(cases, dict):
        return cases
    result = {case["id"]: case for case in cases}
    if len(result) != len(cases):
        raise ValueError("用例记录存在重复ID")
    return result


def audit(directory: Path) -> dict:
    raw = json.loads((directory / "results.json").read_text(encoding="utf-8-sig"))
    filled = json.loads((directory / "测试用例与记录_已回填.json").read_text(encoding="utf-8-sig"))
    results, catalogue = cases_by_id(raw), cases_by_id(filled)
    mismatches, false_checks, missing_evidence, coverage = [], [], [], []
    for case_id in sorted(results.keys() | catalogue.keys()):
        result, record = results.get(case_id), catalogue.get(case_id)
        if not result or not record or result.get("status") != record.get("status"):
            mismatches.append(case_id)
        if not result:
            continue
        if result.get("status") == "通过":
            false_checks.extend({"id": case_id, "check": check.get("name", "")}
                                for check in result.get("checks", []) if check.get("ok") is False)
        for evidence in result.get("evidence", []):
            name = evidence.replace("\\", "/").rsplit("/", 1)[-1]
            if not (directory / "evidence" / name).is_file():
                missing_evidence.append({"id": case_id, "file": name,
                                         "originalAvailable": Path(evidence).is_file()})
    # These are evidence gaps, not automatic changes to a tester's status.
    requirements = {
        "DU10": (["复制", "跨卷", "跨盘"], "缺少复制或跨卷移动的ADS保护检查记录"),
        "DU11": (["隔离"], "缺少取消后不可隔离的检查记录"),
        "CF19": (["重试", "未选择", "原选择", "范围"], "缺少取消后重试范围的检查记录"),
    }
    for case_id, (keywords, message) in requirements.items():
        result = results.get(case_id, {})
        names = " ".join(c.get("name", "") for c in result.get("checks", []))
        if result.get("status") == "通过" and not any(word in names for word in keywords):
            coverage.append({"id": case_id, "message": message})
    status_counts = dict(Counter(record.get("status", "未填写") for record in catalogue.values()))
    return {
        "counts": status_counts,
        "total": len(catalogue),
        "conclusive": status_counts.get("通过", 0) + status_counts.get("失败", 0),
        "statusMismatches": mismatches,
        "passedWithFalseChecks": false_checks,
        "missingArchivedEvidence": missing_evidence,
        "coverageReview": coverage,
        "historicalDefectEntries": len(raw.get("defects", [])),
        "currentlyFailedCases": [key for key, value in catalogue.items() if value.get("status") == "失败"],
        "note": "只读审计；阻塞不等于通过，历史缺陷条目不等于当前产品缺陷；覆盖提示仍需人工核对。",
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="核对两份实测JSON、检查项和归档证据，只输出审计结果")
    parser.add_argument("directory", type=Path, help="包含results.json和已回填用例JSON的报告目录")
    args = parser.parse_args()
    print(json.dumps(audit(args.directory), ensure_ascii=False, indent=2))
