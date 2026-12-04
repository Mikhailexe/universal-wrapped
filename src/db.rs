use rusqlite::{params, Connection};

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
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
        );",
    )
}

pub fn insert_sample(conn: &Connection, ts: i64, app: &str, title: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO samples (ts, app, title) VALUES (?1, ?2, ?3)",
        params![ts, app, title],
    )?;
    Ok(())
}
