"""Read-only verification of generated FileFlow fixtures; never traverses junctions."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target')
    args = parser.parse_args()
    root = Path(args.target).resolve() if args.target else Path(__file__).resolve().parent.parent
    support = root / '.fileflow-test-support'
    failures = []
    checked = 0
    expected = set()
    for line in (support / 'baseline.jsonl').open(encoding='utf-8'):
        record = json.loads(line)
        relative = Path(record['path'])
        if relative.is_absolute() or '..' in relative.parts:
            raise SystemExit('Unsafe baseline path')
        path = root / relative
        expected.add(str(relative))
        try:
            current = root
            for component in relative.parts:
                current /= component
                info = current.lstat()
                if stat.S_ISLNK(info.st_mode) or getattr(info, 'st_file_attributes', 0) & 0x400:
                    raise ValueError('reparse point replaces generated path')
            if not stat.S_ISREG(info.st_mode):
                raise ValueError('no longer a regular file')
            if info.st_size != record['size'] or info.st_mtime_ns != record['mtimeNs']:
                raise ValueError('size or modified time changed')
            if (not bool(info.st_mode & stat.S_IWRITE)) != record['readonly']:
                raise ValueError('readonly attribute changed')
            h = hashlib.sha256()
            with path.open('rb') as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b''):
                    h.update(block)
            if h.hexdigest() != record['sha256']:
                raise ValueError('content changed')
            checked += 1
        except (OSError, ValueError) as error:
            failures.append(f'{relative}: {error}')
    def find_added(folder):
        with os.scandir(folder) as entries:
            for entry in entries:
                path = Path(entry.path)
                if path == support:
                    continue
                info = entry.stat(follow_symlinks=False)
                if entry.is_symlink() or getattr(info, 'st_file_attributes', 0) & 0x400:
                    continue
                if entry.is_dir(follow_symlinks=False):
                    yield from find_added(path)
                elif str(path.relative_to(root)) not in expected:
                    yield str(path.relative_to(root))
    failures.extend(f'Unexpected added file: {p}' for p in find_added(root))
    print(json.dumps(dict(root=str(root), checkedFiles=checked, failures=failures[:100],
                          failureCount=len(failures)), ensure_ascii=False, indent=2))
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
