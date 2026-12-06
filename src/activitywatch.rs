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
    /// How many seconds this row is worth, after overlaps and time away are taken out.
    secs: i64,
    app: String,
    title: String,
}

/// Percent-encodes a path segment. A bucket id carries the hostname and a timestamp, and a hostname
/// can hold characters a URL path cannot (`%`, spaces, `#`, `?`), which used to build a request the
/// server answered with something else, or nothing.
fn enc(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for b in part.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Sorted, non-overlapping stretches.
fn merged(mut v: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    v.retain(|&(a, b)| b > a);
    v.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::with_capacity(v.len());
    for (a, b) in v {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Adds a stretch to a sorted, merged list. Events arrive earliest first, so only the tail can
/// overlap and the list stays merged without being rebuilt each time.
fn add_taken(taken: &mut Vec<(i64, i64)>, a: i64, b: i64) {
    match taken.last_mut() {
        Some(last) if a <= last.1 => last.1 = last.1.max(b),
        _ => taken.push((a, b)),
    }
}

/// The part of `from..to` that `taken` (sorted and merged) does not already cover: where the first
/// free second is, and how many free seconds there are in all. This is what makes two buckets that
/// describe the same minute count as one minute.
fn free_part(from: i64, to: i64, taken: &[(i64, i64)]) -> (Option<i64>, i64) {
    if to <= from {
        return (None, 0);
    }
    let mut cur = from;
    let mut first: Option<i64> = None;
    let mut total = 0;
    let mut i = taken.partition_point(|&(_, b)| b <= from);
    while i < taken.len() && taken[i].0 < to {
        let (a, b) = taken[i];
        if a > cur {
            let end = a.min(to);
            if end > cur {
                if first.is_none() {
                    first = Some(cur);
                }
                total += end - cur;
            }
        }
        cur = cur.max(b);
        if cur >= to {
            break;
        }
        i += 1;
    }
    if cur < to {
        if first.is_none() {
            first = Some(cur);
        }
        total += to - cur;
    }
    (first, total)
}

fn events(base: &str, bucket: &str, since: i64, until: i64) -> Result<Vec<(i64, i64, Value)>, String> {
    let path = format!(
        "/api/0/buckets/{}/events?start={}&end={}&limit=-1",
        enc(bucket),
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
    // They go into the taken list first, which is what turns the check from every event against
    // every stretch into one walk down a sorted list.
    let mut away: Vec<(i64, i64)> = Vec::new();
    for b in st["afk_buckets"].as_array().cloned().unwrap_or_default() {
        let Some(id) = b.as_str() else { continue };
        for (from, dur, data) in events(base, id, since, until)? {
            if data.get("status").and_then(|s| s.as_str()) == Some("afk") {
                away.push((from.max(since), (from + dur).min(until)));
            }
        }
    }
    let away = merged(away);
    let away_count = away.len();

    // Every window event from every bucket, clipped to the range and to where our own tracker
    // starts. Several buckets can describe the same minute, so the list is sorted before anything
    // is credited.
    let mut raw: Vec<(i64, i64, String, String)> = Vec::new();
    for b in st["window_buckets"].as_array().cloned().unwrap_or_default() {
        let Some(id) = b.as_str() else { continue };
        for (from, dur, data) in events(base, id, since, until)? {
            let a = from.max(since);
            let z = (from + dur).min(until);
            if z <= a {
                continue;
            }
            let app = data.get("app").and_then(|a| a.as_str()).unwrap_or("").trim().to_string();
            if app.is_empty() {
                continue;
            }
            let title = data.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
            raw.push((a, z, app, title));
        }
    }
    raw.sort_by_key(|e| (e.0, e.1));

    // Earliest first, so each event is credited only the seconds nothing before it already covered:
    // two buckets describing the same minute are one minute, not two, and the time he was away is
    // already taken.
    let mut taken = away.clone();
    let mut rows: Vec<Ev> = Vec::new();
    for (a, z, app, title) in raw {
        let (first, secs) = free_part(a, z, &taken);
        if secs <= 0 {
            continue;
        }
        add_taken(&mut taken, a, z);
        rows.push(Ev { from: first.unwrap_or(a), secs, app, title });
    }
    rows.sort_by_key(|e| e.from);

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    // Importing the same range twice must not double the numbers.
    tx.execute("DELETE FROM samples WHERE source = 'activitywatch' AND ts >= ?1 AND ts < ?2", params![since, until])
        .map_err(|e| e.to_string())?;
    let mut written = 0usize;
    let mut credited = 0i64;
    let mut first = 0i64;
    let mut last = 0i64;
    let mut per_app: HashMap<String, i64> = HashMap::new();
    for e in &rows {
        tx.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (?1, ?2, ?3, 'activitywatch', ?4)",
            params![e.from, e.app, e.title, e.secs],
        )
        .map_err(|err| err.to_string())?;
        written += 1;
        credited += e.secs;
        if first == 0 {
            first = e.from;
        }
        last = last.max(e.from + e.secs);
        *per_app.entry(e.app.clone()).or_insert(0) += e.secs;
    }
    tx.commit().map_err(|e| e.to_string())?;

    let mut top: Vec<(String, i64)> = per_app.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(5);
    Ok(json!({
        "ok": true,
        "written": written,
        // The same seconds the statistics credit, so the card and the page cannot disagree.
        "secs": credited,
        "from": first,
        "to": last,
        "away_skipped": away_count,
        "top": top.iter().map(|(a, s)| json!({"app": a, "secs": s})).collect::<Vec<_>>(),
        "message": format!(
            "{} window changes imported ({}), {} stretches away skipped.",
            written,
            crate::report::fmt_duration(credited),
            away_count
        ),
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

    /// The events the app reads by default: three window events, one of them while he was away.
    const WINDOW_EVENTS: &str = r##"[
      {"timestamp":"2026-11-01T09:00:00+00:00","duration":60.0,"data":{"app":"Code","title":"a.rs"}},
      {"timestamp":"2026-11-01T09:01:00+00:00","duration":60.0,"data":{"app":"chrome","title":"docs"}},
      {"timestamp":"2026-11-01T09:02:00+00:00","duration":60.0,"data":{"app":"Slack","title":"#general"}}
    ]"##;
    const AWAY_EVENTS: &str = r#"[
      {"timestamp":"2026-11-01T09:01:30+00:00","duration":60.0,"data":{"status":"afk"}},
      {"timestamp":"2026-11-01T09:03:00+00:00","duration":30.0,"data":{"status":"not-afk"}}
    ]"#;

    /// A tiny stand-in for the ActivityWatch server, with the events a test asks for.
    fn aw_with(window: &'static str, away: &'static str) -> String {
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
                let body = if req.contains("/api/0/buckets/aw-watcher-window_host/events") {
                    window
                } else if req.contains("/api/0/buckets/aw-watcher-afk_host/events") {
                    away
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

    fn fake_aw() -> String {
        aw_with(WINDOW_EVENTS, AWAY_EVENTS)
    }

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        c
    }

    /// The screen-time total the page and the wrapped slides read.
    fn screen_total(c: &Connection) -> i64 {
        crate::report::top_apps(c, 0, 1_900_000_000, 30, usize::MAX)
            .unwrap()
            .iter()
            .map(|(_, s)| *s)
            .sum()
    }

    #[test]
    fn reads_buckets_and_skips_time_away() {
        let base = fake_aw();
        let st = status(&base);
        assert_eq!(st["connected"], true);
        assert_eq!(st["version"], "0.13.2");
        assert_eq!(st["window_buckets"].as_array().unwrap().len(), 1);

        let c = db();
        // Our own tracker starts later, so the whole ActivityWatch range is fair game.
        crate::db::insert_sample(&c, 1_800_000_000, "live.exe", "").unwrap();
        let out = import(&c, &base, 400).unwrap();
        // He was away from 09:01:30 to 09:02:30. The chrome event keeps the half minute before he
        // left, and the Slack event keeps the half minute after he came back: time in front of a
        // window is counted up to the second, not dropped or rounded.
        assert_eq!(out["written"], 3, "{}", out);
        assert_eq!(out["away_skipped"], 1);
        assert_eq!(out["secs"], 120, "{}", out);
        let rows: Vec<(String, i64)> = c
            .prepare("SELECT app, secs FROM samples WHERE source='activitywatch' ORDER BY ts")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(
            rows,
            vec![("Code".to_string(), 60), ("chrome".to_string(), 30), ("Slack".to_string(), 30)]
        );
        // Importing again does not double it.
        import(&c, &base, 400).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM samples WHERE source='activitywatch'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
        let s = summary(&c);
        assert_eq!(s["rows"], 3);
    }

    #[test]
    fn activitywatch_long_event_preserves_duration() {
        let base = aw_with(
            r#"[{"timestamp":"2026-11-01T09:00:00+00:00","duration":600.0,"data":{"app":"Code","title":"a.rs"}}]"#,
            r#"[]"#,
        );
        let c = db();
        let out = import(&c, &base, 400).unwrap();
        assert_eq!(out["written"], 1, "{}", out);
        // Ten minutes in front of one window used to arrive as one 30-second sample.
        assert_eq!(out["secs"], 600, "{}", out);
        assert_eq!(screen_total(&c), 600);
    }

    #[test]
    fn activitywatch_overlapping_events_do_not_double_count() {
        let base = aw_with(
            r#"[{"timestamp":"2026-11-01T09:00:00+00:00","duration":300.0,"data":{"app":"Code","title":"a"}},
                {"timestamp":"2026-11-01T09:02:00+00:00","duration":300.0,"data":{"app":"Code","title":"b"}}]"#,
            r#"[]"#,
        );
        let c = db();
        let out = import(&c, &base, 400).unwrap();
        // 09:00-09:05 and 09:02-09:07: the union is seven minutes, not ten.
        assert_eq!(out["secs"], 420, "{}", out);
        assert_eq!(screen_total(&c), 420);
    }

    #[test]
    fn activitywatch_away_intervals_are_excluded() {
        let base = aw_with(
            r#"[{"timestamp":"2026-11-01T09:00:00+00:00","duration":600.0,"data":{"app":"Code","title":"a"}}]"#,
            r#"[{"timestamp":"2026-11-01T09:03:00+00:00","duration":120.0,"data":{"status":"afk"}}]"#,
        );
        let c = db();
        let out = import(&c, &base, 400).unwrap();
        assert_eq!(out["secs"], 480, "{}", out);
        assert_eq!(screen_total(&c), 480);
    }

    #[test]
    fn activitywatch_import_summary_matches_statistics() {
        let base = fake_aw();
        let c = db();
        let out = import(&c, &base, 400).unwrap();
        assert_eq!(
            out["secs"].as_i64().unwrap(),
            screen_total(&c),
            "the card and the page have to credit the same seconds: {}",
            out
        );
    }

    #[test]
    fn activitywatch_bucket_id_is_url_encoded() {
        // A hostname can hold characters a path cannot; an unencoded one asked the server for
        // something else, or for nothing at all.
        assert_eq!(enc("aw-watcher-window_host"), "aw-watcher-window_host");
        assert_eq!(enc("a b/c?d#e%f"), "a%20b%2Fc%3Fd%23e%25f");
        assert_eq!(enc("h\u{e9}"), "h%C3%A9");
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
