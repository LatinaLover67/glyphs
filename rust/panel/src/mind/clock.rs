//! Days and hours where the computer stands.
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeDelta, Timelike};

pub const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
pub const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Clone, Copy)]
pub struct Moment {
    pub year: i32,
    /// From zero.
    pub month: i64,
    pub date: i64,
    pub hour: i64,
    /// Sunday is zero.
    pub weekday: i64,
}

pub fn read(at: i64) -> Moment {
    let t: DateTime<Local> = DateTime::from_timestamp_millis(at).unwrap_or_default().into();
    Moment { year: t.year(), month: t.month0() as i64, date: t.day() as i64, hour: t.hour() as i64, weekday: t.weekday().num_days_from_sunday() as i64 }
}

/// `month` and `date` may lie outside of the year and the month, as in "the 32nd of December".
pub fn at(year: i32, month: i64, date: i64, h: i64, m: i64) -> Option<i64> {
    let first = NaiveDate::from_ymd_opt(year + month.div_euclid(12) as i32, month.rem_euclid(12) as u32 + 1, 1)?;
    let day = if date > 0 { first.checked_add_days(Days::new(date as u64 - 1))? } else { first.checked_sub_days(Days::new(1 - date as u64))? };
    let t = day.and_hms_opt(h as u32, m as u32, 0)?;
    let real = t.and_local_timezone(Local).earliest().or_else(|| {
        // An hour that is left out in spring: as late as it would have been without that.
        let before = (t - TimeDelta::hours(3)).and_local_timezone(Local).earliest()?;
        Some(before + TimeDelta::hours(3))
    })?;
    Some(real.timestamp_millis())
}

/// "5:00 PM", or the way this computer writes it.
pub fn time(at: i64) -> String {
    let t: DateTime<Local> = DateTime::from_timestamp_millis(at).unwrap_or_default().into();
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::SYSTEMTIME,
            Globalization::{GetTimeFormatEx, TIME_NOSECONDS},
        };
        let when = SYSTEMTIME { wHour: t.hour() as u16, wMinute: t.minute() as u16, wYear: 2000, wMonth: 1, wDay: 1, ..Default::default() };
        let mut text = [0u16; 80];
        let n = unsafe { GetTimeFormatEx(None, TIME_NOSECONDS, Some(&when), None, Some(&mut text)) };
        if n > 1 {
            return String::from_utf16_lossy(&text[..n as usize - 1]);
        }
    }
    t.format("%-I:%M %p").to_string()
}

/// "Wednesday, December 30, 2026"
pub fn date(at: i64) -> String {
    let t: DateTime<Local> = DateTime::from_timestamp_millis(at).unwrap_or_default().into();
    t.format("%A, %B %-d, %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_outside_of_a_month() {
        assert_eq!(at(2026, 11, 32, 9, 0), at(2027, 0, 1, 9, 0));
        assert_eq!(at(2027, 0, 0, 9, 0), at(2026, 11, 31, 9, 0));
        let m = read(at(2026, 11, 30, 17, 5).unwrap());
        assert_eq!((m.year, m.month, m.date, m.hour, m.weekday), (2026, 11, 30, 17, 3));
        assert_eq!(date(at(2026, 11, 30, 17, 5).unwrap()), "Wednesday, December 30, 2026");
    }
}
