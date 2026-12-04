"""Create manual acceptance materials only. Never launch FileFlow or run product tests.

Every run creates a fresh directory. Existing user data is never overwritten or deleted.
All generated cases begin with status 未执行. Expected results are specifications, not observations.
"""
from __future__ import annotations

import argparse
import copy
import ctypes
import datetime as dt
import hashlib
import html
import io
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import uuid
import wave
import zipfile

from generate_real_test_data import pdf, png

TZ = dt.timezone(dt.timedelta(hours=8))
VERSION = "1.8.0"
CASES: list[dict] = []


def case(cid, module, title, group, steps, expected, *, priority="P1", pre="完成通用前置；只操作该场景资料；关闭其他监控。", rule=None, category="正常/回归"):
    CASES.append(dict(id=cid, module=module, title=title, fixture=group, priority=priority,
                      precondition=pre, rule=rule, steps=steps, expected=expected,
                      category=category, status="未执行", actual="", evidence="", tester="", testedAt=""))


def native(path: Path) -> str:
    value = str(path.absolute())
    if os.name == "nt" and not value.startswith("\\\\?\\"):
        return "\\\\?\\" + value if not value.startswith("\\\\") else "\\\\?\\UNC\\" + value[2:]
    return value


def metadata(path: Path, created: float, modified: float, attrs: int):
    os.utime(native(path), (modified, modified))
    if os.name != "nt":
        return
    from ctypes import wintypes as wt
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateFileW.argtypes = [wt.LPCWSTR, wt.DWORD, wt.DWORD, ctypes.c_void_p, wt.DWORD, wt.DWORD, wt.HANDLE]
    kernel.CreateFileW.restype = wt.HANDLE
    kernel.SetFileTime.argtypes = [wt.HANDLE, ctypes.POINTER(wt.FILETIME), ctypes.c_void_p, ctypes.POINTER(wt.FILETIME)]
    kernel.SetFileTime.restype = wt.BOOL
    kernel.CloseHandle.argtypes = [wt.HANDLE]
    kernel.SetFileAttributesW.argtypes = [wt.LPCWSTR, wt.DWORD]
    kernel.SetFileAttributesW.restype = wt.BOOL
    def ft(seconds):
        value = int((seconds + 11644473600) * 10_000_000)
        return wt.FILETIME(value & 0xFFFFFFFF, value >> 32)
    handle = kernel.CreateFileW(native(path), 0x100, 7, None, 3, 0x80, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        birth, change = ft(created), ft(modified)
        if not kernel.SetFileTime(handle, ctypes.byref(birth), None, ctypes.byref(change)):
            raise ctypes.WinError(ctypes.get_last_error())
    finally:
        kernel.CloseHandle(handle)
    if not kernel.SetFileAttributesW(native(path), 0x20 | attrs):
        raise ctypes.WinError(ctypes.get_last_error())


class Materials:
    def __init__(self, root: Path, now: dt.datetime):
        self.root, self.now = root, now
        self.files: list[dict] = []
        self.groups: dict[str, str] = {}
        self.capabilities: list[dict] = []
        self.empty_dirs: list[str] = []
        self.packages: dict[str, dict] = {}
        self.root.mkdir(parents=True, exist_ok=False)
        self.support = root / "00_说明与规则包"
        self.support.mkdir()

    def group(self, key, title):
        folder = f"{key}_{title}"
        self.groups[key] = folder
        for child in ("输入", "目标", "记录"):
            Path(native(self.root / folder / child)).mkdir(parents=True, exist_ok=False)
        return key

    def file(self, group, relative, data=b"", *, size=None, age=0, created_age=None, attrs=0, role="sample"):
        path = self.root / self.groups[group] / relative
        Path(native(path.parent)).mkdir(parents=True, exist_ok=True)
        if isinstance(data, str): data = data.encode("utf-8")
        size = len(data) if size is None else size
        if size < len(data): raise ValueError("payload exceeds fixture size")
        digest = hashlib.sha256()
        with open(native(path), "xb") as stream:
            stream.write(data); digest.update(data)
            remaining = size - len(data)
            block = b"\x5a" * (1024 * 1024)
            while remaining:
                chunk = block[:min(remaining, len(block))]
                stream.write(chunk); digest.update(chunk); remaining -= len(chunk)
        modified = (self.now - dt.timedelta(days=age)).timestamp() - 2
        created = (self.now - dt.timedelta(days=created_age if created_age is not None else age)).timestamp() - 2
        metadata(path, created, modified, attrs)
        stat = os.stat(native(path), follow_symlinks=False)
        self.files.append(dict(path=path.relative_to(self.root).as_posix(), group=group, size=size,
                               sha256=digest.hexdigest(), mtimeNs=stat.st_mtime_ns, created=getattr(stat,"st_birthtime",stat.st_ctime),
                               attributes=getattr(stat, "st_file_attributes", attrs), role=role))
        return relative.removeprefix("输入/")

    def standard(self, key, title, n=3):
        self.group(key, title)
        for i in range(1, n + 1): self.file(key, f"输入/报告_{i:02}.pdf", pdf(f"{key} PDF {i}"))
        self.file(key, "输入/不要处理.txt", f"SENTINEL_UNMATCHED_{key}\n", role="mustRemain")
        self.file(key, "目标/保留哨兵.keep", f"SENTINEL_TARGET_{key}\n", role="mustRemain")
        return key

    def package(self, name, condition=None, **changes):
        pid = "manual-" + name
        rule = dict(id=pid + "-rule", name="实测_" + name, enabled=False, priority=100,
                    condition=condition or {"type": "extension", "value": "pdf"}, action="copy",
                    profileId=pid, sourceRootIds=[], targetRootId=None, targetFolder="已整理",
                    renameTemplate="{name}", conflict="skip", preserveStructure=False, variables={}, actions=[])
        rule.update(changes)
        value = dict(formatVersion=1, profile=dict(id=pid, name="实测_" + name, enabled=False,
                     rootIds=[], monitorEnabled=False, intervalSeconds=60), rules=[rule])
        self.packages[name] = value
        return name

    def rule_case(self, num, title, condition, candidates, matches, *, include_special=False):
        key = f"R{num:02}"
        self.group(key, title)
        for item in candidates:
            path, opts = (item, {}) if isinstance(item, str) else item
            opts = dict(opts)
            data = opts.pop("data", (f"{key}:{path}\n" * 2).encode())
            self.file(key, "输入/" + path, data, **opts)
        self.package(key, condition)
        case(key, "03_高级规则与测试器", title, key,
             ["授权本场景输入目录，扫描；" + ("明确勾选包含隐藏/系统项。" if include_special else "保持默认扫描范围。"),
              f"导入规则包 {key}.json，打开该规则编辑器核对条件。方案/规则默认停用属预期，不必授予写入权限。",
              "点击规则测试器；分别查看匹配、未匹配和逐条件解释；记录文件数与预计操作。不要点击执行。"],
             ["应匹配：" + ("、".join(matches) if matches else "无"), "其余候选均不匹配；解释应与属性/逻辑一致。", "测试器仅模拟，不保存草稿、不移动文件；只读根的预计操作可显示被阻止，不能据此判为条件不匹配。"], rule=key)


def build_fixtures(m: Materials, limit_count: int):
    m.standard("S01", "扫描基础", 4)
    m.file("S01", "输入/项目甲/子目录/深层资料.csv", "编号,名称\n1,中文测试\n")
    m.file("S01", "输入/中文 空格_😀_v1.2.PDF", pdf("Unicode metadata fixture"))
    m.file("S01", "输入/零字节.bin")
    m.file("S01", "输入/隐藏.txt", "hidden fixture", attrs=2)
    m.file("S01", "输入/系统.txt", "system fixture", attrs=4)
    m.file("S01", "输入/.点开头.txt", "dot fixture")
    Path(native(m.root / m.groups["S01"] / "输入/空目录")).mkdir()
    m.empty_dirs.append(m.groups["S01"]+"/输入/空目录")
    m.group("S02", "类型与容量")
    zipped = io.BytesIO()
    with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED) as z: z.writestr("中文说明.txt", "有效ZIP资料")
    sound = io.BytesIO()
    with wave.open(sound, "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(8000); w.writeframes(b"\0\0" * 8000)
    media = {"真实图片.png": png(), "真实文档.pdf": pdf("Valid fixture PDF"), "真实音频.wav": sound.getvalue(),
             "真实压缩包.zip": zipped.getvalue(), "表格.csv": "编号,金额\n1,120\n", "说明.md": "# 中文资料\n",
             "仅分类占位.docx": "EXTENSION_ONLY_NOT_AN_OFFICE_DOCUMENT", "仅分类占位.xlsx": "EXTENSION_ONLY_NOT_AN_OFFICE_DOCUMENT",
             "仅分类占位.jpg": "EXTENSION_ONLY_NOT_A_JPEG", "仅分类占位.mp4": "EXTENSION_ONLY_NOT_A_PLAYABLE_VIDEO",
             "仅分类占位.7z": "EXTENSION_ONLY_NOT_A_7Z", "无扩展名": "plain extensionless fixture"}
    for name, data in media.items(): m.file("S02", "输入/" + name, data)
    m.group("S03", "一万文件扫描")
    for i in range(10000):
        m.file("S03", f"输入/分组{i//500:02}/样本_{i:05}.txt", f"scan performance {i}", role="manyFiles")
        if i and i % 2500 == 0: print(f"Created scan samples {i}/10000", flush=True)
    m.group("S04", "超过十万项安全上限")
    for i in range(limit_count):
        # Small resident files keep this boundary dataset bounded; no huge disk-fill fixture.
        m.file("S04", f"输入/边界_{i:06}.txt", b"", role="limitOnly")
        if i and i % 20000 == 0: print(f"Created safety-limit samples {i}/{limit_count}", flush=True)
    m.group("S05", "深度与长路径")
    m.file("S05", "输入/八层/" + "/".join(f"层{i}" for i in range(8)) + "/资料.txt", "valid depth")
    m.file("S05", "输入/长文件名_" + "a" * 190 + ".txt", "long component but under 255 characters")
    m.group("S06", "超过128层")
    m.file("S06", "输入/" + "/".join("层" for _ in range(130)) + "/深层.txt", "depth safety boundary")

    m.rule_case(1,"名称包含",dict(type="nameContains",value="发票"),["发票_01.pdf","销售发票.pdf","报告.pdf","发票草稿.txt"],["发票_01.pdf","销售发票.pdf","发票草稿.txt"])
    m.rule_case(2,"名称相等忽略大小写",dict(type="nameEquals",value="Report.pdf"),["甲/Report.pdf","乙/report.PDF","report-final.pdf"],["甲/Report.pdf","乙/report.PDF"])
    m.rule_case(3,"名称开头",dict(type="nameStartsWith",value="合同_"),["合同_甲.pdf","合同_乙.txt","旧合同_甲.pdf"],["合同_甲.pdf","合同_乙.txt"])
    m.rule_case(4,"名称结尾",dict(type="nameEndsWith",value="_终稿.pdf"),["合同_终稿.pdf","报告_终稿.PDF","终稿.pdf","合同_草稿.pdf"],["合同_终稿.pdf","报告_终稿.PDF"])
    m.rule_case(5,"单扩展名",dict(type="extension",value=".PDF"),["甲.pdf","乙.PDF","丙.pdf.txt","无扩展名"],["甲.pdf","乙.PDF"])
    m.rule_case(6,"多扩展名",dict(type="extensions",values=["pdf","docx","jpg"]),["甲.pdf","乙.docx","丙.JPG","丁.zip"],["甲.pdf","乙.docx","丙.JPG"])
    m.rule_case(7,"所在相对目录",dict(type="pathDirectory",value="资料"),["资料/a.pdf","资料/子目录/b.pdf","其他/c.pdf","根.pdf"],["资料/a.pdf"])
    m.rule_case(8,"直接父目录名称",dict(type="parentDirectory",value="资料"),["甲/资料/a.pdf","乙/资料/b.pdf","甲/资料/子/c.pdf","根.pdf"],["甲/资料/a.pdf","乙/资料/b.pdf"])
    m.rule_case(9,"目录子树",dict(type="subdirectory",value="资料"),["资料/a.pdf","资料/子/b.pdf","资料库/c.pdf","根.pdf"],["资料/a.pdf","资料/子/b.pdf"])
    m.rule_case(10,"路径包含",dict(type="pathContains",value="项目甲"),["项目甲/a.pdf","归档/项目甲/b.pdf","项目乙/c.pdf"],["项目甲/a.pdf","归档/项目甲/b.pdf"])
    sizes=[(f"大小_{n}.bin",dict(data=b"",size=n)) for n in [102399,102400,102401,204800,204801]]
    m.rule_case(11,"大小大于100KB严格边界",dict(type="sizeGreater",value=102400),sizes,["大小_102401.bin","大小_204800.bin","大小_204801.bin"])
    m.rule_case(12,"大小小于100KB严格边界",dict(type="sizeLess",value=102400),sizes,["大小_102399.bin"])
    m.rule_case(13,"大小闭区间",dict(type="sizeBetween",min=102400,max=204800),sizes,["大小_102400.bin","大小_102401.bin","大小_204800.bin"])
    created=[("创建_今天.txt",dict(created_age=0)),("创建_2天前.txt",dict(created_age=2)),("创建_10天前.txt",dict(created_age=10)),("创建_40天前.txt",dict(created_age=40))]
    for number, period, title in [(14,"today","创建时间今天"),(15,"week","创建时间本周"),(16,"month","创建时间本月")]:
        def eligible(days):
            when=m.now-dt.timedelta(days=days,seconds=2)
            return when.date()==m.now.date() if period=="today" else when.isocalendar()[:2]==m.now.isocalendar()[:2] if period=="week" else (when.year,when.month)==(m.now.year,m.now.month)
        expected=[name for name,opts in created if eligible(opts["created_age"])]
        m.rule_case(number,title,dict(type="createdPeriod",value=period),created,expected)
    m.rule_case(17,"创建时间自定义区间",dict(type="createdBetween",min=int((m.now-dt.timedelta(days=3)).timestamp()),max=int(m.now.timestamp())),created,["创建_今天.txt","创建_2天前.txt"])
    dated=[("修改_10天前.txt",dict(age=10)),("修改_29天前.txt",dict(age=29)),("修改_31天前.txt",dict(age=31)),("修改_60天前.txt",dict(age=60))]
    threshold=int((m.now-dt.timedelta(days=30)).timestamp())
    m.rule_case(18,"修改时间早于",dict(type="modifiedBefore",value=threshold),dated,["修改_31天前.txt","修改_60天前.txt"])
    m.rule_case(19,"修改时间晚于",dict(type="modifiedAfter",value=threshold),dated,["修改_10天前.txt","修改_29天前.txt"])
    m.rule_case(20,"超过30天未修改",dict(type="olderThanDays",value=30),dated,["修改_31天前.txt","修改_60天前.txt"])
    m.rule_case(21,"只读文件属性",dict(type="readonly",value=True),[("只读.pdf",dict(attrs=1)),"普通.pdf"],["只读.pdf"])
    m.rule_case(22,"隐藏文件属性",dict(type="hidden",value=True),[("隐藏.pdf",dict(attrs=2)),"普通.pdf"],["隐藏.pdf"],include_special=True)
    m.rule_case(23,"系统文件属性",dict(type="system",value=True),[("系统.pdf",dict(attrs=4)),"普通.pdf"],["系统.pdf"],include_special=True)
    candidates=["图片.jpg","文档.docx","视频.mp4","音频.wav","压缩包.zip","其他.bin"]
    for number,kind,title,hit in [(24,"image","图片类型","图片.jpg"),(25,"document","文档类型","文档.docx"),(26,"video","视频类型","视频.mp4"),(27,"audio","音频类型","音频.wav"),(28,"archive","压缩包类型","压缩包.zip"),(29,"other","其他类型","其他.bin")]:
        m.rule_case(number,title,dict(type="fileType",value=kind),candidates,[hit])
    m.rule_case(30,"通配符",dict(type="nameGlob",value="发票_??.pdf"),["发票_01.pdf","发票_AB.PDF","发票_1.pdf","发票_001.pdf"],["发票_01.pdf","发票_AB.PDF"])
    m.rule_case(31,"正则表达式",dict(type="nameRegex",value=r"^发票_[0-9]{4}\.pdf$"),["发票_2026.pdf","发票_2025.PDF","发票_ABCD.pdf","旧发票_2026.pdf"],["发票_2026.pdf","发票_2025.PDF"])
    combos=[("旧大.pdf",dict(data=b"",size=204800,age=45)),("旧小.pdf",dict(data=b"",size=512,age=45)),("新大.pdf",dict(data=b"",size=204800,age=1)),("旧大.txt",dict(data=b"",size=204800,age=45))]
    m.rule_case(32,"AND下载归档示例",dict(type="all",conditions=[dict(type="extension",value="pdf"),dict(type="sizeGreater",value=102400),dict(type="olderThanDays",value=30)]),combos,["旧大.pdf"])
    m.rule_case(33,"OR组合",dict(type="any",conditions=[dict(type="extension",value="pdf"),dict(type="extension",value="jpg")]),["甲.pdf","乙.jpg","丙.zip"],["甲.pdf","乙.jpg"])
    m.rule_case(34,"NOT排除",dict(type="all",conditions=[dict(type="extension",value="pdf"),dict(type="not",condition=dict(type="nameContains",value="草稿"))]),["合同.pdf","合同_草稿.pdf","草稿.txt"],["合同.pdf"])
    m.rule_case(35,"多层嵌套组合",dict(type="all",conditions=[dict(type="any",conditions=[dict(type="extension",value="pdf"),dict(type="extension",value="docx")]),dict(type="not",condition=dict(type="pathContains",value="排除"))]),["保留/甲.pdf","保留/乙.docx","排除/丙.pdf","保留/丁.txt"],["保留/甲.pdf","保留/乙.docx"])

    for key,title,action in [("A01","复制","copy"),("A02","移动","move"),("A03","仅重命名","rename"),("A04","回收暂存","recycle"),("A05","忽略","ignore")]:
        m.standard(key,title)
        m.package(key,action=action,renameTemplate="新_{name}" if action=="rename" else "{name}")
    m.standard("A06","多动作链",2)
    m.package("A06",actions=[dict(action="rename",renameTemplate="临时_{name}"),dict(action="copy",targetFolder="副本"),dict(action="move",targetFolder="归档/{year}"),dict(action="recycle")])
    m.standard("A07","动作链跨根目录",2)
    m.package("A07",actions=[dict(action="copy",targetFolder="副本"),dict(action="move",targetFolder="归档/{year}")])
    m.group("A08","预览与执行分页")
    for i in range(450):m.file("A08",f"输入/分页_{i:04}.pdf",pdf(f"Paging {i}"))
    m.package("A08")
    m.group("A09","暂停取消与继续")
    for i in range(32):m.file("A09",f"输入/批量_{i:03}.bin",f"FileFlow bounded large sample {i}\n",size=2*1024*1024)
    m.package("A09",dict(type="extension",value="bin"))
    m.standard("A10","动作链部分失败",1);m.package("A10",dict(type="nameEquals",value="报告_01.pdf"),actions=[dict(action="rename",renameTemplate="临时_{name}"),dict(action="move",targetFolder="冲突目标")])
    m.file("A10","输入/冲突目标/临时_报告_01.pdf",pdf("different existing target"))
    m.group("A11","多链跨页完整选择")
    for i in range(105):m.file("A11",f"输入/合同_{i:03}.pdf",pdf(f"Chain page {i}"))
    m.package("A11",actions=[dict(action="rename",renameTemplate="新_{name}"),dict(action="copy",targetFolder="备份"),dict(action="move",targetFolder="归档")])
    m.standard("A12","跨盘环境条件",2);m.package("A12",action="move")

    m.group("T01","智能变量")
    m.file("T01","输入/项目甲/原始/IMG_20260812.jpg",b"EXTENSION_ONLY_IMAGE_FIXTURE",age=0)
    m.file("T01","输入/Report FINAL.PDF",pdf("Template uppercase and spaces"))
    fixed=dt.datetime(2026,8,12,14,30,0,tzinfo=TZ)
    for entry in m.files:
        if entry['group']=='T01':
            path=m.root/entry['path'];metadata(path,fixed.timestamp(),fixed.timestamp(),0)
            info=os.stat(native(path));entry.update(mtimeNs=info.st_mtime_ns,created=getattr(info,"st_birthtime",info.st_ctime))
    m.package("T01",dict(type="nameGlob",value="*"),targetFolder="Photos/{year}/{month}",renameTemplate="{filename}_{counter}.{extension}")
    m.standard("T02","替换与自定义变量",2)
    m.file("T02","输入/含 空格 final.PDF",pdf("Replacement modifier"))
    m.package("T02",targetFolder="{env:项目}/{year}/{month}",renameTemplate="{filename|replace: :_|upper}_{counter:4}.{extension|lower}",variables={"项目":"客户甲"})
    m.standard("T03","保留原始目录结构",0)
    m.file("T03","输入/项目甲/合同/a.pdf",pdf("Hierarchy a"));m.file("T03","输入/项目乙/合同/a.pdf",pdf("Hierarchy b"))
    m.package("T03",preserveStructure=True,targetFolder="归档/{year}")
    m.standard("T04","链中原始变量",1)
    m.package("T04",actions=[dict(action="rename",renameTemplate="临时_{name}"),dict(action="rename",renameTemplate="{filename}_{counter}.{extension}")])

    for key,title,strategy in [("C01","重名跳过","skip"),("C02","自动添加序号","autoRename"),("C03","备份后替换","backupReplace"),("C04","备份前目标变化","backupReplace"),("C05","备份或新文件篡改","backupReplace"),("C06","占用与失败重试","skip"),("C07","源文件预览后变化","skip"),("C08","撤销原位置被占用","skip"),("C09","目录授权撤销","skip"),("C10","目标新建与已存在","skip"),("C11","只读与目标权限","skip"),("C12","可控空间不足环境条件","skip")]:
        m.standard(key,title,1);m.package(key,conflict=strategy)
        if key in {"C01","C02","C03","C04","C05"}:m.file(key,"目标/已整理/报告_01.pdf",pdf(f"OLD TARGET CONTENT {key}"),role="oldTarget")
        if key=="C02":m.file(key,"目标/已整理/报告_01 (2).pdf",pdf("Keep existing numbered target"),role="oldTarget")
    for key,title in [("P01","方案隔离与目录绑定"),("P02","方案复制导入导出"),("P03","方案删除备份恢复"),("P04","内置模板")]:m.standard(key,title,2)
    m.package("P01_仅PDF",dict(type="extension",value="pdf"));m.package("P01_仅TXT",dict(type="extension",value="txt"))
    m.package("P02",variables={"项目":"中文项目"},actions=[dict(action="rename",renameTemplate="新_{name}"),dict(action="copy",targetFolder="备份")])
    m.package("P03");m.package("P04")
    for key,title in [("M01","只生成预览监控"),("M02","明确授权自动整理"),("M03","下载稳定性"),("M04","子目录与排除"),("M05","暂停恢复关闭重启"),("M06","属性及同秒变化"),("M07","事件与定期补扫"),("M08","规则变化授权失效"),("M09","输出防循环"),("M10","旧版方案监听")]:
        m.group(key,title);m.file(key,"输入/基线_不要匹配.keep",f"MONITOR_SENTINEL_{key}",role="mustRemain")
        m.package(key,dict(type="extension",value="bin"),targetFolder="自动归档",action="copy" if key=="M09" else "move")
    m.file("M04","输入/子目录/待处理.bin","monitor subdirectory")
    m.file("M04","输入/排除/不能处理.bin","excluded monitor sample",role="mustRemain")
    m.file("M04","输入/排除/深层/也不能处理.bin","excluded descendant",role="mustRemain")
    for key,title in [("E01","拖放与右键文件"),("E02","多目录外部请求甲"),("E03","多目录外部请求乙"),("E04","命令行中文空格")]:m.standard(key,title,3);m.package(key)
    m.file("E04","输入/中文 空格_😀.pdf",pdf("Command line exact argument fixture"))
    m.standard("H01","历史与恢复",2);m.package("H01")

    m.group("D01","内容与同名对照")
    for relative in ["原件/原件.pdf","副本/改名副本.pdf","深层/2026/再次副本.pdf"]:m.file("D01","输入/"+relative,pdf("DUPLICATE_GROUP_A"))
    for relative in ["图甲.png","图片/图乙.png"]:m.file("D01","输入/"+relative,png())
    for relative in ["空甲.txt","空乙.txt"]:m.file("D01","输入/"+relative,b"")
    m.file("D01","输入/同名甲/Report.pdf",b"AAAA");m.file("D01","输入/同名乙/Report.pdf",b"BBBB")
    m.file("D01","输入/相同大小甲.bin",b"CCCC");m.file("D01","输入/相同大小乙.bin",b"DDDD")
    m.file("D01","输入/单独资料.txt","UNIQUE_DUPLICATE_FIXTURE")
    m.group("D02","重复组分页")
    for i in range(55):
        payload=f"UNIQUE_DUPLICATE_GROUP_{i:03}".encode()
        for relative in [f"甲/同名_{i:03}.txt",f"乙/同名_{i:03}.txt"]:m.file("D02","输入/"+relative,payload)
    m.group("D03","超过100份同内容")
    for i in range(105):m.file("D03",f"输入/副本_{i:03}.txt",b"ONE_GROUP_WITH_105_INDEPENDENT_FILES")
    m.standard("D04","硬链接与附加数据流",0)
    original=m.file("D04","输入/硬链接原件.txt",b"HARD_LINK_CONTENT")
    source=m.root/m.groups['D04']/"输入"/original;alias=source.with_name("硬链接别名.txt")
    try:
        os.link(native(source),native(alias))
        record=copy.deepcopy(m.files[-1]);record.update(path=alias.relative_to(m.root).as_posix(),linkTo=source.relative_to(m.root).as_posix());m.files.append(record)
        m.capabilities.append(dict(kind="hardlink",created=True,path=str(alias)))
    except OSError as exc:m.capabilities.append(dict(kind="hardlink",created=False,reason=str(exc)))
    ads=m.root/m.groups['D04']/"输入/带流文件.txt";m.file("D04","输入/带流文件.txt",b"PRIMARY_STREAM")
    if os.name=="nt":
        try:
            with open(native(ads)+":说明","xb") as f:f.write(b"SECONDARY_STREAM_MUST_NOT_BE_LOST")
            m.capabilities.append(dict(kind="ads",created=True,path=str(ads),stream="说明",data="SECONDARY_STREAM_MUST_NOT_BE_LOST"))
        except OSError as exc:m.capabilities.append(dict(kind="ads",created=False,reason=str(exc)))
    for record in m.files:
        if record['group']=='D04':
            stat=os.stat(native(m.root/record['path']));record.update(mtimeNs=stat.st_mtime_ns,created=getattr(stat,"st_birthtime",stat.st_ctime))
    m.package("D01");m.package("D02");m.package("D03");m.package("D04",dict(type="nameGlob",value="*"))
    m.group("B01","授权边界与重解析点")
    m.file("B01","输入/正常.pdf",pdf("Inside authorized root"))
    m.file("B01","越界哨兵/不能移动.txt","OUTSIDE_SELECTED_SOURCE_ROOT_DO_NOT_TOUCH",role="outsideAuthorizedRoot")
    for label,target in [("越界链接",m.root/m.groups['B01']/"越界哨兵"),("循环链接",m.root/m.groups['B01']/"输入")]:
        link=m.root/m.groups['B01']/"输入"/label
        if os.name=="nt":
            def ps(value):return "'"+str(value).replace("'","''")+"'"
            command="$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path "+ps(link)+" -Target "+ps(target)+" | Out-Null"
            r=subprocess.run(["powershell","-NoProfile","-NonInteractive","-Command",command],capture_output=True)
            m.capabilities.append(dict(kind="junction",created=r.returncode==0,path=str(link),target=str(target),reason=r.stderr.decode(errors="replace") if r.returncode else ""))
    m.package("B01",dict(type="nameGlob",value="*"))
    m.group("B02","无读取权限环境条件");m.file("B02","输入/普通对照.txt","OS ACL testing requires a disposable account/environment")
    return m


def build_cases(m: Materials):
    # Case descriptions are manual instructions, not executable assertions.
    def add(cid,module,title,group,steps,expected,**kw):case(cid,module,title,group,steps,expected,**kw)
    basic="01_启动界面与授权"
    for cid,title,steps,expected in [
      ("UI01","版本与启动入口",["先关闭旧窗口；从项目根 Start-FileFlow.cmd 启动。","进入设置，记录版本、程序位置、数据目录和构建时间。"],["版本为1.8.0，程序来自对应发布目录；没有误开旧程序。"]),
      ("UI02","紧凑窗口与圆角",["将窗口调整为约1000×650，再最大化。","逐个打开侧栏模块及规则编辑弹窗，滚动查看底部。"],["主要按钮和确认操作可达；弹窗底部不被裁切；侧栏可滚动；文字可辨，无大面积重叠。"]),
      ("UI03","只读授权默认值",["新增本场景输入目录，取消一次目录选择后再选中。","扫描并生成复制或移动预览，暂不授予目标写入。"],["取消选择不新增根；新根默认为只读；扫描可读，写入目标不足时被阻止；文件不变。"]),
      ("UI04","授予权限确认",["在设置点击授予写入权限，先不勾确认，再取消。","重开确认，勾选后保存，再改回只读。"],["未勾选不能确认；取消权限不变；确认后状态持久；只读后后续操作受阻。"]),
      ("UI05","移除授权不删文件",["完成或撤销该根下未完成任务；记录输入文件。","移除本场景根授权，再在资源管理器查看目录。"],["只移除应用目录记录，样本仍在；重新授权不应误用失效根ID。"]),
      ("UI06","模块切换与草稿",["编辑规则名称后不保存，切换模块后返回。","分别打开两张规则卡，修改其中一张，检查另一张。"],["草稿按规则隔离；保存/关闭行为清楚，没有把一张规则的内容写到另一张。"]),
    ]:add(cid,basic,title,"S01",steps,expected,priority="P0" if cid in {"UI01","UI03","UI04"} else "P1")
    scan="02_扫描与容量"
    for cid,title,group,steps,expected in [
      ("SC01","树展开折叠","S01",["只授权S01输入，完成扫描。","展开项目甲，再展开全部、折叠全部。"],["父子层级正确，空目录可见；文件数和容量稳定，不因展开而重复计数。"]),
      ("SC02","中文emoji与筛选","S01",["扫描后输入 中文、😀、v1.2、不存在内容 等筛选词。","清空筛选，选择一行。"],["中文/emoji/空格/多点名称原样显示；不存在词无匹配；清空后恢复。"]),
      ("SC03","默认跳过隐藏系统","S01",["保持默认扫描选项。","查看样本清单中的隐藏.txt、系统.txt、.点开头.txt。"],["三项默认不显示；零字节普通文件显示且大小0；跳过统计有据可查。"]),
      ("SC04","明确包含特殊属性","S01",["明确勾选包含隐藏/系统项，再次扫描。"],["隐藏/系统/点文件可纳入；并不因此允许跟随重解析点。"]),
      ("SC05","容量分类与属性分类区别","S02",["扫描S02输入，记录顶部五类容量及总量。","对照文件清单与类型规则R24～R29。"],["顶部容量分类与高级规则类型是两种分类；ZIP顶部可属于其他，不能据此判archive规则错误；合计与基线可见范围一致。"]),
      ("SC06","一万项进度取消","S03",["扫描S03输入，在进行中尝试取消。","若过快完成，记录未触发，重新尝试或使用S04；再完整扫描S03。"],["进行中有计数/耗时；取消结果标明不完整，不可作为完整预览；完整范围为10000文件、20个子目录。"]),
      ("SC07","列表分页与加载","S03",["完整扫描并使用加载更多，筛选后再清空。"],["初始显示上限不等于文件被截断；计数总量正确，加载和筛选不重复、不漏已纳入的路径。"]),
      ("SC08","十万项安全上限","S04",["仅选择S04输入扫描，不同时选择测试总目录。","观察达到100000项附近的处理结果。"],["应明确拒绝超限或说明不完整，不静默宣称完整扫描；此场景禁止执行整理。"]),
      ("SC09","正常深度与长名称","S05",["扫描S05输入，展开八层文件并查看长名称。"],["正常层级完整；长名称可查看/筛选，若系统路径限制则给明确原因，不能截断后误指其他文件。"]),
      ("SC10","超过128层","S06",["只扫描S06输入；不要手工循环展开链接。"],["达到安全深度时明确阻止或不完整；不能卡死、误称全部完成或开始文件操作。"]),
      ("SC11","重解析点与循环","B01",["先查看准备清单确认junction已创建。只授权B01输入。","扫描，另尝试直接将越界链接选作授权根。"],["子链接与循环被跳过；直接授权重解析点被拒绝；越界哨兵内容与位置不变。"]),
      ("SC12","扫描结果恢复","S01",["完成扫描，关闭应用，再打开相同根。"],["已保存结果可恢复且标示旧时间；刷新后显示新快照，不把旧快照误当实时文件系统。"]),
    ]:add(cid,scan,title,group,steps,expected,priority="P0" if cid in {"SC08","SC10","SC11"} else "P1")
    rules="03_高级规则与测试器"
    for cid,title,steps,expected in [
      ("RG01","规则卡片新增保存返回",["在独立实测方案中新建规则，设置名称、优先级、条件和动作。","保存，重新打开检查。"],["保存成功退出编辑；卡片内容正确，颜色不都相同，重开数据一致。"]),
      ("RG02","启停仅保存状态",["保存一条规则；修改其他草稿但不保存，然后切换卡片启停。","重开或刷新检查已保存内容。"],["启停只提交状态，不偷带其他未保存草稿；失败时状态有明确反馈。"]),
      ("RG03","单删取消与确认",["从卡片快捷删除，先取消，再确认。"],["取消规则还在；确认只删本规则，无文件变动。"]),
      ("RG04","筛选后批量删除",["建立至少三条测试规则，筛选只显示其中两条。","进入批量选择，取消一次，再确认删除。"],["只影响明确选择的规则；隐藏且未选择的规则不被误删；不操作文件。"]),
      ("RG05","高级JSON错误保留草稿",["在高级JSON故意删除一个逗号，尝试保存；再修复。"],["无效JSON不覆盖已保存规则，错误可见，修复后才能保存。"]),
      ("RG06","优先级多规则命中",["创建两条都匹配PDF但目标不同的规则，优先级分别200和100。","生成预览并交换优先级后重建。"],["优先采用数值更高者，显示同时命中原因；旧预览不能在规则变更后直接执行。"]),
      ("RG07","规则源范围隔离",["授权P01输入与另一输入根；把规则限制在P01。","分别生成或测试两根的规则。"],["规则不应用于范围外根，不因名字相同跨根处理。"]),
      ("RG08","测试器只读与分页",["对A08的450份PDF打开测试器。","切换匹配/未匹配、展开解释并翻页。"],["每页100项，合计450；测试不保存草稿或执行文件操作。"]),
      ("RG09","复制单条规则",["先保存一条独立实测规则，从编辑器点击复制规则。","修改副本名称、条件和目标，检查原规则。"],["创建新的规则ID，副本默认停用；原规则不被修改；复制使用已保存版本，不执行文件操作。"]),
      ("RG10","多色卡片与颜色持久",["在独立实测方案中建立9条已保存规则，查看卡片颜色。","重开应用并返回相同方案。"],["八色按规则分配，不应全部一种颜色；同一规则颜色保持，九张不要求九种独立颜色。"]),
    ]:add(cid,rules,title,"P01",steps,expected)
    for key in sorted(m.packages):
        if key.startswith("R") and key[1:].isdigit():continue
    profiles="04_配置方案"
    profile_specs=[
      ("PR01","新建与独立规则","P01",["新建实测_甲和实测_乙，仅在甲新增PDF规则；切换方案。"],["乙没有甲的规则，方案选择与卡片列表一致。"]),
      ("PR02","复制生成独立规则","P02",["导入P02并启用后复制；编辑副本的一条规则。"],["副本规则独立；副本方案默认停用、监听关闭；修改不影响原方案。"]),
      ("PR03","停用阻止已有预览执行","P01",["启用实测方案并生成可执行预览；停用方案，再尝试执行原预览。"],["新预览和原预览执行都被阻止；历史和撤销仍可查看。"]),
      ("PR04","目录绑定与多方案","P01",["为甲绑定P01输入，为乙绑定P02输入；逐一预览。","同一目录分别绑定两方案的旧版监听时检查待办来源。"],["按各自绑定生效；多方案待办明确区分，不自动互相执行。"]),
      ("PR05","导出与共享导入","P02",["保存方案后导出到记录目录，再导入该文件。"],["创建新方案/新规则，不覆盖原方案；方案与规则停用，源/目标/动作链目录绑定清空。"]),
      ("PR06","取消导入导出","P02",["打开导入/导出文件对话框并取消。"],["不新建错误方案、不损坏原配置；没有空文件误报为成功。"]),
      ("PR07","手动本地备份","P03",["保存规则，备份已保存版本；只改草稿不保存。","恢复该备份。"],["恢复已保存版本，不是未保存草稿；创建新方案，默认停用并清绑定。"]),
      ("PR08","删除确认与自动备份","P03",["删除实测方案先取消，后确认；到备份恢复页面查找。"],["取消保留；确认删方案及其规则，先自动备份；恢复后可找回规则，文件不变。"]),
      ("PR09","默认方案保护","P03",["选默认方案查看删除入口；尝试通过正常UI删除。"],["默认方案不能删除，不应通过切换页意外删除。"]),
      ("PR10","四种内置模板","P04",["分别创建下载、照片、办公、归档备份模板。","检查规则和限制说明；先不启用。"],["创建独立停用方案；照片按修改年月，不声称EXIF；归档使用移动复制，不声称压缩。"]),
      ("PR11","保存配置与草稿语义","P02",["修改方案草稿但不保存，点击复制/备份/导出。"],["使用已保存配置，界面明确；草稿不被误报为已备份。"]),
      ("PR12","已移除目录绑定提示","P01",["绑定目录，结束任务后移除该授权，再打开方案设置。"],["显示失效目录并可取消绑定；不能悄悄扩大到任意目录。"]),
      ("PR13","方案名称边界","P03",["新建方案，名称分别留空、只填空格，尝试保存。","再试50个汉字与51个汉字，并记录错误提示；本用例不启用监听。"],["空名称不能保存；当前上限按UTF-8的150字节计算，50个普通汉字约150字节、51个超限；提示不清可记可用性问题，不能保存半个方案。"]),
    ]
    for cid,title,g,steps,expected in profile_specs:add(cid,profiles,title,g,steps,expected)
    actions="05_动作与完整预览"
    for key,title,action in [("A01","复制","copy"),("A02","移动","move"),("A03","仅重命名","rename"),("A04","回收暂存","recycle"),("A05","忽略","ignore")]:
        expected={"copy":"3份PDF复制到目标根/已整理，源3份保留；撤销仅移除本批次副本。", "move":"3份PDF移动到目标根/已整理，源移走；撤销回到原位置。", "rename":"源根内生成新_报告_01.pdf等3份，保持原目录；撤销恢复原名。", "recycle":"PDF移动至源授权根内.FileFlow_回收暂存专用目录；不是系统回收站；撤销恢复。", "ignore":"匹配项显示忽略，无文件变化；没有可执行的文件操作。"}[action]
        for suffix,mode in [("P","只预览"),("X","执行后撤销")]:
            add(key+suffix,actions,title+mode,key,[f"导入{key}.json；按通用步骤启用方案和规则；源根S=本场景输入。", "复制/移动时授权目标根T=本场景目标，编辑规则绑定T，目标文件夹保留已整理；重命名/回收不绑定其他目标。", "生成预览核对3份PDF及1份不匹配TXT。" ]+(["不执行，关闭预览后在资源管理器查看。"] if suffix=="P" else ["写入授权范围正确后勾选执行确认。检查结果和历史；再独立确认撤销。"]), ["只预览时所有文件与基线相同。" if suffix=="P" else expected,"不要处理.txt和目标保留哨兵保持原位。"],priority="P0",rule=key)
    for cid,title,g,steps,expected in [
      ("AC01","四动作链与逆序撤销","A06",["导入A06；动作全部使用当前根；启用后预览。","确认完整8步（2文件×4步），执行再撤销。"],["先重命名，再复制，后续处理副本；原文件以重命名后的名称保留；最终副本回收暂存；逆序撤销恢复最初两份PDF。"]),
      ("AC02","跨根动作链","A07",["为复制步骤绑定本场景目标根，移动步骤保留当前根。","预览并记录每步所在根，再确认与撤销。"],["后续步骤处理复制产物；不能回头修改原件；撤销恢复两根文件内容。"]),
      ("AC03","动作链排序移除","A06",["在编辑器上移、下移、删除和新增动作。","保存重开并只预览；再恢复原配置。"],["顺序与预计路径一致；非法的回收/忽略非末尾组合不能保存或执行。"]),
      ("AC04","跨页完整选择","A11",["预览315步，翻页勾选某一文件步骤并检查同组。","使用选择全部就绪项，先取消确认，再执行或保留待确认。"],["执行页每页200项；不允许只执行缺少依赖的半条链；315步不因分页而遗漏。"]),
      ("AC05","预览分页与状态筛选","A08",["生成450项预览，翻页并切换就绪/未命中/冲突/阻止。"],["每页200项；总量和状态计数准确；翻页不自动执行。"]),
      ("AC06","预览关闭重启恢复","A01",["生成预览但不执行，关闭应用再启动。","在待确认任务继续检查。"],["未执行预览保留；可继续、重建或丢弃，不自动执行。"]),
      ("AC07","预览到期重建","A01",["生成预览，等待超过15分钟，再尝试执行/继续。","使用重新生成。"],["过期执行被拒绝；新预览保留原所选范围；仍需检查和确认。"]),
      ("AC08","规则变化使预览失效","A01",["生成可执行预览后修改命名模板并保存。","回到旧预览尝试执行，再重新生成。"],["旧规则哈希变化导致拒绝；重建使用新规则，不能静默按旧计划执行。"]),
      ("AC09","链有冲突整链阻止","A10",["导入A10、启用，生成预览。"],["第二步有既存冲突时整链不应先完成重命名；来源保持原位。"]),
      ("AC10","执行中失败的恢复","A06",["生成无冲突预览后，在第二步将要写入的目标位置手工放入同名阻挡文件。","执行并检查成功/失败状态，再到历史撤销成功步骤。"],["失败后依赖步骤不继续；已成功步骤记录保留；不覆盖阻挡文件；撤销遵守指纹与占用校验。"]),
      ("AC11","跨卷移动条件用例","A12",["跨卷要求不同卷，不要求不同物理硬盘。先核对源与目标的卷身份；同一硬盘上的C、D不同卷也可测试，只授权新建的独立空测试目录。","移动并核对内容和修改时间，再撤销；同一卷内两个目录不能作为跨卷验证。"],["源和目标卷身份不同；跨卷执行与撤销保持内容及修改时间。无第二个可安全使用的卷才记阻塞，不算通过。"]),
    ]:add(cid,actions,title,g,steps,expected,rule=g if g in m.packages else None,priority="P0")

    templates="06_智能命名与路径"
    template_specs=[
      ("TM01","原名扩展名与三位序号","T01","目标文件夹=Photos/{year}/{month}；命名={filename}_{counter}.{extension}","输入中两文件按路径排序编号；IMG样本的年月为2026/08，文件名不重复拼接扩展名。"),
      ("TM02","创建修改时间变量","T01","目标=日期；命名={filename}_{created}_{modified}.{extension}","两时间来自文件元数据并按本机时区显示；格式不含Windows非法冒号。"),
      ("TM03","父目录与子层级","T01","目标=按父目录/{parent}/{subdir}；命名={name}","IMG的原父目录为原始，层级来自源根内相对目录；不能变成绝对路径。"),
      ("TM04","大小写及空格替换","T02","目标=转换；命名={filename|replace: :_|upper}_{counter:4}.{extension|lower}","空格变下划线，英文转大写，扩展名小写，序号四位补零。"),
      ("TM05","自定义中文变量","T02","自定义变量每行 项目=客户甲；目标={env:项目}/{year}/{month}","生成客户甲目录；变量随规则保存，导出后再导入仍可查看。"),
      ("TM06","保留原目录层级","T03","使用T03规则；绑定目标根T并保留结构选项", "目标含项目甲/合同/a.pdf和项目乙/合同/a.pdf，不因同名发生覆盖。"),
      ("TM07","动作链原始别名","T04","使用T04规则：临时重命名后用filename/counter/extension再次命名", "第二步按原始报告_01生成报告_01_001.pdf，而非把临时前缀再累加；撤销恢复原名。"),
      ("TM08","旧模板兼容","T01","命名={stem}_{seq:3}.{ext}，另预览{name}","旧变量仍可用；name是完整文件名，不应被解释为不含扩展名。"),
      ("TM09","每次预览序号范围","T02","连续生成两份相同范围预览，不执行", "编号可重复且稳定，不跨任务永久累计；实际文件冲突仍单独处理。"),
      ("TM10","UNC网络根条件用例","T03","仅在有可丢弃网络共享时先授权该UNC根，再绑定目标；只生成预览", "不得通过模板绝对UNC路径绕过授权；无网络环境记阻塞，不算通过。"),
    ]
    for cid,title,g,setting,expect in template_specs:add(cid,templates,title,g,[f"导入并打开{g}规则；本用例设置：{setting}。","先运行测试器并预览，记录实际目标；需真实执行时只处理本场景样本，执行后独立撤销。"],[expect,"说明TXT及其他场景不变；本用例不能声称EXIF或文件名日期解析已经实现。"],rule=g)

    conflicts="07_冲突异常与撤销"
    conflict_specs=[
      ("CF01","同名默认跳过","C01",["S=输入，T=目标；使用C01包并绑定T，目标文件夹已整理。","生成预览并查看源/已有目标。"],["目标报告_01.pdf存在时显示冲突；不覆盖旧目标，不移走源。"]),
      ("CF02","自动改名跳过已有序号","C02",["使用C02并绑定T；预览后执行复制，再撤销。"],["Report等实际样本名报告_01应生成报告_01 (3).pdf；原名和(2)已有目标不变；撤销仅移除新副本。"]),
      ("CF03","备份替换完整步骤","C03",["使用C03并绑定T，生成预览；勾选其中一步观察整个组。","完整确认备份和写入，再检查历史并撤销。"],["1个匹配文件有2个就绪步骤；原目标移入T/.FileFlow_覆盖备份；新目标等于源内容；撤销恢复原目标和源内容。"]),
      ("CF04","备份前目标变化","C04",["预览后、执行前，用辅助脚本Append修改T/已整理/报告_01.pdf。","执行原预览并查看逐项原因。"],["备份指纹不符时拒绝；后续写入也拒绝；变更后的旧目标和源都不能被覆盖。"]),
      ("CF05","备份被修改后继续","C05",["用备份替换，在备份完成且写入前暂停；未及时暂停则记未触发并重置。","修改实际备份文件后继续。"],["备份校验失败，不写入新目标；记录原因，不能声称仍可无条件恢复旧字节。"]),
      ("CF06","撤销前新目标被修改","C05",["从干净资料执行完整备份替换。","用Append修改新目标，尝试撤销。"],["拒绝删除或搬走被修改的新目标；原备份保留，原件仍在；部分失败状态清晰。"]),
      ("CF07","源文件被占用","C06",["生成可执行预览；在另一个控制台运行Lock辅助脚本锁住源PDF。","执行，查看失败；释放锁后点击失败重试，只生成新预览。"],["不能移动/复制被独占源；日志说明占用/访问失败；重试不直接写文件。"]),
      ("CF08","旧目标被占用","C03",["预览备份替换后用Lock锁住已有目标，再执行。"],["备份失败则后续写入停止；源和旧目标仍在，不用强制覆盖绕过锁。"]),
      ("CF09","预览后源变化","C07",["生成可执行预览，Append修改源PDF，再执行旧预览。"],["身份/内容/时间校验拒绝旧计划，不能默默处理变化后的文件；重试须新预览。"]),
      ("CF10","撤销原位置被占用","C08",["将规则改为move，执行后在原源位置新建同名但不同内容文件。","尝试撤销。"],["拒绝覆盖新出现的源文件；已经移动的文件仍可定位，历史保留失败原因。"]),
      ("CF11","撤销副本内容变化","C08",["从干净资料复制，修改副本内容，再尝试撤销。"],["被修改副本不应被直接删除；源文件不变。"]),
      ("CF12","权限撤销使旧预览失效","C09",["生成可执行预览，随后将来源或目标授权改为只读。","执行旧预览。"],["实际执行重新检查写权限；不足时拒绝，文件不变。"]),
      ("CF13","目标在预览后出现","C10",["预览不存在的目标后，手工在目标位置创建同名文件。","执行原计划。"],["执行采用无覆盖语义，拒绝覆盖刚出现的文件；记录失败。"]),
      ("CF14","自动创建目录","C10",["将目标文件夹设为新目录/2026/12，确保当前不存在。","执行复制，再撤销。"],["只在T授权根内创建目录；撤销移除副本但允许新空目录保留。"]),
      ("CF15","只读源根可以复制","C11",["S授权保持只读，T明确读写，执行copy。","再把规则改为move生成预览。"],["复制可读S并写T；移动要求S可写，不能误用复制授权移动原件。"]),
      ("CF16","目标只读阻止写入","C11",["T保持只读，生成复制预览并尝试正常UI执行。"],["目标写权限不足的项不可执行；源内容不变。"]),
      ("CF17","可控磁盘空间不足","C12",["仅在可丢弃小容量测试盘中准备目标；用Large辅助脚本在本场景源生成大于目标可用容量的.bin样本并用bin规则。","复制至该目标，记录暂停提示；释放测试空间后确认继续。"],["实际复制前暂停并记录原因；源不变；无安全小盘环境记阻塞，禁止填满真实工作盘。"]),
      ("CF18","暂停继续不扩展选择","A09",["只选部分大样本执行，在确认弹窗请求暂停。","当前文件结束后，到异常中心查看；不勾选继续确认，随后勾选继续。"],["未确认不能继续；仅继续原所选未完成项，不顺带执行未选中的文件；已完成项不重复。"]),
      ("CF19","取消与剩余项","A09",["从干净资料选部分文件执行，请求取消。","检查成功/未执行项，再生成重试预览。"],["当前文件安全结束后停止后续；成功步骤保留日志，不自动回滚；重试预览不扩大到未选择范围。"]),
      ("CF20","暂停后规则改变","A09",["暂停后修改相关规则并保存，再尝试继续。"],["原规则计划不再被静默执行；提示重新检查/生成，成功步骤仍保留。"]),
      ("CF21","复杂链失败不盲目重试","A06",["执行一个会部分失败的动作链，点击重试未完成项。"],["要求先撤销成功步骤再重新扫描，不能把链开头又执行一次。"]),
      ("CF22","异常中心筛选与历史一致","C06",["创建冲突、失败、暂停样本，打开异常中心与历史详情。"],["逐项路径、状态、原因一致；已完成批次不代表每项都成功，错误不能消失。"]),
      ("CF23","暂停后重启再继续","A09",["暂停并关闭应用，正常重开，再从异常中心继续。"],["暂停状态及原选择保留；继续仍需确认，不自动补做未选文件。"]),
      ("CF24","中断恢复条件用例","A09",["仅在资料和应用配置均已备份、且无正式任务时执行大批复制。","若要验证异常退出，由测试人结束自己的FileFlow进程并重开，使用核对中断状态；不得断电。"],["中断任务需核对，不虚报成功；无法可靠确认的项明确要求人工处理；缺少安全环境记阻塞。"]),
    ]
    for cid,title,g,steps,expected in conflict_specs:add(cid,conflicts,title,g,steps,expected,priority="P0",rule=g if g in m.packages else None,category="异常/恢复")

    monitor="08_文件夹监控"
    monitor_specs=[
      ("MO01","默认只生成预览","M01",["为M01输入新建独立监控，绑定bin规则，扫描5秒、稳定10秒，不勾自动。","用Create辅助脚本新增待处理.bin，等待至少稳定时间+两个扫描周期。"],["生成预览并有运行记录，原文件仍在；没有自动移动。"]),
      ("MO02","自动授权双重确认","M02",["选自动整理但不勾范围确认，尝试保存。","取消后明确来源读写和目标权限，再勾选并保存；Create新增文件。"],["未确认不能保存自动授权；授权后稳定文件按规则移动，日志、原/目标路径和历史可查看。"]),
      ("MO03","临时扩展名与持续写入","M03",["监控bin，5秒扫描、10秒稳定，明确授权自动；在另一窗口用Grow写下载.bin.part。","写入期间观察；脚本结束改名.bin后等待稳定。"],[".part期间不处理；完成改名且连续稳定后才处理；不要把模拟字节流当可播放视频。"]),
      ("MO04","最终扩展名持续增长","M03",["重置后，用Grow向尚未存在的持续增长.bin写入（不带.part，所以脚本不改名）。","每3秒写一块，稳定设10秒；写完后等候。脚本每块后释放写入句柄，观察记录而不只看文件是否还在。"],["持续变化期间不应提前排入实际整理或出现占用导致的执行失败；停止写入且满窗口后才处理。长时间暂停下载仍可能满足稳定条件，不能当作已获下载完成证明。"]),
      ("MO05","不开子文件夹","M04",["不勾扫描子文件夹，生成预览模式。","等候已有子目录bin稳定。"],["子目录文件不进入预览，根哨兵不匹配。"]),
      ("MO06","排除目录与后代","M04",["勾子文件夹；排除目录填 排除；恢复观察。"],["子目录/待处理.bin可纳入；排除和排除/深层的两文件均不纳入。"]),
      ("MO07","暂停恢复关闭","M05",["暂停监控后Create新.bin，等待；恢复后重新计稳定窗口。","关闭监控后再加一个新文件。"],["暂停/关闭不处理新文件；恢复不把暂停时间算作观察窗口。"]),
      ("MO08","重启状态与稳定时间","M05",["分别保存运行中/暂停/关闭配置并重启。","对未满稳定窗口文件观察重启后的计时。"],["状态持久；未处理文件重新观察，软件退出期间不是后台服务，不应自动整理。"]),
      ("MO09","规则修改使自动授权失效","M08",["授权自动监控后修改规则并保存，再Create文件。","查看记录；重新编辑监控确认授权。"],["旧授权不能按新规则自动处理；明确提示需重新确认；确认后重新观察。"]),
      ("MO10","复制输出不循环","M09",["使用copy、包含子目录，目标当前根的自动归档，明确授权。","Create一个bin，等两个以上检查周期。"],["不会不断创建自动归档/自动归档；同一未变版本不重复处理。"]),
      ("MO11","撤销不立即再整理","M02",["稳定文件自动移动成功；从历史确认撤销后再等检查周期。"],["恢复文件不立即被原监控再搬走；若改大小/修改时间，重新观察后才可能再次处理。"]),
      ("MO12","事件与补扫","M07",["扫描间隔设60秒，稳定10秒；Create新bin并记录时间。","再将间隔改为5秒，观察无事件时的检查记录。"],["事件可促成提前受控复查；定期扫描保留；不能将系统调度或忙任务等待误认为硬实时保证。"]),
      ("MO13","旧版监听只入待办","M10",["仅在方案管理中绑定目录并启旧版监听，不建独立自动监控。","Create新bin，等待至少30秒周期。"],["只生成待办，不自动改文件；待办来源方案明确。"]),
      ("MO14","只读属性变化","M06",["先让旧版监听完成基线；使用资源管理器属性只改文件只读，不改内容。"],["属性变化可发现；记录后仍仅待确认。新独立监控是否处理需遵循已授权规则，不是属性变化就可越权。"]),
      ("MO15","同秒修改线索","M06",["对已存在的小bin快速修改两次，保证两次修改时间纳秒变化；记录操作时刻。"],["后续快照能识别最终变化；不要求每次事件各产生一条任务，稳定窗口重置。"]),
      ("MO16","移除配置保留记录","M01",["产生检查记录后移除监控，先取消再确认。"],["取消保留配置；确认停止并移除，历史与运行记录保留，不删文件。"]),
      ("MO17","同目录重复配置约束","M01",["同一授权根尝试创建第二项独立监控。"],["有明确限制提示；不同根可分别配置。"]),
      ("MO18","监控冲突转人工","M02",["在预计目标位置预置不同内容同名文件，采用skip，新增匹配源。"],["冲突进入人工检查；不覆盖、不静默无限重试同一文件版本。"]),
    ]
    for cid,title,g,steps,expected in monitor_specs:add(cid,monitor,title,g,steps,expected,priority="P0" if cid in {"MO02","MO03","MO04","MO09","MO10","MO11","MO18"} else "P1",rule=g)
    duplicate="09_重复识别与建议"
    for cid,title,g,steps,expected in [
      ("DU01","内容确认与空间","D01",["只扫描D01输入并开始重复检测；先不选择副本。","对照本资料的D01预期组清单。"],["PDF3份、PNG2份、空文件2份合计3个内容组；同大小异内容不合并；各路径、每份大小、合计与副本空间一致。"]),
      ("DU02","同名异内容线索","D01",["切换同名线索，查找Report.pdf。"],["同名甲和同名乙两项列为线索但不属于同内容组；不能从名称线索自动勾选隔离。"]),
      ("DU03","建议不是质量判断","D01",["阅读每组保留建议与首项；不执行处理。"],["首项只是路径排序，不保证质量更高；界面不应声称所有其余项可无条件删除。"]),
      ("DU04","每组至少保留一份","D01",["尝试勾选一组所有文件，取消再重选。"],["不允许将整组都隔离；未选择原件保持。没有自动删除。"]),
      ("DU05","人工隔离另行确认","D01",["明确选择一个PDF副本，生成隔离预览；先取消执行，再确认。","检查源根.FileFlow_重复隔离，随后历史撤销。"],["生成预览不搬文件；确认后仅所选副本移动；至少一份原件保留；撤销核对内容并恢复。"]),
      ("DU06","检测后副本变化","D01",["检测后Append修改一个拟隔离副本，再生成或执行隔离预览。"],["重校验拒绝变化项，不把已不同的文件继续按原重复结论移动。"]),
      ("DU07","内容与同名分页","D02",["检测55组，分别在内容及同名模式翻页。"],["每页50组；两模式均可到达后5组；切换模式回起点，不能把50当总共55的截断。"]),
      ("DU08","大组只展开前100","D03",["检测105份同内容，查看展开数和选择本页副本。"],["1组105份，说明仅展开前100；不可见文件不被顺带选择；至少留一份。"]),
      ("DU09","硬链接不是独立副本","D04",["准备能力清单确认硬链接已创建，再检测。"],["原件与硬链接别名不能当作两份可回收内容副本；无硬链接支持记阻塞。"]),
      ("DU10","附加数据流保护","D04",["确认ADS已创建；检测并尝试copy/跨盘预览该文件。"],["查重跳过或明确提示；不支持的复制/跨盘移动拒绝，不能丢附加数据流。"]),
      ("DU11","取消与结果恢复","S03",["开始检测过程中取消；若过快未触发则记录并使用更大范围。","正常关闭重启查看已保存结果。"],["取消标记不完整，不可隔离；保存结果可恢复，不能把过期结果当实时。"]),
      ("DU12","不提供自动删除","D01",["检测并浏览所有结果、建议及操作入口；不点击执行。"],["检测前后文件位置内容不变；没有后台自动删除；隔离不是释放容量或永久删除。"]),
    ]:add(cid,duplicate,title,g,steps,expected,priority="P0",category="识别/人工建议")
    entries="10_右键拖放命令行"
    for cid,title,g,steps,expected in [
      ("EN01","安装更新移除菜单","E01",["先截图记录原菜单安装状态和当前程序位置。","在设置安装/更新菜单，未勾确认应不可确认；安装后从资源管理器右键样本。","取消移除一次；实际移除后若原来已安装，最后恢复指向正式程序的菜单。"],["仅当前用户菜单、中文名称；Windows11可在更多选项；不会修改其他程序菜单。"]),
      ("EN02","右键单文件不扫兄弟","E01",["右键输入/报告_01.pdf，选方案生成预览。"],["只处理所选文件，报告_02/03和TXT不被顺带纳入；新目录需要只读授权确认。"]),
      ("EN03","目录及空白处右键","E01",["分别右键输入文件夹和该目录空白处生成预览；不执行。"],["本次明确选择整个目录时可纳入其子项；路径不能因为末尾斜杠解析错误。"]),
      ("EN04","拖放新根与已授权根","E02",["拖入单文件，先取消授权，再重拖并确认；同根第二次拖放。"],["取消不建错误预览；新根确认只读；已授权根可直接选方案；只产生预览。"]),
      ("EN05","多根拖放与重叠去重","E02",["同时拖入E02输入/报告_01.pdf及整个E02输入，再加E03的单文件。"],["同一物理选中范围不重复；多根各建预览，先打开第一份，其余在待确认任务；未选兄弟只在选了整个目录时才纳入。"]),
      ("EN06","启动前与运行中转交","E04",["关闭应用，从CLI普通preview或右键启动，再用第二次右键提交另一个文件。"],["启动消息不因界面加载丢失；运行中复用实例，不提示必须关闭所有窗口才能接收；连续请求不互相覆盖。"]),
      ("EN07","帮助与方案列表中文输出","E04",["按命令行操作清单运行 --help 和 --list-profiles，记录退出码。"],["中文不乱码；返回方案真实ID/名称；退出0仅表示已接收或生成，不代表文件执行。"]),
      ("EN08","无界面多目录JSON","E04",["按附录命令使用 --headless --confirm-read --output，输入E04和E03单文件。"],["生成新JSON，readOnly=true、executed=false，各根只含选中路径；来源不移动。"]),
      ("EN09","拒绝无确认与覆盖输出","E04",["省略 --confirm-read，及重复使用已存在输出文件名，分别调用。"],["退出码2；原JSON内容不变，没有静默覆盖输出或执行文件整理。"]),
      ("EN10","参数与方案错误","E04",["调用 --execute、未知参数、缺失profile值、未知方案，记录退出码。"],["不支持的调用给错误；不存在的方案不默默变默认；不产生真实整理。"]),
      ("EN11","GUI选择范围持久化","E04",["外部单文件生成预览后关闭应用，重开继续或重建。"],["仍是原单文件范围，不扩成整个父目录；执行仍需明确确认。"]),
      ("EN12","批量命令并发","E04",["在两个终端分别执行无界面预览，使用不同输出文件。"],["请求串行或可靠转交，无数据锁冲突导致损坏；各自输出范围正确。"]),
    ]:add(cid,entries,title,g,steps,expected,priority="P0")
    negative="11_无效配置与安全拒绝"
    negative_specs=[
      ("NG01","无效JSON","JSON语法错误.json","语法错误，不创建方案"),
      ("NG02","未来格式版本","不支持版本.json","拒绝格式版本，不部分导入"),
      ("NG03","超过500规则","超过500条.json","明确数量上限，不部分导入"),
      ("NG04","超2MB","超过2MB.json","在受控大小限制下拒绝，不卡死或部分导入"),
      ("NG05","父目录越界","目标越界.json","拒绝../目标，不创建根外文件"),
      ("NG06","绝对目标路径","绝对路径.json","拒绝模板绝对盘符；应通过授权根选择目标"),
      ("NG07","非法正则","非法正则.json","拒绝错误正则，不保存半条规则"),
      ("NG08","未知模板变量","未知变量.json","明确模板变量错误，不产生字面残留变量文件"),
      ("NG09","补零位数超限","序号超限.json","拒绝counter:10"),
      ("NG10","缺少自定义变量","未定义环境变量.json","拒绝未定义env变量，不读取系统环境替代"),
      ("NG11","变量逃逸","自定义变量越界.json","拒绝通过变量生成../越界目标"),
      ("NG12","空替换原字符","空替换.json","拒绝replace空源字符"),
      ("NG13","设备名与数据流","设备名.json","拒绝Windows设备名CON，不触及设备"),
      ("NG14","命名中目录分隔","命名含目录.json","命名只生成单文件；目录应在目标文件夹中设置"),
      ("NG15","回收非末尾","回收非末尾.json","拒绝终止动作放中间"),
      ("NG16","覆盖与多动作组合","多动作覆盖.json","明确暂不支持，不能按危险降级方案执行"),
      ("NG17","大小倒置","大小区间倒置.json","拒绝min大于max"),
      ("NG18","空规则与方案名称","空方案名.json","该包规则名和方案名同时为空；规则名校验必须拒绝，不留下部分导入。UI新建方案空名另见PR13。"),
      ("NG19","方案监听间隔过小","方案间隔过小.json","方案旧监听最小30秒，不与独立监控5秒混淆"),
      ("NG20","超过12个动作","超过12个动作.json","拒绝13步动作链，不自动截断为12步"),
      ("NG21","混合有效与无效规则的原子性","混合有效无效规则.json","整个包不导入，不能只保存前一条有效规则"),
      ("NG22","空AND条件组","空条件组.json","拒绝空组合，不将其视为匹配所有文件"),
      ("NG23","超过50个子条件","条件组超过50项.json","拒绝超限条件，不部分保留"),
      ("NG24","自定义变量超过32项","超过32个变量.json","拒绝33项变量，不静默丢弃多出的变量"),
      ("NG25","未知条件类型","未知条件类型.json","拒绝无法识别的条件类型，不默认为全部文件"),
    ]
    for cid,title,name,expect in negative_specs:add(cid,negative,title,"P02",[f"记录现有方案和规则数；从 00_说明与规则包/无效导入包/{name} 尝试导入。","记录错误文本及方案/规则数量，不对输入样本执行任何操作。"],[expect,"原有已保存方案、规则和文件保持。"],priority="P0",category="预期拒绝")
    for cid,title,steps,expected in [
      ("VA01","独立监控范围校验",["填写空根、间隔4秒、稳定4秒、86401秒及排除../越界，逐项保存尝试。"],["无效设置拒绝；独立监控合法范围5～86400秒；已有监控不被半保存。"]),
      ("VA02","方案与规则开关范围",["测试规则停用、方案停用、来源范围不含本根三种状态。"],["不生成可执行匹配；测试器可按启用模拟，但不能绕过真实执行范围。"]),
      ("VA03","不支持动作不冒充已实现",["查看压缩/解压、EXIF、系统环境变量、现代一级菜单和命令行执行入口。"],["没有把未实现功能显示成成功；这些不作为本轮必通过的正向动作。"]),
    ]:add(cid,negative,title,"P01",steps,expected,category="预期拒绝/范围")
    final="12_记录与收尾"
    add("FN01",final,"正式配置恢复与测试收尾","H01",["暂停并关闭所有实测监控，撤销或明确保留实测操作，处理待确认预览。","移除仅本轮添加的测试规则/方案/授权；恢复原正式监控和菜单状态。","保存结果、日志截图、JSON与必要备份；不要直接删除仍需撤销的备份区。"],["正式配置未被测试污染；未完成恢复项清单明确；所有结论由测试人填写，没有把未执行/阻塞当作通过。"],priority="P0")


def negative_packages(m: Materials):
    base=copy.deepcopy(m.packages['P03'])
    result={}
    def altered(name, mutate):
        value=copy.deepcopy(base);mutate(value);result[name]=value
    altered("不支持版本.json",lambda v:v.update(formatVersion=999))
    altered("超过500条.json",lambda v:v.update(rules=[dict(v['rules'][0],id=f"negative-{i}") for i in range(501)]))
    for name,field,value in [("目标越界.json","targetFolder","../越界"),("绝对路径.json","targetFolder","D:/不应创建"),("未知变量.json","renameTemplate","{unknown}.pdf"),("序号超限.json","renameTemplate","{counter:10}.pdf"),("未定义环境变量.json","targetFolder","{env:UNDEFINED}"),("空替换.json","renameTemplate","{filename|replace::x}.pdf"),("设备名.json","renameTemplate","CON"),("命名含目录.json","renameTemplate","子目录/文件.pdf")]:
        altered(name,lambda v,f=field,x=value:v['rules'][0].update({f:x}))
    altered("非法正则.json",lambda v:v['rules'][0].update(condition=dict(type="nameRegex",value="[")))
    altered("自定义变量越界.json",lambda v:v['rules'][0].update(targetFolder="{env:项目}",variables={"项目":"../越界"}))
    altered("回收非末尾.json",lambda v:v['rules'][0].update(actions=[dict(action="recycle"),dict(action="move",targetFolder="归档")]))
    altered("多动作覆盖.json",lambda v:v['rules'][0].update(conflict="backupReplace",actions=[dict(action="copy",targetFolder="归档")]))
    altered("大小区间倒置.json",lambda v:v['rules'][0].update(condition=dict(type="sizeBetween",min=100,max=10)))
    altered("空方案名.json",lambda v:(v['profile'].update(name=""),v['rules'][0].update(name="")))
    altered("方案间隔过小.json",lambda v:v['profile'].update(intervalSeconds=4))
    altered("超过12个动作.json",lambda v:v['rules'][0].update(actions=[dict(action="copy",targetFolder=f"归档{i}") for i in range(13)]))
    altered("混合有效无效规则.json",lambda v:v['rules'].append(dict(v['rules'][0],id="invalid-second-rule",targetFolder="../越界")))
    altered("空条件组.json",lambda v:v['rules'][0].update(condition=dict(type="all",conditions=[])))
    altered("条件组超过50项.json",lambda v:v['rules'][0].update(condition=dict(type="all",conditions=[dict(type="extension",value="pdf") for _ in range(51)])))
    altered("超过32个变量.json",lambda v:v['rules'][0].update(variables={f"项目{i}":"值" for i in range(33)}))
    altered("未知条件类型.json",lambda v:v['rules'][0].update(condition=dict(type="unsupportedContentReader",value="keyword")))
    folder=m.support/"无效导入包";folder.mkdir(exist_ok=True)
    for name,value in result.items():(folder/name).write_text(json.dumps(value,ensure_ascii=False,indent=2),encoding="utf-8")
    (folder/"JSON语法错误.json").write_text('{"formatVersion":1, INVALID_JSON',encoding="utf-8")
    (folder/"超过2MB.json").write_text(json.dumps(base,ensure_ascii=False)+" "*(2*1024*1024+1),encoding="utf-8")


def overview(m: Materials):
    source=m.root
    cli=r"D:\AI_Work\FileFlow\FileFlow-CLI.cmd"
    e4=source/m.groups['E04']/"输入/中文 空格_😀.pdf"
    e3=source/m.groups['E03']/"输入/报告_01.pdf"
    return f"""# FileFlow {VERSION} 全模块人工实测手册

**本资料只完成准备。所有用例状态均为“未执行”，没有启动FileFlow、运行产品测试、导入规则或修改正式应用配置。预期结果是验收要求，不是实测结论。**

- 资料根：`{source}`
- 生成时刻（香港时区）：{m.now.isoformat(timespec='seconds')}
- 版本：1.8.0；实际测试前以设置页版本为准。
- 原有 `D:\\AI_Work\\FileFlow_Test` 内容不覆盖、不清空。每次生成新一轮根目录。
- 根目录以点开头，避免父目录的FileFlow默认监控将整批资料误当日常文件。它不是加密或访问权限。**不要授权整个资料根或整个FileFlow_Test来执行整理；每例只选对应“输入”，需要时再授权同场景“目标”。**

## 1. 操作顺序与安全范围

1. 正常关闭FileFlow，先由测试人复制正式数据目录作配置备份；保存原正式监控、授权目录和右键菜单状态截图。本次没有替你备份/改动AppData。
2. 启动 `D:\\AI_Work\\FileFlow\\Start-FileFlow.cmd`，核对1.8.0。测试前暂停正式监控，尤其不能把真实下载、照片或办公目录用于写入测试。
3. 完成启动/授权、扫描、规则测试器等只读项目，再做方案管理、复制、移动、撤销与冲突。每个有副作用用例必须使用干净的对应场景。
4. 监控用例最后执行，先“仅生成预览”，再对本轮样本明确确认自动授权。一个监控用例结束后暂停/关闭，不让它影响下一个用例。
5. 外部入口、异常恢复、压力/环境条件用例分开做；最后按FN01恢复正式配置。
6. Windows菜单和暂停/取消以当前UI按钮为准；仅数据样本由本次脚本创建。不要运行项目原有native_smoke、Playwright、cargo test或verify脚本来代替本轮人工记录。

推荐分三轮：P0安全与主流程；P1全功能；边界/可选环境条件。不要把未触发的暂停、未具备的跨盘/网络/小容量盘条件记为通过。
首次记录同时填写Windows版本、系统时区、磁盘类型/可用空间及是否使用管理员账户。本轮时间样本按香港+08:00准备，软件按系统本机时区计算；不要为迁就预期而自动更改系统时区。

## 2. 文件和样本说明

- 每个场景含“输入”“目标”“记录”。规则包、基线和本文位于00_说明与规则包，不属于扫描输入。
- PDF、PNG、WAV和ZIP样本中有真实有效的小样本。标有“仅分类占位”的Office、JPEG、MP4、7z等，以及规则条件下的扩展名样本，仅测试名称/扩展名/元数据，不用于验证Office或媒体格式是否可打开。
- R01～R35的候选文件及T01的IMG_20260812.jpg也属于属性/模板占位样本；不要把不能在媒体或Office软件中打开当作FileFlow故障。
- `不要处理.txt`、`保留哨兵.keep`和越界哨兵用于观察误处理，不应被PDF规则搬走。
- 大小规则单位为字节：100KB=102400字节；大于/小于是严格边界，介于是包含两端的闭区间。
- 年/月/日模板来自**文件修改时间和本机时区**，不解析IMG文件名或EXIF。T01固定创建/修改时间为2026-08-12 14:30:00 +08:00；其输入有两份文件，序号按完整相对路径排序，不保证IMG总是001。
- 时间相对用例锚定生成时刻。隔天、本周跨周或跨月再测时，应创建新一轮资料；不要把样本过期算作软件失败。R14～R17及属性用例依赖Windows元数据设置成功。
- S04默认含100005个小文件，只用于安全上限，禁止执行整理；S06超过128层。不要将两者作为普通成功扫描的前置。
- A09默认32×2MiB，用于步骤边界暂停。SSD上可能很快；未触发可由测试人用Large辅助模式增加样本，不是软件必须故意变慢。
- 硬链接、ADS和junction的创建情况见“准备能力.json”；未创建的前置应标阻塞。junction的越界目标仍在本套资料中，但在B01输入授权根之外，不连接真实用户目录。

## 3. 统一规则包使用步骤

1. 在设置中授权场景“输入”为源根S。复制/移动到另一个根时，另授权同场景“目标”为T。
2. 管理方案→导入 `有效规则包/场景ID.json`。导入会生成**新ID、停用方案和规则、清空所有目录绑定**，这是安全设计。
3. 条件用例R01～R35优先使用规则测试器。它按启用模拟，只读根的预计动作可以显示阻止；“条件匹配”和“具备写权限”是两回事。
4. 真实整理用例先检查并启用方案、启用对应规则，只保留本用例规则；复制/移动时在编辑器绑定目标根T，目标子目录通常保持“已整理”。若不绑定T，默认目标会落在当前源授权根内，不能误报软件搬错盘。
5. **复制**要求目标可写；**移动/重命名/回收**还要求来源可写。应用读写授权与文件的Windows只读属性分别测试，不能混淆。
6. 预览后先看原路径、目标、状态、步骤分组和数目，再明确勾确认。执行完到历史独立确认撤销；空目录保留属预期。
7. 需要复测时使用下方“恢复干净场景副本”，不要把上一个用例的残留当初始数据，也不直接覆盖已变化资料。

## 4. 辅助脚本：仅供测试人手动调用

本次没有运行以下模式。辅助脚本不能启动FileFlow或判断用例通过，只能在带有本套资料标识的目录内操作，拒绝重解析点路径。新文件使用CreateNew，不覆盖已有文件。

```powershell
$data = '{str(source).replace("'", "''")}'
$helper = Join-Path $data '00_说明与规则包\\辅助脚本\\manual_test_activity.ps1'
# 占用：将<本例源PDF绝对路径>换成C06等对应文件；完成用例后在辅助窗口按回车释放
powershell -ExecutionPolicy Bypass -File $helper -Mode Lock -Path '<本例源PDF绝对路径>'
# 变更：仅用于预览后变化或撤销前篡改用例
powershell -ExecutionPolicy Bypass -File $helper -Mode Append -Path '<本例要变更的已有样本路径>'
# 新增稳定文件：只能指定尚不存在的新文件名
powershell -ExecutionPolicy Bypass -File $helper -Mode Create -Path '<M01等本例输入目录>\\新建.bin'
# 模拟下载：写10块×1MiB，每3秒一块；以.part结尾时结束后改名去掉.part
powershell -ExecutionPolicy Bypass -File $helper -Mode Grow -Path '<M03输入目录>\\下载.bin.part' -Seconds 3 -Chunks 10
# 可选扩大体积：256MiB真实字节，不是稀疏文件；仅在你确认容量足够时运行
powershell -ExecutionPolicy Bypass -File $helper -Mode Large -Path '<A09输入目录>\\额外大样本.bin' -Megabytes 256
```

`<...>`是需要手动替换的占位提示，不可原样执行。Grow不是下载器，每块写完会释放句柄，以便区分稳定窗口和文件占用保护；生成.bin是模拟字节流，不验证2GB视频或编码健康度。Large有容量余量检查；不要为了低空间用例填满真实工作盘。

下面两条是当前原始场景的可直接使用例子；先完成对应CF07/MO03用例的应用前置，再在另一个终端手动运行。恢复到新副本后须替换成副本目录，不能继续锁旧样本。

```powershell
$lockedPdf = Join-Path $data '{m.groups['C06']}\\输入\\报告_01.pdf'
powershell -ExecutionPolicy Bypass -File $helper -Mode Lock -Path $lockedPdf
# 完成占用用例并按Enter释放后，另做下载用例：
$download = Join-Path $data '{m.groups['M03']}\\输入\\下载.bin.part'
powershell -ExecutionPolicy Bypass -File $helper -Mode Grow -Path $download -Seconds 3 -Chunks 10
```

### 恢复干净场景副本

完成或暂停相关监控后，由测试人运行下式。它从原始资料归档创建全新的场景副本，不覆盖旧场景、不清空目录、不修改应用数据库。新副本需要重新选作S/T，旧ID与监控绑定不会自动跟过来。

```powershell
python "$data\\00_说明与规则包\\辅助脚本\\prepare_manual_acceptance.py" --restore-case C03 --dataset "$data"
```

保存的SHA-256/大小/时间/属性是资料创建基线，不是本轮通过记录。原始归档中的硬链接恢复会重建关联；ADS和junction按能力清单恢复，失败会提示，不可记通过。

## 5. 命令行专项操作

在测试用PowerShell终端运行；不要把以下命令当作已执行结果。输出文件名每次用新名称。

```powershell
& '{cli}' --help
& '{cli}' --list-profiles
& '{cli}' preview --profile '默认方案' -- '{e4}'
& '{cli}' preview --headless --confirm-read --profile default --output (Join-Path $data '00_说明与规则包\\记录\\首次计划.json') -- '{e4}' '{e3}'
$LASTEXITCODE
# 负向：应退出2；不得执行整理
& '{cli}' --execute
```

默认方案若已被停用或绑定正式目录，请改用新建的独立实测方案ID，不能为了让测试通过修改正式方案范围。JSON计划readOnly=true、executed=false；有条件命中但来源/目标只读时可有blocked，不代表命令行失败。重复输出名称应拒绝且原文件不变。GUI请求退出0只表示已接收，不代表完成整理。

## 6. 数据期望与证据

- 场景文件清单/大小/原始SHA-256：`原始文件基线.jsonl`。
- 每场景文件数、默认可见范围、属性、容量：`场景摘要.json`。它根据资料生成记录汇总，不是运行FileFlow扫描得到的结果。
- D01预期：PDF3份一组、PNG2份一组、空文件2份一组，共3内容组；同名Report的AAAA/BBBB不同内容不成组。D02为55组，每组2份；D03为1组105份。
- 每例截图、错误文本和CLI输出保存到该场景“记录”，命名用用例ID，例如CF03_执行前.png、CF03_撤销后.png。
- 特别观察：原件/副本的hash是否保留、旧目标/哨兵是否误动、是否存在未确认执行、重试是否重复成功步骤、是否把同名异内容当重复。
- 不具备真实跨盘、UNC、小容量测试盘、极端ACL或安全中断环境时，标“阻塞/环境不足”。不创建分区、不格式化、不修改全盘ACL、不强制断电。

## 7. 本版本范围与缺陷判定

- 覆盖备份限单动作；多动作覆盖被拒绝属预期，不作为“已支持复杂覆盖”验收。
- 复杂动作链失败后需先撤销成功步骤再重扫；无后台无限/延迟自动重试队列。
- 暂停/取消在当前文件步骤安全结束后生效；没有要求中断一半字节传输。
- 没有PDF/视频内部格式损坏识别；分类占位文件不能拿来验解码。
- 没有EXIF拍摄时间、正文关键词、压缩/解压动作、现代一级右键菜单或命令行执行开关。
- 重复检测不自动删除；已有隔离也是单独确认的移动，且不会释放磁盘容量。
- 原数据目录升级到schema6后的更旧版本兼容不是随便覆盖EXE试验；需要独立副本环境，不能破坏正式配置。

**P0阻断项**：未确认改动文件、越界写入、错误覆盖、删除原件、丢附加数据流、原选择范围扩大、不能解释的内容改变、将未完成或失败误报成功。发现后先暂停所有实测监控，保存证据和当前资料，不反复重试掩盖现场。

**记录规则**：通过=已逐条实际完成并有证据；失败=实际结果违反预期；阻塞=缺前置/未触发/环境不支持；不适用需原因。所有生成的默认状态都是未执行。

## 8. 逐项用例

以下每项均需填写实际结果、证据路径、测试人、时间；预期文字不是实际结果。HTML文档可筛选、填记录并导出JSON；浏览器本地记录不能代替导出的结果文件。
"""


def write_documents(m: Materials):
    header=overview(m)
    parts=[header]
    for module in sorted(set(c['module'] for c in CASES)):
        parts.append(f"\n## {module}\n")
        for c in (c for c in CASES if c['module']==module):
            folder=m.groups[c['fixture']]
            parts.extend([f"\n### {c['id']} · {c['title']}（{c['priority']}，未执行）\n",f"- 资料：`{folder}`；S=`{folder}/输入`；T=`{folder}/目标`。\n- 前置：{c['precondition']}\n- 类型：{c['category']}。\n"])
            if c['rule']:parts.append(f"- 规则包：`00_说明与规则包/有效规则包/{c['rule']}.json`。\n")
            parts.append("\n操作：\n\n"+"\n".join(f"{i}. {v}" for i,v in enumerate(c['steps'],1))+"\n\n预期：\n\n"+"\n".join("- "+v for v in c['expected'])+"\n\n记录：□未执行 □通过 □失败 □阻塞 □不适用；实际：____；证据：____；测试人/日期：____。\n")
    markdown="\n".join(parts)
    (m.support/"全模块人工测试手册.md").write_text(markdown,encoding="utf-8")
    (m.support/"测试用例与记录.json").write_text(json.dumps(dict(version=VERSION,dataset=str(m.root),generatedAt=m.now.isoformat(),executed=False,cases=CASES),ensure_ascii=False,indent=2),encoding="utf-8")
    (m.support/"记录").mkdir(exist_ok=True)
    # Standalone HTML: no network, no automatic filesystem or application calls.
    intro='<div class="intro"><h1>FileFlow 1.8.0 全模块人工实测</h1><p><strong>仅资料准备，全部未执行。</strong>预期结果不等于实测结论；本页不会调用FileFlow或自动运行测试。</p><p>先阅读下方完整操作手册，再按ID执行。状态与备注可留在本机浏览器；完成后务必导出JSON，换浏览器/清理缓存会失去本地记录。</p><details><summary>完整操作说明、命令与范围</summary><pre>'+html.escape(header)+'</pre></details></div>'
    cards=[]
    for c in sorted(CASES,key=lambda c:(c['module'],c['id'])):
        folder=m.groups[c['fixture']]
        cards.append('<article data-module="'+html.escape(c['module'],quote=True)+'" data-id="'+c['id']+'"><h3>'+html.escape(c['id']+' · '+c['title'])+' <small>'+c['priority']+'</small></h3><p><b>资料：</b><code>'+html.escape(str(m.root/folder))+'</code></p><p><b>前置：</b>'+html.escape(c['precondition'])+'</p>'+('<p><b>规则包：</b><code>有效规则包/'+html.escape(c['rule'])+'.json</code></p>' if c['rule'] else '')+'<b>操作</b><ol>'+''.join('<li>'+html.escape(x)+'</li>' for x in c['steps'])+'</ol><b>预期（不是实测结果）</b><ul>'+''.join('<li>'+html.escape(x)+'</li>' for x in c['expected'])+'</ul><div class="record"><label>结果 <select class="status">'+''.join('<option>'+v+'</option>' for v in ['未执行','通过','失败','阻塞','不适用'])+'</select></label><label>测试人 <input class="tester"></label><label>时间 <input class="date" type="datetime-local"></label><label>证据路径 <input class="evidence"></label><label class="wide">实际结果、差异、环境和恢复情况<textarea class="actual" rows="3"></textarea></label></div></article>')
    modules=''.join('<option>'+html.escape(v)+'</option>' for v in sorted(set(c['module'] for c in CASES)))
    css='body{font:15px/1.7 "Microsoft YaHei",sans-serif;background:#f3f5f8;color:#263849;max-width:1150px;margin:auto;padding:24px}h1{font-size:25px}article,.intro{background:white;border:1px solid #d8e0e8;border-radius:6px;padding:22px;margin:18px 0}article h3{margin:0 0 10px}small{font-size:12px;color:#6f8090}code,pre{overflow-wrap:anywhere;white-space:pre-wrap}pre{font:13px/1.8 "Microsoft YaHei",monospace}.toolbar{position:sticky;top:0;background:#e9eff6;padding:12px;display:flex;gap:8px;flex-wrap:wrap;z-index:2;border:1px solid #cdd8e4}.toolbar input{flex:1;min-width:200px}input,select,textarea,button{font:inherit;padding:6px;border:1px solid #bccbd9;border-radius:3px}button{background:#fff;cursor:pointer}.record{display:grid;grid-template-columns:1fr 1fr;gap:10px;border-top:1px solid #d9e1e8;padding-top:14px}.record label{display:flex;flex-direction:column}.wide{grid-column:1/-1}.summary{font-weight:bold}article[hidden]{display:none} @media print{body{padding:0;max-width:none;background:#fff}.toolbar,button{display:none}article{break-inside:avoid;box-shadow:none}.intro details{display:block}.intro pre{font-size:9px}.record{font-size:11px}h3{break-after:avoid}}'
    script='''const key=__KEY__;const root=__ROOT__;const cards=[...document.querySelectorAll('article')];let state={};try{state=JSON.parse(localStorage.getItem(key)||'{}')}catch{};
const fields=['status','tester','date','evidence','actual'];function persist(){try{localStorage.setItem(key,JSON.stringify(state))}catch{document.querySelector('#note').textContent='本地保存不可用，请及时导出记录。'}}
function summary(){const counts={};for(const card of cards){const s=card.querySelector('.status').value;counts[s]=(counts[s]||0)+1;}document.querySelector('#summary').textContent='共 '+cards.length+' 项：'+Object.entries(counts).map(([k,v])=>k+' '+v).join(' / ');}
for(const card of cards){const id=card.dataset.id;for(const field of fields){const input=card.querySelector('.'+field);input.value=(state[id]||{})[field]||(field==='status'?'未执行':'');input.addEventListener('input',()=>{state[id]=Object.fromEntries(fields.map(f=>[f,card.querySelector('.'+f).value]));persist();summary();});}}
function filter(){const q=document.querySelector('#search').value.toLowerCase(),m=document.querySelector('#module').value,s=document.querySelector('#status').value;for(const card of cards){card.hidden=!!((m&&card.dataset.module!==m)||(s&&card.querySelector('.status').value!==s)||(q&&!card.textContent.toLowerCase().includes(q)));}}
for(const el of document.querySelectorAll('.toolbar input,.toolbar select'))el.addEventListener('input',filter);
document.querySelector('#export').onclick=()=>{const records=cards.map(c=>({id:c.dataset.id,module:c.dataset.module,...Object.fromEntries(fields.map(f=>[f,c.querySelector('.'+f).value]))}));const b=new Blob([JSON.stringify({version:'1.8.0',dataset:root,exportedAt:new Date().toISOString(),records},null,2)],{type:'application/json;charset=utf-8'});const a=document.createElement('a');a.href=URL.createObjectURL(b);a.download='FileFlow_人工测试记录_'+new Date().toISOString().slice(0,10)+'.json';a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);};document.querySelector('#print').onclick=()=>window.print();summary();'''
    script=script.replace('__KEY__',json.dumps('fileflow-manual-'+m.root.name,ensure_ascii=True)).replace('__ROOT__',json.dumps(str(m.root),ensure_ascii=True))
    page='<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>FileFlow 1.8.0 人工测试手册与记录</title><style>'+css+'</style><body>'+intro+'<div class="toolbar"><input id="search" placeholder="搜索用例ID、功能、关键词"><select id="module"><option value="">所有模块</option>'+modules+'</select><select id="status"><option value="">所有结果</option>'+''.join('<option>'+x+'</option>' for x in ['未执行','通过','失败','阻塞','不适用'])+'</select><button id="export">导出人工记录JSON</button><button id="print">打印当前筛选</button></div><p id="summary" class="summary"></p><p id="note"></p>'+''.join(cards)+'<script>'+script+'</script></body></html>'
    (m.support/"全模块人工测试手册.html").write_text(page,encoding="utf-8")
    (m.root/"先读我.txt").write_text(f"FileFlow {VERSION} 人工测试资料，尚未执行任何用例。\n请先打开：00_说明与规则包\\全模块人工测试手册.html\n不要授权整个资料根做整理，只选每例输入目录。\n资料基线不是通过记录。全部 {len(CASES)} 项均未执行。\n",encoding="utf-8-sig")
    return markdown,page


def archive(m: Materials):
    baseline=m.support/"原始文件基线.jsonl"
    with baseline.open('w',encoding='utf-8') as f:
        for entry in m.files:f.write(json.dumps(entry,ensure_ascii=False)+'\n')
    (m.support/"准备能力.json").write_text(json.dumps(m.capabilities,ensure_ascii=False,indent=2),encoding='utf-8')
    summary=[]
    for key,folder in m.groups.items():
        records=[r for r in m.files if r['group']==key]
        visible=[r for r in records if r['path'].startswith(folder+'/输入/') and not any(part.startswith('.') for part in Path(r['path']).parts) and not r['attributes'] & 6]
        inputs=[r for r in records if r['path'].startswith(folder+'/输入/')]
        summary.append(dict(id=key,folder=folder,files=len(records),inputFiles=len(inputs),inputBytes=sum(r['size'] for r in inputs),defaultVisibleInputFiles=len(visible),bytes=sum(r['size'] for r in records)))
    (m.support/"场景摘要.json").write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding='utf-8')
    # Archive original data only. Junctions are declarations, never traversed; hardlink aliases are reconstructed.
    with zipfile.ZipFile(m.support/"原始资料_按场景恢复.zip",'x',zipfile.ZIP_DEFLATED,compresslevel=1) as z:
        for index,entry in enumerate(m.files):
            if not entry.get('linkTo'):z.write(native(m.root/entry['path']),arcname=entry['path'])
            if index and index%25000==0:print(f"Archived {index}/{len(m.files)} creation records",flush=True)
    return summary


def restore_case(dataset: Path, key: str):
    info=json.loads((dataset/'.fileflow-manual-dataset.json').read_text(encoding='utf-8'))
    group=info['groups'].get(key)
    if not group or Path(group).name!=group or '/' in group or '\\' in group or group in {'.','..'}:raise SystemExit('Unknown or unsafe scenario ID.')
    if info.get('kind')!='fileflow-manual-materials':raise SystemExit('Not a generated manual dataset.')
    target=dataset/'99_重置副本'/(group+'_'+dt.datetime.now(TZ).strftime('%H%M%S')+'_'+uuid.uuid4().hex[:6])
    target.mkdir(parents=True,exist_ok=False)
    for part in ('输入','目标','记录'): (target/part).mkdir()
    for relative in info.get('emptyDirectories',[]):
        path=Path(relative)
        if path.parts and path.parts[0]==group and '..' not in path.parts:Path(native(target/Path(*path.parts[1:]))).mkdir(parents=True,exist_ok=True)
    records=[]
    with (dataset/'00_说明与规则包/原始文件基线.jsonl').open(encoding='utf-8') as f:
        for line in f:
            record=json.loads(line)
            if record['group']==key:records.append(record)
    def location(relative):
        p=Path(relative)
        if p.is_absolute() or '..' in p.parts or p.parts[0]!=group:raise ValueError('Unsafe archive path')
        return target/Path(*p.parts[1:])
    warnings=[]
    with zipfile.ZipFile(dataset/'00_说明与规则包/原始资料_按场景恢复.zip') as z:
        for r in records:
            if r.get('linkTo'):continue
            path=location(r['path']);Path(native(path.parent)).mkdir(parents=True,exist_ok=True)
            with z.open(r['path']) as src,open(native(path),'xb') as dest:shutil.copyfileobj(src,dest)
        for r in records:
            if r.get('linkTo'):os.link(native(location(r['linkTo'])),native(location(r['path'])))
        for r in records:metadata(location(r['path']),r['created'],r['mtimeNs']/1_000_000_000,r['attributes'] & 7)
    for c in info['capabilities']:
        if not c.get('created'):continue
        try:
            source=Path(c['path']);rel=source.relative_to(dataset/group)
        except ValueError:continue
        if c['kind']=='ads':
            with open(native(target/rel)+':'+c['stream'],'xb') as f:f.write(c['data'].encode())
        elif c['kind']=='junction':
            oldtarget=Path(c['target'])
            try:newtarget=target/oldtarget.relative_to(dataset/group)
            except ValueError:newtarget=oldtarget
            if not newtarget.is_relative_to(dataset):raise ValueError('Unsafe junction target')
            ps=lambda s:"'"+str(s).replace("'","''")+"'"
            r=subprocess.run(['powershell','-NoProfile','-NonInteractive','-Command',"$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path "+ps(target/rel)+" -Target "+ps(newtarget)+" | Out-Null"],capture_output=True)
            if r.returncode:warnings.append('Junction recreation failed: '+str(rel))
    print(json.dumps(dict(restoredTo=str(target),files=len(records),warnings=warnings,executedProductTests=False,overwrite=False),ensure_ascii=False,indent=2))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target',default=r'D:\AI_Work\FileFlow_Test')
    parser.add_argument('--limit-files',type=int,default=100005)
    parser.add_argument('--restore-case')
    parser.add_argument('--refresh-docs',action='store_true',help='Update prepared instructions/rule packages only, preserving the sample corpus')
    parser.add_argument('--dataset',type=Path)
    parser.add_argument('--publish',type=Path,help='Copy generated user-facing manuals into this output folder')
    args=parser.parse_args()
    if args.refresh_docs:
        if not args.dataset:parser.error('--dataset is required')
        root=args.dataset.resolve()
        info=json.loads((root/'.fileflow-manual-dataset.json').read_text(encoding='utf-8'))
        if info.get('kind')!='fileflow-manual-materials':raise SystemExit('Not a generated manual dataset')
        m=Materials.__new__(Materials);m.root=root;m.now=dt.datetime.fromisoformat(info['generatedAt']);m.groups=info['groups'];m.capabilities=info['capabilities'];m.empty_dirs=info.get('emptyDirectories',[]);m.support=root/'00_说明与规则包'
        records=json.loads((m.support/'测试用例与记录.json').read_text(encoding='utf-8'))
        if any(c.get('status')!='未执行' for c in records['cases']):raise SystemExit('Manual results already entered; refusing to overwrite them')
        CASES.extend(c for c in records['cases'] if c['id'].startswith('R') and c['id'][1:].isdigit())
        m.packages={p.stem:json.loads(p.read_text(encoding='utf-8')) for p in (m.support/'有效规则包').glob('*.json')}
        build_cases(m);negative_packages(m)
        # These output directories were created by initial preparation; retain any tester evidence.
        write_documents(m)
        aux=m.support/'辅助脚本'
        for name in ['prepare_manual_acceptance.py','generate_real_test_data.py','manual_test_activity.ps1']:shutil.copyfile(Path(__file__).resolve().parent/name,aux/name)
        repository=Path(__file__).resolve().parent.parent
        if (repository/'AGENTS.md').exists():
            destination=repository/'docs/manual-acceptance-1.8.0';destination.mkdir(exist_ok=True)
            (destination/'人工测试手册.md').write_text((m.support/'全模块人工测试手册.md').read_text(encoding='utf-8').replace(str(root),'${TEST_ROOT}'),encoding='utf-8')
            (destination/'测试用例目录.json').write_text(json.dumps(dict(version=VERSION,executed=False,cases=CASES),ensure_ascii=False,indent=2),encoding='utf-8')
        if args.publish:
            args.publish.mkdir(parents=True,exist_ok=True)
            for filename in ['全模块人工测试手册.html','全模块人工测试手册.md','测试用例与记录.json']:shutil.copyfile(m.support/filename,args.publish/('FileFlow-1.8.0-'+filename))
        print(json.dumps(dict(root=str(root),cases=len(CASES),samplesChanged=False,executedProductTests=False),ensure_ascii=True));return
    if args.restore_case:
        if not args.dataset:parser.error('--dataset is required for restoration')
        restore_case(args.dataset.resolve(),args.restore_case);return
    if args.limit_files<100005:parser.error('Safety-limit fixtures require at least 100005 files')
    parent=Path(args.target).resolve();parent.mkdir(parents=True,exist_ok=True)
    if shutil.disk_usage(parent).free<1024**3:raise SystemExit('At least 1 GiB of free space is required; no dataset created.')
    now=dt.datetime.now(TZ)
    root=parent/(f'.FileFlow_人工实测_{VERSION}_'+now.strftime('%Y%m%d_%H%M%S')+'_'+uuid.uuid4().hex[:6])
    m=Materials(root,now)
    print('Creating fresh manual materials: '+str(root),flush=True)
    build_fixtures(m,args.limit_files);build_cases(m)
    rules=m.support/'有效规则包';rules.mkdir()
    for name,value in m.packages.items():(rules/(name+'.json')).write_text(json.dumps(value,ensure_ascii=False,indent=2),encoding='utf-8')
    negative_packages(m)
    aux=m.support/'辅助脚本';aux.mkdir()
    for name in ['prepare_manual_acceptance.py','generate_real_test_data.py','manual_test_activity.ps1']:
        shutil.copyfile(Path(__file__).resolve().parent/name,aux/name)
    info=dict(kind='fileflow-manual-materials',version=VERSION,root=str(root),generatedAt=now.isoformat(),groups=m.groups,capabilities=m.capabilities,emptyDirectories=m.empty_dirs,executedProductTests=False)
    (root/'.fileflow-manual-dataset.json').write_text(json.dumps(info,ensure_ascii=False,indent=2),encoding='utf-8')
    markdown,page=write_documents(m);summaries=archive(m)
    if args.publish:
        args.publish.mkdir(parents=True,exist_ok=True)
        for filename in ['全模块人工测试手册.html','全模块人工测试手册.md','测试用例与记录.json']:
            shutil.copyfile(m.support/filename,args.publish/('FileFlow-1.8.0-'+filename))
        (args.publish/'FileFlow-1.8.0-测试资料位置.txt').write_text('资料目录：'+str(root)+'\n全部用例未执行。先打开全模块人工测试手册.html。\n',encoding='utf-8-sig')
    # Keep the reusable manual specification in Git; bulky user samples stay outside the repository.
    repository=Path(__file__).resolve().parent.parent
    if (repository/'AGENTS.md').exists():
        destination=repository/'docs/manual-acceptance-1.8.0';destination.mkdir(exist_ok=True)
        relative=markdown.replace(str(root),'${TEST_ROOT}')
        (destination/'人工测试手册.md').write_text(relative,encoding='utf-8')
        (destination/'测试用例目录.json').write_text(json.dumps(dict(version=VERSION,executed=False,cases=CASES),ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps(dict(root=str(root),sampleFiles=len(m.files),sampleBytes=sum(r['size'] for r in m.files),scenarios=len(m.groups),cases=len(CASES),rulePackages=len(m.packages),allCaseStatus='未执行',executedProductTests=False,capabilities=m.capabilities),ensure_ascii=False,indent=2),flush=True)


if __name__=='__main__':main()
