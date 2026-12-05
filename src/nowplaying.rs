//! Records what Spotify plays on this PC, using the Windows media session (SMTC).
//! The state machine here is plain Rust and unit-tested; reading SMTC is Windows only.

use crate::{recap, util};
use rusqlite::{params, Connection};

/// Same rule as the Spotify export import: under 30 s is a skip.
pub const MIN_MS: i64 = 30_000;
/// A gap between two samples longer than this (sleep, hibernate) is not counted as listening.
const MAX_GAP_S: i64 = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub playing: bool,
}

#[derive(Debug, PartialEq)]
pub struct Play {
    pub ended_at: String,
    pub artist: String,
    pub track: String,
    pub album: String,
    pub ms: i64,
}

struct Cur {
    artist: String,
    title: String,
    album: String,
    ms: i64,
    last_ts: i64,
    last_play_ts: i64,
    stored_key: Option<String>, // ended_at of the row already written for this listen
}

#[derive(Default)]
pub struct Session {
    cur: Option<Cur>,
}

/// What to write after one observation: a play to insert or update, replacing `replace` (old ended_at) if set.
#[derive(Debug, PartialEq)]
pub struct Write {
    pub replace: Option<String>,
    pub play: Play,
}

fn skip_track(s: &Snapshot) -> bool {
    s.artist.trim().is_empty() || s.title.trim().is_empty() || s.title == "Advertisement" || s.title == "Spotify"
}

impl Session {
    /// Feed one sample (unix seconds). `snap` is None when Spotify has no media session.
    /// Returns a row to store once the listen reaches 30 s, and keeps it updated afterwards.
    pub fn observe(&mut self, ts: i64, snap: Option<&Snapshot>) -> Option<Write> {
        let snap = snap.filter(|s| !skip_track(s));
        let same = match (&self.cur, snap) {
            (Some(c), Some(s)) => c.artist == s.artist && c.title == s.title,
            _ => false,
        };
        if !same {
            self.cur = snap.map(|s| Cur {
                artist: s.artist.clone(),
                title: s.title.clone(),
                album: s.album.clone(),
                ms: 0,
                last_ts: ts,
                last_play_ts: ts,
                stored_key: None,
            });
        }
        let c = self.cur.as_mut()?;
        let s = snap?;
        let dt = (ts - c.last_ts).clamp(0, MAX_GAP_S);
        c.last_ts = ts;
        if s.playing {
            // count the interval that just ended only if the track was already known (same) and playing now
            if same {
                c.ms += dt * 1000;
            }
            c.last_play_ts = ts;
        }
        if c.ms < MIN_MS {
            return None;
        }
        let ended_at = recap::rfc3339_utc(c.last_play_ts);
        let replace = c.stored_key.clone();
        if replace.as_deref() == Some(ended_at.as_str()) {
            // nothing new (paused): row is already current except for ms
        }
        c.stored_key = Some(ended_at.clone());
        Some(Write {
            replace,
            play: Play { ended_at, artist: c.artist.clone(), track: c.title.clone(), album: c.album.clone(), ms: c.ms },
        })
    }
}

pub fn store(conn: &Connection, w: &Write) -> rusqlite::Result<()> {
    if let Some(old) = &w.replace {
        conn.execute(
            "DELETE FROM spotify_plays WHERE ended_at = ?1 AND artist = ?2 AND track = ?3",
            params![old, w.play.artist, w.play.track],
        )?;
    }
    conn.execute(
        "INSERT OR REPLACE INTO spotify_plays (ended_at, artist, track, album, ms_played, week, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'live')",
        params![w.play.ended_at, w.play.artist, w.play.track, w.play.album, w.play.ms, util::iso_week(&w.play.ended_at)],
    )?;
    Ok(())
}

/// Reads the Spotify media session, if there is one. Windows only.
#[cfg(windows)]
pub fn read_spotify() -> Result<Option<Snapshot>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let e = |x: windows::core::Error| x.to_string();
    let mgr = Mgr::RequestAsync().map_err(e)?.get().map_err(e)?;
    let sessions = mgr.GetSessions().map_err(e)?;
    for s in sessions {
        let id = s.SourceAppUserModelId().map_err(e)?.to_string().to_lowercase();
        if !id.contains("spotify") {
            continue;
        }
        let props = s.TryGetMediaPropertiesAsync().map_err(e)?.get().map_err(e)?;
        let playing = s
            .GetPlaybackInfo()
            .and_then(|i| i.PlaybackStatus())
            .map(|st| st == Status::Playing)
            .unwrap_or(false);
        return Ok(Some(Snapshot {
            artist: props.Artist().map_err(e)?.to_string(),
            title: props.Title().map_err(e)?.to_string(),
            album: props.AlbumTitle().map_err(e)?.to_string(),
            playing,
        }));
    }
    Ok(None)
}

#[cfg(windows)]
pub fn init() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[cfg(not(windows))]
pub fn read_spotify() -> Result<Option<Snapshot>, String> {
    Ok(None)
}
#[cfg(not(windows))]
pub fn init() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t: &str, playing: bool) -> Snapshot {
        Snapshot { artist: "A".into(), title: t.into(), album: "Al".into(), playing }
    }

    #[test]
    fn short_listen_is_not_stored_and_long_one_is_kept_updated() {
        let mut s = Session::default();
        let mut last = None;
        for i in 0..=5 {
            last = s.observe(1_000 + i * 5, Some(&snap("T", true)));
        }
        assert!(last.is_none()); // 25 s
        let w = s.observe(1_030, Some(&snap("T", true))).unwrap(); // 30 s
        assert_eq!(w.play.ms, 30_000);
        assert!(w.replace.is_none());
        let w2 = s.observe(1_035, Some(&snap("T", true))).unwrap();
        assert_eq!(w2.play.ms, 35_000);
        assert_eq!(w2.replace.as_deref(), Some(w.play.ended_at.as_str()));
    }

    #[test]
    fn pause_does_not_count_and_skip_resets() {
        let mut s = Session::default();
        s.observe(0, Some(&snap("T", true)));
        for t in [5, 10, 15] {
            s.observe(t, Some(&snap("T", true)));
        }
        for t in [20, 25, 30, 35, 40] {
            assert!(s.observe(t, Some(&snap("T", false))).is_none());
        }
        // next song after 15 s: fresh counter
        assert!(s.observe(45, Some(&snap("U", true))).is_none());
        assert!(s.observe(50, Some(&snap("U", true))).is_none());
        // a long gap (sleep) counts at most 15 s: 5 + 15 = 20 s, still under 30 s
        assert!(s.observe(100, Some(&snap("U", true))).is_none());
        assert_eq!(s.observe(110, Some(&snap("U", true))).unwrap().play.ms, 30_000);
    }

    #[test]
    fn ads_and_empty_artist_are_ignored() {
        let mut s = Session::default();
        let ad = Snapshot { artist: "".into(), title: "Advertisement".into(), album: "".into(), playing: true };
        for t in 0..20 {
            assert!(s.observe(t * 5, Some(&ad)).is_none());
        }
        assert!(s.observe(200, None).is_none());
    }

    #[test]
    fn store_replaces_row() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        let mut s = Session::default();
        for i in 0..=8 {
            if let Some(w) = s.observe(2_000 + i * 5, Some(&snap("T", true))) {
                store(&conn, &w).unwrap();
            }
        }
        let (n, ms): (i64, i64) = conn
            .query_row("SELECT COUNT(*), MAX(ms_played) FROM spotify_plays", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((n, ms), (1, 40_000));
    }
}
