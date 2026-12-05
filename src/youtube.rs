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

pub struct ImportStats {
    pub files: usize,
    pub rows_seen: usize,
    pub inserted: usize,
    pub skipped_bad: usize,
    /// Entries left out on purpose: ads and YouTube Music plays.
    pub filtered: usize,
    /// HTML dates whose time zone name was not recognised and were read as this PC's local time.
    pub assumed_local: usize,
    pub first: Option<String>,
    pub last: Option<String>,
}

/// One parsed watch entry.
struct Watch {
    video_id: String,
    watched_at: String, // RFC3339 UTC
    title: String,
    channel: String,
    tz_assumed: bool,
}

enum Entry {
    Ok(Watch),
    /// Ad or YouTube Music: not a video the user watched.
    Filtered,
    Bad,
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
        skipped_bad: 0,
        filtered: 0,
        assumed_local: 0,
        first: None,
        last: None,
    };
    // One transaction per import: fast, and a crash leaves nothing half-written.
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for f in &files {
        let text = std::fs::read_to_string(f)
            .map_err(|e| format!("cannot read {}: {}", f.display(), e))?;
        let watches = if f.extension().map(|e| e == "json").unwrap_or(false) {
            parse_json(&text)
        } else {
            parse_html(&text)
        };
        stats.files += 1;
        for w in watches {
            stats.rows_seen += 1;
            match w {
                Entry::Filtered => stats.filtered += 1,
                Entry::Ok(w) => {
                    if w.tz_assumed {
                        stats.assumed_local += 1;
                    }
                    // The tracker may already have recorded this watch from the media session. The
                    // import is the more exact record, so the live row goes, the same rule Spotify uses.
                    drop_live_duplicate(conn, &w.watched_at, &w.title);
                    let changed = conn
                        .execute(
                            "INSERT OR IGNORE INTO youtube_watches (video_id, watched_at, title, channel, week, source)
                             VALUES (?1, ?2, ?3, ?4, ?5, 'export')",
                            params![w.video_id, w.watched_at, w.title, w.channel, util::iso_week(&w.watched_at)],
                        )
                        .map_err(|e| e.to_string())?;
                    stats.inserted += changed;
                    if stats.first.is_none() || Some(&w.watched_at) < stats.first.as_ref() {
                        stats.first = Some(w.watched_at.clone());
                    }
                    if stats.last.is_none() || Some(&w.watched_at) > stats.last.as_ref() {
                        stats.last = Some(w.watched_at.clone());
                    }
                }
                Entry::Bad => stats.skipped_bad += 1,
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(stats)
}

pub struct YtSummary {
    pub total: i64,
    /// (channel, watches)
    pub top_channels: Vec<(String, i64)>,
    /// (week, watches), most recent first
    pub weeks: Vec<(String, i64)>,
}

pub fn summary(conn: &Connection, weeks: usize, limit: usize) -> Result<YtSummary, String> {
    let e = |x: rusqlite::Error| x.to_string();
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0))
        .map_err(e)?;
    let mut stmt = conn
        .prepare(
            "SELECT channel, COUNT(*) FROM youtube_watches WHERE channel <> ''
             GROUP BY channel ORDER BY 2 DESC, 1 LIMIT ?1",
        )
        .map_err(e)?;
    let top_channels: Vec<(String, i64)> = stmt
        .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut stmt = conn
        .prepare("SELECT week, COUNT(*) FROM youtube_watches GROUP BY week ORDER BY week DESC LIMIT ?1")
        .map_err(e)?;
    let weeks_v: Vec<(String, i64)> = stmt
        .query_map(params![weeks as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    Ok(YtSummary { total, top_channels, weeks: weeks_v })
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
fn parse_json(text: &str) -> Vec<Entry> {
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let arr = match v.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    arr.iter().map(parse_json_item).collect()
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
    let Some(url) = item.get("titleUrl").and_then(Value::as_str) else { return Entry::Bad };
    if url.contains("music.youtube.com")
        || item.get("header").and_then(Value::as_str) == Some("YouTube Music")
    {
        return Entry::Filtered;
    }
    // Ads carry a "details" list such as [{"name":"From Google Ads"}].
    if item
        .get("details")
        .and_then(Value::as_array)
        .map_or(false, |d| d.iter().any(|x| x.get("name").and_then(Value::as_str).map_or(false, |n| n.to_lowercase().contains("ads") || n.contains("إعلان"))))
    {
        return Entry::Filtered;
    }
    let Some(video_id) = video_id_from_url(url) else { return Entry::Bad };
    let title = strip_watch_prefix(item.get("title").and_then(Value::as_str).unwrap_or(""));
    if title.is_empty() || title.starts_with("http") {
        return Entry::Bad;
    }
    let channel = item
        .get("subtitles")
        .and_then(Value::as_array)
        .and_then(|s| s.first())
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let Some(time) = item.get("time").and_then(Value::as_str) else { return Entry::Bad };
    let Some(t) = DateTime::parse_from_rfc3339(time).ok() else { return Entry::Bad };
    Entry::Ok(Watch { video_id, watched_at: t.format("%Y-%m-%dT%H:%M:%SZ").to_string(), title, channel, tz_assumed: false })
}

/// Takeout HTML: repeated blocks of a video link, a channel link, then a
/// timestamp line, all inside one div.
fn parse_html(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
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
        out.push(parse_html_cell(cell));
        rest = &rest[cell_end..];
    }
    out
}

fn parse_html_cell(cell: &str) -> Entry {
    let Some(w) = parse_html_cell_inner(cell) else { return Entry::Bad };
    w
}

fn parse_html_cell_inner(cell: &str) -> Option<Entry> {
    let links = extract_links(cell);
    let (video_url, title) = links.first()?;
    if video_url.contains("music.youtube.com") || cell.contains("From Google Ads") {
        return Some(Entry::Filtered);
    }
    let video_id = video_id_from_url(video_url)?;
    let channel = links
        .iter()
        .find(|(href, _)| href.contains("/channel/") || href.contains("/@"))
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    // The timestamp is the text after the last </a> in the cell.
    let after = cell.rfind("</a>").map(|i| &cell[i + 4..]).unwrap_or("");
    let date_line = strip_tags(after)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .last()?
        .to_string();
    let (watched_at, tz_assumed) = parse_takeout_date(&date_line)?;
    Some(Entry::Ok(Watch {
        video_id,
        watched_at,
        title: decode_entities(title),
        channel: decode_entities(&channel),
        tz_assumed,
    }))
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

fn video_id_from_url(url: &str) -> Option<String> {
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
fn parse_takeout_date(s: &str) -> Option<(String, bool)> {
    let (body, tz) = match s.rsplit_once(' ') {
        Some((_, "AM" | "PM")) => (s, None),
        Some((head, tz)) if tz.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '+' || c == '-' || c == ':' || c == '\u{2212}') => (head, Some(tz)),
        _ => (s, None),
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
        assert_eq!(stats.inserted, 3); // Rick Astley, Fireship, the Arabic-titled one
        assert_eq!(stats.skipped_bad, 1); // the removed video
        assert_eq!(stats.filtered, 2); // YouTube Music entry and the ad
        let n: i64 = c.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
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
        let e = parse_html(html);
        assert_eq!(e.len(), 3);
        assert!(matches!(e[0], Entry::Filtered));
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
}
