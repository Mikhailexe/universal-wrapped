//! Keeps GitHub fresh without pressing a button.
//!
//! GitHub has no push channel a desktop app can receive (webhooks need a public address), so this is
//! a poll. Two cadences, chosen from what the API budget allows: a cheap refresh of events, repos and
//! the most recently pushed repos' commits, plus a full sync now and then for languages and history.
//! With a token GitHub gives 5,000 requests an hour, which pays for a refresh every 5 minutes.
//! Without one it gives this IP 60 requests an hour, so the refresh drops to every 15 minutes and the
//! cheap path (a handful of requests) is what keeps it inside that budget.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use rusqlite::OptionalExtension;

pub const TOKEN_REFRESH_S: i64 = 300;
pub const PUBLIC_REFRESH_S: i64 = 900;
/// A full sync walks every repo and its languages: every six hours is enough for that.
pub const FULL_EVERY_S: i64 = 6 * 3600;
/// Repos whose commits the cheap refresh reads (the most recently pushed ones).
const LIGHT_COMMIT_REPOS: usize = 8;
const LIGHT_DAYS: u32 = 30;

static LAST_OK: AtomicI64 = AtomicI64::new(0);
static LAST_FULL: AtomicI64 = AtomicI64::new(0);
/// 0 = nothing stored to refresh, 1 = public data only, 2 = with a token.
static MODE: AtomicU8 = AtomicU8::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static SPAWNED: AtomicBool = AtomicBool::new(false);
static ERR: Mutex<String> = Mutex::new(String::new());
/// Counts nudges. A wait compares it before and after, so a nudge that arrives between the decision
/// to sleep and the sleep itself is never missed.
static NUDGES: Mutex<u64> = Mutex::new(0);
static WAKE: Condvar = Condvar::new();
/// Set by a nudge: the next refresh runs even if the last one was moments ago.
static FORCE: AtomicBool = AtomicBool::new(false);

fn set_err(v: &str) {
    if let Ok(mut g) = ERR.lock() {
        *g = v.to_string();
    }
}

fn get_err() -> String {
    ERR.lock().map(|g| g.clone()).unwrap_or_default()
}

/// The token to use: the one saved in the app (encrypted for this Windows account) first, then
/// `GITHUB_TOKEN` from the environment, which is what the command line uses.
fn token(conn: &rusqlite::Connection) -> Option<String> {
    crate::secrets::load(conn).or_else(crate::github::env_token)
}

/// Called when the token is saved or forgotten, or when the person asks for a refresh: the next
/// cycle runs immediately instead of waiting out the interval, and it bypasses the scheduling check.
pub fn nudge() {
    LAST_OK.store(0, Ordering::Relaxed);
    LAST_FULL.store(0, Ordering::Relaxed);
    FORCE.store(true, Ordering::SeqCst);
    if let Ok(mut n) = NUDGES.lock() {
        *n += 1;
        WAKE.notify_all();
    }
}

/// True when a refresh is due. A forced refresh skips the schedule entirely: the person asked.
fn due(now: i64, last_ok: i64, interval: i64, forced: bool) -> bool {
    forced || last_ok == 0 || now >= last_ok + interval
}

/// Claims the one sync slot. False when a sync is already running, which is how two cycles are kept
/// from running at once and doubling the requests and the writes.
fn claim_sync_slot() -> bool {
    !BUSY.swap(true, Ordering::SeqCst)
}

fn release_sync_slot() {
    BUSY.store(false, Ordering::SeqCst);
}

/// Waits out the next cycle, and returns at once when a nudge arrives.
fn wait_for_cycle(secs: i64) {
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(15, 3600) as u64);
    let mut guard = match NUDGES.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let start = *guard;
    while *guard == start {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        let (g, timed_out) = match WAKE.wait_timeout(guard, left) {
            Ok(v) => (v.0, v.1.timed_out()),
            Err(e) => {
                // A poisoned lock means a panic somewhere else: wait out the rest rather than spin.
                drop(e.into_inner());
                std::thread::sleep(left);
                return;
            }
        };
        guard = g;
        if timed_out {
            return;
        }
    }
}

/// How often the cheap refresh runs. The token decides, because the token is the budget.
pub fn refresh_interval(has_token: bool) -> i64 {
    if has_token {
        TOKEN_REFRESH_S
    } else {
        PUBLIC_REFRESH_S
    }
}

pub fn status_json() -> serde_json::Value {
    let now = chrono::Utc::now().timestamp();
    let last = LAST_OK.load(Ordering::Relaxed);
    let mode_code = MODE.load(Ordering::Relaxed);
    let mode = match mode_code {
        1 => "public data, no token",
        2 => "with token",
        _ => "not set up",
    };
    serde_json::json!({
        "mode": mode,
        "refresh_minutes": refresh_interval(mode_code == 2) / 60,
        "last_ok_s_ago": if last > 0 { Some(now - last) } else { None },
        "error": get_err(),
        "busy": BUSY.load(Ordering::Relaxed),
    })
}

/// Starts the background loop once per process.
pub fn spawn_once(db_path: &str) {
    if SPAWNED.swap(true, Ordering::SeqCst) {
        return;
    }
    let path = db_path.to_string();
    std::thread::spawn(move || loop {
        let wait = step(&path);
        wait_for_cycle(wait);
    });
}

fn stored_username(conn: &rusqlite::Connection) -> Option<(String, i64)> {
    conn.query_row("SELECT username, synced_at FROM github_sync WHERE id = 1", [], |r| {
        let user: String = r.get(0)?;
        let at: String = r.get(1)?;
        Ok((user, at))
    })
    .optional()
    .ok()
    .flatten()
    .map(|(u, at)| {
        let ts = chrono::DateTime::parse_from_rfc3339(&at).map(|d| d.timestamp()).unwrap_or(0);
        (u, ts)
    })
}

/// One cycle: sync if it is due, then report how long to wait. Returns the wait in seconds.
pub fn step(db_path: &str) -> i64 {
    let conn = match crate::db::open(db_path) {
        Ok(c) => c,
        Err(_) => return 300,
    };
    let Some((username, last_manual)) = stored_username(&conn) else {
        // Nothing to keep fresh yet: the user has not connected GitHub.
        MODE.store(0, Ordering::Relaxed);
        return 300;
    };
    let token = token(&conn);
    let has_token = token.is_some();
    MODE.store(if has_token { 2 } else { 1 }, Ordering::Relaxed);
    let interval = refresh_interval(has_token);
    let now = chrono::Utc::now().timestamp();
    let mut last_ok = LAST_OK.load(Ordering::Relaxed);
    if last_ok == 0 && last_manual > 0 {
        // A sync done from the app counts, so starting the app does not repeat it immediately.
        last_ok = last_manual;
        LAST_OK.store(last_ok, Ordering::Relaxed);
    }
    // A nudge asks for a refresh now, even if the last one was a moment ago.
    let forced = FORCE.swap(false, Ordering::SeqCst);
    if !due(now, last_ok, interval, forced) {
        return last_ok + interval - now;
    }
    if !claim_sync_slot() {
        // One sync at a time: a second would double the requests and the writes.
        return 5;
    }

    let full = LAST_FULL.load(Ordering::Relaxed) == 0
        || now - LAST_FULL.load(Ordering::Relaxed) >= FULL_EVERY_S;
    let client = crate::github::Client::with_token(token);
    let outcome = if full {
        crate::github::sync(&conn, &client, Some(&username), 30, 30, 365).map(|_| {
            LAST_FULL.store(now, Ordering::Relaxed);
        })
    } else {
        crate::github::sync_light(&conn, &client, &username, LIGHT_COMMIT_REPOS, LIGHT_DAYS).map(|_| ())
    };
    release_sync_slot();
    match outcome {
        Ok(()) => {
            LAST_OK.store(now, Ordering::Relaxed);
            set_err("");
            interval
        }
        Err(e) => {
            set_err(&e.msg);
            // A rate limit tells us when to come back; anything else gets a longer gap than usual.
            match e.retry_after {
                Some(s) => (s as i64).max(60),
                None => (interval * 2).min(3600),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nudge_wakes_the_sleeping_worker() {
        // Fifteen seconds is the shortest cycle there is, so a nudge that does not arrive fails the
        // test in seconds instead of hanging the run.
        let t = std::thread::spawn(|| wait_for_cycle(15));
        std::thread::sleep(Duration::from_millis(150));
        let start = Instant::now();
        nudge();
        t.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5), "the worker slept through the nudge");
    }

    #[test]
    fn forced_refresh_bypasses_last_manual_sync() {
        let now = 1_800_000_000;
        assert!(!due(now, now - 60, 300, false), "a fresh sync is not due again yet");
        assert!(due(now, now - 60, 300, true), "a nudge runs it now, whatever the schedule says");
        assert!(due(now, now - 301, 300, false), "the normal interval still brings it round");
        assert!(due(now, 0, 300, false), "nothing synced yet is always due");
    }

    #[test]
    fn one_sync_at_a_time() {
        assert!(claim_sync_slot(), "the first claim gets the slot");
        assert!(!claim_sync_slot(), "a second cycle must not run at the same time");
        release_sync_slot();
        assert!(claim_sync_slot(), "the slot comes back when the sync ends");
        release_sync_slot();
    }

    #[test]
    fn the_token_decides_the_cadence() {
        assert_eq!(refresh_interval(true), 300);
        assert_eq!(refresh_interval(false), 900);
        assert!(refresh_interval(false) < FULL_EVERY_S);
    }

    #[test]
    fn status_says_which_mode_it_is_in() {
        MODE.store(1, Ordering::Relaxed);
        let v = status_json();
        assert_eq!(v["mode"], "public data, no token");
        assert_eq!(v["refresh_minutes"], 15);
        MODE.store(2, Ordering::Relaxed);
        assert_eq!(status_json()["refresh_minutes"], 5);
        MODE.store(0, Ordering::Relaxed);
        assert_eq!(status_json()["mode"], "not set up");
    }

    #[test]
    fn nothing_connected_means_nothing_to_refresh() {
        // No github_sync row: the step must not try to sync, and must come back soon.
        let dir = std::env::temp_dir().join(format!("wrapped-autosync-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("t.db").to_string_lossy().to_string();
        let _ = std::fs::remove_file(&path);
        assert_eq!(step(&path), 300);
        let _ = std::fs::remove_file(&path);
    }
}
