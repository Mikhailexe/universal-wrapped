//! Reads history out of ActivityWatch, a free app that runs on the same PC.
//!
//! ActivityWatch answers on http://localhost:5600 and keeps buckets of events: `aw-watcher-window_*`
//! (which window was in front, with a duration) and `aw-watcher-afk_*` (whether he was at the
//! keyboard). It needs no account and no key, and it keeps its own history, so this is the one
//! honest way to fill the time before our own tracker started.
//!
//! Two rules keep the numbers honest:
//!  - Only events older than our own first sample are imported. Where both trackers saw the same
//!    minute, ours wins, because it is the one this app recorded itself.
//!  - A window event that falls inside an "away" stretch is not imported at all. Sitting in front
//!    of a window is not the same as using it, and ActivityWatch is the one that knows.

use std::collections::HashMap;

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

pub const DEFAULT_BASE: &str = "http://127.0.0.1:5600";

/// Where the local ActivityWatch server is. `WRAPPED_AW_URL` exists so a test can point this at a
/// fake server; nothing else should need to change it.
pub fn base() -> String {
    std::env::var("WRAPPED_AW_URL").unwrap_or_else(|_| DEFAULT_BASE.to_string())
}

fn get(base: &str, path: &str) -> Result<String, String> {
    let agent = ureq::builder().timeout(std::time::Duration::from_secs(6)).build();
    match agent.get(&format!("{}{}", base.trim_end_matches('/'), path)).call() {
        Ok(r) => r.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(404, _)) => Err("not found".to_string()),
        Err(ureq::Error::Status(code, _)) => Err(format!("ActivityWatch answered {}", code)),
        Err(_) => Err("ActivityWatch is not answering on this PC".to_string()),
    }
}

/// Is ActivityWatch running, and what buckets does it have?
pub fn status(base: &str) -> Value {
    let buckets = match get(base, "/api/0/buckets/") {
        Ok(body) => body,
        Err(e) => return json!({"connected": false, "error": e, "window_buckets": [], "afk_buckets": []}),
    };
    let v: Value = serde_json::from_str(&buckets).unwrap_or_else(|_| json!({}));
    let mut window_buckets = Vec::new();
    let mut afk_buckets = Vec::new();
    if let Some(map) = v.as_object() {
        for id in map.keys() {
            if id.starts_with("aw-watcher-window_") {
                window_buckets.push(id.clone());
            } else if id.starts_with("aw-watcher-afk_") {
                afk_buckets.push(id.clone());
            }
        }
    }
    window_buckets.sort();
    afk_buckets.sort();
    let version = get(base, "/api/0/info")
        .ok()
        .and_then(|b| serde_json::from_str::<Value>(&b).ok())
        .and_then(|v| v.get("version").and_then(|x| x.as_str()).map(|s| s.to_string()));
    json!({
        "connected": !window_buckets.is_empty() || !afk_buckets.is_empty(),
        "version": version,
        "window_buckets": window_buckets,
        "afk_buckets": afk_buckets,
    })
}

fn iso(ts: i64) -> String {
    Utc.timestamp_opt(ts, 0).single().unwrap_or_else(Utc::now).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn parse_ts(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

/// One stretch of time that ActivityWatch recorded.
struct Ev {
    from: i64,
    to: i64,
    app: String,
    title: String,
}

fn events(base: &str, bucket: &str, since: i64, until: i64) -> Result<Vec<(i64, i64, Value)>, String> {
    let path = format!(
        "/api/0/buckets/{}/events?start={}&end={}&limit=-1",
        bucket,
        iso(since),
        iso(until)
    );
    let body = get(base, &path)?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("ActivityWatch sent something unexpected: {}", e))?;
    let arr = v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for e in arr {
        let Some(from) = e.get("timestamp").and_then(|t| t.as_str()).and_then(parse_ts) else { continue };
        let dur = e.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
        out.push((from, (dur.max(0.0)) as i64, e.get("data").cloned().unwrap_or_else(|| json!({}))));
    }
    Ok(out)
}

/// What an import did, in numbers a person can check.
pub fn import(conn: &Connection, base: &str, days: i64) -> Result<Value, String> {
    let st = status(base);
    if st["connected"] != json!(true) {
        return Err(st["error"].as_str().unwrap_or("ActivityWatch has no window bucket yet").to_string());
    }
    // Our own tracker wins wherever it has data: everything before its first sample is fair game.
    let first_own: Option<i64> = conn
        .query_row("SELECT MIN(ts) FROM samples WHERE source = 'live'", [], |r| r.get::<_, Option<i64>>(0))
        .unwrap_or(None);
    let now = Utc::now().timestamp();
    let until = first_own.unwrap_or(now);
    let since = until - days.max(1) * 86_400;
    if until - since < 60 {
        return Err("There is no earlier time to fill: your own tracker already covers everything this app can see.".to_string());
    }

    // Away stretches, so a window left open while he was out is not counted as time in front of it.
    let mut away: Vec<(i64, i64)> = Vec::new();
    for b in st["afk_buckets"].as_array().cloned().unwrap_or_default() {
        let Some(id) = b.as_str() else { continue };
        for (from, dur, data) in events(base, id, since, until)? {
            if data.get("status").and_then(|s| s.as_str()) == Some("afk") {
                away.push((from, from + dur));
            }
        }
    }

    let mut rows: Vec<Ev> = Vec::new();
    for b in st["window_buckets"].as_array().cloned().unwrap_or_default() {
        let Some(id) = b.as_str() else { continue };
        for (from, dur, data) in events(base, id, since, until)? {
            // Anything at or after our own first sample is ours to count, not ActivityWatch's.
            if dur <= 0 || from >= until {
                continue;
            }
            let mid = from + dur / 2;
            if away.iter().any(|(a, z)| mid >= *a && mid < *z) {
                continue;
            }
            let app = data.get("app").and_then(|a| a.as_str()).unwrap_or("").trim().to_string();
            let title = data.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
            if app.is_empty() {
                continue;
            }
            rows.push(Ev { from, to: (from + dur).min(until), app, title });
        }
    }
    rows.sort_by_key(|e| e.from);

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    // Importing the same range twice must not double the numbers.
    tx.execute("DELETE FROM samples WHERE source = 'activitywatch' AND ts >= ?1 AND ts < ?2", params![since, until])
        .map_err(|e| e.to_string())?;
    let mut written = 0usize;
    let mut first = 0i64;
    let mut last = 0i64;
    let mut per_app: HashMap<String, i64> = HashMap::new();
    for e in &rows {
        tx.execute(
            "INSERT INTO samples (ts, app, title, source) VALUES (?1, ?2, ?3, 'activitywatch')",
            params![e.from, e.app, e.title],
        )
        .map_err(|err| err.to_string())?;
        written += 1;
        if first == 0 {
            first = e.from;
        }
        last = e.to;
        *per_app.entry(e.app.clone()).or_insert(0) += e.to - e.from;
    }
    tx.commit().map_err(|e| e.to_string())?;

    let mut top: Vec<(String, i64)> = per_app.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(5);
    Ok(json!({
        "ok": true,
        "written": written,
        "from": first,
        "to": last,
        "away_skipped": away.len(),
        "top": top.iter().map(|(a, s)| json!({"app": a, "secs": s})).collect::<Vec<_>>(),
        "message": format!("{} window changes imported, {} stretches away skipped.", written, away.len()),
    }))
}

/// How much of the history in the file came from ActivityWatch, for the data page.
pub fn summary(conn: &Connection) -> Value {
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT COUNT(*), MIN(ts), MAX(ts) FROM samples WHERE source = 'activitywatch'",
            [],
            |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0), r.get::<_, Option<i64>>(2)?.unwrap_or(0))),
        )
        .ok();
    let (n, from, to) = row.unwrap_or((0, 0, 0));
    json!({"rows": n, "from": from, "to": to})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A tiny stand-in for the ActivityWatch server: buckets, away stretches, two window events
    /// (one of them while he was away), and the info call.
    fn fake_aw() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let mut s = match stream {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("/api/0/buckets/aw-watcher-window_host") {
                    // 10 minutes apart, well before our own tracker's first sample.
                    r##"[
                      {"timestamp":"2026-11-01T09:00:00+00:00","duration":60.0,"data":{"app":"Code","title":"a.rs"}},
                      {"timestamp":"2026-11-01T09:01:00+00:00","duration":60.0,"data":{"app":"chrome","title":"docs"}},
                      {"timestamp":"2026-11-01T09:02:00+00:00","duration":60.0,"data":{"app":"Slack","title":"#general"}}
                    ]"##
                } else if req.contains("/api/0/buckets/aw-watcher-afk_host") {
                    // 09:01:30 to 09:02:30 he was away: the chrome and Slack events fall in it.
                    r#"[
                      {"timestamp":"2026-11-01T09:01:30+00:00","duration":60.0,"data":{"status":"afk"}},
                      {"timestamp":"2026-11-01T09:03:00+00:00","duration":30.0,"data":{"status":"not-afk"}}
                    ]"#
                } else if req.contains("/api/0/buckets/") {
                    r#"{"aw-watcher-window_host":{"type":"currentwindow"},"aw-watcher-afk_host":{"type":"afkstatus"}}"#
                } else {
                    r#"{"version":"0.13.2"}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        format!("http://127.0.0.1:{}", port)
    }

    #[test]
    fn reads_buckets_and_skips_time_away() {
        let base = fake_aw();
        let st = status(&base);
        assert_eq!(st["connected"], true);
        assert_eq!(st["version"], "0.13.2");
        assert_eq!(st["window_buckets"].as_array().unwrap().len(), 1);

        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        // Our own tracker starts later, so the whole ActivityWatch range is fair game.
        crate::db::insert_sample(&c, 1_800_000_000, "live.exe", "").unwrap();
        let out = import(&c, &base, 400).unwrap();
        // The chrome event sits in the middle of the away stretch and is dropped. The Slack one starts
        // as he comes back, so it counts: half a minute in front of a window is still in front of it.
        assert_eq!(out["written"], 2, "{}", out);
        assert_eq!(out["away_skipped"], 1);
        let apps: Vec<String> = c
            .prepare("SELECT app FROM samples WHERE source='activitywatch' ORDER BY ts")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(apps, vec!["Code".to_string(), "Slack".to_string()]);
        // Importing again does not double it.
        import(&c, &base, 400).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM samples WHERE source='activitywatch'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        let s = summary(&c);
        assert_eq!(s["rows"], 2);
    }

    #[test]
    fn says_so_when_nothing_is_running() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        // A port nothing listens on: the error must be readable, not a panic.
        let out = import(&c, "http://127.0.0.1:9", 30);
        assert!(out.is_err());
        assert!(out.unwrap_err().contains("not answering"));
    }
}
