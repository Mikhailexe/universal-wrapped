//! Two sources, one number that neither of them can give alone.
//!
//! The screen tracker knows when this PC was in use. The media session knows what was playing. Only
//! together can they answer "how much of my time at this PC had music on", which is a different
//! question from "how long did I listen": a song running while the machine sat untouched counts as
//! listening, not as time in front of the screen, and this refuses to blur the two.
//!
//! The comparison is an intersection of two sets of intervals, so a play that runs across a gap in
//! tracking is only counted where the tracker actually saw the machine in use.

use chrono::DateTime;
use rusqlite::{params, Connection};

/// Seconds of tracked screen time, and how much of it had music playing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cross {
    pub tracked_secs: i64,
    pub music_secs: i64,
    pub plays: i64,
}

impl Cross {
    /// Share of tracked time with music on, 0-100. Zero when nothing was tracked.
    pub fn share(&self) -> f64 {
        if self.tracked_secs <= 0 {
            return 0.0;
        }
        (self.music_secs as f64 / self.tracked_secs as f64) * 100.0
    }
}

/// Adds one interval, never starting it before the one already there. `overlap_secs` needs a
/// disjoint list, and a minute cannot be two minutes even when an import and the live tracker both
/// describe it.
fn push_interval(out: &mut Vec<(i64, i64)>, start: i64, end: i64) {
    let start = out.last().map_or(start, |last| start.max(last.1));
    if end > start {
        out.push((start, end));
    }
}

/// Intervals where the tracker saw the PC in use. A gap longer than `max_gap` is not time in front
/// of the screen, so it ends the interval instead of stretching it. A row that carries its own
/// length counts at that length: an ActivityWatch import writes one row per stretch with the
/// seconds it really lasted, and the rest of the app already counts it that way.
pub(crate) fn tracked_intervals(conn: &Connection, from_ts: i64, to_ts: i64, max_gap: i64) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut stmt = conn.prepare("SELECT ts, secs FROM samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, id")?;
    let mut rows = stmt.query(params![from_ts, to_ts])?;
    let mut out: Vec<(i64, i64)> = Vec::new();
    let mut prev: Option<(i64, Option<i64>)> = None;
    while let Some(r) = rows.next()? {
        let ts: i64 = r.get(0)?;
        let secs: Option<i64> = r.get(1)?;
        if let Some((p, psecs)) = prev {
            let end = match psecs {
                Some(s) => p + s,
                None => (p + max_gap).min(ts),
            };
            push_interval(&mut out, p, end);
        }
        prev = Some((ts, secs));
    }
    if let Some((p, psecs)) = prev {
        let end = match psecs {
            Some(s) => p + s,
            None => (p + max_gap).min(to_ts),
        };
        push_interval(&mut out, p, end);
    }
    Ok(out)
}

/// Intervals where something was playing, from the plays' end times and durations.
fn play_intervals(conn: &Connection, from_ts: i64, to_ts: i64) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT ended_at, ms_played FROM spotify_plays WHERE ms_played > 0 ORDER BY ended_at",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let ended: String = r.get(0)?;
        let ms: i64 = r.get(1)?;
        let Ok(dt) = DateTime::parse_from_rfc3339(&ended) else { continue };
        let end = dt.timestamp();
        let start = end - (ms / 1000).max(1);
        if end <= from_ts || start >= to_ts {
            continue;
        }
        out.push((start.max(from_ts), end.min(to_ts)));
    }
    out.sort_by_key(|i| i.0);
    Ok(out)
}

/// Total length of the overlap between two sorted interval lists.
fn overlap_secs(a: &[(i64, i64)], b: &[(i64, i64)]) -> i64 {
    let (mut i, mut j, mut total) = (0usize, 0usize, 0i64);
    while i < a.len() && j < b.len() {
        let start = a[i].0.max(b[j].0);
        let end = a[i].1.min(b[j].1);
        if end > start {
            total += end - start;
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    total
}

/// The same intervals with overlaps merged, so a moment that two plays cover counts once.
/// Playback does not overlap, but the data can: an export imported over days the tracker also
/// recorded leaves the same song twice, a few seconds apart (README), and a live play that started
/// before the previous one ended would be counted twice without this.
fn merge(intervals: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::with_capacity(intervals.len());
    for &(start, end) in intervals {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

pub fn music_over_screen(conn: &Connection, from_ts: i64, to_ts: i64, max_gap: i64) -> rusqlite::Result<Cross> {
    let tracked = tracked_intervals(conn, from_ts, to_ts, max_gap)?;
    let plays = play_intervals(conn, from_ts, to_ts)?;
    let tracked_secs: i64 = tracked.iter().map(|(a, b)| b - a).sum();
    let music_secs = overlap_secs(&tracked, &merge(&plays));
    // The plays this period used, not every play ever imported: `play_intervals` has already
    // dropped the ones outside the window, and the old count read the whole table instead, so a
    // week's recap reported the lifetime number of plays.
    let plays = plays.len() as i64;
    Ok(Cross { tracked_secs, music_secs, plays })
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

    /// A row as the ActivityWatch import writes it: one stretch with the seconds it lasted.
    fn imported(c: &Connection, ts: i64, secs: i64, app: &str) {
        c.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (?1, ?2, '', 'activitywatch', ?3)",
            params![ts, app, secs],
        )
        .unwrap();
    }

    fn play(c: &Connection, ended: &str, ms: i64) {
        c.execute(
            "INSERT INTO spotify_plays (ended_at, artist, track, album, ms_played, week) VALUES (?1,'a','t','b',?2,'2026-W01')",
            params![ended, ms],
        )
        .unwrap();
    }

    #[test]
    fn counts_only_music_while_the_pc_was_in_use() {
        let c = mem();
        // Tracked 0-10, 10-20, then a gap, then 20-50 (the last sample carries the cap).
        for ts in [0i64, 10, 20] {
            db::insert_sample(&c, ts, "Code.exe", "").unwrap();
        }
        // A 30 s song ending at 25 s covers 0-25: 25 s of it is inside tracked time.
        play(&c, "1970-01-01T00:00:25+00:00", 30_000);
        // A 10 s song ending at 40 s sits entirely inside the 20-50 stretch.
        play(&c, "1970-01-01T00:00:40+00:00", 10_000);
        // A song that ended long before the period is ignored.
        play(&c, "1969-12-31T23:00:00+00:00", 60_000);
        let x = music_over_screen(&c, 0, 100, 30).unwrap();
        assert_eq!(x.tracked_secs, 50); // 10 + 10 + 30
        assert_eq!(x.music_secs, 35); // 25 + 10
        assert_eq!(x.plays, 2); // the song from the hour before is not one of them
        assert!((x.share() - 70.0).abs() < 0.001);
    }

    /// The table holds every play ever imported, so a period has to ask for its own plays: a week
    /// used to report the lifetime count next to that week's screen time.
    #[test]
    fn plays_are_the_ones_in_the_period() {
        let c = mem();
        for ts in [0i64, 10] {
            db::insert_sample(&c, ts, "Code.exe", "").unwrap();
        }
        play(&c, "1970-01-01T00:00:20+00:00", 10_000);
        // A month earlier, still in the table, still not part of this period.
        play(&c, "1969-12-01T00:00:20+00:00", 10_000);
        let x = music_over_screen(&c, 0, 100, 30).unwrap();
        assert_eq!(x.plays, 1);
    }

    /// An export imported over the days the tracker recorded leaves the same song twice. Two plays
    /// covering the same seconds are one stretch of music, not two: counting both pushed the share
    /// past 100%.
    #[test]
    fn overlapping_plays_are_counted_once() {
        let c = mem();
        for ts in [0i64, 10, 20] {
            db::insert_sample(&c, ts, "Code.exe", "").unwrap();
        }
        // 60 s ending at 40 covers -20..40, 30 s ending at 30 covers 0..30: together 0..40.
        play(&c, "1970-01-01T00:00:40+00:00", 60_000);
        play(&c, "1970-01-01T00:00:30+00:00", 30_000);
        let x = music_over_screen(&c, 0, 100, 30).unwrap();
        assert_eq!(x.tracked_secs, 50);
        assert_eq!(x.music_secs, 40);
        assert_eq!(x.plays, 2);
        assert!(x.share() <= 100.0, "share went past 100%: {}", x.share());
    }

    /// An imported stretch is as long as it really was. Capping it at the 30-second gap the tracker
    /// needs threw away most of an imported day, and the share was then computed against a screen
    /// time far smaller than the one the same page showed.
    #[test]
    fn an_imported_stretch_counts_its_real_length() {
        let c = mem();
        imported(&c, 0, 600, "Code.exe");
        db::insert_sample(&c, 700, "Code.exe", "").unwrap();
        // A minute of music inside the imported ten minutes.
        play(&c, "1970-01-01T00:05:00+00:00", 60_000);
        let x = music_over_screen(&c, 0, 1000, 30).unwrap();
        assert_eq!(x.tracked_secs, 630, "600 s imported + the tracker's 30 s cap");
        assert_eq!(x.music_secs, 60);
        assert!(x.share() < 100.0);
    }

    /// The number this module divides by has to be the same "time at the screen" the recap and the
    /// stats page print, or the share is a fraction of two different totals.
    #[test]
    fn tracked_time_is_the_same_total_the_rest_of_the_app_uses() {
        let c = mem();
        imported(&c, 0, 600, "Code.exe");
        imported(&c, 600, 300, "chrome.exe");
        db::insert_sample(&c, 1000, "Code.exe", "").unwrap();
        db::insert_sample(&c, 1010, "Code.exe", "").unwrap();
        db::insert_sample(&c, 1200, "Code.exe", "").unwrap();
        let screen: i64 = crate::report::top_apps(&c, 0, 2000, 30, usize::MAX)
            .unwrap()
            .iter()
            .map(|(_, s)| *s)
            .sum();
        let x = music_over_screen(&c, 0, 2000, 30).unwrap();
        assert_eq!(x.tracked_secs, screen);
        // 600 imported + 300 imported + 10 to the next sample + two capped tails of 30.
        assert_eq!(screen, 600 + 300 + 10 + 30 + 30);
    }

    #[test]
    fn no_tracking_means_no_share_not_a_guess() {
        let c = mem();
        play(&c, "1970-01-01T00:00:25+00:00", 30_000);
        let x = music_over_screen(&c, 0, 100, 30).unwrap();
        assert_eq!(x.tracked_secs, 0);
        assert_eq!(x.music_secs, 0);
        assert_eq!(x.share(), 0.0);
    }
}
