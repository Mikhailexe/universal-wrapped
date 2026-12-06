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

const MAX_UNZIPPED: u64 = 4_000_000_000;

fn too_much_history(cap: u64) -> String {
    if cap >= 1_000_000_000 {
        format!("The ZIP holds more than {} GB of history files, which is not a normal export.", cap / 1_000_000_000)
    } else {
        format!("The ZIP holds more than {} bytes of history files, which is not a normal export.", cap)
    }
}

/// Reads a ZIP, keeping only the history files in it. `cap` is the total number of bytes that may be
/// written out, counted as they are written: an entry's declared size can lie, so the limit follows
/// what actually comes out of the archive, added up across every entry.
fn extract_zip_capped(zip_path: &Path, dest: &Path, cap: u64) -> Result<(), String> {
    use std::io::Write;
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("This is not a readable ZIP file: {}", e))?;
    let mut total: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else { continue };
        // Only history files are needed; skip everything else (a Takeout can hold many GB of media).
        let name = rel.to_string_lossy().to_lowercase();
        if !entry.is_dir() && !(name.ends_with(".json") || name.ends_with(".html")) {
            continue;
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut o = fs::File::create(&out).map_err(|e| e.to_string())?;
        loop {
            let n = std::io::Read::read(&mut entry, &mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > cap {
                return Err(too_much_history(cap));
            }
            o.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    extract_zip_capped(zip_path, dest, MAX_UNZIPPED)
}

/// A folder that is removed when it goes out of scope, whatever happened inside it. A failed import
/// used to depend on every error path remembering to clean up, and one that forgot left the
/// unpacked files behind for good.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The first ten characters of a date, for the card. Counted in characters, not bytes: an export
/// can hold Arabic-Indic digits, and slicing those by byte index panicked.
fn head(s: &str) -> String {
    s.chars().take(10).collect()
}

fn range(first: &Option<String>, last: &Option<String>) -> String {
    match (first, last) {
        (Some(a), Some(b)) => format!(", from {} to {}", head(a), head(b)),
        _ => String::new(),
    }
}

/// Handles POST /api/import?kind=spotify|youtube|db&name=<file name>; `upload` is the saved body.

/// Decodes %XX escapes, which is how the page hands over a file name. Anything malformed is left
/// as it came, so a name is never lost to a bad byte.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(h) = hex {
                if let Ok(v) = u8::from_str_radix(h, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    // The escapes are UTF-8 bytes: an Arabic name arrives as %D9%85..., so the whole buffer is read
    // as UTF-8 at once. A half-finished escape is not valid UTF-8, and then the name he picked is
    // kept exactly as it came rather than printed with replacement characters in it.
    match String::from_utf8(out) {
        Ok(v) => v,
        Err(_) => s.to_string(),
    }
}

pub fn import_upload(conn: &Connection, target: &str, upload: &Path) -> Value {
    let kind = q(target, "kind").unwrap_or_default();
    // The page sends the picked name percent-encoded, so an Arabic file name arrives as %D8%B3...
    // Decode it here, or the card would print the escaping instead of the name he saw.
    let picked = percent_decode(&q(target, "name").unwrap_or_default());
    let ext = ext_of(&picked);
    // The name he picked travels with the upload. Keep it on the temp copy, so the card can say
    // which file it read instead of a generic "upload.json".
    let safe_name: String = std::path::Path::new(&picked)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let work_dir = TempDir(std::env::temp_dir().join(format!(
        "wrapped-import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    )));
    let work = &work_dir.0;
    if let Err(e) = fs::create_dir_all(work) {
        return fail(format!("cannot create a temp folder: {}", e));
    }
    let file: PathBuf = work.join(if !safe_name.is_empty() {
        safe_name
    } else if ext.is_empty() {
        "upload".to_string()
    } else {
        format!("upload.{}", ext)
    });
    if fs::rename(upload, &file).is_err() {
        if let Err(e) = fs::copy(upload, &file) {
            return fail(format!("cannot save the upload: {}", e));
        }
        let _ = fs::remove_file(upload);
    }
    let mut result = run_import(conn, &kind, &ext, &file, &work);
    // Only an import that worked keeps a copy of the file it read. A failed one leaves nothing
    // behind, so the imports folder only ever holds files that were actually read, and a disk that
    // is full of a broken export does not fill up with copies of it.
    if kind != "db" && result["ok"] == serde_json::json!(true) {
        match keep_raw_copy(conn, &kind, &ext, &file) {
            Ok(path) => {
                if let Some(o) = result.as_object_mut() {
                    o.insert("raw_copy".to_string(), serde_json::json!(path));
                }
            }
            Err(e) => {
                // The import itself worked, so this is a note for the card, not a failure.
                if let Some(o) = result.as_object_mut() {
                    o.insert("raw_copy_error".to_string(), serde_json::json!(e));
                }
            }
        }
    }
    result
}

/// Keeps the original export next to the database (imports/ folder), so it can be re-imported if
/// the parsing improves. Returns the path it wrote.
///
/// The name carries the second and the nanosecond, and a counter if that is somehow taken, because
/// two uploads in the same second used to land on the same name and one silently replaced the other.
/// The bytes go to a temporary name in the same folder first and are renamed into place, so a copy
/// that fails halfway never leaves a truncated file that looks like a real export.
fn keep_raw_copy(conn: &Connection, kind: &str, ext: &str, file: &Path) -> Result<String, String> {
    let dbp = conn.path().filter(|p| !p.is_empty()).ok_or("the database has no file to sit next to")?;
    let dir = Path::new(dbp).parent().ok_or("the database has no folder")?.join("imports");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot make the imports folder: {}", e))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let suffix = if ext.is_empty() { "bin" } else { ext };
    let mut n = 0u32;
    let dest = loop {
        let name = if n == 0 {
            format!("{}-{}-{}.{}", kind, now.as_secs(), now.subsec_nanos(), suffix)
        } else {
            format!("{}-{}-{}-{}.{}", kind, now.as_secs(), now.subsec_nanos(), n, suffix)
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            break candidate;
        }
        n += 1;
        if n > 1000 {
            return Err("cannot find a free name in the imports folder".to_string());
        }
    };
    let tmp = dest.with_extension(format!("{}.part", suffix));
    fs::copy(file, &tmp).map_err(|e| format!("cannot copy the file into imports: {}", e))?;
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot keep a copy of the file: {}", e));
    }
    Ok(dest.to_string_lossy().to_string())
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
                "Spotify: {} new plays added ({} rows read from {} file(s), {} skipped{}){}.",
                s.inserted, s.rows_seen, s.files, s.skipped, range(&s.first, &s.last),
                if s.replaced_live > 0 { format!("; {} plays the tracker had already recorded were replaced by the export's exact rows", s.replaced_live) } else { String::new() })}),
            Err(e) => fail(e),
        },
        "youtube" => match youtube::import_path(conn, &p) {
            // The counts have to add up on their own: rows read = new + already here + unreadable
            // + ads. Every number is labelled so two of them can never be read against each other.
            Ok(s) => json!({"ok": true, "message": format!(
                "YouTube: {} new videos added. Read {} rows from {} as {}: {} already here, {} unreadable, {} ads/YouTube Music left out, {} searches and other activity left out{}{}{}{}.",
                s.inserted, s.rows_seen, s.source, s.format, s.present, s.skipped_bad, s.filtered, s.not_watch,
                if s.unlinked > 0 { format!(", {} of the videos have no link left (removed since) and were kept", s.unlinked) } else { String::new() },
                range(&s.first, &s.last),
                if s.assumed_local > 0 { format!(". {} dates had no time zone and were read as this PC's time", s.assumed_local) } else { String::new() },
                match &s.bad_example {
                    Some(ex) => format!(". First row that could not be read: {}", ex),
                    None if s.skipped_bad > 0 => ". The rows that failed carried no recognisable date.".to_string(),
                    None => String::new(),
                })}),
            Err(e) => fail(e),
        },
        _ => fail("unknown import kind"),
    }
}

/// Merges another wrapped.db into the open one, for the offer the page makes when it finds a
/// second database on the machine. Same copy as the import card: rows come in, nothing is removed.
pub fn merge_other(conn: &Connection, path: &str) -> Value {
    let p = std::path::Path::new(path);
    if !p.exists() {
        return fail("That file is not there any more.");
    }
    merge_db(conn, p)
}

/// Copies rows from another wrapped.db into this one. Existing rows are kept, duplicates ignored.
fn merge_db(conn: &Connection, file: &Path) -> Value {
    let path = file.to_string_lossy().to_string();
    // A file that is not a healthy SQLite database must be refused before anything is attached:
    // ATTACH is lazy, so the first read is where a damaged file would fail, in the middle of the
    // copy. `quick_check` reads the whole file and answers "ok" or names the damage.
    {
        let checked = match rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(probe) => match probe.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
                Ok(v) if v == "ok" => Ok(()),
                Ok(v) => Err(format!("that file is damaged: {}. Nothing was changed.", v)),
                Err(e) => Err(format!("that file could not be checked: {}. Nothing was changed.", e)),
            },
            Err(e) => Err(format!("cannot open that file as a database: {}. Nothing was changed.", e)),
        };
        if let Err(e) = checked {
            return fail(e);
        }
    }
    if let Err(e) = conn.execute("ATTACH DATABASE ?1 AS old", params![path]) {
        return fail(format!("cannot open that file as a database: {}", e));
    }
    // The other file's schema is not ours: a view or a trigger in it can name functions of its own
    // choosing, and SQLite would run them while the rows are copied. With trusted_schema off it will
    // not, and the setting goes back to normal before this function returns.
    let _ = conn.execute_batch("PRAGMA trusted_schema=OFF");
    let mut lines: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut skipped_total: i64 = 0;
    let res = (|| -> Result<(), String> {
        // ATTACH cannot run inside a transaction, the copying can: all or nothing.
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let tables: Vec<String> = {
            let mut st = conn
                .prepare("SELECT name FROM old.sqlite_master WHERE type='table'")
                .map_err(|_| "That file is not a wrapped.db (not an SQLite database).".to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        // Every history table the app writes, from the one registry, not only the ones the tracker
        // and the three imports fill: a merged file that loses the websites, the names he gave them
        // or the GitHub sync marker is a file that lies about what it holds. Settings are not
        // history and stay out: an older file's token is encrypted for another Windows account, and
        // copying it over would break the token that works here.
        for t in crate::db::history_tables() {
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
            // `samples` is the one table with a surrogate id, and it is deduped by its own key
            // below. Every other table keeps its primary key: dropping it would bring the rows in
            // a second time under a null id, because SQLite does not treat a TEXT PRIMARY KEY as
            // NOT NULL.
            // Column names come from the other file and end up inside the statement, so only plain
            // identifiers are allowed through.
            let safe = |c: &str| !c.is_empty() && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
            let shared: Vec<String> = new_cols
                .iter()
                .filter(|c| old_cols.contains(*c) && safe(c.as_str()) && !(t == "samples" && c.as_str() == "id"))
                .cloned()
                .collect();
            if shared.is_empty() {
                continue;
            }
            // What the other file holds, and how much of it is already here. Without both, a row the
            // copy could not take is indistinguishable from a row that was already present, and a
            // source whose schema no longer matches would come back as a quiet zero.
            let source: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM old.{}", t), [], |r| r.get(0)).unwrap_or(0);
            let present: i64 = {
                let pk: Vec<String> = conn
                    .prepare(&format!("SELECT name FROM pragma_table_info('{}', 'old') WHERE pk > 0", t))
                    .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0)).map(|m| m.flatten().collect()))
                    .unwrap_or_default();
                if pk.len() == 1 && safe(&pk[0]) {
                    conn.query_row(
                        &format!("SELECT COUNT(*) FROM old.{t} o JOIN main.{t} m ON m.{c} = o.{c}", t = t, c = pk[0]),
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0)
                } else if t == "samples" {
                    // `samples` keeps a surrogate id, so a sample is recognised by what it is.
                    conn.query_row(
                        "SELECT COUNT(*) FROM old.samples o WHERE EXISTS (SELECT 1 FROM main.samples m \
                         WHERE m.ts = o.ts AND m.app = o.app AND m.title = o.title)",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0)
                } else {
                    0
                }
            };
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
            let added = after - before;
            lines.push(format!("{} {}", added, t.replace('_', " ")));
            // A row that is neither already here nor copied was refused by a constraint, which means
            // the other file's table and this one disagree about what a row needs. Reported rather
            // than swallowed: "skipped 4000 in web visits" instead of a quiet zero.
            let skipped_now = (source - present - added).max(0);
            if skipped_now > 0 {
                skipped.push(format!("{} {}", skipped_now, t.replace('_', " ")));
                skipped_total += skipped_now;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = conn.execute("DETACH DATABASE old", []);
    let _ = conn.execute_batch("PRAGMA trusted_schema=ON");
    match res {
        Ok(()) => json!({
            "ok": true,
            // The per-table counts, so a caller can say what came in without listing seven zeroes.
            "added": lines,
            "skipped": skipped,
            "skipped_total": skipped_total,
            "message": format!(
                "Old database merged. Added: {}.{}",
                if lines.is_empty() { "nothing new".to_string() } else { lines.join(", ") },
                if skipped_total > 0 {
                    format!(" {} row(s) could not be copied because that table does not match this one: {}.", skipped_total, skipped.join(", "))
                } else {
                    String::new()
                }
            )
        }),
        Err(e) => fail(e),
    }
}

/// POST /api/github with {"user": "...", "token": "..."(optional, used for this sync only)}.
pub fn github_sync_body(conn: &Connection, text: &str) -> Value {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let user = v.get("user").and_then(Value::as_str).map(|s| s.trim().trim_start_matches('@').to_string()).filter(|s| !s.is_empty());
    let token = v.get("token").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let client = github::Client::with_token(token);
    if user.is_none() && !client.has_token() {
        return fail("Type your GitHub username.");
    }
    match github::sync(conn, &client, user.as_deref(), 30, 30, 365) {
        Ok(s) => json!({"ok": true, "message": format!(
            "GitHub @{} ({}): {} new commits, {} total; {} repos.{}",
            s.username,
            if s.own_account { "with token, private repos included" } else if s.used_token { "with token" } else { "public data only" },
            s.commits_stored, s.commits_total, s.repos,
            if s.truncated_repos.is_empty() { String::new() } else { format!(" Warning: {} repo(s) have more than 500 commits in the period, only the newest 500 were read: {}.", s.truncated_repos.len(), s.truncated_repos.iter().take(5).cloned().collect::<Vec<_>>().join(", ")) })}),
        Err(e) => fail(e.msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("uw-merge-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("wrapped.db")
    }

    /// The offer the page makes must end with one file holding everything, and a minute that both
    /// files recorded must count once: minutes are counted as distinct minutes, rows are not.
    #[test]
    fn merge_brings_rows_in_and_counts_a_shared_minute_once() {
        let a = tmp("target");
        let b = tmp("other");
        let target = crate::db::open(a.to_str().unwrap()).unwrap();
        let other = crate::db::open(b.to_str().unwrap()).unwrap();
        // A minute boundary, so the minute count below is exact.
        let base = 1_700_000_040i64;
        for ts in 0..300i64 {
            let s = base + ts;
            target.execute("INSERT INTO samples (ts, app, title) VALUES (?1, 'chrome.exe', 'x')", [s]).unwrap();
            other.execute("INSERT INTO samples (ts, app, title) VALUES (?1, 'chrome.exe', 'x')", [s]).unwrap();
        }
        for ts in 300..540i64 {
            let s = base + ts;
            other.execute("INSERT INTO samples (ts, app, title) VALUES (?1, 'code.exe', 'y')", [s]).unwrap();
        }
        let out = merge_other(&target, b.to_str().unwrap());
        assert_eq!(out["ok"], serde_json::json!(true), "{}", out);
        let rows: i64 = target.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 540, "every row arrives, the shared ones once");
        let minutes: i64 = target.query_row("SELECT COUNT(DISTINCT ts / 60) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(minutes, 9, "five shared minutes plus four of its own");
        // The same file again adds nothing.
        let again = merge_other(&target, b.to_str().unwrap());
        assert_eq!(again["ok"], serde_json::json!(true));
        let rows2: i64 = target.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(rows2, rows);
    }

    /// A merge has to leave one file holding everything the app writes. The seven tables the
    /// tracker and the imports fill are not all of it: the websites, the names he gave them and the
    /// GitHub sync marker are part of the record, and a merge that drops them makes a synced
    /// database read as never synced.
    /// A date in an export can arrive in Arabic-Indic digits, and taking the first ten bytes of one
    /// panicked. The card only needs the first ten characters.
    #[test]
    fn range_handles_multibyte_dates() {
        let out = range(&Some("٢٠٢٤-٠١-٣١T23:59:00".to_string()), &Some("٢٠٢٤-٠٢-٠١T00:00:00".to_string()));
        assert_eq!(out, ", from ٢٠٢٤-٠١-٣١ to ٢٠٢٤-٠٢-٠١");
        assert_eq!(range(&Some("short".to_string()), &Some("x".to_string())), ", from short to x");
        assert_eq!(range(&None, &Some("x".to_string())), "");
    }

    /// The name the page sends is percent-encoded UTF-8, so the escapes are read as bytes and the
    /// whole buffer as UTF-8 at once; decoding byte by byte would turn an Arabic name into rubbish.
    #[test]
    fn percent_decoding_keeps_multibyte_names() {
        assert_eq!(percent_decode("%D9%85%D9%84%D9%81%20%D8%B3%D8%A7%D8%AE%D8%B1.json"), "ملف ساخر.json");
        assert_eq!(percent_decode("plain%20name.json"), "plain name.json");
        assert_eq!(percent_decode("watch-history.json"), "watch-history.json");
    }

    /// A half-finished escape is left exactly as it came instead of becoming a replacement
    /// character, so a name he picked is never printed with boxes in it.
    #[test]
    fn percent_decoding_leaves_a_broken_escape_alone() {
        assert_eq!(percent_decode("watch%ZZhistory.json"), "watch%ZZhistory.json");
        assert_eq!(percent_decode("bad%D9end.json"), "bad%D9end.json");
        assert_eq!(percent_decode("ends-with%"), "ends-with%");
    }

    /// A ZIP entry's declared size can lie, so what is limited is the bytes actually written, added
    /// up across the whole archive: two entries that each fit under the cap must not pass together.
    #[test]
    fn zip_cumulative_actual_bytes_are_limited() {
        use std::io::Write;
        let dbp = tmp("zip-cap");
        let dir = dbp.parent().unwrap().to_path_buf();
        let zpath = dir.join("takeout.zip");
        {
            let f = std::fs::File::create(&zpath).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            for name in ["a/watch-history.json", "b/watch-history.json"] {
                w.start_file(name, opts).unwrap();
                w.write_all(&vec![b'x'; 80]).unwrap();
            }
            w.finish().unwrap();
        }
        let dest = dir.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        assert!(extract_zip_capped(&zpath, &dest, 100).is_err(), "the cap has to count the whole archive, not one entry");
        assert!(extract_zip_capped(&zpath, &dest, 1000).is_ok(), "a small archive still imports");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A failed import must not leave its unpacked files behind: the temp folder goes away on the
    /// way out, whatever went wrong inside it.
    #[test]
    fn a_failed_import_leaves_no_temp_folder() {
        let dbp = tmp("temp-guard");
        let dir = dbp.parent().unwrap().to_path_buf();
        let work = dir.join("wrapped-import-test");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("half.json"), b"{}").unwrap();
        {
            let _guard = TempDir(work.clone());
            assert!(work.exists());
        }
        assert!(!work.exists(), "the temp folder survived the import");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file named .zip that is not one is refused with a readable message, and the import leaves
    /// nothing behind: no raw copy, no temp folder.
    #[test]
    fn a_zip_that_is_not_a_zip_is_refused() {
        let dbp = tmp("bad-zip");
        let dir = dbp.parent().unwrap().to_path_buf();
        let conn = crate::db::open(dbp.to_str().unwrap()).unwrap();
        let up = dir.join("takeout.zip");
        std::fs::write(&up, b"this is not a zip at all").unwrap();
        let out = import_upload(&conn, "/api/import?kind=youtube&name=takeout.zip", &up);
        assert_eq!(out["ok"], serde_json::json!(false), "{}", out);
        let msg = out["error"].as_str().unwrap_or_default();
        assert!(msg.contains("ZIP"), "the message has to say what was wrong: {}", msg);
        let n = std::fs::read_dir(dir.join("imports")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(n, 0, "a failed import left a raw copy behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_import_does_not_preserve_raw_upload() {
        let dir = tmp("raw-fail");
        std::fs::create_dir_all(&dir).unwrap();
        let dbp = dir.join("wrapped.db");
        let conn = crate::db::open(dbp.to_str().unwrap()).unwrap();
        let up = dir.join("broken.json");
        std::fs::write(&up, b"this is not a Takeout file").unwrap();
        let out = import_upload(&conn, "kind=youtube&name=broken.json", &up);
        assert_eq!(out["ok"], serde_json::json!(false), "{}", out);
        let n = std::fs::read_dir(dir.join("imports")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(n, 0, "a failed import left a raw copy behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_copy_filenames_do_not_collide() {
        let dir = tmp("raw-names");
        std::fs::create_dir_all(&dir).unwrap();
        let dbp = dir.join("wrapped.db");
        let conn = crate::db::open(dbp.to_str().unwrap()).unwrap();
        let src = dir.join("export.json");
        std::fs::write(&src, b"{}").unwrap();
        let a = keep_raw_copy(&conn, "spotify", "json", &src).unwrap();
        let b = keep_raw_copy(&conn, "spotify", "json", &src).unwrap();
        assert_ne!(a, b, "two uploads in the same second must not replace each other");
        assert!(Path::new(&a).exists() && Path::new(&b).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_db_rejects_corrupt_database() {
        let a = tmp("corrupt-target");
        let target = crate::db::open(a.to_str().unwrap()).unwrap();
        target.execute("INSERT INTO samples (ts, app, title) VALUES (1,'a','b')", []).unwrap();
        let bad = tmp("corrupt-source");
        std::fs::write(&bad, b"this is a text file pretending to be a database").unwrap();
        let out = merge_other(&target, bad.to_str().unwrap());
        assert_eq!(out["ok"], serde_json::json!(false), "{}", out);
        let n: i64 = target.query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "a refused file must leave the destination exactly as it was");
        let _ = std::fs::remove_file(&bad);
    }

    #[test]
    fn merge_db_reports_rows_it_could_not_copy() {
        let a = tmp("mismatch-target");
        let b = tmp("mismatch-other");
        let target = crate::db::open(a.to_str().unwrap()).unwrap();
        let other = crate::db::open(b.to_str().unwrap()).unwrap();
        target
            .execute("INSERT INTO web_visits (minute, host, url, title) VALUES (5,'mine.com','https://mine.com','mine')", [])
            .unwrap();
        other
            .execute(
                "INSERT INTO github_events (id, kind, repo, created_at, week) VALUES ('e1','PushEvent','me/r','2026-11-01T10:00:00Z','2026-W44')",
                [],
            )
            .unwrap();
        // A web_icons table that lost its NOT NULL `mime` column: those rows cannot be copied, and a
        // merge that said only "nothing new" would be hiding a schema mismatch.
        other
            .execute_batch(
                "DROP TABLE web_icons;
                 CREATE TABLE web_icons (host TEXT PRIMARY KEY, bytes BLOB, fetched_at TEXT);
                 INSERT INTO web_icons (host, bytes, fetched_at) VALUES ('x.com', x'00', '2026-12-01T00:00:00Z');
                 INSERT INTO web_icons (host, bytes, fetched_at) VALUES ('y.com', x'00', '2026-12-01T00:00:00Z');",
            )
            .unwrap();
        let out = merge_other(&target, b.to_str().unwrap());
        assert_eq!(out["ok"], serde_json::json!(true), "{}", out);
        assert_eq!(out["skipped_total"], serde_json::json!(2), "{}", out);
        assert!(out["message"].as_str().unwrap().contains("web icons"), "{}", out);
        // What the destination already had is untouched, and the healthy table still came across.
        let mine: i64 = target
            .query_row("SELECT COUNT(*) FROM web_visits WHERE host = 'mine.com'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mine, 1);
        let events: i64 = target.query_row("SELECT COUNT(*) FROM github_events", [], |r| r.get(0)).unwrap();
        assert_eq!(events, 1);
    }

    #[test]
    fn merge_copies_every_table_the_app_writes() {
        let a = tmp("target-all");
        let b = tmp("other-all");
        let target = crate::db::open(a.to_str().unwrap()).unwrap();
        let other = crate::db::open(b.to_str().unwrap()).unwrap();
        other.execute("INSERT INTO github_events (id, kind, repo, created_at, week) VALUES ('e1','PushEvent','me/r','2026-11-01T10:00:00Z','2026-W44')", []).unwrap();
        other.execute("INSERT INTO github_commits (repo, sha, committed_at, week, message) VALUES ('me/r','abc','2026-11-01T10:00:00Z','2026-W44','m')", []).unwrap();
        other.execute("INSERT INTO github_repos (full_name, private, fork, language, stargazers, pushed_at) VALUES ('me/r',0,0,'Rust',0,'2026-11-01T10:00:00Z')", []).unwrap();
        other.execute("INSERT INTO github_repo_languages (repo, language, bytes) VALUES ('me/r','Rust',100)", []).unwrap();
        other.execute("INSERT INTO github_sync (id, username, synced_at, mode) VALUES (1,'mikhail','2026-11-01T10:00:00Z','token')", []).unwrap();
        other.execute("INSERT INTO youtube_watches (video_id, watched_at, title, channel, week) VALUES ('v1','2026-11-01T10:00:00Z','t','c','2026-W44')", []).unwrap();
        other.execute("INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week) VALUES ('2026-11-01T10:00:00Z','a','t','al',1000,'2026-W44')", []).unwrap();
        other.execute("INSERT INTO web_visits (minute, host, url, title) VALUES (1000,'x.com','https://x.com','x')", []).unwrap();
        other.execute("INSERT INTO other_media (ended_at, player, title, album, ms_played, week) VALUES ('2026-11-01T10:00:00Z','VLC','A record','Al',1000,'2026-W44')", []).unwrap();
        other.execute("INSERT INTO web_sites (host, name, color, created_at) VALUES ('x.com','X','#000','2026-11-01T10:00:00Z')", []).unwrap();
        other.execute("INSERT INTO web_icons (host, bytes, mime, fetched_at) VALUES ('x.com', x'00', 'image/png','2026-11-01T10:00:00Z')", []).unwrap();
        other.execute("INSERT INTO web_hidden (host, created_at) VALUES ('y.com','2026-11-01T10:00:00Z')", []).unwrap();
        other.execute("INSERT INTO app_names (app, name, created_at) VALUES ('code.exe','VS Code','2026-11-01T10:00:00Z')", []).unwrap();

        let tables = [
            "github_events", "github_commits", "github_repos", "github_repo_languages", "github_sync",
            "youtube_watches", "spotify_plays", "web_visits", "web_sites", "web_icons", "web_hidden",
            "app_names", "other_media",
        ];
        // The settings table never crosses over: an older file's token is encrypted for whatever
        // Windows account wrote it, so copying it here would break the token that works.
        other.execute("INSERT INTO app_settings (key, value) VALUES ('github_token', x'0102')", []).unwrap();
        // The literal list above is the point of the test, but a table added to the registry must
        // not slip past it. `samples` has its own test above.
        for t in crate::db::history_tables() {
            if t != "samples" {
                assert!(tables.contains(&t), "{} has no row in this merge test", t);
            }
        }

        let out = merge_other(&target, b.to_str().unwrap());
        assert_eq!(out["ok"], serde_json::json!(true), "{}", out);
        let token: i64 = target
            .query_row("SELECT COUNT(*) FROM app_settings WHERE key = 'github_token'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(token, 0, "the token from another file must not be merged in");
        for t in tables {
            let n: i64 = target.query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{} should arrive with its one row", t);
        }
        let who: String = target.query_row("SELECT username FROM github_sync WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(who, "mikhail", "the sync marker says who synced");
        let eid: String = target.query_row("SELECT id FROM github_events", [], |r| r.get(0)).unwrap();
        assert_eq!(eid, "e1", "a text primary key comes across, or the row could not be recognised again");

        // The same file again adds nothing anywhere, and does not duplicate the text-keyed rows.
        let again = merge_other(&target, b.to_str().unwrap());
        assert_eq!(again["ok"], serde_json::json!(true), "{}", again);
        for t in tables {
            let n: i64 = target.query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{} must not gain a second copy", t);
        }
    }
}
