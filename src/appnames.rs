//! Friendly names for the apps the tracker sees.
//!
//! The tracker records whatever identifies the foreground window's process. On Windows that is
//! one of two things: a classic app's exe (`Code.exe`), or, for anything installed from the Store,
//! a package identity (`SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify`). Neither reads like a name,
//! and a Store app used to land as `ApplicationFrameHost.exe`, which is the window host, not the
//! app. This module turns both into a label, and lets the owner rename any of them: his name wins
//! over everything here.

use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// Names for the apps that show up most, keyed by the lowercased last segment of the raw key.
const KNOWN: &[(&str, &str)] = &[
    // Windows itself, and the processes Windows shows a window from.
    ("applicationframehost", "Windows app"),
    ("wwahost", "Windows app"),
    ("runtimebroker", "Windows shell"),
    ("shellexperiencehost", "Windows shell"),
    ("startmenuexperiencehost", "Start menu"),
    ("searchexperiencehost", "Windows Search"),
    ("searchhost", "Windows Search"),
    ("textinputhost", "Windows shell"),
    ("lockapp", "Lock screen"),
    ("systemsettings", "Settings"),
    ("settings", "Settings"),
    ("taskmgr", "Task Manager"),
    ("explorer", "File Explorer"),
    ("notepad", "Notepad"),
    ("windowsterminal", "Windows Terminal"),
    ("conhost", "Command Prompt"),
    ("cmd", "Command Prompt"),
    ("powershell", "PowerShell"),
    ("pwsh", "PowerShell"),
    ("windowscalculator", "Calculator"),
    ("calculator", "Calculator"),
    ("microsoft.windows.photos", "Photos"),
    ("photos", "Photos"),
    ("microsoft.zunemusic", "Media Player"),
    ("zunemusic", "Media Player"),
    ("microsoft.zunevideo", "Films & TV"),
    ("screenclippinghost", "Snipping Tool"),
    ("snippingtool", "Snipping Tool"),
    // Browsers.
    ("chrome", "Google Chrome"),
    ("msedge", "Microsoft Edge"),
    ("firefox", "Firefox"),
    ("brave", "Brave"),
    ("opera", "Opera"),
    ("vivaldi", "Vivaldi"),
    ("arc", "Arc"),
    // Work.
    ("code", "VS Code"),
    ("code - insiders", "VS Code Insiders"),
    ("devenv", "Visual Studio"),
    ("idea64", "IntelliJ IDEA"),
    ("pycharm64", "PyCharm"),
    ("webstorm64", "WebStorm"),
    ("goland64", "GoLand"),
    ("clion64", "CLion"),
    ("rider64", "Rider"),
    ("sublime_text", "Sublime Text"),
    ("zed", "Zed"),
    ("cursor", "Cursor"),
    ("winword", "Word"),
    ("excel", "Excel"),
    ("powerpnt", "PowerPoint"),
    ("outlook", "Outlook"),
    ("onenote", "OneNote"),
    ("acrord32", "Acrobat Reader"),
    ("acrobat", "Acrobat"),
    // Talk.
    ("slack", "Slack"),
    ("discord", "Discord"),
    ("teams", "Teams"),
    ("ms-teams", "Teams"),
    ("zoom", "Zoom"),
    ("telegram", "Telegram"),
    ("whatsapp", "WhatsApp"),
    ("whatsapp.root", "WhatsApp"),
    ("signal", "Signal"),
    // Media and making things.
    ("spotify", "Spotify"),
    ("spotifymusic", "Spotify"),
    ("vlc", "VLC"),
    ("mpv", "mpv"),
    ("wmplayer", "Windows Media Player"),
    ("obs64", "OBS Studio"),
    ("steam", "Steam"),
    ("steamwebhelper", "Steam"),
    ("epicgameslauncher", "Epic Games"),
    ("blender", "Blender"),
    ("godot", "Godot"),
    ("figma", "Figma"),
    ("photoshop", "Photoshop"),
    ("illustrator", "Illustrator"),
    ("afterfx", "After Effects"),
    ("premiere pro", "Premiere Pro"),
    ("gimp-2.10", "GIMP"),
    ("inkscape", "Inkscape"),
];

fn known(key: &str) -> Option<&'static str> {
    KNOWN.iter().find(|(k, _)| *k == key).map(|(_, n)| *n)
}

/// A title-cased version of a name nothing else knows: `my_app` -> `My App`, `OBS` stays `OBS`.
fn pretty(s: &str) -> String {
    let mut out = String::new();
    for word in s.split([' ', '_', '-']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let starts_lower = word.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false);
        if starts_lower {
            let mut cs = word.chars();
            if let Some(f) = cs.next() {
                out.push(f.to_ascii_uppercase());
                out.push_str(cs.as_str());
            }
        } else {
            out.push_str(word);
        }
    }
    if out.is_empty() {
        "Unknown".to_string()
    } else {
        out
    }
}

/// The name an app is shown under when the owner has not renamed it.
pub fn label(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return "Unknown".to_string();
    }
    // A package identity is `Name_publisherhash!AppId`; the name part is what matters.
    let pkg = raw.split('!').next().unwrap_or(raw);
    let pkg = match pkg.rsplit_once('_') {
        // The publisher hash is 13 lowercase letters and digits. Anything else is part of the name.
        Some((head, hash)) if hash.len() >= 8 && hash.chars().all(|c| c.is_ascii_alphanumeric()) => head,
        _ => pkg,
    };
    let stem = pkg
        .strip_suffix(".exe")
        .or_else(|| pkg.strip_suffix(".EXE"))
        .or_else(|| pkg.strip_suffix(".Exe"))
        .unwrap_or(pkg);
    // Only a package identity is dotted (`Microsoft.WindowsCalculator`). A plain name that happens
    // to contain a dot (`Figma.com`) is the name.
    let last = if raw.contains('!') { stem.rsplit('.').next().unwrap_or(stem) } else { stem };
    if last.is_empty() {
        return pretty(stem);
    }
    let key = last.to_ascii_lowercase();
    match known(&key) {
        Some(n) => n.to_string(),
        None => pretty(last),
    }
}

/// The names the owner gave, keyed by the raw app key.
pub fn overrides(conn: &Connection) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(mut st) = conn.prepare("SELECT app, name FROM app_names") else { return out };
    let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else { return out };
    for row in rows.flatten() {
        out.insert(row.0, row.1);
    }
    out
}

/// The name to show for a raw key: the owner's name if he set one, else the built-in label.
pub fn name_for(names: &HashMap<String, String>, raw: &str) -> String {
    match names.get(raw) {
        Some(n) if !n.trim().is_empty() => n.clone(),
        _ => label(raw),
    }
}

/// Saves a name for one app. An empty name clears it, so the built-in label comes back.
pub fn set(conn: &Connection, app: &str, name: &str) -> Result<(), String> {
    let app = app.trim();
    if app.is_empty() {
        return Err("Pick an app first.".to_string());
    }
    let name = name.trim();
    if name.is_empty() {
        conn.execute("DELETE FROM app_names WHERE app = ?1", params![app]).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let name: String = name.chars().take(40).collect();
    conn.execute(
        "INSERT INTO app_names (app, name, created_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(app) DO UPDATE SET name = excluded.name",
        params![app, name, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Seconds per raw app key in a window, with the same rule as the report and the screen page: a row
/// that carries its own length is counted at that length, so an imported stretch of ten minutes is
/// ten minutes and not thirty seconds. A row the tracker wrote has no length of its own, so it
/// counts for the gap to the next sample, capped at `max_gap`, which is what keeps a gap in tracking
/// from being credited to the app that was in front when it stopped.
pub fn seen(conn: &Connection, from_ts: i64, to_ts: i64, max_gap: i64) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare("SELECT ts, app, secs FROM samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, id")?;
    let mut totals: HashMap<String, i64> = HashMap::new();
    let mut prev: Option<(i64, String, Option<i64>)> = None;
    let mut rows = stmt.query(params![from_ts, to_ts])?;
    while let Some(r) = rows.next()? {
        let (ts, app, secs): (i64, String, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if let Some((pts, papp, psecs)) = prev.take() {
            let w = match psecs {
                Some(s) => s,
                None => (ts - pts).min(max_gap),
            };
            *totals.entry(papp).or_insert(0) += w.max(0);
        }
        prev = Some((ts, app, secs));
    }
    if let Some((_, papp, psecs)) = prev {
        *totals.entry(papp).or_insert(0) += psecs.unwrap_or(max_gap).max(0);
    }
    let mut v: Vec<(String, i64)> = totals.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(v)
}

/// The apps seen since `from_ts`, for the rename list on the data page.
pub fn json(conn: &Connection, from_ts: i64) -> Value {
    let names = overrides(conn);
    let mut rows = seen(conn, from_ts, i64::MAX, 30).unwrap_or_default();
    let total_secs: i64 = rows.iter().map(|(_, s)| *s).sum();
    let distinct = rows.len();
    rows.truncate(40);
    let apps: Vec<Value> = rows
        .iter()
        .map(|(key, secs)| {
            json!({
                "key": key,
                "name": name_for(&names, key),
                "auto": label(key),
                "secs": secs,
                "renamed": names.contains_key(key),
            })
        })
        .collect();
    json!({ "apps": apps, "total_secs": total_secs, "distinct": distinct })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_names_become_names() {
        assert_eq!(label("Code.exe"), "VS Code");
        assert_eq!(label("chrome.exe"), "Google Chrome");
        assert_eq!(label("ApplicationFrameHost.exe"), "Windows app");
        assert_eq!(label("Spotify.exe"), "Spotify");
    }

    #[test]
    fn package_identities_become_names() {
        assert_eq!(label("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(label("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "Calculator");
        assert_eq!(label("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
        assert_eq!(label("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), "Photos");
    }

    #[test]
    fn unknown_names_are_tidied_not_invented() {
        assert_eq!(label("my_tool.exe"), "My Tool");
        assert_eq!(label("Foo.BarBaz_q1w2e3r4t5y6u7!App"), "BarBaz");
        // A dotted name that is not a package identity is left alone.
        assert_eq!(label("Figma.com"), "Figma.com");
        assert_eq!(label("WINWORD.EXE"), "Word");
        assert_eq!(label("OBS.exe"), "OBS");
        assert_eq!(label(""), "Unknown");
        assert_eq!(label("   "), "Unknown");
        // A name with an underscore that is not a publisher hash keeps it.
        assert_eq!(label("my_app_name"), "My App Name");
    }

    #[test]
    fn his_name_wins_and_clears_back_to_the_label() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let mut names = overrides(&c);
        assert_eq!(name_for(&names, "Code.exe"), "VS Code");
        set(&c, "Code.exe", "Editor").unwrap();
        names = overrides(&c);
        assert_eq!(name_for(&names, "Code.exe"), "Editor");
        // Another key is untouched.
        assert_eq!(name_for(&names, "chrome.exe"), "Google Chrome");
        set(&c, "Code.exe", "  ").unwrap();
        names = overrides(&c);
        assert_eq!(name_for(&names, "Code.exe"), "VS Code");
        assert!(set(&c, "  ", "x").is_err());
    }

    #[test]
    fn seen_counts_seconds_with_the_same_cap() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        for (ts, app) in [(0, "Code.exe"), (10, "Code.exe"), (20, "chrome.exe"), (200, "chrome.exe")] {
            crate::db::insert_sample(&c, ts, app, "").unwrap();
        }
        let v = seen(&c, 0, 1000, 30).unwrap();
        // Code: 10 s + 10 s between its two samples. Chrome: the 180 s gap is capped at 30,
        // and its last sample carries the same capped tail.
        let get = |k: &str| v.iter().find(|(a, _)| a == k).map(|(_, s)| *s).unwrap();
        assert_eq!(get("Code.exe"), 20);
        assert_eq!(get("chrome.exe"), 60);
    }
    /// A row that carries its own length is counted at that length here too: an imported stretch of
    /// ten minutes is ten minutes on the Data page, not the 30-second cap that exists for a tracker
    /// row whose length is the gap to the next sample.
    #[test]
    fn seen_counts_an_imported_stretch_at_its_own_length() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        c.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (0, 'chrome.exe', '', 'activitywatch', 600)",
            [],
        )
        .unwrap();
        let v = seen(&c, 0, 1000, 30).unwrap();
        assert_eq!(v, vec![("chrome.exe".to_string(), 600)], "an imported stretch is its own length: {:?}", v);
    }

    /// And the cap still applies to the rows the tracker wrote, even with an imported row beside
    /// them: their length is the gap to the next sample, and a long gap means the tracker was off.
    #[test]
    fn seen_still_caps_a_tracker_row_beside_an_imported_one() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        crate::db::insert_sample(&c, 0, "Code.exe", "").unwrap();
        c.execute(
            "INSERT INTO samples (ts, app, title, source, secs) VALUES (200, 'chrome.exe', '', 'activitywatch', 600)",
            [],
        )
        .unwrap();
        let v = seen(&c, 0, 2000, 30).unwrap();
        let get = |k: &str| v.iter().find(|(a, _)| a == k).map(|(_, s)| *s).unwrap();
        assert_eq!(get("Code.exe"), 30, "a 200 s gap between tracker rows is capped: {:?}", v);
        assert_eq!(get("chrome.exe"), 600, "the imported row keeps its own length: {:?}", v);
    }
}
