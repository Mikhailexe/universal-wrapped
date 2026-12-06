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
        let path = String::from_utf16_lossy(&pbuf[..len as usize]);
        let exe = path.rsplit('\\').next().unwrap_or("unknown").to_string();
        // A Store app's window can belong to a host process, so the exe name alone does not say
        // which app it is. The package identity does: `SpotifyAB.SpotifyMusic_...!Spotify`. For a
        // hosted window it sits on the child window's process instead of the host's.
        if let Some(id) = package_identity(h) {
            CloseHandle(h);
            return Some((id, title));
        }
        CloseHandle(h);
        if ok == 0 {
            return Some(("unknown".to_string(), title));
        }
        if exe.eq_ignore_ascii_case("ApplicationFrameHost.exe") || exe.eq_ignore_ascii_case("WWAHost.exe") {
            if let Some(id) = hosted_identity(hwnd) {
                return Some((id, title));
            }
        }
        Some((exe, title))
    }
}

/// The package identity behind a process, if it has one: `Publisher.App_hash!AppId`.
/// Classic (non-packaged) apps have none, which is the common case and not an error.
#[cfg(windows)]
unsafe fn package_identity(h: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE};
    // Declared here rather than through another windows-sys feature: one function, one import,
    // and it answers for every process without changing anything when there is no package.
    extern "system" {
        fn GetApplicationUserModelId(
            hprocess: HANDLE,
            application_user_model_id_length: *mut u32,
            application_user_model_id: *mut u16,
        ) -> i32;
    }
    let mut len: u32 = 0;
    // The measuring call is expected to answer "buffer too small".
    if GetApplicationUserModelId(h, &mut len, std::ptr::null_mut()) != ERROR_INSUFFICIENT_BUFFER as i32
        || len == 0
        || len > 1024
    {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    if GetApplicationUserModelId(h, &mut len, buf.as_mut_ptr()) != 0 {
        return None;
    }
    let id: String = String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

#[cfg(windows)]
struct ChildScan {
    host_pid: u32,
    found: u32,
}

#[cfg(windows)]
unsafe extern "system" fn scan_child(hwnd: windows_sys::Win32::Foundation::HWND, lparam: isize) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let scan = &mut *(lparam as *mut ChildScan);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    // The frame window belongs to the host; the app's own window is the first child that does not.
    if pid != 0 && pid != scan.host_pid {
        scan.found = pid;
        return 0;
    }
    1
}

/// The package identity of the app inside a hosted window, if it can be read.
#[cfg(windows)]
unsafe fn hosted_identity(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetWindowThreadProcessId};

    let mut host_pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut host_pid);
    let mut scan = ChildScan { host_pid, found: 0 };
    EnumChildWindows(hwnd, Some(scan_child), &mut scan as *mut ChildScan as isize);
    if scan.found == 0 {
        return None;
    }
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, scan.found);
    if h.is_null() {
        return None;
    }
    let id = package_identity(h);
    CloseHandle(h);
    id
}

#[cfg(not(windows))]
pub fn foreground() -> Option<(String, String)> {
    None
}

use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;

static RUNNING: AtomicBool = AtomicBool::new(false);
static IDLE: AtomicBool = AtomicBool::new(false);
static LAST_OK: AtomicI64 = AtomicI64::new(0);
static DB_ERR: Mutex<String> = Mutex::new(String::new());
static MUSIC_ERR: Mutex<String> = Mutex::new(String::new());
/// When a write last had to wait for another writer, or 0 when the last write went straight in.
/// A timestamp rather than a flag, so a lock that clears clears this too.
static DB_BUSY_AT: AtomicI64 = AtomicI64::new(0);
/// Samples held back by a lock, waiting for the next tick.
static PENDING_N: AtomicI64 = AtomicI64::new(0);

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

/// The database failure in words a person can act on. The raw error carries a path and an SQLite
/// code, which is useful in a log and useless in a tooltip.
fn plain_reason(db: &str) -> String {
    if db.is_empty() {
        String::new()
    } else if db.contains("cannot open database") {
        "cannot open its database file".to_string()
    } else if db.contains("write failed") {
        "cannot write to its database".to_string()
    } else {
        db.to_string()
    }
}

/// True when the database is being held by something else right now: a second copy of the app, an
/// import, a backup tool. Temporary, and never the tracker's fault, so it is worded as a wait.
pub fn db_busy_now() -> bool {
    DB_BUSY_AT.load(Ordering::Relaxed) > 0
}

/// Human-readable tracker state for the tray tooltip (Windows limits tooltips to ~127 chars).
pub fn status_line() -> String {
    let db = plain_reason(&get_err(&DB_ERR));
    let s = if !RUNNING.load(Ordering::Relaxed) {
        if db.is_empty() { "tracker not running".to_string() } else { format!("TRACKER STOPPED: {}", db) }
    } else if !db.is_empty() {
        format!("TRACKER PROBLEM: {}", db)
    } else if db_busy_now() {
        "database in use by another program".to_string()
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
    let busy_at = DB_BUSY_AT.load(Ordering::Relaxed);
    // A real failure wins over a wait, and a media failure still reaches the chip even though the
    // window sample is fine.
    let db_err = get_err(&DB_ERR);
    let err = if db_err.is_empty() { get_err(&MUSIC_ERR) } else { db_err };
    serde_json::json!({
        "running": RUNNING.load(Ordering::Relaxed),
        "idle": IDLE.load(Ordering::Relaxed),
        "last_write_s_ago": if last > 0 { Some(now - last) } else { None },
        // Not an error: the database is held by something else and the write is waiting.
        "db_busy_s_ago": if busy_at > 0 { Some(now - busy_at) } else { None },
        "pending_samples": PENDING_N.load(Ordering::Relaxed),
        "db_error": get_err(&DB_ERR),
        "reason": plain_reason(&err),
        "music_error": get_err(&MUSIC_ERR),
        "line": status_line(),
    })
}

/// The tracking loop used by `wrapped track` and by the desktop app: samples the active
/// window every `interval` seconds and, if `music`, records Spotify songs from the media session.
/// Runs forever. `quiet` suppresses console output (the desktop app has no console).
/// Failures are kept in `status_line()` / `status_json()` even when quiet.
/// Whether this tick writes a screen sample. Always when he is at the machine; also when something
/// is playing, because a video or a song running is proof he is there even with no input for an
/// hour. An unattended PC with nothing playing still stops, which is the case the idle timer exists
/// for.
pub fn should_sample(idle: bool, media_playing: bool) -> bool {
    !idle || media_playing
}

/// Samples a lock held back. Written oldest first on a later tick, so an import or a second copy
/// holding the database for a moment never costs a sample.
#[derive(Default)]
pub struct Pending {
    rows: std::collections::VecDeque<(i64, String, String)>,
}

/// Beyond this the oldest are dropped: a day of samples held back is a broken database, not a wait.
const MAX_PENDING: usize = 5_000;

impl Pending {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Writes one sample now, or keeps it for the next tick when the database is busy.
    /// `Ok(true)` written, `Ok(false)` kept for later, `Err` a failure that is not a lock.
    pub fn write(&mut self, conn: &Connection, ts: i64, app: &str, title: &str) -> rusqlite::Result<bool> {
        match crate::db::with_busy_retry(2, || crate::db::insert_sample(conn, ts, app, title)) {
            Ok(()) => Ok(true),
            Err(e) if crate::db::is_busy(&e) => {
                if self.rows.len() >= MAX_PENDING {
                    self.rows.pop_front();
                }
                self.rows.push_back((ts, app.to_string(), title.to_string()));
                PENDING_N.store(self.rows.len() as i64, Ordering::Relaxed);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Writes what is waiting, oldest first. Stops at the first lock: the rest wait for the next
    /// tick rather than holding the loop here.
    pub fn flush(&mut self, conn: &Connection) -> rusqlite::Result<bool> {
        while let Some((ts, app, title)) = self.rows.front().cloned() {
            match crate::db::with_busy_retry(2, || crate::db::insert_sample(conn, ts, &app, &title)) {
                Ok(()) => {
                    self.rows.pop_front();
                }
                Err(e) if crate::db::is_busy(&e) => {
                    PENDING_N.store(self.rows.len() as i64, Ordering::Relaxed);
                    return Ok(false);
                }
                Err(e) => {
                    PENDING_N.store(self.rows.len() as i64, Ordering::Relaxed);
                    return Err(e);
                }
            }
        }
        PENDING_N.store(0, Ordering::Relaxed);
        Ok(true)
    }
}

/// Records a write that went in: the database is not busy any more, and nothing is wrong with it.
fn note_written(ts: i64) {
    LAST_OK.store(ts, Ordering::Relaxed);
    DB_BUSY_AT.store(0, Ordering::Relaxed);
    set_err(&DB_ERR, "");
}

/// Records a write that waited for another writer. Not an error, and it clears itself the moment a
/// write goes through.
fn note_busy(ts: i64) {
    DB_BUSY_AT.store(ts, Ordering::Relaxed);
}

pub fn run(db_path: &str, interval: u64, music: bool, quiet: bool) -> Result<(), String> {
    use crate::{db, nowplaying};
    use chrono::Local;
    // A short wait: a sample can be written on the next tick, so the loop must not stall for thirty
    // seconds behind another writer.
    let conn = match db::open_with_busy(db_path, db::TRACKER_BUSY) {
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
    let mut pending = Pending::default();
    let mut music_err_shown = false;
    loop {
        let ts = Local::now().timestamp();
        let idle = idle_seconds().map_or(false, |s| s >= IDLE_AFTER_S);
        IDLE.store(idle, Ordering::Relaxed);
        // Read the window once per tick, for the sample. The media reader does not need it: it
        // decides from the session itself, so a video keeps counting behind another window.
        let fg = foreground();
        // Media first, because it answers a question the idle timer cannot: something playing is
        // proof he is at the machine, even with no keyboard or mouse input for an hour.
        let mut media_playing = false;
        let mut music_write: Option<nowplaying::Write> = None;
        if music {
            // The site the extension last saw in front, if it reported in the last couple of
            // minutes. A browser's media session carries the page title, and not every YouTube page
            // says "YouTube" in it; the extension reports the URL itself.
            let front = crate::sites::recent_url(&conn, ts, 150);
            let front_url = front.as_ref().map(|(_, u)| u.clone());
            match nowplaying::read_media_with(front_url.as_deref()) {
                Ok(snap) => {
                    set_err(&MUSIC_ERR, "");
                    media_playing = snap.as_ref().map_or(false, |s| s.playing);
                    music_write = session.observe(ts, snap.as_ref());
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
        // What a lock held back goes in first, oldest first, so the sheet stays in order.
        if !pending.is_empty() {
            match pending.flush(&conn) {
                Ok(true) => note_written(ts),
                Ok(false) => note_busy(ts),
                Err(e) => {
                    set_err(&DB_ERR, &format!("write failed: {}", e));
                    if !quiet {
                        eprintln!("write failed: {}", e);
                    }
                }
            }
        }
        if should_sample(idle, media_playing) {
            if let Some((app, title)) = fg.as_ref() {
                match pending.write(&conn, ts, app, title) {
                    Ok(true) => note_written(ts),
                    Ok(false) => note_busy(ts),
                    Err(e) => {
                        set_err(&DB_ERR, &format!("write failed: {}", e));
                        if !quiet {
                            eprintln!("write failed: {}", e);
                        }
                    }
                }
            }
        }
        if let Some(w) = music_write {
            match nowplaying::store(&conn, &w) {
                Ok(()) => {
                    LAST_OK.store(ts, Ordering::Relaxed);
                    set_err(&MUSIC_ERR, "");
                }
                // A busy database loses nothing here: the same listen is written again on the next
                // tick with a newer end time, because the session keeps what it last stored.
                Err(e) if db::is_busy(&e) => note_busy(ts),
                Err(e) => {
                    set_err(&MUSIC_ERR, &format!("cannot write the video row: {}", e));
                    if !quiet {
                        eprintln!("music write failed: {}", e);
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

    /// The guarantee that matters here: a write refused because the database is busy is not a
    /// failure and does not lose the sample. It goes in on the next tick, in order.
    #[test]
    fn a_locked_database_costs_a_wait_and_no_sample() {
        let dir = std::env::temp_dir().join(format!("wrapped-pending-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pending.db");
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().to_string();
        let mine = crate::db::open_with_busy(&p, std::time::Duration::from_millis(30)).unwrap();
        let holder = crate::db::open_with_busy(&p, std::time::Duration::from_millis(30)).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        holder.execute("INSERT INTO samples (ts, app, title) VALUES (1, 'x', 'y')", []).unwrap();
        let mut pending = Pending::default();
        // Two ticks behind a held lock: kept, not lost, and not called a failure.
        assert!(!pending.write(&mine, 100, "chrome.exe", "a video").unwrap());
        assert!(!pending.write(&mine, 105, "chrome.exe", "a video").unwrap());
        assert_eq!(pending.len(), 2);
        assert!(!pending.flush(&mine).unwrap());
        holder.execute_batch("COMMIT").unwrap();
        // The lock is gone: both land, oldest first, and the queue empties.
        assert!(pending.flush(&mine).unwrap());
        assert!(pending.is_empty());
        let rows: Vec<i64> = mine
            .prepare("SELECT ts FROM samples WHERE ts > 1 ORDER BY ts")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(rows, vec![100, 105]);
        let _ = std::fs::remove_file(&path);
    }

    /// The idle timer stops an unattended machine from logging a browser left open. It must not stop
    /// a video: an hour of playback with no keyboard or mouse input is still an hour at the screen.
    #[test]
    fn idle_does_not_stop_the_sample_while_something_is_playing() {
        assert!(should_sample(false, false), "active: sample");
        assert!(should_sample(false, true), "active and playing: sample");
        assert!(should_sample(true, true), "idle but playing: still sample");
        assert!(!should_sample(true, false), "idle and nothing playing: stop");
    }
}
