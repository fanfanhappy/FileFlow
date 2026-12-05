"""Functional archive checks with an isolated Git tree and source directory.
SPDX-License-Identifier: GPL-3.0-only
"""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tarfile
from types import SimpleNamespace
import unittest
import zipfile

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("source_builder", ROOT / "tools/build_source.py")
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


class SourceArchiveTests(unittest.TestCase):
    def setUp(self):
        (ROOT / "work").mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix="source-archive-test-", dir=ROOT / "work")
        self.root = Path(self.temp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "--quiet", str(self.repo)], check=True)
        blob = subprocess.check_output(["git", "hash-object", "-w", "--stdin"], cwd=self.repo, input=b"editable source\n").decode().strip()
        self.ref = subprocess.check_output(["git", "mktree"], cwd=self.repo, input=f"100644 blob {blob}\tfile.txt\n".encode()).decode().strip()
        self.stage = self.root / "stage"
        self.stage.mkdir()
        snapshot = subprocess.check_output(["git", "archive", "--format=tar", self.ref], cwd=self.repo)
        with tarfile.open(fileobj=io.BytesIO(snapshot)) as archive:
            archive.extractall(self.stage, filter="data")
        (self.stage / "SOURCE-MANIFEST.json").write_text(json.dumps({"gitObject": self.ref}), "utf-8")
        self.options = SimpleNamespace(stage=str(self.stage), output=str(self.root / "FileFlow.zip"), ref=self.ref)
        self.original_project = builder.PROJECT
        builder.PROJECT = self.repo

    def tearDown(self):
        builder.PROJECT = self.original_project
        self.temp.cleanup()

    def test_old_dependency_timestamp_preserves_content_and_records_all_hashes(self):
        legacy = self.stage / "node_modules/example/legacy.js"
        legacy.parent.mkdir(parents=True)
        legacy.write_bytes(b"unmodified dependency source\n")
        os.utime(legacy, (1, 1))
        with contextlib.redirect_stdout(io.StringIO()):
            builder.make_archive(self.options)
        with zipfile.ZipFile(self.options.output) as archive:
            self.assertIsNone(archive.testzip())
            self.assertEqual(archive.read("FileFlow/node_modules/example/legacy.js"), legacy.read_bytes())
            self.assertGreaterEqual(archive.getinfo("FileFlow/node_modules/example/legacy.js").date_time[0], 1980)
            manifest = json.loads(archive.read("FileFlow/SOURCE-MANIFEST.json"))
            self.assertEqual(manifest["gitObject"], self.ref)
            self.assertEqual(manifest["files"]["node_modules/example/legacy.js"], hashlib.sha256(legacy.read_bytes()).hexdigest())

    def test_modified_first_party_source_is_rejected(self):
        (self.stage / "file.txt").write_bytes(b"changed without corresponding Git source")
        with self.assertRaisesRegex(ValueError, "differs from release Git"):
            builder.make_archive(self.options)
        self.assertFalse(Path(self.options.output).exists())

    def test_existing_archive_is_never_replaced(self):
        output = Path(self.options.output)
        output.write_bytes(b"keep existing artifact")
        with self.assertRaises(FileExistsError):
            builder.make_archive(self.options)
        self.assertEqual(output.read_bytes(), b"keep existing artifact")


if __name__ == "__main__":
    unittest.main()
