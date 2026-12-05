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
            return Some(("(protected process)".to_string(), title));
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

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;

static RUNNING: AtomicBool = AtomicBool::new(false);
static IDLE: AtomicBool = AtomicBool::new(false);
static LAST_OK: AtomicI64 = AtomicI64::new(0);
static DB_ERR: Mutex<String> = Mutex::new(String::new());
static MUSIC_ERR: Mutex<String> = Mutex::new(String::new());

/// No keyboard or mouse input for this long counts as "away": window samples are not recorded.
pub const IDLE_AFTER_S: u64 = 300;

fn set_err(slot: &Mutex<String>, v: &str) {
    if let Ok(mut g) = slot.lock() {
        *g = v.to_string();
    }
}

fn get_err(slot: &Mutex<String>) -> String {
    slot.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Seconds since the last keyboard/mouse input. Windows only.
#[cfg(windows)]
pub fn idle_seconds() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li) == 0 {
            return None;
        }
        Some((GetTickCount().wrapping_sub(li.dwTime) / 1000) as u64)
    }
}

#[cfg(not(windows))]
pub fn idle_seconds() -> Option<u64> {
    None
}

/// Human-readable tracker state for the tray tooltip (Windows limits tooltips to ~127 chars).
pub fn status_line() -> String {
    let db = get_err(&DB_ERR);
    let s = if !RUNNING.load(Ordering::Relaxed) {
        if db.is_empty() { "tracker not running".to_string() } else { format!("TRACKER STOPPED: {}", db) }
    } else if !db.is_empty() {
        format!("TRACKER PROBLEM: {}", db)
    } else if IDLE.load(Ordering::Relaxed) {
        "idle, not recording".to_string()
    } else {
        "tracking".to_string()
    };
    let line = format!("Universal Wrapped ({})", s);
    line.chars().take(120).collect()
}

pub fn status_json() -> serde_json::Value {
    let last = LAST_OK.load(Ordering::Relaxed);
    let now = chrono::Local::now().timestamp();
    serde_json::json!({
        "running": RUNNING.load(Ordering::Relaxed),
        "idle": IDLE.load(Ordering::Relaxed),
        "last_write_s_ago": if last > 0 { Some(now - last) } else { None },
        "db_error": get_err(&DB_ERR),
        "music_error": get_err(&MUSIC_ERR),
        "line": status_line(),
    })
}

/// The tracking loop used by `wrapped track` and by the desktop app: samples the active
/// window every `interval` seconds and, if `music`, records Spotify songs from the media session.
/// Runs forever. `quiet` suppresses console output (the desktop app has no console).
/// Failures are kept in `status_line()` / `status_json()` even when quiet.
pub fn run(db_path: &str, interval: u64, music: bool, quiet: bool) -> Result<(), String> {
    use crate::{db, nowplaying};
    use chrono::Local;
    let conn = match db::open(db_path) {
        Ok(c) => c,
        Err(e) => {
            let m = format!("cannot open database {}: {}", db_path, e);
            set_err(&DB_ERR, &m);
            return Err(m);
        }
    };
    if music {
        nowplaying::init();
    }
    RUNNING.store(true, Ordering::Relaxed);
    let mut session = nowplaying::Session::default();
    let mut music_err_shown = false;
    loop {
        let ts = Local::now().timestamp();
        let idle = idle_seconds().map_or(false, |s| s >= IDLE_AFTER_S);
        IDLE.store(idle, Ordering::Relaxed);
        // Read the window once per tick: the sample uses it, and the media reader needs the title
        // to tell a YouTube tab apart from Spotify.
        let fg = foreground();
        if !idle {
            if let Some((app, title)) = fg.as_ref() {
                match db::insert_sample(&conn, ts, &app, &title) {
                    Ok(()) => {
                        LAST_OK.store(ts, Ordering::Relaxed);
                        set_err(&DB_ERR, "");
                    }
                    Err(e) => {
                        set_err(&DB_ERR, &format!("write failed: {}", e));
                        if !quiet {
                            eprintln!("write failed: {}", e);
                        }
                    }
                }
            }
        }
        if music {
            let fg_title = fg.as_ref().map(|(_, t)| t.as_str());
            match nowplaying::read_media(fg_title) {
                Ok(snap) => {
                    set_err(&MUSIC_ERR, "");
                    if let Some(w) = session.observe(ts, snap.as_ref()) {
                        if let Err(e) = nowplaying::store(&conn, &w) {
                            set_err(&DB_ERR, &format!("music write failed: {}", e));
                            if !quiet {
                                eprintln!("music write failed: {}", e);
                            }
                        } else {
                            LAST_OK.store(ts, Ordering::Relaxed);
                        }
                    }
                }
                Err(e) => {
                    set_err(&MUSIC_ERR, &e);
                    if !quiet && !music_err_shown {
                        eprintln!("Media session not readable: {} (screen tracking continues)", e);
                        music_err_shown = true;
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(interval.max(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_is_short_and_tells_state() {
        let l = status_line();
        assert!(l.starts_with("Universal Wrapped ("));
        assert!(l.chars().count() <= 127);
    }
}
