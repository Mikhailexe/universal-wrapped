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

/// The tracking loop used by `wrapped track` and by the desktop app: samples the active
/// window every `interval` seconds and, if `music`, records Spotify songs from the media session.
/// Runs forever. `quiet` suppresses console output (the desktop app has no console).
pub fn run(db_path: &str, interval: u64, music: bool, quiet: bool) -> Result<(), String> {
    use crate::{db, nowplaying};
    use chrono::Local;
    let conn = db::open(db_path).map_err(|e| format!("cannot open database {}: {}", db_path, e))?;
    if music {
        nowplaying::init();
    }
    let mut session = nowplaying::Session::default();
    let mut music_err_shown = false;
    loop {
        let ts = Local::now().timestamp();
        if let Some((app, title)) = foreground() {
            if let Err(e) = db::insert_sample(&conn, ts, &app, &title) {
                if !quiet {
                    eprintln!("write failed: {}", e);
                }
            }
        }
        if music {
            match nowplaying::read_spotify() {
                Ok(snap) => {
                    if let Some(w) = session.observe(ts, snap.as_ref()) {
                        if let Err(e) = nowplaying::store(&conn, &w) {
                            if !quiet {
                                eprintln!("music write failed: {}", e);
                            }
                        }
                    }
                }
                Err(e) => {
                    if !quiet && !music_err_shown {
                        eprintln!("Spotify media session not readable: {} (screen tracking continues)", e);
                        music_err_shown = true;
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(interval.max(1)));
    }
}
