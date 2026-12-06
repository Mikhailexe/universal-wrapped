//! Export and delete of everything this app collected. Local only: the export is a file the
//! browser downloads from the app's own server, and delete empties the same file in place.

use crate::db;
use rusqlite::{types::ValueRef, Connection};
use serde_json::{json, Map, Value};
use std::path::Path;

/// The scopes the delete page offers. `every_history_table_is_in_a_scope` proves each table the
/// app writes is reachable from one of them, so no source can be deleted in the app but missed here.
pub const SCOPES: &[&str] = &["all", "screen", "spotify", "youtube", "github"];

/// One row as a JSON object. Blobs (a stored favicon) become null: an icon is not a value a person
/// can read, and writing the bytes out as base64 would triple the file for nothing.
fn row_value(names: &[String], r: &rusqlite::Row) -> rusqlite::Result<Value> {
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
    Ok(Value::Object(m))
}

/// Streams the whole database as one JSON document, a table at a time and a row at a time, so a
/// large export never sits in memory as one string. The caller owns the writer and the framing.
pub fn write_json<W: std::io::Write>(conn: &Connection, out: &mut W) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut first = true;
    out.write_all(b"{").map_err(io)?;
    // Settings are not history. That table holds the GitHub token, encrypted for this Windows
    // account, and the export is a plain file anyone could open; it is left out on purpose and the
    // document says so, so a person comparing the file with the app sees a decision, not a gap.
    let head: [(&str, Value); 5] = [
        ("app", json!("Universal Wrapped")),
        ("format", json!(1)),
        ("exported_at", json!(crate::recap::rfc3339_utc(chrono::Local::now().timestamp()))),
        ("db", json!(conn.path().unwrap_or_default())),
        (
            "not_included",
            json!(format!(
                "{}: the app's settings and the saved GitHub token are never exported",
                db::settings_tables().join(", ")
            )),
        ),
    ];
    for (k, v) in head.iter() {
        if !first {
            out.write_all(b",").map_err(io)?;
        }
        first = false;
        serde_json::to_writer(&mut *out, &Value::String((*k).to_string())).map_err(|e| e.to_string())?;
        out.write_all(b":").map_err(io)?;
        serde_json::to_writer(&mut *out, v).map_err(|e| e.to_string())?;
    }
    for t in db::history_tables() {
        if !first {
            out.write_all(b",").map_err(io)?;
        }
        first = false;
        serde_json::to_writer(&mut *out, &Value::String(t.to_string())).map_err(|e| e.to_string())?;
        out.write_all(b":[").map_err(io)?;
        {
            let mut st = conn.prepare(&format!("SELECT * FROM {}", t)).map_err(|e| format!("{}: {}", t, e))?;
            let names: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
            let mut rows = st.query([]).map_err(|e| format!("{}: {}", t, e))?;
            let mut first_row = true;
            while let Some(r) = rows.next().map_err(|e| format!("{}: {}", t, e))? {
                if !first_row {
                    out.write_all(b",").map_err(io)?;
                }
                first_row = false;
                let v = row_value(&names, r).map_err(|e| format!("{}: {}", t, e))?;
                serde_json::to_writer(&mut *out, &v).map_err(|e| e.to_string())?;
            }
        }
        out.write_all(b"]").map_err(io)?;
    }
    out.write_all(b"}").map_err(io)?;
    Ok(())
}

/// The same document as one string. For tests and small files; the download path streams instead.
pub fn all_json(conn: &Connection) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::new();
    write_json(conn, &mut buf)?;
    String::from_utf8(buf).map_err(|e| e.to_string())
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
    // The vacuum rewrites the file without the deleted pages, and its own writes go through the
    // write-ahead log, so the log is folded back in afterwards: that is the moment the old pages
    // are really gone. Both steps are reported. Claiming a complete purge after a vacuum that
    // failed, or with the pages still in a log, would be a lie.
    let mut warnings: Vec<String> = Vec::new();
    let vacuum = match conn.execute("VACUUM", []) {
        Ok(_) => json!("ok"),
        Err(e) => {
            warnings.push(format!("the file could not be shrunk: {}", e));
            json!(e.to_string())
        }
    };
    let checkpoint = match conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    }) {
        Ok((busy, log, done)) => {
            if busy != 0 {
                warnings.push(format!("the write-ahead log was busy, {} page(s) left", log.saturating_sub(done)));
            }
            json!({"ok": busy == 0, "log_pages": log, "checkpointed": done})
        }
        Err(e) => {
            warnings.push(format!("the write-ahead log could not be folded back: {}", e));
            json!({"ok": false, "error": e.to_string()})
        }
    };
    let imports_removed = if also_imports { remove_imports(conn, scope) } else { 0 };
    let mut message = format!(
        "Deleted {}{}{}.",
        scope_label(scope),
        if scope == "all" { ", including the saved settings and the GitHub token" } else { "" },
        if imports_removed > 0 { format!(" and {} raw file(s) in imports", imports_removed) } else { String::new() }
    );
    // A failure here is not a detail for a log. The page has just told him the data is gone, so it
    // has to say when the file itself could not be shrunk or the log still holds the old pages.
    if !warnings.is_empty() {
        message = format!("{} The file itself: {}.", message, warnings.join("; "));
    }
    let ok = warnings.is_empty();
    Ok(json!({
        "ok": ok,
        "removed": removed,
        "vacuum": vacuum,
        "checkpoint": checkpoint,
        "warnings": warnings,
        "imports_removed": imports_removed,
        "message": message,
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
    fn export_holds_every_registered_table() {
        let conn = seeded();
        let v: Value = serde_json::from_str(&all_json(&conn).unwrap()).unwrap();
        for t in crate::db::history_tables() {
            assert!(v.get(t).map_or(false, |x| x.is_array()), "the export leaves out {}", t);
        }
        assert!(v.get("app_settings").is_none(), "the export must never carry the saved token");
        assert!(v["not_included"].as_str().unwrap_or("").contains("app_settings"));
        assert_eq!(v["samples"].as_array().unwrap().len(), 1);
        assert_eq!(v["samples"][0]["app"], "Code.exe");
        assert_eq!(v["spotify_plays"][0]["source"], "live");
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
        let before: i64 = conn.query_row("SELECT COUNT(*) FROM app_settings", [], |r| r.get(0)).unwrap();
        assert!(before >= 2, "the settings table starts with the token and a preference");
        let out = delete(&conn, "all", false).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM app_settings", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "delete all left the saved settings behind");
        assert_eq!(out["removed"]["app_settings"], before);
    }

    /// A writer that refuses after a few bytes, like a connection the browser closed mid-download.
    struct Closed(usize);
    impl std::io::Write for Closed {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.0 < 200 {
                self.0 += b.len();
                Ok(b.len())
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "closed"))
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn export_writes_through_the_writer_instead_of_building_one_string() {
        let conn = seeded();
        let mut w = Closed(0);
        let err = write_json(&conn, &mut w).unwrap_err();
        assert!(err.contains("closed"), "the writer's own failure has to come back: {}", err);
    }

    fn file_db(name: &str) -> (Connection, std::path::PathBuf) {
        let p = std::env::temp_dir().join(format!("uw-export-{}-{}.db", std::process::id(), name));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", p.to_string_lossy(), suffix));
        }
        let conn = crate::db::open(p.to_str().unwrap()).unwrap();
        (conn, p)
    }

    #[test]
    fn delete_checkpoints_wal() {
        let (conn, path) = file_db("wal");
        conn.execute("INSERT INTO samples (ts, app, title) VALUES (1000, 'Code.exe', 'main.rs')", []).unwrap();
        let out = delete(&conn, "all", false).unwrap();
        assert_eq!(out["ok"], true, "{}", out);
        assert_eq!(out["vacuum"], "ok", "{}", out);
        assert_eq!(out["checkpoint"]["ok"], true, "{}", out);
        // The deleted pages have to leave the log too, or the file still holds them.
        let wal = format!("{}-wal", path.to_string_lossy());
        let size = std::fs::metadata(&wal).map(|m| m.len()).unwrap_or(0);
        assert_eq!(size, 0, "the write-ahead log still holds pages");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.to_string_lossy(), suffix));
        }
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
