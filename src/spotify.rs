//! Spotify export importer: listening history into the same SQLite file.
//!
//! Two export shapes are supported (formats as documented by Spotify's
//! "Understanding my data" page; fixtures here are approximations):
//! - Extended streaming history: Streaming_History_Audio_*.json, entries with
//!   "ts" (RFC3339 UTC), "ms_played", "master_metadata_track_name",
//!   "master_metadata_album_artist_name", "master_metadata_album_album_name".
//! - Basic account data: StreamingHistory*.json (or StreamingHistory_music_*.json),
//!   entries with "endTime" ("YYYY-MM-DD HH:MM", UTC), "artistName",
//!   "trackName", "msPlayed".
//!
//! Podcast and video entries (no track name) are skipped.

use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::path::Path;

use crate::util;

pub struct ImportStats {
    pub files: usize,
    pub rows_seen: usize,
    pub inserted: usize,
    pub skipped: usize,
    /// Rows recorded live by the tracker that the export replaced (same song, within 2 minutes).
    pub replaced_live: usize,
    pub first: Option<String>,
    pub last: Option<String>,
}

struct Play {
    ended_at: String, // RFC3339 UTC
    artist: String,
    track: String,
    album: String,
    ms: i64,
}

pub fn import_path(conn: &Connection, path: &str) -> Result<ImportStats, String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("No such file or folder: {}", path));
    }
    let mut files = Vec::new();
    if p.is_dir() {
        collect(p, &mut files);
        if files.is_empty() {
            return Err(format!(
                "No Spotify history files found under {}. Expected Streaming_History_Audio_*.json or StreamingHistory*.json.",
                path
            ));
        }
    } else {
        files.push(p.to_path_buf());
    }
    files.sort();

    let mut st = ImportStats { files: 0, rows_seen: 0, inserted: 0, skipped: 0, replaced_live: 0, first: None, last: None };
    // One transaction for the whole import: much faster, and a crash leaves nothing half-written.
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for f in &files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("cannot read {}: {}", f.display(), e))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not valid JSON: {}", f.display(), e))?;
        let arr = v.as_array().ok_or_else(|| format!("{} is not a list of plays", f.display()))?;
        st.files += 1;
        for item in arr {
            st.rows_seen += 1;
            match parse_play(item) {
                Some(pl) => {
                    st.replaced_live += drop_live_duplicates(conn, &pl).map_err(|e| e.to_string())?;
                    let n = conn
                        .execute(
                            "INSERT OR IGNORE INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'export')",
                            params![pl.ended_at, pl.artist, pl.track, pl.album, pl.ms, util::iso_week(&pl.ended_at)],
                        )
                        .map_err(|e| e.to_string())?;
                    st.inserted += n;
                    if st.first.as_ref().map_or(true, |x| &pl.ended_at < x) {
                        st.first = Some(pl.ended_at.clone());
                    }
                    if st.last.as_ref().map_or(true, |x| &pl.ended_at > x) {
                        st.last = Some(pl.ended_at.clone());
                    }
                }
                None => st.skipped += 1,
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(st)
}

/// The tracker may already have recorded the same listen (its end time is within seconds of the
/// export's). The export is the more exact record, so the live row is removed to avoid counting
/// the play twice. Only live rows are touched: two export rows of one song stay two plays.
fn drop_live_duplicates(conn: &Connection, pl: &Play) -> rusqlite::Result<usize> {
    let Ok(t) = DateTime::parse_from_rfc3339(&pl.ended_at) else { return Ok(0) };
    let fmt = |d: DateTime<chrono::FixedOffset>| d.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let lo = fmt(t - chrono::Duration::seconds(DUP_WINDOW_S));
    let hi = fmt(t + chrono::Duration::seconds(DUP_WINDOW_S));
    conn.execute(
        "DELETE FROM spotify_plays WHERE source = 'live' AND artist = ?1 AND track = ?2 AND ended_at BETWEEN ?3 AND ?4",
        params![pl.artist, pl.track, lo, hi],
    )
}

const DUP_WINDOW_S: i64 = 120;

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let l = name.to_lowercase();
            if l.ends_with(".json")
                && (l.starts_with("streaming_history_audio") || l.starts_with("streaminghistory"))
            {
                out.push(p);
            }
        }
    }
}

fn parse_play(item: &Value) -> Option<Play> {
    // Extended format.
    if let Some(ts) = item.get("ts").and_then(Value::as_str) {
        let track = item.get("master_metadata_track_name").and_then(Value::as_str)?;
        let artist = item
            .get("master_metadata_album_artist_name")
            .and_then(Value::as_str)
            .unwrap_or("");
        let album = item.get("master_metadata_album_album_name").and_then(Value::as_str).unwrap_or("");
        let ms = item.get("ms_played").and_then(Value::as_i64).unwrap_or(0);
        let ended = DateTime::parse_from_rfc3339(ts).ok()?.with_timezone(&Utc);
        return Some(Play {
            ended_at: ended.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            artist: artist.to_string(),
            track: track.to_string(),
            album: album.to_string(),
            ms,
        });
    }
    // Basic format.
    let end = item.get("endTime").and_then(Value::as_str)?;
    let track = item.get("trackName").and_then(Value::as_str)?;
    let artist = item.get("artistName").and_then(Value::as_str).unwrap_or("");
    let ms = item.get("msPlayed").and_then(Value::as_i64).unwrap_or(0);
    let naive = NaiveDateTime::parse_from_str(end, "%Y-%m-%d %H:%M").ok()?;
    Some(Play {
        ended_at: naive.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        artist: artist.to_string(),
        track: track.to_string(),
        album: String::new(),
        ms,
    })
}

pub struct SpSummary {
    pub plays: i64,
    pub total_ms: i64,
    /// (artist, ms)
    pub top_artists: Vec<(String, i64)>,
    /// (track, artist, plays)
    pub top_tracks: Vec<(String, String, i64)>,
    /// (week, ms), most recent first
    pub weeks: Vec<(String, i64)>,
}

/// Plays shorter than this are counted as skips and left out of the summary.
pub const MIN_MS: i64 = 30_000;

pub fn summary(conn: &Connection, weeks: usize, limit: usize) -> Result<SpSummary, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let (plays, total_ms): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(ms_played),0) FROM spotify_plays WHERE ms_played >= ?1",
            params![MIN_MS],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(e)?;
    let mut s = conn
        .prepare(
            "SELECT artist, SUM(ms_played) FROM spotify_plays WHERE ms_played >= ?1 AND artist <> ''
             GROUP BY artist ORDER BY 2 DESC, 1 LIMIT ?2",
        )
        .map_err(e)?;
    let top_artists: Vec<(String, i64)> = s
        .query_map(params![MIN_MS, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut s = conn
        .prepare(
            "SELECT track, artist, COUNT(*) FROM spotify_plays WHERE ms_played >= ?1
             GROUP BY track, artist ORDER BY 3 DESC, 1 LIMIT ?2",
        )
        .map_err(e)?;
    let top_tracks: Vec<(String, String, i64)> = s
        .query_map(params![MIN_MS, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut s = conn
        .prepare(
            "SELECT week, SUM(ms_played) FROM spotify_plays WHERE ms_played >= ?1
             GROUP BY week ORDER BY week DESC LIMIT ?2",
        )
        .map_err(e)?;
    let weeks_v: Vec<(String, i64)> = s
        .query_map(params![MIN_MS, weeks as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    Ok(SpSummary { plays, total_ms, top_artists, top_tracks, weeks: weeks_v })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn run(fixture: &str, name: &str) -> (Connection, ImportStats) {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let dir = std::env::temp_dir().join(format!("wrapped-sp-{}", name));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(name);
        std::fs::write(&f, fixture).unwrap();
        let st = import_path(&c, f.to_str().unwrap()).unwrap();
        (c, st)
    }

    #[test]
    fn extended_import() {
        let (c, st) = run(
            include_str!("../tests/fixtures/Streaming_History_Audio_2026.json"),
            "Streaming_History_Audio_2026.json",
        );
        assert_eq!(st.rows_seen, 5);
        assert_eq!(st.inserted, 4);
        assert_eq!(st.skipped, 1); // podcast episode
        let s = summary(&c, 4, 5).unwrap();
        assert_eq!(s.plays, 3); // one 4s skip excluded
        assert_eq!(s.top_artists[0].0, "Daft Punk");
    }

    #[test]
    fn basic_import() {
        let (c, st) = run(
            include_str!("../tests/fixtures/StreamingHistory0.json"),
            "StreamingHistory0.json",
        );
        assert_eq!(st.inserted, 3);
        let s = summary(&c, 4, 5).unwrap();
        assert_eq!(s.plays, 3);
        assert_eq!(s.total_ms, 200_000 + 180_000 + 240_000);
    }

    #[test]
    fn reimport_dedups() {
        let (c, _) = run(
            include_str!("../tests/fixtures/StreamingHistory0.json"),
            "StreamingHistory0.json",
        );
        let f = std::env::temp_dir().join("wrapped-sp-StreamingHistory0.json").join("StreamingHistory0.json");
        let st = import_path(&c, f.to_str().unwrap()).unwrap();
        assert_eq!(st.inserted, 0);
    }

    #[test]
    fn export_replaces_live_row_of_same_play() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        // A play the tracker recorded at 18:04:10, and one a different song.
        c.execute("INSERT INTO spotify_plays VALUES ('2026-12-01T18:04:10Z','Daft Punk','One More Time','Discovery',200000,'2026-W49','live')", []).unwrap();
        c.execute("INSERT INTO spotify_plays VALUES ('2026-12-01T18:04:12Z','Other','Else','',90000,'2026-W49','live')", []).unwrap();
        let dir = std::env::temp_dir().join("wrapped-sp-dup-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Streaming_History_Audio_2026.json");
        std::fs::write(&f, r#"[{"ts":"2026-12-01T18:04:15Z","ms_played":210000,"master_metadata_track_name":"One More Time","master_metadata_album_artist_name":"Daft Punk","master_metadata_album_album_name":"Discovery"}]"#).unwrap();
        let st = import_path(&c, f.to_str().unwrap()).unwrap();
        assert_eq!(st.inserted, 1);
        assert_eq!(st.replaced_live, 1);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM spotify_plays", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2); // export row + the other song's live row
        let ms: i64 = c.query_row("SELECT ms_played FROM spotify_plays WHERE track='One More Time'", [], |r| r.get(0)).unwrap();
        assert_eq!(ms, 210000);
        // Re-import: still two rows.
        import_path(&c, f.to_str().unwrap()).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM spotify_plays", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
    }
}
