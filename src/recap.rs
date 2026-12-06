//! Weekly and monthly recaps across every data source in the SQLite file:
//! window tracking (screen time) plus imported GitHub activity.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection};

use crate::report;

pub enum Scope {
    /// Current ISO week, Monday up to now.
    ThisWeek,
    /// Previous full ISO week, Monday to Sunday.
    LastWeek,
    /// A calendar month. None = current month to date.
    Month(Option<(i32, u32)>),
    /// Current calendar year, January 1 up to now.
    Year,
}

pub struct Recap {
    pub label: String,
    pub from_ts: i64,
    /// Exclusive end bound.
    pub to_ts: i64,
    pub tracked_secs: i64,
    /// (app, seconds)
    pub top_apps: Vec<(String, i64)>,
    pub github_synced: bool,
    pub commits: i64,
    pub events: i64,
    pub pushes: i64,
    /// (repo, commits) in the period
    pub top_repos: Vec<(String, i64)>,
    /// (language, bytes) overall, not period-scoped
    pub languages: Vec<(String, i64)>,
    pub yt_videos: i64,
    /// (channel, videos) in the period
    pub yt_top_channels: Vec<(String, i64)>,
    /// (title, channel) in the period, newest first: the videos themselves, not just the count
    pub yt_recent: Vec<(String, String)>,
    /// YouTube Music plays in this period: songs, shown on their own.
    pub yt_songs: i64,
    /// (title, plays), most played first.
    pub yt_top_songs: Vec<(String, i64)>,
    pub sp_plays: i64,
    pub sp_ms: i64,
    /// (artist, ms) in the period
    pub sp_top_artists: Vec<(String, i64)>,
    /// (track, artist, plays) in the period
    pub sp_top_tracks: Vec<(String, String, i64)>,
    /// Screen time against listening: the one number that needs both sources.
    pub cross: crate::cross::Cross,
}

/// Monday 00:00 local of the ISO week containing `d`.
pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

fn month_bounds(y: i32, m: u32) -> (NaiveDate, NaiveDate) {
    let start = NaiveDate::from_ymd_opt(y, m, 1).expect("valid month");
    let end = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1).unwrap()
    };
    (start, end)
}

pub fn local_midnight(d: NaiveDate) -> i64 {
    midnight_in(&Local, d)
}

/// Start of day `d` in `tz`. Where DST skips midnight (e.g. Cairo: 00:00 jumps to 01:00) the
/// first existing moment of the day is used instead of 1970.
pub fn midnight_in<Tz: TimeZone>(tz: &Tz, d: NaiveDate) -> i64 {
    for h in 0..=3u32 {
        if let Some(t) = tz.from_local_datetime(&d.and_hms_opt(h, 0, 0).unwrap()).earliest() {
            return t.timestamp();
        }
    }
    d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
}

pub fn rfc3339_utc(ts: i64) -> String {
    DateTime::from_timestamp(ts, 0)
        .map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}

const MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
];

pub fn recap(conn: &Connection, scope: Scope, max_gap: i64, limit: usize) -> rusqlite::Result<Recap> {
    let today = Local::now().date_naive();
    let (start, end, label) = match scope {
        Scope::ThisWeek => {
            let monday = week_start(today);
            let next = monday + Duration::days(7);
            let w = monday.iso_week();
            (
                monday,
                next,
                format!("Week {}-W{:02} ({} to {}, so far)", w.year(), w.week(), fmt_day(monday), fmt_day(next - Duration::days(1))),
            )
        }
        Scope::LastWeek => {
            let monday = week_start(today) - Duration::days(7);
            let next = monday + Duration::days(7);
            let w = monday.iso_week();
            (
                monday,
                next,
                format!("Week {}-W{:02} ({} to {})", w.year(), w.week(), fmt_day(monday), fmt_day(next - Duration::days(1))),
            )
        }
        Scope::Year => {
            let y = today.year();
            let start = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
            let end = NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap();
            (start, end, format!("Year {} ({} to {}, so far)", y, fmt_day(start), fmt_day(today)))
        }
        Scope::Month(ym) => {
            let (y, m) = ym.unwrap_or_else(|| (today.year(), today.month()));
            let (start, end) = month_bounds(y, m);
            let so_far = if (y, m) == (today.year(), today.month()) { ", so far" } else { "" };
            let name = MONTH_NAMES[(m - 1) as usize];
            (start, end, format!("{} {} ({} to {}{})", name, y, fmt_day(start), fmt_day(end - Duration::days(1)), so_far))
        }
    };
    let from_ts = local_midnight(start);
    let to_ts = local_midnight(end);

    let apps_all = report::top_apps(conn, from_ts, to_ts, max_gap, usize::MAX)?;
    let tracked_secs = apps_all.iter().map(|(_, s)| *s).sum();
    let top_apps = apps_all.into_iter().take(limit).collect();

    let github_synced: bool = conn
        .query_row("SELECT COUNT(*) FROM github_sync", [], |r| r.get::<_, i64>(0))
        .map(|n| n > 0)
        .unwrap_or(false);

    let (from_s, to_s) = (rfc3339_utc(from_ts), rfc3339_utc(to_ts));
    let one = |sql: &str| -> rusqlite::Result<i64> {
        conn.query_row(sql, params![from_s, to_s], |r| r.get(0))
    };
    let commits = one("SELECT COUNT(*) FROM github_commits WHERE committed_at >= ?1 AND committed_at < ?2")?;
    let events = one("SELECT COUNT(*) FROM github_events WHERE created_at >= ?1 AND created_at < ?2")?;
    let pushes = one("SELECT COUNT(*) FROM github_events WHERE kind = 'PushEvent' AND created_at >= ?1 AND created_at < ?2")?;

    let mut stmt = conn.prepare(
        "SELECT repo, COUNT(*) FROM github_commits
         WHERE committed_at >= ?1 AND committed_at < ?2
         GROUP BY repo ORDER BY 2 DESC, 1 LIMIT ?3",
    )?;
    let top_repos: Vec<(String, i64)> = stmt
        .query_map(params![from_s, to_s, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT language, SUM(bytes) FROM github_repo_languages GROUP BY language ORDER BY 2 DESC LIMIT ?1",
    )?;
    let languages: Vec<(String, i64)> = stmt
        .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;

    // Videos only. A search or an ad that an older build stored as a watch is marked by the
    // classifier and stays out of the count; a YouTube Music song is a song, not a video.
    let yt_videos = one(
        "SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video' AND watched_at >= ?1 AND watched_at < ?2",
    )?;
    let yt_songs = one(
        "SELECT COUNT(*) FROM youtube_watches WHERE kind = 'song' AND watched_at >= ?1 AND watched_at < ?2",
    )?;
    let mut stmt = conn.prepare(
        "SELECT channel, COUNT(*) FROM youtube_watches
         WHERE watched_at >= ?1 AND watched_at < ?2 AND channel <> '' AND kind = 'video'
         GROUP BY channel ORDER BY 2 DESC, 1 LIMIT ?3",
    )?;
    let yt_top_channels: Vec<(String, i64)> = stmt
        .query_map(params![from_s, to_s, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    // The videos themselves. Eight is what fits the printed column without turning the sheet into
    // a log; the Stats page has the longer list.
    let mut stmt = conn.prepare(
        "SELECT title, channel FROM youtube_watches
         WHERE watched_at >= ?1 AND watched_at < ?2 AND title <> '' AND kind = 'video'
         ORDER BY watched_at DESC LIMIT 8",
    )?;
    let yt_recent: Vec<(String, String)> = stmt
        .query_map(params![from_s, to_s], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT title, COUNT(*) FROM youtube_watches
         WHERE watched_at >= ?1 AND watched_at < ?2 AND kind = 'song' AND title <> ''
         GROUP BY title ORDER BY 2 DESC, 1 LIMIT ?3",
    )?;
    let yt_top_songs: Vec<(String, i64)> = stmt
        .query_map(params![from_s, to_s, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let min_ms = crate::spotify::MIN_MS;
    let (sp_plays, sp_ms): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(ms_played),0) FROM spotify_plays
         WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3",
        params![from_s, to_s, min_ms],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut stmt = conn.prepare(
        "SELECT artist, SUM(ms_played) FROM spotify_plays
         WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3 AND artist <> ''
         GROUP BY artist ORDER BY 2 DESC, 1 LIMIT ?4",
    )?;
    let sp_top_artists: Vec<(String, i64)> = stmt
        .query_map(params![from_s, to_s, min_ms, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT track, artist, COUNT(*) FROM spotify_plays
         WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3 AND track <> ''
         GROUP BY track, artist ORDER BY 3 DESC, SUM(ms_played) DESC, 1 LIMIT ?4",
    )?;
    let sp_top_tracks: Vec<(String, String, i64)> = stmt
        .query_map(params![from_s, to_s, min_ms, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;

    // Needs both sources, so it is computed here rather than in either one of them.
    let cross = crate::cross::music_over_screen(conn, from_ts, to_ts, max_gap)?;

    Ok(Recap {
        label,
        from_ts,
        to_ts,
        tracked_secs,
        top_apps,
        github_synced,
        commits,
        events,
        pushes,
        top_repos,
        languages,
        yt_videos,
        yt_top_channels,
        yt_recent,
        yt_songs,
        yt_top_songs,
        sp_plays,
        sp_ms,
        sp_top_artists,
        sp_top_tracks,
        cross,
    })
}

/// "Nov 30" style.
fn fmt_day(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn midnight_survives_a_dst_gap() {
        use chrono_tz::Africa::Cairo;
        // Cairo skipped 2025-04-25 00:00 -> 01:00 (DST start). Must not give 1970.
        let d = NaiveDate::from_ymd_opt(2025, 4, 25).unwrap();
        let t = midnight_in(&Cairo, d);
        assert!(t > 1_700_000_000, "got {}", t);
        // 01:00 EEST on that day = 22:00 UTC on the 24th.
        assert_eq!(rfc3339_utc(t), "2025-04-24T22:00:00Z");
        // A normal day is exactly local midnight.
        let n = NaiveDate::from_ymd_opt(2025, 4, 26).unwrap();
        assert_eq!(rfc3339_utc(midnight_in(&Cairo, n)), "2025-04-25T21:00:00Z");
    }

    use super::*;
    use crate::db;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        c
    }

    #[test]
    fn monday_of_week() {
        // 2026-12-04 is a Friday; its ISO week starts Nov 30.
        assert_eq!(week_start(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        // A Monday stays itself.
        assert_eq!(week_start(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        // Sunday belongs to the week that started the previous Monday.
        assert_eq!(week_start(NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    }

    #[test]
    fn month_rollover() {
        let (s, e) = month_bounds(2026, 12);
        assert_eq!(s, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(e, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    }

    #[test]
    fn recap_filters_period() {
        let c = mem();
        // Screen samples this week (timestamps around now are timezone-dependent,
        // so use the actual bounds the recap computes).
        let r = recap(&c, Scope::ThisWeek, 30, 5).unwrap();
        db::insert_sample(&c, r.from_ts + 60, "code.exe", "a").unwrap();
        db::insert_sample(&c, r.from_ts + 120, "code.exe", "a").unwrap();
        db::insert_sample(&c, r.to_ts + 3600, "late.exe", "b").unwrap(); // outside
        // GitHub rows: one commit inside, one outside.
        c.execute(
            "INSERT INTO github_sync (id, username, synced_at, mode) VALUES (1, 'u', '2026-12-04T00:00:00Z', 'test')",
            [],
        )
        .unwrap();
        let inside = rfc3339_utc(r.from_ts + 3600);
        let outside = rfc3339_utc(r.to_ts + 3600);
        c.execute(
            "INSERT INTO github_commits (repo, sha, committed_at, week, message) VALUES ('u/a', 's1', ?1, '2026-W01', 'x')",
            params![inside],
        )
        .unwrap();
        c.execute(
            "INSERT INTO github_commits (repo, sha, committed_at, week, message) VALUES ('u/b', 's2', ?1, '2026-W01', 'x')",
            params![outside],
        )
        .unwrap();

        let r = recap(&c, Scope::ThisWeek, 30, 5).unwrap();
        assert!(r.github_synced);
        assert_eq!(r.commits, 1);
        assert_eq!(r.top_repos, vec![("u/a".to_string(), 1)]);
        // code.exe: gap 60s capped to 30s, plus last sample counts 30s. late.exe excluded.
        assert_eq!(r.tracked_secs, 60);
        assert_eq!(r.top_apps.len(), 1);
        assert_eq!(r.top_apps[0].0, "VS Code");
    }
}
