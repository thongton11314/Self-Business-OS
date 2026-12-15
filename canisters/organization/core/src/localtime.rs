//! Local dates for the US time zones Business OS offers (`org::TIME_ZONES`), with
//! the US daylight-saving rule (second Sunday of March to first Sunday of
//! November, at 2 AM local). Used to put a sale on its location's business day.
//! No time zone database is needed for this short, fixed list.

const NS_PER_SEC: i64 = 1_000_000_000;
const SECS_PER_DAY: i64 = 86_400;

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day number.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn format(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Day number of a YYYY-MM-DD date (checked by the caller).
pub fn day_number(date: &str) -> Option<i64> {
    let y: i64 = date.get(0..4)?.parse().ok()?;
    let m: u32 = date.get(5..7)?.parse().ok()?;
    let d: u32 = date.get(8..10)?.parse().ok()?;
    Some(days_from_civil(y, m, d))
}

/// The date `n` days after `date`.
pub fn add_days(date: &str, n: i64) -> Option<String> {
    Some(format(day_number(date)? + n))
}

/// Standard offset from UTC in hours, and whether the zone keeps daylight time.
fn zone(tz: &str) -> (i64, bool) {
    match tz {
        "America/New_York"
        | "America/Detroit"
        | "America/Indiana/Indianapolis"
        | "America/Kentucky/Louisville" => (-5, true),
        "America/Chicago" => (-6, true),
        "America/Denver" | "America/Boise" => (-7, true),
        "America/Phoenix" => (-7, false),
        "America/Los_Angeles" => (-8, true),
        "America/Anchorage" => (-9, true),
        "Pacific/Honolulu" => (-10, false),
        "America/Puerto_Rico" => (-4, false),
        _ => (0, false),
    }
}

/// Day number of the n-th Sunday (1-based) of a month.
fn nth_sunday(y: i64, m: u32, n: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    // 1970-01-01 was a Thursday; (days + 4) % 7 == 0 is Sunday.
    let to_sunday = (7 - (first + 4).rem_euclid(7)) % 7;
    first + to_sunday + 7 * (n - 1)
}

/// Offset from UTC in seconds at a UTC instant.
pub fn offset_secs(tz: &str, utc_secs: i64) -> i64 {
    let (std, dst) = zone(tz);
    let std_secs = std * 3600;
    if !dst {
        return std_secs;
    }
    let (y, _, _) = civil_from_days((utc_secs + std_secs).div_euclid(SECS_PER_DAY));
    // 2 AM local standard time on the second Sunday of March; 2 AM local daylight
    // time (1 AM standard) on the first Sunday of November.
    let start = nth_sunday(y, 3, 2) * SECS_PER_DAY + 2 * 3600 - std_secs;
    let end = nth_sunday(y, 11, 1) * SECS_PER_DAY + 3600 - std_secs;
    if (start..end).contains(&utc_secs) {
        std_secs + 3600
    } else {
        std_secs
    }
}

/// Noon local time on `date` (YYYY-MM-DD) as a UTC instant in nanoseconds, for
/// sales that carry only a date (file imports). `None` for a bad date.
pub fn local_noon_ns(date: &str, tz: &str) -> Option<u64> {
    let days = day_number(date)?;
    if format(days) != date {
        return None;
    }
    let guess = days * SECS_PER_DAY + 12 * 3600;
    let utc = guess - offset_secs(tz, guess);
    u64::try_from(utc).ok().map(|s| s * NS_PER_SEC as u64)
}

/// `minutes` after local midnight on `date` (YYYY-MM-DD) as a UTC instant in
/// nanoseconds; `minutes` may run past one day. `None` for a bad date.
pub fn local_ns(date: &str, minutes: u32, tz: &str) -> Option<u64> {
    let days = day_number(date)?;
    if format(days) != date {
        return None;
    }
    let guess = days * SECS_PER_DAY + i64::from(minutes) * 60;
    // The offset at the instant itself, so a shift across a clock change lands right.
    let utc = guess - offset_secs(tz, guess - offset_secs(tz, guess));
    u64::try_from(utc).ok().map(|s| s * NS_PER_SEC as u64)
}

/// The local date (YYYY-MM-DD) of a UTC instant in nanoseconds.
pub fn local_date(utc_ns: u64, tz: &str) -> String {
    let secs = (utc_ns as i64).div_euclid(NS_PER_SEC);
    format((secs + offset_secs(tz, secs)).div_euclid(SECS_PER_DAY))
}

/// The local hour (0 to 23) of a UTC instant.
pub fn local_hour(utc_ns: u64, tz: &str) -> u32 {
    let secs = (utc_ns as i64).div_euclid(NS_PER_SEC);
    ((secs + offset_secs(tz, secs)).rem_euclid(SECS_PER_DAY) / 3600) as u32
}

/// The local clock time of a UTC instant, like "9:05 PM".
pub fn local_time_hm(utc_ns: u64, tz: &str) -> String {
    let secs = (utc_ns as i64).div_euclid(NS_PER_SEC);
    let of_day = (secs + offset_secs(tz, secs)).rem_euclid(SECS_PER_DAY);
    let (h, m) = (of_day / 3600, of_day % 3600 / 60);
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
}

/// 0 = Monday ... 6 = Sunday, for a day number.
pub fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// The Monday (YYYY-MM-DD) that starts the local week of a UTC instant (#82).
pub fn week_start(utc_ns: u64, tz: &str) -> String {
    let date = local_date(utc_ns, tz);
    let day = day_number(&date).unwrap_or(0);
    add_days(&date, -weekday(day)).unwrap_or(date)
}

/// Parses an RFC 3339 time such as `2026-05-02T18:30:00.123Z` or
/// `2026-05-02T13:30:00-05:00` into nanoseconds since the epoch.
pub fn parse_rfc3339(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b't') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut frac_ns = 0i64;
    if let Some(r) = rest.strip_prefix('.') {
        let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
        rest = &r[digits.len()..];
        let padded = format!("{digits:0<9}");
        frac_ns = padded.get(0..9)?.parse().ok()?;
    }
    let offset = match rest {
        "Z" | "z" => 0,
        o if o.len() == 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let oh: i64 = o.get(1..3)?.parse().ok()?;
            let om: i64 = o.get(4..6)?.parse().ok()?;
            let v = oh * 3600 + om * 60;
            if o.starts_with('-') {
                -v
            } else {
                v
            }
        }
        _ => return None,
    };
    let secs =
        days_from_civil(y, mo as u32, d as u32) * SECS_PER_DAY + h * 3600 + mi * 60 + se - offset;
    let ns = secs.checked_mul(NS_PER_SEC)?.checked_add(frac_ns)?;
    u64::try_from(ns).ok()
}

/// RFC 3339 text (UTC, whole seconds) for an instant in nanoseconds.
pub fn to_rfc3339(utc_ns: u64) -> String {
    let secs = (utc_ns as i64).div_euclid(NS_PER_SEC);
    let (y, m, d) = civil_from_days(secs.div_euclid(SECS_PER_DAY));
    let t = secs.rem_euclid(SECS_PER_DAY);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t % 3600 / 60,
        t % 60
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn weeks_start_on_monday_in_local_time() {
        // 11 PM Sunday Dec 13 in Los Angeles is 7 AM Monday UTC.
        let t = parse_rfc3339("2026-12-14T07:00:00Z").unwrap();
        assert_eq!(week_start(t, "America/Los_Angeles"), "2026-12-07");
        assert_eq!(week_start(t, "America/New_York"), "2026-12-14");
        // The week with the March daylight change.
        let m = parse_rfc3339("2026-03-08T20:00:00Z").unwrap();
        assert_eq!(week_start(m, "America/Chicago"), "2026-03-02");
        assert_eq!(weekday(day_number("2026-12-14").unwrap()), 0);
    }
    use super::*;

    fn at(s: &str) -> u64 {
        parse_rfc3339(s).unwrap()
    }

    #[test]
    fn civil_round_trip() {
        for d in [-1000, 0, 1, 20_000, 20_500, 30_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(day_number("1970-01-02"), Some(1));
        assert_eq!(add_days("2026-02-28", 1).unwrap(), "2026-03-01");
        assert_eq!(add_days("2028-02-28", 1).unwrap(), "2028-02-29");
    }

    #[test]
    fn parses_rfc3339_with_offsets_and_fractions() {
        assert_eq!(at("1970-01-01T00:00:01Z"), 1_000_000_000);
        assert_eq!(at("1970-01-01T00:00:00.5Z"), 500_000_000);
        assert_eq!(at("2026-05-02T13:30:00-05:00"), at("2026-05-02T18:30:00Z"));
        assert_eq!(
            to_rfc3339(at("2026-05-02T18:30:00.999Z")),
            "2026-05-02T18:30:00Z"
        );
        assert!(parse_rfc3339("2026-05-02").is_none());
        assert!(parse_rfc3339("2026-13-02T00:00:00Z").is_none());
    }

    /// A late sale belongs to its location's day, not the UTC day.
    #[test]
    fn local_dates_follow_the_zone_and_daylight_time() {
        // 9:30 PM in Chicago on May 1 (daylight time, UTC-5) is May 2 in UTC.
        assert_eq!(
            local_date(at("2026-05-02T02:30:00Z"), "America/Chicago"),
            "2026-05-01"
        );
        // The same instant in January (standard time, UTC-6).
        assert_eq!(
            local_date(at("2026-01-02T03:30:00Z"), "America/Chicago"),
            "2026-01-01"
        );
        assert_eq!(
            local_hour(at("2026-01-02T03:30:00Z"), "America/Chicago"),
            21
        );
        // Phoenix keeps standard time all year.
        assert_eq!(offset_secs("America/Phoenix", 1_780_000_000), -7 * 3600);
        // 2026: daylight time from March 8 2 AM to November 1 2 AM in New York.
        let ny = "America/New_York";
        assert_eq!(
            offset_secs(ny, (at("2026-03-08T06:59:59Z") / 1_000_000_000) as i64),
            -5 * 3600
        );
        assert_eq!(
            offset_secs(ny, (at("2026-03-08T07:00:00Z") / 1_000_000_000) as i64),
            -4 * 3600
        );
        assert_eq!(
            offset_secs(ny, (at("2026-11-01T05:59:59Z") / 1_000_000_000) as i64),
            -4 * 3600
        );
        assert_eq!(
            offset_secs(ny, (at("2026-11-01T06:00:00Z") / 1_000_000_000) as i64),
            -5 * 3600
        );
    }
}

#[cfg(test)]
mod noon_tests {
    use super::*;

    #[test]
    fn local_noon_stays_on_its_day() {
        for (d, tz) in [
            ("2026-05-01", "America/Chicago"),
            ("2026-03-08", "America/New_York"),
            ("2026-11-01", "America/Los_Angeles"),
            ("2026-01-15", "Pacific/Honolulu"),
        ] {
            let ns = local_noon_ns(d, tz).unwrap();
            assert_eq!(local_date(ns, tz), d);
            assert_eq!(local_hour(ns, tz), 12, "{d} {tz}");
        }
        assert_eq!(local_noon_ns("2026-02-30", "America/Chicago"), None);
        assert_eq!(local_noon_ns("May 1", "America/Chicago"), None);
    }
}
