//! YouTube Takeout importer: watch history into the same SQLite file.
//!
//! Supports the two shapes Google gives you:
//! - watch-history.json (Takeout "JSON" format)
//! - watch-history.html (the default Takeout format, English locale:
//!   timestamps like "Dec 4, 2026, 3:04:15 PM EET" are read as local time)

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::path::Path;

use crate::util;

/// Rows per write transaction. Small enough that another writer waits milliseconds, large enough
/// that 11k rows is a few dozen transactions rather than 11k.
const BATCH_ROWS: usize = 200;

pub struct ImportStats {
    pub files: usize,
    pub rows_seen: usize,
    pub inserted: usize,
    /// Rows that were understood and are already in the database.
    pub present: usize,
    pub skipped_bad: usize,
    /// What the file looked like: "json array", "json lines", "html".
    pub format: String,
    /// Watched videos that carry no link (removed or private since).
    pub unlinked: usize,
    /// Rows that are activity but not a watch: searches, comments, page visits.
    pub not_watch: usize,
    /// One rejected row, so a failure names its own shape instead of only counting itself.
    pub bad_example: Option<String>,
    /// The file or folder the user picked, as they picked it.
    pub source: String,
    /// Entries left out on purpose: ads.
    pub filtered: usize,
    /// YouTube Music plays: songs, not videos, and counted on their own.
    pub songs: usize,
    /// Shorts: kept, and left out of every video number.
    pub shorts: usize,
    /// HTML dates whose time zone name was not recognised and were read as this PC's local time.
    pub assumed_local: usize,
    pub first: Option<String>,
    pub last: Option<String>,
}

/// One parsed watch entry.
#[derive(Clone)]
struct Watch {
    video_id: String,
    watched_at: String, // RFC3339 UTC
    title: String,
    channel: String,
    tz_assumed: bool,
}

/// What a row in a history file actually is. Google writes the verb into the row itself in every
/// export format, so this is the one signal the JSON path and the HTML path share, and both of them
/// classify with the function below instead of each keeping its own guess. Before this, the JSON
/// path stored every row that had a time: his 100,584-row export became 100,578 videos.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A video he watched.
    Video,
    /// A song on YouTube Music.
    Song,
    /// A Short. He does not want them counted as videos anywhere, so they are stored under their own
    /// kind and left out of every video number.
    Short,
    /// An advertisement Google played at him.
    Ad,
    /// Real activity, but not a watch: a search, a channel he opened, a page he visited.
    Activity,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Video => "video",
            Kind::Song => "song",
            Kind::Short => "short",
            Kind::Ad => "ad",
            Kind::Activity => "activity",
        }
    }
}

/// The verbs Google puts in front of a row that is activity rather than a video he watched. Lower
/// case for matching; the Arabic and the main European locales are here because his own history is
/// Arabic and a translated export must not fall through to "count it as a video".
const ACTIVITY_VERBS: &[&str] = &[
    "searched for ",
    "viewed ",
    "visited ",
    "بحثت عن ",
    "زيارة ",
    "vous avez recherché ",
    "gesucht nach ",
    "hai cercato ",
    "buscaste ",
];

/// Words that mark a row as an advertisement rather than something he chose to watch.
const AD_WORDS: &[&str] = &["from google ads", "google ads"];

/// A Short, in either export: Google writes the watch as youtube.com/shorts/<id>, which is the one
/// reliable signal and it survives every format.
pub fn is_short_url(url: &str) -> bool {
    url.contains("/shorts/")
}

/// An ad click leaves the row pointing at an advertising domain, not at a video.
fn is_ad_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    [
        "googleadservices.",
        "doubleclick.net",
        "googlesyndication.",
        "/aclk?",
        "google.com/pagead",
    ]
    .iter()
    .any(|m| u.contains(m))
}

/// The one classification both import paths use. `None` means "this looks like something he
/// watched", which is the only answer that stores a row as a video or a song.
pub fn classify(raw_title: &str, url: &str, ad_marker: bool) -> Option<Kind> {
    let lower = raw_title.to_lowercase();
    if ad_marker || is_ad_url(url) || AD_WORDS.iter().any(|m| lower.contains(m)) {
        return Some(Kind::Ad);
    }
    if ACTIVITY_VERBS.iter().any(|v| lower.trim_start().starts_with(v)) {
        return Some(Kind::Activity);
    }
    if is_short_url(url) {
        return Some(Kind::Short);
    }
    None
}

enum Entry {
    Ok(Watch),
    /// A watch with no link: the video was removed or made private after he watched it. Still a
    /// watch, and still counted, but it cannot be looked up, so it carries a stable made-up id.
    Unlinked(Watch),
    /// An ad: not a video the user chose.
    Filtered,
    /// A song on YouTube Music: kept, and counted with the songs rather than the videos.
    Music(Watch),
    /// A Short: kept, and left out of every video count.
    Short(Watch),
    /// A row that is activity but not a watch: a search, a comment, a page visit.
    NotAWatch,
    Bad,
}


/// Stores one watch and keeps the running counts. Shared by linked and unlinked rows.
fn record_watch(conn: &Connection, stats: &mut ImportStats, w: Watch, kind: Kind) -> Result<(), String> {
    if w.tz_assumed {
        stats.assumed_local += 1;
    }
    if kind == Kind::Song {
        stats.songs += 1;
    }
    if kind == Kind::Short {
        stats.shorts += 1;
        // An older build stored this same Short as a video, under a made-up id. Re-importing the
        // file marks it properly by replacing that row, so the old count corrects itself.
        let _ = conn.execute(
            "DELETE FROM youtube_watches WHERE watched_at = ?1 AND title = ?2 AND kind = 'video'",
            params![w.watched_at, w.title],
        );
    }
    // The tracker may already have recorded this watch from the media session. The import is the
    // more exact record, so the live row goes, the same rule Spotify uses.
    drop_live_duplicate(conn, &w.watched_at, &w.title);
    let changed = conn
        .execute(
            "INSERT OR IGNORE INTO youtube_watches (video_id, watched_at, title, channel, week, source, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, 'export', ?6)",
            params![w.video_id, w.watched_at, w.title, w.channel, util::iso_week(&w.watched_at), kind.as_str()],
        )
        .map_err(|e| e.to_string())?;
    stats.inserted += changed;
    if changed == 0 {
        stats.present += 1;
    }
    if stats.first.is_none() || Some(&w.watched_at) < stats.first.as_ref() {
        stats.first = Some(w.watched_at.clone());
    }
    if stats.last.is_none() || Some(&w.watched_at) > stats.last.as_ref() {
        stats.last = Some(w.watched_at.clone());
    }
    Ok(())
}

pub fn import_path(conn: &Connection, path: &str) -> Result<ImportStats, String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("No such file or folder: {}", path));
    }
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    if p.is_dir() {
        collect_history_files(p, &mut files);
        if files.is_empty() {
            return Err(format!(
                "No watch-history file found under {}. Expected something like Takeout/YouTube and YouTube Music/history/watch-history.html (or .json).",
                path
            ));
        }
    } else {
        files.push(p.to_path_buf());
    }

    let mut stats = ImportStats {
        files: 0,
        rows_seen: 0,
        inserted: 0,
        present: 0,
        skipped_bad: 0,
        unlinked: 0,
        not_watch: 0,
        format: String::new(),
        bad_example: None,
        source: String::new(),
        filtered: 0,
        songs: 0,
        shorts: 0,
        assumed_local: 0,
        first: None,
        last: None,
    };
    stats.source = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    // Two phases on purpose. The whole file is read and parsed first with no transaction open, so
    // the write lock is never held while parsing; then it is written in short batches. One
    // transaction around the whole thing (what this used to do) held the lock for the entire parse,
    // and the tracker's write behind it was refused with "database is locked".
    let _run = crate::progress::Running::start("reading");
    crate::progress::phase("reading");
    let mut parsed: Vec<Entry> = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f)
            .map_err(|e| format!("cannot read {}: {}", f.display(), e))?;
        // The format is read from the bytes, not from the file name: Takeout hands the same
        // history out as JSON, as JSON lines and as HTML, and a name-based guess drops the lot.
        let (watches, kind, example) = if looks_like_json(&text) {
            let (w, kind, ex) = parse_json(&text);
            (w, kind, ex)
        } else {
            let (w, ex) = parse_html(&text);
            (w, "html", ex)
        };
        if stats.format.is_empty() {
            stats.format = kind.to_string();
        } else if !stats.format.split(", ").any(|k| k == kind) {
            stats.format = format!("{}, {}", stats.format, kind);
        }
        if stats.bad_example.is_none() {
            stats.bad_example = example;
        }
        stats.files += 1;
        stats.rows_seen += watches.len();
        parsed.extend(watches);
    }
    if stats.rows_seen == 0 {
        return Err(format!(
            "Nothing in {} could be read as a YouTube history. It looked like {} to me. A Takeout watch history is either watch-history.json or watch-history.html inside \"YouTube and YouTube Music/history\".",
            stats.source, if stats.format.is_empty() { "something else".to_string() } else { stats.format.clone() }
        ));
    }
    // Write phase: one short transaction per batch, so the longest a writer can be shut out is the
    // time it takes to store a couple of hundred rows.
    crate::progress::phase("writing");
    crate::progress::rows(0, parsed.len());
    let mut done = 0usize;
    for chunk in parsed.chunks(BATCH_ROWS) {
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for w in chunk {
            match w {
                Entry::NotAWatch => stats.not_watch += 1,
                Entry::Filtered => stats.filtered += 1,
                Entry::Ok(w) => record_watch(conn, &mut stats, w.clone(), Kind::Video)?,
                Entry::Music(w) => record_watch(conn, &mut stats, w.clone(), Kind::Song)?,
                Entry::Short(w) => record_watch(conn, &mut stats, w.clone(), Kind::Short)?,
                Entry::Unlinked(w) => {
                    // Counted as a watch, and also named on its own, because a thousand of them in
                    // one export is worth knowing about and is not a failure.
                    stats.unlinked += 1;
                    record_watch(conn, &mut stats, w.clone(), Kind::Video)?;
                }
                Entry::Bad => stats.skipped_bad += 1,
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        done += chunk.len();
        crate::progress::rows(done, parsed.len());
    }
    Ok(stats)
}

/// What a pass over the rows already stored did.
pub struct Reclass {
    pub scanned: usize,
    pub videos: usize,
    pub songs: usize,
    pub ads: usize,
    pub activity: usize,
    pub shorts: usize,
    /// Plays that were filed under "other media" and belonged with the videos.
    pub moved_from_other: usize,
}

/// Runs the same classification over rows that are already stored, using what each row still
/// carries: its title. Nothing is deleted: a row that turns out not to be a watch is marked, so the
/// pages stop counting it and the decision can be undone. This is how a database that was filled
/// with searches and ads becomes honest again without asking anyone to re-import.
pub fn reclassify(conn: &Connection) -> Result<Reclass, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let rows: Vec<(String, String, String, String)> = conn
        .prepare("SELECT video_id, watched_at, title, kind FROM youtube_watches")
        .map_err(e)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut out =
        Reclass { scanned: rows.len(), videos: 0, songs: 0, ads: 0, activity: 0, shorts: 0, moved_from_other: 0 };
    let tx = conn.unchecked_transaction().map_err(e)?;
    {
        let mut stmt = tx
            .prepare("UPDATE youtube_watches SET kind = ?1 WHERE video_id = ?2 AND watched_at = ?3")
            .map_err(e)?;
        for (id, at, title, current) in rows {
            // A Short carries no trace in its stored title, so a row already known to be one keeps
            // its kind: this pass must never turn it back into a video.
            if current == "short" {
                out.shorts += 1;
                continue;
            }
            let kind = match classify(&title, "", false) {
                Some(Kind::Ad) => Kind::Ad,
                Some(Kind::Activity) => Kind::Activity,
                _ if title.to_lowercase().contains("youtube music") => Kind::Song,
                _ => Kind::Video,
            };
            match kind {
                Kind::Video => out.videos += 1,
                Kind::Song => out.songs += 1,
                Kind::Short => out.shorts += 1,
                Kind::Ad => out.ads += 1,
                Kind::Activity => out.activity += 1,
            }
            stmt.execute(params![kind.as_str(), id, at]).map_err(e)?;
        }
    }
    // Rows the live tracker filed under "other media" before it could tell a YouTube page from
    // any other browser tab. Under his rule those belong with the videos, so they are moved rather
    // than deleted: the play is kept, in the place it belongs.
    let moved = {
        let rows: Vec<(String, String, String, String)> = conn
            .prepare("SELECT ended_at, player, title, week FROM other_media")
            .map_err(e)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)?;
        let mut n = 0usize;
        for (ended_at, player, title, week) in rows {
            let looks_youtube = player.to_lowercase().contains("youtube")
                || title.to_lowercase().contains("youtube")
                || title.contains("يوتيوب");
            if !looks_youtube {
                continue;
            }
            let kind = if title.to_lowercase().contains("youtube music") { "song" } else { "video" };
            tx.execute(
                "INSERT OR IGNORE INTO youtube_watches (video_id, watched_at, title, channel, week, source, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'live', ?6)",
                params![
                    synthetic_id(&format!("{}{}", title, ended_at), &ended_at),
                    ended_at,
                    title,
                    player,
                    week,
                    kind
                ],
            )
            .map_err(e)?;
            tx.execute(
                "DELETE FROM other_media WHERE ended_at = ?1 AND player = ?2 AND title = ?3",
                params![ended_at, player, title],
            )
            .map_err(e)?;
            n += 1;
        }
        n
    };
    tx.commit().map_err(e)?;
    out.moved_from_other = moved;
    Ok(out)
}

pub struct YtSummary {
    pub total: i64,
    /// YouTube Music plays: songs, kept apart from the videos.
    pub songs: i64,
    /// (channel, watches)
    pub top_channels: Vec<(String, i64)>,
    /// (week, watches), most recent first
    pub weeks: Vec<(String, i64)>,
}

pub fn summary(conn: &Connection, weeks: usize, limit: usize) -> Result<YtSummary, String> {
    let e = |x: rusqlite::Error| x.to_string();
    // Videos only: a song or a search marked by the classifier is not a video he watched.
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video'", [], |r| r.get(0))
        .map_err(e)?;
    let songs: i64 = conn
        .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'song'", [], |r| r.get(0))
        .map_err(e)?;
    let mut stmt = conn
        .prepare(
            "SELECT channel, COUNT(*) FROM youtube_watches WHERE channel <> '' AND kind = 'video'
             GROUP BY channel ORDER BY 2 DESC, 1 LIMIT ?1",
        )
        .map_err(e)?;
    let top_channels: Vec<(String, i64)> = stmt
        .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut stmt = conn
        .prepare("SELECT week, COUNT(*) FROM youtube_watches WHERE kind = 'video' GROUP BY week ORDER BY week DESC LIMIT ?1")
        .map_err(e)?;
    let weeks_v: Vec<(String, i64)> = stmt
        .query_map(params![weeks as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    Ok(YtSummary { total, songs, top_channels, weeks: weeks_v })
}

/// Removes a live row for the same video within two minutes of an imported watch, so a watch is
/// never counted twice. Only live rows are touched.
const DUP_WINDOW_S: i64 = 120;

fn drop_live_duplicate(conn: &Connection, watched_at: &str, title: &str) {
    let Ok(t) = DateTime::parse_from_rfc3339(watched_at) else { return };
    let fmt = |d: DateTime<chrono::FixedOffset>| d.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let lo = fmt(t - chrono::Duration::seconds(DUP_WINDOW_S));
    let hi = fmt(t + chrono::Duration::seconds(DUP_WINDOW_S));
    let _ = conn.execute(
        "DELETE FROM youtube_watches WHERE source = 'live' AND title = ?1 AND watched_at BETWEEN ?2 AND ?3",
        params![title, lo, hi],
    );
}

fn collect_history_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_history_files(&p, out);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_lowercase();
            // Takeout translates file names (Arabic: "سجل المشاهدة"), so accept those too.
            let is_history = lower.starts_with("watch-history")
                || lower.starts_with("watch history")
                || lower.starts_with("سجل المشاهدة")
                || lower.starts_with("سجل مشاهدة");
            if is_history && (lower.ends_with(".json") || lower.ends_with(".html"))
            {
                out.push(p);
            }
        }
    }
}

/// Takeout JSON: [{"title":"Watched X","titleUrl":"...watch?v=ID",
/// "subtitles":[{"name":"Channel"}],"time":"2026-12-04T15:04:15.000Z", ...}, ...]
fn looks_like_json(text: &str) -> bool {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    t.starts_with('[') || t.starts_with('{')
}

/// Reads the shapes Google ships: one JSON array, one object per line, or a single object holding
/// the entries under "items". Returns the entries, the shape it found, and one rejected row, so a
/// file that is understood by nothing says what it looked like instead of only how many rows failed.
fn parse_json(text: &str) -> (Vec<Entry>, &'static str, Option<String>) {
    let mut out: Vec<Entry> = Vec::new();
    let mut example: Option<String> = None;

    fn take(items: &[Value], out: &mut Vec<Entry>, example: &mut Option<String>) {
        for it in items {
            let e = parse_json_item(it);
            if matches!(e, Entry::Bad) && example.is_none() {
                *example = Some(describe_item(it));
            }
            out.push(e);
        }
    }

    // Some exports carry a byte-order mark; serde refuses it, so strip it before anything else.
    let text = text.trim_start_matches('\u{feff}');
    let trimmed = text.trim_start();
    if trimmed.starts_with('[') {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(text) {
            take(&arr, &mut out, &mut example);
            return (out, "json array", example);
        }
    } else if trimmed.starts_with('{') {
        let mut lines = 0;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                lines += 1;
                match v.get("items").and_then(Value::as_array) {
                    Some(arr) => take(arr, &mut out, &mut example),
                    None => {
                        let e = parse_json_item(&v);
                        if matches!(e, Entry::Bad) && example.is_none() {
                            example = Some(describe_item(&v));
                        }
                        out.push(e);
                    }
                }
            }
        }
        if lines > 0 {
            let kind = if lines == 1 && out.len() > 1 { "json object" } else { "json lines" };
            return (out, kind, example);
        }
    }
    (out, "unreadable json", example)
}

/// The shape of one rejected row: its keys, and the two fields that decide everything.
fn describe_item(v: &Value) -> String {
    let Some(o) = v.as_object() else {
        return format!("not an object: {}", trunc(&v.to_string(), 60));
    };
    let mut keys: Vec<&str> = o.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let get = |k: &str| v.get(k).map(|x| trunc(&x.to_string(), 40)).unwrap_or_else(|| "-".into());
    format!("keys [{}] title {} time {}", keys.join(","), get("title"), get("time"))
}

fn trunc(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// Takeout writes the title as "Watched <title>" in the account's language, so the prefix is
/// removed when it is a known one and otherwise the title is kept whole.
const WATCH_PREFIXES: &[&str] = &["Watched ", "شاهدت ", "Gesehen: ", "Vu : ", "Visto: ", "Visualizzato: "];

fn strip_watch_prefix(t: &str) -> String {
    for p in WATCH_PREFIXES {
        if let Some(r) = t.strip_prefix(p) {
            return r.trim().to_string();
        }
    }
    t.trim().to_string()
}

fn parse_json_item(item: &Value) -> Entry {
    let url = item.get("titleUrl").and_then(Value::as_str).unwrap_or("");
    let header = item.get("header").and_then(Value::as_str).unwrap_or("");
    let products = item
        .get("products")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    let is_music = url.contains("music.youtube.com")
        || header.eq_ignore_ascii_case("YouTube Music")
        || products.contains("YouTube Music");
    let raw = item.get("title").and_then(Value::as_str).unwrap_or("");
    // The ad marker Google writes for a paid row: a "details" list such as
    // [{"name":"From Google Ads"}]. In this format it is the only thing that tells an ad from a
    // watch, so it is read before anything else is decided.
    let ad_marker = item.get("details").and_then(Value::as_array).map_or(false, |d| {
        d.iter().any(|x| {
            x.get("name")
                .and_then(Value::as_str)
                .map_or(false, |n| n.to_lowercase().contains("ads") || n.contains("إعلان"))
        })
    });
    // The row's own verb decides, exactly as it does on the HTML path. This is what was missing:
    // every row with a time used to become a video.
    let short = match classify(raw, url, ad_marker) {
        Some(Kind::Ad) => return Entry::Filtered,
        Some(Kind::Activity) => return Entry::NotAWatch,
        Some(Kind::Short) => true,
        _ => false,
    };
    let raw_title = strip_watch_prefix(raw);
    // Only a missing or unreadable time makes a row unreadable. Everything else Google ships is
    // still a watch: a removed video has no link, and a video Google has lost the title of carries
    // the URL as its title. Both are kept, under a stable id, instead of being counted as failures.
    let Some(time) = item.get("time").and_then(Value::as_str) else { return Entry::Bad };
    let Some(t) = DateTime::parse_from_rfc3339(time).ok() else { return Entry::Bad };
    let from_url = video_id_from_url(url);
    let video_id = from_url
        .clone()
        .unwrap_or_else(|| synthetic_id(&format!("{}{}", raw_title, url), time));
    let title = if raw_title.is_empty() || raw_title.starts_with("http") {
        match &from_url {
            Some(id) => format!("youtube.com/watch?v={}", id),
            None => String::new(),
        }
    } else {
        raw_title
    };
    let channel = item
        .get("subtitles")
        .and_then(Value::as_array)
        .and_then(|s| s.first())
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let w = Watch {
        video_id,
        watched_at: t.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        title,
        channel,
        tz_assumed: false,
    };
    if short {
        Entry::Short(w)
    } else if is_music {
        Entry::Music(w)
    } else {
        Entry::Ok(w)
    }
}

/// Takeout HTML: repeated blocks of a video link, a channel link, then a
/// timestamp line, all inside one div.
fn parse_html(text: &str) -> (Vec<Entry>, Option<String>) {
    // Google ships two HTML shapes: a plain list of watch cells, and a "My Activity" page where
    // every activity is its own <div class="outer-cell">. The second one also holds searches and
    // page visits, and watches whose video no longer carries a link, so the rows are walked as
    // rows and classified, not found by looking for a link.
    if text.contains("outer-cell") {
        let mut out = Vec::new();
        let mut example: Option<String> = None;
        let mut rest = text;
        while let Some(pos) = rest.find("outer-cell") {
            rest = &rest[pos + "outer-cell".len()..];
            let end = rest.find("outer-cell").unwrap_or(rest.len());
            let cell = &rest[..end];
            let e = parse_html_cell(cell, true);
            if matches!(e, Entry::Bad) && example.is_none() {
                example = Some(trunc(strip_tags(cell).trim(), 90));
            }
            out.push(e);
        }
        return (out, example);
    }
    let mut out = Vec::new();
    let mut example: Option<String> = None;
    let mut rest = text;
    while let Some(pos) = rest.find("watch?v=") {
        // Walk back to the start of this <a ...> tag.
        let tag_start = rest[..pos].rfind("<a ");
        let block_start = match tag_start {
            Some(s) => s,
            None => break,
        };
        // End of this history cell.
        let cell_end = rest[pos..].find("</div>").map(|e| pos + e).unwrap_or(rest.len());
        let cell = &rest[block_start..cell_end];
        let e = parse_html_cell(cell, false);
        if matches!(e, Entry::Bad) && example.is_none() {
            example = Some(trunc(strip_tags(cell).trim(), 90));
        }
        out.push(e);
        rest = &rest[cell_end..];
    }
    (out, example)
}

/// `strict` is set for the My Activity markup, where every row opens with a verb ("Watched a
/// video", "Searched for ...", "Viewed ..."). There a row that does not say it watched something is
/// not a watch even if it carries a video link, because a search carries one too. The older, plainer
/// markup has no verb at all, so it is read without that requirement.
fn parse_html_cell(cell: &str, strict: bool) -> Entry {
    // The caption block ("Products:", "Why is this here?") is furniture and carries its own links,
    // so the row body stops before it.
    let body = cell.split("mdl-typography--caption").next().unwrap_or(cell);
    let links = extract_links(body);
    let is_ad = cell.contains("From Google Ads");
    // A row is a watch only when it says he watched something. A search for a YouTube link is a
    // search, even though it carries a video URL.
    let row_text = strip_tags(&body.replace("<br>", "\n"));
    // The row's own verb decides, through the same classifier the JSON path uses, so a translated
    // export ("شاهدت", "بحثت عن") is read the same way as an English one.
    let first_line = row_text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    // His own export puts the title first and the verb on the next line ("Watched at 17:12"), so the
    // whole row is checked, not only its first line.
    let watched_action = WATCH_PREFIXES.iter().any(|p| first_line.starts_with(p))
        || first_line.to_lowercase().starts_with("watched")
        || row_text.contains("Watched")
        || row_text.contains("شاهدت");
    let is_search = matches!(classify(first_line, "", is_ad), Some(Kind::Activity));
    let has_watch_link = links
        .iter()
        .any(|(h, _)| h.contains("watch?v=") || h.contains("youtu.be/") || h.contains("/shorts/"));
    if !has_watch_link || is_search || (strict && !watched_action) {
        let text = row_text;
        if is_ad {
            return Entry::Filtered;
        }
        if !watched_action {
            // A search, a comment, a page visit: real activity, not a video he watched.
            return Entry::NotAWatch;
        }
        // He watched something and the row has no link: removed or made private since.
        let Some((watched_at, tz_assumed)) = date_from_cell(body) else { return Entry::NotAWatch };
        let title = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && *l != "Watched" && !l.starts_with("Watched at"))
            .map(|l| l.trim_start_matches("Watched").trim().to_string())
            .unwrap_or_default();
        let video_id = synthetic_id(&format!("{}{}", title, watched_at), &watched_at);
        return Entry::Unlinked(Watch { video_id, watched_at, title, channel: String::new(), tz_assumed });
    }
    let Some(w) = parse_html_cell_inner(body) else { return Entry::Bad };
    w
}

/// The timestamp of a history row: the first line after the links that reads as a date. Lines are
/// split on <br>, which the plain tag stripper drops without leaving a break behind.
fn date_from_cell(cell: &str) -> Option<(String, bool)> {
    let after = cell.rfind("</a>").map(|i| &cell[i + 4..]).unwrap_or(cell);
    let cleaned = after
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    let text = strip_tags(&cleaned);
    for line in text.lines().rev() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(r) = parse_takeout_date(l) {
            return Some(r);
        }
    }
    None
}

fn parse_html_cell_inner(cell: &str) -> Option<Entry> {
    let links = extract_links(cell);
    let (video_url, title) = links.first()?;
    if cell.contains("From Google Ads") {
        return Some(Entry::Filtered);
    }
    let is_music = video_url.contains("music.youtube.com");
    let video_id = video_id_from_url(video_url)?;
    let channel = links
        .iter()
        .find(|(href, _)| href.contains("/channel/") || href.contains("/@"))
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    let (watched_at, tz_assumed) = date_from_cell(cell)?;
    let w = Watch {
        video_id,
        watched_at,
        title: decode_entities(title),
        channel: decode_entities(&channel),
        tz_assumed,
    };
    if is_short_url(video_url) {
        Some(Entry::Short(w))
    } else if is_music {
        Some(Entry::Music(w))
    } else {
        Some(Entry::Ok(w))
    }
}

/// All (href, inner text) links in a fragment.
fn extract_links(s: &str) -> Vec<(String, String)> {
    let mut links = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find("<a ") {
    let after_a = &rest[a..];
        let href = after_a
            .find("href=\"")
            .and_then(|h| after_a[h + 6..].find('"').map(|e| after_a[h + 6..h + 6 + e].to_string()));
        let inner = after_a
            .find('>')
            .and_then(|g| after_a[g + 1..].find("</a>").map(|e| after_a[g + 1..g + 1 + e].to_string()));
        let end = after_a.find("</a>").map(|e| a + e + 4).unwrap_or(rest.len());
        if let (Some(h), Some(t)) = (href, inner) {
            links.push((h, t));
        }
        rest = &rest[end.min(rest.len())..];
    }
    links
}

/// A stable id for a row whose link is missing or in a shape we do not know: same title and time
/// always produce the same id, so re-importing the same file does not duplicate anything.
fn synthetic_id(title: &str, time: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in title.bytes().chain(time.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("h{:016x}", h)
}

fn video_id_from_url(url: &str) -> Option<String> {
    if let Some(pos) = url.find("/shorts/") {
        let id: String = url[pos + 8..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    let pos = url.find("watch?v=")?;
    let id: String = url[pos + 8..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

/// UTC offset in seconds for the zone names Takeout prints ("EET", "GMT+2", "UTC+02:00").
fn tz_offset_secs(tz: &str) -> Option<i64> {
    let t = tz.trim();
    match t {
        "UTC" | "GMT" | "Z" | "WET" => return Some(0),
        "EET" | "CEST" => return Some(2 * 3600),
        "EEST" | "MSK" => return Some(3 * 3600),
        "CET" | "BST" | "WEST" => return Some(3600),
        "EST" => return Some(-5 * 3600),
        "EDT" | "CDT" => return Some(-4 * 3600 - if t == "CDT" { 3600 } else { 0 }),
        "MST" => return Some(-7 * 3600),
        "MDT" | "PDT" => return Some(if t == "MDT" { -6 * 3600 } else { -7 * 3600 }),
        "PST" => return Some(-8 * 3600),
        _ => {}
    }
    let rest = t.strip_prefix("GMT").or_else(|| t.strip_prefix("UTC"))?;
    let (sign, digits) = match rest.chars().next()? {
        '+' => (1, &rest[1..]),
        '-' | '\u{2212}' => (-1, &rest[rest.chars().next()?.len_utf8()..]),
        _ => return None,
    };
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        None => (digits.parse::<i64>().ok()?, 0),
    };
    Some(sign * (h * 3600 + m * 60))
}

/// "Dec 4, 2026, 3:04:15 PM EET" -> (RFC3339 UTC, assumed_local). The zone name is used when it
/// is recognised; otherwise the clock is read as this PC's local time and the flag is set.
/// Takeout writes dates in the account's language. An Arabic account gets "٤ ديسمبر ٢٠٢٦، ٣:٠٤:١٥ م",
/// which the English format below cannot read at all, so the whole history used to come back as
/// unreadable rows. Digits and month names are normalised before anything else looks at the string.
fn normalize_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            _ => c,
        })
        .collect()
}

const AR_MONTHS: &[(&str, u32)] = &[
    ("يناير", 1), ("فبراير", 2), ("مارس", 3), ("أبريل", 4), ("ابريل", 4), ("مايو", 5),
    ("يونيو", 6), ("يوليو", 7), ("أغسطس", 8), ("اغسطس", 8), ("سبتمبر", 9),
    ("أكتوبر", 10), ("اكتوبر", 10), ("نوفمبر", 11), ("ديسمبر", 12),
];

fn month_from(token: &str) -> Option<u32> {
    if let Some((_, m)) = AR_MONTHS.iter().find(|(n, _)| *n == token) {
        return Some(*m);
    }
    let lower = token.to_lowercase();
    const EN: &[(&str, u32)] = &[
        ("jan", 1), ("feb", 2), ("mar", 3), ("apr", 4), ("may", 5), ("jun", 6),
        ("jul", 7), ("aug", 8), ("sep", 9), ("oct", 10), ("nov", 11), ("dec", 12),
    ];
    EN.iter().find(|(n, _)| lower.starts_with(n)).map(|(_, m)| *m)
}

/// Reads "Dec 4, 2026, 3:04:15 PM EET", "4 ديسمبر 2026، 3:04:15 م" and "4/12/2026, 15:04:15" by
/// picking the parts out of the line instead of matching one fixed format.
fn parse_tokens_date(s: &str) -> Option<(String, bool)> {
    let (mut day, mut year, mut month) = (None::<u32>, None::<u32>, None::<u32>);
    let (mut hms, mut pm, mut am) = (None::<(u32, u32, u32)>, false, false);
    let mut tz: Option<String> = None;
    for raw in s.split_whitespace() {
        let tok = raw.trim_matches(|c: char| c == ',' || c == '،' || c == '\u{060C}');
        if tok.is_empty() {
            continue;
        }
        if tok.contains(':') {
            let parts: Vec<&str> = tok.split(':').collect();
            let h: u32 = parts.first().and_then(|x| x.parse().ok())?;
            let mi: u32 = parts.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            let se: u32 = parts.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
            hms = Some((h, mi, se));
            continue;
        }
        match tok {
            "ص" | "AM" | "am" => { am = true; continue }
            "م" | "PM" | "pm" => { pm = true; continue }
            _ => {}
        }
        if let Some(m) = month_from(tok) {
            month = Some(m);
            continue;
        }
        if let Ok(n) = tok.parse::<u32>() {
            if n >= 1000 && year.is_none() {
                year = Some(n);
            } else if day.is_none() && (1..=31).contains(&n) {
                day = Some(n);
            } else if year.is_none() {
                year = Some(n);
            }
            continue;
        }
        if tz.is_none()
            && tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '+' || c == '-' || c == ':')
        {
            tz = Some(tok.to_string());
        }
    }
    let (d, mo, y) = (day?, month?, year?);
    let (mut h, mi, se) = hms?;
    if pm && h < 12 {
        h += 12;
    }
    if am && h == 12 {
        h = 0;
    }
    let naive = chrono::NaiveDate::from_ymd_opt(y as i32, mo, d)?.and_hms_opt(h, mi, se)?;
    if let Some(off) = tz.as_deref().and_then(tz_offset_secs) {
        let utc = naive - chrono::Duration::seconds(off);
        return Some((utc.format("%Y-%m-%dT%H:%M:%SZ").to_string(), false));
    }
    let local = Local.from_local_datetime(&naive).earliest()?;
    Some((local.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string(), true))
}

fn parse_takeout_date(s: &str) -> Option<(String, bool)> {
    let norm = normalize_digits(s).replace('\u{202f}', " ");
    if let Some(r) = parse_tokens_date(&norm) {
        return Some(r);
    }
    let (body, tz) = match norm.rsplit_once(' ') {
        Some((_, "AM" | "PM")) => (norm.as_str(), None),
        Some((head, tz)) if tz.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '+' || c == '-' || c == ':' || c == '\u{2212}') => (head, Some(tz)),
        _ => (norm.as_str(), None),
    };
    let naive = NaiveDateTime::parse_from_str(&body.replace('\u{202f}', " "), "%b %e, %Y, %I:%M:%S %p").ok()?;
    if let Some(off) = tz.and_then(tz_offset_secs) {
        let utc = naive - chrono::Duration::seconds(off);
        return Some((utc.format("%Y-%m-%dT%H:%M:%SZ").to_string(), false));
    }
    let local = Local.from_local_datetime(&naive).earliest()?;
    Some((local.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string(), true))
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(test)]
mod tests {
    use super::*;


    /// His export is HTML, so the same guarantee is proven on the HTML path: the right number of
    /// rows in, nothing duplicated on a second run, on a disposable file. The markup is Takeout's
    /// own shape ("Watched a video" cell, then the title link, the channel link and the date),
    /// including one search and one ad so the classification is exercised too.
    #[test]
    fn an_html_history_imports_once_and_a_second_run_only_dedupes() {
        let dir = std::env::temp_dir().join(format!("wrapped-import-html-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("html.db");
        let _ = std::fs::remove_file(&db);
        let dbp = db.to_string_lossy().to_string();
        let conn = crate::db::open_with_busy(&dbp, std::time::Duration::from_millis(50)).unwrap();
        let file = dir.join("watch-history.html");
        let mut html = String::from("<html><body>");
        for i in 0..500 {
            html.push_str(&format!(
                r#"<div class="outer-cell"><div class="content-cell">Watched a video<br><a href="https://www.youtube.com/watch?v=h{}">Video {}</a><br><a href="https://www.youtube.com/channel/c{}">Chan {}</a><br>Dec 1, 2026, 6:04:15 PM EET</div></div>"#,
                i, i, i, i
            ));
        }
        // A search is not a watch, and an ad is not a video he chose.
        html.push_str(r#"<div class="outer-cell"><div class="content-cell">Searched for <a href="https://www.youtube.com/watch?v=zzz">something</a><br>Dec 1, 2026, 7:00:00 PM EET</div></div>"#);
        // A real ad row carries no video link: that is how it is told apart from a watch.
        html.push_str(r#"<div class="outer-cell"><div class="content-cell"><a href="https://www.googleadservices.com/pagead/aclk?x=1">Something for sale</a><br><div class="mdl-typography--caption">From Google Ads</div><br>Dec 1, 2026, 8:00:00 PM EET</div></div>"#);
        html.push_str("</body></html>");
        std::fs::write(&file, html).unwrap();
        let path = file.to_string_lossy().to_string();

        let first = import_path(&conn, &path).expect("the file must import");
        assert_eq!(first.rows_seen, 502);
        assert_eq!(first.inserted, 500, "exactly the watches, once each: {:?}", (first.not_watch, first.filtered, first.skipped_bad));
        assert_eq!(first.not_watch, 1, "a search is activity, not a watch");
        assert_eq!(first.filtered, 1, "an ad is not a video he chose");
        let second = import_path(&conn, &path).expect("a second import must work");
        assert_eq!(second.inserted, 0, "a second run must not duplicate anything");
        assert_eq!(second.present, 500);
        let stored: i64 = conn.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, 500);
        let _ = std::fs::remove_file(&db);
    }

    /// The bug that started this: the import must not shut the tracker out of the database. A
    /// writer running beside a 4,000-row import loses nothing.
    #[test]
    fn a_writer_gets_in_between_the_import_batches() {
        let dir = std::env::temp_dir().join(format!("wrapped-import-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("import.db");
        let _ = std::fs::remove_file(&db);
        let dbp = db.to_string_lossy().to_string();
        let file = dir.join("watch-history.json");
        let mut rows = String::from("[");
        for i in 0..4000 {
            if i > 0 {
                rows.push(',');
            }
            rows.push_str(&format!(
                r#"{{"header":"YouTube","title":"Watched a video","titleUrl":"https://www.youtube.com/watch?v=v{}","time":"2026-01-01T10:00:00.000Z","subtitles":[{{"name":"Chan","url":"https://www.youtube.com/channel/c{}"}}]}}"#,
                i, i
            ));
        }
        rows.push(']');
        std::fs::write(&file, rows).unwrap();

        let importer = crate::db::open_with_busy(&dbp, std::time::Duration::from_millis(50)).unwrap();
        let writer = crate::db::open_with_busy(&dbp, std::time::Duration::from_millis(50)).unwrap();
        let path = file.to_string_lossy().to_string();
        let h = std::thread::spawn(move || import_path(&importer, &path).map(|s| s.inserted));

        let mut landed = 0;
        for i in 0..400 {
            if crate::db::with_busy_retry(20, || crate::db::insert_sample(&writer, 1_700_000_000 + i, "chrome.exe", "a video")).is_ok() {
                landed += 1;
            }
        }
        let inserted = h.join().unwrap().expect("the import must read its own file");
        assert_eq!(inserted, 4000);
        assert_eq!(landed, 400, "the tracker must not be refused while the import runs");
        let _ = std::fs::remove_file(&db);
    }

    use crate::db;

    #[test]
    fn json_import() {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let dir = std::env::temp_dir().join("wrapped-yt-json-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("watch-history.json");
        std::fs::write(&f, include_str!("../tests/fixtures/watch-history.json")).unwrap();
        let stats = import_path(&c, f.to_str().unwrap()).unwrap();
        assert_eq!(stats.files, 1);
        // Rick Astley, Fireship, the Arabic-titled one, and the removed video that has no URL:
        // that last one is still something he watched, so it is kept under a synthetic id.
        // Three videos, the removed video that has no URL, and the YouTube Music entry, which is
        // kept now that it is a song rather than dropped.
        assert_eq!(stats.inserted, 5);
        assert_eq!(stats.skipped_bad, 0);
        // The ad is left out, and the YouTube Music entry is kept as a song rather than a video.
        assert_eq!(stats.filtered, 1);
        assert_eq!(stats.songs, 1);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 4);
        let removed: i64 = c
            .query_row("SELECT COUNT(*) FROM youtube_watches WHERE video_id LIKE 'h%'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(removed, 1);
        let ar: String = c.query_row("SELECT title FROM youtube_watches WHERE video_id = 'abcdefghijk'", [], |r| r.get(0)).unwrap();
        assert_eq!(ar, "فيديو تجريبي");
        let title: String = c
            .query_row("SELECT title FROM youtube_watches WHERE video_id = 'dQw4w9WgXcQ'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Never Gonna Give You Up");
        // Re-import dedups.
        let stats2 = import_path(&c, f.to_str().unwrap()).unwrap();
        assert_eq!(stats2.inserted, 0);
    }

    #[test]
    fn html_import() {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let dir = std::env::temp_dir().join("wrapped-yt-html-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("watch-history.html");
        std::fs::write(&f, include_str!("../tests/fixtures/watch-history.html")).unwrap();
        let stats = import_path(&c, f.to_str().unwrap()).unwrap();
        assert_eq!(stats.inserted, 2);
        let channel: String = c
            .query_row("SELECT channel FROM youtube_watches WHERE video_id = 'dQw4w9WgXcQ'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(channel, "Rick Astley");
    }

    #[test]
    fn video_id() {
        assert_eq!(video_id_from_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1s").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(video_id_from_url("https://example.com/"), None);
    }

    #[test]
    fn takeout_date_uses_the_zone_name() {
        assert_eq!(parse_takeout_date("Dec 4, 2026, 3:04:15 PM EET").unwrap(), ("2026-12-04T13:04:15Z".to_string(), false));
        assert_eq!(parse_takeout_date("Dec 4, 2026, 3:04:15 PM GMT+2").unwrap(), ("2026-12-04T13:04:15Z".to_string(), false));
        assert_eq!(parse_takeout_date("Dec 4, 2026, 3:04:15 AM UTC-05:30").unwrap(), ("2026-12-04T08:34:15Z".to_string(), false));
        assert_eq!(parse_takeout_date("Dec 4, 2026, 3:04:15 PM GMT").unwrap().0, "2026-12-04T15:04:15Z");
        // Unknown zone name or none at all: read as local time and flagged.
        let (s, assumed) = parse_takeout_date("Dec 4, 2026, 3:04:15 PM XYZ").unwrap();
        assert!(assumed && s.starts_with("2026-12-0"), "got {}", s);
        let (_, assumed) = parse_takeout_date("Dec 4, 2026, 3:04:15 PM").unwrap();
        assert!(assumed);
        assert!(parse_takeout_date("not a date").is_none());
    }

    #[test]
    fn html_music_and_ads_are_filtered() {
        let html = r#"<div class="c"><a href="https://music.youtube.com/watch?v=musicmusic1">Song</a><br><a href="https://www.youtube.com/channel/UC1">Band</a><br>Dec 4, 2026, 3:04:15 PM EET</div>
<div class="c"><a href="https://www.youtube.com/watch?v=adadadadad1">Ad</a><br><a href="https://www.youtube.com/channel/UC2">Brand</a><br>From Google Ads<br>Dec 4, 2026, 3:05:15 PM EET</div>
<div class="c"><a href="https://www.youtube.com/watch?v=realrealrea">Real</a><br><a href="https://www.youtube.com/channel/UC3">Chan</a><br>Dec 4, 2026, 3:06:15 PM EET</div>"#;
        let (e, _ex) = parse_html(html);
        assert_eq!(e.len(), 3);
        // YouTube Music is a song now: kept, and counted with the songs, not the videos.
        assert!(matches!(e[0], Entry::Music(_)));
        assert!(matches!(e[1], Entry::Filtered));
        match &e[2] {
            Entry::Ok(w) => assert_eq!(w.watched_at, "2026-12-04T13:06:15Z"),
            _ => panic!("real video must be kept"),
        }
    }

    #[test]
    fn translated_file_names_are_found() {
        let dir = std::env::temp_dir().join("wrapped-yt-names-test/Takeout/history");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("سجل المشاهدة.json"), "[]").unwrap();
        let mut out = Vec::new();
        collect_history_files(dir.parent().unwrap(), &mut out);
        assert_eq!(out.len(), 1);
    }

    // --- the shapes Google actually ships, and the Arabic locale his account exports in ---

    #[test]
    fn arabic_html_dates_are_read() {
        // Takeout HTML for an Arabic account: Arabic-Indic digits, Arabic month, Arabic AM/PM.
        let html = r#"<div class="c"><a href="https://www.youtube.com/watch?v=arabicvid1">عنوان</a><br><a href="https://www.youtube.com/channel/UC1">قناة</a><br>٤ ديسمبر ٢٠٢٥، ٣:٠٤:١٥ م</div>"#;
        let (e, ex) = parse_html(html);
        assert!(ex.is_none(), "nothing should be rejected: {:?}", ex);
        assert_eq!(e.len(), 1);
        match &e[0] {
            Entry::Ok(w) => {
                assert_eq!(w.video_id, "arabicvid1");
                // The cell carries no zone name, so the clock time is kept and read as this
                // machine's local time. Assert the date and that flag, never a UTC hour: the
                // result depends on the time zone the tests run in.
                assert!(w.watched_at.starts_with("2025-12-04T"), "got {}", w.watched_at);
                assert!(w.tz_assumed, "a cell with no zone must be flagged");
            }
            _ => panic!("arabic row must be kept"),
        }
    }

    #[test]
    fn json_array_without_url_keeps_the_row() {
        // Google sometimes ships a row with a title and a time but no URL. It is a watch,
        // not a parse failure: it gets a stable synthetic id instead of being thrown away.
        let json = r#"[{"header":"YouTube","title":"Watched a video that has been removed","time":"2025-12-04T13:04:15.123Z"}]"#;
        let (e, kind, ex) = parse_json(json);
        assert_eq!(kind, "json array");
        assert!(ex.is_none(), "no row should be rejected: {:?}", ex);
        assert_eq!(e.len(), 1);
        match &e[0] {
            Entry::Ok(w) => assert!(w.video_id.starts_with('h')),
            _ => panic!("row must be kept"),
        }
    }

    #[test]
    fn json_lines_and_bare_array_both_read() {
        let lines = "{\"title\":\"Watched One\",\"time\":\"2025-12-04T13:04:15Z\",\"titleUrl\":\"https://www.youtube.com/watch?v=aaaaaaaaaaa\"}\n{\"title\":\"Watched Two\",\"time\":\"2025-12-05T13:04:15Z\",\"titleUrl\":\"https://www.youtube.com/watch?v=bbbbbbbbbbb\"}\n";
        let (e, kind, _) = parse_json(lines);
        assert_eq!(kind, "json lines");
        assert_eq!(e.len(), 2);
        assert!(matches!(e[0], Entry::Ok(_)));
    }

    #[test]
    fn a_rejected_row_is_described() {
        let json = r#"[{"title":"no time at all"},{"title":"Watched Fine","time":"2025-12-04T13:04:15Z","titleUrl":"https://www.youtube.com/watch?v=ccccccccccc"}]"#;
        let (e, _kind, ex) = parse_json(json);
        assert_eq!(e.len(), 2);
        assert!(matches!(e[0], Entry::Bad));
        let ex = ex.expect("a rejected row must come with an example");
        assert!(ex.contains("no time at all"), "example should show the row: {}", ex);
    }

    #[test]
    fn his_export_row_shape() {
        // The shape his own Takeout produced: day-first date, 24-hour clock, zone name, a
        // "Watched at" line between the title and the date, and the date line glued to it by <br>.
        let d = parse_takeout_date("3 Dec 2026, 19:12:46 EET").expect("day-first date must parse");
        assert_eq!(d.0, "2026-12-03T17:12:46Z");
        let cell = "<a href=\"https://www.youtube.com/watch?v=j7TR6neScMg\">عنوان</a><br>Watched at 17:12<br>3 Dec 2026, 19:12:46 EET<br></div>";
        match parse_html_cell(cell, true) {
            Entry::Ok(w) => assert_eq!(w.watched_at, "2026-12-03T17:12:46Z"),
            _ => panic!("his watch row must be kept"),
        }
        // A search that happens to carry a video link is a search, not a watch.
        let search = "Searched for <a href=\"https://youtu.be/n_2RhCnfxDE\">n_2RhCnfxDE</a><br>5 Dec 2026, 12:33:17 EET<br></div>";
        match parse_html_cell(search, true) {
            Entry::NotAWatch => {}
            _ => panic!("a search row must not be counted as a watch"),
        }
        // A watch whose video has no link left is still a watch.
        let gone = "Watched<br>Watched at 17:12<br>3 Dec 2026, 19:12:46 EET<br></div>";
        match parse_html_cell(gone, true) {
            Entry::Unlinked(w) => assert_eq!(w.watched_at, "2026-12-03T17:12:46Z"),
            _ => panic!("a watch with no link must be kept"),
        }
    }

    #[test]
    fn format_is_detected_from_bytes_not_from_the_name() {
        assert!(looks_like_json("  [ {\"a\":1} ]"));
        assert!(looks_like_json("{\"title\":\"x\"}"));
        assert!(!looks_like_json("<div class=\"c\">x</div>"));
    }

    /// The bug that turned his 100,584-row export into 100,578 videos: on the JSON path nothing but
    /// a missing time stopped a row from being stored. A search, an ad and a YouTube Music play are
    /// each told apart from a video now, using the row's own words.
    #[test]
    fn a_json_export_stores_only_what_he_watched() {
        let dir = std::env::temp_dir().join(format!("wrapped-json-classify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("classify.db");
        let _ = std::fs::remove_file(&db);
        let dbp = db.to_string_lossy().to_string();
        let conn = crate::db::open_with_busy(&dbp, std::time::Duration::from_millis(50)).unwrap();
        let file = dir.join("watch-history.json");
        let rows = r#"[
 {"header":"YouTube","title":"Watched a video","titleUrl":"https://www.youtube.com/watch?v=vid1","time":"2026-01-01T10:00:00.000Z","subtitles":[{"name":"Chan","url":"https://www.youtube.com/channel/c1"}]},
 {"header":"YouTube","title":"Watched a video","titleUrl":"https://www.youtube.com/watch?v=vid2","time":"2026-01-01T11:00:00.000Z"},
 {"header":"YouTube","title":"Searched for cats","time":"2026-01-01T12:00:00.000Z"},
 {"header":"YouTube","title":"Watched a video","titleUrl":"https://www.youtube.com/watch?v=ad9","time":"2026-01-01T13:00:00.000Z","details":[{"name":"From Google Ads"}]},
 {"header":"YouTube Music","title":"Watched a video","titleUrl":"https://music.youtube.com/watch?v=song1","time":"2026-01-01T14:00:00.000Z"}
]"#;
        std::fs::write(&file, rows).unwrap();
        let st = import_path(&conn, file.to_str().unwrap()).unwrap();
        assert_eq!(st.rows_seen, 5);
        assert_eq!(st.not_watch, 1, "a search is activity, not a video");
        assert_eq!(st.filtered, 1, "an ad is not a video he chose");
        assert_eq!(st.songs, 1, "a YouTube Music play is a song");
        assert_eq!(st.inserted, 3, "two videos and one song are kept, nothing else");
        let videos: i64 = conn
            .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(videos, 2, "the video count is the videos, not every row");
        let _ = std::fs::remove_file(&db);
    }

    /// What is already in his database can be made honest without a re-import and without deleting
    /// anything: a row that turns out not to be a watch is marked, and a play the tracker filed
    /// under "other media" because it could not tell YouTube apart is moved to where it belongs.
    #[test]
    fn reclassify_marks_what_was_never_a_watch_and_moves_youtube_out_of_other_media() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        for (id, at, title) in [
            ("a", "2026-01-01T00:00:00Z", "Searched for cats"),
            ("b", "2026-01-02T00:00:00Z", "A real video"),
            ("c", "2026-01-03T00:00:00Z", "A song - YouTube Music"),
        ] {
            conn.execute(
                "INSERT INTO youtube_watches (video_id, watched_at, title, channel, week, source, kind)
                 VALUES (?1, ?2, ?3, '', '2026-W01', 'export', 'video')",
                params![id, at, title],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO other_media (ended_at, player, title, album, ms_played, week, source)
             VALUES ('2026-01-04T00:00:00Z', 'Some channel - YouTube', 'A video he watched', '', 300000, '2026-W01', 'live')",
            [],
        )
        .unwrap();

        let r = reclassify(&conn).unwrap();
        assert_eq!(r.scanned, 3);
        assert_eq!(r.activity, 1, "the search is marked as activity");
        assert_eq!(r.videos, 1);
        assert_eq!(r.songs, 1);
        assert_eq!(r.moved_from_other, 1, "the YouTube row leaves other media");
        let videos: i64 = conn
            .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(videos, 2, "the real video and the one moved out of other media");
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM other_media", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "nothing YouTube stays in other media");
    }

    /// Shorts do not count. The signal is the URL in the export, which is the same in both formats.
    #[test]
    fn a_short_is_stored_apart_and_never_counted_as_a_video() {
        let dir = std::env::temp_dir().join(format!("wrapped-shorts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("shorts.db");
        let _ = std::fs::remove_file(&db);
        let dbp = db.to_string_lossy().to_string();
        let conn = crate::db::open_with_busy(&dbp, std::time::Duration::from_millis(50)).unwrap();
        let file = dir.join("watch-history.html");
        let html = r#"<html><body>
<div class="outer-cell"><div class="content-cell">Watched a video<br><a href="https://www.youtube.com/watch?v=longvideo1">A long video</a><br><a href="https://www.youtube.com/channel/c1">Chan</a><br>Dec 1, 2026, 6:04:15 PM EET</div></div>
<div class="outer-cell"><div class="content-cell">Watched a video<br><a href="https://www.youtube.com/shorts/shortid1">A short</a><br><a href="https://www.youtube.com/channel/c2">Chan</a><br>Dec 1, 2026, 6:05:15 PM EET</div></div>
</body></html>"#;
        std::fs::write(&file, html).unwrap();
        let st = import_path(&conn, file.to_str().unwrap()).unwrap();
        assert_eq!(st.inserted, 2, "both rows are kept");
        assert_eq!(st.shorts, 1, "one of them is a Short");
        let videos: i64 = conn
            .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'video'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(videos, 1, "the Short is not a video");
        let shorts: i64 = conn
            .query_row("SELECT COUNT(*) FROM youtube_watches WHERE kind = 'short'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(shorts, 1);
        let _ = std::fs::remove_file(&db);
    }
}
