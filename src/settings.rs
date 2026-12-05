//! The preferences he chose, kept in the database so they are still there tomorrow.
//!
//! These are not secrets. The GitHub token lives in `secrets.rs`, encrypted for the Windows
//! account; this module holds plain values the page reads at start: the substrate, the language,
//! which page and which month he was looking at. Keys are prefixed `ui.` and only those are ever
//! listed or written, so the token cannot leave through this door.

use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};

pub const PREFIX: &str = "ui.";

/// One stored preference. None when it was never set.
pub fn get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = ?1",
        params![key],
        |r| r.get::<_, Vec<u8>>(0),
    )
    .ok()
    .and_then(|b| String::from_utf8(b).ok())
}

/// Store a preference, replacing an older value.
pub fn set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value.as_bytes()],
    )?;
    Ok(())
}

/// Every interface preference as one object, for the page to read before its first paint.
pub fn all(conn: &Connection) -> Map<String, Value> {
    let mut out = Map::new();
    let Ok(mut st) = conn.prepare("SELECT key, value FROM app_settings WHERE key LIKE 'ui.%'") else {
        return out;
    };
    let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))) else {
        return out;
    };
    for (k, v) in rows.flatten() {
        if let Ok(s) = String::from_utf8(v) {
            out.insert(k, json!(s));
        }
    }
    out
}

/// True for a key the page may write: one of ours, named, and short enough to be a preference.
pub fn is_ui_key(key: &str) -> bool {
    key.len() > PREFIX.len()
        && key.len() <= 64
        && key.starts_with(PREFIX)
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        c
    }

    #[test]
    fn a_preference_reads_back_after_it_is_written_twice() {
        let c = mem();
        assert_eq!(get(&c, "ui.theme"), None);
        set(&c, "ui.theme", "light").unwrap();
        set(&c, "ui.theme", "dark").unwrap();
        assert_eq!(get(&c, "ui.theme").as_deref(), Some("dark"));
    }

    #[test]
    fn the_stored_token_is_never_listed_as_a_preference() {
        let c = mem();
        set(&c, "ui.view", "wrapped").unwrap();
        c.execute(
            "INSERT INTO app_settings (key, value) VALUES ('github_token', x'01020304')",
            [],
        )
        .unwrap();
        let listed = all(&c);
        assert_eq!(listed.get("ui.view"), Some(&json!("wrapped")));
        assert!(!listed.contains_key("github_token"));
    }

    #[test]
    fn only_named_ui_keys_are_writable_through_the_page() {
        assert!(is_ui_key("ui.theme"));
        assert!(is_ui_key("ui.stats.period"));
        assert!(!is_ui_key("github_token"));
        assert!(!is_ui_key("ui."));
        assert!(!is_ui_key(""));
        assert!(!is_ui_key("ui.theme; DROP TABLE app_settings"));
    }
}
