//! Dependency-free UTC timestamp formatting (ISO-8601 style).
//!
//! Implemented with Howard Hinnant's `civil_from_days` algorithm so the
//! engine does not need a full calendar dependency just for log lines and
//! `.ldmeta` timestamps.

use std::time::{SystemTime, UNIX_EPOCH};

/// Converts Unix seconds to `(year, month, day, hour, minute, second)` in UTC.
pub fn unix_to_civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = (rem / 3_600) as u32;
    let minute = ((rem % 3_600) / 60) as u32;
    let second = (rem % 60) as u32;

    // Howard Hinnant's algorithm (days-from-civil inverse).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hour, minute, second)
}

/// Current time as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_utc(secs)
}

/// Formats Unix seconds as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn format_utc(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = unix_to_civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Current UTC date as `YYYYMMDD` (used for rotating log file names).
pub fn now_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, mo, d, _, _, _) = unix_to_civil(secs);
    format!("{y:04}{mo:02}{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_timestamps() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        // 2024-02-29 (leap day) 12:34:56 UTC = 1709210096
        assert_eq!(format_utc(1_709_210_096), "2024-02-29T12:34:56Z");
        // 2026-12-11 00:00:00 UTC = 1796947200
        assert_eq!(format_utc(1_796_947_200), "2026-12-11T00:00:00Z");
        // negative time (before the epoch) must not panic
        assert_eq!(format_utc(-1), "1969-12-31T23:59:59Z");
    }
}
