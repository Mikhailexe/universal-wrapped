//! Websites reported by the browser extension, and the ones the user keeps as sources.
//!
//! The extension cannot know how long a tab was open; it reports the site in front once a minute.
//! One report marks that minute as spent on that site, so the numbers are minutes with the site in
//! front, not stopwatch seconds. A minute where he switched away still counts as one, which is the
//! resolution the browser gives us.

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// http(s) only. Lower case, no `www.`, no port, no path. Anything local is refused.
/// True when an address belongs to the public internet. Everything else is refused before a request
/// is made: the machine itself, the local network, and the ranges reserved for something that is not
/// a website. Fetching an icon is the only time this app contacts a site it did not choose, so the
/// address is the thing that has to be checked.
fn public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))     // 100.64/10, carrier NAT
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)         // 192.0.0/24
                || (o[0] == 198 && (o[1] & 0xfe) == 18)            // 198.18/15, benchmarking
                || (o[0] == 192 && o[1] == 0 && o[2] == 2)         // 192.0.2/24, documentation
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)      // 198.51.100/24
                || (o[0] == 203 && o[1] == 0 && o[2] == 113))      // 203.0.113/24
        }
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00                     // fc00::/7, unique local
                || (seg[0] & 0xffc0) == 0xfe80                     // fe80::/10, link local
                || (seg[0] == 0x2001 && seg[1] == 0x0db8)          // documentation
                || v6.to_ipv4_mapped().map_or(false, |v4| !public_ip(std::net::IpAddr::V4(v4))))
        }
    }
}

/// Resolves a host and refuses it when any address it answers with is not public. A public name that
/// points at 127.0.0.1 or at the router is the same problem as typing that address directly.
fn host_resolves_public(host: &str) -> bool {
    use std::net::ToSocketAddrs;
    match (host, 443u16).to_socket_addrs() {
        Ok(addrs) => {
            let mut seen = false;
            for a in addrs {
                seen = true;
                if !public_ip(a.ip()) {
                    return false;
                }
            }
            seen
        }
        Err(_) => false,
    }
}

/// Where a redirect points, or None when it would leave the public internet. Every hop is checked,
/// not only the first: a public host can answer with a redirect to the machine itself.
fn redirect_target(current: &str, location: &str) -> Option<String> {
    let host = host_of(current)?;
    let next = resolve(&host, location.trim());
    let next_host = host_of(&next)?;
    if !host_resolves_public(&next_host) {
        return None;
    }
    Some(next)
}

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.trim();
    let rest = rest.strip_prefix("https://").or_else(|| rest.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?.trim();
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    // `[::1]:8080` wraps an IPv6 address in brackets; everything else ends at the port's colon.
    let host = match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => authority.split(':').next()?,
    }
    .trim()
    .to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    if host.is_empty() || host.contains(' ') {
        return None;
    }
    // A literal address is only kept when it is a public one.
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return if public_ip(ip) { Some(host) } else { None };
    }
    // A single label is a name on this machine or its local network, never a website.
    if !host.contains('.') {
        return None;
    }
    if host == "localhost" || host.starts_with("127.") || host == "0.0.0.0" {
        return None;
    }
    Some(host)
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// The extension sends the tab's title. On a YouTube watch page that title is
/// "Video title - YouTube", so the site name is dropped here: the line is about the video, and the
/// site is printed beside it anyway.
fn display_title(host: &str, url: &str, title: &str) -> String {
    let t = title.trim();
    let youtube = host == "youtube.com" || host == "m.youtube.com" || host == "music.youtube.com";
    if youtube && url.contains("/watch") {
        for suf in [" - YouTube Music", " - YouTube", " \u{2013} YouTube", " \u{2014} YouTube"] {
            if let Some(rest) = t.strip_suffix(suf) {
                return clip(rest.trim(), 200);
            }
        }
    }
    clip(t, 200)
}

/// The site the extension last reported, if it reported within `secs`. This is how the app knows a
/// browser media session is on YouTube even when the page title does not say so: the extension
/// reports the tab that is in front, and its URL is the site itself.
pub fn recent_host(conn: &Connection, now: i64, secs: i64) -> Option<String> {
    recent_url(conn, now, secs).map(|(h, _)| h)
}

/// The host and the full URL the extension last reported. The path matters as much as the host: a
/// YouTube Short lives under /shorts/, and that is the only way to know a Short is playing.
pub fn recent_url(conn: &Connection, now: i64, secs: i64) -> Option<(String, String)> {
    let since = (now - secs) / 60;
    conn.query_row(
        "SELECT host, COALESCE(url, '') FROM web_visits WHERE minute >= ?1 ORDER BY minute DESC LIMIT 1",
        params![since],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )
    .ok()
}

/// What a visit is filed under: the site itself, never the page. The path, the query string and the
/// page title are not needed to say where the time went, so they are not kept.
///
/// One exception, and it is deliberate: a YouTube Short is a separate kind in the stats, and the
/// path is the only thing that says a Short is playing. The marker keeps `/shorts` and nothing else,
/// so the video id and any query string are still dropped.
fn stored_url(host: &str, url: &str) -> String {
    let youtube = host == "youtube.com" || host == "m.youtube.com";
    if youtube && (url.contains("/shorts/") || url.ends_with("/shorts")) {
        return format!("https://{}/shorts", host);
    }
    format!("https://{}", host)
}

/// Records one report. Returns the host it was filed under, or None when the URL is not a website.
pub fn record(conn: &Connection, url: &str, _title: &str, ts: i64) -> Option<String> {
    let host = host_of(url)?;
    let minute = ts - ts.rem_euclid(60);
    conn.execute(
        "INSERT INTO web_visits (minute, host, url, title) VALUES (?1, ?2, ?3, '')
         ON CONFLICT(minute, host) DO UPDATE SET url = excluded.url, title = ''",
        params![minute, host, stored_url(&host, url)],
    )
    .ok()?;
    Some(host)
}

/// Reduces the browsing history collected before this rule existed to the same thing new rows keep:
/// the site, and a `/shorts` marker where there was one. The minute and the host are untouched, so
/// every site-minute total and every count stays exactly as it was. Returns how many rows changed.
pub fn scrub_history(conn: &Connection) -> usize {
    let rows: Vec<(i64, String, String, String)> = match conn.prepare(
        "SELECT minute, host, COALESCE(url, ''), COALESCE(title, '') FROM web_visits",
    ) {
        Ok(mut st) => match st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))) {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => return 0,
        },
        Err(_) => return 0,
    };
    let mut changed = 0;
    for (minute, host, url, title) in rows {
        let keep = stored_url(&host, &url);
        if keep == url && title.is_empty() {
            continue;
        }
        let ok = conn.execute(
            "UPDATE web_visits SET url = ?1, title = '' WHERE minute = ?2 AND host = ?3",
            params![keep, minute, host],
        );
        if ok.is_ok() {
            changed += 1;
        }
    }
    changed
}

fn valid_color(c: &str) -> bool {
    let c = c.trim();
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn add(conn: &Connection, host: &str, name: &str, color: &str) -> Result<(), String> {
    // A pasted link is fine: it is reduced to the same host the reports use.
    let raw = host.trim();
    let host = if raw.contains("://") {
        host_of(raw).ok_or_else(|| "That is not a website address.".to_string())?
    } else {
        let h = raw.to_ascii_lowercase();
        h.strip_prefix("www.").unwrap_or(&h).to_string()
    };
    if host.is_empty() || !host.contains('.') || host.contains(' ') || host.contains('/') {
        return Err("That is not a website address.".to_string());
    }
    let name = name.trim();
    let name = if name.is_empty() { host.clone() } else { clip(name, 40) };
    let color = color.trim().to_string();
    if !valid_color(&color) {
        return Err("Pick a colour like #8957e5.".to_string());
    }
    // Naming a site puts it back on the sheet, whatever he had hidden earlier.
    let _ = show(conn, &host);
    conn.execute(
        "INSERT INTO web_sites (host, name, color, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(host) DO UPDATE SET name = excluded.name, color = excluded.color",
        params![host, name, color, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Take a site off the sheet. The reports keep arriving and the visits stay; this only keeps the
/// host out of the lists, and it stays out until he puts it back.
pub fn remove(conn: &Connection, host: &str) -> Result<(), String> {
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err("Which site?".to_string());
    }
    conn.execute(
        "INSERT OR REPLACE INTO web_hidden (host, created_at) VALUES (?1, ?2)",
        params![host, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM web_sites WHERE host = ?1", params![host])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Put a site back on the sheet.
pub fn show(conn: &Connection, host: &str) -> Result<(), String> {
    conn.execute("DELETE FROM web_hidden WHERE host = ?1", params![host.trim().to_ascii_lowercase()])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// A stable colour per host, so a site he never named still prints in the same colour every time.
fn color_for(host: &str) -> &'static str {
    const PALETTE: [&str; 8] = [
        "#1db954", "#ff2d2d", "#8957e5", "#4c9dff", "#e8a33d", "#3dd6b5", "#e0526b", "#9aa7b8",
    ];
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in host.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    PALETTE[(h % PALETTE.len() as u64) as usize]
}

fn hidden_hosts(conn: &Connection) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT host FROM web_hidden") {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
            v = rows.flatten().collect();
        }
    }
    v
}

// --- favicons -------------------------------------------------------------------------------
//
// Fetched from the site itself, never from a third-party icon service, so the list of sites he
// tracks is not handed to anyone. One fetch per site, stored in the database, served to the page
// from there: opening the page never contacts the site again. If the fetch fails (offline, no icon,
// an HTML error page instead of an image) the letter tile stays.

const MAX_ICON_BYTES: usize = 200_000;

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some("image/x-icon");
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Some("image/jpeg");
    }
    let head = &bytes[..bytes.len().min(400)];
    let text = String::from_utf8_lossy(head);
    let t = text.trim_start_matches(['\u{feff}', ' ', '\n', '\r', '\t']);
    if t.starts_with("<svg") || (t.starts_with("<?xml") && t.contains("<svg")) {
        return Some("image/svg+xml");
    }
    if bytes.starts_with(b"RIFF") && bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let at = lower.find(&format!("{}=", name))?;
    let rest = &tag[at + name.len() + 1..];
    let rest = rest.trim_start();
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let body = &rest[1..];
        let end = body.find(quote)?;
        Some(body[..end].to_string())
    } else {
        let end = rest.find([' ', '>', '/']).unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

/// The first icon link in a page's HTML, if it declares one.
fn icon_href(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    for (idx, _) in lower.match_indices("<link") {
        let rest = &html[idx..];
        let end = match rest.find('>') {
            Some(e) => e,
            None => continue,
        };
        let tag = &rest[..end];
        let t = tag.to_lowercase();
        let is_icon = t.contains("rel=\"icon\"")
            || t.contains("rel='icon'")
            || t.contains("rel=icon")
            || t.contains("shortcut icon")
            || t.contains("apple-touch-icon");
        if !is_icon {
            continue;
        }
        if let Some(href) = attr(tag, "href") {
            if !href.trim().is_empty() && !href.starts_with("data:") {
                return Some(href.trim().to_string());
            }
        }
    }
    None
}

fn resolve(host: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("https://{}", rest)
    } else if href.starts_with('/') {
        format!("https://{}{}", host, href)
    } else {
        format!("https://{}/{}", host, href)
    }
}

fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut url = url.to_string();
    // Redirects are followed by hand, one hop at a time, so every destination is checked the same way
    // the first address is. A public site that redirects to 127.0.0.1 is the same attack as typing it.
    for _ in 0..4 {
        let host = host_of(&url).ok_or_else(|| format!("{} is not a public website", crate::logsafe::url_without_query(&url)))?;
        if !host_resolves_public(&host) {
            return Err(format!("{} resolves to an address that is not on the public internet", host));
        }
        let agent = ureq::builder()
            .timeout(std::time::Duration::from_secs(6))
            .redirects(0)
            .build();
        let call = agent.get(&url).set("User-Agent", "universal-wrapped/0.1 (favicon)").call();
        let resp = match call {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => {
                let loc = r.header("location").unwrap_or("").to_string();
                url = redirect_target(&url, &loc)
                    .ok_or_else(|| format!("{} redirects somewhere that is not public", host))?;
                continue;
            }
            // A transport error quotes the address it failed on, query string and all, so it is
            // scrubbed before it can reach the page or the log.
            Err(e) => return Err(crate::logsafe::scrub(&e.to_string())),
        };
        if (300..400).contains(&resp.status()) {
            let loc = resp.header("location").unwrap_or("").to_string();
            url = redirect_target(&url, &loc)
                .ok_or_else(|| format!("{} redirects somewhere that is not public", host))?;
            continue;
        }
        let mut buf = Vec::new();
        resp.into_reader()
            .take(MAX_ICON_BYTES as u64)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        return Ok(buf);
    }
    Err("too many redirects".to_string())
}

/// One fetch: the site's own /favicon.ico, then the icon its home page declares.
pub fn fetch_icon(host: &str) -> Result<(Vec<u8>, String), String> {
    let mut last = "no icon found".to_string();
    for url in [format!("https://{}/favicon.ico", host), format!("http://{}/favicon.ico", host)] {
        match get_bytes(&url) {
            Ok(bytes) if !bytes.is_empty() => {
                if let Some(mime) = sniff(&bytes) {
                    return Ok((bytes, mime.to_string()));
                }
                last = format!("{} is not an image", url);
            }
            Ok(_) => last = format!("{} was empty", url),
            Err(e) => last = format!("{}: {}", url, e),
        }
    }
    for url in [format!("https://{}/", host), format!("http://{}/", host)] {
        if let Ok(page) = get_bytes(&url) {
            let html = String::from_utf8_lossy(&page).to_string();
            if let Some(href) = icon_href(&html) {
                let icon_url = resolve(host, &href);
                if let Ok(bytes) = get_bytes(&icon_url) {
                    if let Some(mime) = sniff(&bytes) {
                        return Ok((bytes, mime.to_string()));
                    }
                }
                last = format!("{} did not return an image", icon_url);
            }
        }
    }
    Err(last)
}

/// Fetches the icon for a tracked site and stores it. Returns the mime type on success.
pub fn fetch_and_store(conn: &Connection, host: &str) -> Result<String, String> {
    let (bytes, mime) = fetch_icon(host)?;
    store_icon(conn, host, &bytes, &mime)?;
    Ok(mime)
}

pub fn store_icon(conn: &Connection, host: &str, bytes: &[u8], mime: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO web_icons (host, bytes, mime, fetched_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(host) DO UPDATE SET bytes = excluded.bytes, mime = excluded.mime, fetched_at = excluded.fetched_at",
        params![host, bytes, mime, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn icon(conn: &Connection, host: &str) -> Option<(Vec<u8>, String)> {
    conn.query_row(
        "SELECT bytes, mime FROM web_icons WHERE host = ?1",
        params![host.trim().to_ascii_lowercase()],
        |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?)),
    )
    .ok()
}

/// Tries the tracked sites that still have no icon. Runs at start and every few hours, so a fetch
/// that failed while the machine was offline fixes itself without the user doing anything.
pub fn backfill_icons(conn: &Connection) -> usize {
    let mut hosts: Vec<String> = Vec::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT host FROM web_sites WHERE host NOT IN (SELECT host FROM web_icons) ORDER BY created_at DESC LIMIT 20",
    ) {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
            hosts = rows.flatten().collect();
        }
    }
    let mut done = 0;
    for h in hosts {
        if fetch_and_store(conn, &h).is_ok() {
            done += 1;
        }
    }
    done
}

fn midnight(now: i64) -> i64 {
    use chrono::{Local, TimeZone};
    let dt = match Local.timestamp_opt(now, 0).single() {
        Some(d) => d,
        None => return now - now.rem_euclid(86400),
    };
    Local
        .from_local_datetime(&dt.date_naive().and_hms_opt(0, 0, 0).expect("midnight"))
        .single()
        .map(|d| d.timestamp())
        .unwrap_or_else(|| now - now.rem_euclid(86400))
}

fn minutes_since(conn: &Connection, from: i64) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let Ok(mut st) = conn.prepare("SELECT host, COUNT(*) FROM web_visits WHERE minute >= ?1 GROUP BY host") else {
        return out;
    };
    let Ok(rows) = st.query_map(params![from], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) else {
        return out;
    };
    for row in rows.flatten() {
        out.insert(row.0, row.1);
    }
    out
}

/// What the Sites card and the Data page need: every site the extension reported, and the ones he
/// took off the sheet so he can put them back. Reporting a site is enough to be tracked: a row in
/// web_sites only adds a chosen name and colour.
pub fn json(conn: &Connection) -> Value {
    let now = chrono::Local::now().timestamp();
    let today = minutes_since(conn, midnight(now));
    let week = minutes_since(conn, now - 7 * 86400);

    let hidden = hidden_hosts(conn);
    let mut named: Vec<(String, String, String)> = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT host, name, color FROM web_sites ORDER BY name") {
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        });
        if let Ok(rows) = rows {
            for (host, name, color) in rows.flatten() {
                if !hidden.contains(&host) {
                    named.push((host, name, color));
                }
            }
        }
    }
    // Every host the extension reported in the last week is tracked. Its own host is the name
    // until he types another one: that is the address he saw, not a guess at a brand.
    let mut extra: Vec<String> = week
        .keys()
        .filter(|h| !hidden.contains(h) && !named.iter().any(|n| &n.0 == *h))
        .cloned()
        .collect();
    extra.sort();
    for host in extra {
        named.push((host.clone(), host.clone(), color_for(&host).to_string()));
    }
    named.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));

    let mut sites: Vec<Value> = Vec::new();
    {
        {
            for (host, name, color) in named {
                let last: Option<i64> = conn
                    .query_row("SELECT MAX(minute) FROM web_visits WHERE host = ?1", params![host], |r| r.get(0))
                    .ok()
                    .flatten();
                let icon_at: Option<String> = conn
                    .query_row("SELECT fetched_at FROM web_icons WHERE host = ?1", params![host], |r| r.get(0))
                    .ok();
                sites.push(json!({
                    "host": host,
                    "name": name,
                    "color": color,
                    "today_minutes": today.get(&host).copied().unwrap_or(0),
                    "week_minutes": week.get(&host).copied().unwrap_or(0),
                    "last_seen_s_ago": last.map(|m| now - m),
                    "has_icon": icon_at.is_some(),
                    "icon_at": icon_at,
                }));
            }
        }
    }

    // The ones he took off the sheet, so the page can offer them back.
    let mut seen: Vec<(String, i64)> = hidden
        .iter()
        .map(|h| (h.clone(), week.get(h).copied().unwrap_or(0)))
        .collect();
    seen.sort_by(|a, b| b.1.cmp(&a.1));
    seen.truncate(12);

    // What the extension reported last, but only while it is still true: a report older than two
    // minutes is not "now", because the person may have closed the tab or walked away.
    let live = conn
        .query_row(
            "SELECT minute, host, url, title FROM web_visits ORDER BY minute DESC LIMIT 1",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
        )
        .ok()
        .filter(|(minute, _, _, _)| now - *minute < 120)
        .map(|(minute, host, url, title)| {
            // Page titles are no longer kept, so the line falls back to the site itself rather than
            // showing an empty space where a title used to be.
            let shown = display_title(&host, &url, &title);
            let shown = if shown.trim().is_empty() { host.clone() } else { shown };
            json!({
                "host": host,
                "url": url,
                "title": shown,
                "minute": minute,
                "age_s": now - minute,
            })
        });

    json!({
        "sites": sites,
        "now": live,
        "seen": seen.iter().map(|(h, n)| json!({"host": h, "week_minutes": n})).collect::<Vec<_>>(),
        "extension_reports": conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get::<_, i64>(0)).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_cleaned_up_and_local_pages_refused() {
        assert_eq!(host_of("https://www.YouTube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(host_of("http://kick.com/xqc").as_deref(), Some("kick.com"));
        assert_eq!(host_of("https://user:pw@Example.com:8443/x").as_deref(), Some("example.com"));
        assert_eq!(host_of("http://127.0.0.1:8787/"), None);
        assert_eq!(host_of("chrome://settings"), None);
        assert_eq!(host_of("about:blank"), None);
    }

    /// A fresh report is what the person has in front of them; an old one must never read as live.
    #[test]
    fn only_a_fresh_report_reads_as_now() {
        let schema = "CREATE TABLE web_visits (minute INTEGER NOT NULL, host TEXT NOT NULL, url TEXT, title TEXT, PRIMARY KEY (minute, host));
             CREATE TABLE web_sites (host TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created_at TEXT NOT NULL);";
        let now = chrono::Local::now().timestamp();

        let fresh = Connection::open_in_memory().unwrap();
        fresh.execute_batch(schema).unwrap();
        record(&fresh, "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "Never Gonna Give You Up - YouTube", now).unwrap();
        let v = json(&fresh);
        // The page title is no longer stored, so the line shows the site. A row collected before
        // that rule still shows its title: `display_title` is tested on its own below.
        assert_eq!(v["now"]["title"], "youtube.com", "{}", v);
        assert_eq!(v["now"]["host"], "youtube.com");
        let age = v["now"]["age_s"].as_i64().unwrap();
        assert!((0..120).contains(&age), "fresh report reported as {}s old", age);

        let stale = Connection::open_in_memory().unwrap();
        stale.execute_batch(schema).unwrap();
        record(&stale, "https://example.com/a", "Example", now - 300).unwrap();
        let v = json(&stale);
        assert!(v["now"].is_null(), "an old report read as live: {}", v);
    }

    #[test]
    fn a_report_marks_the_minute_and_repeats_do_not_double_count() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE web_visits (minute INTEGER NOT NULL, host TEXT NOT NULL, url TEXT, title TEXT, PRIMARY KEY (minute, host));
             CREATE TABLE web_sites (host TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created_at TEXT NOT NULL);
             CREATE TABLE web_hidden (host TEXT PRIMARY KEY, created_at TEXT NOT NULL);",
        )
        .unwrap();
        let ts = 1_800_000_000;
        assert_eq!(record(&conn, "https://github.com/x", "GitHub", ts).as_deref(), Some("github.com"));
        record(&conn, "https://github.com/y", "GitHub", ts + 20);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "two reports in the same minute are one minute");
        record(&conn, "https://github.com/z", "GitHub", ts + 61);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn an_icon_link_is_found_and_resolved() {
        let html = r#"<html><head><link rel="stylesheet" href="/a.css">
            <link rel="shortcut icon" href="/static/fav.ico"><link rel="icon" href="https://cdn.example/i.png"></head></html>"#;
        assert_eq!(icon_href(html).as_deref(), Some("/static/fav.ico"));
        assert_eq!(resolve("example.com", "/static/fav.ico"), "https://example.com/static/fav.ico");
        assert_eq!(resolve("example.com", "i.png"), "https://example.com/i.png");
        assert_eq!(resolve("example.com", "//cdn.example/i.png"), "https://cdn.example/i.png");
        assert!(icon_href("<html><head><title>x</title></head></html>").is_none());
        assert!(icon_href(r#"<link rel="icon" href="data:image/png;base64,AAA">"#).is_none());
    }

    #[test]
    fn host_of_rejects_private_ipv4() {
        for u in [
            "http://192.168.1.5/x",
            "http://10.0.0.1/",
            "http://172.16.4.4:8080/",
            "http://0.0.0.0/",
            "http://100.64.0.1/",
            "http://198.18.0.1/",
        ] {
            assert_eq!(host_of(u), None, "{} must not be fetched", u);
        }
        // A public literal is still a website.
        assert_eq!(host_of("http://93.184.216.34/favicon.ico"), Some("93.184.216.34".to_string()));
    }

    #[test]
    fn host_of_rejects_link_local_addresses() {
        // 169.254.169.254 is the cloud metadata service: the classic target of this kind of request.
        assert_eq!(host_of("http://169.254.169.254/latest/meta-data/"), None);
        assert_eq!(host_of("http://169.254.1.1/"), None);
        assert_eq!(host_of("http://[fe80::1]/"), None);
    }

    #[test]
    fn host_of_rejects_private_ipv6() {
        for u in ["http://[::1]/", "http://[fd00::1]/", "http://[fc00::1]/", "http://[::ffff:127.0.0.1]/"] {
            assert_eq!(host_of(u), None, "{} must not be fetched", u);
        }
    }

    #[test]
    fn icon_fetch_rejects_single_label_hosts() {
        assert_eq!(host_of("http://intranet/favicon.ico"), None);
        assert_eq!(host_of("http://router/"), None);
        assert_eq!(host_of("https://example.com/favicon.ico"), Some("example.com".to_string()));
    }

    #[test]
    fn icon_redirect_to_private_address_is_blocked() {
        // A public site answering with a redirect to the machine itself must not be followed, and
        // neither must one pointing at the local network.
        assert_eq!(redirect_target("https://example.com/", "http://127.0.0.1:8787/api/export"), None);
        assert_eq!(redirect_target("https://example.com/", "http://169.254.169.254/"), None);
        assert_eq!(redirect_target("https://example.com/", "//192.168.0.10/icon.png"), None);
        // A redirect that stays on the public internet is followed.
        let next = redirect_target("https://example.com/", "https://93.184.216.34/icon.png");
        assert_eq!(next, Some("https://93.184.216.34/icon.png".to_string()));
    }

    #[test]
    fn only_real_images_are_accepted() {
        assert_eq!(sniff(&[0x00, 0x00, 0x01, 0x00, 9]), Some("image/x-icon"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n0000"), Some("image/png"));
        assert_eq!(sniff(b"  <svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"), Some("image/svg+xml"));
        assert_eq!(sniff(b"<!doctype html><html>not found</html>"), None);
    }

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        c
    }

    #[test]
    fn record_stores_host_without_full_url() {
        let c = db();
        record(&c, "https://github.com/mikhail/universal-wrapped/pulls?q=is%3Aopen#files", "A page", 1_000_000).unwrap();
        let (url, title): (String, String) =
            c.query_row("SELECT url, title FROM web_visits", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(url, "https://github.com", "the path and the query string are not kept");
        assert_eq!(title, "", "the page title is not kept");
    }

    #[test]
    fn record_does_not_store_page_title() {
        let c = db();
        record(&c, "https://example.com/one", "First title", 1_000_000).unwrap();
        record(&c, "https://example.com/two", "Second title", 1_000_060).unwrap();
        let titles: Vec<String> = c
            .prepare("SELECT title FROM web_visits ORDER BY minute")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(titles, vec![String::new(), String::new()]);
    }

    #[test]
    fn a_shorts_marker_is_kept_without_the_video_id() {
        // The Shorts tab is its own kind, and the path is the only thing that says so. The video id
        // and the query string still go.
        let c = db();
        record(&c, "https://www.youtube.com/shorts/dQw4w9WgXcQ?feature=share", "clip", 1_000_000).unwrap();
        record(&c, "https://youtube.com/shorts/abc", "clip", 1_000_060).unwrap();
        let urls: Vec<String> = c
            .prepare("SELECT url FROM web_visits ORDER BY minute")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(urls, vec!["https://youtube.com/shorts".to_string(), "https://youtube.com/shorts".to_string()]);
    }

    #[test]
    fn existing_browser_history_is_scrubbed() {
        let c = db();
        c.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1000,'x.com','https://x.com/a?q=1','A secret page')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1060,'youtube.com','https://youtube.com/shorts/abc?t=3','clip')",
            [],
        )
        .unwrap();
        let changed = scrub_history(&c);
        assert_eq!(changed, 2);
        let rows: Vec<(String, String, String)> = c
            .prepare("SELECT host, url, title FROM web_visits ORDER BY minute")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(
            rows,
            vec![
                ("x.com".to_string(), "https://x.com".to_string(), String::new()),
                ("youtube.com".to_string(), "https://youtube.com/shorts".to_string(), String::new()),
            ]
        );
        // Running it again changes nothing and says so.
        assert_eq!(scrub_history(&c), 0);
    }

    #[test]
    fn scrubbing_preserves_visit_counts() {
        let c = db();
        for (minute, host, url, title) in [
            (1000, "x.com", "https://x.com/a?q=1", "one"),
            (1060, "x.com", "https://x.com/b", "two"),
            (1120, "github.com", "https://github.com/mikhail?tab=repos", "three"),
        ] {
            c.execute(
                "INSERT INTO web_visits (minute, host, url, title) VALUES (?1, ?2, ?3, ?4)",
                params![minute, host, url, title],
            )
            .unwrap();
        }
        let counts = |c: &Connection| -> Vec<(String, i64)> {
            let mut st = c.prepare("SELECT host, COUNT(*) FROM web_visits GROUP BY host ORDER BY host").unwrap();
            let v: Vec<(String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
            v
        };
        let before = counts(&c);
        scrub_history(&c);
        assert_eq!(counts(&c), before, "the site-minute totals have to survive the scrub");
        assert_eq!(before, vec![("github.com".to_string(), 1), ("x.com".to_string(), 2)]);
    }

    #[test]
    fn a_legacy_title_still_loses_the_site_name() {
        // Rows collected before titles stopped being stored keep theirs, and the YouTube suffix is
        // still dropped so the line is about the video.
        assert_eq!(
            display_title("youtube.com", "https://youtube.com/watch?v=x", "Never Gonna Give You Up - YouTube"),
            "Never Gonna Give You Up"
        );
        assert_eq!(display_title("github.com", "https://github.com/x", "Repo"), "Repo");
        assert_eq!(display_title("youtube.com", "https://youtube.com/watch?v=x", ""), "");
    }

    #[test]
    fn a_reported_site_is_tracked_and_a_hidden_one_can_come_back() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init(&conn).unwrap();
        let now = chrono::Utc::now().timestamp();
        record(&conn, "https://www.youtube.com/watch?v=x", "A video - YouTube", now).unwrap();
        let v = json(&conn);
        let hosts: Vec<&str> = v["sites"].as_array().unwrap().iter().filter_map(|s| s["host"].as_str()).collect();
        assert!(hosts.contains(&"youtube.com"), "a reported host is tracked without being named: {:?}", hosts);
        let row = v["sites"].as_array().unwrap().iter().find(|s| s["host"] == "youtube.com").unwrap().clone();
        assert_eq!(row["name"], "youtube.com");
        assert!(row["color"].as_str().unwrap().starts_with('#'));

        remove(&conn, "youtube.com").unwrap();
        let v = json(&conn);
        let hosts: Vec<&str> = v["sites"].as_array().unwrap().iter().filter_map(|s| s["host"].as_str()).collect();
        assert!(!hosts.contains(&"youtube.com"), "a hidden site is off the sheet");
        assert_eq!(v["seen"][0]["host"], "youtube.com", "and is offered back");
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "hiding is presentation only");

        show(&conn, "youtube.com").unwrap();
        let v = json(&conn);
        let hosts: Vec<&str> = v["sites"].as_array().unwrap().iter().filter_map(|s| s["host"].as_str()).collect();
        assert!(hosts.contains(&"youtube.com"), "and comes back when he asks");
    }

    #[test]
    fn adding_a_site_checks_the_colour_and_cleans_the_host() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE web_visits (minute INTEGER NOT NULL, host TEXT NOT NULL, url TEXT, title TEXT, PRIMARY KEY (minute, host));
             CREATE TABLE web_sites (host TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created_at TEXT NOT NULL);
             CREATE TABLE web_hidden (host TEXT PRIMARY KEY, created_at TEXT NOT NULL);",
        )
        .unwrap();
        assert!(add(&conn, "kick", "Kick", "#53fc18").is_err(), "not a domain");
        assert!(add(&conn, "kick.com", "Kick", "green").is_err(), "not a colour");
        add(&conn, "https://kick.com/xqc", "Kick", "#53fc18").expect("a pasted link is reduced to its host");
        add(&conn, "WWW.Kick.com", "Kick", "#53fc18").unwrap();
        let (host, name): (String, String) = conn
            .query_row("SELECT host, name FROM web_sites", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(host, "kick.com");
        assert_eq!(name, "Kick");
        remove(&conn, "Kick.com").unwrap();
        assert_eq!(json(&conn)["sites"].as_array().unwrap().len(), 0);
    }
}
