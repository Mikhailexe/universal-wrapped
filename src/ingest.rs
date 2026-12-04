//! Import from the desktop app's Data page: uploaded files (Spotify export, YouTube Takeout,
//! another wrapped.db) and a GitHub sync, all without a command line.

use crate::{github, spotify, youtube};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn q(target: &str, key: &str) -> Option<String> {
    let query = target.split_once('?')?.1;
    query.split('&').find_map(|kv| kv.strip_prefix(&format!("{}=", key)).map(|v| v.to_string()))
}

fn ext_of(name: &str) -> String {
    let e = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()) && e != name.to_lowercase() { e } else { String::new() }
}

fn fail(msg: impl Into<String>) -> Value {
    json!({"ok": false, "error": msg.into()})
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("This is not a readable ZIP file: {}", e))?;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut o = fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut o).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn range(first: &Option<String>, last: &Option<String>) -> String {
    match (first, last) {
        (Some(a), Some(b)) => format!(", from {} to {}", &a[..a.len().min(10)], &b[..b.len().min(10)]),
        _ => String::new(),
    }
}

/// Handles POST /api/import?kind=spotify|youtube|db&name=<file name>; `upload` is the saved body.
pub fn import_upload(conn: &Connection, target: &str, upload: &Path) -> Value {
    let kind = q(target, "kind").unwrap_or_default();
    let ext = ext_of(&q(target, "name").unwrap_or_default());
    let work = std::env::temp_dir().join(format!(
        "wrapped-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    if let Err(e) = fs::create_dir_all(&work) {
        return fail(format!("cannot create a temp folder: {}", e));
    }
    let file: PathBuf = work.join(if ext.is_empty() { "upload".to_string() } else { format!("upload.{}", ext) });
    if fs::rename(upload, &file).is_err() {
        if let Err(e) = fs::copy(upload, &file) {
            let _ = fs::remove_dir_all(&work);
            return fail(format!("cannot save the upload: {}", e));
        }
        let _ = fs::remove_file(upload);
    }
    let result = run_import(conn, &kind, &ext, &file, &work);
    let _ = fs::remove_dir_all(&work);
    result
}

fn run_import(conn: &Connection, kind: &str, ext: &str, file: &Path, work: &Path) -> Value {
    if kind == "db" {
        return merge_db(conn, file);
    }
    let src: PathBuf = if ext == "zip" {
        let dir = work.join("unzipped");
        if let Err(e) = fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| extract_zip(file, &dir)) {
            return fail(e);
        }
        dir
    } else {
        file.to_path_buf()
    };
    let p = src.to_string_lossy().to_string();
    match kind {
        "spotify" => match spotify::import_path(conn, &p) {
            Ok(s) => json!({"ok": true, "message": format!(
                "Spotify: {} new plays added ({} rows read from {} file(s), {} skipped{}).",
                s.inserted, s.rows_seen, s.files, s.skipped, range(&s.first, &s.last))}),
            Err(e) => fail(e),
        },
        "youtube" => match youtube::import_path(conn, &p) {
            Ok(s) => json!({"ok": true, "message": format!(
                "YouTube: {} new videos added ({} rows read from {} file(s), {} skipped{}).",
                s.inserted, s.rows_seen, s.files, s.skipped_bad, range(&s.first, &s.last))}),
            Err(e) => fail(e),
        },
        _ => fail("unknown import kind"),
    }
}

/// Copies rows from another wrapped.db into this one. Existing rows are kept, duplicates ignored.
fn merge_db(conn: &Connection, file: &Path) -> Value {
    let path = file.to_string_lossy().to_string();
    if let Err(e) = conn.execute("ATTACH DATABASE ?1 AS old", params![path]) {
        return fail(format!("cannot open that file as a database: {}", e));
    }
    let mut lines: Vec<String> = Vec::new();
    let res = (|| -> Result<(), String> {
        let tables: Vec<String> = {
            let mut st = conn
                .prepare("SELECT name FROM old.sqlite_master WHERE type='table'")
                .map_err(|_| "That file is not a wrapped.db (not an SQLite database).".to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        for t in ["samples", "github_events", "github_commits", "github_repos", "github_repo_languages", "youtube_watches", "spotify_plays"] {
            if !tables.iter().any(|x| x == t) {
                continue;
            }
            let cols = |schema: &str| -> Vec<String> {
                let sql = format!("SELECT name FROM pragma_table_info('{}', '{}')", t, schema);
                conn.prepare(&sql)
                    .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0)).map(|m| m.flatten().collect()))
                    .unwrap_or_default()
            };
            let (new_cols, old_cols) = (cols("main"), cols("old"));
            let before: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM main.{}", t), [], |r| r.get(0)).unwrap_or(0);
            let shared: Vec<String> = new_cols.iter().filter(|c| old_cols.contains(c) && c.as_str() != "id").cloned().collect();
            if shared.is_empty() {
                continue;
            }
            let list = shared.join(", ");
            let sql = if t == "samples" {
                format!(
                    "INSERT INTO main.samples ({l}) SELECT {l} FROM old.samples o WHERE NOT EXISTS \
                     (SELECT 1 FROM main.samples m WHERE m.ts = o.ts AND m.app = o.app AND m.title = o.title)",
                    l = list
                )
            } else {
                format!("INSERT OR IGNORE INTO main.{t} ({l}) SELECT {l} FROM old.{t}", t = t, l = list)
            };
            conn.execute(&sql, []).map_err(|e| format!("{}: {}", t, e))?;
            let after: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM main.{}", t), [], |r| r.get(0)).unwrap_or(0);
            lines.push(format!("{} {}", after - before, t.replace('_', " ")));
        }
        Ok(())
    })();
    let _ = conn.execute("DETACH DATABASE old", []);
    match res {
        Ok(()) => json!({"ok": true, "message": format!("Old database merged. Added: {}.", if lines.is_empty() { "nothing new".to_string() } else { lines.join(", ") })}),
        Err(e) => fail(e),
    }
}

/// POST /api/github with {"user": "...", "token": "..."(optional, used for this sync only)}.
pub fn github_sync(conn: &Connection, body: &Path) -> Value {
    let text = fs::read_to_string(body).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let user = v.get("user").and_then(Value::as_str).map(|s| s.trim().trim_start_matches('@').to_string()).filter(|s| !s.is_empty());
    let token = v.get("token").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let client = github::Client::with_token(token);
    if user.is_none() && !client.has_token() {
        return fail("Type your GitHub username.");
    }
    match github::sync(conn, &client, user.as_deref(), 30, 30, 365) {
        Ok(s) => json!({"ok": true, "message": format!(
            "GitHub @{} ({}): {} new commits, {} total; {} repos.",
            s.username,
            if s.own_account { "with token, private repos included" } else if s.used_token { "with token" } else { "public data only" },
            s.commits_stored, s.commits_total, s.repos)}),
        Err(e) => fail(e.msg),
    }
}
