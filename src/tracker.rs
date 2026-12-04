/// Returns (app exe name, window title) of the foreground window, if any.
#[cfg(windows)]
pub fn foreground() -> Option<(String, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = if n > 0 {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        };

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Some(("unknown".to_string(), title));
        }
        let mut pbuf = [0u16; 1024];
        let mut len = pbuf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, pbuf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return Some(("unknown".to_string(), title));
        }
        let path = String::from_utf16_lossy(&pbuf[..len as usize]);
        let exe = path.rsplit('\\').next().unwrap_or("unknown").to_string();
        Some((exe, title))
    }
}

#[cfg(not(windows))]
pub fn foreground() -> Option<(String, String)> {
    None
}
