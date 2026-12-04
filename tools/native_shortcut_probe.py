"""Read an owned test shortcut through IPersistFile without launching its target."""
import argparse
import ctypes
import json
import os
import uuid
from ctypes import wintypes as w
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--test-data-dir", required=True)
parser.add_argument("shortcut")
args = parser.parse_args()
data = Path(args.test_data_dir).resolve()
assert os.environ.get("FILEFLOW_DEV_DATA_DIR")
assert data == Path(os.environ["FILEFLOW_DEV_DATA_DIR"]).resolve()
shortcut = Path(args.shortcut).resolve()
assert shortcut.is_relative_to(data)

class GUID(ctypes.Structure):
    _fields_ = [("a", w.DWORD), ("b", w.WORD), ("c", w.WORD), ("d", ctypes.c_ubyte * 8)]

def guid(value):
    return GUID.from_buffer_copy(uuid.UUID(value).bytes_le)

def check(code):
    if code < 0:
        raise RuntimeError(f"Shortcut COM error: 0x{code & 0xffffffff:08X}")

def method(obj, index, result, *types):
    table = ctypes.cast(obj, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
    return ctypes.WINFUNCTYPE(result, ctypes.c_void_p, *types)(table[index])

ole = ctypes.WinDLL("ole32")
ole.CoInitializeEx.argtypes = [ctypes.c_void_p, w.DWORD]
ole.CoInitializeEx.restype = ctypes.c_long
check(ole.CoInitializeEx(None, 2))
ole.CoCreateInstance.argtypes = [ctypes.POINTER(GUID), ctypes.c_void_p, w.DWORD, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p)]
ole.CoCreateInstance.restype = ctypes.c_long
clsid = guid("00021401-0000-0000-c000-000000000046")
iid = guid("000214f9-0000-0000-c000-000000000046")
persist_iid = guid("0000010b-0000-0000-c000-000000000046")
link, persist = ctypes.c_void_p(), ctypes.c_void_p()
check(ole.CoCreateInstance(ctypes.byref(clsid), None, 1, ctypes.byref(iid), ctypes.byref(link)))
try:
    check(method(link, 0, ctypes.c_long, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))(link, ctypes.byref(persist_iid), ctypes.byref(persist)))
    check(method(persist, 5, ctypes.c_long, w.LPCWSTR, w.DWORD)(persist, str(shortcut), 0))
    target, arguments, description = (ctypes.create_unicode_buffer(32768) for _ in range(3))
    check(method(link, 3, ctypes.c_long, w.LPWSTR, ctypes.c_int, ctypes.c_void_p, w.DWORD)(link, target, len(target), None, 4))
    check(method(link, 10, ctypes.c_long, w.LPWSTR, ctypes.c_int)(link, arguments, len(arguments)))
    check(method(link, 6, ctypes.c_long, w.LPWSTR, ctypes.c_int)(link, description, len(description)))
    print(json.dumps({"target": target.value, "arguments": arguments.value, "description": description.value}, ensure_ascii=True))
finally:
    if persist:
        method(persist, 2, w.ULONG)(persist)
    method(link, 2, w.ULONG)(link)
    ole.CoUninitialize()
