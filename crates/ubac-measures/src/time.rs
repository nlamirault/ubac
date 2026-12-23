// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The times of the networks, read without a date library. Météo-France and SLF write the time
//! of a measure in UTC, as `2026-12-22T08:46:00Z`; ARPA Lombardia in "ora solare", the standard
//! time of Italy, UTC+1 the whole year, as `2026-12-23T11:50:00.000`.
use ubac_core::status::Timestamp;

/// Milliseconds in a day.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The offset of "ora solare", the standard time of Italy, from UTC: one hour, summer included.
const SOLAR_TIME_OFFSET_MS: u64 = 60 * 60 * 1000;

/// A time of a network that is not written as the network writes it, or not a time of the
/// calendar.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a time written as its network writes it")]
pub struct TimeError(pub String);

/// Days from 1970-01-01 to the day `year`-`month`-`day` of the proleptic Gregorian calendar
/// ("days from civil", Howard Hinnant, public domain).
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, the month and the day that is `days` after 1970-01-01: the inverse of
/// [`days_from_civil`] ("civil from days", Howard Hinnant, public domain).
const fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// The days in `month` of `year`.
const fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The number written by the ASCII digits of `text`, `None` when one is not a digit.
fn digits(text: &str) -> Option<i64> {
    text.bytes().try_fold(0_i64, |number, byte| {
        byte.is_ascii_digit()
            .then(|| number * 10 + i64::from(byte - b'0'))
    })
}

/// The instant `text` writes, `YYYY-MM-DDTHH:MM:SSZ` in UTC, from 1970 on: the `validity_time`
/// of a post of Météo-France and the `measure_date` of an IMIS station.
///
/// # Errors
///
/// [`TimeError`] for another layout, and for a day or a time that does not exist.
pub fn parse_utc(text: &str) -> Result<Timestamp, TimeError> {
    let invalid = || TimeError(text.to_owned());
    let bytes = text.as_bytes();
    let layout_holds = bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z';
    if !layout_holds {
        return Err(invalid());
    }
    let field = |range: core::ops::Range<usize>| text.get(range).and_then(digits);
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        field(0..4),
        field(5..7),
        field(8..10),
        field(11..13),
        field(14..16),
        field(17..19),
    ) else {
        return Err(invalid());
    };
    let exists = year >= 1970
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    if !exists {
        return Err(invalid());
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    u64::try_from(seconds)
        .map(|seconds| Timestamp(seconds * 1000))
        .map_err(|_| invalid())
}

/// The year of `instant`, in UTC.
#[must_use]
pub fn utc_year(instant: Timestamp) -> i64 {
    let days = i64::try_from(instant.0 / DAY_MS).unwrap_or(i64::MAX / 2);
    civil_from_days(days).0
}

/// The instant `text` writes in "ora solare", `YYYY-MM-DDTHH:MM:SS.000` or without its
/// milliseconds, which are left out: the `data` of a measure of ARPA Lombardia.
///
/// # Errors
///
/// [`TimeError`] for another layout, for a day or a time that does not exist, and for one
/// before 1970-01-01 at 01:00.
pub fn parse_solar_time(text: &str) -> Result<Timestamp, TimeError> {
    let invalid = || TimeError(text.to_owned());
    let (seconds, fraction) = text.split_at_checked(19).ok_or_else(invalid)?;
    let fraction_holds = fraction.is_empty()
        || (fraction.len() == 4
            && fraction.starts_with('.')
            && fraction[1..].bytes().all(|byte| byte.is_ascii_digit()));
    if !fraction_holds {
        return Err(invalid());
    }
    let local = parse_utc(&format!("{seconds}Z")).map_err(|_| invalid())?;
    local
        .0
        .checked_sub(SOLAR_TIME_OFFSET_MS)
        .map(Timestamp)
        .ok_or_else(invalid)
}

/// `instant` in "ora solare", `YYYY-MM-DDTHH:MM:SS`: how a query of ARPA Lombardia compares a
/// time with the `data` of its measures.
#[must_use]
pub fn solar_time(instant: Timestamp) -> String {
    let seconds = (instant.0 + SOLAR_TIME_OFFSET_MS) / 1000;
    let days = i64::try_from(seconds / 86_400).unwrap_or(i64::MAX / 2);
    let (year, month, day) = civil_from_days(days);
    let second_of_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60
    )
}

#[cfg(test)]
mod tests {
    use super::{
        TimeError, civil_from_days, days_from_civil, parse_solar_time, parse_utc, solar_time,
        utc_year,
    };
    use ubac_core::status::Timestamp;

    #[test]
    fn time_of_a_network_is_read_as_milliseconds_since_the_epoch() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Ok(Timestamp(0)));
        // `date -u -d 2026-12-22T08:46:00Z +%s`, in milliseconds.
        assert_eq!(
            parse_utc("2026-12-22T08:46:00Z"),
            Ok(Timestamp(1_797_929_160_000))
        );
        assert_eq!(
            parse_utc("2028-02-29T23:59:59Z"),
            Ok(Timestamp(1_835_481_599_000)),
            "a leap day"
        );
    }

    #[test]
    fn time_of_another_layout_or_out_of_the_calendar_is_refused() {
        for text in [
            "",
            "2026-12-22 08:46:00Z",
            "2026-12-22T08:46:00",
            "2026-12-22T08:46:00+01:00",
            "2026-12-22T08:46:00.000Z",
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-12-22T24:00:00Z",
            "2026-12-22T08:60:00Z",
            "1969-12-31T23:59:59Z",
            "2026-1a-22T08:46:00Z",
            "+026-12-22T08:46:00Z",
        ] {
            assert_eq!(
                parse_utc(text),
                Err(TimeError(text.to_owned())),
                "{text:?} is no time of a network"
            );
        }
    }

    #[test]
    fn year_is_the_one_of_the_utc_day() {
        let new_year = parse_utc("2027-01-01T00:00:00Z").expect("should read a time");

        assert_eq!(utc_year(new_year), 2027);
        assert_eq!(utc_year(Timestamp(new_year.0 - 1)), 2026);
        assert_eq!(utc_year(Timestamp(0)), 1970);
        for year in [1970, 1999, 2000, 2024, 2100, 2400] {
            let first = days_from_civil(year, 1, 1);
            let last = days_from_civil(year, 12, 31);
            let at = |days: i64| Timestamp(u64::try_from(days).expect("after 1970") * 86_400_000);
            assert_eq!(utc_year(at(first)), year, "1 January {year}");
            assert_eq!(utc_year(at(last)), year, "31 December {year}");
        }
    }

    #[test]
    fn days_and_dates_are_inverse() {
        for days in [-1, 0, 59, 365, 10_956, 20_809, 20_810, 21_184, 2_932_896] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(
                days_from_civil(year, month, day),
                days,
                "{year}-{month}-{day}"
            );
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_810), (2026, 12, 23));
    }

    #[test]
    fn solar_time_of_lombardy_is_an_hour_ahead_of_utc_the_whole_year() {
        let winter = parse_utc("2026-12-23T10:50:00Z").expect("should be a time");
        let summer = parse_utc("2026-07-01T10:50:00Z").expect("should be a time");

        assert_eq!(parse_solar_time("2026-12-23T11:50:00.000"), Ok(winter));
        assert_eq!(parse_solar_time("2026-12-23T11:50:00"), Ok(winter));
        assert_eq!(parse_solar_time("2026-07-01T11:50:00.000"), Ok(summer));
        assert_eq!(solar_time(winter), "2026-12-23T11:50:00");
        assert_eq!(solar_time(summer), "2026-07-01T11:50:00");
        for text in [
            "2026-12-23T11:50:00Z",
            "2026-12-23T11:50:00.0",
            "2026-12-23T11:50:00.00a",
            "2026-12-23 11:50:00.000",
            "1970-01-01T00:30:00.000",
            "",
        ] {
            assert_eq!(
                parse_solar_time(text),
                Err(TimeError(text.to_owned())),
                "{text:?} is no time of ARPA Lombardia"
            );
        }
    }
}
