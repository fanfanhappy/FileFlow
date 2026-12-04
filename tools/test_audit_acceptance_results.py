import json
from pathlib import Path
import tempfile
import unittest
from audit_acceptance_results import audit
from collect_acceptance_evidence import collect


class AcceptanceAuditTests(unittest.TestCase):
    def test_collect_verifies_hash_preserves_original_and_refuses_existing_destination(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            source = root / "old.txt"
            source.write_bytes(b"real CLI evidence")
            original = json.dumps({"cases": {"EN07": {"status": "通过", "evidence": [str(source)]}}})
            (root / "results.json").write_text(original, encoding="utf-8")
            (root / "测试用例与记录_已回填.json").write_text(json.dumps({"cases": [{"id": "EN07", "status": "通过"}]}), encoding="utf-8")
            output = root / "supplement"
            result = collect(root, output, [root])
            self.assertEqual((output / "old.txt").read_bytes(), source.read_bytes())
            self.assertEqual(result["entries"][0]["bytes"], len(b"real CLI evidence"))
            self.assertEqual((root / "results.json").read_text(encoding="utf-8"), original)
            with self.assertRaises(FileExistsError):
                collect(root, output, [root])

    def test_audit_preserves_verdicts_and_distinguishes_history_from_current_failures(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            records = {"DU10": {"status": "通过", "checks": [{"name": "查重跳过", "ok": True}],
                                "evidence": ["Z:/old/ADS.png"]}, "SC12": {"status": "失败"}}
            raw = json.dumps({"cases": records, "defects": [{"caseId": "DU10"}, {"caseId": "SC12"}]})
            filled = json.dumps({"cases": [{"id": key, "status": value["status"]} for key, value in records.items()]})
            (root / "results.json").write_text(raw, encoding="utf-8")
            (root / "测试用例与记录_已回填.json").write_text(filled, encoding="utf-8")
            report = audit(root)
            self.assertEqual(report["counts"], {"通过": 1, "失败": 1})
            self.assertEqual(report["currentlyFailedCases"], ["SC12"])
            self.assertEqual(report["historicalDefectEntries"], 2)
            self.assertEqual(report["missingArchivedEvidence"][0]["file"], "ADS.png")
            self.assertEqual(report["coverageReview"][0]["id"], "DU10")
            self.assertEqual((root / "results.json").read_text(encoding="utf-8"), raw)
            self.assertEqual((root / "测试用例与记录_已回填.json").read_text(encoding="utf-8"), filled)

    def test_mismatched_status_and_false_check_are_reported(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "results.json").write_text(json.dumps({"cases": {"A": {"status": "通过", "checks": [{"name": "内容核对", "ok": False}]}}}), encoding="utf-8")
            (root / "测试用例与记录_已回填.json").write_text(json.dumps({"cases": [{"id": "A", "status": "阻塞"}]}), encoding="utf-8")
            report = audit(root)
            self.assertEqual(report["statusMismatches"], ["A"])
            self.assertEqual(report["passedWithFalseChecks"], [{"id": "A", "check": "内容核对"}])
            self.assertEqual(report["conclusive"], 0)


if __name__ == "__main__":
    unittest.main()
