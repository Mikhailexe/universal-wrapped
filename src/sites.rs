//! Websites reported by the browser extension, and the ones the user keeps as sources.
//!
//! The extension cannot know how long a tab was open; it reports the site in front once a minute.
//! One report marks that minute as spent on that site, so the numbers are minutes with the site in
//! front, not stopwatch seconds. A minute where he switched away still counts as one, which is the
//! resolution the browser gives us.

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// http(s) only. Lower case, no `www.`, no port, no path. Anything local is refused.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.trim();
    let rest = rest.strip_prefix("https://").or_else(|| rest.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?.trim();
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = authority.split(':').next()?.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    if host.is_empty() || !host.contains('.') || host.contains(' ') {
        return None;
    }
    if host == "localhost" || host.starts_with("127.") || host == "0.0.0.0" {
        return None;
    }
    Some(host)
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Records one report. Returns the host it was filed under, or None when the URL is not a website.
pub fn record(conn: &Connection, url: &str, title: &str, ts: i64) -> Option<String> {
    let host = host_of(url)?;
    let minute = ts - ts.rem_euclid(60);
    conn.execute(
        "INSERT INTO web_visits (minute, host, url, title) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(minute, host) DO UPDATE SET url = excluded.url, title = excluded.title",
        params![minute, host, clip(url, 500), clip(title, 200)],
    )
    .ok()?;
    Some(host)
}

fn valid_color(c: &str) -> bool {
    let c = c.trim();
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn add(conn: &Connection, host: &str, name: &str, color: &str) -> Result<(), String> {
    // A pasted link is fine: it is reduced to the same host the reports use.
    let raw = host.trim();
    let host = if raw.contains("://") {
        host_of(raw).ok_or_else(|| "That is not a website address.".to_string())?
    } else {
        let h = raw.to_ascii_lowercase();
        h.strip_prefix("www.").unwrap_or(&h).to_string()
    };
    if host.is_empty() || !host.contains('.') || host.contains(' ') || host.contains('/') {
        return Err("That is not a website address.".to_string());
    }
    let name = name.trim();
    let name = if name.is_empty() { host.clone() } else { clip(name, 40) };
    let color = color.trim().to_string();
    if !valid_color(&color) {
        return Err("Pick a colour like #8957e5.".to_string());
    }
    conn.execute(
        "INSERT INTO web_sites (host, name, color, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(host) DO UPDATE SET name = excluded.name, color = excluded.color",
        params![host, name, color, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn remove(conn: &Connection, host: &str) -> Result<(), String> {
    conn.execute("DELETE FROM web_sites WHERE host = ?1", params![host.trim().to_ascii_lowercase()])
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn midnight(now: i64) -> i64 {
    use chrono::{Local, TimeZone};
    let dt = match Local.timestamp_opt(now, 0).single() {
        Some(d) => d,
        None => return now - now.rem_euclid(86400),
    };
    Local
        .from_local_datetime(&dt.date_naive().and_hms_opt(0, 0, 0).expect("midnight"))
        .single()
        .map(|d| d.timestamp())
        .unwrap_or_else(|| now - now.rem_euclid(86400))
}

fn minutes_since(conn: &Connection, from: i64) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let Ok(mut st) = conn.prepare("SELECT host, COUNT(*) FROM web_visits WHERE minute >= ?1 GROUP BY host") else {
        return out;
    };
    let Ok(rows) = st.query_map(params![from], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) else {
        return out;
    };
    for row in rows.flatten() {
        out.insert(row.0, row.1);
    }
    out
}

/// What the Sites card and the Data page need: the sites he chose, and the ones worth offering.
pub fn json(conn: &Connection) -> Value {
    let now = chrono::Local::now().timestamp();
    let today = minutes_since(conn, midnight(now));
    let week = minutes_since(conn, now - 7 * 86400);

    let mut sites: Vec<Value> = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT host, name, color FROM web_sites ORDER BY name") {
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        });
        if let Ok(rows) = rows {
            for (host, name, color) in rows.flatten() {
                let last: Option<i64> = conn
                    .query_row("SELECT MAX(minute) FROM web_visits WHERE host = ?1", params![host], |r| r.get(0))
                    .ok()
                    .flatten();
                sites.push(json!({
                    "host": host,
                    "name": name,
                    "color": color,
                    "today_minutes": today.get(&host).copied().unwrap_or(0),
                    "week_minutes": week.get(&host).copied().unwrap_or(0),
                    "last_seen_s_ago": last.map(|m| now - m),
                }));
            }
        }
    }

    let tracked: Vec<String> = sites.iter().filter_map(|s| s["host"].as_str().map(String::from)).collect();
    let mut seen: Vec<(String, i64)> = week
        .iter()
        .filter(|(h, _)| !tracked.contains(h))
        .map(|(h, n)| (h.clone(), *n))
        .collect();
    seen.sort_by(|a, b| b.1.cmp(&a.1));
    seen.truncate(12);

    json!({
        "sites": sites,
        "seen": seen.iter().map(|(h, n)| json!({"host": h, "week_minutes": n})).collect::<Vec<_>>(),
        "extension_reports": conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get::<_, i64>(0)).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_cleaned_up_and_local_pages_refused() {
        assert_eq!(host_of("https://www.YouTube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(host_of("http://kick.com/xqc").as_deref(), Some("kick.com"));
        assert_eq!(host_of("https://user:pw@Example.com:8443/x").as_deref(), Some("example.com"));
        assert_eq!(host_of("http://127.0.0.1:8787/"), None);
        assert_eq!(host_of("chrome://settings"), None);
        assert_eq!(host_of("about:blank"), None);
    }

    #[test]
    fn a_report_marks_the_minute_and_repeats_do_not_double_count() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE web_visits (minute INTEGER NOT NULL, host TEXT NOT NULL, url TEXT, title TEXT, PRIMARY KEY (minute, host));
             CREATE TABLE web_sites (host TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created_at TEXT NOT NULL);",
        )
        .unwrap();
        let ts = 1_800_000_000;
        assert_eq!(record(&conn, "https://github.com/x", "GitHub", ts).as_deref(), Some("github.com"));
        record(&conn, "https://github.com/y", "GitHub", ts + 20);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "two reports in the same minute are one minute");
        record(&conn, "https://github.com/z", "GitHub", ts + 61);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn adding_a_site_checks_the_colour_and_cleans_the_host() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE web_visits (minute INTEGER NOT NULL, host TEXT NOT NULL, url TEXT, title TEXT, PRIMARY KEY (minute, host));
             CREATE TABLE web_sites (host TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created_at TEXT NOT NULL);",
        )
        .unwrap();
        assert!(add(&conn, "kick", "Kick", "#53fc18").is_err(), "not a domain");
        assert!(add(&conn, "kick.com", "Kick", "green").is_err(), "not a colour");
        add(&conn, "https://kick.com/xqc", "Kick", "#53fc18").expect("a pasted link is reduced to its host");
        add(&conn, "WWW.Kick.com", "Kick", "#53fc18").unwrap();
        let (host, name): (String, String) = conn
            .query_row("SELECT host, name FROM web_sites", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(host, "kick.com");
        assert_eq!(name, "Kick");
        remove(&conn, "Kick.com").unwrap();
        assert_eq!(json(&conn)["sites"].as_array().unwrap().len(), 0);
    }
}
