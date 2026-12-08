//! Explorer command DLL. Launches a preview-only request; never opens selected file contents.
#![cfg(windows)]
use std::{
    ffi::c_void,
    path::PathBuf,
    sync::atomic::{AtomicIsize, AtomicPtr, Ordering},
};
use windows::{
    core::{implement, Error, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, PWSTR},
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER,
            HINSTANCE, S_FALSE, S_OK,
        },
        System::{
            Com::{CoTaskMemAlloc, IBindCtx, IClassFactory, IClassFactory_Impl},
            LibraryLoader::GetModuleFileNameW,
        },
        UI::Shell::{
            IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray,
            SIGDN_FILESYSPATH,
        },
    },
};
pub const CLSID: GUID = GUID::from_u128(0x276d7547_e979_4902_9ce5_a4c591a64684);
static MODULE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static OBJECTS: AtomicIsize = AtomicIsize::new(0);
static LOCKS: AtomicIsize = AtomicIsize::new(0);
fn text(value: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let out = unsafe { CoTaskMemAlloc(wide.len() * 2) } as *mut u16;
    if out.is_null() {
        return Err(Error::from_hresult(E_FAIL));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr(), out, wide.len());
    }
    Ok(PWSTR(out))
}
fn application() -> Result<PathBuf> {
    let module = MODULE.load(Ordering::SeqCst);
    if module.is_null() {
        return Err(Error::from_hresult(E_FAIL));
    }
    let mut buf = vec![0u16; 32768];
    let len = unsafe {
        GetModuleFileNameW(
            Some(windows::Win32::Foundation::HMODULE(module)),
            &mut buf,
        )
    } as usize;
    if len == 0 || len >= buf.len() {
        return Err(Error::from_thread());
    }
    let p =
        PathBuf::from(String::from_utf16(&buf[..len]).map_err(|_| Error::from_hresult(E_FAIL))?);
    Ok(p.parent()
        .ok_or_else(|| Error::from_hresult(E_FAIL))?
        .join("FileFlow.exe"))
}
#[implement(IExplorerCommand)]
struct Command;
impl Command {
    fn create() -> IExplorerCommand {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self.into()
    }
}
impl Drop for Command {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}
impl IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        text("使用 FileFlow 整理")
    }
    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        text(&format!("{},0", application()?.display()))
    }
    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        text("选择方案并生成预览，文件操作仍需确认")
    }
    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID)
    }
    fn GetState(&self, items: Ref<IShellItemArray>, _: BOOL) -> Result<u32> {
        let count = items
            .as_ref()
            .and_then(|a| unsafe { a.GetCount().ok() })
            .unwrap_or(0);
        Ok(if (1..=1000).contains(&count) { 0 } else { 1 })
    }
    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        let items = items
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let count = unsafe { items.GetCount()? };
        if !(1..=1000).contains(&count) {
            return Err(Error::from_hresult(E_FAIL));
        }
        let mut paths = Vec::new();
        let mut total = 0;
        for i in 0..count {
            let item = unsafe { items.GetItemAt(i)? };
            let raw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH)? };
            let value = unsafe { raw.to_string() };
            unsafe {
                windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast()));
            }
            let value = value.map_err(|_| Error::from_hresult(E_FAIL))?;
            total += value.encode_utf16().count() + 4;
            if total > 28000 {
                return Err(Error::from_hresult(E_FAIL));
            }
            paths.push(value);
        }
        let mut command = std::process::Command::new(application()?);
        command.arg("--modern-menu").arg("--").args(paths);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        use std::os::windows::process::CommandExt;
        command
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| Error::from_thread())?;
        Ok(())
    }
    fn GetFlags(&self) -> Result<u32> {
        Ok(0)
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
}
#[implement(IClassFactory)]
struct Factory;
impl Drop for Factory {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe {
            *out = std::ptr::null_mut();
        }
        if outer.is_some() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        let object = Command::create();
        unsafe { object.query(iid, out).ok() }
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = LOCKS.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some((v - 1).max(0)));
        }
        Ok(())
    }
}
/// # Safety
/// Called only by the Windows loader with a valid module handle.
#[no_mangle]
pub unsafe extern "system" fn DllMain(instance: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == 1 {
        MODULE.store(instance.0, Ordering::SeqCst);
    }
    BOOL(1)
}
/// # Safety
/// COM must provide valid GUID pointers and an output pointer for the returned interface.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || iid.is_null() || class.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    if *class != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    OBJECTS.fetch_add(1, Ordering::SeqCst);
    let factory: IClassFactory = Factory.into();
    factory.query(iid, out)
}
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn class_factory_lifetime_and_chinese_command_are_valid() {
        unsafe {
            let mut out = std::ptr::null_mut();
            assert!(DllGetClassObject(&CLSID, &IClassFactory::IID, &mut out).is_ok());
            let factory = IClassFactory::from_raw(out);
            let command: IExplorerCommand = factory.CreateInstance(None).unwrap();
            assert_eq!(command.GetCanonicalName().unwrap(), CLSID);
            let title = command.GetTitle(None).unwrap();
            assert_eq!(title.to_string().unwrap(), "使用 FileFlow 整理");
            windows::Win32::System::Com::CoTaskMemFree(Some(title.0.cast()));
            assert_eq!(command.GetState(None, false).unwrap(), 1);
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            drop(command);
            drop(factory);
            assert_eq!(DllCanUnloadNow(), S_OK);
        }
    }
    #[test]
    fn unsupported_classes_and_null_outputs_are_rejected() {
        unsafe {
            let mut out = std::ptr::null_mut();
            assert_eq!(
                DllGetClassObject(&GUID::zeroed(), &IClassFactory::IID, &mut out),
                CLASS_E_CLASSNOTAVAILABLE
            );
            assert_eq!(
                DllGetClassObject(&CLSID, &IClassFactory::IID, std::ptr::null_mut()),
                E_POINTER
            );
        }
    }
}
