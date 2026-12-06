//! What a long import is doing right now, so the page can say more than "importing".

use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Clone, Copy)]
struct State {
    active: bool,
    phase: &'static str,
    done: usize,
    total: usize,
    started: i64,
}

static STATE: Mutex<State> = Mutex::new(State { active: false, phase: "", done: 0, total: 0, started: 0 });

/// Marks an import as running for as long as the guard lives, so an early return cannot leave the
/// page showing a bar that never ends.
pub struct Running;

impl Running {
    pub fn start(phase: &'static str) -> Running {
        if let Ok(mut g) = STATE.lock() {
            *g = State { active: true, phase, done: 0, total: 0, started: chrono::Local::now().timestamp() };
        }
        Running
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut g) = STATE.lock() {
            *g = State { active: false, phase: "", done: 0, total: 0, started: 0 };
        }
    }
}

/// Which step the import is on: "reading", "writing".
pub fn phase(p: &'static str) {
    if let Ok(mut g) = STATE.lock() {
        g.phase = p;
    }
}

/// Rows done out of rows found. `total` is 0 while it is still unknown.
pub fn rows(done: usize, total: usize) {
    if let Ok(mut g) = STATE.lock() {
        g.done = done;
        g.total = total;
    }
}

pub fn json() -> Value {
    let Ok(g) = STATE.lock() else { return json!({"active": false}) };
    let now = chrono::Local::now().timestamp();
    json!({
        "active": g.active,
        "phase": g.phase,
        "done": g.done,
        "total": g.total,
        "s_ago": if g.active && g.started > 0 { now - g.started } else { 0 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page polls this endpoint, so it must answer at any moment, including after an import
    /// that failed half way.
    #[test]
    fn a_finished_import_reports_nothing_running() {
        assert_eq!(json()["active"], false);
        {
            let _run = Running::start("reading");
            phase("writing");
            rows(120, 400);
            let v = json();
            assert_eq!(v["active"], true);
            assert_eq!(v["phase"], "writing");
            assert_eq!(v["done"], 120);
            assert_eq!(v["total"], 400);
        }
        assert_eq!(json()["active"], false, "the guard must clear the state when it drops");
    }
}
