//! Small shared helpers.

use chrono::{DateTime, Datelike};

/// "2026-W49" from an RFC3339 timestamp.
pub fn iso_week(rfc3339: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|d| {
            let w = d.iso_week();
            format!("{}-W{:02}", w.year(), w.week())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_format() {
        assert_eq!(iso_week("2026-12-04T15:00:00Z"), "2026-W49");
        // Dec 29, 2025 is in ISO week 1 of 2026.
        assert_eq!(iso_week("2025-12-29T10:00:00Z"), "2026-W01");
    }
}
