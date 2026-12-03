"""Generate isolated, deterministic FileFlow metadata/preview fixtures. No dependencies."""
import argparse
import base64
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import time

CATEGORIES = {
    '音乐': {'mp3', 'wav', 'flac', 'aac'},
    '图片': {'jpg', 'jpeg', 'png', 'webp', 'gif', 'svg'},
    '视频': {'mp4', 'mov', 'mkv', 'avi'},
    '文档': {'pdf', 'doc', 'docx', 'txt', 'xlsx', 'md', 'csv'},
}


def category(ext):
    return next((name for name, extensions in CATEGORIES.items() if ext.lower() in extensions), '其他')


def stats(folder):
    result = dict(files=0, directories=1, entries=1, logicalBytes=0, skipped=0,
                  categories={name: 0 for name in [*CATEGORIES, '其他']})
    def visit(path):
        with os.scandir(path) as children:
            for child in children:
                info = child.stat(follow_symlinks=False)
                attrs = getattr(info, 'st_file_attributes', 0)
                if child.is_symlink() or attrs & 0x406 or child.name.startswith('.'):
                    result['skipped'] += 1
                    continue
                result['entries'] += 1
                if child.is_dir(follow_symlinks=False):
                    result['directories'] += 1
                    visit(child.path)
                else:
                    result['files'] += 1
                    result['logicalBytes'] += info.st_size
                    result['categories'][category(Path(child.name).suffix[1:])] += info.st_size
    visit(folder)
    return result


def visible_files(folder):
    with os.scandir(folder) as children:
        for child in children:
            info = child.stat(follow_symlinks=False)
            if child.is_symlink() or getattr(info, 'st_file_attributes', 0) & 0x406 or child.name.startswith('.'):
                continue
            if child.is_dir(follow_symlinks=False):
                yield from visible_files(Path(child.path))
            else:
                yield Path(child.path)


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', default=r'D:\AI_Work\FileFlow_Test')
    args = parser.parse_args()
    root = Path(args.target).resolve()
    if root.exists() and (not root.is_dir() or any(root.iterdir())):
        raise SystemExit(f'Refusing to overwrite non-empty destination: {root}. Use a new empty directory.')
    root.mkdir(parents=True, exist_ok=True)
    support = root / '.fileflow-test-support'
    support.mkdir()
    rules_dir = support / 'rules'
    rules_dir.mkdir()
    cases = []
    capabilities = {}

    def write(relative, size=128, content=None):
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        data = content if isinstance(content, bytes) else (content or 'FileFlow synthetic metadata fixture. Do not execute.\n').encode('utf-8')
        with path.open('xb') as stream:
            while size:
                chunk = data[:min(size, len(data))]
                stream.write(chunk)
                size -= len(chunk)
        os.utime(path, (1704067200, 1704067200))
        return path

    def junction(link, target):
        result = subprocess.run(['cmd', '/c', 'mklink', '/J', str(link), str(target)], capture_output=True)
        if result.returncode:
            raise RuntimeError(f'Junction creation failed: {link}: {result.stderr!r}')

    def rule(name, condition, target='归档', rename='{stem}.{ext}', priority=100, enabled=True):
        return dict(id=f'fixture-{len(cases)+1}-{priority}', name=name, enabled=enabled, priority=priority,
                    condition=condition, targetFolder=target, renameTemplate=rename)

    def add_case(name, files, rules, expected, error=False):
        folder = root / '03_规则预览' / name
        folder.mkdir(parents=True)
        for name_, size in files:
            write(str(folder.relative_to(root) / name_), size)
        records = []
        for index, item in enumerate(rules, 1):
            item['id'] = f'{name}-{index}'
            path = rules_dir / f'{name}-{index}.json'
            path.write_text(json.dumps(item, ensure_ascii=False, indent=2), encoding='utf-8')
            records.append(str(path.relative_to(root)))
        cases.append(dict(name=name, root=str(folder.relative_to(root)), rules=records,
                          expectedPlan=expected, expectError=error))
        return folder

    print(f'Generating fixtures in {root}', flush=True)
    extensions = {**CATEGORIES, '其他': {'zip', '7z', 'exe', 'dll', 'bin', 'dat', 'unknown', 'tar'}}
    for name, exts in extensions.items():
        for i, ext in enumerate(sorted(exts)):
            write(f'01_基础分类/{name}/sample_{i:02d}.{ext}', 1024 * (i + 1))
    for name in ['零字节.txt', 'README', '财务报表 2026（终版）.PDF', '照片 📷.png', 'café.txt',
                 'café.txt', 'report.v1.final.docx', '名字带空格 and & apostrophe\'.txt',
                 'résumé_日本語_한국어.md', '前导 空格 .csv', 'a' * 150 + '.txt']:
        write(f'02_文件名与层级/{name}', 0 if name == '零字节.txt' else 257)
    for i in range(12):
        write(f'02_文件名与层级/空格目录 {i:02d}/同名文件.txt', 200 + i)
    (root / '02_文件名与层级/空目录/嵌套空目录').mkdir(parents=True)
    deep = '/'.join(f'L{i:02d}' for i in range(1, 33))
    write(f'02_文件名与层级/深层目录/{deep}/deep.txt', 512)

    ext = lambda value: dict(type='extension', value=value)
    contains = lambda value: dict(type='nameContains', value=value)
    all_ = lambda *conditions: dict(type='all', conditions=list(conditions))
    item = lambda source, target, status='仅预览': dict(source=source, target=target, status=status)
    add_case('01_扩展名忽略大小写', [('report.PDF', 100), ('notes.txt', 80), ('photo.png', 60)],
             [rule('TEST01 PDF分类', ext('pdf'))], [item('report.PDF', '归档\\report.pdf')])
    add_case('02_AND_OR_NOT组合', [('研究报告.pdf', 100), ('论文.pdf', 90), ('研究草稿.pdf', 80), ('研究说明.txt', 70)],
             [rule('TEST02 研究归档', all_(ext('pdf'), dict(type='any', conditions=[contains('研究'), contains('论文')]),
                    dict(type='not', condition=contains('草稿'))))],
             [item('研究报告.pdf', '归档\\研究报告.pdf'), item('论文.pdf', '归档\\论文.pdf')])
    add_case('03_大小严格大于边界', [('below.dat', 1023), ('equal.dat', 1024), ('above.dat', 1025)],
             [rule('TEST03 大于1024字节', dict(type='sizeGreater', value=1024))], [item('above.dat', '归档\\above.dat')])
    add_case('04_优先级首次命中', [('研究报告.pdf', 100), ('普通报告.pdf', 100)],
             [rule('TEST04 优先研究', contains('研究'), '研究', priority=200), rule('TEST04 普通PDF', ext('pdf'), '文档', priority=10)],
             [item('研究报告.pdf', '研究\\研究报告.pdf'), item('普通报告.pdf', '文档\\普通报告.pdf')])
    add_case('05_目标已存在', [('incoming.pdf', 100), ('归档/report.pdf', 123)],
             [rule('TEST05 已有目标', contains('incoming'), rename='report.pdf')],
             [item('incoming.pdf', '归档\\report.pdf', '目标已存在')])
    add_case('06_计划内目标重名', [('a.pdf', 100), ('b.pdf', 100)],
             [rule('TEST06 固定文件名冲突', ext('pdf'), rename='report.pdf')],
             [item(n, '归档\\report.pdf', '计划内目标冲突') for n in ['a.pdf', 'b.pdf']])
    add_case('07_目标大小写冲突', [('A/Report.pdf', 100), ('B/report.pdf', 100)],
             [rule('TEST07 大小写冲突', ext('pdf'))],
             [item('A\\Report.pdf', '归档\\Report.pdf', '计划内目标冲突'), item('B\\report.pdf', '归档\\report.pdf', '计划内目标冲突')])
    add_case('08_停用规则', [('report.pdf', 100)], [rule('TEST08 停用不匹配', ext('pdf'), enabled=False)], [])
    add_case('09_模板保留多点文件名', [('季度总结.v2.PDF', 100)],
             [rule('TEST09 前缀模板', ext('pdf'), rename='归档_{stem}.{ext}')],
             [item('季度总结.v2.PDF', '归档\\归档_季度总结.v2.pdf')])
    add_case('10_无扩展名模板错误', [('README', 100)],
             [rule('TEST10 无扩展名尾点', contains('README'))], [], error=True)
    outside = support / 'outside-authorized-case'
    outside.mkdir()
    (outside / 'DO_NOT_SCAN.txt').write_text('Outside the case root. Must not be traversed.', encoding='utf-8')
    case = add_case('11_目标含目录联接', [('incoming.pdf', 100)],
                    [rule('TEST11 联接目标拒绝', ext('pdf'), target='归档链接')],
                    [item('incoming.pdf', '归档链接\\incoming.pdf', '路径含重解析点')])
    junction(case / '归档链接', outside)
    add_case('12_无匹配结果', [('photo.png', 100), ('notes.txt', 100)], [rule('TEST12 不应命中', ext('pdf'))], [])

    safety = root / '04_安全与属性'
    safety.mkdir()
    write('04_安全与属性/正常文件.txt', 64)
    write('04_安全与属性/.dot-hidden.txt', 64)
    write('04_安全与属性/.隐藏目录/不应扫描.txt', 64)
    hidden = write('04_安全与属性/隐藏属性.txt', 64)
    system = write('04_安全与属性/系统属性.txt', 64)
    readonly = write('04_安全与属性/只读属性.txt', 64)
    os.chmod(readonly, stat.S_IREAD)
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.SetFileAttributesW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint32]
    kernel.SetFileAttributesW.restype = ctypes.c_int
    for path, attribute in [(hidden, 2), (system, 4)]:
        if not kernel.SetFileAttributesW(str(path), attribute):
            raise ctypes.WinError(ctypes.get_last_error())
    junction(safety / '外部目录联接_应跳过', outside)
    junction(safety / '循环联接_应跳过', safety)
    old = write('04_安全与属性/旧修改日期.txt', 64)
    os.utime(old, (946684800, 946684800))

    large = write('05_容量对比/普通_1MiB.bin', 1024 * 1024)
    write('05_容量对比/普通_8MiB.mp4', 8 * 1024 * 1024)
    write('05_容量对比/普通_16MiB.zip', 16 * 1024 * 1024)
    sparse = root / '05_容量对比/稀疏_1GiB.bin'
    try:
        import msvcrt
        from ctypes import wintypes
        kernel.DeviceIoControl.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.c_void_p,
                                          wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD,
                                          ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p]
        kernel.DeviceIoControl.restype = wintypes.BOOL
        with sparse.open('xb') as stream:
            returned = wintypes.DWORD()
            if not kernel.DeviceIoControl(msvcrt.get_osfhandle(stream.fileno()), 0x900C4,
                                          None, 0, None, 0, ctypes.byref(returned), None):
                raise ctypes.WinError(ctypes.get_last_error())
            stream.truncate(1024 ** 3)
        capabilities['sparse1GiB'] = True
    except OSError as error:
        capabilities['sparse1GiB'] = str(error)
        # Never expand a failed sparse file to 1 GiB; leave its actual size in manifest.
    capabilities['junctions'] = True

    for folder, groups, per_group in [('06_性能_一万文件', 100, 100), ('07_性能_五万文件', 200, 250)]:
        print(f'Generating {folder}: {groups * per_group:,} files', flush=True)
        exts = ['pdf', 'jpg', 'mp4', 'mp3', 'zip', 'txt', 'png', 'dat']
        sizes = [0, 128, 512, 1024, 2048, 4096, 8192, 64]
        for group in range(groups):
            for index in range(per_group):
                slot = (group * per_group + index) % len(exts)
                write(f'{folder}/batch_{group:03d}/file_{index:04d}.{exts[slot]}', sizes[slot])
            if (group + 1) % 50 == 0:
                print(f'  {group + 1}/{groups} batches complete', flush=True)

    # Invalid rule configurations are data only; never passed to a file executor.
    invalids = []
    base = rule('TEST invalid', ext('pdf'))
    modifications = [
        ('空规则名称', {'name': ''}), ('空ID', {'id': ''}),
        ('父目录越界', {'targetFolder': '../outside'}), ('绝对路径', {'targetFolder': 'C:\\outside'}),
        ('UNC路径', {'targetFolder': '\\\\server\\share'}), ('保留设备名', {'targetFolder': 'CON'}),
        ('非法字符', {'targetFolder': 'bad:name'}), ('结尾空格', {'targetFolder': 'folder '}),
        ('目标结尾点', {'targetFolder': 'folder.'}), ('未知模板变量', {'renameTemplate': '{unknown}_{stem}.{ext}'}),
        ('命名含子目录', {'renameTemplate': 'sub/{stem}.{ext}'}),
        ('空AND条件组', {'condition': {'type': 'all', 'conditions': []}}),
        ('空OR条件组', {'condition': {'type': 'any', 'conditions': []}}),
        ('空匹配值', {'condition': ext('')}),
    ]
    nested = ext('pdf')
    for _ in range(18):
        nested = dict(type='not', condition=nested)
    modifications.append(('嵌套过深', {'condition': nested}))
    for index, (name, change) in enumerate(modifications, 1):
        bad = {**base, **change}
        path = rules_dir / f'INVALID-{index:02d}-{name}.json'
        path.write_text(json.dumps(bad, ensure_ascii=False, indent=2), encoding='utf-8')
        invalids.append(str(path.relative_to(root)))

    readme = root / '测试说明.md'
    readme.write_text('''# FileFlow 测试数据

本目录所有样本均为生成的测试数据。大多数扩展名文件仅供元数据扫描，内容不是真实 PDF、音视频或程序，勿作为真实文档打开或运行。

## 推荐测试顺序

1. 选择 `01_基础分类` 扫描：核对音乐、图片、视频、文档和其他分类。
2. 选择 `02_文件名与层级`：测试中文、Unicode、空格、长文件名、32 层目录、空目录、同名文件和零字节文件。
3. 逐个选择 `03_规则预览` 的用例子目录，按下方说明加载规则，核对预览。
4. 选择 `04_安全与属性`：正常/只读/旧日期文件应显示；隐藏、系统、点文件和目录联接应跳过。
5. 选择 `05_容量对比`：核对按文件逻辑大小统计。1 GiB 样本在支持时使用稀疏文件，不等于真实占用 1 GiB 磁盘。
6. 先扫描 `06_性能_一万文件`，再扫描 `07_性能_五万文件`，记录总耗时；可重复扫描比较缓存影响。扫描时可测试取消，取消结果不应允许生成整理预览。
7. 也可选择本测试总目录一次扫描；总项数低于当前 100,000 项上限。测试支持目录默认隐藏于扫描（名称以点开头）。

## 规则用例如何使用

打开 `.fileflow-test-support/rules`，将对应有效 JSON 文件的完整内容复制到 FileFlow「规则管理 → 高级 JSON」并保存。当前不支持直接导入规则文件。
每个用例独立测试：先停用其他规则，再启用此用例规则；优先级用例需要同时保存并启用两条规则。第 08 用例的规则应保持停用。
必须选择该用例自身的目录扫描，不能用整个「03_规则预览」代替。预期目标路径均相对于所选用例目录。
`INVALID-*` 为 15 个应被拒绝保存的非法配置，不要把它们当作正常规则。
规则预览第 10 用例是有效规则但生成文件名无效，应显示错误；第 11 用例目标含目录联接，应显示路径风险。
逐条预期源路径、目标路径、状态及精确扫描统计在 `.fileflow-test-support/manifest.json`；易读表格在同目录「预期结果.md」。

## 安全与复用

只测试扫描和预览，不启用移动、重命名、删除。目录联接只指向本套件自己生成的测试目录，包含一个自指联接，用于验证不会无限递归。
扫描和预览后可用 Python 运行 `.fileflow-test-support/verify_unchanged.py`，核对生成样本的文件名、大小、SHA-256、修改时间和只读属性没有改变。
重复生成请使用新的空目录：`python .fileflow-test-support/generate_test_data.py --target D:\\AI_Work\\FileFlow_Test_2`。生成器拒绝覆盖非空目录。
本次不创建权限拒绝 ACL、100,000 项超限或超过 128 层的样本，以便整个测试目录能完成正常扫描。重复内容检测尚未实现，不把同内容样本算作已支持的功能。
''', encoding='utf-8')
    shutil.copyfile(__file__, support / 'generate_test_data.py')
    verifier = Path(__file__).with_name('verify_test_data.py')
    shutil.copyfile(verifier, support / 'verify_unchanged.py')
    manifest = dict(schemaVersion=1, generatedAt=time.strftime('%Y-%m-%d %H:%M:%S'),
                    root=str(root), capabilities=capabilities, scenarios=cases, invalidRules=invalids)
    manifest['scanRoots'] = [dict(path='.', **stats(root))]
    for folder in sorted(root.iterdir()):
        if folder.is_dir() and not folder.name.startswith('.'):
            manifest['scanRoots'].append(dict(path=folder.name, **stats(folder)))
    for case in cases:
        manifest['scanRoots'].append(dict(path=case['root'], **stats(root / case['root'])))
    (support / 'manifest.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding='utf-8')
    lines = ['# 预期结果', '', '扫描目录中的文件夹数包含所选根目录；大小是文件逻辑大小。', '',
             '| 目录 | 文件数 | 文件夹数 | 跳过项 | 字节数 |', '|---|---:|---:|---:|---:|']
    for record in manifest['scanRoots']:
        lines.append(f"| {record['path']} | {record['files']} | {record['directories']} | {record['skipped']} | {record['logicalBytes']} |")
    lines += ['', '## 规则预览', '', '| 用例 | 预期计划条数 | 状态 |', '|---|---:|---|']
    for case in cases:
        status = '生成文件名无效（应报错）' if case['expectError'] else '、'.join(sorted({p['status'] for p in case['expectedPlan']})) or '没有命中'
        lines.append(f"| {case['name']} | {len(case['expectedPlan'])} | {status} |")
    lines += ['', '规则仅用于预览；全部用例运行后，文件仍应位于原路径，目标目录不应被创建。']
    (support / '预期结果.md').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    print('Writing immutable-content baseline…', flush=True)
    with (support / 'baseline.jsonl').open('w', encoding='utf-8') as stream:
        # All regular files, including hidden samples; never traverse junctions.
        def walk_all(folder):
            with os.scandir(folder) as children:
                for entry in children:
                    info = entry.stat(follow_symlinks=False)
                    if entry.is_symlink() or getattr(info, 'st_file_attributes', 0) & 0x400:
                        continue
                    path = Path(entry.path)
                    if path == support:
                        continue
                    if entry.is_dir(follow_symlinks=False):
                        yield from walk_all(path)
                    else:
                        yield path, info
        count = 0
        for path, info in walk_all(root):
            stream.write(json.dumps(dict(path=str(path.relative_to(root)), size=info.st_size,
                             sha256=digest(path), mtimeNs=info.st_mtime_ns,
                             readonly=not bool(info.st_mode & stat.S_IWRITE)), ensure_ascii=False) + '\n')
            count += 1
    print(json.dumps(dict(target=str(root), scan=manifest['scanRoots'][0], baselineFiles=count,
                          previewCases=len(cases), invalidRules=len(invalids), capabilities=capabilities),
                     ensure_ascii=False, indent=2), flush=True)


if __name__ == '__main__':
    main()
