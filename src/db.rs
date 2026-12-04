use rusqlite::{params, Connection};

/// Where the database lives. Order: explicit --db, WRAPPED_DB env var,
/// ./wrapped.db if it exists, a wrapped.db in a parent folder of the
/// executable (e.g. src-tauri/target/release/ -> project folder), else
/// ./wrapped.db (created on first use).
pub fn resolve_path(explicit: Option<&str>) -> String {
    if let Some(p) = explicit {
        return p.to_string();
    }
    if let Ok(p) = std::env::var("WRAPPED_DB") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    if std::path::Path::new("wrapped.db").exists() {
        return "wrapped.db".to_string();
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(|d| d.to_path_buf());
        for _ in 0..6 {
            match dir {
                Some(d) => {
                    let cand = d.join("wrapped.db");
                    if cand.exists() {
                        return cand.to_string_lossy().to_string();
                    }
                    dir = d.parent().map(|x| x.to_path_buf());
                }
                None => break,
            }
        }
    }
    "wrapped.db".to_string()
}

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    // The tracker and the dashboard can use the same file from two threads.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    init(&conn)?;
    Ok(conn)
}

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS samples (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,      -- unix seconds (UTC)
            app TEXT NOT NULL,        -- exe name, e.g. chrome.exe
            title TEXT NOT NULL       -- window title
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
            PRIMARY KEY (video_id, watched_at)
        );
        CREATE INDEX IF NOT EXISTS idx_youtube_watches_week ON youtube_watches(week);
        CREATE TABLE IF NOT EXISTS spotify_plays (
            ended_at TEXT NOT NULL,     -- RFC3339 UTC
            artist TEXT NOT NULL,
            track TEXT NOT NULL,
            album TEXT NOT NULL,
            ms_played INTEGER NOT NULL,
            week TEXT NOT NULL,
            PRIMARY KEY (ended_at, artist, track)
        );
        CREATE INDEX IF NOT EXISTS idx_spotify_plays_week ON spotify_plays(week);",
    )
}

pub fn insert_sample(conn: &Connection, ts: i64, app: &str, title: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO samples (ts, app, title) VALUES (?1, ?2, ?3)",
        params![ts, app, title],
    )?;
    Ok(())
}
