pub(crate) fn open_media_with_system(path: &std::path::Path) -> Result<(), String> {
    open_media_with_system_verb(path, "open")
}


pub(crate) fn open_media_with_system_verb(path: &std::path::Path, verb: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            SEE_MASK_NOZONECHECKS, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let path_wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let verb_wide: Vec<u16> = verb.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOZONECHECKS;
        info.lpVerb = verb_wide.as_ptr();
        info.lpFile = path_wide.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        let ok = unsafe { ShellExecuteExW(&mut info) };
        if ok == 0 {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, verb);
        Err("system open is not available here".to_string())
    }
}


pub(crate) fn open_media_with_system_dialog(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHOpenWithDialog,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        let path_wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let info = OPENASINFO {
            pcszFile: path_wide.as_ptr(),
            pcszClass: std::ptr::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        let parent = unsafe { GetForegroundWindow() };
        let hr = unsafe { SHOpenWithDialog(parent, &info) };
        if hr < 0 {
            Err(format!("SHOpenWithDialog failed: 0x{:08X}", hr as u32))
        } else {
            Ok(())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("system open is not available here".to_string())
    }
}
