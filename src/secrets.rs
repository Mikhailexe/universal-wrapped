//! The GitHub token, kept encrypted for this Windows account (DPAPI) and nowhere else.
//!
//! DPAPI derives its key from the Windows login, so the stored blob is useless to another account
//! and on another machine. The token is never printed, never logged, and the HTTP API never returns
//! it: the app can only say whether one is stored.

use rusqlite::{params, Connection, OptionalExtension};

/// The key this token lives under in `app_settings`. Public because the table registry names it as
/// a secret, so nothing can treat it as an ordinary preference.
pub const KEY: &str = "github_token";

/// Saves a token the user pasted into the app. Encrypted before it touches the database.
pub fn save(conn: &Connection, token: &str) -> Result<(), String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Paste the token first.".to_string());
    }
    let looks_right = token.starts_with("github_pat_") || token.starts_with("ghp_");
    if !looks_right {
        return Err("That does not look like a GitHub token: fine-grained ones start with github_pat_, classic ones with ghp_.".to_string());
    }
    let blob = protect(token.as_bytes())?;
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, blob],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn has_stored(conn: &Connection) -> bool {
    conn.query_row("SELECT 1 FROM app_settings WHERE key = ?1", params![KEY], |_| Ok(()))
        .optional()
        .ok()
        .flatten()
        .is_some()
}

/// The token, decrypted, for the request that needs it. None when nothing is stored or the blob
/// cannot be read by this account any more.
pub fn load(conn: &Connection) -> Option<String> {
    let blob: Vec<u8> = conn
        .query_row("SELECT value FROM app_settings WHERE key = ?1", params![KEY], |r| r.get(0))
        .optional()
        .ok()
        .flatten()?;
    let plain = unprotect(&blob).ok()?;
    String::from_utf8(plain).ok().filter(|t| !t.trim().is_empty())
}

pub fn forget(conn: &Connection) -> Result<(), String> {
    conn.execute("DELETE FROM app_settings WHERE key = ?1", params![KEY])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(windows)]
fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };
    let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        return Err("Windows could not encrypt the token for this account.".to_string());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    unsafe { LocalFree(out.pbData as *mut core::ffi::c_void) };
    Ok(bytes)
}

#[cfg(not(windows))]
fn protect(_plain: &[u8]) -> Result<Vec<u8>, String> {
    Err("Saving a token works in the Windows app only.".to_string())
}

#[cfg(windows)]
fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };
    let input = CRYPT_INTEGER_BLOB { cbData: blob.len() as u32, pbData: blob.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let mut descr: windows_sys::core::PWSTR = std::ptr::null_mut();
    let ok = unsafe {
        CryptUnprotectData(&input, &mut descr, std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        return Err("The stored token cannot be read by this Windows account.".to_string());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    unsafe {
        LocalFree(out.pbData as *mut core::ffi::c_void);
        LocalFree(descr as *mut core::ffi::c_void);
    }
    Ok(bytes)
}

#[cfg(not(windows))]
fn unprotect(_blob: &[u8]) -> Result<Vec<u8>, String> {
    Err("Saving a token works in the Windows app only.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE app_settings (key TEXT PRIMARY KEY, value BLOB NOT NULL);").unwrap();
        conn
    }

    #[test]
    fn only_something_that_looks_like_a_token_is_accepted() {
        let conn = db();
        assert!(save(&conn, "").is_err());
        assert!(save(&conn, "hunter2").is_err());
        // The encryption step decides the rest: on Windows it succeeds, elsewhere it says so.
        let r = save(&conn, "github_pat_example");
        if cfg!(windows) {
            assert!(r.is_ok());
            assert!(has_stored(&conn));
        } else {
            assert!(r.is_err());
            assert!(!has_stored(&conn));
        }
    }

    #[test]
    fn forgetting_removes_it() {
        let conn = db();
        forget(&conn).unwrap();
        assert!(!has_stored(&conn));
        assert!(load(&conn).is_none());
    }
}
