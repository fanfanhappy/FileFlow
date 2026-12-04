"""Read-only native hit test for an explicitly identified isolated debug process.
No mouse or keyboard input is injected and no files are changed.
"""
import argparse, ctypes, json, os
from pathlib import Path
from ctypes import wintypes as w

p=argparse.ArgumentParser()
p.add_argument('--pid',type=int,required=True)
p.add_argument('--exe',required=True)
p.add_argument('--test-data-dir',required=True)
args=p.parse_args()
exe=Path(args.exe).resolve()
data=Path(args.test_data_dir).resolve()
assert exe.parent.name=='debug' and data.parent.name.startswith('native-bookmarks-')
assert data.name=='data' and data.parent.parent.name=='work'
user=ctypes.WinDLL('user32',use_last_error=True)
kernel=ctypes.WinDLL('kernel32',use_last_error=True)
user.SetProcessDpiAwarenessContext.argtypes=[ctypes.c_void_p]
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
kernel.OpenProcess.argtypes=[w.DWORD,w.BOOL,w.DWORD];kernel.OpenProcess.restype=w.HANDLE
kernel.QueryFullProcessImageNameW.argtypes=[w.HANDLE,w.DWORD,w.LPWSTR,ctypes.POINTER(w.DWORD)]
kernel.CloseHandle.argtypes=[w.HANDLE]
process=kernel.OpenProcess(0x1000,False,args.pid)
assert process
try:
    buffer=ctypes.create_unicode_buffer(32768);length=w.DWORD(len(buffer))
    assert kernel.QueryFullProcessImageNameW(process,0,buffer,ctypes.byref(length))
    assert os.path.normcase(buffer.value)==os.path.normcase(str(exe))
finally:kernel.CloseHandle(process)
user.GetWindowThreadProcessId.argtypes=[w.HWND,ctypes.POINTER(w.DWORD)]
user.GetWindowTextW.argtypes=[w.HWND,w.LPWSTR,ctypes.c_int]
user.GetWindowRect.argtypes=[w.HWND,ctypes.POINTER(w.RECT)]
user.WindowFromPoint.argtypes=[w.POINT];user.WindowFromPoint.restype=w.HWND
user.GetAncestor.argtypes=[w.HWND,w.UINT];user.GetAncestor.restype=w.HWND
user.IsWindowVisible.argtypes=[w.HWND]
callback=ctypes.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
windows=[]
@callback
def collect(hwnd,_):
    pid=w.DWORD();user.GetWindowThreadProcessId(hwnd,ctypes.byref(pid))
    text=ctypes.create_unicode_buffer(256);user.GetWindowTextW(hwnd,text,len(text))
    if pid.value==args.pid and text.value.startswith('FileFlow · 投递书签 ') and user.IsWindowVisible(hwnd):
        windows.append((hwnd,text.value))
    return True
user.EnumWindows.argtypes=[callback,w.LPARAM];user.EnumWindows(collect,0)
assert windows,'No owned bookmark windows found'
checks=[]
for hwnd,title in windows:
    r=w.RECT();assert user.GetWindowRect(hwnd,ctypes.byref(r))
    cx,cy=(r.left+r.right)//2,(r.top+r.bottom)//2
    assert user.GetAncestor(user.WindowFromPoint(w.POINT(cx,cy)),2)==hwnd
    # Probe each side well inside a former expanded footprint, outside the real collapsed rect.
    points=[(r.left-80,cy),(r.right+80,cy),(cx,r.top-80),(cx,r.bottom+80)]
    for x,y in points:
        hit=user.WindowFromPoint(w.POINT(x,y))
        assert not hit or user.GetAncestor(hit,2)!=hwnd,'Invisible expanded hit region remains'
    checks.append({'title':title,'rect':[r.left,r.top,r.right,r.bottom],'outsideDoesNotHitBookmark':True})
print(json.dumps({'checks':checks,'inputInjected':False},ensure_ascii=True))
