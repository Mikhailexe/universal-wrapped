//! "Start with Windows": a value in HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
//! Per user, no admin rights. Windows only; elsewhere it does nothing.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };

    const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const NAME: &str = "UniversalWrapped";

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open() -> Result<HKEY, String> {
        let mut h: HKEY = std::ptr::null_mut();
        let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w(SUBKEY).as_ptr(), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, &mut h) };
        if r != 0 {
            return Err(format!("registry error {}", r));
        }
        Ok(h)
    }

    pub fn is_enabled() -> bool {
        let Ok(h) = open() else { return false };
        let r = unsafe {
            RegQueryValueExW(h, w(NAME).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        };
        unsafe { RegCloseKey(h) };
        r == 0
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let h = open()?;
        let r = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let data = w(&cmd);
            unsafe { RegSetValueExW(h, w(NAME).as_ptr(), 0, REG_SZ, data.as_ptr() as *const u8, (data.len() * 2) as u32) }
        } else {
            unsafe { RegDeleteValueW(h, w(NAME).as_ptr()) }
        };
        unsafe { RegCloseKey(h) };
        // deleting a value that is not there (error 2) is fine
        if r == 0 || (!enabled && r == 2) { Ok(()) } else { Err(format!("registry error {}", r)) }
    }
}

#[cfg(windows)]
pub use imp::{is_enabled, set};

#[cfg(not(windows))]
pub fn is_enabled() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set(_enabled: bool) -> Result<(), String> {
    Err("Start with Windows only works on Windows".into())
}
