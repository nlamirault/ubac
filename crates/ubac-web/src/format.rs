// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The texts of the figures and of the days, and the order of the values that can be missing.
//!
//! The pages were first written by scripts, with `toLocaleString('fr-FR')` and
//! `toLocaleDateString('fr-FR')`. These functions give the same texts, character for character:
//! the tests below hold what Node.js 26 answered on 2026-12-15 for French, and on 2026-12-17 for
//! `en-GB` and `es-ES`. Every function that writes a text takes the language of the page.
use crate::i18n::{Lang, Messages, fill, messages, plural};
use core::cmp::Ordering;
use ubac_core::status::Timestamp;

/// What stands for a value that Open-Meteo did not give: an en dash, never a zero.
pub(crate) const MISSING: &str = "–";

/// Nearest integer of `value`, a half going up: 2.5 gives 3 and -2.5 gives -2, as `Math.round`
/// does. `f64::round` sends a half away from zero and would give -3.
pub(crate) fn rounded(value: f64) -> i64 {
    let floor = value.floor();
    let nearest = if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    // A value that is not a number is written as a zero; the cast gives 0 for NaN and for -0.
    nearest as i64
}

/// `value` written in `lang`, its thousands apart: `1 850` in French, `1,850` in English, and
/// in Spanish `1850` but `12.345`.
pub(crate) fn grouped(lang: Lang, value: i64) -> String {
    let grouping = lang.grouping();
    let digits = value.unsigned_abs().to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        text.push('-');
    }
    for (position, digit) in digits.chars().enumerate() {
        let apart = digits.len() >= grouping.from_digits
            && position > 0
            && (digits.len() - position).is_multiple_of(3);
        if apart {
            text.push(grouping.separator);
        }
        text.push(digit);
    }
    text
}

/// A figure as a whole number written in `lang`, or a dash when it is missing.
pub(crate) fn number(lang: Lang, value: Option<f64>) -> String {
    value.map_or_else(|| MISSING.to_owned(), |value| grouped(lang, rounded(value)))
}

/// A figure given in tenths, written in `lang` with one decimal that a whole number leaves out:
/// 287 gives `28,7` in French and in Spanish and `28.7` in English, and 1000 gives `100`. This
/// is `toLocaleString(lang, {maximumFractionDigits: 1})`, which the script of a station page
/// writes its kilometres with.
pub(crate) fn tenths(lang: Lang, value: u32) -> String {
    let units = grouped(lang, i64::from(value / 10));
    match value % 10 {
        0 => units,
        decimal => format!("{units}{}{decimal}", lang.decimal_separator()),
    }
}

/// A figure with `sign` in front; a missing value keeps its dash alone, without the sign.
pub(crate) fn signed(lang: Lang, sign: &str, value: Option<f64>) -> String {
    match value {
        Some(_) => format!("{sign}{}", number(lang, value)),
        None => number(lang, value),
    }
}

/// Two temperatures in °C, the lowest first: `-3 / 4 °C`.
pub(crate) fn temperatures(lang: Lang, lowest: Option<f64>, highest: Option<f64>) -> String {
    format!("{} / {} °C", number(lang, lowest), number(lang, highest))
}

/// A WMO weather code as one word of `lang`.
pub(crate) fn sky(lang: Lang, code: Option<u64>) -> &'static str {
    let t = messages(lang);
    match code {
        None => MISSING,
        Some(0) => t.sky_sun,
        Some(1..=3) => t.sky_clouds,
        Some(4..=48) => t.sky_fog,
        Some(71..=77 | 85 | 86) => t.sky_snow,
        Some(95..) => t.sky_storm,
        Some(_) => t.sky_rain,
    }
}

/// A WMO weather code as one word, or `None` without a code: the caller leaves the sky out.
pub(crate) fn known_sky(lang: Lang, code: Option<u64>) -> Option<&'static str> {
    code.map(|code| sky(lang, Some(code)))
}

/// Name of the icon of a WMO weather code, in the ranges of [`sky`]: the `<symbol>` of
/// `web/icons.html` whose id is `i-` and this name. `None` without a code.
pub(crate) fn sky_icon(code: Option<u64>) -> Option<&'static str> {
    Some(match code? {
        0 => "soleil",
        1..=3 => "nuages",
        4..=48 => "brouillard",
        71..=77 | 85 | 86 => "neige",
        95.. => "orage",
        _ => "pluie",
    })
}

/// A figure as a whole number written in `lang` with its unit, such as `2 770 m`. `None` when
/// the figure is missing: the caller leaves the measure out, with neither a dash nor a zero.
pub(crate) fn with_unit(lang: Lang, value: Option<f64>, unit: &str) -> Option<String> {
    value.map(|value| format!("{} {unit}", grouped(lang, rounded(value))))
}

/// The new snow of the coming days, as the headline of a week: a large figure and the sentence
/// that follows it.
#[derive(Debug, PartialEq)]
pub(crate) struct SnowHeadline {
    /// The total, such as `132 cm`. `None` when no snow is expected: the sentence says so alone.
    pub(crate) figure: Option<String>,
    pub(crate) sentence: String,
}

/// Headline of `total_cm` of new snow over `days` days. `peak` is the snowfall of the day with
/// the most snow and its date (`YYYY-MM-DD`): it is named when it rounds to a centimetre at
/// least. A total that rounds to zero is said in words, never as `0 cm`.
pub(crate) fn snow_headline(
    lang: Lang,
    total_cm: f64,
    days: usize,
    peak: Option<(f64, &str)>,
) -> SnowHeadline {
    let t = messages(lang);
    let span = fill(
        plural(lang, days, t.days_one, t.days_other),
        &[("count", &days.to_string())],
    );
    if rounded(total_cm) <= 0 {
        return SnowHeadline {
            figure: None,
            sentence: fill(t.no_snowfall, &[("span", &span)]),
        };
    }
    let sentence = match peak.filter(|(fall, _)| rounded(*fall) > 0) {
        Some((fall, date)) => fill(
            t.snowfall_peak,
            &[
                ("span", &span),
                ("fall", &grouped(lang, rounded(fall))),
                ("day", weekday(lang, date)),
            ],
        ),
        None => fill(t.snowfall, &[("span", &span)]),
    };
    SnowHeadline {
        figure: Some(format!("{} cm", grouped(lang, rounded(total_cm)))),
        sentence,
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

/// Days of the week in the language of `t`, Monday first, each as it is written in the middle
/// of a sentence (`mardi`, `Tuesday`, `martes`) with its short form.
const fn weekdays(t: &Messages) -> [(&'static str, &'static str); 7] {
    [
        (t.monday, t.monday_short),
        (t.tuesday, t.tuesday_short),
        (t.wednesday, t.wednesday_short),
        (t.thursday, t.thursday_short),
        (t.friday, t.friday_short),
        (t.saturday, t.saturday_short),
        (t.sunday, t.sunday_short),
    ]
}

/// Number of days of `month` in `year`.
fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Year, month (1 for January) and day of the month of `date`, written `YYYY-MM-DD` as
/// Open-Meteo writes its days. `None` for any other text and for a day that does not exist.
fn calendar_day(date: &str) -> Option<(i64, i64, i64)> {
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
    Some((year, month, day))
}

/// Day of the week (0 for Monday) and day of the month of `date`, written `YYYY-MM-DD`. `None`
/// for any other text and for a day that does not exist.
fn weekday_and_day(date: &str) -> Option<(usize, i64)> {
    let (year, month, day) = calendar_day(date)?;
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

/// Short form of a day, such as `mar. 15`, `Tue 15` or `mar 15`. A text that is no day is given
/// back as it is.
pub(crate) fn short_day(lang: Lang, date: &str) -> String {
    match weekday_and_day(date) {
        Some((weekday, day)) => format!("{} {day}", weekdays(messages(lang))[weekday].1),
        None => date.to_owned(),
    }
}

/// Day of the week as a sentence holds it, such as `mardi` or `Tuesday`. A text that is no day
/// is given back as it is.
pub(crate) fn weekday(lang: Lang, date: &str) -> &str {
    weekday_and_day(date).map_or(date, |(weekday, _)| weekdays(messages(lang))[weekday].0)
}

/// Day of the week with its capital, such as `Mardi`.
pub(crate) fn long_day(lang: Lang, date: &str) -> String {
    let name = weekday(lang, date);
    let mut letters = name.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// The months in the language of `t`, January first, each as a date holds it (`décembre`,
/// `December`, `diciembre`).
const fn months(t: &Messages) -> [&'static str; 12] {
    [
        t.january,
        t.february,
        t.march,
        t.april,
        t.may,
        t.june,
        t.july,
        t.august,
        t.september,
        t.october,
        t.november,
        t.december,
    ]
}

/// A day and its month as `lang` writes them in a sentence: `16 décembre` and `1er décembre`,
/// `16 December`, `16 de diciembre`. `None` for a month that is not 1 to 12.
fn day_and_month(lang: Lang, month: i64, day: i64) -> Option<String> {
    let t = messages(lang);
    let name = *months(t).get(usize::try_from(month.checked_sub(1)?).ok()?)?;
    let day = if day == 1 {
        t.first_day_of_month.to_owned()
    } else {
        day.to_string()
    };
    Some(fill(t.date_day_month, &[("day", &day), ("month", name)]))
}

/// A day with its year, such as `16 décembre 2026`, `16 December 2026` or `16 de diciembre de
/// 2026`, from `date` written `YYYY-MM-DD`. `None` for any other text and for a day that does
/// not exist: the caller then writes no date, never a wrong one.
pub(crate) fn long_date(lang: Lang, date: &str) -> Option<String> {
    let (year, month, day) = calendar_day(date)?;
    Some(fill(
        messages(lang).date_with_year,
        &[
            ("date", &day_and_month(lang, month, day)?),
            ("year", &year.to_string()),
        ],
    ))
}

/// Largest offset from UTC a time is written with, in seconds. The zones of the world go from
/// UTC-12 to UTC+14: an offset further than a day is not one, and no time is written with it.
const MAX_UTC_OFFSET_SECONDS: u32 = 24 * 60 * 60;

/// Seconds in a day.
const DAY_SECONDS: i64 = 24 * 60 * 60;

/// Year, month (1 for January) and day of the month of the day that is `days` after
/// 1970-01-01 ("civil from days", Howard Hinnant, public domain): the inverse of the count in
/// [`weekday_and_day`].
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
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// Whether `lang` writes the hour of a time with two digits: `06:05` in English, when French
/// writes `6 h 05` and Spanish `6:05`.
const fn two_digit_hour(lang: Lang) -> bool {
    match lang {
        Lang::En => true,
        Lang::Fr | Lang::Es => false,
    }
}

/// A day and a time without their year, short, as `lang` writes them: `17 décembre à 10 h 05`,
/// `17 December at 10:05`, `17 de diciembre, 10:05`. The time is `instant` on the clock of a
/// place whose offset from UTC is `utc_offset_seconds` at that instant, east positive: the
/// caller gives the offset, and no time zone database is needed. `None` for an offset that is
/// not one and for an instant out of the calendar: the caller then writes no date.
pub(crate) fn date_time(lang: Lang, instant: Timestamp, utc_offset_seconds: i32) -> Option<String> {
    if utc_offset_seconds.unsigned_abs() > MAX_UTC_OFFSET_SECONDS {
        return None;
    }
    let seconds = i64::try_from(instant.0 / 1000)
        .ok()?
        .checked_add(i64::from(utc_offset_seconds))?;
    let (year, month, day) = civil_from_days(seconds.div_euclid(DAY_SECONDS));
    if !(1970..=9999).contains(&year) {
        return None;
    }
    let second_of_day = seconds.rem_euclid(DAY_SECONDS);
    let (hour, minute) = (second_of_day / 3600, second_of_day % 3600 / 60);
    let hour = if two_digit_hour(lang) {
        format!("{hour:02}")
    } else {
        hour.to_string()
    };
    Some(fill(
        messages(lang).date_at_time,
        &[
            ("date", &day_and_month(lang, month, day)?),
            ("hour", &hour),
            ("minute", &format!("{minute:02}")),
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        SnowHeadline, grouped, highest, highest_first, known_sky, leads, long_day, number,
        short_day, signed, sky, sky_icon, snow_headline, temperatures, tenths, weekday, with_unit,
    };
    use super::{civil_from_days, date_time, long_date};
    use crate::i18n::Lang;
    use core::cmp::Ordering;
    use ubac_core::status::Timestamp;

    const FR: Lang = Lang::Fr;
    const EN: Lang = Lang::En;
    const ES: Lang = Lang::Es;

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
            assert_eq!(number(FR, Some(value)), expected, "{value}");
        }
    }

    // What Node.js 26 answers to `(value / 10).toLocaleString(lang, {maximumFractionDigits: 1})`
    // for fr-FR, en-GB and es-ES, read on 2026-12-17.
    #[test]
    fn tenths_are_written_with_the_decimal_separator_of_the_language() {
        for (value, french, english, spanish) in [
            (287, "28,7", "28.7", "28,7"),
            (280, "28", "28", "28"),
            (1000, "100", "100", "100"),
            (2, "0,2", "0.2", "0,2"),
            (0, "0", "0", "0"),
        ] {
            assert_eq!(tenths(FR, value), french, "{value}");
            assert_eq!(tenths(EN, value), english, "{value}");
            assert_eq!(tenths(ES, value), spanish, "{value}");
        }
    }

    #[test]
    fn number_never_writes_a_negative_zero() {
        for value in [-0.0, -0.2, -0.5, f64::NAN] {
            assert_eq!(number(FR, Some(value)), "0", "{value}");
        }
    }

    #[test]
    fn number_sets_the_thousands_apart_with_a_narrow_no_break_space() {
        assert_eq!(number(FR, Some(999.0)), "999");
        assert_eq!(number(FR, Some(1850.0)), "1\u{202f}850");
        assert_eq!(number(FR, Some(-1234.5)), "-1\u{202f}234");
        assert_eq!(grouped(FR, 1_234_567), "1\u{202f}234\u{202f}567");
        assert_eq!(grouped(FR, 100_000), "100\u{202f}000");
        assert_eq!(grouped(FR, -5), "-5");
        assert_eq!(
            grouped(FR, i64::MIN),
            "-9\u{202f}223\u{202f}372\u{202f}036\u{202f}854\u{202f}775\u{202f}808"
        );
    }

    #[test]
    fn missing_number_is_a_dash_without_its_sign() {
        assert_eq!(number(FR, None), "–");
        assert_eq!(signed(FR, "+", None), "–");
        assert_eq!(signed(FR, "", None), "–");
    }

    #[test]
    fn signed_number_carries_its_sign_in_front() {
        assert_eq!(signed(FR, "+", Some(12.4)), "+12");
        assert_eq!(signed(FR, "+", Some(0.0)), "+0");
        assert_eq!(signed(FR, "", Some(35.0)), "35");
        assert_eq!(signed(FR, "+", Some(1200.0)), "+1\u{202f}200");
    }

    #[test]
    fn temperatures_are_written_lowest_first_with_their_unit() {
        assert_eq!(temperatures(FR, Some(-3.6), Some(3.2)), "-4 / 3 °C");
        assert_eq!(temperatures(FR, None, Some(5.7)), "– / 6 °C");
        assert_eq!(temperatures(FR, None, None), "– / – °C");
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
            assert_eq!(sky(FR, Some(code)), expected, "code {code}");
        }
        assert_eq!(sky(FR, None), "–");
    }

    #[test]
    fn missing_measure_has_no_text_at_all() {
        assert_eq!(
            with_unit(FR, Some(2770.0), "m").as_deref(),
            Some("2\u{202f}770 m")
        );
        assert_eq!(
            with_unit(FR, Some(58.7), "km/h").as_deref(),
            Some("59 km/h")
        );
        assert_eq!(with_unit(FR, Some(-0.4), "°C").as_deref(), Some("0 °C"));
        assert_eq!(with_unit(FR, None, "m"), None);
        assert_eq!(known_sky(FR, Some(73)), Some("Neige"));
        assert_eq!(known_sky(FR, None), None);
    }

    #[test]
    fn sky_icon_follows_the_word_of_the_sky() {
        for (word, icon) in [
            ("Soleil", "soleil"),
            ("Nuages", "nuages"),
            ("Brouillard", "brouillard"),
            ("Pluie", "pluie"),
            ("Neige", "neige"),
            ("Orage", "orage"),
        ] {
            for code in (0..=100).filter(|code| sky(FR, Some(*code)) == word) {
                assert_eq!(sky_icon(Some(code)), Some(icon), "code {code}");
            }
        }
        assert_eq!(sky_icon(None), None);
    }

    #[test]
    fn snow_headline_gives_the_total_and_names_the_peak_day() {
        assert_eq!(
            snow_headline(FR, 132.09, 7, Some((47.46, "2026-12-21"))),
            SnowHeadline {
                figure: Some("132 cm".to_owned()),
                sentence: "en 7 jours, dont 47 cm lundi.".to_owned(),
            }
        );
        assert_eq!(
            snow_headline(FR, 1200.0, 1, Some((1200.0, "2026-12-15"))),
            SnowHeadline {
                figure: Some("1\u{202f}200 cm".to_owned()),
                sentence: "en 1 jour, dont 1\u{202f}200 cm mardi.".to_owned(),
            }
        );
        assert_eq!(
            snow_headline(FR, 0.9, 6, Some((0.3, "2026-12-15"))).sentence,
            "en 6 jours.",
            "a peak that rounds to zero is not named"
        );
        assert_eq!(snow_headline(FR, 3.0, 7, None).sentence, "en 7 jours.");
    }

    #[test]
    fn snow_headline_without_snow_is_a_sentence_and_never_a_zero() {
        for total in [0.0, 0.49] {
            assert_eq!(
                snow_headline(FR, total, 7, Some((total, "2026-12-15"))),
                SnowHeadline {
                    figure: None,
                    sentence: "Aucune chute de neige prévue sur 7 jours.".to_owned(),
                },
                "{total}"
            );
        }
        assert_eq!(
            snow_headline(FR, 0.0, 1, None).sentence,
            "Aucune chute de neige prévue sur 1 jour."
        );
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

    // What `toLocaleString('en-GB')` and `toLocaleString('es-ES')` answer (Node.js 26).
    #[test]
    fn thousands_follow_the_language() {
        for (value, english, spanish) in [
            (999, "999", "999"),
            (1850, "1,850", "1850"),
            (-1234, "-1,234", "-1234"),
            (12_345, "12,345", "12.345"),
            (1_234_567, "1,234,567", "1.234.567"),
        ] {
            assert_eq!(grouped(EN, value), english, "{value}");
            assert_eq!(grouped(ES, value), spanish, "{value}");
        }
        assert_eq!(number(EN, Some(2770.4)), "2,770");
        assert_eq!(with_unit(ES, Some(2770.0), "m").as_deref(), Some("2770 m"));
        assert_eq!(signed(EN, "+", Some(1200.0)), "+1,200");
        assert_eq!(number(ES, None), "–");
    }

    #[test]
    fn sky_is_named_in_the_language() {
        let codes = [0, 2, 45, 61, 73, 95];

        let english: Vec<&str> = codes.iter().map(|code| sky(EN, Some(*code))).collect();
        let spanish: Vec<&str> = codes.iter().map(|code| sky(ES, Some(*code))).collect();

        assert_eq!(english, ["Sun", "Cloud", "Fog", "Rain", "Snow", "Storm"]);
        assert_eq!(
            spanish,
            ["Sol", "Nubes", "Niebla", "Lluvia", "Nieve", "Tormenta"]
        );
        assert_eq!(sky(EN, None), "–");
        assert_eq!(known_sky(ES, None), None);
    }

    // What `toLocaleDateString` answers for `en-GB` and `es-ES` (Node.js 26, 2026-12-17).
    #[test]
    fn days_are_written_in_the_language() {
        for (date, english, spanish, long_english, long_spanish) in [
            ("2026-12-14", "Mon 14", "lun 14", "Monday", "Lunes"),
            ("2026-12-15", "Tue 15", "mar 15", "Tuesday", "Martes"),
            ("2026-12-16", "Wed 16", "mié 16", "Wednesday", "Miércoles"),
            ("2026-12-17", "Thu 17", "jue 17", "Thursday", "Jueves"),
            ("2026-12-18", "Fri 18", "vie 18", "Friday", "Viernes"),
            ("2026-12-19", "Sat 19", "sáb 19", "Saturday", "Sábado"),
            ("2026-12-20", "Sun 20", "dom 20", "Sunday", "Domingo"),
        ] {
            assert_eq!(short_day(EN, date), english, "{date}");
            assert_eq!(short_day(ES, date), spanish, "{date}");
            assert_eq!(long_day(EN, date), long_english, "{date}");
            assert_eq!(long_day(ES, date), long_spanish, "{date}");
        }
        assert_eq!(
            weekday(EN, "2026-12-15"),
            "Tuesday",
            "English keeps its capital"
        );
        assert_eq!(weekday(ES, "2026-12-16"), "miércoles");
        assert_eq!(short_day(EN, "tomorrow"), "tomorrow");
    }

    #[test]
    fn snow_headline_is_a_sentence_of_the_language() {
        assert_eq!(
            snow_headline(EN, 1320.0, 7, Some((47.46, "2026-12-21"))),
            SnowHeadline {
                figure: Some("1,320 cm".to_owned()),
                sentence: "in 7 days, including 47 cm on Monday.".to_owned(),
            }
        );
        assert_eq!(
            snow_headline(ES, 132.0, 7, Some((47.46, "2026-12-21"))).sentence,
            "en 7 días, de ellos 47 cm el lunes."
        );
        assert_eq!(
            snow_headline(EN, 0.0, 1, None).sentence,
            "No snowfall forecast over 1 day."
        );
        assert_eq!(
            snow_headline(ES, 0.0, 7, None).sentence,
            "No se prevén nevadas en 7 días."
        );
        assert_eq!(snow_headline(ES, 3.0, 1, None).sentence, "en 1 día.");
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
            assert_eq!(short_day(FR, date), short, "{date}");
            assert_eq!(long_day(FR, date), long, "{date}");
            assert_eq!(weekday(FR, date), long.to_lowercase(), "{date}");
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
            assert_eq!(short_day(FR, date), short, "{date}");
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
            assert_eq!(short_day(FR, text), text, "{text:?}");
            assert_eq!(weekday(FR, text), text, "{text:?}");
        }
        assert_eq!(long_day(FR, ""), "");
        assert_eq!(long_day(FR, "demain"), "Demain");
    }

    // Issue #64. 1 797 498 300 s is 2026-12-17T09:05:00Z (`date -u -r 1797498300`): 10:05 at a
    // station of France or Spain, whose offset Open-Meteo gave as 3 600 s that day.
    const FETCHED: Timestamp = Timestamp(1_797_498_300_000);

    #[test]
    fn date_time_is_written_in_each_language_on_the_clock_of_the_station() {
        assert_eq!(
            date_time(FR, FETCHED, 3600).as_deref(),
            Some("17 décembre à 10 h 05")
        );
        assert_eq!(
            date_time(EN, FETCHED, 3600).as_deref(),
            Some("17 December at 10:05")
        );
        assert_eq!(
            date_time(ES, FETCHED, 3600).as_deref(),
            Some("17 de diciembre, 10:05")
        );
    }

    #[test]
    fn date_time_follows_the_offset_across_midnight_and_the_year() {
        // 2026-12-17T09:05Z is the morning before in Vancouver and the evening in Tokyo.
        assert_eq!(
            date_time(EN, FETCHED, -8 * 3600).as_deref(),
            Some("17 December at 01:05")
        );
        assert_eq!(
            date_time(FR, FETCHED, -10 * 3600).as_deref(),
            Some("16 décembre à 23 h 05")
        );
        assert_eq!(
            date_time(ES, FETCHED, 9 * 3600).as_deref(),
            Some("17 de diciembre, 18:05")
        );
        // 2026-12-31T23:30:00Z: the first of January east of Greenwich, half past five in India.
        let new_year_eve = Timestamp(1_798_759_800_000);
        assert_eq!(
            date_time(FR, new_year_eve, 3600).as_deref(),
            Some("1er janvier à 0 h 30")
        );
        assert_eq!(
            date_time(EN, new_year_eve, 19_800).as_deref(),
            Some("1 January at 05:00")
        );
        assert_eq!(
            date_time(ES, new_year_eve, 0).as_deref(),
            Some("31 de diciembre, 23:30")
        );
        // The seconds and the milliseconds are dropped, never rounded up to the next minute.
        assert_eq!(
            date_time(FR, Timestamp(FETCHED.0 + 59_999), 0).as_deref(),
            Some("17 décembre à 9 h 05")
        );
    }

    #[test]
    fn date_time_writes_nothing_for_an_offset_or_an_instant_it_cannot_place() {
        assert_eq!(date_time(FR, FETCHED, 86_401), None);
        assert_eq!(date_time(FR, FETCHED, i32::MIN), None);
        assert_eq!(date_time(FR, Timestamp(u64::MAX), 0), None);
        assert_eq!(date_time(FR, Timestamp(0), -3600), None, "before 1970");
        assert_eq!(
            date_time(FR, Timestamp(0), 0).as_deref(),
            Some("1er janvier à 0 h 00")
        );
    }

    #[test]
    fn civil_from_days_is_the_calendar_of_the_days_since_1970() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(59), (1970, 3, 1));
        // 2024-02-29 and 2026-12-17: 19 782 and 20 804 days after 1970-01-01.
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(20_804), (2026, 12, 17));
    }

    #[test]
    fn long_date_is_written_in_each_language_and_refuses_what_is_no_day() {
        assert_eq!(
            long_date(FR, "2026-12-16").as_deref(),
            Some("16 décembre 2026")
        );
        assert_eq!(
            long_date(EN, "2026-12-16").as_deref(),
            Some("16 December 2026")
        );
        assert_eq!(
            long_date(ES, "2026-12-16").as_deref(),
            Some("16 de diciembre de 2026")
        );
        assert_eq!(
            long_date(FR, "2027-01-01").as_deref(),
            Some("1er janvier 2027")
        );
        assert_eq!(
            long_date(ES, "2027-08-01").as_deref(),
            Some("1 de agosto de 2027")
        );
        for date in ["", "2026-12-32", "2026-02-30", "2026-13-01", "16/12/2026"] {
            assert_eq!(long_date(FR, date), None, "{date}");
        }
    }
}
