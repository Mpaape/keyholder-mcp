//! Wall-clock formatting without a date library: the log prefix and RFC 3339.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch.
pub fn unix_now() -> u64 {
    unix(SystemTime::now())
}

pub fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// (year, month, day, hour, minute, second) in UTC.
fn civil(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    // Days to civil date (Howard Hinnant's algorithm), valid for the whole
    // range a u64 of seconds can express here.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// `2026/10/16 00:37:34`, UTC: the prefix of every log line.
pub fn log_stamp(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}/{mo:02}/{d:02} {h:02}:{mi:02}:{s:02}")
}

/// `2026-10-16T00:37:34Z`.
pub fn rfc3339(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// A duration rounded to the millisecond, the way the audit line shows it:
/// `0s`, `12ms`, `1.234s`, `2m3.5s`.
pub fn short(d: Duration) -> String {
    let ms = (d.as_micros() + 500) / 1_000;
    if ms == 0 {
        return "0s".into();
    }
    if ms < 1_000 {
        return format!("{ms}ms");
    }
    let secs = |ms: u128| {
        let s = format!("{}.{:03}", ms / 1_000, ms % 1_000);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    if ms < 60_000 {
        return format!("{}s", secs(ms));
    }
    format!("{}m{}s", ms / 60_000, secs(ms % 60_000))
}

/// A lifetime the way a person would say it: `3s`, `10m`, `1h`, `1h30m`.
pub fn human(d: Duration) -> String {
    let secs = d.as_secs();
    let parts = [
        (secs / 3_600, "h"),
        (secs % 3_600 / 60, "m"),
        (secs % 60, "s"),
    ];
    let text: String = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if text.is_empty() { "0s".into() } else { text }
}

/// Parses `300ms`, `5s`, `5m`, `1h`, `1h30m`, `1.5s`. A bare number is
/// refused: the unit is part of the value.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let mut total = 0f64;
    let mut rest = s.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let n: f64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, len) = [("ms", 0.001), ("h", 3_600.0), ("m", 60.0), ("s", 1.0)]
            .iter()
            .find(|(u, _)| rest.starts_with(u))
            .map(|(u, f)| (*f, u.len()))?;
        total += n * unit;
        rest = &rest[len..];
    }
    (total.is_finite() && total > 0.0).then(|| Duration::from_secs_f64(total))
}

/// Writes one line to stderr with the UTC timestamp. stdout belongs to the
/// MCP protocol; logs and the audit trail go here.
pub fn log(msg: impl std::fmt::Display) {
    eprintln!("{} {msg}", log_stamp(unix_now()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps() {
        assert_eq!(log_stamp(0), "1970/01/01 00:00:00");
        assert_eq!(rfc3339(1_792_111_054), "2026-10-16T00:37:34Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn short_durations() {
        for (ms, want) in [
            (0, "0s"),
            (12, "12ms"),
            (1_234, "1.234s"),
            (7_000, "7s"),
            (123_500, "2m3.5s"),
        ] {
            assert_eq!(short(Duration::from_millis(ms)), want);
        }
    }

    #[test]
    fn human_lifetimes() {
        for (secs, want) in [
            (0, "0s"),
            (3, "3s"),
            (600, "10m"),
            (3_600, "1h"),
            (5_400, "1h30m"),
            (3_661, "1h1m1s"),
        ] {
            assert_eq!(human(Duration::from_secs(secs)), want);
        }
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("5m"), Some(Duration::from_secs(300)));
        assert_eq!(parse_duration("1h30m"), Some(Duration::from_secs(5_400)));
        assert_eq!(parse_duration("300ms"), Some(Duration::from_millis(300)));
        assert_eq!(parse_duration("1.5s"), Some(Duration::from_millis(1_500)));
        for bad in ["", "5", "abc", "0s", "-1s", "5 m", "5x"] {
            assert_eq!(parse_duration(bad), None, "{bad:?}");
        }
    }
}
