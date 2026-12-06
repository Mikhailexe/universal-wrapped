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

/// What the app knows about the saved token. Three states, because "no token" and "a token this
/// Windows account can no longer read" ask different things of the person: one is a choice, the
/// other is a problem to fix.
#[derive(Debug, PartialEq)]
pub enum Token {
    /// Nothing saved.
    None,
    /// Saved and readable. Holds the token itself, for the one request that needs it.
    Ready(String),
    /// Saved, but this Windows account cannot decrypt it any more: a restored backup, a new Windows
    /// profile, a database copied from another PC.
    Unreadable(String),
}

pub fn state(conn: &Connection) -> Token {
    let blob: Vec<u8> = match conn
        .query_row("SELECT value FROM app_settings WHERE key = ?1", params![KEY], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
    {
        Some(b) => b,
        None => return Token::None,
    };
    match unprotect(&blob) {
        Ok(plain) => match String::from_utf8(plain) {
            Ok(t) if !t.trim().is_empty() => Token::Ready(t),
            Ok(_) => Token::Unreadable("the saved token is empty".to_string()),
            Err(_) => Token::Unreadable("the saved token is not text".to_string()),
        },
        Err(e) => Token::Unreadable(e),
    }
}

/// The token, for the request that needs it. None when nothing is stored or the blob cannot be read
/// by this account any more.
pub fn load(conn: &Connection) -> Option<String> {
    match state(conn) {
        Token::Ready(t) => Some(t),
        _ => None,
    }
}

/// Why a stored token cannot be used, when it cannot. None when there is nothing stored, or it works.
pub fn problem(conn: &Connection) -> Option<String> {
    match state(conn) {
        Token::Unreadable(e) => Some(e),
        _ => None,
    }
}

/// What the status API says about the token. Never the token and never the encrypted blob: only
/// which of the three states it is in, and why when it cannot be read.
pub fn status_fields(conn: &Connection) -> serde_json::Value {
    let (state, error) = match state(conn) {
        Token::None => ("none", None),
        Token::Ready(_) => ("ready", None),
        Token::Unreadable(e) => ("unreadable", Some(e)),
    };
    serde_json::json!({
        "token_stored": has_stored(conn),
        "token_state": state,
        "token_error": error,
    })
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

    /// A missing token and a token this account cannot read look the same to the sync, and they must
    /// not look the same to the person: one is public mode by choice, the other is a problem.
    /// The README used to promise the token was never stored, which stopped being true the day the
    /// Data page could save one. What it says has to match what the app does.
    #[test]
    fn readme_token_policy_matches_implementation() {
        let readme = include_str!("../README.md");
        assert!(readme.contains("GITHUB_TOKEN"), "the README has to name the environment variable");
        assert!(readme.contains("DPAPI"), "the README has to say how a saved token is protected");
        assert!(readme.contains("same account on the same machine"), "the README has to say who can decrypt it");
        assert!(
            !readme.contains("never stored or written anywhere"),
            "the README still claims the token is never stored, which the Data page contradicts"
        );
        assert!(readme.contains("delete everything"), "the README has to say how to remove it");
    }

    #[test]
    fn token_status_distinguishes_missing_from_unreadable() {
        let c = db();
        assert_eq!(state(&c), Token::None);
        assert!(problem(&c).is_none());
        let f = status_fields(&c);
        assert_eq!(f["token_state"], "none");
        assert_eq!(f["token_stored"], false);
        assert!(f["token_error"].is_null());

        // A blob this account cannot decrypt, which is what a restored backup looks like.
        c.execute("INSERT INTO app_settings (key, value) VALUES (?1, x'01020304')", params![KEY]).unwrap();
        assert!(matches!(state(&c), Token::Unreadable(_)), "{:?}", state(&c));
        assert!(problem(&c).is_some(), "the app has to be able to say why");
        let f = status_fields(&c);
        assert_eq!(f["token_state"], "unreadable");
        assert_eq!(f["token_stored"], true);
        assert!(!f["token_error"].as_str().unwrap_or("").is_empty());
        // Neither the token nor the encrypted bytes are ever in the answer.
        assert!(!f.to_string().contains("01020304"), "{}", f);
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
