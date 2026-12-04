"""Collect missing evidence into a NEW supplement, without rewriting the original report."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import stat
from audit_acceptance_results import audit, cases_by_id


def collect(report: Path, destination: Path, allowed_roots: list[Path]) -> dict:
    allowed_roots = [root.resolve(strict=True) for root in allowed_roots]
    # Exclusive creation prevents overwriting an existing evidence directory.
    destination.mkdir(parents=True, exist_ok=False)
    findings = audit(report)
    results = cases_by_id(json.loads((report / "results.json").read_text(encoding="utf-8-sig")))
    wanted = {(item["id"], item["file"]) for item in findings["missingArchivedEvidence"]}
    entries = []
    for case_id, result in results.items():
        for original in result.get("evidence", []):
            filename = original.replace("\\", "/").rsplit("/", 1)[-1]
            if (case_id, filename) not in wanted:
                continue
            source = Path(original).resolve(strict=True)
            if not any(source.is_relative_to(root) for root in allowed_roots):
                raise ValueError(f"证据不在指定来源目录内：{filename}")
            metadata = source.stat()
            if not stat.S_ISREG(metadata.st_mode):
                raise ValueError(f"证据不是普通文件：{filename}")
            digest = hashlib.sha256(source.read_bytes()).hexdigest()
            target = destination / filename
            if target.exists():
                if hashlib.sha256(target.read_bytes()).hexdigest() != digest:
                    raise ValueError(f"同名证据内容冲突：{filename}")
            else:
                shutil.copyfile(source, target)
            if hashlib.sha256(target.read_bytes()).hexdigest() != digest:
                raise ValueError(f"证据复制校验失败：{filename}")
            entries.append({"caseId": case_id, "file": filename, "bytes": metadata.st_size, "sha256": digest})
    manifest = {"note": "原始报告未修改；补充归档原先已存在的证据，不代表重新测试或更改结论。", "entries": entries}
    (destination / "证据清单.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="从明确指定的来源目录补归档缺失证据；目标目录必须不存在")
    parser.add_argument("report", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--source-root", action="append", type=Path, required=True)
    args = parser.parse_args()
    result = collect(args.report, args.destination, args.source_root)
    print(f"已补归档{len(result['entries'])}条证据关联；原报告及测试状态保持不变。")
