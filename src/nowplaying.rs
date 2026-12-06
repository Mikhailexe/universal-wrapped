//! Records what plays on this PC, using the Windows media session (SMTC).
//! A session is recognised from itself: its app id says Spotify or a browser, and its own title is
//! what is playing. Nothing here looks at which window is in front, because a video keeps playing
//! when the tab is behind another window, when he alt-tabs and when he leaves the room. The state
//! machine is plain Rust and unit-tested; reading SMTC is Windows only.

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
        // A YouTube Music session is a song, not a video: the YouTube page shows it in its songs
        // section and the video counts leave it out.
        let kind = if is_youtube_music_title(&w.play.track) {
            "song"
        } else if FRONT_IS_SHORT.load(std::sync::atomic::Ordering::Relaxed) {
            "short"
        } else {
            "video"
        };
        conn.execute(
            "INSERT OR REPLACE INTO youtube_watches (video_id, watched_at, title, channel, week, source, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, 'live', ?6)",
            params![
                live_video_id(&w.play.artist, &w.play.track),
                w.play.ended_at,
                w.play.track,
                w.play.artist,
                util::iso_week(&w.play.ended_at),
                kind
            ],
        )?;
        return Ok(());
    }
    if w.play.source == "other" {
        if let Some(old) = &w.replace {
            conn.execute(
                "DELETE FROM other_media WHERE ended_at = ?1 AND player = ?2 AND title = ?3",
                params![old, w.play.artist, w.play.track],
            )?;
        }
        conn.execute(
            "INSERT OR REPLACE INTO other_media (ended_at, player, title, album, ms_played, week, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'live')",
            params![
                w.play.ended_at,
                w.play.artist,
                w.play.track,
                w.play.album,
                w.play.ms,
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

/// Which source a media session belongs to, decided from the session alone: its app id and its own
/// title. Deliberately independent of the foreground window — requiring the YouTube window to be in
/// front meant a video stopped counting the moment he switched tabs or left the room, which is not
/// what "watching" means.
pub fn session_source(id: &str, title: &str) -> Option<&'static str> {
    session_source_with(id, title, None)
}

/// The same decision, with one more piece of evidence: the site the browser extension last saw in
/// front. A browser reports the page title, and plenty of YouTube pages do not end in "- YouTube",
/// so the title alone sent real videos to "other". The extension's report is the site's own URL.
pub fn session_source_with(id: &str, title: &str, front_host: Option<&str>) -> Option<&'static str> {
    let id = id.to_lowercase();
    if id.contains("spotify") {
        return Some("spotify");
    }
    if title.trim().is_empty() {
        return None;
    }
    // An ad playing inside a video reports the advertiser's own title. Storing it would count an
    // advertisement as something he chose to watch, which is how ads reached his Watching page.
    if is_ad_title(title) {
        return None;
    }
    // A browser puts the page title on its session, and a YouTube page's title ends in "- YouTube".
    // That is the site's own name, carried by the session itself: it works with the tab behind
    // another window, and it does not need the window to be in front.
    if is_youtube_title(title) {
        return Some("youtube");
    }
    // A browser session whose page title says nothing, while the extension reports that the tab in
    // front is YouTube: the site itself is the signal, and it needs no foreground window.
    if is_browser(&id) && front_host.map_or(false, |f| f.to_lowercase().contains("youtube.com")) {
        return Some("youtube");
    }
    // Everything else that reports a session — another site in a browser, or a player of its own
    // such as VLC or Apple Music — goes in its own bucket rather than being called a video.
    Some("other")
}

/// True when a session title names YouTube: "Song - YouTube", "A mix \u{2013} YouTube", or the
/// music service's own "YouTube Music" wording.
pub fn is_youtube_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    if t == "youtube" || t == "يوتيوب" {
        return true;
    }
    // The site puts its own name at the end of the page title: "Video - YouTube", "Song - YouTube
    // Music", with a hyphen or a dash, in English or Arabic. A page that merely mentions the word
    // in the middle — "YouTube strategy - Google Docs" — is not a video, and used to be counted as
    // one because the test was a plain substring search.
    const ENDS: [&str; 8] = [
        "- youtube",
        "\u{2013} youtube",
        "\u{2014} youtube",
        "- youtube music",
        "\u{2013} youtube music",
        "\u{2014} youtube music",
        "- يوتيوب",
        "- يوتيوب ميوزيك",
    ];
    ENDS.iter().any(|end| t.ends_with(end))
}

/// True while the tab the extension last reported is a Short. A media session carries no such hint,
/// and he does not want Shorts counted as videos, so the URL is the only honest source.
static FRONT_IS_SHORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A song on YouTube Music. It is kept, and it is not a video: the YouTube page shows it in its own
/// songs section instead of counting it among the videos.
pub fn is_youtube_music_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    t == "youtube music"
        || t.contains("music.youtube.com")
        || [
            "- youtube music",
            "\u{2013} youtube music",
            "\u{2014} youtube music",
            "- يوتيوب ميوزيك",
        ]
        .iter()
        .any(|end| t.ends_with(end))
}

/// Titles an advertisement plays under, in the two languages his machine reports.
fn is_ad_title(title: &str) -> bool {
    let t = title.to_lowercase();
    ["advertisement", "ads by google", "sponsored", "إعلان"].iter().any(|m| t.contains(m))
}

/// A browser, as opposed to a media player of its own.
fn is_browser(id: &str) -> bool {
    ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"].iter().any(|b| id.contains(b))
}

/// Reads the media session that is playing, if there is one. Windows only.
#[cfg(windows)]
pub fn read_media() -> Result<Option<Snapshot>, String> {
    read_media_with(None)
}

/// Reads the playing session, with the site the extension last saw in front as extra evidence.
#[cfg(windows)]
pub fn read_media_with(front_host: Option<&str>) -> Result<Option<Snapshot>, String> {
    // The extension reports the tab in front; a Short is a URL under /shorts/ and nothing in the
    // media session says so.
    FRONT_IS_SHORT.store(
        front_host.map_or(false, |f| f.contains("/shorts/")),
        std::sync::atomic::Ordering::Relaxed,
    );
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let e = |x: windows::core::Error| x.to_string();
    let mgr = Mgr::RequestAsync().map_err(e)?.get().map_err(e)?;
    let sessions = mgr.GetSessions().map_err(e)?;
    let mut paused: Option<Snapshot> = None;
    for s in sessions {
        let id = s.SourceAppUserModelId().map_err(e)?.to_string();
        let props = s.TryGetMediaPropertiesAsync().map_err(e)?.get().map_err(e)?;
        let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
        let album = props.AlbumTitle().map(|t| t.to_string()).unwrap_or_default();
        let Some(source) = session_source_with(&id, &title, front_host) else { continue };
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
        let snap = Snapshot {
            source,
            artist: if artist.trim().is_empty() && source == "youtube" { "YouTube".to_string() } else { artist },
            title,
            album,
            playing,
            pos_ms,
        };
        if playing {
            return Ok(Some(snap));
        }
        if paused.is_none() {
            paused = Some(snap);
        }
    }
    Ok(paused)
}

#[cfg(not(windows))]
pub fn read_media() -> Result<Option<Snapshot>, String> {
    Ok(None)
}

#[cfg(not(windows))]
pub fn read_media_with(_front_host: Option<&str>) -> Result<Option<Snapshot>, String> {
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

    /// He asked for this in words: start a video, switch to another tab, leave the room, come back,
    /// and it still counts. Nothing in this layer ever sees a window title, so there is no such
    /// thing as "the tab went to the background": a minute of a playing session is a minute of
    /// video, and the row keeps growing while it plays.
    #[test]
    fn a_video_keeps_counting_with_no_window_in_front() {
        let mut s = Session::default();
        let playing = Snapshot {
            source: "youtube",
            artist: "Chan".into(),
            title: "A long video".into(),
            album: String::new(),
            playing: true,
            pos_ms: 0,
        };
        let mut last: Option<Write> = None;
        for i in 0..=12 {
            if let Some(w) = s.observe(1_000 + i * 5, Some(&playing)) {
                last = Some(w);
            }
        }
        let w = last.expect("a minute of playing is a row");
        assert_eq!(w.play.source, "youtube");
        assert_eq!(w.play.track, "A long video");
        assert_eq!(w.play.ms, 60_000, "sixty seconds of playing, counted in full");
    }

    /// The session decides, not the window in front, and the site comes from the session's own
    /// title. A YouTube page says so in its title; anything else gets its own bucket rather than
    /// being filed as a video.
    #[test]
    fn the_session_title_says_which_player_it_is() {
        assert_eq!(session_source("chrome.exe", "Song Name - YouTube"), Some("youtube"));
        assert_eq!(session_source("MSEdge", "A long mix \u{2013} YouTube"), Some("youtube"));
        assert_eq!(session_source("Mozilla.Firefox", "Lofi beats - YouTube Music"), Some("youtube"));
        assert_eq!(session_source("chrome.exe", "Some track | SoundCloud"), Some("other"));
        assert_eq!(session_source("vlc.exe", "Kind of Blue"), Some("other"));
        assert_eq!(
            session_source("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Track"),
            Some("spotify")
        );
        assert_eq!(session_source("chrome.exe", "   "), None, "a nameless session is not a play");
        assert_eq!(session_source("", "  "), None);
    }

    #[test]
    fn a_page_that_mentions_youtube_is_not_a_video() {
        // The rule used to be a substring search, so a Google Docs page about YouTube was stored as
        // a watch and showed up in his video count.
        assert!(!is_youtube_title("YouTube strategy - Google Docs"));
        assert!(!is_youtube_title("How to grow on YouTube"));
        assert_eq!(session_source("chrome.exe", "YouTube strategy - Google Docs"), Some("other"));
        assert_eq!(
            session_source_with("chrome.exe", "YouTube strategy - Google Docs", Some("docs.google.com")),
            Some("other")
        );
    }

    #[test]
    fn a_youtube_page_title_is_recognised() {
        for t in [
            "Never Gonna Give You Up - YouTube",
            "A long mix \u{2013} YouTube",
            "YouTube",
            "Song - YouTube Music",
            "فيديو - يوتيوب",
        ] {
            assert!(is_youtube_title(t), "{} is a YouTube page", t);
        }
        assert_eq!(session_source("chrome.exe", "Never Gonna Give You Up - YouTube"), Some("youtube"));
        // A browser session whose title carries no suffix, while the extension reports that the tab
        // in front is YouTube: the site is the signal, and no window has to be in front for it.
        assert_eq!(
            session_source_with("chrome.exe", "Some video", Some("youtube.com/watch?v=x")),
            Some("youtube")
        );
    }

    #[test]
    fn youtube_music_is_not_recorded_as_video() {
        // The source is YouTube either way; the kind is what keeps a song out of the video count.
        assert_eq!(session_source("chrome.exe", "Song - YouTube Music"), Some("youtube"));
        assert!(is_youtube_music_title("Song - YouTube Music"));
        assert!(!is_youtube_music_title("Song - YouTube"));
        assert!(!is_youtube_music_title("YouTube Music strategy - Google Docs"));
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

    /// A player that is neither Spotify nor YouTube gets a row of its own. Filing VLC under
    /// Spotify, or under videos, would print something untrue on his page.
    #[test]
    fn another_player_gets_its_own_row() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        let mut s = Session::default();
        let snap = Snapshot {
            source: "other",
            artist: "VLC".into(),
            title: "A record".into(),
            album: "Al".into(),
            playing: true,
            pos_ms: 0,
        };
        for i in 0..=8 {
            if let Some(w) = s.observe(3_000 + i * 5, Some(&snap)) {
                store(&conn, &w).unwrap();
            }
        }
        let (n, player, ms): (i64, String, i64) = conn
            .query_row("SELECT COUNT(*), MAX(player), MAX(ms_played) FROM other_media", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((n, player.as_str(), ms), (1, "VLC", 40_000));
        let videos: i64 = conn.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(videos, 0, "a player of its own is never a video");
        let plays: i64 = conn.query_row("SELECT COUNT(*) FROM spotify_plays", [], |r| r.get(0)).unwrap();
        assert_eq!(plays, 0, "and never a Spotify play either");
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
