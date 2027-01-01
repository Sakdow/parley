use crate::{Timestamp, time::civil};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// A day of the calendar, without a time and without a time zone. Its text is `2026-12-31`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Day(i32);

/// The days since the Unix epoch of a date in the Gregorian calendar. The month and the day are not checked.
fn since_epoch(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let (era, year_of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

impl Day {
    /// `None` if the calendar does not have this day. The year has four digits at most.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        let known = (1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
        let days = since_epoch(year.into(), month.into(), day.into());
        let same = civil(days) == (year.into(), month.into(), day.into());
        (known && same).then_some(Self(days as i32))
    }

    /// The day of a moment in a place whose clock is `offset` seconds ahead of UTC.
    pub fn at(at: Timestamp, offset: i32) -> Self {
        Self((at.0.div_euclid(1000) + i64::from(offset)).div_euclid(86_400) as i32)
    }

    /// The year, the month from 1 and the day from 1.
    pub fn parts(self) -> (i32, u32, u32) {
        let (year, month, day) = civil(self.0.into());
        (year as i32, month as u32, day as u32)
    }

    /// 0 is Monday.
    pub fn weekday(self) -> u32 {
        (self.0 + 3).rem_euclid(7) as u32
    }

    /// Stays in the years that a [`Day`] can have.
    pub fn plus(self, days: i32) -> Self {
        let (first, last) = (since_epoch(1, 1, 1) as i32, since_epoch(9999, 12, 31) as i32);
        Self(self.0.saturating_add(days).clamp(first, last))
    }

    /// Below zero when `self` is before `other`.
    pub fn since(self, other: Self) -> i32 {
        self.0 - other.0
    }

    /// The first day of the month that comes `months` after the one of this day.
    pub fn month(self, months: i32) -> Self {
        let (year, month, _) = self.parts();
        let count = (year * 12 + month as i32 - 1).saturating_add(months);
        Self::new(count.div_euclid(12), count.rem_euclid(12) as u32 + 1, 1).unwrap_or(self)
    }

    /// The first day after this one with this weekday. 0 is Monday.
    pub fn next_weekday(self, weekday: u32) -> Self {
        let ahead = (weekday as i32 - self.weekday() as i32).rem_euclid(7);
        self.plus(if ahead == 0 { 7 } else { ahead })
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = self.parts();
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

impl fmt::Debug for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Day {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut parts = text.splitn(3, '-').map(|part| part.parse::<u32>().ok());
        let mut next = || parts.next().flatten();
        let day = next().zip(next()).zip(next()).and_then(|((year, month), day)| Self::new(year as i32, month, day));
        day.ok_or_else(|| format!("{text} is not a day"))
    }
}

impl TryFrom<String> for Day {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Day> for String {
    fn from(day: Day) -> Self {
        day.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    #[test]
    fn a_day_keeps_its_date() {
        for text in ["1970-01-01", "2000-02-29", "2026-12-31", "2027-01-01", "0001-01-01", "9999-12-31"] {
            assert_eq!(day(text).to_string(), text);
            assert_eq!(serde_json::to_string(&day(text)).unwrap(), format!("\"{text}\""));
        }
        assert_eq!(day("2026-12-31").parts(), (2026, 12, 31));
        for wrong in ["2027-02-29", "2026-13-01", "2026-00-10", "2026-04-31", "tomorrow", "2026-12", ""] {
            assert!(wrong.parse::<Day>().is_err(), "{wrong}");
        }
        assert!(serde_json::from_str::<Day>("\"2026-02-30\"").is_err());
    }

    #[test]
    fn a_moment_has_the_day_of_its_place() {
        let night = Timestamp::from_secs(951_782_399);
        let of = |offset| Day::at(night, offset).to_string();
        assert_eq!((of(0), of(3600), of(-3600)), ("2000-02-28".into(), "2000-02-29".into(), "2000-02-28".into()));
        assert_eq!(Day::at(Timestamp(-1), 0), day("1969-12-31"));
    }

    #[test]
    fn a_day_knows_its_place_in_the_week_and_in_the_month() {
        let thursday = day("2026-12-31");
        assert_eq!((thursday.weekday(), day("1970-01-01").weekday()), (3, 3));
        assert_eq!(thursday.next_weekday(0), day("2027-01-04"));
        assert_eq!(thursday.next_weekday(3), day("2027-01-07"), "never the day itself");
        assert_eq!((thursday.plus(1), thursday.plus(-31)), (day("2027-01-01"), day("2026-11-30")));
        assert_eq!(day("2027-01-04").since(thursday), 4);
        assert_eq!((thursday.month(0), thursday.month(2)), (day("2026-12-01"), day("2027-02-01")));
        assert_eq!(day("2027-01-31").month(-1), day("2026-12-01"));
        assert_eq!(thursday.plus(i32::MAX), day("9999-12-31"));
    }
}
