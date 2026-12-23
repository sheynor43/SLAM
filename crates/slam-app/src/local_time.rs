//! The wall clock as the player reads it: the results' "played on" date (ADR-0161).

use std::time::{SystemTime, UNIX_EPOCH};

/// `2026-11-20 21:55:12` in the local time zone, `2026-11-20 18:55:12 UTC` where the zone
/// is not known.
pub fn now_text() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    text_at(seconds)
}

/// The local time now as `YYYY-MM-DD_hh-mm-ss`, for file names (ADR-0206); UTC where the
/// zone is not known.
pub fn file_stamp_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    file_stamp_at(seconds)
}

/// [`file_stamp_now`] for the Unix time `seconds`.
pub fn file_stamp_at(seconds: i64) -> String {
    format_seconds(seconds + utc_offset(seconds).unwrap_or(0))
        .replace(' ', "_")
        .replace(':', "-")
}

/// The local time of day now as minutes since midnight, for the toolbar's clock
/// (ADR-0168): in UTC where the zone is not known. Does not allocate.
pub fn minute_now() -> u16 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    minute_at(seconds)
}

/// [`minute_now`] for the Unix time `seconds`.
pub fn minute_at(seconds: i64) -> u16 {
    let local = seconds + utc_offset(seconds).unwrap_or(0);
    (local.rem_euclid(86_400) / 60) as u16
}

/// The local calendar day containing the Unix time, in days from 1970-01-01.
pub fn day_at(seconds: i64) -> i64 {
    (seconds + utc_offset(seconds).unwrap_or(0)).div_euclid(86_400)
}

/// [`now_text`]'s format for the Unix time `seconds`.
pub fn text_at(seconds: i64) -> String {
    match utc_offset(seconds) {
        Some(offset) => format_seconds(seconds + offset),
        None => format!("{} UTC", format_seconds(seconds)),
    }
}

/// `seconds` since the epoch as `YYYY-MM-DD hh:mm:ss`.
pub fn format_seconds(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let in_day = seconds.rem_euclid(86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        in_day / 3600,
        in_day / 60 % 60,
        in_day % 60
    )
}

/// The local zone's offset from UTC at `seconds`, in seconds.
#[cfg(target_os = "linux")]
fn utc_offset(seconds: i64) -> Option<i64> {
    let time: libc::time_t = seconds;
    // SAFETY: `tm` is plain data that `localtime_r` fills; both pointers are valid for the
    // call, and `localtime_r` is the thread-safe form.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return None;
        }
        Some(tm.tm_gmtoff)
    }
}

/// The local zone's offset from UTC at `seconds`, in seconds.
#[cfg(windows)]
fn utc_offset(seconds: i64) -> Option<i64> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    };
    /// Seconds from 1601, the file time's epoch, to 1970.
    const TO_1970: i64 = 11_644_473_600;
    const TICKS: i64 = 10_000_000;
    let ticks = u64::try_from((seconds + TO_1970).checked_mul(TICKS)?).ok()?;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: the structures are plain data that the calls read and fill; every pointer is
    // valid for its call, and no zone given means the one in force.
    let local = unsafe {
        let mut utc_time: SYSTEMTIME = std::mem::zeroed();
        let mut local_time: SYSTEMTIME = std::mem::zeroed();
        let mut local: FILETIME = std::mem::zeroed();
        if FileTimeToSystemTime(&utc, &mut utc_time) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc_time, &mut local_time) == 0
            || SystemTimeToFileTime(&local_time, &mut local) == 0
        {
            return None;
        }
        u64::from(local.dwHighDateTime) << 32 | u64::from(local.dwLowDateTime)
    };
    Some(i64::try_from(local).ok()? / TICKS - TO_1970 - seconds)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn utc_offset(_seconds: i64) -> Option<i64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stamps_have_no_spaces_or_colons() {
        let stamp = file_stamp_at(1_795_211_712);
        let shape: Vec<char> = stamp
            .chars()
            .map(|c| if c.is_ascii_digit() { '9' } else { c })
            .collect();
        assert_eq!(shape.into_iter().collect::<String>(), "9999-99-99_99-99-99");
    }

    #[test]
    fn dates_read_as_on_a_calendar() {
        assert_eq!(format_seconds(0), "1970-01-01 00:00:00");
        // 2026-11-20 21:55:12 UTC.
        assert_eq!(format_seconds(1_795_211_712), "2026-11-20 21:55:12");
        // A leap day.
        assert_eq!(format_seconds(951_782_400), "2000-02-29 00:00:00");
    }

    #[test]
    fn the_minute_of_the_day_is_the_local_one() {
        let at = |seconds: i64| (seconds + utc_offset(seconds).unwrap_or(0)).rem_euclid(86_400);
        for seconds in [0, 59, 3_600, 951_782_400, 1_795_211_712] {
            assert_eq!(i64::from(minute_at(seconds)), at(seconds) / 60);
            assert!(minute_at(seconds) < 24 * 60);
        }
        assert!(minute_now() < 24 * 60);
    }

    #[test]
    fn now_has_a_date_and_a_time() {
        let text = now_text();
        assert!(text.len() >= 19, "{text}");
        assert_eq!(&text[4..5], "-");
    }
}
