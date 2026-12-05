//! Records what plays on this PC, using the Windows media session (SMTC).
//! Spotify reports itself as Spotify; YouTube plays inside a browser report the browser, so those
//! are recognised by the browser app plus the foreground window title. The state machine here is
//! plain Rust and unit-tested; reading SMTC is Windows only.

use crate::{recap, util};
use rusqlite::{params, Connection};

/// Same rule as the Spotify export import: under 30 s is a skip.
pub const MIN_MS: i64 = 30_000;
/// A gap between two samples longer than this (sleep, hibernate) is not counted as listening.
const MAX_GAP_S: i64 = 15;
/// A playback position that jumps back by more than this means the same song or video started
/// again (repeat), so it is a second play rather than one longer one.
const RESTART_BACK_MS: i64 = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// "spotify" or "youtube".
    pub source: &'static str,
    /// Channel for YouTube, artist for Spotify.
    pub artist: String,
    /// Video title for YouTube, track for Spotify.
    pub title: String,
    pub album: String,
    pub playing: bool,
    /// Playback position in milliseconds, or 0 when the player does not report one.
    pub pos_ms: i64,
}

#[derive(Debug, PartialEq)]
pub struct Play {
    pub source: &'static str,
    pub ended_at: String,
    pub artist: String,
    pub track: String,
    pub album: String,
    pub ms: i64,
}

struct Cur {
    source: &'static str,
    artist: String,
    title: String,
    album: String,
    ms: i64,
    last_ts: i64,
    last_play_ts: i64,
    playing: bool,
    pos_ms: i64,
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
    s.artist.trim().is_empty()
        || s.title.trim().is_empty()
        || s.title == "Advertisement"
        || s.title == "Spotify"
        || s.title == "YouTube"
}

impl Session {
    /// Feed one sample (unix seconds). `snap` is None when no media session is playing.
    /// Returns a row to store once the listen reaches 30 s, and keeps it updated afterwards.
    pub fn observe(&mut self, ts: i64, snap: Option<&Snapshot>) -> Option<Write> {
        let snap = snap.filter(|s| !skip_track(s));
        let same = match (&self.cur, snap) {
            (Some(c), Some(s)) => c.source == s.source && c.artist == s.artist && c.title == s.title,
            _ => false,
        };
        // The same track again from the start: the player jumped back, so this is a new listen.
        let restarted = match (&self.cur, snap) {
            (Some(c), Some(s)) if same => {
                c.pos_ms > 0 && s.pos_ms + RESTART_BACK_MS < c.pos_ms
            }
            _ => false,
        };
        if !same || restarted {
            self.cur = snap.map(|s| Cur {
                source: s.source,
                artist: s.artist.clone(),
                title: s.title.clone(),
                album: s.album.clone(),
                ms: 0,
                last_ts: ts,
                last_play_ts: ts,
                playing: s.playing,
                pos_ms: s.pos_ms,
                stored_key: None,
            });
        }
        let c = self.cur.as_mut()?;
        let s = snap?;
        let dt = (ts - c.last_ts).clamp(0, MAX_GAP_S);
        let was_playing = c.playing;
        c.last_ts = ts;
        c.playing = s.playing;
        c.pos_ms = s.pos_ms;
        if s.playing {
            // Count the interval that just ended only if the previous sample was playing too:
            // coming back from a pause must not add the paused minutes to the listen.
            if same && was_playing && !restarted {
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
            // Paused: nothing has changed since the row was last written, so do not rewrite it.
            return None;
        }
        c.stored_key = Some(ended_at.clone());
        Some(Write {
            replace,
            play: Play {
                source: c.source,
                ended_at,
                artist: c.artist.clone(),
                track: c.title.clone(),
                album: c.album.clone(),
                ms: c.ms,
            },
        })
    }
}

/// A stable id for a YouTube watch recorded live: SMTC does not expose the video id, so the
/// title plus channel stands in. The pair is what the table's primary key needs.
fn live_video_id(artist: &str, title: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{}\u{1}{}", artist.to_lowercase(), title.to_lowercase()).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("live-{:016x}", h)
}

pub fn store(conn: &Connection, w: &Write) -> rusqlite::Result<()> {
    if w.play.source == "youtube" {
        if let Some(old) = &w.replace {
            conn.execute(
                "DELETE FROM youtube_watches WHERE watched_at = ?1 AND title = ?2",
                params![old, w.play.track],
            )?;
        }
        conn.execute(
            "INSERT OR REPLACE INTO youtube_watches (video_id, watched_at, title, channel, week, source)
             VALUES (?1, ?2, ?3, ?4, ?5, 'live')",
            params![
                live_video_id(&w.play.artist, &w.play.track),
                w.play.ended_at,
                w.play.track,
                w.play.artist,
                util::iso_week(&w.play.ended_at)
            ],
        )?;
        return Ok(());
    }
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

/// Browsers report a media session while a page plays something; the session's app is the browser,
/// so YouTube is recognised by the browser app plus the window title the tracker already reads.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_browser(id: &str) -> bool {
    let id = id.to_lowercase();
    ["chrome", "chromium", "edge", "firefox", "brave", "opera", "vivaldi", "zen"]
        .iter()
        .any(|b| id.contains(b))
}

/// True when a window title looks like a YouTube page. Browsers put their own name after the page
/// title ("Song - YouTube - Google Chrome", "Song - YouTube Music - Microsoft Edge"), so the marker
/// is looked for anywhere in the title, not only at the end.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_youtube_window(title: &str) -> bool {
    let t = title.trim();
    ["- YouTube", "– YouTube", "— YouTube"].iter().any(|m| t.contains(m))
}

/// Reads the media session that is playing, if there is one. Windows only.
/// `foreground_title` is the active window's title, used only to tell a YouTube tab in a browser
/// apart from any other browser media.
#[cfg(windows)]
pub fn read_media(foreground_title: Option<&str>) -> Result<Option<Snapshot>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let e = |x: windows::core::Error| x.to_string();
    let mgr = Mgr::RequestAsync().map_err(e)?.get().map_err(e)?;
    let sessions = mgr.GetSessions().map_err(e)?;
    let youtube_window = foreground_title.map_or(false, is_youtube_window);
    for s in sessions {
        let id = s.SourceAppUserModelId().map_err(e)?.to_string().to_lowercase();
        let spotify = id.contains("spotify");
        let browser = is_browser(&id);
        if !spotify && !(browser && youtube_window) {
            continue;
        }
        let props = s.TryGetMediaPropertiesAsync().map_err(e)?.get().map_err(e)?;
        let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
        let album = props.AlbumTitle().map(|t| t.to_string()).unwrap_or_default();
        let playing = s
            .GetPlaybackInfo()
            .and_then(|i| i.PlaybackStatus())
            .map(|st| st == Status::Playing)
            .unwrap_or(false);
        // The playback position is what tells a repeated song from one long one.
        let pos_ms = s
            .GetTimelineProperties()
            .and_then(|t| t.Position())
            .map(|d| (d.Duration / 10_000).max(0))
            .unwrap_or(0);
        if spotify {
            return Ok(Some(Snapshot { source: "spotify", artist, title, album, playing, pos_ms }));
        }
        return Ok(Some(Snapshot {
            source: "youtube",
            artist: if artist.trim().is_empty() { "YouTube".to_string() } else { artist },
            title,
            album,
            playing,
            pos_ms,
        }));
    }
    Ok(None)
}

#[cfg(not(windows))]
pub fn read_media(_foreground_title: Option<&str>) -> Result<Option<Snapshot>, String> {
    Ok(None)
}

/// Every media session the system reports, with what it says. Used by `wrapped nowplaying` to see
/// what a browser actually publishes before any parsing rule is trusted.
#[cfg(windows)]
pub fn probe() -> Result<Vec<String>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let e = |x: windows::core::Error| x.to_string();
    let mgr = Mgr::RequestAsync().map_err(e)?.get().map_err(e)?;
    let sessions = mgr.GetSessions().map_err(e)?;
    let fg = crate::tracker::foreground();
    let mut out = vec![match &fg {
        Some((app, title)) => format!("foreground: {} | {}", app, title),
        None => "foreground: (unreadable)".to_string(),
    }];
    for s in sessions {
        let id = s.SourceAppUserModelId().map(|x| x.to_string()).unwrap_or_else(|_| "?".into());
        let props = s.TryGetMediaPropertiesAsync().map_err(e)?.get().map_err(e)?;
        let status = match s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()) {
            Ok(Status::Playing) => "Playing",
            Ok(Status::Paused) => "Paused",
            Ok(Status::Stopped) => "Stopped",
            Ok(Status::Changing) => "Changing",
            Ok(Status::Closed) => "Closed",
            _ => "?",
        };
        let (pos, end) = match s.GetTimelineProperties() {
            Ok(t) => (
                t.Position().map(|d| d.Duration / 10_000).unwrap_or(-1),
                t.EndTime().map(|d| d.Duration / 10_000).unwrap_or(-1),
            ),
            Err(_) => (-1, -1),
        };
        out.push(format!(
            "app={} status={} pos_ms={} end_ms={} title={:?} artist={:?} album={:?}",
            id,
            status,
            pos,
            end,
            props.Title().map(|x| x.to_string()).unwrap_or_default(),
            props.Artist().map(|x| x.to_string()).unwrap_or_default(),
            props.AlbumTitle().map(|x| x.to_string()).unwrap_or_default(),
        ));
    }
    if out.len() == 1 {
        out.push("no media sessions".to_string());
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn probe() -> Result<Vec<String>, String> {
    Ok(vec!["The media session is only readable on Windows.".to_string()])
}

#[cfg(windows)]
pub fn init() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[cfg(not(windows))]
pub fn init() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t: &str, playing: bool) -> Snapshot {
        Snapshot { source: "spotify", artist: "A".into(), title: t.into(), album: "Al".into(), playing, pos_ms: 0 }
    }

    fn yt(t: &str, pos_ms: i64) -> Snapshot {
        Snapshot { source: "youtube", artist: "Chan".into(), title: t.into(), album: "".into(), playing: true, pos_ms }
    }

    #[test]
    fn a_youtube_tab_is_recognised_behind_the_browser_name() {
        for t in [
            "Song Name - YouTube",
            "Song Name - YouTube - Google Chrome",
            "Song Name - YouTube Music - Microsoft Edge",
            "A long mix \u{2013} YouTube",
        ] {
            assert!(is_youtube_window(t), "should match: {}", t);
        }
        for t in ["Inbox (3) - Gmail - Google Chrome", "YouTube", "recipes - Allrecipes"] {
            assert!(!is_youtube_window(t), "should not match: {}", t);
        }
    }

    #[test]
    fn browsers_are_recognised_by_their_app_id() {
        for id in ["chrome.exe", "MSEdge", "Microsoft.MicrosoftEdge_8wekyb3d8bbwe!MicrosoftEdge", "firefox", "brave.exe"] {
            assert!(is_browser(id), "should match: {}", id);
        }
        for id in ["SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "vlc.exe", "Music.UI"] {
            assert!(!is_browser(id), "should not match: {}", id);
        }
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
    fn pause_writes_nothing_and_resume_does_not_add_the_pause() {
        let mut s = Session::default();
        for i in 0..=3 {
            assert!(s.observe(i * 5, Some(&snap("T", true))).is_none()); // 15 s
        }
        for t in [20, 60, 300] {
            assert!(s.observe(t, Some(&snap("T", false))).is_none());
        }
        assert!(s.observe(305, Some(&snap("T", true))).is_none());
        let w = s.observe(320, Some(&snap("T", true))).unwrap(); // 15 + 15 s
        assert_eq!(w.play.ms, 30_000);
        assert!(s.observe(325, Some(&snap("T", false))).is_none());
    }

    #[test]
    fn a_position_that_jumps_back_is_a_second_play() {
        let mut s = Session::default();
        // first play: 0..35 s of position
        let mut last = None;
        for i in 0..=8 {
            last = s.observe(1_000 + i * 5, Some(&yt("V", i * 5_000)));
        }
        let first = last.expect("first play stored at 30 s");
        assert_eq!(first.play.source, "youtube");
        assert_eq!(first.play.ms, 40_000);
        // the same video starts again: position drops back to zero
        assert!(s.observe(1_045, Some(&yt("V", 0))).is_none(), "a restart starts a new listen");
        for i in 1..=6 {
            let w = s.observe(1_045 + i * 5, Some(&yt("V", i * 5_000)));
            if i == 6 {
                let w = w.expect("second play stored");
                assert_eq!(w.play.ms, 30_000, "the second listen counts on its own");
                assert!(w.replace.is_none(), "and does not overwrite the first row");
            }
        }
    }

    #[test]
    fn ads_and_empty_artist_are_ignored() {
        let mut s = Session::default();
        let ad = Snapshot { source: "spotify", artist: "".into(), title: "Advertisement".into(), album: "".into(), playing: true, pos_ms: 0 };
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

    #[test]
    fn youtube_watch_is_stored_with_its_source() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        let mut s = Session::default();
        for i in 0..=8 {
            if let Some(w) = s.observe(3_000 + i * 5, Some(&yt("Some video", i * 5_000))) {
                store(&conn, &w).unwrap();
            }
        }
        let (n, ch, src): (i64, String, String) = conn
            .query_row("SELECT COUNT(*), MAX(channel), MAX(source) FROM youtube_watches", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((n, ch.as_str(), src.as_str()), (1, "Chan", "live"));
    }
}
