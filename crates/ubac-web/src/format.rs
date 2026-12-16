// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The texts of the figures and of the days, and the order of the values that can be missing.
//!
//! The pages were first written by scripts, with `toLocaleString('fr-FR')` and
//! `toLocaleDateString('fr-FR')`. These functions give the same texts, character for character:
//! the tests below hold what Node.js 26 answered on 2026-12-15.
use core::cmp::Ordering;

/// What stands for a value that Open-Meteo did not give: an en dash, never a zero.
pub(crate) const MISSING: &str = "–";

/// Separator of the thousands in French: a narrow no-break space.
const THOUSANDS: char = '\u{202f}';

/// Nearest integer of `value`, a half going up: 2.5 gives 3 and -2.5 gives -2, as `Math.round`
/// does. `f64::round` sends a half away from zero and would give -3.
fn rounded(value: f64) -> i64 {
    let floor = value.floor();
    let nearest = if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    // A value that is not a number is written as a zero; the cast gives 0 for NaN and for -0.
    nearest as i64
}

/// `value` written in French, its thousands apart: `1 850`, `-1 234`.
pub(crate) fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        text.push('-');
    }
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(THOUSANDS);
        }
        text.push(digit);
    }
    text
}

/// A figure as a whole number written in French, or a dash when it is missing.
pub(crate) fn number(value: Option<f64>) -> String {
    value.map_or_else(|| MISSING.to_owned(), |value| grouped(rounded(value)))
}

/// A figure with `sign` in front; a missing value keeps its dash alone, without the sign.
pub(crate) fn signed(sign: &str, value: Option<f64>) -> String {
    match value {
        Some(_) => format!("{sign}{}", number(value)),
        None => number(value),
    }
}

/// Two temperatures in °C, the lowest first: `-3 / 4 °C`.
pub(crate) fn temperatures(lowest: Option<f64>, highest: Option<f64>) -> String {
    format!("{} / {} °C", number(lowest), number(highest))
}

/// A WMO weather code as one word.
pub(crate) fn sky(code: Option<u64>) -> &'static str {
    match code {
        None => MISSING,
        Some(0) => "Soleil",
        Some(1..=3) => "Nuages",
        Some(4..=48) => "Brouillard",
        Some(71..=77 | 85 | 86) => "Neige",
        Some(95..) => "Orage",
        Some(_) => "Pluie",
    }
}

/// Rank of a value in a sort or a comparison: a missing value comes after every figure.
fn rank(value: Option<f64>) -> f64 {
    value.unwrap_or(f64::NEG_INFINITY)
}

/// Whether `candidate` takes the lead over `leader`: only a strictly higher figure does, so the
/// first of two equal values keeps the lead, and a missing value never leads a figure.
pub(crate) fn leads(candidate: Option<f64>, leader: Option<f64>) -> bool {
    rank(candidate) > rank(leader)
}

/// Order of two values, the highest first; missing values go last, equal to each other.
pub(crate) fn highest_first(a: Option<f64>, b: Option<f64>) -> Ordering {
    rank(b).partial_cmp(&rank(a)).unwrap_or(Ordering::Equal)
}

/// Highest of the values, or `None` when every one is missing.
pub(crate) fn highest(values: impl IntoIterator<Item = Option<f64>>) -> Option<f64> {
    values.into_iter().fold(
        None,
        |best, value| if leads(value, best) { value } else { best },
    )
}

/// `s` after a count above one: `1 station`, `2 stations`.
pub(crate) fn plural(count: usize) -> &'static str {
    if count > 1 { "s" } else { "" }
}

/// Days of the week in French, Monday first, with their short form.
const WEEKDAYS: [(&str, &str); 7] = [
    ("lundi", "lun."),
    ("mardi", "mar."),
    ("mercredi", "mer."),
    ("jeudi", "jeu."),
    ("vendredi", "ven."),
    ("samedi", "sam."),
    ("dimanche", "dim."),
];

/// Number of days of `month` in `year`.
fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Day of the week (0 for Monday) and day of the month of `date`, written `YYYY-MM-DD` as
/// Open-Meteo writes its days. `None` for any other text and for a day that does not exist.
fn weekday_and_day(date: &str) -> Option<(usize, i64)> {
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let well_formed = parts.next().is_none()
        && [(year, 4), (month, 2), (day, 2)]
            .iter()
            .all(|(part, length)| {
                part.len() == *length && part.bytes().all(|b| b.is_ascii_digit())
            });
    if !well_formed {
        return None;
    }
    let (year, month, day): (i64, i64, i64) =
        (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    // Days since 1970-01-01, a Thursday ("days from civil", Howard Hinnant, public domain).
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let weekday = usize::try_from((days + 3).rem_euclid(7)).ok()?;
    Some((weekday, day))
}

/// Short form of a day, such as `mar. 15`. A text that is no day is given back as it is.
pub(crate) fn short_day(date: &str) -> String {
    match weekday_and_day(date) {
        Some((weekday, day)) => format!("{} {day}", WEEKDAYS[weekday].1),
        None => date.to_owned(),
    }
}

/// Day of the week in lowercase, such as `mardi`. A text that is no day is given back as it is.
pub(crate) fn weekday(date: &str) -> &str {
    weekday_and_day(date).map_or(date, |(weekday, _)| WEEKDAYS[weekday].0)
}

/// Day of the week with its capital, such as `Mardi`.
pub(crate) fn long_day(date: &str) -> String {
    let name = weekday(date);
    let mut letters = name.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        grouped, highest, highest_first, leads, long_day, number, plural, short_day, signed, sky,
        temperatures, weekday,
    };
    use core::cmp::Ordering;

    #[test]
    fn number_is_rounded_to_the_nearest_integer_a_half_going_up() {
        for (value, expected) in [
            (0.0, "0"),
            (0.4, "0"),
            (0.5, "1"),
            (1.5, "2"),
            (2.5, "3"),
            (12.49, "12"),
            (-0.5, "0"),
            (-1.5, "-1"),
            (-2.5, "-2"),
            (-2.6, "-3"),
            (0.499_999_999_999_999_94, "0"),
        ] {
            assert_eq!(number(Some(value)), expected, "{value}");
        }
    }

    #[test]
    fn number_never_writes_a_negative_zero() {
        for value in [-0.0, -0.2, -0.5, f64::NAN] {
            assert_eq!(number(Some(value)), "0", "{value}");
        }
    }

    #[test]
    fn number_sets_the_thousands_apart_with_a_narrow_no_break_space() {
        assert_eq!(number(Some(999.0)), "999");
        assert_eq!(number(Some(1850.0)), "1\u{202f}850");
        assert_eq!(number(Some(-1234.5)), "-1\u{202f}234");
        assert_eq!(grouped(1_234_567), "1\u{202f}234\u{202f}567");
        assert_eq!(grouped(100_000), "100\u{202f}000");
        assert_eq!(grouped(-5), "-5");
        assert_eq!(
            grouped(i64::MIN),
            "-9\u{202f}223\u{202f}372\u{202f}036\u{202f}854\u{202f}775\u{202f}808"
        );
    }

    #[test]
    fn missing_number_is_a_dash_without_its_sign() {
        assert_eq!(number(None), "–");
        assert_eq!(signed("+", None), "–");
        assert_eq!(signed("", None), "–");
    }

    #[test]
    fn signed_number_carries_its_sign_in_front() {
        assert_eq!(signed("+", Some(12.4)), "+12");
        assert_eq!(signed("+", Some(0.0)), "+0");
        assert_eq!(signed("", Some(35.0)), "35");
        assert_eq!(signed("+", Some(1200.0)), "+1\u{202f}200");
    }

    #[test]
    fn temperatures_are_written_lowest_first_with_their_unit() {
        assert_eq!(temperatures(Some(-3.6), Some(3.2)), "-4 / 3 °C");
        assert_eq!(temperatures(None, Some(5.7)), "– / 6 °C");
        assert_eq!(temperatures(None, None), "– / – °C");
    }

    #[test]
    fn sky_names_every_range_of_weather_codes() {
        for (code, expected) in [
            (0, "Soleil"),
            (1, "Nuages"),
            (3, "Nuages"),
            (4, "Brouillard"),
            (45, "Brouillard"),
            (48, "Brouillard"),
            (49, "Pluie"),
            (51, "Pluie"),
            (61, "Pluie"),
            (70, "Pluie"),
            (71, "Neige"),
            (75, "Neige"),
            (77, "Neige"),
            (78, "Pluie"),
            (80, "Pluie"),
            (84, "Pluie"),
            (85, "Neige"),
            (86, "Neige"),
            (87, "Pluie"),
            (94, "Pluie"),
            (95, "Orage"),
            (99, "Orage"),
            (1000, "Orage"),
        ] {
            assert_eq!(sky(Some(code)), expected, "code {code}");
        }
        assert_eq!(sky(None), "–");
    }

    #[test]
    fn highest_skips_the_missing_values() {
        assert_eq!(
            highest([Some(3.0), None, Some(12.5), Some(7.0)]),
            Some(12.5)
        );
        assert_eq!(highest([None, Some(-4.0)]), Some(-4.0));
        assert_eq!(highest([None, None]), None);
        assert_eq!(highest([]), None);
    }

    #[test]
    fn first_of_two_equal_values_keeps_the_lead() {
        assert!(leads(Some(2.0), Some(1.0)));
        assert!(!leads(Some(1.0), Some(1.0)));
        assert!(leads(Some(0.0), None), "a figure leads a missing value");
        assert!(!leads(None, Some(-5.0)));
        assert!(!leads(None, None));
    }

    #[test]
    fn highest_first_puts_the_missing_values_last() {
        let mut values = [Some(1.0), None, Some(30.0), Some(-2.0), None, Some(30.0)];

        values.sort_by(|a, b| highest_first(*a, *b));

        assert_eq!(
            values,
            [Some(30.0), Some(30.0), Some(1.0), Some(-2.0), None, None]
        );
        assert_eq!(highest_first(None, None), Ordering::Equal);
        assert_eq!(highest_first(Some(0.0), Some(-0.0)), Ordering::Equal);
        assert_eq!(highest_first(Some(1.0), None), Ordering::Less);
    }

    #[test]
    fn plural_starts_above_one() {
        assert_eq!(plural(0), "");
        assert_eq!(plural(1), "");
        assert_eq!(plural(2), "s");
    }

    // What `toLocaleDateString('fr-FR', …)` answers for the week of the recorded forecasts.
    #[test]
    fn days_are_written_as_the_browser_wrote_them() {
        for (date, short, long) in [
            ("2026-12-14", "lun. 14", "Lundi"),
            ("2026-12-15", "mar. 15", "Mardi"),
            ("2026-12-16", "mer. 16", "Mercredi"),
            ("2026-12-17", "jeu. 17", "Jeudi"),
            ("2026-12-18", "ven. 18", "Vendredi"),
            ("2026-12-19", "sam. 19", "Samedi"),
            ("2026-12-20", "dim. 20", "Dimanche"),
            ("2027-01-01", "ven. 1", "Vendredi"),
            ("2026-03-01", "dim. 1", "Dimanche"),
        ] {
            assert_eq!(short_day(date), short, "{date}");
            assert_eq!(long_day(date), long, "{date}");
            assert_eq!(weekday(date), long.to_lowercase(), "{date}");
        }
    }

    #[test]
    fn days_are_right_across_leap_years_and_centuries() {
        for (date, short) in [
            ("1970-01-01", "jeu. 1"),
            ("1969-12-31", "mer. 31"),
            ("2000-02-29", "mar. 29"),
            ("2024-02-29", "jeu. 29"),
            ("2028-02-29", "mar. 29"),
            ("2100-03-01", "lun. 1"),
        ] {
            assert_eq!(short_day(date), short, "{date}");
        }
    }

    #[test]
    fn text_that_is_no_day_is_given_back_unchanged() {
        for text in [
            "",
            "demain",
            "2026-13-01",
            "2026-02-29",
            "2100-02-29",
            "2026-12-32",
            "2026-00-10",
            "2026-12-00",
            "2026-12-15T12:00",
            "2026-1-5",
            "+026-12-15",
            "<b>2026</b>",
        ] {
            assert_eq!(short_day(text), text, "{text:?}");
            assert_eq!(weekday(text), text, "{text:?}");
        }
        assert_eq!(long_day(""), "");
        assert_eq!(long_day("demain"), "Demain");
    }
}
