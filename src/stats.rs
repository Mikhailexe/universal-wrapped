//! Detailed listening stats for the Stats view (/api/stats).
//! Spotify numbers come from the export only. There is no genre or revenue data in it, so none is reported.

use crate::recap::{local_midnight, rfc3339_utc};
use crate::report;
use crate::spotify::MIN_MS;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;

struct Play {
    ts: i64,
    artist: String,
    track: String,
    album: String,
    ms: i64,
}

fn load_plays(conn: &Connection, from_ts: i64, to_ts: i64) -> Result<Vec<Play>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT ended_at, artist, track, album, ms_played FROM spotify_plays
             WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3 ORDER BY ended_at",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![rfc3339_utc(from_ts), rfc3339_utc(to_ts), MIN_MS], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (at, artist, track, album, ms) = row.map_err(|e| e.to_string())?;
        if let Ok(t) = DateTime::parse_from_rfc3339(&at) {
            out.push(Play { ts: t.timestamp(), artist, track, album, ms });
        }
    }
    Ok(out)
}

fn day_start(d: NaiveDate) -> i64 {
    local_midnight(d)
}

/// (from_ts, to_ts exclusive, label)
fn period_bounds(period: &str) -> Result<(i64, i64, String), String> {
    let today = Local::now().date_naive();
    let tomorrow = today + Duration::days(1);
    let to = day_start(tomorrow);
    Ok(match period {
        "today" => (day_start(today), to, "Today".into()),
        "week" => (day_start(crate::recap::week_start(today)), to, "This week".into()),
        "month" => (day_start(NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap()), to, "This month".into()),
        "lastmonth" => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
            let prev_last = first - Duration::days(1);
            let prev_first = NaiveDate::from_ymd_opt(prev_last.year(), prev_last.month(), 1).unwrap();
            (day_start(prev_first), day_start(first), "Last month".into())
        }
        "4weeks" => (day_start(today - Duration::days(27)), to, "Last 4 weeks".into()),
        "6months" => (day_start(today - Duration::days(182)), to, "Last 6 months".into()),
        "year" => (day_start(NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap()), to, "This year".into()),
        "all" => (0, to, "All time".into()),
        _ => return Err("bad period, use today, week, month, lastmonth, 4weeks, 6months, year or all".into()),
    })
}

#[derive(Default)]
struct Agg {
    plays: i64,
    ms: i64,
}

fn ranked(map: HashMap<(String, String), Agg>, limit: usize) -> Vec<Value> {
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.plays.cmp(&a.1.plays).then(b.1.ms.cmp(&a.1.ms)).then(a.0.cmp(&b.0)));
    // keep a pool large enough for both "by plays" and "by time" orderings
    let mut by_time = v.iter().map(|(k, a)| (k.clone(), a.ms, a.plays)).collect::<Vec<_>>();
    by_time.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut keep: Vec<(String, String)> = v.iter().take(limit).map(|(k, _)| k.clone()).collect();
    for (k, _, _) in by_time.iter().take(limit) {
        if !keep.contains(k) {
            keep.push(k.clone());
        }
    }
    v.into_iter()
        .filter(|(k, _)| keep.contains(k))
        .map(|((name, sub), a)| json!({"name": name, "sub": sub, "plays": a.plays, "ms": a.ms}))
        .collect()
}

pub fn stats_json(conn: &Connection, period: &str) -> Result<Value, String> {
    let (from_ts, to_ts, label) = period_bounds(period)?;
    let plays = load_plays(conn, from_ts, to_ts)?;

    let ms: i64 = plays.iter().map(|p| p.ms).sum();
    let mut tracks: HashMap<(String, String), Agg> = HashMap::new();
    let mut artists: HashMap<(String, String), Agg> = HashMap::new();
    let mut albums: HashMap<(String, String), Agg> = HashMap::new();
    let mut by_hour = vec![0i64; 24];
    let mut by_weekday = vec![0i64; 7];
    for p in &plays {
        let t = |a: &mut Agg| {
            a.plays += 1;
            a.ms += p.ms;
        };
        t(tracks.entry((p.track.clone(), p.artist.clone())).or_default());
        if !p.artist.is_empty() {
            t(artists.entry((p.artist.clone(), String::new())).or_default());
        }
        if !p.album.is_empty() {
            t(albums.entry((p.album.clone(), p.artist.clone())).or_default());
        }
        if let Some(l) = DateTime::from_timestamp(p.ts, 0).map(|d| d.with_timezone(&Local)) {
            by_hour[l.hour() as usize] += p.ms;
            by_weekday[l.weekday().num_days_from_monday() as usize] += p.ms;
        }
    }
    let n_tracks = tracks.len();
    let n_artists = artists.len();
    let peak_hour = if ms > 0 {
        by_hour.iter().enumerate().max_by_key(|(_, v)| **v).map(|(h, _)| h as i64)
    } else {
        None
    };

    // Change vs the previous window of the same length (not for all time).
    let change_pct: Option<f64> = if period == "all" {
        None
    } else {
        let len = to_ts - from_ts;
        let prev: i64 = load_plays(conn, from_ts - len, from_ts)?.iter().map(|p| p.ms).sum();
        if prev > 0 {
            Some(((ms as f64 - prev as f64) / prev as f64 * 100.0 * 10.0).round() / 10.0)
        } else {
            None
        }
    };

    // 26-week heatmap, independent of the chosen period: daily minutes, Monday-aligned columns.
    let today = Local::now().date_naive();
    let this_monday = crate::recap::week_start(today);
    let heat_start = this_monday - Duration::weeks(25);
    let heat_plays = load_plays(conn, day_start(heat_start), day_start(today + Duration::days(1)))?;
    let mut daily: HashMap<NaiveDate, i64> = HashMap::new();
    for p in &heat_plays {
        if let Some(l) = DateTime::from_timestamp(p.ts, 0).map(|d| d.with_timezone(&Local)) {
            *daily.entry(l.date_naive()).or_default() += p.ms;
        }
    }
    let days_with_music = daily.len();
    let mut heat: Vec<Value> = Vec::new();
    let mut d = heat_start;
    while d <= today {
        heat.push(json!({"date": d.format("%Y-%m-%d").to_string(), "ms": daily.get(&d).copied().unwrap_or(0)}));
        d += Duration::days(1);
    }

    let mut recent: Vec<Value> = load_plays(conn, 0, day_start(today + Duration::days(1)))?
        .into_iter()
        .rev()
        .take(12)
        .map(|p| json!({"track": p.track, "artist": p.artist, "ts": p.ts}))
        .collect();
    recent.truncate(12);

    // Other sources for the same window.
    let screen_secs: i64 = report::top_apps(conn, from_ts, to_ts, 30, usize::MAX)
        .map(|v| v.iter().map(|(_, s)| *s).sum())
        .unwrap_or(0);
    let (fs, ts_) = (rfc3339_utc(from_ts), rfc3339_utc(to_ts));
    let one = |sql: &str| -> i64 { conn.query_row(sql, params![fs, ts_], |r| r.get(0)).unwrap_or(0) };
    let yt = one("SELECT COUNT(*) FROM youtube_watches WHERE watched_at >= ?1 AND watched_at < ?2");
    let commits = one("SELECT COUNT(*) FROM github_commits WHERE committed_at >= ?1 AND committed_at < ?2");

    Ok(json!({
        "period": period,
        "label": label,
        "kpi": {
            "ms": ms, "plays": plays.len(), "artists": n_artists, "tracks": n_tracks,
            "peak_hour": peak_hour, "change_pct": change_pct,
        },
        "tracks": ranked(tracks, 50),
        "artists": ranked(artists, 50),
        "albums": ranked(albums, 50),
        "by_hour": by_hour,
        "by_weekday": by_weekday,
        "heatmap": { "days": heat, "days_with_music": days_with_music, "total_days": heat.len() },
        "recent": recent,
        "other": { "screen_secs": screen_secs, "youtube_videos": yt, "github_commits": commits },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn empty_db_gives_zeroes() {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let v = stats_json(&c, "week").unwrap();
        assert_eq!(v["kpi"]["plays"], 0);
        assert!(v["kpi"]["peak_hour"].is_null());
        assert!(stats_json(&c, "nope").is_err());
    }

    #[test]
    fn counts_and_rankings() {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let now = chrono::Utc::now();
        for (i, (a, t, ms)) in [("A", "x", 200_000), ("A", "x", 100_000), ("B", "y", 400_000), ("B", "y", 10_000)].iter().enumerate() {
            let at = (now - Duration::minutes(i as i64 * 5)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
            c.execute("INSERT INTO spotify_plays VALUES (?1,?2,?3,'alb',?4,'w')", params![at, a, t, ms]).unwrap();
        }
        let v = stats_json(&c, "all").unwrap();
        assert_eq!(v["kpi"]["plays"], 3); // the 10 s play is a skip
        assert_eq!(v["kpi"]["artists"], 2);
        assert_eq!(v["tracks"][0]["name"], "x");
        assert_eq!(v["tracks"][0]["plays"], 2);
    }
}
