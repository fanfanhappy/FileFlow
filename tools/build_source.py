"""Build a corresponding-source archive from an explicit Git snapshot, never the working tree.

Usage: --prepare --ref <commit-or-tree-sha> --vendor <cargo-vendor-dir> --stage <new-dir>
Then build in that isolated directory and run --archive --stage <dir> --output <new-zip>.
The script never deletes existing directories or includes local user databases/credentials.
SPDX-License-Identifier: GPL-3.0-only
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import zipfile

PROJECT = Path(__file__).resolve().parent.parent


def run(args, cwd=None):
    return subprocess.run(args, cwd=cwd or PROJECT, check=True, stdout=subprocess.PIPE).stdout


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def prepare(args):
    if not re.fullmatch(r"[a-fA-F0-9]{40}", args.ref or ""):
        raise ValueError("Use an exact Git commit or tree SHA")
    stage = Path(args.stage).resolve()
    stage.mkdir(parents=True, exist_ok=False)
    data = run(["git", "archive", "--format=tar", args.ref])
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        archive.extractall(stage, filter="data")
    version = json.loads((stage / "package.json").read_text("utf-8"))["version"]
    shutil.copytree(Path(args.vendor).resolve(), stage / "vendor", symlinks=True)
    (stage / ".cargo").mkdir(exist_ok=True)
    (stage / ".cargo/config.toml").write_text(
        '[source.crates-io]\nreplace-with = "vendored-sources"\n'
        '[source.vendored-sources]\ndirectory = "vendor"\n', encoding="utf-8")
    npm = shutil.which("npm.cmd" if os.name == "nt" else "npm")
    subprocess.run([npm, "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund"], cwd=stage, check=True)
    manifest = {"version": version, "gitObject": args.ref,
                "gitTree": run(["git", "rev-parse", args.ref + "^{tree}"]).decode().strip(),
                "scope": "Windows x64; first-party Git snapshot, Cargo vendor sources and locked npm package distributions",
                "sourceGuide": "docs/源码构建与分发.md"}
    (stage / "SOURCE-MANIFEST.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", "utf-8")
    print("Prepared isolated source snapshot:", stage, flush=True)


def make_archive(args):
    stage, output = Path(args.stage).resolve(), Path(args.output).resolve()
    if output.exists():
        raise FileExistsError("Refusing to replace an existing source archive")
    manifest_path = stage / "SOURCE-MANIFEST.json"
    manifest = json.loads(manifest_path.read_text("utf-8"))
    # A final commit may add only validated release documentation; update the exact snapshot separately.
    ref = args.ref or manifest["gitObject"]
    if not re.fullmatch(r"[a-fA-F0-9]{40}", ref):
        raise ValueError("Exact Git SHA required")
    snapshot = run(["git", "archive", "--format=tar", ref])
    with tarfile.open(fileobj=io.BytesIO(snapshot)) as archive:
        for member in archive.getmembers():
            if member.isfile():
                expected = archive.extractfile(member).read()
                local = stage / member.name
                if not local.is_file() or local.read_bytes() != expected:
                    raise ValueError("Prepared source differs from release Git snapshot: " + member.name)
    manifest["gitObject"] = ref
    manifest["gitTree"] = run(["git", "rev-parse", ref + "^{tree}"]).decode().strip()
    manifest["files"] = {}
    excluded = {"src-tauri/target", "native/fileflow-shell/target", "dist", "test-results", "playwright-report", "work", ".git"}
    paths = []
    for folder, dirs, files in os.walk(stage, followlinks=False):
        base = Path(folder)
        dirs[:] = sorted(d for d in dirs if (base / d).relative_to(stage).as_posix() not in excluded)
        for name in sorted(files):
            file = base / name
            relative = file.relative_to(stage).as_posix()
            if file.is_symlink():
                raise ValueError("Unexpected source archive symlink: " + relative)
            if relative == "SOURCE-MANIFEST.json":
                continue
            paths.append((file, relative))
    output.parent.mkdir(parents=True, exist_ok=True)
    # npm tarballs may preserve a 1970 timestamp; ZIP starts at 1980. Clamp metadata only.
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED, compresslevel=6, allowZip64=True, strict_timestamps=False) as archive:
        for file, relative in paths:
            info = zipfile.ZipInfo.from_file(file, "FileFlow/" + relative, strict_timestamps=False)
            info.compress_type = zipfile.ZIP_DEFLATED
            content_hash = hashlib.sha256()
            with file.open("rb") as source, archive.open(info, "w", force_zip64=True) as target:
                while chunk := source.read(1024 * 1024):
                    content_hash.update(chunk)
                    target.write(chunk)
            manifest["files"][relative] = content_hash.hexdigest()
        manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", "utf-8")
        archive.write(manifest_path, "FileFlow/SOURCE-MANIFEST.json")
    with zipfile.ZipFile(output) as archive:
        bad = archive.testzip()
        if bad:
            raise ValueError("Archive CRC mismatch: " + bad)
    print(json.dumps({"archive": str(output), "files": len(paths) + 1, "sha256": digest(output), "gitObject": ref}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", action="store_true")
    parser.add_argument("--archive", action="store_true")
    parser.add_argument("--ref")
    parser.add_argument("--stage", required=True)
    parser.add_argument("--vendor")
    parser.add_argument("--output")
    options = parser.parse_args()
    if options.prepare == options.archive:
        parser.error("Choose exactly one of --prepare or --archive")
    if options.prepare:
        prepare(options)
    else:
        make_archive(options)
