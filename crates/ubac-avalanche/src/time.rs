// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The times of a CAAML bulletin, read without a date library.
use ubac_core::status::Timestamp;

/// A text that is not a time of the form [`parse_time`] reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a time of the form YYYY-MM-DDTHH:MM:SS with an offset: {0:?}")]
pub struct InvalidTime(pub String);

/// Seconds in a day.
const DAY_SECONDS: i64 = 86_400;

/// The instant `text` names, a time of RFC 3339 as CAAML writes them:
/// `YYYY-MM-DDTHH:MM:SS`, an optional fraction of a second, then `Z` or an offset `±HH:MM`.
///
/// # Errors
///
/// [`InvalidTime`] when the text is of another shape, names a day that is not in its month, or
/// an instant before 1970.
pub fn parse_time(text: &str) -> Result<Timestamp, InvalidTime> {
    read(text).ok_or_else(|| InvalidTime(text.to_owned()))
}

/// The instant of `text`, `None` when it is not one.
fn read(text: &str) -> Option<Timestamp> {
    let bytes = text.as_bytes();
    let shape = bytes.get(4) == Some(&b'-')
        && bytes.get(7) == Some(&b'-')
        && matches!(bytes.get(10), Some(b'T' | b't'))
        && bytes.get(13) == Some(&b':')
        && bytes.get(16) == Some(&b':');
    if !shape {
        return None;
    }
    let year = number(text, 0..4)?;
    let month = number(text, 5..7)?;
    let day = number(text, 8..10)?;
    let hour = number(text, 11..13)?;
    let minute = number(text, 14..16)?;
    let second = number(text, 17..19)?;
    let in_range = (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    if !in_range {
        return None;
    }

    let mut rest = text.get(19..)?;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = fraction.get(digits..)?;
    }
    let offset = offset_seconds(rest)?;

    let seconds =
        days_from_civil(year, month, day) * DAY_SECONDS + hour * 3600 + minute * 60 + second
            - offset;
    let millis = u64::try_from(seconds).ok()?.checked_mul(1000)?;
    Some(Timestamp(millis))
}

/// The offset from UTC that `text` writes, east positive, in seconds: `Z` or `±HH:MM`, and
/// nothing after it.
fn offset_seconds(text: &str) -> Option<i64> {
    if matches!(text, "Z" | "z") {
        return Some(0);
    }
    let sign = match text.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    if text.len() != 6 || text.as_bytes().get(3) != Some(&b':') {
        return None;
    }
    let hours = number(text, 1..3)?;
    let minutes = number(text, 4..6)?;
    (hours < 24 && minutes < 60).then_some(sign * (hours * 3600 + minutes * 60))
}

/// The number written by the ASCII digits of `text` in `range`, `None` when one is not a digit.
fn number(text: &str, range: core::ops::Range<usize>) -> Option<i64> {
    let digits = text.get(range)?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The days of `month` in `year`, of the Gregorian calendar.
const fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a day of the Gregorian calendar, negative before it: the algorithm
/// `days_from_civil` of Howard Hinnant.
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::{InvalidTime, parse_time};
    use ubac_core::status::Timestamp;

    /// 2026-12-23T07:00:00Z, in milliseconds.
    const MORNING: u64 = 1_798_009_200_000;

    #[test]
    fn a_time_in_utc_is_read() {
        assert_eq!(parse_time("2026-12-23T07:00:00Z"), Ok(Timestamp(MORNING)));
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Ok(Timestamp(0)));
        assert_eq!(
            parse_time("2028-02-29T12:00:00Z"),
            Ok(Timestamp(1_835_438_400_000))
        );
    }

    #[test]
    fn an_offset_moves_the_time_to_utc() {
        assert_eq!(
            parse_time("2026-12-23T08:00:00+01:00"),
            Ok(Timestamp(MORNING))
        );
        assert_eq!(
            parse_time("2026-12-23T02:30:00-04:30"),
            Ok(Timestamp(MORNING))
        );
        assert_eq!(
            parse_time("2026-12-23T07:00:00+00:00"),
            Ok(Timestamp(MORNING))
        );
    }

    #[test]
    fn a_fraction_of_a_second_is_dropped() {
        assert_eq!(
            parse_time("2026-12-23T07:00:00.999Z"),
            Ok(Timestamp(MORNING))
        );
        assert_eq!(parse_time("2026-12-23t07:00:00.5z"), Ok(Timestamp(MORNING)));
    }

    #[test]
    fn a_text_of_another_shape_is_refused() {
        for text in [
            "",
            "2026-12-23",
            "2026-12-23T07:00:00",
            "2026-12-23 07:00:00Z",
            "2026-12-23T07:00Z",
            "2026-12-23T07:00:00.Z",
            "2026-12-23T07:00:00+0100",
            "2026-12-23T07:00:00+01:00:00",
            "2026-12-23T07:00:00ZZ",
            "+2026-12-23T07:00:00Z",
            "2026-1a-23T07:00:00Z",
        ] {
            assert_eq!(
                parse_time(text),
                Err(InvalidTime(text.to_owned())),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_day_out_of_its_month_or_a_time_out_of_its_day_is_refused() {
        for text in [
            "2026-02-29T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-10T00:00:00Z",
            "2026-12-00T00:00:00Z",
            "2026-12-23T24:00:00Z",
            "2026-12-23T07:60:00Z",
            "2026-12-23T07:00:60Z",
            "2026-12-23T07:00:00+24:00",
        ] {
            assert!(parse_time(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn an_instant_before_1970_is_refused() {
        assert!(parse_time("1969-12-31T23:59:59Z").is_err());
        assert!(parse_time("1970-01-01T00:30:00+01:00").is_err());
    }
}
