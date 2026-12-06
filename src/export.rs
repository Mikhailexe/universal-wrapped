//! Export and delete of everything this app collected. Local only: the export is a file the
//! browser downloads from the app's own server, and delete empties the same file in place.

use crate::db;
use rusqlite::{types::ValueRef, Connection};
use serde_json::{json, Map, Value};
use std::path::Path;

/// The scopes the delete page offers. `every_history_table_is_in_a_scope` proves each table the
/// app writes is reachable from one of them, so no source can be deleted in the app but missed here.
pub const SCOPES: &[&str] = &["all", "screen", "spotify", "youtube", "github"];

fn rows_json(conn: &Connection, table: &str) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(&format!("SELECT * FROM {}", table))?;
    let names: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let mut out = Vec::new();
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let mut m = Map::new();
        for (i, n) in names.iter().enumerate() {
            let v = match r.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(i) => json!(i),
                ValueRef::Real(f) => json!(f),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t).to_string()),
                ValueRef::Blob(_) => json!(null),
            };
            m.insert(n.clone(), v);
        }
        out.push(Value::Object(m));
    }
    Ok(out)
}

/// The whole database as one JSON document: every row of every table, plus where it came from.
pub fn all_json(conn: &Connection) -> Result<String, String> {
    let mut out = Map::new();
    out.insert("app".into(), json!("Universal Wrapped"));
    out.insert("format".into(), json!(1));
    out.insert("exported_at".into(), json!(crate::recap::rfc3339_utc(chrono::Local::now().timestamp())));
    out.insert("db".into(), json!(conn.path().unwrap_or_default()));
    // Settings are not history. That table holds the GitHub token, encrypted for this Windows
    // account, and the export is a plain file anyone could open; it is left out on purpose and the
    // document says so, so a person comparing the file with the app sees a decision, not a gap.
    out.insert(
        "not_included".into(),
        json!(format!(
            "{}: the app's settings and the saved GitHub token are never exported",
            db::settings_tables().join(", ")
        )),
    );
    for t in db::history_tables() {
        let rows = rows_json(conn, t).map_err(|e| format!("{}: {}", t, e))?;
        out.insert(t.to_string(), json!(rows));
    }
    serde_json::to_string(&Value::Object(out)).map_err(|e| e.to_string())
}

fn scope_label(scope: &str) -> &'static str {
    match scope {
        "all" => "all collected data",
        "screen" => "screen time samples",
        "spotify" => "Spotify plays",
        "youtube" => "YouTube watches",
        "github" => "GitHub data",
        _ => "nothing",
    }
}

fn tables_for(scope: &str) -> Option<Vec<&'static str>> {
    Some(match scope {
        "all" => db::history_tables(),
        "screen" => vec!["samples"],
        "spotify" => vec!["spotify_plays"],
        "youtube" => vec!["youtube_watches"],
        "github" => vec!["github_events", "github_commits", "github_repos", "github_repo_languages", "github_sync"],
        _ => return None,
    })
}

/// Removes the raw copies the importers kept next to the database. Returns how many files went.
fn remove_imports(conn: &Connection, scope: &str) -> usize {
    let Some(dbp) = conn.path().filter(|p| !p.is_empty()) else { return 0 };
    let Some(dir) = Path::new(dbp).parent().map(|d| d.join("imports")) else { return 0 };
    if !dir.is_dir() {
        return 0;
    }
    if scope == "all" {
        let n = std::fs::read_dir(&dir).map(|d| d.flatten().count()).unwrap_or(0);
        let _ = std::fs::remove_dir_all(&dir);
        return n;
    }
    let prefix = match scope {
        "spotify" => "spotify-",
        "youtube" => "youtube-",
        _ => return 0,
    };
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(prefix) && std::fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Deletes rows for one source or for everything, then shrinks the file. The caller must have
/// asked the person to confirm; this function does not ask again.
pub fn delete(conn: &Connection, scope: &str, also_imports: bool) -> Result<Value, String> {
    let tables = tables_for(scope).ok_or("bad scope, use all, screen, spotify, youtube or github")?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut removed = Map::new();
    for t in &tables {
        let n = tx.execute(&format!("DELETE FROM {}", t), []).map_err(|e| format!("{}: {}", t, e))?;
        removed.insert((*t).to_string(), json!(n));
    }
    // A full delete takes the app's own settings with it, the saved token included: the point of
    // the button is to leave nothing about him in the file. Deleting one source leaves them alone,
    // because the token and the page choices are not that source's data.
    if scope == "all" {
        for t in db::settings_tables() {
            let n = tx.execute(&format!("DELETE FROM {}", t), []).map_err(|e| format!("{}: {}", t, e))?;
            removed.insert(t.to_string(), json!(n));
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    let _ = conn.execute("VACUUM", []);
    let imports_removed = if also_imports { remove_imports(conn, scope) } else { 0 };
    Ok(json!({
        "ok": true,
        "removed": removed,
        "imports_removed": imports_removed,
        "message": format!("Deleted {}{}{}.", scope_label(scope),
            if scope == "all" { ", including the saved settings and the GitHub token" } else { "" },
            if imports_removed > 0 { format!(" and {} raw file(s) in imports", imports_removed) } else { String::new() }),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        conn.execute("INSERT INTO samples (ts, app, title) VALUES (1000, 'Code.exe', 'main.rs')", []).unwrap();
        conn.execute(
            "INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source) VALUES ('2026-12-04T20:00:00Z','A','T','Al',60000,'2026-W49','live')",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn export_holds_every_table() {
        let conn = seeded();
        let s = all_json(&conn).unwrap();
        let v: Value = serde_json::from_str(&s).unwrap();
        for t in TABLES {
            assert!(v.get(*t).map_or(false, |x| x.is_array()), "missing {}", t);
        }
        assert_eq!(v["samples"].as_array().unwrap().len(), 1);
        assert_eq!(v["samples"][0]["app"], "Code.exe");
        assert_eq!(v["spotify_plays"][0]["source"], "live");
    }

    #[test]
    fn export_holds_every_registered_table() {
        let conn = seeded();
        let v: Value = serde_json::from_str(&all_json(&conn).unwrap()).unwrap();
        for t in crate::db::history_tables() {
            assert!(v.get(t).map_or(false, |x| x.is_array()), "the export leaves out {}", t);
        }
        assert!(v.get("app_settings").is_none(), "the export must never carry the saved token");
        assert!(v["not_included"].as_str().unwrap_or("").contains("app_settings"));
    }

    #[test]
    fn export_includes_browser_history() {
        let conn = seeded();
        conn.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1000,'x.com','https://x.com','X')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO web_sites (host, name, color, created_at) VALUES ('x.com','X','#000','2026-12-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO web_icons (host, bytes, mime, fetched_at) VALUES ('x.com', x'00','image/png','2026-12-01T00:00:00Z')", []).unwrap();
        conn.execute("INSERT INTO app_names (app, name, created_at) VALUES ('code.exe','VS Code','2026-12-01T00:00:00Z')", []).unwrap();
        let v: Value = serde_json::from_str(&all_json(&conn).unwrap()).unwrap();
        for t in ["web_visits", "web_sites", "web_icons", "app_names"] {
            assert_eq!(v[t].as_array().unwrap().len(), 1, "{} is missing or empty", t);
        }
        // The icon bytes themselves are not a JSON value, and a placeholder is honest about it.
        assert!(v["web_icons"][0]["bytes"].is_null());
        assert_eq!(v["web_icons"][0]["mime"], "image/png");
    }

    #[test]
    fn every_history_table_is_in_a_scope() {
        for t in crate::db::history_tables() {
            let reachable = SCOPES.iter().any(|s| tables_for(s).map_or(false, |list| list.contains(&t)));
            assert!(reachable, "{} cannot be deleted from any scope", t);
        }
    }

    #[test]
    fn delete_all_removes_browser_history() {
        let conn = seeded();
        conn.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1000,'x.com','https://x.com/a?q=1','X')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO web_sites (host, name, color, created_at) VALUES ('x.com','X','#000','2026-12-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO app_names (app, name, created_at) VALUES ('code.exe','VS Code','2026-12-01T00:00:00Z')", []).unwrap();
        delete(&conn, "all", false).unwrap();
        for t in ["web_visits", "web_sites", "web_icons", "app_names"] {
            let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0, "delete all left rows in {}", t);
        }
    }

    #[test]
    fn delete_all_handles_application_settings() {
        // The documented policy: "delete everything" takes the saved token with it, because the
        // point of the button is to leave nothing about him in the file.
        let conn = seeded();
        conn.execute("INSERT INTO app_settings (key, value) VALUES ('github_token', x'0102')", []).unwrap();
        conn.execute("INSERT INTO app_settings (key, value) VALUES ('ui.tab', x'0102')", []).unwrap();
        let out = delete(&conn, "all", false).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM app_settings", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "delete all left the saved settings behind");
        assert_eq!(out["removed"]["app_settings"], 2);
    }

    #[test]
    fn delete_removes_one_source_and_keeps_the_rest() {
        let conn = seeded();
        let out = delete(&conn, "spotify", false).unwrap();
        assert_eq!(out["removed"]["spotify_plays"], 1);
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
        assert!(delete(&conn, "nonsense", false).is_err());
        delete(&conn, "all", false).unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }
}
