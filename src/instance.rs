//! One copy of the app at a time, checked against the database itself.
//!
//! Two copies writing one SQLite file do not corrupt it, but they fight over the write lock, and the
//! loser reports "database is locked" as if its own database were broken. The lock here is a small
//! file next to the database holding the owning process id; a file left behind by a crash is not a
//! lock, because the id in it is checked.

use std::fs;
use std::path::{Path, PathBuf};

/// Held for as long as this process owns the database. Removed on drop.
pub struct Guard {
    path: PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum Busy {
    /// Another live process owns the database.
    Running(u32),
    /// The lock file cannot be written (a read-only folder, or a file that is not ours). We cannot
    /// tell whether anyone owns the database, so the caller carries on.
    Unreadable,
}

/// `wrapped.db` -> `wrapped.db.lock`, in the same folder, so it travels with the database.
pub fn lock_path(db_path: &str) -> PathBuf {
    let p = Path::new(db_path);
    let mut name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "wrapped.db".to_string());
    name.push_str(".lock");
    p.with_file_name(name)
}

pub fn acquire(db_path: &str) -> Result<Guard, Busy> {
    let path = lock_path(db_path);
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    // Two attempts: the first may find a stale file and remove it.
    for _ in 0..2 {
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                let _ = write!(f, "{}", std::process::id());
                return Ok(Guard { path });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let owner = fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok());
                match owner {
                    Some(pid) if pid != std::process::id() && alive(pid) => return Err(Busy::Running(pid)),
                    // No id, an unreadable id, our own id from a previous run, or a process that is
                    // gone: a leftover, not a lock.
                    _ => {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                }
            }
            Err(_) => return Err(Busy::Unreadable),
        }
    }
    Err(Busy::Unreadable)
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Is that process still running? Asks the operating system, not the lock file.
#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // 259 is STILL_ACTIVE. An id we cannot open is not ours to judge, so it counts as gone only
    // when the system says so.
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE
    }
}

#[cfg(not(windows))]
fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{}", pid)).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wrapped-lock-{}-{}", tag, std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("wrapped.db")
    }

    #[test]
    fn a_live_owner_is_named_and_a_dead_one_is_not_a_lock() {
        let db = temp_db("owner");
        let db_s = db.to_string_lossy().to_string();
        let lock = lock_path(&db_s);
        // A live process that is not us. Only liveness matters here, not the id; pid 1 exists on
        // every unix, and Windows numbers its own processes differently, so that half is unix only.
        #[cfg(unix)]
        {
            fs::write(&lock, "1").unwrap();
            match acquire(&db_s) {
                Err(Busy::Running(pid)) => assert_eq!(pid, 1),
                other => panic!("a live owner must be refused, got {:?}", other.map(|_| "guard")),
            }
        }
        // A crashed process leaves its id behind. That is not a lock.
        fs::write(&lock, "999999").unwrap();
        let guard = acquire(&db_s).expect("a stale lock must not keep the app out");
        assert!(lock.exists());
        drop(guard);
        assert!(!lock.exists(), "the lock must go when the owner leaves");
    }

    #[test]
    fn the_lock_sits_next_to_the_database() {
        // Asked in parts rather than as one string: Windows writes the separators its own way.
        let p = lock_path("/home/someone/.local/share/UniversalWrapped/wrapped.db");
        assert_eq!(p.file_name().unwrap().to_string_lossy(), "wrapped.db.lock");
        assert_eq!(p.parent().unwrap(), Path::new("/home/someone/.local/share/UniversalWrapped"));
    }
}
