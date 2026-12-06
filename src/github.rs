//! GitHub connector: imports activity (events, commits, repos, languages)
//! into the same SQLite file as the window tracker, then summarizes it.
//!
//! The token is read from the GITHUB_TOKEN environment variable only.
//! It is never stored in the database or written anywhere by this app.
//! Without a token, only public data is imported.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

use crate::util;

const API: &str = "https://api.github.com";
const UA: &str = "universal-wrapped/0.1";

/// GitHub serves at most 10 pages of 100 events, covering roughly the last 90 days.
const MAX_EVENT_PAGES: u32 = 10;
/// Cap on repo listing pages (100 per page).
const MAX_REPO_PAGES: u32 = 5;
/// Cap on commit listing pages per repo (100 per page).
const MAX_COMMIT_PAGES: u32 = 5;

pub struct GhError {
    pub status: Option<u16>,
    pub msg: String,
    /// Seconds GitHub asked us to wait (secondary rate limit), if it said so.
    pub retry_after: Option<u64>,
}

impl fmt::Display for GhError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.msg)
    }
}

/// Every failed request reports through here, so the message can never carry the token or the
/// query string of the address it failed on: the token is only ever sent in a header, and the
/// scrub is what keeps it out of the text even if a transport error quotes the URL back at us.
fn err(status: Option<u16>, msg: String) -> GhError {
    GhError { status, msg: crate::logsafe::scrub(&msg), retry_after: None }
}

pub struct Client {
    token: Option<String>,
    /// Where the token came from, for error messages.
    source: &'static str,
}

impl Client {
    /// Reads GITHUB_TOKEN from the environment, if set.
    pub fn from_env() -> Self {
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        Client { token, source: "GITHUB_TOKEN" }
    }

    /// A client with a token typed in the app (kept in memory for this sync only).
    pub fn with_token(token: Option<String>) -> Self {
        Client { token, source: "the token you entered" }
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    /// GET with one polite retry: when GitHub's secondary rate limit says "Retry-After: N" with a
    /// short N, wait and try again (up to 2 times); a long wait becomes a clear error.
    fn get(&self, path: &str) -> Result<Value, GhError> {
        let mut tries = 0;
        loop {
            match self.get_once(path) {
                Err(e) if e.retry_after.map_or(false, |s| s <= 60) && tries < 2 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_secs(e.retry_after.unwrap_or(1) + 1));
                }
                other => return other,
            }
        }
    }

    fn get_once(&self, path: &str) -> Result<Value, GhError> {
        let url = format!("{}{}", API, path);
        let mut req = ureq::get(&url)
            .set("User-Agent", UA)
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28")
            .timeout(std::time::Duration::from_secs(30));
        if let Some(t) = &self.token {
            req = req.set("Authorization", &format!("Bearer {}", t));
        }
        match req.call() {
            Ok(resp) => {
                let body = resp
                    .into_string()
                    .map_err(|e| err(None, format!("read failed for {}: {}", path, e)))?;
                serde_json::from_str(&body)
                    .map_err(|e| err(None, format!("bad JSON from {}: {}", path, e)))
            }
            Err(ureq::Error::Status(code, resp)) => {
                if code == 403 || code == 429 {
                    if let Some(secs) = resp.header("retry-after").and_then(|r| r.trim().parse::<u64>().ok()) {
                        return Err(GhError {
                            status: Some(code),
                            msg: crate::logsafe::scrub(&format!("GitHub asked to slow down (HTTP {}, secondary rate limit): wait {} seconds and sync again. Data fetched so far is kept.", code, secs)),
                            retry_after: Some(secs),
                        });
                    }
                    let remaining = resp.header("x-ratelimit-remaining").unwrap_or("");
                    if remaining == "0" {
                        let when = resp
                            .header("x-ratelimit-reset")
                            .and_then(|r| r.parse::<i64>().ok())
                            .and_then(DateTime::from_timestamp_secs)
                            .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
                            .unwrap_or_else(|| "later".to_string());
                        return Err(err(
                            Some(code),
                            format!(
                                "GitHub rate limit reached (HTTP {}). Try again after {}. Limits: 5,000 requests/hour with a token, 60/hour per IP without.",
                                code, when
                            ),
                        ));
                    }
                }
                if code == 401 && self.token.is_some() {
                    return Err(err(
                        Some(code),
                        format!("GitHub rejected {} (HTTP 401). Check it is still valid.", self.source),
                    ));
                }
                if code == 404 {
                    return Err(err(
                        Some(code),
                        format!("GitHub returned HTTP 404 for {}. Is the username spelled right?", path),
                    ));
                }
                // 409 (empty repo) and anything else: caller decides.
                Err(err(Some(code), format!("GitHub returned HTTP {} for GET {}", code, path)))
            }
            Err(e) => Err(err(None, format!("request failed for {}: {}", path, e))),
        }
    }

    /// Username of the token's owner, if a token is set.
    fn authenticated_user(&self) -> Result<Option<String>, GhError> {
        if self.token.is_none() {
            return Ok(None);
        }
        let v = self.get("/user")?;
        Ok(v.get("login").and_then(Value::as_str).map(String::from))
    }
}

pub struct SyncStats {
    /// Repos where the commit listing hit the page cap (more commits exist than were read).
    pub truncated_repos: Vec<String>,
    pub username: String,
    pub used_token: bool,
    pub own_account: bool,
    pub events_stored: usize,
    pub events_total: i64,
    pub commits_stored: usize,
    pub commits_total: i64,
    pub commit_repos_scanned: usize,
    pub days: u32,
    pub repos: usize,
    pub repos_with_languages: usize,
    pub language_rows: usize,
    pub oldest_event: Option<String>,
    pub newest_event: Option<String>,
}

pub fn sync(
    conn: &Connection,
    client: &Client,
    user_arg: Option<&str>,
    lang_limit: usize,
    commit_repos: usize,
    days: u32,
) -> Result<SyncStats, GhError> {
    let token_user = client.authenticated_user()?;
    let username = match user_arg {
        Some(u) => u.to_string(),
        None => match token_user.clone() {
            Some(u) => u,
            None => {
                return Err(err(
                    None,
                    "No username given and no GITHUB_TOKEN set. Run: wrapped github sync --user <name>, or set GITHUB_TOKEN first."
                        .to_string(),
                ))
            }
        },
    };
    if !valid_username(&username) {
        return Err(err(None, format!("'{}' is not a valid GitHub username (letters, digits and single hyphens, up to 39 characters).", username)));
    }
    // True when we sync the token owner's own account: private repos included.
    let own_account = client.has_token() && token_user.as_deref() == Some(username.as_str());

    // --- events (last ~90 days, max 300 per GitHub) ---
    let mut events_stored = 0usize;
    let mut oldest: Option<String> = None;
    let mut newest: Option<String> = None;
    for page in 1..=MAX_EVENT_PAGES {
        let v = client.get(&format!("/users/{}/events?per_page=100&page={}", username, page))?;
        let arr = v.as_array().cloned().unwrap_or_default();
        if arr.is_empty() {
            break;
        }
        for ev in &arr {
            let id = match ev.get("id").and_then(Value::as_str) {
                Some(s) if !s.is_empty() => s,
                _ => continue,
            };
            let kind = ev.get("type").and_then(Value::as_str).unwrap_or("?");
            let repo = ev.pointer("/repo/name").and_then(Value::as_str).unwrap_or("?");
            let created = ev.get("created_at").and_then(Value::as_str).unwrap_or("");
            let changed = conn
                .execute(
                    "INSERT OR IGNORE INTO github_events (id, kind, repo, created_at, week)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, kind, repo, created, util::iso_week(created)],
                )
                .map_err(|e| err(None, e.to_string()))?;
            events_stored += changed;
            if newest.is_none() {
                newest = Some(created.to_string());
            }
            oldest = Some(created.to_string());
        }
        if arr.len() < 100 {
            break;
        }
    }

    // --- repos ---
    let mut repos: Vec<Value> = Vec::new();
    for page in 1..=MAX_REPO_PAGES {
        let path = if own_account {
            format!("/user/repos?per_page=100&page={}&affiliation=owner,collaborator,organization_member&sort=pushed&direction=desc", page)
        } else {
            format!("/users/{}/repos?per_page=100&page={}&sort=pushed&direction=desc", username, page)
        };
        let v = client.get(&path)?;
        let arr = v.as_array().cloned().unwrap_or_default();
        if arr.is_empty() {
            break;
        }
        let n = arr.len();
        repos.extend(arr);
        if n < 100 {
            break;
        }
    }

    // Non-fork repos, most recently pushed first. Forks are skipped for
    // languages and commits because their data mirrors the upstream repo.
    let mut own_repos: Vec<String> = Vec::new();
    for r in &repos {
        let full = r.get("full_name").and_then(Value::as_str).unwrap_or_default();
        if full.is_empty() {
            continue;
        }
        let fork = r.get("fork").and_then(Value::as_bool).unwrap_or(false);
        let private = r.get("private").and_then(Value::as_bool).unwrap_or(false);
        let language = r.get("language").and_then(Value::as_str);
        let stars = r.get("stargazers_count").and_then(Value::as_i64).unwrap_or(0);
        let pushed = r.get("pushed_at").and_then(Value::as_str).unwrap_or("");
        conn.execute(
            "INSERT INTO github_repos (full_name, private, fork, language, stargazers, pushed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(full_name) DO UPDATE SET private=excluded.private, fork=excluded.fork,
               language=excluded.language, stargazers=excluded.stargazers, pushed_at=excluded.pushed_at",
            params![full, private as i64, fork as i64, language, stars, pushed],
        )
        .map_err(|e| err(None, e.to_string()))?;
        if !fork {
            own_repos.push(full.to_string());
        }
    }

    // --- languages (one request per repo, most recently pushed first) ---
    let mut repos_with_languages = 0usize;
    let mut language_rows = 0usize;
    for full in own_repos.iter().take(lang_limit) {
        let v = client.get(&format!("/repos/{}/languages", full))?;
        let obj = match v.as_object() {
            Some(o) => o,
            None => continue,
        };
        conn.execute("DELETE FROM github_repo_languages WHERE repo = ?1", params![full])
            .map_err(|e| err(None, e.to_string()))?;
        for (lang, bytes) in obj {
            conn.execute(
                "INSERT INTO github_repo_languages (repo, language, bytes) VALUES (?1, ?2, ?3)",
                params![full, lang, bytes.as_i64().unwrap_or(0)],
            )
            .map_err(|e| err(None, e.to_string()))?;
            language_rows += 1;
        }
        repos_with_languages += 1;
    }

    // --- commits (one request per repo per page, author-filtered, since N days ago) ---
    let since = (Utc::now() - chrono::Duration::days(days as i64)).format("%Y-%m-%dT%H:%M:%SZ");
    let mut commits_stored = 0usize;
    let mut commit_repos_scanned = 0usize;
    let mut truncated_repos: Vec<String> = Vec::new();
    for full in own_repos.iter().take(commit_repos) {
        commit_repos_scanned += 1;
        for page in 1..=MAX_COMMIT_PAGES {
            let path = format!(
                "/repos/{}/commits?author={}&since={}&per_page=100&page={}",
                full, username, since, page
            );
            let v = match client.get(&path) {
                Ok(v) => v,
                // 409 = empty repository: no commits, nothing to store.
                Err(e) if e.status == Some(409) => break,
                Err(e) => return Err(e),
            };
            let arr = v.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                break;
            }
            if page == MAX_COMMIT_PAGES && arr.len() >= 100 {
                truncated_repos.push(full.to_string());
            }
            for c in &arr {
                let sha = match c.get("sha").and_then(Value::as_str) {
                    Some(s) if !s.is_empty() => s,
                    _ => continue,
                };
                let date = c
                    .pointer("/commit/author/date")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let message = c
                    .pointer("/commit/message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect::<String>();
                let changed = conn
                    .execute(
                        "INSERT OR IGNORE INTO github_commits (repo, sha, committed_at, week, message)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![full, sha, date, util::iso_week(date), message],
                    )
                    .map_err(|e| err(None, e.to_string()))?;
                commits_stored += changed;
            }
            if arr.len() < 100 {
                break;
            }
        }
    }

    let mode = if own_account {
        "token (own account, private repos included)"
    } else if client.has_token() {
        "token (public data of the given user)"
    } else {
        "no token (public data only)"
    };
    conn.execute(
        "INSERT INTO github_sync (id, username, synced_at, mode) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET username=excluded.username, synced_at=excluded.synced_at, mode=excluded.mode",
        params![username, Utc::now().to_rfc3339(), mode],
    )
    .map_err(|e| err(None, e.to_string()))?;

    let count = |sql: &str| -> Result<i64, GhError> {
        conn.query_row(sql, [], |r| r.get(0)).map_err(|e| err(None, e.to_string()))
    };

    Ok(SyncStats {
        truncated_repos,
        username,
        used_token: client.has_token(),
        own_account,
        events_stored,
        events_total: count("SELECT COUNT(*) FROM github_events")?,
        commits_stored,
        commits_total: count("SELECT COUNT(*) FROM github_commits")?,
        commit_repos_scanned,
        days,
        repos: repos.len(),
        repos_with_languages,
        language_rows,
        oldest_event: oldest,
        newest_event: newest,
    })
}

/// What one cheap refresh did.
pub struct LightStats {
    pub events_stored: usize,
    pub commits_stored: usize,
    pub repos: usize,
}

/// The cheap refresh the background loop runs every few minutes: the newest events, the repo list,
/// and commits for the repos pushed most recently. Languages and the full history are left to the
/// full sync, which runs far less often, so the API budget lasts.
pub fn sync_light(
    conn: &Connection,
    client: &Client,
    username: &str,
    commit_repos: usize,
    days: u32,
) -> Result<LightStats, GhError> {
    if !valid_username(username) {
        return Err(err(None, format!("'{}' is not a valid GitHub username.", username)));
    }
    let own_account = client.has_token() && client.authenticated_user()?.as_deref() == Some(username);

    // One page of events is the newest 100 things that happened, which is all a refresh needs.
    let mut events_stored = 0usize;
    let v = client.get(&format!("/users/{}/events?per_page=100&page=1", username))?;
    for ev in v.as_array().cloned().unwrap_or_default() {
        let id = match ev.get("id").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        let kind = ev.get("type").and_then(Value::as_str).unwrap_or("?");
        let repo = ev.pointer("/repo/name").and_then(Value::as_str).unwrap_or("?");
        let created = ev.get("created_at").and_then(Value::as_str).unwrap_or("");
        events_stored += conn
            .execute(
                "INSERT OR IGNORE INTO github_events (id, kind, repo, created_at, week)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, kind, repo, created, util::iso_week(created)],
            )
            .map_err(|e| err(None, e.to_string()))?;
    }

    let path = if own_account {
        "/user/repos?per_page=100&page=1&affiliation=owner,collaborator,organization_member&sort=pushed&direction=desc".to_string()
    } else {
        format!("/users/{}/repos?per_page=100&page=1&sort=pushed&direction=desc", username)
    };
    let repos = client.get(&path)?.as_array().cloned().unwrap_or_default();
    let mut recent: Vec<String> = Vec::new();
    for r in &repos {
        let full = r.get("full_name").and_then(Value::as_str).unwrap_or_default();
        if full.is_empty() {
            continue;
        }
        let fork = r.get("fork").and_then(Value::as_bool).unwrap_or(false);
        let private = r.get("private").and_then(Value::as_bool).unwrap_or(false);
        let language = r.get("language").and_then(Value::as_str);
        let stars = r.get("stargazers_count").and_then(Value::as_i64).unwrap_or(0);
        let pushed = r.get("pushed_at").and_then(Value::as_str).unwrap_or("");
        conn.execute(
            "INSERT INTO github_repos (full_name, private, fork, language, stargazers, pushed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(full_name) DO UPDATE SET private=excluded.private, fork=excluded.fork,
               language=excluded.language, stargazers=excluded.stargazers, pushed_at=excluded.pushed_at",
            params![full, private as i64, fork as i64, language, stars, pushed],
        )
        .map_err(|e| err(None, e.to_string()))?;
        if !fork && recent.len() < commit_repos {
            recent.push(full.to_string());
        }
    }

    // Commits only for those recent repos, two pages each: a push shows up within minutes without
    // walking every repo the account has.
    let since = (Utc::now() - chrono::Duration::days(days as i64)).format("%Y-%m-%dT%H:%M:%SZ");
    let mut commits_stored = 0usize;
    for full in &recent {
        for page in 1..=2u32 {
            let p = format!(
                "/repos/{}/commits?author={}&since={}&per_page=100&page={}",
                full, username, since, page
            );
            let v = match client.get(&p) {
                Ok(v) => v,
                Err(e) if e.status == Some(409) => break,
                Err(e) => return Err(e),
            };
            let arr = v.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                break;
            }
            for c in &arr {
                let sha = match c.get("sha").and_then(Value::as_str) {
                    Some(s) if !s.is_empty() => s,
                    _ => continue,
                };
                let date = c.pointer("/commit/author/date").and_then(Value::as_str).unwrap_or("");
                let message = c
                    .pointer("/commit/message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect::<String>();
                commits_stored += conn
                    .execute(
                        "INSERT OR IGNORE INTO github_commits (repo, sha, committed_at, week, message)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![full, sha, date, util::iso_week(date), message],
                    )
                    .map_err(|e| err(None, e.to_string()))?;
            }
            if arr.len() < 100 {
                break;
            }
        }
    }

    let mode = if own_account {
        "token (own account, private repos included)"
    } else if client.has_token() {
        "token (public data of the given user)"
    } else {
        "no token (public data only)"
    };
    conn.execute(
        "INSERT INTO github_sync (id, username, synced_at, mode) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET username=excluded.username, synced_at=excluded.synced_at, mode=excluded.mode",
        params![username, Utc::now().to_rfc3339(), mode],
    )
    .map_err(|e| err(None, e.to_string()))?;
    Ok(LightStats { events_stored, commits_stored, repos: repos.len() })
}

/// The token the background refresh uses, if the user set one. A stored token (encrypted for this
/// Windows account) is a later step; without one the refresh runs in public mode.
pub fn env_token() -> Option<String> {
    std::env::var("GITHUB_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

pub struct Summary {
    pub username: String,
    pub synced_at: String,
    pub mode: String,
    pub total_commits: i64,
    pub total_events: i64,
    pub pushes: i64,
    pub repos_with_commits: i64,
    /// (repo, commits)
    pub top_repos: Vec<(String, i64)>,
    /// (language, bytes)
    pub languages: Vec<(String, i64)>,
    /// (week, commits, events) most recent first
    pub weeks: Vec<(String, i64, i64)>,
    pub repos_without_languages: usize,
}

pub fn summary(conn: &Connection, weeks: usize, limit: usize) -> Result<Option<Summary>, GhError> {
    let sync_row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT username, synced_at, mode FROM github_sync WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| err(None, e.to_string()))?;
    let (username, synced_at, mode) = match sync_row {
        Some(r) => r,
        None => return Ok(None),
    };

    let one = |sql: &str| -> Result<i64, GhError> {
        conn.query_row(sql, [], |r| r.get(0)).map_err(|e| err(None, e.to_string()))
    };
    let total_commits = one("SELECT COUNT(*) FROM github_commits")?;
    let total_events = one("SELECT COUNT(*) FROM github_events")?;
    let pushes = one("SELECT COUNT(*) FROM github_events WHERE kind = 'PushEvent'")?;
    let repos_with_commits = one("SELECT COUNT(DISTINCT repo) FROM github_commits")?;

    let mut stmt = conn
        .prepare(
            "SELECT repo, COUNT(*) FROM github_commits
             GROUP BY repo ORDER BY 2 DESC, 1 LIMIT ?1",
        )
        .map_err(|e| err(None, e.to_string()))?;
    let top_repos: Vec<(String, i64)> = stmt
        .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| err(None, e.to_string()))?
        .collect::<Result<_, _>>()
        .map_err(|e| err(None, e.to_string()))?;

    let mut stmt = conn
        .prepare(
            "SELECT language, SUM(bytes) FROM github_repo_languages
             GROUP BY language ORDER BY 2 DESC LIMIT ?1",
        )
        .map_err(|e| err(None, e.to_string()))?;
    let languages: Vec<(String, i64)> = stmt
        .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| err(None, e.to_string()))?
        .collect::<Result<_, _>>()
        .map_err(|e| err(None, e.to_string()))?;

    // Merge commit counts and event counts per ISO week.
    let mut by_week: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut stmt = conn
        .prepare("SELECT week, COUNT(*) FROM github_commits GROUP BY week")
        .map_err(|e| err(None, e.to_string()))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| err(None, e.to_string()))?;
    for r in rows {
        let (w, n) = r.map_err(|e| err(None, e.to_string()))?;
        by_week.entry(w).or_default().0 = n;
    }
    let mut stmt = conn
        .prepare("SELECT week, COUNT(*) FROM github_events GROUP BY week")
        .map_err(|e| err(None, e.to_string()))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| err(None, e.to_string()))?;
    for r in rows {
        let (w, n) = r.map_err(|e| err(None, e.to_string()))?;
        by_week.entry(w).or_default().1 = n;
    }
    let weeks_v: Vec<(String, i64, i64)> = by_week
        .into_iter()
        .rev()
        .take(weeks)
        .map(|(w, (c, e))| (w, c, e))
        .collect();

    let repos_without_languages = one(
        "SELECT COUNT(*) FROM github_repos r WHERE r.fork = 0
         AND NOT EXISTS (SELECT 1 FROM github_repo_languages l WHERE l.repo = r.full_name)",
    )? as usize;

    Ok(Some(Summary {
        username,
        synced_at,
        mode,
        total_commits,
        total_events,
        pushes,
        repos_with_commits,
        top_repos,
        languages,
        weeks: weeks_v,
        repos_without_languages,
    }))
}

/// Human-readable byte size: 1.5 MB, 230 KB, 900 B.
pub fn fmt_bytes(b: i64) -> String {
    if b >= 1_000_000 {
        format!("{:.1} MB", b as f64 / 1_000_000.0)
    } else if b >= 1_000 {
        format!("{:.1} KB", b as f64 / 1_000.0)
    } else {
        format!("{} B", b)
    }
}

/// GitHub names: 1-39 characters, letters, digits and hyphens, no leading/trailing hyphen.
/// Checked because the name is placed into request paths.
pub fn valid_username(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 39
        && !u.starts_with('-')
        && !u.ends_with('-')
        && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[cfg(test)]
mod tests {
    #[test]
    fn username_validation() {
        assert!(valid_username("Mikhailexe"));
        assert!(valid_username("a-b-1"));
        assert!(!valid_username(""));
        assert!(!valid_username("a/b"));
        assert!(!valid_username("a?x=1"));
        assert!(!valid_username("../x"));
        assert!(!valid_username("-a"));
        assert!(!valid_username(&"a".repeat(40)));
    }

    use super::*;

    #[test]
    fn bytes_format() {
        assert_eq!(fmt_bytes(900), "900 B");
        assert_eq!(fmt_bytes(230_000), "230.0 KB");
        assert_eq!(fmt_bytes(1_500_000), "1.5 MB");
    }
}
