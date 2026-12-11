//! Human-readable formatting helpers shared by the GUI widgets.

/// Formats a byte count with binary-friendly decimal units (`B` … `TB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let value = bytes as f64;
    let mut unit = 0usize;
    let mut scaled = value;
    while scaled >= 1000.0 && unit + 1 < UNITS.len() {
        scaled /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{scaled:.1} {}", UNITS[unit])
    }
}

/// Formats a speed in bytes/second (never negative; `NaN`/infinite → `—`).
pub fn format_speed(bps: f64) -> String {
    if !bps.is_finite() || bps < 0.0 {
        return "—".to_string();
    }
    format!("{}/s", format_bytes(bps as u64))
}

/// Parses `5MB`, `512KiB`, `1G`, `1024` into bytes/second.
///
/// Mirrors the CLI parser so both front ends accept the same syntax.
pub fn parse_rate_limit(input: &str) -> Result<u64, String> {
    let trimmed = input.trim().replace('_', "");
    if trimmed.is_empty() {
        return Err("rate limit is empty".to_string());
    }
    let idx = trimmed
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(trimmed.len());
    let (digits, unit) = trimmed.split_at(idx);
    let value: u64 = digits
        .trim()
        .parse()
        .map_err(|_| format!("invalid rate limit {input:?}"))?;
    let multiplier: u64 = match unit.to_ascii_uppercase().as_str() {
        "" | "B" | "BPS" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        "KIB" => 1024,
        "MIB" => 1024 * 1024,
        "GIB" => 1024 * 1024 * 1024,
        "TIB" => 1024u64 * 1024 * 1024 * 1024,
        other => return Err(format!("unknown rate unit {other:?} in {input:?}")),
    };
    value
        .checked_mul(multiplier)
        .ok_or_else(|| format!("rate limit {input:?} overflows u64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_scale_up_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1_000), "1.0 KB");
        assert_eq!(format_bytes(4_567_890), "4.6 MB");
        assert_eq!(format_bytes(1_500_000_000), "1.5 GB");
    }

    #[test]
    fn speed_is_always_finite_and_suffixed() {
        assert_eq!(format_speed(2_500_000.0), "2.5 MB/s");
        assert_eq!(format_speed(f64::NAN), "—");
        assert_eq!(format_speed(-1.0), "—");
    }

    #[test]
    fn rate_limit_accepts_cli_syntax() {
        assert_eq!(parse_rate_limit("5MB").unwrap(), 5_000_000);
        assert_eq!(parse_rate_limit("512KiB").unwrap(), 512 * 1024);
        assert_eq!(parse_rate_limit("1_024").unwrap(), 1024);
        assert_eq!(parse_rate_limit("2GB").unwrap(), 2_000_000_000);
        assert!(parse_rate_limit("").is_err());
        assert!(parse_rate_limit("5XB").is_err());
        assert!(parse_rate_limit("abc").is_err());
        assert!(parse_rate_limit("99999999999TB").is_err());
    }
}
