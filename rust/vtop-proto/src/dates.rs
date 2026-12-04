//! Calendar days as numbers: days since 1970-01-01, in India's time zone
//! where VTOP's dates are.

use crate::now_unix;

/// Seconds in one calendar day.
pub const DAY_SECS: i64 = 86_400;

/// Milliseconds in one calendar day.
pub const DAY_MS: i64 = DAY_SECS * 1_000;

/// India Standard Time offset from UTC, in seconds (UTC+5:30).
pub const IST_OFFSET_SECS: i64 = 19_800;

/// India Standard Time offset from UTC, in milliseconds (UTC+5:30).
pub const IST_OFFSET_MS: i64 = IST_OFFSET_SECS * 1_000;

/// Canonical 3-letter English month abbreviations, January first.
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Full English month names, January first.
pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Day of the week. Explicit conversions (`mon0`, `sun0`, `iso`) keep the
/// differing conventions of VTOP's timetable (0 = Monday), outing picker
/// (0 = Sunday) and ISO-8601 (1 = Monday) from being mixed up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    /// All seven days, Monday first.
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    /// 0 = Monday .. 6 = Sunday (timetable, calendar, wrapped).
    pub const fn mon0(self) -> u8 {
        match self {
            Self::Monday => 0,
            Self::Tuesday => 1,
            Self::Wednesday => 2,
            Self::Thursday => 3,
            Self::Friday => 4,
            Self::Saturday => 5,
            Self::Sunday => 6,
        }
    }

    /// 0 = Sunday .. 6 = Saturday (VTOP's outing picker).
    pub const fn sun0(self) -> u8 {
        match self {
            Self::Sunday => 0,
            Self::Monday => 1,
            Self::Tuesday => 2,
            Self::Wednesday => 3,
            Self::Thursday => 4,
            Self::Friday => 5,
            Self::Saturday => 6,
        }
    }

    /// 1 = Monday .. 7 = Sunday (ISO-8601).
    pub const fn iso(self) -> u8 {
        self.mon0() + 1
    }

    /// From 0 = Monday .. 6 = Sunday.
    pub const fn from_mon0(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Monday),
            1 => Some(Self::Tuesday),
            2 => Some(Self::Wednesday),
            3 => Some(Self::Thursday),
            4 => Some(Self::Friday),
            5 => Some(Self::Saturday),
            6 => Some(Self::Sunday),
            _ => None,
        }
    }

    /// From 0 = Sunday .. 6 = Saturday.
    pub const fn from_sun0(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Sunday),
            1 => Some(Self::Monday),
            2 => Some(Self::Tuesday),
            3 => Some(Self::Wednesday),
            4 => Some(Self::Thursday),
            5 => Some(Self::Friday),
            6 => Some(Self::Saturday),
            _ => None,
        }
    }

    /// Full English name ("Monday" .. "Sunday").
    pub const fn name(self) -> &'static str {
        match self {
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
            Self::Sunday => "Sunday",
        }
    }

    /// Three-letter English abbreviation ("Mon" .. "Sun").
    pub const fn short(self) -> &'static str {
        match self {
            Self::Monday => "Mon",
            Self::Tuesday => "Tue",
            Self::Wednesday => "Wed",
            Self::Thursday => "Thu",
            Self::Friday => "Fri",
            Self::Saturday => "Sat",
            Self::Sunday => "Sun",
        }
    }

    /// Plural English name ("Mondays" .. "Sundays").
    pub const fn plural(self) -> &'static str {
        match self {
            Self::Monday => "Mondays",
            Self::Tuesday => "Tuesdays",
            Self::Wednesday => "Wednesdays",
            Self::Thursday => "Thursdays",
            Self::Friday => "Fridays",
            Self::Saturday => "Saturdays",
            Self::Sunday => "Sundays",
        }
    }

    /// Parses an exact 3-letter abbreviation ("MON", "Tue", "sun"), ignoring ASCII case.
    pub fn parse_short_ascii_ci(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|day| day.short().eq_ignore_ascii_case(word))
    }

    /// Parses a full name or 3-letter abbreviation ("Monday", "TUE"), ignoring ASCII case.
    pub fn parse_word_ascii_ci(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|day| {
            day.name().eq_ignore_ascii_case(word) || day.short().eq_ignore_ascii_case(word)
        })
    }

    /// Strips a leading 3-letter weekday prefix (ignoring ASCII case) from `text`,
    /// returning the weekday and the remaining slice.
    pub fn strip_prefix_ascii_ci(text: &str) -> Option<(Self, &str)> {
        let (head, rest) = text.split_at_checked(3)?;
        let day = Self::parse_short_ascii_ci(head)?;
        Some((day, rest))
    }
}

/// 3-letter abbreviation for month 1..=12 ("Jan" .. "Dec").
pub fn month_short(month: i64) -> Option<&'static str> {
    let index = usize::try_from(month.checked_sub(1)?).ok()?;
    MONTHS.get(index).copied()
}

/// Parses an exact case-sensitive 3-letter month ("Jan" .. "Dec") into 1..=12.
pub fn parse_month_exact(name: &str) -> Option<u32> {
    MONTHS
        .iter()
        .position(|&month| month == name)
        .map(|index| index as u32 + 1)
}

/// Parses an exact 3-letter month ("JAN", "oct", "Oct") ignoring ASCII case into 1..=12.
pub fn parse_month_ascii_ci(name: &str) -> Option<u32> {
    MONTHS
        .iter()
        .position(|month| month.eq_ignore_ascii_case(name))
        .map(|index| index as u32 + 1)
}

/// Parses a month whose first 3 ASCII bytes match a 3-letter month ("Oct", "october", "JUL")
/// ignoring ASCII case into 1..=12.
pub fn parse_month_prefix_ci(name: &str) -> Option<u32> {
    let prefix = name.as_bytes().get(..3)?;
    MONTHS
        .iter()
        .position(|month| month.as_bytes().eq_ignore_ascii_case(prefix))
        .map(|index| index as u32 + 1)
}

/// Number of days in `(year, month)` for `month` in 1..=12 in the proleptic Gregorian calendar.
pub fn days_in_month(year: i64, month: i64) -> Option<i64> {
    let leap = year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if leap { 29 } else { 28 }),
        _ => None,
    }
}

/// Days since 1970-01-01 of a valid date (Howard Hinnant's
/// days_from_civil).
pub fn day_number(day: i64, month: i64, year: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// (year, month, day) of a day number (civil_from_days).
pub fn civil_date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `YYYY-MM-DD` for days since 1970-01-01.
pub fn iso_date(days: i64) -> String {
    let (year, month, day) = civil_date(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 for a `YYYY-MM-DD` (ignoring any trailing timestamp after the day,
/// as VTOP's `"2026-10-17 00:00:00.0"` carries).
pub fn parse_iso_date(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: String = parts
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let day: i64 = day.parse().ok()?;
    if !(-1_000_000..=1_000_000).contains(&year) {
        return None;
    }
    let max_day = days_in_month(year, month)?;
    if !(1..=max_day).contains(&day) {
        return None;
    }
    Some(day_number(day, month, year))
}

/// Days since 1970-01-01 in India (UTC+5:30) for unix seconds `unix_secs`.
pub fn ist_day_from_secs(unix_secs: i64) -> i64 {
    (unix_secs + IST_OFFSET_SECS).div_euclid(DAY_SECS)
}

/// Days since 1970-01-01 and minutes since midnight in India (UTC+5:30) at unix ms `unix_ms`.
pub fn ist_day_and_minute(unix_ms: i64) -> (i64, i32) {
    let ms = unix_ms + IST_OFFSET_MS;
    (
        ms.div_euclid(DAY_MS),
        (ms.rem_euclid(DAY_MS) / 60_000) as i32,
    )
}

/// Unix ms of `minute` past midnight in India on `day` (a minute past 1440 is a later day).
pub fn ist_unix_ms(day: i64, minute: i32) -> i64 {
    day * DAY_MS + i64::from(minute) * 60_000 - IST_OFFSET_MS
}

/// Today's day number in India (UTC+5:30).
pub fn today_in_india() -> i64 {
    ist_day_from_secs(now_unix() as i64)
}

/// Minutes since 1970-01-01 00:00 in India, now.
pub fn minutes_in_india() -> i64 {
    (now_unix() as i64 + IST_OFFSET_SECS).div_euclid(60)
}

/// Weekday for a day number (1970-01-01 was a Thursday).
pub fn weekday(days: i64) -> Weekday {
    match (days + 3).rem_euclid(7) {
        0 => Weekday::Monday,
        1 => Weekday::Tuesday,
        2 => Weekday::Wednesday,
        3 => Weekday::Thursday,
        4 => Weekday::Friday,
        5 => Weekday::Saturday,
        _ => Weekday::Sunday,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_numbers() {
        assert_eq!(day_number(1, 1, 1970), 0);
        assert_eq!(day_number(11, 10, 2026), 20_737);
        assert_eq!(day_number(1, 3, 2024), 19_783);
        assert_eq!(day_number(29, 2, 2024), 19_782);
        assert_eq!(day_number(31, 12, 1969), -1);
    }

    #[test]
    fn civil_dates_round_trip() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(19_782), (2024, 2, 29));
        assert_eq!(civil_date(-1), (1969, 12, 31));
        for days in -800_000..800_000 {
            let (year, month, day) = civil_date(days);
            assert_eq!(day_number(day, month, year), days);
        }
    }

    #[test]
    fn iso_dates_round_trip() {
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(20_762), "2026-11-05");
        assert_eq!(iso_date(-1), "1969-12-31");
        assert_eq!(parse_iso_date("2026-11-02"), Some(20_759));
        assert_eq!(parse_iso_date("2026-10-17 00:00:00.0"), Some(20_743));
        assert_eq!(parse_iso_date("2026-13-02"), None);
        assert_eq!(parse_iso_date("2026-02-31"), None);
        assert_eq!(parse_iso_date("2025-02-29"), None);
        assert_eq!(parse_iso_date("2024-02-29"), Some(19_782));
        assert_eq!(parse_iso_date("2026-04-31"), None);
        assert_eq!(parse_iso_date("2026-01-00"), None);
        assert_eq!(parse_iso_date("999999999999999-01-01"), None);
        for days in [0, 1, -1, 19_782, 20_737, 20_759] {
            assert_eq!(parse_iso_date(&iso_date(days)), Some(days));
        }
    }

    #[test]
    fn weekdays() {
        assert_eq!(weekday(0), Weekday::Thursday);
        assert_eq!(weekday(0).name(), "Thursday");
        assert_eq!(weekday(0).short(), "Thu");
        assert_eq!(weekday(0).mon0(), 3);
        assert_eq!(weekday(0).sun0(), 4);
        assert_eq!(weekday(0).iso(), 4);

        assert_eq!(weekday(20_737), Weekday::Sunday);
        assert_eq!(weekday(20_737).sun0(), 0);
        assert_eq!(weekday(20_737).mon0(), 6);
        assert_eq!(weekday(20_737).iso(), 7);

        assert_eq!(weekday(-1), Weekday::Wednesday);
        assert_eq!(weekday(20_759), Weekday::Monday);
        assert_eq!(weekday(20_759).mon0(), 0);

        for day in Weekday::ALL {
            assert_eq!(Weekday::from_mon0(day.mon0()), Some(day));
            assert_eq!(Weekday::from_sun0(day.sun0()), Some(day));
            assert_eq!(Weekday::parse_short_ascii_ci(day.short()), Some(day));
            assert_eq!(Weekday::parse_word_ascii_ci(day.name()), Some(day));
            assert_eq!(Weekday::parse_word_ascii_ci(day.short()), Some(day));
        }
        assert_eq!(Weekday::from_mon0(7), None);
        assert_eq!(Weekday::from_sun0(7), None);
    }

    #[test]
    fn months_parse_and_format() {
        for (i, (&short, &full)) in MONTHS.iter().zip(MONTH_NAMES.iter()).enumerate() {
            let num = (i + 1) as u32;
            assert_eq!(month_short(i64::from(num)), Some(short));
            assert_eq!(parse_month_exact(short), Some(num));
            assert_eq!(parse_month_exact(&short.to_lowercase()), None);
            assert_eq!(parse_month_ascii_ci(&short.to_uppercase()), Some(num));
            assert_eq!(parse_month_ascii_ci(&short.to_lowercase()), Some(num));
            assert_eq!(parse_month_prefix_ci(full), Some(num));
            assert_eq!(parse_month_prefix_ci(&full.to_lowercase()), Some(num));
        }
        assert_eq!(month_short(0), None);
        assert_eq!(month_short(13), None);
        assert_eq!(parse_month_prefix_ci("ja"), None);
    }

    #[test]
    fn ist_conversions_round_trip() {
        let day = 20_762;
        let minute = 9 * 60 + 30;
        let ms = ist_unix_ms(day, minute);
        assert_eq!(ist_day_and_minute(ms), (day, minute));
        assert_eq!(ist_day_from_secs(ms.div_euclid(1_000)), day);
        // 23:59 IST is still the same IST day.
        assert_eq!(ist_day_and_minute(ist_unix_ms(day, 1439)), (day, 1439));
        // 24:00 IST rolls over to the next IST day.
        assert_eq!(ist_day_and_minute(ist_unix_ms(day, 1440)), (day + 1, 0));
    }

    #[test]
    fn today_is_after_2026() {
        assert!(today_in_india() >= day_number(1, 1, 2026));
    }
}
