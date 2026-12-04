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
    pub first: Option<String>,
    pub last: Option<String>,
}

/// One parsed watch entry.
struct Watch {
    video_id: String,
    watched_at: String, // RFC3339 UTC
    title: String,
    channel: String,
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
        first: None,
        last: None,
    };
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
                Some(w) => {
                    let changed = conn
                        .execute(
                            "INSERT OR IGNORE INTO youtube_watches (video_id, watched_at, title, channel, week)
                             VALUES (?1, ?2, ?3, ?4, ?5)",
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
                None => stats.skipped_bad += 1,
            }
        }
    }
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
            if lower.starts_with("watch-history")
                && (lower.ends_with(".json") || lower.ends_with(".html"))
            {
                out.push(p);
            }
        }
    }
}

/// Takeout JSON: [{"title":"Watched X","titleUrl":"...watch?v=ID",
/// "subtitles":[{"name":"Channel"}],"time":"2026-12-04T15:04:15.000Z", ...}, ...]
fn parse_json(text: &str) -> Vec<Option<Watch>> {
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let arr = match v.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    arr.iter()
        .map(|item| {
            let url = item.get("titleUrl").and_then(Value::as_str)?;
            let video_id = video_id_from_url(url)?;
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .strip_prefix("Watched ")
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                return None;
            }
            let channel = item
                .get("subtitles")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let time = item.get("time").and_then(Value::as_str)?;
            let watched_at = DateTime::parse_from_rfc3339(time).ok()?.format("%Y-%m-%dT%H:%M:%SZ").to_string();
            Some(Watch { video_id, watched_at, title, channel })
        })
        .collect()
}

/// Takeout HTML: repeated blocks of a video link, a channel link, then a
/// timestamp line, all inside one div.
fn parse_html(text: &str) -> Vec<Option<Watch>> {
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

fn parse_html_cell(cell: &str) -> Option<Watch> {
    let links = extract_links(cell);
    let (video_url, title) = links.first()?;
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
    let watched_at = parse_takeout_date(&date_line)?;
    Some(Watch {
        video_id,
        watched_at,
        title: decode_entities(title),
        channel: decode_entities(&channel),
    })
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

/// "Dec 4, 2026, 3:04:15 PM EET" -> RFC3339 UTC, reading the clock as local time.
fn parse_takeout_date(s: &str) -> Option<String> {
    // Drop a trailing timezone token ("EET", "GMT+2", ...); chrono cannot parse those.
    let body = match s.rsplit_once(' ') {
        Some((head, tz)) if tz.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '+' || c == '-' || c == ':') => head,
        _ => s,
    };
    let naive = NaiveDateTime::parse_from_str(body, "%b %e, %Y, %I:%M:%S %p").ok()?;
    let local = Local.from_local_datetime(&naive).earliest()?;
    Some(local.format("%Y-%m-%dT%H:%M:%SZ").to_string())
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
        assert_eq!(stats.inserted, 3);
        assert_eq!(stats.skipped_bad, 1); // the removed video
        let n: i64 = c.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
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
    fn takeout_date() {
        // Parsed as local time; only check shape, not the exact hour.
        let s = parse_takeout_date("Dec 4, 2026, 3:04:15 PM EET").unwrap();
        assert!(s.starts_with("2026-12-04T"), "got {}", s);
        assert!(parse_takeout_date("not a date").is_none());
    }
}
