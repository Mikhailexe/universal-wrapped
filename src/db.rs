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
        CREATE INDEX IF NOT EXISTS idx_samples_ts ON samples(ts);",
    )
}

pub fn insert_sample(conn: &Connection, ts: i64, app: &str, title: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO samples (ts, app, title) VALUES (?1, ?2, ?3)",
        params![ts, app, title],
    )?;
    Ok(())
}
