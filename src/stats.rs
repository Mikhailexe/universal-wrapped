//! Detailed stats pages (/api/stats?source=spotify|youtube|github|screen&period=...).
//! Every number comes from rows we really imported. Nothing is estimated: sources that
//! lack a metric (watch time, genre, stars) simply do not report it.

use crate::recap::{local_midnight, rfc3339_utc};
use crate::spotify::MIN_MS;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// One thing that happened: a play, a watch, a commit, a screen sample.
struct Ev {
    ts: i64,
    /// weight: ms (spotify), seconds (screen), 1 (youtube, github)
    w: i64,
    /// (tab index, name, sub)
    items: Vec<(usize, String, String)>,
    /// distinct-item key for "unique" KPIs
    uniq: String,
}

struct TabMeta {
    id: &'static str,
    label: &'static str,
    col: &'static str,
    count_label: Option<&'static str>,
    weight_kind: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Spotify,
    Youtube,
    Github,
    Screen,
    /// Anything else the Windows media session reports: a player of its own, or a site in a browser
    /// that is not YouTube. It has its own table so it is never printed as a video.
    Other,
}

impl Source {
    fn parse(s: &str) -> Result<Source, String> {
        match s {
            "spotify" => Ok(Source::Spotify),
            "youtube" => Ok(Source::Youtube),
            "github" => Ok(Source::Github),
            "screen" => Ok(Source::Screen),
            "other" => Ok(Source::Other),
            _ => Err("bad source, use spotify, youtube, github, screen or other".into()),
        }
    }
    /// What by-hour, by-weekday and heatmap values are measured in.
    fn value_kind(self) -> &'static str {
        match self {
            Source::Spotify => "ms",
            Source::Screen => "secs",
            Source::Other => "ms",
            _ => "count",
        }
    }
    fn tabs(self) -> Vec<TabMeta> {
        match self {
            Source::Spotify => vec![
                TabMeta { id: "tracks", label: "Tracks", col: "Track", count_label: Some("Plays"), weight_kind: Some("ms") },
                TabMeta { id: "artists", label: "Artists", col: "Artist", count_label: Some("Plays"), weight_kind: Some("ms") },
                TabMeta { id: "albums", label: "Albums", col: "Album", count_label: Some("Plays"), weight_kind: Some("ms") },
            ],
            Source::Youtube => vec![
                TabMeta { id: "videos", label: "Videos", col: "Video", count_label: Some("Watches"), weight_kind: None },
                TabMeta { id: "channels", label: "Channels", col: "Channel", count_label: Some("Videos"), weight_kind: None },
                // Shorts are kept and shown, and they are not videos: their own tab, their own
                // count, and they stay out of the videos number, the channels and the unique videos.
                TabMeta { id: "shorts", label: "Shorts", col: "Short", count_label: Some("Watches"), weight_kind: None },
                // YouTube Music songs, on their own tab: a song is a play of a track, not a video
                // watch, and it used to be imported and then never shown on this page at all.
                TabMeta { id: "songs", label: "Songs", col: "Song", count_label: Some("Plays"), weight_kind: None },
            ],
            Source::Github => vec![
                TabMeta { id: "repos", label: "Repos", col: "Repository", count_label: Some("Commits"), weight_kind: None },
                TabMeta { id: "languages", label: "Languages", col: "Language", count_label: None, weight_kind: Some("bytes") },
            ],
            Source::Screen => vec![
                TabMeta { id: "apps", label: "Apps", col: "App", count_label: None, weight_kind: Some("secs") },
                TabMeta { id: "windows", label: "Windows", col: "Window title", count_label: None, weight_kind: Some("secs") },
            ],
            Source::Other => vec![
                TabMeta { id: "players", label: "Players", col: "Player", count_label: Some("Plays"), weight_kind: Some("ms") },
                TabMeta { id: "titles", label: "Titles", col: "Title", count_label: Some("Plays"), weight_kind: Some("ms") },
            ],
        }
    }
}

fn parse_utc(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp())
}

fn load_events(conn: &Connection, src: Source, from_ts: i64, to_ts: i64) -> Result<Vec<Ev>, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let (f, t) = (rfc3339_utc(from_ts), rfc3339_utc(to_ts));
    let mut out = Vec::new();
    match src {
        Source::Spotify => {
            let mut st = conn
                .prepare("SELECT ended_at, artist, track, album, ms_played FROM spotify_plays WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3 ORDER BY ended_at")
                .map_err(e)?;
            let rows = st
                .query_map(params![f, t, MIN_MS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))
                .map_err(e)?;
            for row in rows {
                let (at, artist, track, album, ms) = row.map_err(e)?;
                let Some(ts) = parse_utc(&at) else { continue };
                let mut items = vec![(0, track.clone(), artist.clone())];
                if !artist.is_empty() {
                    items.push((1, artist.clone(), String::new()));
                }
                if !album.is_empty() {
                    items.push((2, album, artist.clone()));
                }
                out.push(Ev { ts, w: ms, items, uniq: format!("{}\u{1}{}", track, artist) });
            }
        }
        Source::Other => {
            let mut st = conn
                .prepare("SELECT ended_at, player, title, ms_played FROM other_media WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= ?3 ORDER BY ended_at")
                .map_err(e)?;
            let rows = st
                .query_map(params![f, t, MIN_MS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))
                .map_err(e)?;
            for row in rows {
                let (at, player, title, ms) = row.map_err(e)?;
                let Some(ts) = parse_utc(&at) else { continue };
                // Two tabs only (players, titles), so no album item: an index past the tab list
                // would panic the ranking pass.
                let mut items = vec![(0, title.clone(), player.clone())];
                if !player.is_empty() {
                    items.push((1, player.clone(), String::new()));
                }
                out.push(Ev { ts, w: ms, items, uniq: format!("{}\u{1}{}", title, player) });
            }
        }
        Source::Youtube => {
            let mut st = conn
                .prepare("SELECT watched_at, title, channel, video_id, kind FROM youtube_watches WHERE kind IN ('video','short','song') AND watched_at >= ?1 AND watched_at < ?2 ORDER BY watched_at")
                .map_err(e)?;
            let rows = st
                .query_map(params![f, t], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)))
                .map_err(e)?;
            for row in rows {
                let (at, title, channel, vid, kind) = row.map_err(e)?;
                let Some(ts) = parse_utc(&at) else { continue };
                if kind == "short" {
                    // Its own tab, and nothing else: not a video, not a channel play, not a unique
                    // video. He asked for them counted apart, not hidden.
                    out.push(Ev { ts, w: 1, items: vec![(2, title, channel)], uniq: String::new() });
                    continue;
                }
                if kind == "song" {
                    // YouTube Music, on its own tab for the same reason: a song played is not a
                    // video watched, so it stays out of the videos, the channels and the unique
                    // videos. Only the song row is kept, with the artist under it.
                    out.push(Ev { ts, w: 1, items: vec![(3, title, channel)], uniq: String::new() });
                    continue;
                }
                let mut items = vec![(0, title.clone(), channel.clone())];
                if !channel.is_empty() {
                    items.push((1, channel.clone(), String::new()));
                }
                out.push(Ev { ts, w: 1, items, uniq: vid });
            }
        }
        Source::Github => {
            let mut st = conn
                .prepare("SELECT committed_at, repo, sha FROM github_commits WHERE committed_at >= ?1 AND committed_at < ?2 ORDER BY committed_at")
                .map_err(e)?;
            let rows = st
                .query_map(params![f, t], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
                .map_err(e)?;
            for row in rows {
                let (at, repo, sha) = row.map_err(e)?;
                let Some(ts) = parse_utc(&at) else { continue };
                out.push(Ev { ts, w: 1, items: vec![(0, repo, String::new())], uniq: sha });
            }
        }
        Source::Screen => {
            // Raw process keys become the names people read.
            let names = crate::appnames::overrides(conn);
            let mut st = conn
                .prepare("SELECT ts, app, title, secs FROM samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, id")
                .map_err(e)?;
            let rows: Vec<(i64, String, String, Option<i64>)> = st
                .query_map(params![from_ts, to_ts], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(e)?
                .collect::<Result<_, _>>()
                .map_err(e)?;
            const MAX_GAP: i64 = 30; // same cap as `top` and `recap`
            for (i, (ts, app, title, secs)) in rows.iter().enumerate() {
                // An imported stretch carries its own length, so an hour in front of one window is
                // an hour. A row from the tracker has none: its length is the gap to the next
                // sample, capped, which is what keeps a sleeping machine from reading as activity.
                let gap = match secs {
                    Some(s) => *s,
                    None => match rows.get(i + 1) {
                        Some((n, _, _, _)) => (n - ts).min(MAX_GAP),
                        None => MAX_GAP,
                    },
                }
                .max(0);
                if gap == 0 {
                    continue;
                }
                let name = crate::appnames::name_for(&names, app);
                let mut items = vec![(0, name.clone(), String::new())];
                if !title.is_empty() {
                    items.push((1, title.clone(), name.clone()));
                }
                out.push(Ev { ts: *ts, w: gap, items, uniq: name });
            }
        }
    }
    Ok(out)
}

/// Screen seconds in a range, streamed (no per-title rows kept in memory).
fn screen_secs(conn: &Connection, from_ts: i64, to_ts: i64) -> Result<i64, String> {
    crate::report::top_apps(conn, from_ts, to_ts, 30, usize::MAX)
        .map(|v| v.iter().map(|(_, s)| *s).sum())
        .map_err(|e| e.to_string())
}

fn day_start(d: NaiveDate) -> i64 {
    local_midnight(d)
}

/// (from_ts, to_ts exclusive, label)
fn period_bounds(period: &str) -> Result<(i64, i64, String), String> {
    let today = Local::now().date_naive();
    let to = day_start(today + Duration::days(1));
    Ok(match period {
        "today" => (day_start(today), to, "Today".into()),
        "week" => (day_start(crate::recap::week_start(today)), to, "This week".into()),
        "month" => (day_start(NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap()), to, "This month".into()),
        "lastmonth" => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
            let pl = first - Duration::days(1);
            (day_start(NaiveDate::from_ymd_opt(pl.year(), pl.month(), 1).unwrap()), day_start(first), "Last month".into())
        }
        "4weeks" => (day_start(today - Duration::days(27)), to, "Last 4 weeks".into()),
        "6months" => (day_start(today - Duration::days(182)), to, "Last 6 months".into()),
        "year" => (day_start(NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap()), to, "This year".into()),
        "all" => (0, to, "All time".into()),
        _ => return Err("bad period, use today, week, month, lastmonth, 4weeks, 6months, year or all".into()),
    })
}

fn local(ts: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&Local))
}

#[derive(Default)]
struct Agg {
    count: i64,
    weight: i64,
}

fn rows_json(map: HashMap<(String, String), Agg>, limit: usize) -> Vec<Value> {
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(b.1.weight.cmp(&a.1.weight)).then(a.0.cmp(&b.0)));
    let mut keep: HashSet<(String, String)> = v.iter().take(limit).map(|(k, _)| k.clone()).collect();
    let mut bw: Vec<_> = v.iter().map(|(k, a)| (k.clone(), a.weight)).collect();
    bw.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    keep.extend(bw.into_iter().take(limit).map(|(k, _)| k));
    v.into_iter()
        .filter(|(k, _)| keep.contains(k))
        .map(|((name, sub), a)| json!({"name": name, "sub": sub, "count": a.count, "weight": a.weight}))
        .collect()
}

fn longest_streak(days: &HashSet<NaiveDate>) -> i64 {
    let mut v: Vec<_> = days.iter().copied().collect();
    v.sort();
    let (mut best, mut cur) = (0i64, 0i64);
    let mut prev: Option<NaiveDate> = None;
    for d in v {
        cur = if prev.map_or(false, |p| d - p == Duration::days(1)) { cur + 1 } else { 1 };
        best = best.max(cur);
        prev = Some(d);
    }
    best
}

fn kpi(label: &str, value: Option<i64>, kind: &str, note: Option<String>) -> Value {
    json!({"label": label, "value": value, "kind": kind, "note": note})
}

/// First and last instant stored for a source, in unix seconds. None means nothing is stored.
fn source_range_ts(conn: &Connection, src: Source) -> (Option<i64>, Option<i64>) {
    let parse = |s: Option<String>| -> Option<i64> {
        s.and_then(|v| DateTime::parse_from_rfc3339(&v).ok()).map(|d| d.timestamp())
    };
    match src {
        Source::Screen => conn
            .query_row("SELECT MIN(ts), MAX(ts) FROM samples", [], |r| {
                Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))
            })
            .unwrap_or((None, None)),
        Source::Spotify => conn
            .query_row("SELECT MIN(ended_at), MAX(ended_at) FROM spotify_plays", [], |r| {
                Ok((parse(r.get(0)?), parse(r.get(1)?)))
            })
            .unwrap_or((None, None)),
        Source::Youtube => conn
            .query_row("SELECT MIN(watched_at), MAX(watched_at) FROM youtube_watches", [], |r| {
                Ok((parse(r.get(0)?), parse(r.get(1)?)))
            })
            .unwrap_or((None, None)),
        Source::Other => conn
            .query_row("SELECT MIN(ended_at), MAX(ended_at) FROM other_media", [], |r| {
                Ok((parse(r.get(0)?), parse(r.get(1)?)))
            })
            .unwrap_or((None, None)),
        Source::Github => conn
            .query_row("SELECT MIN(committed_at), MAX(committed_at) FROM github_commits", [], |r| {
                Ok((parse(r.get(0)?), parse(r.get(1)?)))
            })
            .unwrap_or((None, None)),
    }
}

fn row_count(conn: &Connection, src: Source) -> i64 {
    let table = match src {
        Source::Screen => "samples",
        Source::Spotify => "spotify_plays",
        Source::Youtube => "youtube_watches",
        Source::Github => "github_commits",
        Source::Other => "other_media",
    };
    conn.query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |r| r.get(0)).unwrap_or(0)
}

/// Seconds of tracked time per local day in `[start, end)`, as whole minutes.
///
/// The intervals are the ones the cross number uses, so every page answers "time at the screen"
/// the same way: a row with its own length counts at that length, a tracker row at the capped gap
/// to the next sample, and the stretches are merged so a minute an import and the live tracker
/// both describe counts once. A stretch that runs past midnight is split at the boundary, and no
/// day is credited more time than it has.
fn covered_per_day(conn: &Connection, start: i64, end: i64) -> Vec<(String, i64)> {
    const MAX_GAP: i64 = 30; // the same cap `top`, `recap` and `cross` use
    let mut per: HashMap<NaiveDate, i64> = HashMap::new();
    for (a, b) in crate::cross::tracked_intervals(conn, start, end, MAX_GAP).unwrap_or_default() {
        let (mut t, b) = (a.max(start), b.min(end));
        while t < b {
            let Some(day) = local(t).map(|l| l.date_naive()) else { break };
            let next = local_midnight(day + Duration::days(1)).max(t + 1).min(b);
            *per.entry(day).or_insert(0) += next - t;
            t = next;
        }
    }
    let mut v: Vec<(String, i64)> = per
        .into_iter()
        .map(|(d, secs)| (d.format("%Y-%m-%d").to_string(), secs.min(86_400) / 60))
        .collect();
    v.sort();
    v
}

/// How much of the period the tracker actually recorded, per day. Days before the first sample are
/// left out of the denominator: the question is "of the time this PC was being tracked, how much
/// did we see", never "was it off".
fn coverage_json(conn: &Connection, from_ts: i64, to_ts: i64, first_ts: Option<i64>) -> Value {
    let Some(first) = first_ts else { return Value::Null };
    let start = from_ts.max(first);
    let end = to_ts.min(Local::now().timestamp() + 1);
    if end <= start {
        return Value::Null;
    }
    let mut per_day: Vec<(String, i64)> = covered_per_day(conn, start, end);
    let minutes: i64 = per_day.iter().map(|(_, m)| *m).sum();
    // Share of the time that has actually passed in this period, not of a full calendar day:
    // "today" at noon should not be judged against 24 hours.
    let days_in_period = ((end - start + 86_399) / 86_400).max(1);
    let expected = ((end - start) / 60).max(1);
    // A year of days would bloat the page: keep the newest 90 and say so.
    let truncated = per_day.len() > 90;
    if truncated {
        per_day = per_day.split_off(per_day.len() - 90);
    }
    json!({
        "since": rfc3339_utc(first),
        "days": per_day.iter().map(|(d, m)| json!({"date": d, "minutes": m})).collect::<Vec<_>>(),
        "minutes_covered": minutes,
        "days_covered": per_day.len() as i64,
        "days_in_period": days_in_period,
        "expected_minutes": expected,
        "pct": if expected > 0 { ((minutes as f64) * 1000.0 / expected as f64).round() / 10.0 } else { 0.0 },
        "truncated": truncated,
    })
}

pub fn stats_json(conn: &Connection, source: &str, period: &str) -> Result<Value, String> {
    let src = Source::parse(source)?;
    let (from_ts, to_ts, label) = period_bounds(period)?;
    let evs = load_events(conn, src, from_ts, to_ts)?;
    let tabs_meta = src.tabs();

    let total_w: i64 = evs.iter().map(|e| e.w).sum();
    let mut maps: Vec<HashMap<(String, String), Agg>> = (0..tabs_meta.len()).map(|_| HashMap::new()).collect();
    let mut by_hour = vec![0i64; 24];
    let mut by_weekday = vec![0i64; 7];
    let mut active: HashSet<NaiveDate> = HashSet::new();
    let mut uniq: HashSet<&str> = HashSet::new();
    // Which track names sit on each release, so a single can be told from an album below.
    let mut album_tracks: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for e in &evs {
        if let (Some(track), Some((_, album, artist))) = (e.items.first(), e.items.get(2)) {
            album_tracks
                .entry((album.clone(), artist.clone()))
                .or_default()
                .insert(track.1.clone());
        }
        for (ti, name, sub) in &e.items {
            let a = maps[*ti].entry((name.clone(), sub.clone())).or_default();
            a.count += 1;
            a.weight += e.w;
        }
        // A row that carries no unique key (a Short) must not collapse every other key into one.
        if !e.uniq.is_empty() {
            uniq.insert(&e.uniq);
        }
        if let Some(l) = local(e.ts) {
            by_hour[l.hour() as usize] += e.w;
            by_weekday[l.weekday().num_days_from_monday() as usize] += e.w;
            active.insert(l.date_naive());
        }
    }
    // A single is not an album. The streaming export carries an album name and never a release
    // type, so the signal is his own rule: the release holds one track, and the release is named
    // after that track. A release with more than one track he played stays an album, whatever the
    // names are, and a name that differs from the track's is an album with no further test. Known
    // limit: a title track on a real album that he only ever played once reads as a single, because
    // nothing in an offline export says how many tracks the release has.
    if matches!(src, Source::Spotify) {
        maps[2].retain(|(album, artist), _| {
            !album_tracks
                .get(&(album.clone(), artist.clone()))
                .map_or(false, |tracks| tracks.len() == 1 && tracks.contains(album))
        });
    }
    let distinct: Vec<usize> = maps.iter().map(|m| m.len()).collect();
    let peak = if total_w > 0 { by_hour.iter().enumerate().max_by_key(|(_, v)| **v).map(|(h, _)| h as i64) } else { None };

    let change_pct: Option<f64> = if period == "all" {
        None
    } else {
        let len = to_ts - from_ts;
        // The current period is usually still running; compare it with the same stretch of the
        // previous one, not with the whole previous period.
        let elapsed = (Local::now().timestamp().min(to_ts) - from_ts).clamp(0, len);
        let (pf, pt) = (from_ts - len, from_ts - len + elapsed);
        let prev: i64 = if matches!(src, Source::Screen) { screen_secs(conn, pf, pt)? } else { load_events(conn, src, pf, pt)?.iter().map(|e| e.w).sum() };
        if prev > 0 {
            Some(((total_w as f64 - prev as f64) / prev as f64 * 1000.0).round() / 10.0)
        } else {
            None
        }
    };
    let change_note = change_pct.map(|c| if c == 0.0 { "same as the previous period".to_string() } else { format!("{} {}% vs the same stretch of the previous period", if c > 0.0 { "up" } else { "down" }, c.abs()) });
    let active_days = active.len() as i64;
    // Events that count as a play of the source's own first tab: for YouTube that is a video, so a
    // Short is left out of it.
    let video_plays = evs.iter().filter(|e| e.items.iter().any(|(ti, _, _)| *ti == 0)).count() as i64;

    let kpis = match src {
        Source::Spotify => vec![
            kpi("Listening time", Some(total_w), "ms", change_note),
            kpi("Plays", Some(evs.len() as i64), "count", Some("tracks played".into())),
            kpi("Artists", Some(distinct[1] as i64), "count", Some("different artists".into())),
            kpi("Tracks", Some(distinct[0] as i64), "count", Some("different songs".into())),
            kpi("Peak hour", peak, "hour", Some("most listening".into())),
        ],
        Source::Youtube => vec![
            // Videos only: a Short is counted in its own tab, never here.
            kpi("Videos watched", Some(video_plays), "count", change_note),
            kpi("Channels", Some(distinct[1] as i64), "count", Some("different channels".into())),
            kpi("Unique videos", Some(uniq.len() as i64), "count", Some("not counting rewatches".into())),
            kpi("Active days", Some(active_days), "count", Some("days with a watch".into())),
            kpi("Peak hour", peak, "hour", Some("most watching".into())),
        ],
        Source::Github => vec![
            kpi("Commits", Some(evs.len() as i64), "count", change_note),
            kpi("Repositories", Some(distinct[0] as i64), "count", Some("with commits".into())),
            kpi("Active days", Some(active_days), "count", Some("days with a commit".into())),
            kpi("Longest streak", Some(longest_streak(&active)), "days", Some("days in a row".into())),
            kpi("Peak hour", peak, "hour", Some("most commits".into())),
        ],
        Source::Other => vec![
            kpi("Other media", Some(total_w), "ms", change_note),
            kpi("Plays", Some(evs.len() as i64), "count", Some("plays counted".into())),
            kpi("Players", Some(distinct[1] as i64), "count", Some("different players".into())),
            kpi("Titles", Some(distinct[0] as i64), "count", Some("different titles".into())),
            kpi("Peak hour", peak, "hour", Some("most playing".into())),
        ],
        Source::Screen => vec![
            kpi("Screen time", Some(total_w * 1000), "ms", change_note),
            kpi("Apps", Some(distinct[0] as i64), "count", Some("different apps".into())),
            kpi("Active days", Some(active_days), "count", Some("days with tracking".into())),
            kpi("Daily average", if active_days > 0 { Some(total_w * 1000 / active_days) } else { None }, "ms", Some("per active day".into())),
            kpi("Peak hour", peak, "hour", Some("most active".into())),
        ],
    };

    // Missing data is never shown as zero. Three cases: nothing imported at all, data stored but
    // none of it inside this period, or real numbers (where a zero is a fact).
    let total_rows = row_count(conn, src);
    let (first_ts, last_ts) = source_range_ts(conn, src);
    let state = if total_rows == 0 {
        "nothing_imported"
    } else if !evs.is_empty() || period == "all" {
        "ok"
    } else {
        match (first_ts, last_ts) {
            (Some(f), Some(l)) if to_ts > f && from_ts < l + 1 => "ok",
            _ => "outside_range",
        }
    };
    let mut kpis = kpis;
    if state != "ok" {
        let why = if state == "nothing_imported" {
            "nothing imported for this source yet".to_string()
        } else {
            let short = |t: Option<i64>| t.map(|v| rfc3339_utc(v).chars().take(10).collect::<String>()).unwrap_or_default();
            format!("no data in this period; the data covers {} to {}", short(first_ts), short(last_ts))
        };
        for k in kpis.iter_mut() {
            k["value"] = json!(null);
            k["note"] = json!(why);
        }
    }
    let coverage = if matches!(src, Source::Screen) && total_rows > 0 {
        coverage_json(conn, from_ts, to_ts, first_ts)
    } else {
        Value::Null
    };

    let mut tabs: Vec<Value> = Vec::new();
    for (i, m) in tabs_meta.iter().enumerate() {
        let mut rows = if src == Source::Github && m.id == "languages" {
            let mut st = conn
                .prepare("SELECT language, SUM(bytes) FROM github_repo_languages GROUP BY language ORDER BY 2 DESC LIMIT 50")
                .map_err(|e| e.to_string())?;
            let r: Vec<Value> = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| e.to_string())?
                .filter_map(|x| x.ok())
                .map(|(n, b)| json!({"name": n, "sub": "", "count": 0, "weight": b}))
                .collect();
            r
        } else {
            rows_json(std::mem::take(&mut maps[i]), 50)
        };
        rows.shrink_to_fit();
        let note = if src == Source::Github && m.id == "languages" {
            Some("Bytes of code across all synced repos, not limited to the period.")
        } else if src == Source::Screen && m.id == "windows" {
            Some("Window titles as recorded by the tracker.")
        } else {
            None
        };
        tabs.push(json!({
            "id": m.id, "label": m.label, "col": m.col, "count_label": m.count_label,
            "weight_kind": m.weight_kind, "note": note, "rows": rows,
        }));
    }

    // A full year of days, independent of the chosen period: 52 columns, one a week.
    let today = Local::now().date_naive();
    let heat_start = crate::recap::week_start(today) - Duration::weeks(51);
    let mut daily: HashMap<NaiveDate, i64> = HashMap::new();
    for e in load_events(conn, src, day_start(heat_start), day_start(today + Duration::days(1)))? {
        if let Some(l) = local(e.ts) {
            *daily.entry(l.date_naive()).or_default() += e.w;
        }
    }
    let mut heat = Vec::new();
    let mut d = heat_start;
    while d <= today {
        heat.push(json!({"date": d.format("%Y-%m-%d").to_string(), "v": daily.get(&d).copied().unwrap_or(0)}));
        d += Duration::days(1);
    }

    let recent = recent_json(conn, src)?;

    // The same period in every source, for the "Beyond" strip.
    let secs: i64 = screen_secs(conn, from_ts, to_ts)?;
    let count = |sql: &str| -> i64 { conn.query_row(sql, params![rfc3339_utc(from_ts), rfc3339_utc(to_ts)], |r| r.get(0)).unwrap_or(0) };
    let other = json!({
        "spotify_ms": count(&format!("SELECT COALESCE(SUM(ms_played),0) FROM spotify_plays WHERE ended_at >= ?1 AND ended_at < ?2 AND ms_played >= {}", MIN_MS)),
        "youtube_videos": count("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video' AND watched_at >= ?1 AND watched_at < ?2"),
        "github_commits": count("SELECT COUNT(*) FROM github_commits WHERE committed_at >= ?1 AND committed_at < ?2"),
        "screen_secs": secs,
    });

    let (caveats, unavailable): (Vec<&str>, Vec<&str>) = match src {
        Source::Spotify => (
            vec!["Source: your Spotify export, plus songs recorded by `wrapped track` on this PC. Plays under 30 seconds count as skips and are left out."],
            vec!["genre", "earnings", "cover art"],
        ),
        Source::Youtube => (
            vec![
                "Source: your Google Takeout watch history, plus videos the tracker recorded live from the browser's media session while a YouTube tab was in front. Counts only, no watch time. YouTube Music songs and Shorts have their own tabs and are not counted as videos. HTML exports read the clock as this PC's local time.",
            ],
            vec!["watch time", "thumbnails", "likes"],
        ),
        Source::Github => (
            vec!["Source: the GitHub API (commits from your most recently pushed repos). Times are commit times in your local timezone."],
            vec!["stars", "pull request counts", "lines changed"],
        ),
        Source::Other => (
            vec!["Source: the Windows media session, for any player or site that is neither Spotify nor YouTube. Under 30 seconds is a skip."],
            vec!["site names", "playback position", "video quality"],
        ),
        Source::Screen => (
            vec!["Source: the local tracker (active window sampled every few seconds, gaps over 30 seconds are not counted). Time while the tracker is off is missing."],
            vec!["idle detection", "per-site breakdown"],
        ),
    };

    let db_path = conn
        .path()
        .map(|p| std::fs::canonicalize(p).map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or_else(|_| p.to_string()))
        .unwrap_or_default();
    Ok(json!({
        "db": { "path": db_path, "total_rows": total_rows },
        "source": source, "period": period, "label": label,
        "state": state,
        "range": { "first": first_ts.map(rfc3339_utc), "last": last_ts.map(rfc3339_utc) },
        "coverage": coverage,
        "value_kind": src.value_kind(),
        "kpis": kpis,
        "tabs": tabs,
        "by_hour": by_hour, "by_weekday": by_weekday,
        "heatmap": { "days": heat, "active_days": daily.values().filter(|v| **v > 0).count(), "total_days": heat_len(&daily, heat_start, today) },
        "recent": recent,
        "other": other,
        "caveats": caveats,
        "unavailable": unavailable,
    }))
}

fn heat_len(_d: &HashMap<NaiveDate, i64>, start: NaiveDate, end: NaiveDate) -> i64 {
    (end - start).num_days() + 1
}

fn recent_json(conn: &Connection, src: Source) -> Result<Vec<Value>, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let mut out = Vec::new();
    match src {
        Source::Spotify => {
            let mut st = conn.prepare("SELECT ended_at, track, artist FROM spotify_plays WHERE ms_played >= ?1 ORDER BY ended_at DESC LIMIT 12").map_err(e)?;
            for r in st.query_map(params![MIN_MS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
                let (at, t, a) = r.map_err(e)?;
                if let Some(ts) = parse_utc(&at) {
                    out.push(json!({"title": t, "sub": a, "ts": ts}));
                }
            }
        }
        Source::Youtube => {
            let mut st = conn.prepare("SELECT watched_at, title, channel FROM youtube_watches WHERE kind = 'video' ORDER BY watched_at DESC LIMIT 12").map_err(e)?;
            for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
                let (at, t, c) = r.map_err(e)?;
                if let Some(ts) = parse_utc(&at) {
                    out.push(json!({"title": t, "sub": c, "ts": ts}));
                }
            }
        }
        Source::Other => {
            let mut st = conn.prepare("SELECT ended_at, title, player FROM other_media WHERE ms_played >= ?1 ORDER BY ended_at DESC LIMIT 12").map_err(e)?;
            for r in st.query_map(params![MIN_MS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
                let (at, t, pl) = r.map_err(e)?;
                if let Some(ts) = parse_utc(&at) {
                    out.push(json!({"title": t, "sub": pl, "ts": ts}));
                }
            }
        }
        Source::Github => {
            let mut st = conn.prepare("SELECT committed_at, message, repo FROM github_commits ORDER BY committed_at DESC LIMIT 12").map_err(e)?;
            for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
                let (at, m, repo) = r.map_err(e)?;
                if let Some(ts) = parse_utc(&at) {
                    out.push(json!({"title": m, "sub": repo, "ts": ts}));
                }
            }
        }
        Source::Screen => {
            // Last window switches: collapse consecutive samples of the same app.
            let names = crate::appnames::overrides(conn);
            let mut st = conn.prepare("SELECT ts, app FROM samples ORDER BY ts DESC, id DESC LIMIT 400").map_err(e)?;
            let mut last: Option<String> = None;
            for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(e)? {
                let (ts, app) = r.map_err(e)?;
                let app = crate::appnames::name_for(&names, &app);
                if last.as_deref() != Some(app.as_str()) {
                    out.push(json!({"title": app, "sub": "", "ts": ts}));
                    last = Some(app);
                    if out.len() >= 12 {
                        break;
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        c
    }

    /// YouTube Music songs are imported with their own kind. They were counted in the summary and
    /// never shown on the YouTube page, so this holds the tab that shows them, and holds them out of
    /// the video numbers.
    #[test]
    fn youtube_songs_have_their_own_tab() {
        let c = mem();
        for (at, title, channel, vid, kind) in [
            ("2026-12-04T20:00:00Z", "A video", "Chan", "v1", "video"),
            ("2026-12-04T21:00:00Z", "A song", "Artist", "", "song"),
            ("2026-12-04T21:30:00Z", "A song", "Artist", "", "song"),
            ("2026-12-04T22:00:00Z", "A short", "Chan", "s1", "short"),
        ] {
            c.execute(
                "INSERT INTO youtube_watches (video_id, watched_at, title, channel, week, kind) VALUES (?4, ?1, ?2, ?3, substr(?1, 1, 10), ?5)",
                params![at, title, channel, vid, kind],
            )
            .unwrap();
        }
        let v = stats_json(&c, "youtube", "all").unwrap();
        let tabs = v["tabs"].as_array().unwrap();
        assert_eq!(tabs.len(), 4, "videos, channels, shorts and songs: {:?}", tabs);
        assert_eq!(tabs[3]["label"], "Songs");
        let songs = tabs[3]["rows"].as_array().unwrap();
        assert_eq!(songs.len(), 1, "two plays of one song are one row: {:?}", songs);
        assert_eq!(songs[0]["count"], 2, "{:?}", songs);
        assert_eq!(songs[0]["sub"], "Artist", "{:?}", songs);
        // A song is not a video: the videos tab, the video count and the unique videos stay at one.
        assert_eq!(tabs[0]["rows"].as_array().unwrap().len(), 1, "only the video is on the videos tab");
        assert_eq!(v["kpis"][0]["value"], 1, "videos watched: {:?}", v["kpis"][0]);
        assert_eq!(v["kpis"][2]["value"], 1, "unique videos: {:?}", v["kpis"][2]);
    }

    /// An imported stretch covers as many minutes as it lasted. Counting distinct sample minutes
    /// scored a ten-minute ActivityWatch stretch as one minute, so the coverage bar on any period
    /// with imported history read far lower than the screen time next to it.
    #[test]
    fn an_imported_stretch_covers_its_real_minutes() {
        let c = mem();
        let day = Local::now().date_naive();
        let start = local_midnight(day);
        c.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (?1, 'Code.exe', '', 'activitywatch', 600)",
            params![start + 3600],
        )
        .unwrap();
        crate::db::insert_sample(&c, start + 7200, "Code.exe", "").unwrap();
        let v = covered_per_day(&c, start, start + 86_400);
        // 600 s imported, plus the live row's capped tail of 30 s.
        assert_eq!(v, vec![(day.format("%Y-%m-%d").to_string(), 10)]);
    }

    /// A stretch that runs past midnight belongs to both days, and to neither of them twice.
    #[test]
    fn a_stretch_across_midnight_is_split_between_the_days() {
        let c = mem();
        let day = Local::now().date_naive();
        let midnight = local_midnight(day + Duration::days(1));
        let start = midnight - 600;
        c.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (?1, 'Code.exe', '', 'activitywatch', 1200)",
            params![start],
        )
        .unwrap();
        let v = covered_per_day(&c, start, midnight + 600);
        assert_eq!(v.len(), 2, "{:?}", v);
        assert_eq!(v[0], (day.format("%Y-%m-%d").to_string(), 10));
        assert_eq!(v[1], ((day + Duration::days(1)).format("%Y-%m-%d").to_string(), 10));
    }

    /// A source with nothing imported must never read as a week of zeroes: every number is blank
    /// with the reason, and there is no date range to report.
    #[test]
    fn empty_dataset_is_not_misrepresented_as_zero_activity() {
        let c = mem();
        let v = stats_json(&c, "youtube", "week").unwrap();
        assert_eq!(v["state"], "nothing_imported");
        for k in v["kpis"].as_array().unwrap() {
            assert!(k["value"].is_null(), "a number where there is no data: {}", k);
        }
        assert!(v["range"]["first"].is_null());
        for tab in v["tabs"].as_array().unwrap() {
            assert!(tab["rows"].as_array().unwrap().is_empty(), "{} has rows in an empty database", tab["label"]);
        }
    }

    /// The other side of the same rule: when there is data for the period and nothing was played in
    /// it, the answer is a real zero, not a dash. A file holding only skipped plays is that case.
    #[test]
    fn zero_activity_is_displayed_as_zero() {
        let c = mem();
        c.execute(
            "INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source) VALUES ('2026-12-04T20:00:00Z','A','x','al',12000,'2026-W49','export')",
            [],
        )
        .unwrap();
        let v = stats_json(&c, "spotify", "all").unwrap();
        assert_eq!(v["state"], "ok", "there is data, so the period is inside it");
        assert_eq!(v["kpis"][1]["value"], 0, "plays must read 0, not nothing: {:?}", v["kpis"][1]);
        assert_eq!(v["kpis"][0]["value"], 0, "listening time: {:?}", v["kpis"][0]);
        assert!(!v["kpis"][1]["value"].is_null());
    }

    #[test]
    fn empty_db_shows_no_numbers() {
        let c = mem();
        for s in ["spotify", "youtube", "github", "screen", "other"] {
            let v = stats_json(&c, s, "week").unwrap();
            assert_eq!(v["kpis"].as_array().unwrap().len(), 5, "{}", s);
            assert!(v["kpis"][4]["value"].is_null());
        }
        assert!(stats_json(&c, "spotify", "nope").is_err());
        assert!(stats_json(&c, "nope", "week").is_err());
    }

    #[test]
    fn nothing_imported_is_not_a_row_of_zeroes() {
        let c = mem();
        for s in ["spotify", "youtube", "github", "screen", "other"] {
            let v = stats_json(&c, s, "week").unwrap();
            assert_eq!(v["state"], "nothing_imported", "{}", s);
            for k in v["kpis"].as_array().unwrap() {
                assert!(k["value"].is_null(), "{} shows a number: {}", s, k);
            }
            assert!(v["range"]["first"].is_null());
            assert!(v["coverage"].is_null());
        }
    }

    /// The fifth source has two tabs, not three. An album item pushed as a third tab index used to
    /// panic the whole page (index out of bounds in the ranking pass), so this test holds the shape.
    #[test]
    fn other_media_has_its_own_page_and_skips_shorts() {
        let c = mem();
        for (at, player, title, ms) in [
            ("2026-12-04T22:40:00Z", "VLC", "Interstellar.mkv", 5_400_000i64),
            ("2026-12-04T19:20:00Z", "Audible", "Chapter 4", 1_200_000),
            ("2026-12-03T21:00:00Z", "VLC", "Interstellar.mkv", 2_100_000),
            ("2026-12-02T10:58:00Z", "VLC", "Skipped", 12_000),
        ] {
            c.execute(
                "INSERT INTO other_media (ended_at, player, title, album, ms_played, week) VALUES (?1, ?2, ?3, '', ?4, substr(?1, 1, 10))",
                params![at, player, title, ms],
            )
            .unwrap();
        }
        let v = stats_json(&c, "other", "all").unwrap();
        assert_eq!(v["state"], "ok");
        let kpis = v["kpis"].as_array().unwrap();
        assert_eq!(kpis.len(), 5);
        assert_eq!(kpis[1]["value"], 3, "the 12-second row is a skip");
        assert_eq!(kpis[2]["value"], 2, "players");
        assert_eq!(kpis[3]["value"], 2, "titles");
        let tabs = v["tabs"].as_array().unwrap();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0]["label"], "Players");
        assert_eq!(tabs[1]["label"], "Titles");
        assert_eq!(tabs[0]["rows"].as_array().unwrap().len(), 2, "one row per player");
        assert_eq!(v["recent"].as_array().unwrap().len(), 3);
        assert_eq!(row_count(&c, Source::Other), 4);
        assert!(source_range_ts(&c, Source::Other).0.is_some());
    }

    #[test]
    fn data_outside_the_period_is_not_a_zero() {
        let c = mem();
        c.execute(
            "INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source) VALUES ('2025-03-02T20:00:00Z','A','x','al',60000,'2025-W09','export')",
            [],
        )
        .unwrap();
        let v = stats_json(&c, "spotify", "today").unwrap();
        assert_eq!(v["state"], "outside_range");
        assert!(v["kpis"][1]["value"].is_null(), "plays must not read as 0");
        assert_eq!(v["range"]["first"], "2025-03-02T20:00:00Z");
        // the same data in a period that contains it is a real number again
        let v = stats_json(&c, "spotify", "all").unwrap();
        assert_eq!(v["state"], "ok");
        assert_eq!(v["kpis"][1]["value"], 1);
    }

    #[test]
    fn coverage_counts_only_the_minutes_the_tracker_ran() {
        let c = mem();
        let now = Local::now().timestamp();
        for i in 0..12 {
            db::insert_sample(&c, now - 60 + i * 5, "a.exe", "t").unwrap();
        }
        let v = stats_json(&c, "screen", "today").unwrap();
        let cov = &v["coverage"];
        assert!(!cov.is_null(), "screen page must report coverage");
        assert_eq!(cov["days_covered"], 1);
        assert!(cov["minutes_covered"].as_i64().unwrap() >= 1);
        let pct = cov["pct"].as_f64().unwrap();
        // The share is of the time that has passed, and this test seeds one minute of it, so the
        // percentage can legitimately reach 100. Only its direction is asserted here.
        assert!(pct > 0.0, "pct {}", pct);
        assert!(cov["expected_minutes"].as_i64().unwrap() >= 1);
        assert!(cov["since"].as_str().unwrap().starts_with("20"));
        // other sources have no coverage block
        let v = stats_json(&c, "spotify", "today").unwrap();
        assert!(v["coverage"].is_null());
    }

    #[test]
    fn spotify_counts_and_rankings() {
        let c = mem();
        let now = chrono::Utc::now();
        for (i, (a, t, ms)) in [("A", "x", 200_000), ("A", "x", 100_000), ("B", "y", 400_000), ("B", "y", 10_000)].iter().enumerate() {
            let at = (now - Duration::minutes(i as i64 * 5)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
            c.execute("INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week) VALUES (?1,?2,?3,'alb',?4,'w')", params![at, a, t, ms]).unwrap();
        }
        let v = stats_json(&c, "spotify", "all").unwrap();
        assert_eq!(v["kpis"][1]["value"], 3); // the 10 s play is a skip
        assert_eq!(v["kpis"][2]["value"], 2);
        assert_eq!(v["tabs"][0]["rows"][0]["name"], "x");
        assert_eq!(v["tabs"][0]["rows"][0]["count"], 2);
    }

    #[test]
    fn screen_gap_cap_and_streak() {
        let c = mem();
        let now = Local::now().timestamp();
        for off in [0, 5, 10, 200] {
            db::insert_sample(&c, now - 1000 + off, "a.exe", "t").unwrap();
        }
        let v = stats_json(&c, "screen", "all").unwrap();
        // 5 + 5 + 30 (capped) + 30 (last) = 70 s
        assert_eq!(v["kpis"][0]["value"], 70_000);
        let days: HashSet<NaiveDate> = [(2026, 1, 1), (2026, 1, 2), (2026, 1, 4)].iter().map(|(y, m, d)| NaiveDate::from_ymd_opt(*y, *m, *d).unwrap()).collect();
        assert_eq!(longest_streak(&days), 2);
    }

    /// A single is not an album: a release with one track, named after that track, stays out of the
    /// albums tab. A release he played two tracks from is an album, even if one track shares its
    /// name with it.
    #[test]
    fn a_single_is_not_an_album() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let rows = [
            ("2026-12-01T20:00:00Z", "Artist A", "Moscow", "Moscow", 200000i64),
            ("2026-12-01T20:05:00Z", "Artist B", "One", "Real Album", 200000),
            ("2026-12-01T20:10:00Z", "Artist B", "Two", "Real Album", 200000),
        ];
        for (at, a, t, al, ms) in rows {
            c.execute(
                "INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, '2026-W49', 'export')",
                params![at, a, t, al, ms],
            )
            .unwrap();
        }
        let v = stats_json(&c, "spotify", "all").unwrap();
        let tabs = v["tabs"].as_array().unwrap();
        let albums: Vec<String> = tabs[2]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap_or("").to_string())
            .collect();
        assert_eq!(albums, vec!["Real Album".to_string()], "the single must not be listed as an album");
        // The songs number still counts every track he played.
        let tracks = tabs[0]["rows"].as_array().unwrap().len();
        assert_eq!(tracks, 3);
    }
}
