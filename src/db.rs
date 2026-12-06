use rusqlite::{params, Connection};
use std::path::PathBuf;

/// Where the database lives. One canonical file, so the app, the page and the command line can
/// never read different ones: `--db` when given, then `WRAPPED_DB`, then the user's data folder
/// (`%APPDATA%\UniversalWrapped\wrapped.db` on Windows).
///
/// The current folder and the folder around the executable are deliberately not searched. A
/// wrapped.db left in either place used to win over the real one, which switched a person to an
/// empty database without saying anything.
pub fn resolve_path(explicit: Option<&str>) -> String {
    if let Some(p) = explicit {
        return p.to_string();
    }
    if let Ok(p) = std::env::var("WRAPPED_DB") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    data_dir().unwrap_or_else(|| "wrapped.db".to_string())
}

/// The desktop app reads the same one file as everything else.
pub fn resolve_path_desktop() -> String {
    resolve_path(None)
}

fn data_dir() -> Option<String> {
    let base = std::env::var("APPDATA")
        .or_else(|_| std::env::var("XDG_DATA_HOME"))
        .or_else(|_| std::env::var("HOME").map(|h| format!("{}/.local/share", h)))
        .ok()?;
    let dir = std::path::Path::new(&base).join("UniversalWrapped");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("wrapped.db").to_string_lossy().to_string())
}

/// A wrapped.db this program is not using, sitting where an older version looked for it: in the
/// folder it was started from, or next to the executable. Reported on the page instead of being
/// silently preferred, because reading the wrong file looks exactly like losing all the data.
pub fn stray_databases(canonical: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |p: std::path::PathBuf| {
        let s = p.to_string_lossy().to_string();
        if s != canonical && p.exists() && !out.contains(&s) {
            out.push(s);
        }
    };
    if let Ok(cwd) = std::env::current_dir() {
        push(cwd.join("wrapped.db"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            push(d.join("wrapped.db"));
        }
    }
    // The folders a person actually leaves a downloaded or unzipped file in. Without these, a copy
    // sitting in Downloads is invisible to the app, and the split goes on without a word.
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let home = std::path::PathBuf::from(home);
        for sub in ["Downloads", "Desktop", "Documents", ""] {
            push(home.join(sub).join("wrapped.db"));
        }
    }
    out
}

/// How long a write waits for another writer before SQLite answers "busy". The tracker uses a
/// short one: a sample can be written on the next tick instead of stalling the loop.
pub const TRACKER_BUSY: std::time::Duration = std::time::Duration::from_secs(2);

/// True when SQLite refused a write only because another connection or another program holds the
/// file. Temporary by nature: the same write goes through once that lock is gone, so it must never
/// be reported to a person as a broken database.
pub fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy) | Some(rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// Runs one write, trying again while the answer is "busy". Used where losing the write would lose
/// a fact: a window sample, a video row. A real error is returned at once.
pub fn with_busy_retry<T>(tries: u32, mut f: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    let mut attempt = 0u32;
    loop {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                attempt += 1;
                if !is_busy(&e) || attempt >= tries.max(1) {
                    return Err(e);
                }
                std::thread::sleep(std::time::Duration::from_millis(25 * u64::from(attempt.min(8))));
            }
        }
    }
}

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    open_with_busy(path, std::time::Duration::from_secs(30))
}

pub fn open_with_busy(path: &str, busy: std::time::Duration) -> rusqlite::Result<Connection> {
    let mut attempt = 0u32;
    loop {
        match open_once(path, busy) {
            Ok(conn) => return Ok(conn),
            Err(e) => {
                // Two threads opening the same file at the same moment collide on the WAL switch,
                // and SQLite answers "database is locked" without waiting out the busy timeout.
                // The file is fine, so try again before reporting a failure: the desktop app opens
                // it from the server, the tracker and the sync threads at the same time.
                let busy = matches!(
                    e.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy) | Some(rusqlite::ErrorCode::DatabaseLocked)
                );
                if !busy || attempt >= 20 {
                    return Err(e);
                }
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(25 * u64::from(attempt.min(8))));
            }
        }
    }
}

fn open_once(path: &str, busy: std::time::Duration) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    // The tracker and the dashboard can use the same file from two threads.
    conn.busy_timeout(busy)?;
    // WAL: readers do not block the writer and the other way round; one import transaction
    // no longer freezes the dashboard or makes the tracker's writes fail.
    let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    conn.execute_batch("PRAGMA synchronous=NORMAL;")?;
    init(&conn)?;
    Ok(conn)
}

/// What a table is for. Export, delete and merge read this instead of keeping their own lists:
/// three lists that drifted apart is how browsing history ended up missing from the export.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableKind {
    /// Rows the app collected about the person: exported, deleted with their source, and merged
    /// from an older file.
    History,
    /// Settings the person made in the app. The same table holds the GitHub token, which is why it
    /// is never exported and never merged, and why a full delete clears it.
    Settings,
}

pub struct TableDef {
    pub name: &'static str,
    pub kind: TableKind,
}

/// Every table `init` creates, in one place. `database_table_registry_matches_schema` fails when
/// this and the schema disagree in either direction, so a table cannot quietly escape export,
/// delete and merge again. SQLite's own `sqlite_*` tables are never listed.
pub const TABLES: &[TableDef] = &[
    TableDef { name: "samples", kind: TableKind::History },
    TableDef { name: "github_events", kind: TableKind::History },
    TableDef { name: "github_commits", kind: TableKind::History },
    TableDef { name: "github_repos", kind: TableKind::History },
    TableDef { name: "github_repo_languages", kind: TableKind::History },
    TableDef { name: "github_sync", kind: TableKind::History },
    TableDef { name: "youtube_watches", kind: TableKind::History },
    TableDef { name: "spotify_plays", kind: TableKind::History },
    TableDef { name: "other_media", kind: TableKind::History },
    TableDef { name: "web_visits", kind: TableKind::History },
    TableDef { name: "web_sites", kind: TableKind::History },
    TableDef { name: "web_icons", kind: TableKind::History },
    TableDef { name: "web_hidden", kind: TableKind::History },
    TableDef { name: "app_names", kind: TableKind::History },
    TableDef { name: "app_settings", kind: TableKind::Settings },
];

/// The keys in `app_settings` that hold an encrypted secret rather than a preference. Named here
/// so the token is handled as a secret on purpose: it is the reason that table is never exported.
pub const SECRET_SETTING_KEYS: &[&str] = &[crate::secrets::KEY];

/// The tables that hold collected history, in schema order.
pub fn history_tables() -> Vec<&'static str> {
    TABLES.iter().filter(|t| t.kind == TableKind::History).map(|t| t.name).collect()
}

/// The tables that hold the person's own settings and secrets.
pub fn settings_tables() -> Vec<&'static str> {
    TABLES.iter().filter(|t| t.kind == TableKind::Settings).map(|t| t.name).collect()
}

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS samples (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,      -- unix seconds (UTC)
            app TEXT NOT NULL,        -- exe name, e.g. chrome.exe
            title TEXT NOT NULL,      -- window title
            source TEXT NOT NULL DEFAULT 'live' -- 'live' = this app's tracker, 'activitywatch' = imported history
        );
        CREATE INDEX IF NOT EXISTS idx_samples_ts ON samples(ts);
        CREATE TABLE IF NOT EXISTS github_events (
            id TEXT PRIMARY KEY,      -- GitHub event id
            kind TEXT NOT NULL,       -- PushEvent, PullRequestEvent, ...
            repo TEXT NOT NULL,       -- owner/name
            created_at TEXT NOT NULL, -- RFC3339 from GitHub (UTC)
            week TEXT NOT NULL        -- ISO week, e.g. 2026-W49
        );
        CREATE INDEX IF NOT EXISTS idx_github_events_week ON github_events(week);
        CREATE TABLE IF NOT EXISTS github_commits (
            repo TEXT NOT NULL,         -- owner/name
            sha TEXT NOT NULL,
            committed_at TEXT NOT NULL, -- RFC3339 from GitHub (UTC)
            week TEXT NOT NULL,         -- ISO week
            message TEXT NOT NULL,      -- first line, max 120 chars
            PRIMARY KEY (repo, sha)
        );
        CREATE INDEX IF NOT EXISTS idx_github_commits_week ON github_commits(week);
        CREATE TABLE IF NOT EXISTS github_repos (
            full_name TEXT PRIMARY KEY, -- owner/name
            private INTEGER NOT NULL,
            fork INTEGER NOT NULL,
            language TEXT,              -- primary language reported by GitHub
            stargazers INTEGER NOT NULL,
            pushed_at TEXT
        );
        CREATE TABLE IF NOT EXISTS github_repo_languages (
            repo TEXT NOT NULL,
            language TEXT NOT NULL,
            bytes INTEGER NOT NULL,
            PRIMARY KEY (repo, language)
        );
        CREATE TABLE IF NOT EXISTS github_sync (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            username TEXT NOT NULL,
            synced_at TEXT NOT NULL,
            mode TEXT NOT NULL          -- how the last sync ran (token / public)
        );
        CREATE TABLE IF NOT EXISTS youtube_watches (
            video_id TEXT NOT NULL,
            watched_at TEXT NOT NULL,   -- RFC3339 UTC (HTML imports read the Takeout clock as local time)
            title TEXT NOT NULL,
            channel TEXT NOT NULL,
            week TEXT NOT NULL,         -- ISO week
            kind TEXT NOT NULL DEFAULT 'video', -- 'video', 'song', 'ad' or 'activity'
            PRIMARY KEY (video_id, watched_at)
        );
        CREATE INDEX IF NOT EXISTS idx_youtube_watches_week ON youtube_watches(week);
        -- The import removes the live row a watch replaces, once per row; without this the delete
        -- scans the whole table for every one of them.
        CREATE INDEX IF NOT EXISTS idx_youtube_watches_at ON youtube_watches(watched_at);
        CREATE TABLE IF NOT EXISTS spotify_plays (
            ended_at TEXT NOT NULL,     -- RFC3339 UTC
            artist TEXT NOT NULL,
            track TEXT NOT NULL,
            album TEXT NOT NULL,
            ms_played INTEGER NOT NULL,
            week TEXT NOT NULL,
            PRIMARY KEY (ended_at, artist, track)
        );
        CREATE INDEX IF NOT EXISTS idx_spotify_plays_week ON spotify_plays(week);
        -- Anything else the Windows media session reports: a player of its own, or a site in a
        -- browser that is not YouTube. It gets its own table so it is never printed as a video.
        CREATE TABLE IF NOT EXISTS other_media (
            ended_at TEXT NOT NULL,     -- RFC3339 UTC
            player TEXT NOT NULL,       -- the session's artist line, or the player's name
            title TEXT NOT NULL,
            album TEXT NOT NULL,
            ms_played INTEGER NOT NULL,
            week TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'live',
            PRIMARY KEY (ended_at, player, title)
        );
        CREATE INDEX IF NOT EXISTS idx_other_media_week ON other_media(week);
        -- Websites the browser extension reports: one row per minute per site that was in front.
        CREATE TABLE IF NOT EXISTS web_visits (
            minute INTEGER NOT NULL,
            host TEXT NOT NULL,
            url TEXT,
            title TEXT,
            PRIMARY KEY (minute, host)
        );
        CREATE INDEX IF NOT EXISTS idx_web_visits_minute ON web_visits(minute);
        -- The sites he chose to keep, with the name and colour he gave them.
        -- Small key/value store for the app itself. The GitHub token lives here, encrypted.
        CREATE TABLE IF NOT EXISTS app_settings (
            key TEXT PRIMARY KEY,
            value BLOB NOT NULL
        );
        -- One icon per tracked site, fetched from the site itself and served from here.
        CREATE TABLE IF NOT EXISTS web_icons (
            host TEXT PRIMARY KEY,
            bytes BLOB NOT NULL,
            mime TEXT NOT NULL,
            fetched_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS web_sites (
            host TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        -- Sites he took off the sheet. The visits stay in the database; this only keeps the host
        -- out of every list until he puts it back.
        CREATE TABLE IF NOT EXISTS web_hidden (
            host TEXT PRIMARY KEY,
            created_at TEXT NOT NULL
        );
        -- The names he gave the apps the tracker sees, keyed by the raw app key the tracker wrote.
        -- No row means the built-in name is used.
        CREATE TABLE IF NOT EXISTS app_names (
            app TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL
        );",
    )?;
    // Columns added after the first release. A fresh file gets them here; an older file gets them
    // by ALTER, which SQLite cannot make conditional, so the check and the change must not race
    // with another thread or another process opening the same file.
    {
        let _guard = SCHEMA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Rows imported from ActivityWatch are marked so a re-import can replace them and they can
        // be told apart from what this app recorded itself.
        add_column_if_missing(conn, "samples", "source", "TEXT NOT NULL DEFAULT 'live'")?;
        // How long the stretch this row describes actually lasted. Rows the tracker writes leave it
        // empty: their length is the gap to the next sample, capped so a sleeping machine does not
        // read as time in front of a window. Imported history carries its own duration, because one
        // window event can be an hour and used to arrive as a single 30-second sample.
        add_column_if_missing(conn, "samples", "secs", "INTEGER")?;
        // 'live' = recorded by the local tracker, 'export' = from a Spotify export (older rows too).
        add_column_if_missing(conn, "spotify_plays", "source", "TEXT NOT NULL DEFAULT 'export'")?;
        // 'live' = recorded from the media session, 'export' = Takeout.
        add_column_if_missing(conn, "youtube_watches", "source", "TEXT NOT NULL DEFAULT 'export'")?;
        // What a stored row is: a video, a YouTube Music song, or something that was never a watch
        // (a search, an ad). Without it every stored row counted as a video.
        let had_kind = has_column(conn, "youtube_watches", "kind");
        add_column_if_missing(conn, "youtube_watches", "kind", "TEXT NOT NULL DEFAULT 'video'")?;
        // Browsing history used to keep the full URL and the page title of every visit. Both are
        // reduced once to the site, which is all the statistics use, and the app stops collecting
        // them from here on. The marker is why this does not scan the table on every open.
        let scrubbed: i64 = conn
            .query_row("SELECT COUNT(*) FROM app_settings WHERE key = 'web_visits_scrubbed'", [], |r| r.get(0))
            .unwrap_or(0);
        // Both one-time migrations rewrite rows in place and cannot be undone, so they run only
        // behind a full copy of the file, taken the same way the manual reclassify takes its copy.
        // Nothing is migrated when that copy cannot be made: the app says so instead of rewriting a
        // file that has no backup. An empty table has nothing to migrate, so a fresh install never
        // produces a backup, and the marker row plus the new column are what stop a second open
        // from backing up or migrating again.
        let visits: i64 = conn.query_row("SELECT COUNT(*) FROM web_visits", [], |r| r.get(0)).unwrap_or(0);
        let watches: i64 = conn.query_row("SELECT COUNT(*) FROM youtube_watches", [], |r| r.get(0)).unwrap_or(0);
        let needs_scrub = scrubbed == 0 && visits > 0;
        let needs_kind = !had_kind && watches > 0;
        if needs_scrub || needs_kind {
            match migrate_behind_a_backup(conn, needs_scrub, needs_kind, backup_before_migration) {
                Ok(_) => {
                    if let Ok(mut g) = MIGRATION_BACKUP_ERROR.lock() {
                        *g = None;
                    }
                }
                Err(e) => {
                    eprintln!("Nothing was migrated: {}", e);
                    if let Ok(mut g) = MIGRATION_BACKUP_ERROR.lock() {
                        *g = Some(e);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Why the one-time migration did not run, when the copy it needs could not be made. The page reads
/// this so the app can say it, instead of leaving the rows as they were and saying nothing.
static MIGRATION_BACKUP_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn migration_backup_error() -> Option<String> {
    MIGRATION_BACKUP_ERROR.lock().ok().and_then(|g| g.clone())
}

/// Runs the one-time migrations, but only once `backup` has made a full copy of the file. Kept as
/// its own function so the rule "no backup, no migration" is testable without a filesystem trick.
fn migrate_behind_a_backup<F>(conn: &Connection, scrub: bool, reclassify: bool, backup: F) -> Result<PathBuf, String>
where
    F: FnOnce(&Connection) -> Result<PathBuf, String>,
{
    let copy = backup(conn)?;
    if scrub {
        crate::sites::scrub_history(conn);
        let _ = conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('web_visits_scrubbed', x'31')",
            [],
        );
    }
    if reclassify {
        // Rows written before this column existed were all counted as videos, which is the bug he
        // hit: a 100k-row export showed up as 100k videos. Classified once, so he does not have to
        // re-import anything and nothing is deleted.
        let _ = crate::youtube::reclassify(conn);
    }
    Ok(copy)
}

/// Copies the database next to itself before a migration rewrites rows, named the way the manual
/// reclassify names its copy: `<file>.bak-YYYYMMDD-HHMMSS`. VACUUM INTO writes a complete copy even
/// though the live file runs in WAL mode, where the main file alone can be missing the newest
/// writes. The copy is kept; nothing deletes it.
fn backup_before_migration(conn: &Connection) -> Result<PathBuf, String> {
    use chrono::Local;
    let path = conn
        .path()
        .filter(|p| !p.is_empty())
        .ok_or("this database has no file to copy")?
        .to_string();
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut n = 0u32;
    let dest = loop {
        let name = if n == 0 { format!("{}.bak-{}", path, stamp) } else { format!("{}.bak-{}-{}", path, stamp, n) };
        if !PathBuf::from(&name).exists() {
            break name;
        }
        n += 1;
        if n > 1000 {
            return Err("cannot find a free name for the backup".to_string());
        }
    };
    conn.execute("VACUUM INTO ?1", [&dest])
        .map_err(|e| format!("could not copy the database to {} before migrating: {}", dest, e))?;
    Ok(PathBuf::from(dest))
}

/// Serializes the schema work in `init` inside this process.
static SCHEMA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Is that column already on that table?
fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    let sql = format!("SELECT COUNT(*) FROM pragma_table_info('{}') WHERE name=?1", table);
    conn.query_row(&sql, [column], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}

/// Adds a column only when it is not there yet, and treats "duplicate column name" as success:
/// another process may have added it between the check and the ALTER, which is not a failure.
fn add_column_if_missing(conn: &Connection, table: &str, column: &str, decl: &str) -> rusqlite::Result<()> {
    let sql = format!("SELECT COUNT(*) FROM pragma_table_info('{}') WHERE name=?1", table);
    let has: bool = conn.query_row(&sql, [column], |r| r.get::<_, i64>(0)).map(|n| n > 0)?;
    if has {
        return Ok(());
    }
    match conn.execute_batch(&format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, decl)) {
        Ok(()) => Ok(()),
        Err(e) if e.to_string().contains("duplicate column name") => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn insert_sample(conn: &Connection, ts: i64, app: &str, title: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO samples (ts, app, title, source) VALUES (?1, ?2, ?3, 'live')",
        params![ts, app, title],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The registry is the one place that says which tables the app owns. Three lists kept by hand
    /// is how browsing history ended up missing from the export and from a full delete, so this
    /// compares the registry with the file itself, in both directions: a table added to `init` and
    /// forgotten in the registry fails here, and so does a registry entry with no table behind it.
    /// The migrations rewrite rows in place and cannot be undone, so a full copy of the file has to
    /// exist first, holding the rows exactly as they were, and a second open must not make another.
    #[test]
    fn a_migration_backup_is_taken_before_the_scrub() {
        let dir = std::env::temp_dir().join(format!("uw-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dbp = dir.join("wrapped.db");
        let ps = dbp.to_str().unwrap();
        let c = open(ps).unwrap();
        c.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1700000000, 'example.com', 'https://example.com/a?q=secret', 'A page')",
            [],
        )
        .unwrap();
        // The marker is what a version before this change would not have written.
        c.execute("DELETE FROM app_settings WHERE key = 'web_visits_scrubbed'", []).unwrap();
        init(&c).unwrap();
        let url: String = c.query_row("SELECT url FROM web_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(url, "https://example.com", "the scrub ran");
        let baks: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".bak-"))
            .collect();
        assert_eq!(baks.len(), 1, "one backup, named the way the manual reclassify names it: {:?}", baks);
        assert!(baks[0].starts_with("wrapped.db.bak-"), "{:?}", baks);
        let b = Connection::open(dir.join(&baks[0])).unwrap();
        let before: String = b.query_row("SELECT url FROM web_visits", [], |r| r.get(0)).unwrap();
        assert!(before.contains("/a?q=secret"), "the backup has the rows as they were: {}", before);
        // Opening again must not scrub or back up a second time.
        init(&c).unwrap();
        let again = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".bak-"))
            .count();
        assert_eq!(again, 1, "a second open made another backup");
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// If the copy cannot be made, nothing is migrated: the rows stay exactly as they were and the
    /// app is told why, rather than rewriting a file that has no backup.
    #[test]
    fn a_failed_backup_stops_the_migration() {
        let dir = std::env::temp_dir().join(format!("uw-bak-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dbp = dir.join("wrapped.db");
        let c = open(dbp.to_str().unwrap()).unwrap();
        c.execute(
            "INSERT INTO web_visits (minute, host, url, title) VALUES (1700000001, 'example.com', 'https://example.com/b?q=secret', 'A page')",
            [],
        )
        .unwrap();
        let r = migrate_behind_a_backup(&c, true, false, |_| Err("the disk is full".to_string()));
        assert!(r.is_err(), "a migration without a backup has to fail");
        let url: String = c.query_row("SELECT url FROM web_visits", [], |r| r.get(0)).unwrap();
        assert!(url.contains("/b?q=secret"), "the rows were rewritten without a backup: {}", url);
        let marker: i64 = c.query_row("SELECT COUNT(*) FROM app_settings WHERE key = 'web_visits_scrubbed'", [], |r| r.get(0)).unwrap();
        assert_eq!(marker, 0, "the marker must not claim a scrub that never ran");
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn database_table_registry_matches_schema() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        let mut st = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
                 ORDER BY name",
            )
            .unwrap();
        let live: Vec<String> = st.query_map([], |r| r.get::<_, String>(0)).unwrap().flatten().collect();
        let mut registered: Vec<String> = TABLES.iter().map(|t| t.name.to_string()).collect();
        registered.sort();
        assert_eq!(registered, live, "the registry and the schema must name the same tables");

        for t in TABLES {
            assert!(!t.name.starts_with("sqlite_"), "{} is SQLite's own table, not ours", t.name);
            assert!(!t.name.trim().is_empty());
        }
        // The token is a named secret, not an ordinary row, and its table is settings, not history.
        assert!(SECRET_SETTING_KEYS.contains(&crate::secrets::KEY));
        assert!(settings_tables().contains(&"app_settings"));
        assert!(!history_tables().contains(&"app_settings"));
        assert_eq!(history_tables().len() + settings_tables().len(), TABLES.len());
    }

    /// The desktop app opens this file from several threads at once, and two openings that start
    /// together used to collide on the WAL switch: SQLite answers "database is locked" without
    /// waiting out the busy timeout, which on Windows turned a request into a 500. All must open.
    /// "Busy" is not "broken". The tracker has to tell them apart, so this is tested against a real
    /// locked file rather than a made-up error.
    #[test]
    fn a_locked_file_reports_busy_and_a_real_failure_does_not() {
        let dir = std::env::temp_dir().join(format!("wrapped-busy-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("busy.db");
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().to_string();
        let holder = open_with_busy(&p, std::time::Duration::from_millis(50)).unwrap();
        let other = open_with_busy(&p, std::time::Duration::from_millis(50)).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        holder.execute("INSERT INTO samples (ts, app, title) VALUES (1, 'a', 'b')", []).unwrap();
        let e = insert_sample(&other, 2, "a", "b").unwrap_err();
        assert!(is_busy(&e), "a write behind an open write transaction is busy, got {:?}", e);
        assert!(is_busy(&with_busy_retry(2, || insert_sample(&other, 3, "a", "b")).unwrap_err()));
        holder.execute_batch("COMMIT").unwrap();
        // Once the lock is gone the same write goes through: busy really was temporary.
        with_busy_retry(3, || insert_sample(&other, 4, "a", "b")).expect("the write must go through once the lock is gone");
        // A failure that is not a lock is not called busy.
        let e = other.execute("INSERT INTO samples (ts) VALUES (5)", []).unwrap_err();
        assert!(!is_busy(&e), "a constraint failure is a real one, not a busy one: {:?}", e);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn many_threads_can_open_a_fresh_file_at_once() {
        let dir = std::env::temp_dir().join(format!("wrapped-open-race-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("race.db");
        let _ = std::fs::remove_file(&path);
        let p = path.to_string_lossy().to_string();
        let mut handles = Vec::new();
        for _ in 0..8 {
            let p = p.clone();
            handles.push(std::thread::spawn(move || open(&p).is_ok()));
        }
        let results: Vec<bool> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let _ = std::fs::remove_file(&path);
        assert!(results.iter().all(|ok| *ok), "some opens failed: {:?}", results);
    }
}
