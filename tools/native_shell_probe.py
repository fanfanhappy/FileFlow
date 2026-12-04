"""Exercise the real Explorer COM DLL without registering any system extension.
Invocation is permitted only for an explicitly identified isolated debug app.
"""
import argparse,ctypes,json,os,uuid
from pathlib import Path
from ctypes import wintypes as w
p=argparse.ArgumentParser();p.add_argument('--dll',required=True);p.add_argument('--expected-exe',required=True);p.add_argument('--test-data-dir');p.add_argument('--invoke',action='store_true');p.add_argument('paths',nargs='*');args=p.parse_args()
class GUID(ctypes.Structure):
    _fields_=[('Data1',w.DWORD),('Data2',w.WORD),('Data3',w.WORD),('Data4',ctypes.c_ubyte*8)]
def guid(s):return GUID.from_buffer_copy(uuid.UUID(s).bytes_le)
def ok(code):
    if code<0:raise RuntimeError(f'COM call failed: 0x{code & 0xffffffff:08X}')
def method(obj,index,result,*types):return ctypes.WINFUNCTYPE(result,ctypes.c_void_p,*types)(ctypes.cast(obj,ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents[index])
ole=ctypes.WinDLL('ole32');ole.CoInitializeEx.argtypes=[ctypes.c_void_p,w.DWORD];ole.CoInitializeEx.restype=ctypes.c_long;ok(ole.CoInitializeEx(None,2));ole.CoTaskMemFree.argtypes=[ctypes.c_void_p]
clsid=guid('276d7547-e979-4902-9ce5-a4c591a64684');factory_iid=guid('00000001-0000-0000-c000-000000000046');command_iid=guid('a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9')
dll=ctypes.WinDLL(str(Path(args.dll).resolve()));dll.DllGetClassObject.argtypes=[ctypes.POINTER(GUID),ctypes.POINTER(GUID),ctypes.POINTER(ctypes.c_void_p)];dll.DllGetClassObject.restype=ctypes.c_long;dll.DllCanUnloadNow.restype=ctypes.c_long
factory=ctypes.c_void_p();ok(dll.DllGetClassObject(ctypes.byref(clsid),ctypes.byref(factory_iid),ctypes.byref(factory)))
command=ctypes.c_void_p();ok(method(factory,3,ctypes.c_long,ctypes.c_void_p,ctypes.POINTER(GUID),ctypes.POINTER(ctypes.c_void_p))(factory,None,ctypes.byref(command_iid),ctypes.byref(command)))
def text(index):
    result=ctypes.c_void_p();ok(method(command,index,ctypes.c_long,ctypes.c_void_p,ctypes.POINTER(ctypes.c_void_p))(command,None,ctypes.byref(result)));value=ctypes.wstring_at(result);ole.CoTaskMemFree(result);return value
title,icon=text(3),text(4);assert title=='使用 FileFlow 整理';assert os.path.normcase(icon.rsplit(',',1)[0])==os.path.normcase(str(Path(args.expected_exe).resolve())),(icon,args.expected_exe)
array=ctypes.c_void_p();pidls=[]
try:
    if args.invoke:
        assert Path(args.expected_exe).parent.name=='debug','Only isolated debug builds may be invoked'
        assert args.test_data_dir and os.environ.get('FILEFLOW_DEV_DATA_DIR'),'Explicit isolated data directory required'
        assert Path(args.test_data_dir).resolve()==Path(os.environ['FILEFLOW_DEV_DATA_DIR']).resolve(),'Refusing non-owned data directory'
        assert 1<=len(args.paths)<=1000
        shell=ctypes.WinDLL('shell32');shell.SHParseDisplayName.argtypes=[w.LPCWSTR,ctypes.c_void_p,ctypes.POINTER(ctypes.c_void_p),w.DWORD,ctypes.POINTER(w.DWORD)];shell.SHParseDisplayName.restype=ctypes.c_long;shell.SHCreateShellItemArrayFromIDLists.argtypes=[w.UINT,ctypes.POINTER(ctypes.c_void_p),ctypes.POINTER(ctypes.c_void_p)];shell.SHCreateShellItemArrayFromIDLists.restype=ctypes.c_long
        for value in args.paths:
            item=ctypes.c_void_p();attributes=w.DWORD();ok(shell.SHParseDisplayName(str(Path(value).resolve()),None,ctypes.byref(item),0,ctypes.byref(attributes)));pidls.append(item)
        values=(ctypes.c_void_p*len(pidls))(*(v.value for v in pidls));ok(shell.SHCreateShellItemArrayFromIDLists(len(values),values,ctypes.byref(array)))
        state=w.DWORD();ok(method(command,7,ctypes.c_long,ctypes.c_void_p,w.BOOL,ctypes.POINTER(w.DWORD))(command,array,False,ctypes.byref(state)));assert state.value==0
        ok(method(command,8,ctypes.c_long,ctypes.c_void_p,ctypes.c_void_p)(command,array,None))
finally:
    if array:method(array,2,w.ULONG)(array)
    for item in pidls:ole.CoTaskMemFree(item)
    method(command,2,w.ULONG)(command);method(factory,2,w.ULONG)(factory)
assert dll.DllCanUnloadNow()==0,'COM objects must release their DLL lifetime references'
print(json.dumps({'title':title,'icon':icon,'invoked':args.invoke,'selected':len(args.paths),'unload':'ready'},ensure_ascii=True));ole.CoUninitialize()
