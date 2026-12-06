//! Whether a newer build exists, and whether the person asked for it.
//!
//! An update replaces the program while it runs, so it never happens on its own. The check only
//! records what is available and puts an item in the tray; the install waits for a click on that
//! item. A silent install is the one thing this file exists to prevent.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);

/// Records the version a check found, or clears it when there is nothing newer. Clearing also drops
/// a pending request: there is nothing left to install.
pub fn set_available(version: Option<String>) {
    let nothing = version.is_none();
    if let Ok(mut v) = AVAILABLE.lock() {
        *v = version;
    }
    if nothing {
        WANTED.store(false, Ordering::SeqCst);
    }
}

/// The version a check found, if there is one.
pub fn available() -> Option<String> {
    AVAILABLE.lock().ok().and_then(|v| v.clone())
}

/// Called only from a deliberate action: a click on the tray item that names the version. Finding
/// an update never calls this.
pub fn request_install() {
    if available().is_some() {
        WANTED.store(true, Ordering::SeqCst);
    }
}

/// True once the install has been asked for.
pub fn install_requested() -> bool {
    WANTED.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, because the state is process-wide: finding an update must not install it, and a
    /// request must not survive a check that finds nothing.
    #[test]
    fn an_install_only_happens_when_it_is_asked_for() {
        assert_eq!(available(), None);
        assert!(!install_requested());

        set_available(Some("9.9.9".to_string()));
        assert_eq!(available().as_deref(), Some("9.9.9"));
        assert!(!install_requested(), "finding an update must never start an install on its own");

        request_install();
        assert!(install_requested(), "the click is what installs it");

        set_available(None);
        assert_eq!(available(), None);
        assert!(!install_requested(), "nothing to install means no request is left over");
    }

    /// The endpoint has to be the one that always names the newest release. Pinned to a tag, an
    /// install can never see anything newer than that tag.
    #[test]
    fn updater_endpoint_uses_latest_release() {
        let conf = include_str!("../src-tauri/tauri.conf.json");
        assert!(
            conf.contains("releases/latest/download/latest.json"),
            "the updater endpoint must point at the latest release, not a fixed tag"
        );
        assert!(
            !conf.contains("/releases/download/v0.1.0-alpha/"),
            "the endpoint is still pinned to an old tag"
        );
    }
}
