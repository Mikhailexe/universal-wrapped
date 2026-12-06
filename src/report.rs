use rusqlite::{params, Connection};
use std::collections::HashMap;

/// Each sample counts for the time until the next sample,
/// but never more than `max_gap` seconds. A bigger gap means the
/// tracker was off (or the PC slept), so we do not count it.
/// The last sample counts for `max_gap` at most.
pub fn top_apps(
    conn: &Connection,
    from_ts: i64,
    to_ts: i64,
    max_gap: i64,
    limit: usize,
) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT ts, app, secs FROM samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, id",
    )?;
    // Raw keys become the names people read, and two keys that name the same app add up
    // (an exe and its package identity are one app to the person using it).
    let names = crate::appnames::overrides(conn);
    let mut cache: HashMap<String, String> = HashMap::new();
    // Streamed: only the previous row is held, not the whole table (hundreds of thousands of rows).
    let mut totals: HashMap<String, i64> = HashMap::new();
    let mut prev: Option<(i64, String, Option<i64>)> = None;
    let mut rows = stmt.query(params![from_ts, to_ts])?;
    while let Some(r) = rows.next()? {
        let (ts, app, secs): (i64, String, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if let Some((pts, papp, psecs)) = prev.take() {
            let name = match cache.get(&papp) {
                Some(n) => n.clone(),
                None => {
                    let n = crate::appnames::name_for(&names, &papp);
                    cache.insert(papp.clone(), n.clone());
                    n
                }
            };
            // A row that carries its own length is counted at that length: an imported stretch of
            // ten minutes is ten minutes, not the 30-second cap. A row without one came from the
            // tracker, whose length is the gap to the next sample.
            let w = match psecs {
                Some(s) => s,
                None => (ts - pts).min(max_gap),
            };
            *totals.entry(name).or_insert(0) += w.max(0);
        }
        prev = Some((ts, app, secs));
    }
    if let Some((_, papp, psecs)) = prev {
        let name = crate::appnames::name_for(&names, &papp);
        *totals.entry(name).or_insert(0) += psecs.unwrap_or(max_gap).max(0);
    }
    let mut v: Vec<(String, i64)> = totals.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(limit);
    Ok(v)
}

pub fn fmt_duration(secs: i64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{}h {:02}m", h, m)
    } else if m > 0 {
        format!("{}m {:02}s", m, s)
    } else {
        format!("{}s", s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        c
    }

    #[test]
    fn sums_time_between_samples() {
        let c = mem();
        db::insert_sample(&c, 100, "code.exe", "a").unwrap();
        db::insert_sample(&c, 105, "code.exe", "a").unwrap();
        db::insert_sample(&c, 110, "chrome.exe", "b").unwrap();
        db::insert_sample(&c, 120, "code.exe", "a").unwrap();
        let r = top_apps(&c, 0, 1000, 30, 10).unwrap();
        // code: 5+5 + last(30 cap) ; chrome: 10
        assert_eq!(r[0], ("VS Code".to_string(), 40));
        assert_eq!(r[1], ("Google Chrome".to_string(), 10));
    }

    #[test]
    fn big_gap_is_capped() {
        let c = mem();
        db::insert_sample(&c, 100, "a.exe", "").unwrap();
        db::insert_sample(&c, 5000, "b.exe", "").unwrap();
        let r = top_apps(&c, 0, 10000, 20, 10).unwrap();
        assert_eq!(r, vec![("A".to_string(), 20), ("B".to_string(), 20)]);
    }

    #[test]
    fn respects_range_and_limit() {
        let c = mem();
        db::insert_sample(&c, 10, "old.exe", "").unwrap();
        db::insert_sample(&c, 200, "x.exe", "").unwrap();
        db::insert_sample(&c, 205, "y.exe", "").unwrap();
        let r = top_apps(&c, 100, 300, 30, 1).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, "Y"); // y: 30, x: 5
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_duration(45), "45s");
        assert_eq!(fmt_duration(125), "2m 05s");
        assert_eq!(fmt_duration(3725), "1h 02m");
    }
}
