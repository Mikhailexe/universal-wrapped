//! Local dashboard: a tiny HTTP server bound to 127.0.0.1 only.
//!
//! GET /                 the page (static HTML, assets/index.html)
//! GET /api/recap?scope=week|lastweek|month[&month=YYYY-MM]   JSON recap
//!
//! No external network access, no auth: it only listens on localhost.

use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU16, AtomicU8, AtomicUsize, Ordering};

use crate::recap::{self, Scope};

/// The ports the browser extension probes, in order, when it looks for this app. The desktop app
/// takes the first free one of these so the extension can find it without being told a port.
/// `wrapped dashboard` defaults to the first of them.
pub const EXT_PORT_FIRST: u16 = 8787;
pub const EXT_PORT_LAST: u16 = 8800;

/// The port this process is actually serving on, so `/api/info` can tell the page and the user
/// where the extension should look. Zero until a server has been handed a socket.
static SERVING_PORT: AtomicU16 = AtomicU16::new(0);

/// The theme the page is showing: 0 unknown, 1 dark, 2 light. The page reports it over the local
/// channel it already uses, and the desktop shell reads it in this same process to colour the
/// window chrome, so the title bar matches the sheet instead of sitting there in the OS default.
static UI_THEME: AtomicU8 = AtomicU8::new(0);

/// The theme the page last reported, if it has reported one.
pub fn ui_theme() -> Option<&'static str> {
    match UI_THEME.load(Ordering::Relaxed) {
        1 => Some("dark"),
        2 => Some("light"),
        _ => None,
    }
}

fn set_ui_theme(name: &str) -> bool {
    match name {
        "dark" => {
            UI_THEME.store(1, Ordering::Relaxed);
            true
        }
        "light" => {
            UI_THEME.store(2, Ordering::Relaxed);
            true
        }
        _ => false,
    }
}

const PAGE: &str = include_str!("../assets/index.html");

pub fn recap_json(conn: &Connection, scope: Scope, limit: usize) -> Result<Value, String> {
    let r = recap::recap(conn, scope, 30, limit).map_err(|e| e.to_string())?;
    let pairs = |v: &Vec<(String, i64)>| -> Vec<Value> {
        v.iter().map(|(k, n)| json!({"name": k, "value": n})).collect()
    };
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap_or(0) };
    let path = conn
        .path()
        .map(|p| std::fs::canonicalize(p).map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| p.to_string()))
        .unwrap_or_default();
    Ok(json!({
        "db": {
            "path": path.clone(),
            "stray": stray_list(conn, &path),
            "samples": count("SELECT COUNT(*) FROM samples"),
            "last_sample_ts": count("SELECT COALESCE(MAX(ts),0) FROM samples"),
            "github_commits": count("SELECT COUNT(*) FROM github_commits"),
            "spotify_plays": count("SELECT COUNT(*) FROM spotify_plays"),
            "youtube_watches": count("SELECT COUNT(*) FROM youtube_watches"),
        },
        "label": r.label,
        "screen": { "seconds": r.tracked_secs, "top_apps": pairs(&r.top_apps) },
        // Two sources in one number: how much of the time at the screen had music playing.
        "cross": {
            "tracked_secs": r.cross.tracked_secs,
            "music_secs": r.cross.music_secs,
            "share": r.cross.share(),
            "plays": r.cross.plays,
        },
        "github": {
            "synced": r.github_synced,
            "commits": r.commits,
            "events": r.events,
            "pushes": r.pushes,
            "top_repos": pairs(&r.top_repos),
            "languages": pairs(&r.languages),
        },
        "spotify": { "plays": r.sp_plays, "ms": r.sp_ms, "top_artists": pairs(&r.sp_top_artists),
            "top_tracks": r.sp_top_tracks.iter().map(|(t, a, n)| json!({"name": t, "artist": a, "value": n})).collect::<Vec<_>>() },
        "youtube": {
            "videos": r.yt_videos,
            "top_channels": pairs(&r.yt_top_channels),
            "recent": r.yt_recent.iter().map(|(t, c)| json!({"title": t, "channel": c})).collect::<Vec<_>>(),
            // YouTube Music: songs, kept apart from the videos he watched.
            "songs": r.yt_songs,
            "top_songs": pairs(&r.yt_top_songs),
        },
    }))
}

/// Database path and row counts only (cheap; used by the Data page).
fn db_info(conn: &Connection) -> Value {
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
    let path = conn
        .path()
        .map(|p| std::fs::canonicalize(p).map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| p.to_string()))
        .unwrap_or_default();
    json!({
        // The extension looks for this marker when it probes for the app's port.
        "app": "universal-wrapped",
        "api": 1,
        // Shown on the Data page so a person can type it into the extension if a probe ever misses.
        "port": SERVING_PORT.load(Ordering::Relaxed),
        "db": {
        "path": path.clone(),
        // A database this program is not reading, where an older version looked for one.
        "stray": stray_list(conn, &path),
        "samples": count("SELECT COUNT(*) FROM samples"),
        "github_commits": count("SELECT COUNT(*) FROM github_commits"),
        "spotify_plays": count("SELECT COUNT(*) FROM spotify_plays"),
        "youtube_watches": count("SELECT COUNT(*) FROM youtube_watches"),
    }})
}

/// A signature of a file that does not change while nothing writes to it: path, size and mtime.
/// Used to stop offering a merge for a file that was already merged and has not moved since.
fn stray_sig(path: &str) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            format!("{}|{}|{}", path, m.len(), t)
        }
        Err(_) => format!("{}||", path),
    }
}

/// The databases on this machine that this one is not reading, minus the one already merged.
fn stray_list(conn: &Connection, canonical: &str) -> Vec<String> {
    let merged = crate::settings::get(conn, "ui.merged_stray").unwrap_or_default();
    crate::db::stray_databases(canonical).into_iter().filter(|p| stray_sig(p) != merged).collect()
}

fn parse_scope(query: &str) -> Result<Scope, String> {
    let mut scope = "week".to_string();
    let mut month = String::new();
    for kv in query.split('&') {
        if let Some((k, v)) = kv.split_once('=') {
            match k {
                "scope" => scope = v.to_string(),
                "month" => month = v.to_string(),
                _ => {}
            }
        }
    }
    match scope.as_str() {
        "week" => Ok(Scope::ThisWeek),
        "lastweek" => Ok(Scope::LastWeek),
        "year" => Ok(Scope::Year),
        "month" => {
            if month.is_empty() {
                return Ok(Scope::Month(None));
            }
            let parts: Vec<&str> = month.split('-').collect();
            match (
                parts.first().and_then(|y| y.parse::<i32>().ok()),
                parts.get(1).and_then(|m| m.parse::<u32>().ok()),
            ) {
                (Some(y), Some(m)) if parts.len() == 2 && (1..=12).contains(&m) && (1970..=2200).contains(&y) => {
                    Ok(Scope::Month(Some((y, m))))
                }
                _ => Err("bad month, use YYYY-MM".to_string()),
            }
        }
        _ => Err("bad scope, use week, lastweek or month".to_string()),
    }
}

/// Returns (status line, content type, body).
pub fn route(conn: &Connection, method: &str, target: &str) -> (&'static str, &'static str, String) {
    if method != "GET" {
        return ("405 Method Not Allowed", "text/plain; charset=utf-8", "GET only".into());
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    match path {
        "/" => ("200 OK", "text/html; charset=utf-8", PAGE.to_string()),
        "/api/info" => ("200 OK", "application/json; charset=utf-8", db_info(conn).to_string()),
        // What a long import is doing, polled by the page while it runs.
        "/api/import-progress" => (
            "200 OK",
            "application/json; charset=utf-8",
            crate::progress::json().to_string(),
        ),
        "/api/fonts/arabic.css" => ("200 OK", "text/css; charset=utf-8", ARABIC_CSS.to_string()),
        "/api/ui-theme" => ("200 OK", "application/json; charset=utf-8", json!({"theme": ui_theme().unwrap_or("unknown")}).to_string()),
        "/api/settings" => (
            "200 OK",
            "application/json; charset=utf-8",
            json!({"settings": crate::settings::all(conn)}).to_string(),
        ),
        "/api/sites" => {
            // The port rides along so the page can tell a person where the extension should look.
            let mut v = crate::sites::json(conn);
            v["port"] = json!(SERVING_PORT.load(Ordering::Relaxed));
            ("200 OK", "application/json; charset=utf-8", v.to_string())
        }
        // ActivityWatch: is the local app running, and how much history has been imported from it.
        "/api/activitywatch" => (
            "200 OK",
            "application/json; charset=utf-8",
            json!({
                "status": crate::activitywatch::status(&crate::activitywatch::base()),
                "imported": crate::activitywatch::summary(conn),
            })
            .to_string(),
        ),
        // Apps seen in the last 30 days, for the rename list on the data page.
        "/api/apps" => (
            "200 OK",
            "application/json; charset=utf-8",
            crate::appnames::json(conn, chrono::Utc::now().timestamp() - 30 * 86_400).to_string(),
        ),
        "/api/status" => {
            let mut v = crate::tracker::status_json();
            if let Some(o) = v.as_object_mut() {
                let mut gh = crate::autosync::status_json();
                if let Some(g) = gh.as_object_mut() {
                    // Whether a token is saved, whether this account can read it, and why not. The
                    // page needs the difference: public mode by choice is not the same as a token
                    // that stopped working.
                    if let Some(fields) = crate::secrets::status_fields(conn).as_object() {
                        for (k, v) in fields {
                            g.insert(k.clone(), v.clone());
                        }
                    }
                }
                o.insert("github".to_string(), gh);
                // Why a one-time migration was held back, when the copy it needs could not be made.
                // Nothing was rewritten in that case, and the page has to be able to say so.
                o.insert("migration_backup_error".to_string(), json!(crate::db::migration_backup_error()));
            }
            ("200 OK", "application/json; charset=utf-8", v.to_string())
        }
        // What Windows says about every media session right now. The only way to tell a browser
        // that publishes nothing from one that publishes the wrong thing.
        "/api/media" => {
            // The server answers on a fresh thread per request, and the media API needs COM on the
            // thread that calls it. Without this the probe fails here while the tracker works.
            crate::nowplaying::init();
            let (lines, error) = match crate::nowplaying::probe() {
                Ok(lines) => (lines, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            (
                "200 OK",
                "application/json; charset=utf-8",
                json!({"lines": lines, "error": error}).to_string(),
            )
        }
        "/api/recap" => match parse_scope(query).and_then(|s| recap_json(conn, s, 8)) {
            Ok(v) => ("200 OK", "application/json; charset=utf-8", v.to_string()),
            Err(e) => ("400 Bad Request", "application/json; charset=utf-8", json!({"error": e}).to_string()),
        },
        "/api/stats" => {
            let period = query.split('&').find_map(|kv| kv.strip_prefix("period=")).unwrap_or("week");
            let source = query.split('&').find_map(|kv| kv.strip_prefix("source=")).unwrap_or("spotify");
            match crate::stats::stats_json(conn, source, period) {
                Ok(v) => ("200 OK", "application/json; charset=utf-8", v.to_string()),
                Err(e) => ("400 Bad Request", "application/json; charset=utf-8", json!({"error": e}).to_string()),
            }
        }
        _ => ("404 Not Found", "text/plain; charset=utf-8", "not found".into()),
    }
}

/// Everything the page needs comes from this server: its own script and styles, images as data:
/// URIs, and fetches back to the same origin. Nothing may be loaded from or sent to another site.
/// The Arabic faces, loaded only when the page switches language. The files are embedded in the
/// binary and served from here, which keeps the page itself small.
const ARABIC_CSS: &str = "@font-face { font-family: \"Aref Ruqaa\"; font-style: normal; font-weight: 400; \
font-display: swap; src: url(\"/fonts/aref-ruqaa.woff2\") format(\"woff2\"); }\n\
@font-face { font-family: \"UW Arabic Text\"; font-style: normal; font-weight: 400; \
font-display: swap; src: url(\"/fonts/plex-arabic.woff2\") format(\"woff2\"); }\n";

const CSP: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data:; font-src 'self' data:; connect-src 'self'; object-src 'none'; frame-ancestors 'none'; \
base-uri 'none'; form-action 'none'";

fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
Content-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{}",
        status,
        ctype,
        body.len(),
        CSP,
        body
    );
    let _ = s.write_all(resp.as_bytes());
}

/// Exact match on the host name (any port): "127.0.0.1.evil.com" must not pass.
pub fn host_is_local(h: &str) -> bool {
    let name = match h.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => h.rsplit_once(':').map_or(h, |(n, _)| n),
    };
    matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1")
}

const MAX_UPLOAD: u64 = 2_000_000_000;

fn respond_bytes(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8], cache: &str) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {}\r\n\
Content-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        status,
        ctype,
        body.len(),
        cache,
        CSP
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn find(h: &[u8], needle: &[u8]) -> Option<usize> {
    h.windows(needle.len()).position(|w| w == needle)
}

fn handle(conn: &Connection, mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let mut head: Vec<u8> = Vec::new();
    let mut buf = [0u8; 16384];
    let end = loop {
        let n = match s.read(&mut buf) {
            Ok(n) if n > 0 => n,
            _ => return,
        };
        head.extend_from_slice(&buf[..n]);
        if let Some(p) = find(&head, b"\r\n\r\n") {
            break p;
        }
        if head.len() > 65536 {
            return;
        }
    };
    let req = String::from_utf8_lossy(&head[..end]).to_string();
    let line = req.lines().next().unwrap_or("");
    let mut it = line.split_whitespace();
    let (method, target) = (it.next().unwrap_or(""), it.next().unwrap_or("/"));
    let header = |name: &str| -> Option<String> {
        req.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case(name) { Some(v.trim().to_string()) } else { None }
        })
    };
    // Reject requests whose Host is not localhost (DNS rebinding protection).
    let host_ok = header("host").map(|h| host_is_local(&h)).unwrap_or(false);
    if !host_ok {
        return respond(&mut s, "403 Forbidden", "text/plain; charset=utf-8", "bad host");
    }
    if method == "POST" {
        // A custom header makes browsers run a CORS preflight, which this server never answers,
        // so web pages from other sites cannot post here.
        if header("x-wrapped").as_deref() != Some("1") {
            return respond(&mut s, "403 Forbidden", "text/plain; charset=utf-8", "missing header");
        }
        let len: u64 = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        if len > MAX_UPLOAD {
            return respond(&mut s, "413 Payload Too Large", "application/json; charset=utf-8", &json!({"ok": false, "error": "File too large (limit 2 GB)."}).to_string());
        }
        let path0 = target.split('?').next().unwrap_or("");
        if path0 == "/api/delete" {
            // Deleting everything is not undoable, so the body must carry the typed confirmation.
            if len > 65536 {
                return respond(&mut s, "413 Payload Too Large", "application/json; charset=utf-8", &json!({"ok": false, "error": "body too large"}).to_string());
            }
            let mut body: Vec<u8> = head[end + 4..].iter().take(len as usize).cloned().collect();
            while (body.len() as u64) < len {
                let n = match s.read(&mut buf) { Ok(n) if n > 0 => n, _ => break };
                body.extend_from_slice(&buf[..n.min(len as usize - body.len())]);
            }
            let v: Value = serde_json::from_str(&String::from_utf8_lossy(&body)).unwrap_or_else(|_| json!({}));
            let scope = v["scope"].as_str().unwrap_or("");
            let confirm = v["confirm"].as_str().unwrap_or("");
            let also_imports = v["imports"].as_bool().unwrap_or(true);
            if confirm != "DELETE" {
                return respond(&mut s, "400 Bad Request", "application/json; charset=utf-8", &json!({"ok": false, "error": "type DELETE to confirm"}).to_string());
            }
            let out = match crate::export::delete(conn, scope, also_imports) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            };
            return respond(&mut s, "200 OK", "application/json; charset=utf-8", &out.to_string());
        }
        if path0 == "/api/github" {
            // Small JSON body that may hold a token: read from memory only, never written to disk.
            if len > 65536 {
                return respond(&mut s, "413 Payload Too Large", "application/json; charset=utf-8", &json!({"ok": false, "error": "body too large"}).to_string());
            }
            let mut body: Vec<u8> = head[end + 4..].iter().take(len as usize).cloned().collect();
            while (body.len() as u64) < len {
                let n = match s.read(&mut buf) { Ok(n) if n > 0 => n, _ => break };
                body.extend_from_slice(&buf[..n.min(len as usize - body.len())]);
            }
            let out = crate::ingest::github_sync_body(conn, &String::from_utf8_lossy(&body));
            return respond(&mut s, "200 OK", "application/json; charset=utf-8", &out.to_string());
        }
        if path0 == "/api/github-token" || path0 == "/api/github-token/forget" {
            if len > 65536 {
                return respond(&mut s, "413 Payload Too Large", "application/json; charset=utf-8", &json!({"ok": false, "error": "body too large"}).to_string());
            }
            let mut body: Vec<u8> = head[end + 4..].iter().take(len as usize).cloned().collect();
            while (body.len() as u64) < len {
                let n = match s.read(&mut buf) { Ok(n) if n > 0 => n, _ => break };
                body.extend_from_slice(&buf[..n.min(len as usize - body.len())]);
            }
            let out = if path0 == "/api/github-token/forget" {
                match crate::secrets::forget(conn) {
                    Ok(()) => {
                        crate::autosync::nudge();
                        json!({"ok": true, "message": "Token forgotten. The refresh goes back to public data every 15 minutes."})
                    }
                    Err(e) => json!({"ok": false, "error": e}),
                }
            } else {
                let v: Value = serde_json::from_str(&String::from_utf8_lossy(&body)).unwrap_or_else(|_| json!({}));
                match crate::secrets::save(conn, v["token"].as_str().unwrap_or("")) {
                    Ok(()) => {
                        crate::autosync::nudge();
                        json!({"ok": true, "message": "Token saved, encrypted for this Windows account. Refreshing now."})
                    }
                    Err(e) => json!({"ok": false, "error": e}),
                }
            };
            // Never echo the body: it held the token.
            return respond(&mut s, "200 OK", "application/json; charset=utf-8", &out.to_string());
        }
        if path0 == "/api/sites"
            || path0 == "/api/sites/remove"
            || path0 == "/api/sites/show"
            || path0 == "/api/ext/visit"
            || path0 == "/api/sites/icon"
            || path0 == "/api/app-names"
            || path0 == "/api/ui-theme"
            || path0 == "/api/settings"
            || path0 == "/api/merge-stray"
            || path0 == "/api/activitywatch/import"
        {
            if len > 65536 {
                return respond(&mut s, "413 Payload Too Large", "application/json; charset=utf-8", &json!({"ok": false, "error": "body too large"}).to_string());
            }
            let mut body: Vec<u8> = head[end + 4..].iter().take(len as usize).cloned().collect();
            while (body.len() as u64) < len {
                let n = match s.read(&mut buf) { Ok(n) if n > 0 => n, _ => break };
                body.extend_from_slice(&buf[..n.min(len as usize - body.len())]);
            }
            let v: Value = serde_json::from_str(&String::from_utf8_lossy(&body)).unwrap_or_else(|_| json!({}));
            let out = match path0 {
                "/api/ext/visit" => {
                    let url = v["url"].as_str().unwrap_or("");
                    let title = v["title"].as_str().unwrap_or("");
                    let now = chrono::Utc::now().timestamp();
                    // A clock that is off must not write visits into next week.
                    let ts = v["ts"].as_i64().filter(|t| (*t - now).abs() < 600).unwrap_or(now);
                    match crate::sites::record(conn, url, title, ts) {
                        Some(host) => json!({"ok": true, "host": host}),
                        None => json!({"ok": false, "error": "not a website page"}),
                    }
                }
                "/api/sites" => match crate::sites::add(
                    conn,
                    v["host"].as_str().unwrap_or(""),
                    v["name"].as_str().unwrap_or(""),
                    v["color"].as_str().unwrap_or(""),
                ) {
                    Ok(()) => {
                        // The icon comes from the site itself. Fetching it here would hold the click
                        // for up to twelve seconds, so it happens in the background and the page
                        // picks it up on its next refresh.
                        let host = v["host"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                        let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
                        if let Some(path) = conn.path().map(|p| p.to_string()) {
                            std::thread::spawn(move || {
                                if let Ok(c) = crate::db::open(&path) {
                                    let _ = crate::sites::fetch_and_store(&c, &host);
                                }
                            });
                        }
                        json!({"ok": true, "message": "Site added."})
                    }
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "/api/activitywatch/import" => {
                    let days = v["days"].as_i64().unwrap_or(30).clamp(1, 3650);
                    match crate::activitywatch::import(conn, &crate::activitywatch::base(), days) {
                        Ok(out) => out,
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "/api/ui-theme" => {
                    let name = v["theme"].as_str().unwrap_or("");
                    if set_ui_theme(name) {
                        let _ = crate::settings::set(conn, "ui.theme", name);
                        json!({"ok": true, "theme": name})
                    } else {
                        json!({"ok": false, "error": "theme must be dark or light"})
                    }
                }
                "/api/sites/show" => match crate::sites::show(conn, v["host"].as_str().unwrap_or("")) {
                    Ok(()) => json!({"ok": true, "message": "Site is back on the sheet."}),
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "/api/merge-stray" => {
                    // Only a file this app itself found next to the one in use: the page may not
                    // ask the app to open a path of its choosing.
                    let want = v["path"].as_str().unwrap_or("").trim().to_string();
                    let canonical = conn
                        .path()
                        .map(|p| std::fs::canonicalize(p).map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| p.to_string()))
                        .unwrap_or_default();
                    if !crate::db::stray_databases(&canonical).iter().any(|p| p == &want) {
                        json!({"ok": false, "error": "That file is not one of the databases found beside the one in use."})
                    } else {
                        let mut out = crate::ingest::merge_other(conn, &want);
                        if out["ok"].as_bool() == Some(true) {
                            let _ = crate::settings::set(conn, "ui.merged_stray", &stray_sig(&want));
                            // Say what came in, and say nothing about the tables that were empty.
                            let mut came: Vec<String> = out["added"]
                                .as_array()
                                .map(|a| a.iter().filter_map(|v| v.as_str()).map(|s| s.to_string()).collect())
                                .unwrap_or_default();
                            came.retain(|s| !s.starts_with("0 "));
                            let came: Vec<String> = came
                                .into_iter()
                                .map(|s| match s.split_once(' ') {
                                    Some(("1", name)) => format!("1 {}", name.strip_suffix('s').unwrap_or(name)),
                                    _ => s,
                                })
                                .collect();
                            out["message"] = json!(if came.is_empty() {
                                "Nothing new: that file holds nothing this one does not already have.".to_string()
                            } else {
                                format!("Added {}.", came.join(", "))
                            });
                        }
                        out
                    }
                }
                "/api/settings" => {
                    let key = v["key"].as_str().unwrap_or("");
                    let value = v["value"].as_str().unwrap_or("");
                    if !crate::settings::is_ui_key(key) {
                        json!({"ok": false, "error": "That is not a preference this page may set."})
                    } else if value.len() > 512 {
                        json!({"ok": false, "error": "That value is too long to keep."})
                    } else {
                        match crate::settings::set(conn, key, value) {
                            Ok(()) => json!({"ok": true}),
                            Err(e) => json!({"ok": false, "error": e.to_string()}),
                        }
                    }
                }
                "/api/app-names" => match crate::appnames::set(
                    conn,
                    v["app"].as_str().unwrap_or(""),
                    v["name"].as_str().unwrap_or(""),
                ) {
                    Ok(()) => json!({"ok": true, "message": "Name saved."}),
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "/api/sites/icon" => {
                    let host = v["host"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                    match crate::sites::fetch_and_store(conn, &host) {
                        Ok(_) => json!({"ok": true, "message": "Icon fetched."}),
                        Err(e) => json!({"ok": false, "error": format!("No icon could be fetched ({}). The letter tile stays.", e)}),
                    }
                }
                _ => match crate::sites::remove(conn, v["host"].as_str().unwrap_or("")) {
                    Ok(()) => json!({"ok": true, "message": "Site removed."}),
                    Err(e) => json!({"ok": false, "error": e}),
                },
            };
            return respond(&mut s, "200 OK", "application/json; charset=utf-8", &out.to_string());
        }
        let tmp = std::env::temp_dir().join(format!(
            "wrapped-upload-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        let saved = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            let leftover = &head[end + 4..];
            let take = leftover.len().min(len as usize);
            f.write_all(&leftover[..take])?;
            let mut got = take as u64;
            while got < len {
                let n = s.read(&mut buf)?;
                if n == 0 {
                    return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "upload ended early"));
                }
                let n = n.min((len - got) as usize);
                f.write_all(&buf[..n])?;
                got += n as u64;
            }
            Ok(())
        })();
        if let Err(e) = saved {
            let _ = std::fs::remove_file(&tmp);
            return respond(&mut s, "400 Bad Request", "application/json; charset=utf-8", &json!({"ok": false, "error": format!("Upload failed: {}", e)}).to_string());
        }
        let path = target.split('?').next().unwrap_or("");
        let out = match path {
            "/api/import" => crate::ingest::import_upload(conn, target, &tmp),
            _ => json!({"ok": false, "error": "not found"}),
        };
        let _ = std::fs::remove_file(&tmp);
        return respond(&mut s, "200 OK", "application/json; charset=utf-8", &out.to_string());
    }
    if method == "GET" && target.split('?').next() == Some("/extension.zip") {
        // The extension travels with the app, so the download matches this build and needs no
        // network. Served as a download, never inline.
        let zip = crate::extension::zip();
        if zip.is_empty() {
            return respond(&mut s, "500 Internal Server Error", "text/plain; charset=utf-8", "could not build the extension zip");
        }
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\n\
Cache-Control: no-store\r\nContent-Disposition: attachment; filename=\"universal-wrapped-extension.zip\"\r\n\
X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
            zip.len()
        );
        let _ = s.write_all(head.as_bytes());
        let _ = s.write_all(&zip);
        return;
    }
    if method == "GET" {
        match target.split('?').next() {
            Some("/fonts/aref-ruqaa.woff2") => {
                return respond_bytes(&mut s, "200 OK", "font/woff2", include_bytes!("../ui/src/fonts/aref-ruqaa.woff2"), "max-age=604800");
            }
            Some("/fonts/plex-arabic.woff2") => {
                return respond_bytes(&mut s, "200 OK", "font/woff2", include_bytes!("../ui/src/fonts/plex-arabic.woff2"), "max-age=604800");
            }
            _ => {}
        }
    }
    if method == "GET" && target.split('?').next() == Some("/api/site-icon") {
        let host = target
            .split_once('?')
            .map(|(_, q)| q)
            .unwrap_or("")
            .split('&')
            .find_map(|kv| kv.strip_prefix("host="))
            .map(|h| {
                let plus = h.replace('+', " ");
                let bytes = plus.clone().into_bytes();
                let mut out = String::new();
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i] == b'%' && i + 2 < bytes.len() {
                        if let Ok(b) = u8::from_str_radix(&plus[i + 1..i + 3], 16) {
                            out.push(b as char);
                            i += 3;
                            continue;
                        }
                    }
                    out.push(bytes[i] as char);
                    i += 1;
                }
                out
            })
            .unwrap_or_default();
        return match crate::sites::icon(conn, &host) {
            Some((bytes, mime)) => {
                // Icons do not change often: a day of browser caching is enough and costs nothing.
                respond_bytes(&mut s, "200 OK", &mime, &bytes, "max-age=86400");
            }
            None => respond(&mut s, "404 Not Found", "application/json; charset=utf-8", &json!({"ok": false, "error": "no icon stored"}).to_string()),
        };
    }
    if method == "GET" && target.split('?').next() == Some("/api/export") {
        let name = format!("universal-wrapped-{}.json", chrono::Local::now().format("%Y-%m-%d"));
        // Streamed straight to the connection, a table at a time: a big database is written as it is
        // read instead of being built into one string first. No Content-Length, so the browser reads
        // until the connection closes, which is what a download of unknown size does.
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\n\
Content-Disposition: attachment; filename=\"{}\";\r\n\
Content-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
            name, CSP
        );
        if s.write_all(head.as_bytes()).is_err() {
            return;
        }
        if let Err(e) = crate::export::write_json(conn, &mut s) {
            // The header is already out, so the download is already broken: say why and stop rather
            // than pretend a short file is the whole export.
            eprintln!("export failed after the download started: {}", e);
        }
        return;
    }
    let (status, ctype, body) = route(conn, method, target);
    respond(&mut s, status, ctype, &body);
}

/// Binds a listener the browser extension can find: the first free port in its probe range, so a
/// normal install needs no port typed anywhere. Only when every port in the range is taken does it
/// fall back to a port the OS picks; the page then shows that port and the extension can be told it.
/// A bind that succeeds is ours, so the window can still never show another program's page.
pub fn bind_extension_visible() -> Result<TcpListener, std::io::Error> {
    let mut last: Option<std::io::Error> = None;
    for p in EXT_PORT_FIRST..=EXT_PORT_LAST {
        match TcpListener::bind(("127.0.0.1", p)) {
            Ok(l) => return Ok(l),
            Err(e) => last = Some(e),
        }
    }
    TcpListener::bind(("127.0.0.1", 0)).map_err(|e| last.unwrap_or(e))
}

/// How many connections may be open at once. Every connection gets its own thread, so without a
/// cap a page that opens connections and never closes them could make the app run out of threads.
const MAX_CONNECTIONS: usize = 64;

static OPEN_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// A claim on one connection slot. The slot is given back when this is dropped, so a connection
/// that ends any way at all frees its place for the next one.
struct ConnectionSlot<'a>(&'a AtomicUsize);

/// Takes a slot if one is free. `None` means the server is already serving as many as it will.
fn take_slot<'a>(open: &'a AtomicUsize, max: usize) -> Option<ConnectionSlot<'a>> {
    let mut now = open.load(Ordering::Relaxed);
    loop {
        if now >= max {
            return None;
        }
        match open.compare_exchange_weak(now, now + 1, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return Some(ConnectionSlot(open)),
            Err(cur) => now = cur,
        }
    }
}

impl Drop for ConnectionSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn busy_body() -> String {
    json!({"ok": false, "error": "This page has too many connections open at once. Close a tab and try again."}).to_string()
}

/// Opens the database file and serves it on `port` (used by `wrapped dashboard`).
/// The page a second copy shows instead of a dashboard: it names the process that owns the
/// database and the file it owns, so nobody has to guess which of two windows is recording.
pub fn notice_page(pid: u32, db_path: &str) -> String {
    let esc = |v: &str| {
        v.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Universal Wrapped is already running</title>\
<style>body{{margin:0;display:grid;place-items:center;min-height:100vh;\
background:#14161a;color:#e8e6e1;font:16px/1.5 system-ui,Segoe UI,sans-serif}}\
main{{max-width:34rem;padding:2.5rem}}h1{{font-size:1.35rem;margin:0 0 .75rem}}\
code{{background:#22262c;padding:.15rem .35rem;border-radius:.25rem;font-size:.9em;\
word-break:break-all}}p{{margin:.6rem 0;color:#b9b4ab}}\
b{{color:#e8e6e1;font-weight:600}}</style></head><body><main>\
<h1>Universal Wrapped is already running</h1>\
<p>This window is <b>not</b> recording anything. Another copy of the app, \
<b>process {pid}</b>, is already using the database:</p>\
<p><code>{db}</code></p>\
<p>Quit that copy from its tray icon (right-click, Quit), then start this one again. \
If it is not on screen, look for Universal Wrapped in Task Manager and end it there.</p>\
</main></body></html>",
        pid = pid,
        db = esc(db_path)
    )
}

/// Serves only the notice page, for a copy that does not own the database. Never opens the
/// database: opening it is what two copies fight over.
pub fn serve_notice(listener: TcpListener, html: String) -> Result<(), String> {
    use std::io::Read;
    for mut stream in listener.incoming().flatten() {
        let html = html.clone();
        let Some(slot) = take_slot(&OPEN_CONNECTIONS, MAX_CONNECTIONS) else {
            respond(&mut stream, "503 Service Unavailable", "application/json; charset=utf-8", &busy_body());
            continue;
        };
        std::thread::spawn(move || {
            let _slot = slot;
            let mut buf = [0u8; 2048];
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
            let mut n = 0;
            while n < buf.len() {
                match stream.read(&mut buf[n..]) {
                    Ok(0) => break,
                    Ok(k) => {
                        n += k;
                        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            if head.starts_with("GET ") {
                respond(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
            } else {
                respond(&mut stream, "405 Method Not Allowed", "text/plain; charset=utf-8", "GET only");
            }
        });
    }
    Ok(())
}

pub fn serve_path(db_path: &str, port: u16) -> Result<(), String> {
    // Fail early if the file cannot be opened, with a message a person can act on.
    crate::db::open(db_path).map_err(|e| format!("cannot open database {}: {}", db_path, e))?;
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| {
        format!(
            "cannot listen on 127.0.0.1:{}: {} (another program may be using that port; try --port {})",
            port,
            e,
            port.saturating_add(1)
        )
    })?;
    if let Ok(addr) = listener.local_addr() {
        println!("Dashboard: http://{}  (Ctrl+C to stop)", addr);
    }
    serve_listener(listener, db_path)
}

/// Serves on a socket that is already bound. The desktop app binds the port itself (the OS picks a
/// free one) and passes the socket here, so the window can only ever show our own server.
/// Every request gets its own connection on its own thread, so a big import does not freeze the
/// page (SQLite WAL lets readers continue).
pub fn serve_listener(listener: TcpListener, db_path: &str) -> Result<(), String> {
    if let Ok(addr) = listener.local_addr() {
        SERVING_PORT.store(addr.port(), Ordering::Relaxed);
    }
    // GitHub keeps itself up to date while the app is open: there is no push channel to receive.
    crate::autosync::spawn_once(db_path);
    // Icons for tracked sites that have none yet: at start, then every six hours. This is what makes
    // an offline fetch fix itself later.
    {
        let p = db_path.to_string();
        std::thread::spawn(move || loop {
            if let Ok(c) = crate::db::open(&p) {
                crate::sites::backfill_icons(&c);
            }
            std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
        });
    }
    for mut stream in listener.incoming().flatten() {
        let Some(slot) = take_slot(&OPEN_CONNECTIONS, MAX_CONNECTIONS) else {
            respond(&mut stream, "503 Service Unavailable", "application/json; charset=utf-8", &busy_body());
            continue;
        };
        let p = db_path.to_string();
        std::thread::spawn(move || {
            let _slot = slot;
            match crate::db::open(&p) {
                Ok(conn) => handle(&conn, stream),
                Err(e) => {
                    let body = json!({"ok": false, "error": format!("cannot open database {}: {}", p, e)}).to_string();
                    respond(&mut stream, "500 Internal Server Error", "application/json; charset=utf-8", &body);
                }
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Every connection gets a thread, so the number of them has to be capped: an unbounded server
    /// is a way to make the app run out of threads from a page that never closes a connection.
    #[test]
    fn dashboard_connection_limit_is_enforced() {
        let open = AtomicUsize::new(0);
        let mut held = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            held.push(take_slot(&open, MAX_CONNECTIONS).expect("a slot under the cap has to be free"));
        }
        assert!(take_slot(&open, MAX_CONNECTIONS).is_none(), "the cap has to refuse the next connection");
        assert_eq!(open.load(Ordering::Relaxed), MAX_CONNECTIONS);
        drop(held.pop());
        assert_eq!(open.load(Ordering::Relaxed), MAX_CONNECTIONS - 1, "a finished connection has to give its slot back");
        assert!(take_slot(&open, MAX_CONNECTIONS).is_some(), "the freed slot has to be usable again");
    }

    /// The extension looks at exactly the ports the app binds, and the README is where a person
    /// learns that. A README that names one fixed port sends them to the wrong place when it is busy.
    #[test]
    fn readme_port_range_matches_implementation() {
        let readme = include_str!("../README.md");
        let range = format!("{}-{}", EXT_PORT_FIRST, EXT_PORT_LAST);
        assert!(readme.contains(&range), "the README has to name the range the app binds: {}", range);
        assert!(readme.contains("first free port"), "the README has to say the app takes the first free port");
        assert!(
            !readme.contains("a free port the OS picks at each start"),
            "the app binds inside the extension's range; it does not let the OS pick every time"
        );
    }

    /// The status the page reads has to tell "no token" apart from "a token this account cannot
    /// read", or a broken token looks exactly like a deliberate choice to stay public.
    #[test]
    fn status_api_reports_decryption_failure() {
        let c = mem();
        let (_, _, body) = route(&c, "GET", "/api/status");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["github"]["token_state"], "none", "{}", body);
        assert_eq!(v["github"]["token_stored"], false);

        c.execute("INSERT INTO app_settings (key, value) VALUES ('github_token', x'01020304')", []).unwrap();
        let (_, _, body) = route(&c, "GET", "/api/status");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["github"]["token_state"], "unreadable", "{}", body);
        assert_eq!(v["github"]["token_stored"], true);
        assert!(!v["github"]["token_error"].as_str().unwrap_or("").is_empty());
        // Neither the token nor the encrypted bytes may ever appear in the answer.
        assert!(!body.contains("01020304"), "{}", body);
        // A migration held back for want of a backup has to be reportable, so the page can say it.
        assert!(v.get("migration_backup_error").is_some(), "{}", body);
    }

    /// A saved token this account cannot read has to reach the person, not just the log: the page
    /// used to say only "token saved" or "no token", which made a broken token look like a choice.
    #[test]
    fn ui_displays_unreadable_token_warning() {
        let html = include_str!("../assets/index.html");
        assert!(html.contains("data.tokenUnreadableWhy"), "the built page is missing the warning");
        assert!(html.contains("cannot decrypt it"), "the built page is missing the wording");
    }
    /// Sends one raw HTTP request to `handle` over a real socket and returns the whole reply.
    fn raw(request: &str) -> String {
        use std::io::{Read, Write};
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let c = mem();
            handle(&c, s);
        });
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        t.join().unwrap();
        out
    }

    #[test]
    fn rebinding_host_is_refused_on_get_and_post() {
        let r = raw("GET /api/stats?source=screen&period=week HTTP/1.1\r\nHost: 127.0.0.1.evil.com\r\n\r\n");
        assert!(r.starts_with("HTTP/1.1 403"), "{}", r);
        let body = "{\"user\":\"x\"}";
        let r = raw(&format!("POST /api/github HTTP/1.1\r\nHost: localhost.evil.com\r\nX-Wrapped: 1\r\nContent-Length: {}\r\n\r\n{}", body.len(), body));
        assert!(r.starts_with("HTTP/1.1 403"), "{}", r);
        let r = raw("GET /api/info HTTP/1.1\r\nHost: 127.0.0.1:8787\r\n\r\n");
        assert!(r.starts_with("HTTP/1.1 200"), "{}", r);
    }

    #[test]
    fn post_needs_the_custom_header_and_validates_input() {
        let body = "{\"user\":\"a/b\"}";
        let no_hdr = raw(&format!("POST /api/github HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nContent-Length: {}\r\n\r\n{}", body.len(), body));
        assert!(no_hdr.starts_with("HTTP/1.1 403"), "{}", no_hdr);
        let ok = raw(&format!("POST /api/github HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nX-Wrapped: 1\r\nContent-Length: {}\r\n\r\n{}", body.len(), body));
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("not a valid GitHub username"), "{}", ok);
        // Import of garbage as a Spotify file reports an error instead of crashing.
        let junk = "not json";
        let r = raw(&format!("POST /api/import?kind=spotify&name=x.json HTTP/1.1\r\nHost: localhost:8787\r\nX-Wrapped: 1\r\nContent-Length: {}\r\n\r\n{}", junk.len(), junk));
        assert!(r.contains("\"ok\":false"), "{}", r);
        // Too large declared body is refused before reading it.
        let r = raw("POST /api/import?kind=spotify&name=x.zip HTTP/1.1\r\nHost: localhost:8787\r\nX-Wrapped: 1\r\nContent-Length: 99999999999\r\n\r\n");
        assert!(r.starts_with("HTTP/1.1 413"), "{}", r);
    }

    use super::*;
    use crate::db;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        c
    }

    #[test]
    fn scope_parsing() {
        assert!(matches!(parse_scope("scope=week"), Ok(Scope::ThisWeek)));
        assert!(matches!(parse_scope("scope=lastweek"), Ok(Scope::LastWeek)));
        assert!(matches!(parse_scope("scope=month&month=2026-11"), Ok(Scope::Month(Some((2026, 11))))));
        assert!(parse_scope("scope=month&month=2026-13").is_err());
        assert!(parse_scope("scope=nope").is_err());
        assert!(matches!(parse_scope(""), Ok(Scope::ThisWeek)));
    }

    #[test]
    fn routes() {
        let c = mem();
        let (s, t, b) = route(&c, "GET", "/");
        assert_eq!(s, "200 OK");
        assert!(t.starts_with("text/html"));
        assert!(b.contains("<html"));
        let (s, _, b) = route(&c, "GET", "/api/recap?scope=week");
        assert_eq!(s, "200 OK");
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["screen"]["seconds"], 0);
        assert_eq!(v["github"]["synced"], false);
        let (s, _, b) = route(&c, "GET", "/api/apps");
        assert_eq!(s, "200 OK");
        let v: Value = serde_json::from_str(&b).unwrap();
        assert!(v["apps"].is_array());
        assert_eq!(route(&c, "GET", "/api/recap?scope=zzz").0, "400 Bad Request");
        assert_eq!(route(&c, "GET", "/nope").0, "404 Not Found");
        assert_eq!(route(&c, "POST", "/").0, "405 Method Not Allowed");
    }

    #[test]
    fn responses_carry_security_headers() {
        let r = raw("GET /api/info HTTP/1.1\r\nHost: 127.0.0.1:8787\r\n\r\n");
        assert!(r.starts_with("HTTP/1.1 200 OK"), "{}", &r[..r.len().min(80)]);
        assert!(r.contains("Content-Security-Policy: default-src 'self'"));
        assert!(r.contains("X-Frame-Options: DENY"));
        assert!(r.contains("X-Content-Type-Options: nosniff"));
    }

    /// The desktop app binds the port itself and hands the socket over: the server must answer on
    /// that exact port, so the window can never show whatever else happened to hold a fixed one.
    #[test]
    fn serve_listener_answers_on_the_port_it_was_handed() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("wrapped-serve-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("t.db");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let path = db.to_string_lossy().to_string();
        std::thread::spawn(move || {
            let _ = serve_listener(listener, &path);
        });
        let mut reply = String::new();
        for _ in 0..40 {
            if let Ok(mut c) = TcpStream::connect(("127.0.0.1", port)) {
                c.write_all(b"GET /api/info HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
                let _ = c.read_to_string(&mut reply);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = std::fs::remove_file(&db);
        assert!(reply.starts_with("HTTP/1.1 200 OK"), "no answer on port {}: {:?}", port, &reply[..reply.len().min(400)]);
        assert!(reply.contains("\"db\""));
        // The page needs the real port to tell a person what to type if a probe ever misses.
        assert!(reply.contains("\"port\""), "{}: {:?}", port, &reply[..reply.len().min(400)]);
    }

    /// The app and the extension have to agree on the range, or the extension never finds the app.
    #[test]
    fn extension_probe_range_matches_the_app() {
        let js = include_str!("../extension/background.js");
        assert_eq!(EXT_PORT_FIRST, 8787);
        assert_eq!(EXT_PORT_LAST, 8800);
        assert!(js.contains("8787 + i"), "extension probe start changed; keep EXT_PORT_FIRST in step");
        assert!(
            js.contains(&format!("length: {}", EXT_PORT_LAST - EXT_PORT_FIRST + 1)),
            "extension probe count changed; keep EXT_PORT_LAST in step"
        );
    }

    /// A normal install must land on a port the extension probes, without anyone typing a port.
    #[test]
    fn bind_extension_visible_lands_in_the_extension_range() {
        let l = bind_extension_visible().unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(
            (EXT_PORT_FIRST..=EXT_PORT_LAST).contains(&port),
            "picked {} which is outside the range the extension probes",
            port
        );
    }

    /// The window chrome follows the sheet: the page reports its theme, the shell reads it.
    #[test]
    fn the_page_reports_its_theme_for_the_window_chrome() {
        let body = "{\"theme\":\"light\"}";
        let r = raw(&format!(
            "POST /api/ui-theme HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Wrapped: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        ));
        assert!(r.starts_with("HTTP/1.1 200"), "{}", r);
        assert!(r.contains("\"ok\":true"), "{}", r);
        assert_eq!(ui_theme(), Some("light"));
        let r = raw("GET /api/ui-theme HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(r.contains("\"theme\":\"light\""), "{}", r);

        // A theme that is not one of ours is refused and changes nothing.
        let body = "{\"theme\":\"purple\"}";
        let r = raw(&format!(
            "POST /api/ui-theme HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Wrapped: 1\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        ));
        assert!(r.contains("\"ok\":false"), "{}", r);
        assert_eq!(ui_theme(), Some("light"));
    }

    #[test]
    fn info_reports_the_port_it_serves() {
        let v = db_info(&mem());
        assert_eq!(v["app"], "universal-wrapped");
        assert!(v.get("port").and_then(|p| p.as_u64()).is_some(), "{}", v);
    }

    /// The page has to say which process owns the database, and it must not be talked into
    /// printing markup from the path.
    #[test]
    fn the_notice_page_names_the_owner_and_escapes_what_it_prints() {
        let page = notice_page(4242, "/home/me/<script>alert(1)</script>/wrapped.db");
        assert!(page.contains("process 4242"), "the page must name the owning process");
        assert!(page.contains("wrapped.db"));
        assert!(!page.contains("<script>"), "a path must never become markup: {}", page);
        assert!(page.contains("&lt;script&gt;"));
    }

    #[test]
    fn host_check_is_exact() {
        assert!(host_is_local("127.0.0.1:8787"));
        assert!(host_is_local("localhost:8787"));
        assert!(host_is_local("localhost"));
        assert!(host_is_local("[::1]:8787"));
        assert!(!host_is_local("127.0.0.1.evil.com"));
        assert!(!host_is_local("127.0.0.1.evil.com:8787"));
        assert!(!host_is_local("localhost.evil.com:8787"));
        assert!(!host_is_local("evil.com"));
        assert!(!host_is_local(""));
    }
}
