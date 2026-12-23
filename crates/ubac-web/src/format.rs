// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The texts of the figures and of the days, and the order of the values that can be missing.
//!
//! The pages were first written by scripts, with `toLocaleString('fr-FR')` and
//! `toLocaleDateString('fr-FR')`. These functions give the same texts, character for character:
//! the tests below hold what Node.js 26 answered on 2026-12-15 for French, and on 2026-12-17 for
//! `en-GB` and `es-ES`. Every function that writes a text takes the language of the page.
use crate::forecast::{SNOWY_DAY_CM, StationDay, WeekSnow};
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
/// wrote its kilometres with before the server wrote them (issue #127).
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
/// that follows it. The sentence goes on with what else the week holds (issue #126): its days of
/// strong wind, its clear days and the snow of the days after it.
#[derive(Debug, PartialEq)]
pub(crate) struct SnowHeadline {
    /// The total, such as `132 cm`. `None` when no snow is expected, or when no day has a
    /// snowfall figure: the sentence speaks alone.
    pub(crate) figure: Option<String>,
    pub(crate) sentence: String,
}

/// Some days of a station in a row, each with its date written `YYYY-MM-DD`, as the sentence of
/// the week reads them: for a station forecast at both ends of its pistes, the days of the top.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Days<'a> {
    pub(crate) dates: &'a [String],
    pub(crate) days: &'a [StationDay],
}

impl<'a> Days<'a> {
    /// Each day with its date, as many as both hold.
    fn dated(self) -> impl Iterator<Item = (&'a str, &'a StationDay)> {
        self.dates.iter().map(String::as_str).zip(self.days)
    }
}

/// WMO weather code of a day the sentence of the week calls clear: 0, "Clear sky" in the table of
/// the codes of open-meteo.com/en/docs (read on 2026-12-23). The daily code is "The most severe
/// weather condition on a given day" there, so a day of code 0 is clear from morning to night.
/// Code 1, "Mainly clear", is left out: the tables write it "Nuages", with the icon of the
/// clouds, and the sentence would call clear a row that reads cloudy (issue #125).
pub(crate) const CLEAR_SKY_CODE: u64 = 0;

/// Most days of strong wind the sentence names one by one (issue #126). More are counted:
/// naming some of them would call calm the other days the gusts column marks.
const NAMED_WINDY_DAYS: usize = 3;

/// Most clear days the sentence names one by one (issue #126). More are counted.
const NAMED_CLEAR_DAYS: usize = 2;

// The catalogues hold a list of two and of three weekdays: no more can be named.
const _: () = assert!(NAMED_WINDY_DAYS <= 3 && NAMED_CLEAR_DAYS <= 3);

/// `count` days written in `lang`, such as `7 jours` or `1 day`.
fn span(lang: Lang, count: usize) -> String {
    let t = messages(lang);
    fill(
        plural(lang, count, t.days_one, t.days_other),
        &[("count", &count.to_string())],
    )
}

/// The weekdays of `dates` as a list of `lang`, such as `jeudi et vendredi`. `None` when there
/// are none or more than `most`: the caller then gives their count.
fn named_days(lang: Lang, dates: &[&str], most: usize) -> Option<String> {
    let t = messages(lang);
    if dates.len() > most {
        return None;
    }
    let names: Vec<&str> = dates.iter().map(|date| weekday(lang, date)).collect();
    match names.as_slice() {
        [only] => Some((*only).to_owned()),
        [first, second] => Some(fill(
            t.weekdays_two,
            &[("first", first), ("second", second)],
        )),
        [first, second, third] => Some(fill(
            t.weekdays_three,
            &[("first", first), ("second", second), ("third", third)],
        )),
        _ => None,
    }
}

/// The new snow of a week: `total_cm` over `days` days. `peak` is the snowfall of the day with
/// the most snow and its date (`YYYY-MM-DD`): it is named when it rounds to a centimetre at
/// least. A total that rounds to zero is said in words, never as `0 cm`.
fn snowfall(lang: Lang, total_cm: f64, days: usize, peak: Option<(f64, &str)>) -> SnowHeadline {
    let t = messages(lang);
    let span = span(lang, days);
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

/// The clause of the days of `week` the gusts column marks as days of strong wind
/// ([`StationDay::strong_wind`], gusts above
/// [`STRONG_GUST_KMH`](crate::forecast::STRONG_GUST_KMH)), with the strongest of their gusts
/// rounded as that column writes it. `None` without such a day.
fn strong_wind(lang: Lang, week: Days<'_>) -> Option<String> {
    let t = messages(lang);
    let windy: Vec<(&str, &StationDay)> =
        week.dated().filter(|(_, day)| day.strong_wind()).collect();
    let gust = highest(windy.iter().map(|(_, day)| day.gusts_kmh))?;
    let speed = grouped(lang, rounded(gust));
    let dates: Vec<&str> = windy.iter().map(|(date, _)| *date).collect();
    Some(match named_days(lang, &dates, NAMED_WINDY_DAYS) {
        Some(days) => fill(t.week_strong_wind, &[("days", &days), ("speed", &speed)]),
        None => fill(
            t.week_strong_wind_span,
            &[("span", &span(lang, dates.len())), ("speed", &speed)],
        ),
    })
}

/// The clause of the clear days of `week`, those of weather code [`CLEAR_SKY_CODE`]. `None`
/// without one.
fn clear_sky(lang: Lang, week: Days<'_>) -> Option<String> {
    let t = messages(lang);
    let dates: Vec<&str> = week
        .dated()
        .filter(|(_, day)| day.jour.code == Some(CLEAR_SKY_CODE))
        .map(|(date, _)| date)
        .collect();
    if dates.is_empty() {
        return None;
    }
    Some(match named_days(lang, &dates, NAMED_CLEAR_DAYS) {
        Some(days) => fill(t.week_clear, &[("days", &days)]),
        None => fill(t.week_clear_span, &[("span", &span(lang, dates.len()))]),
    })
}

/// The clause of the first day of `later` with snow, the first row its table sets apart (from
/// [`SNOWY_DAY_CM`]), which says it is a trend. The day is named by its weekday and its day of
/// the month: the later days take again the weekdays of the week. `None` without such a day.
fn coming_snow(lang: Lang, later: Days<'_>) -> Option<String> {
    let (date, _) = later
        .dated()
        .find(|(_, day)| day.jour.fraiche_cm >= Some(SNOWY_DAY_CM))?;
    let (_, day) = weekday_and_day(date)?;
    let t = messages(lang);
    Some(fill(
        t.week_coming_snow,
        &[
            ("weekday", weekday(lang, date)),
            ("day", &day_of_month(t, day)),
        ],
    ))
}

/// The headline of a week: the new snow of `snow` over the days of `week`, then one clause for
/// each other thing to say, in this order: the days of strong wind and the clear days of
/// `week`, then the first day with snow of `later`, the days after the week. A clause with
/// nothing to say is left out, so a week with nothing to say but its snow reads as it did
/// before issue #126. `None` when there is nothing to say at all: no day has a snowfall figure
/// and no clause has anything to say.
pub(crate) fn snow_headline(
    lang: Lang,
    snow: Option<WeekSnow>,
    week: Days<'_>,
    later: Days<'_>,
) -> Option<SnowHeadline> {
    let (figure, opening) = match snow {
        Some(snow) => {
            let peak = snow
                .peak
                .and_then(|(position, fall)| Some((fall, week.dates.get(position)?.as_str())));
            let headline = snowfall(lang, snow.total_cm, snow.days, peak);
            (headline.figure, Some(headline.sentence))
        }
        None => (None, None),
    };
    let clauses = [
        strong_wind(lang, week),
        clear_sky(lang, week),
        coming_snow(lang, later),
    ];
    let parts: Vec<String> = opening
        .into_iter()
        .chain(clauses.into_iter().flatten())
        .collect();
    (!parts.is_empty()).then(|| SnowHeadline {
        figure,
        sentence: parts.join(" "),
    })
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

/// A day of the month as the language of `t` writes it in a sentence: `1er` in French, `16`.
fn day_of_month(t: &Messages, day: i64) -> String {
    if day == 1 {
        t.first_day_of_month.to_owned()
    } else {
        day.to_string()
    }
}

/// A day and its month as `lang` writes them in a sentence: `16 décembre` and `1er décembre`,
/// `16 December`, `16 de diciembre`. `None` for a month that is not 1 to 12.
fn day_and_month(lang: Lang, month: i64, day: i64) -> Option<String> {
    let t = messages(lang);
    let name = *months(t).get(usize::try_from(month.checked_sub(1)?).ok()?)?;
    Some(fill(
        t.date_day_month,
        &[("day", &day_of_month(t, day)), ("month", name)],
    ))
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
        CLEAR_SKY_CODE, Days, SnowHeadline, clear_sky, coming_snow, grouped, highest,
        highest_first, known_sky, leads, long_day, number, short_day, signed, sky, sky_icon,
        snow_headline, snowfall, strong_wind, temperatures, tenths, weekday, with_unit,
    };
    use super::{civil_from_days, date_time, long_date};
    use crate::forecast::tests_support::day;
    use crate::forecast::{STRONG_GUST_KMH, StationDay, WeekSnow};
    use crate::i18n::{Lang, messages};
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
    fn snowfall_gives_the_total_and_names_the_peak_day() {
        assert_eq!(
            snowfall(FR, 132.09, 7, Some((47.46, "2026-12-21"))),
            SnowHeadline {
                figure: Some("132 cm".to_owned()),
                sentence: "en 7 jours, dont 47 cm lundi.".to_owned(),
            }
        );
        assert_eq!(
            snowfall(FR, 1200.0, 1, Some((1200.0, "2026-12-15"))),
            SnowHeadline {
                figure: Some("1\u{202f}200 cm".to_owned()),
                sentence: "en 1 jour, dont 1\u{202f}200 cm mardi.".to_owned(),
            }
        );
        assert_eq!(
            snowfall(FR, 0.9, 6, Some((0.3, "2026-12-15"))).sentence,
            "en 6 jours.",
            "a peak that rounds to zero is not named"
        );
        assert_eq!(snowfall(FR, 3.0, 7, None).sentence, "en 7 jours.");
    }

    #[test]
    fn snowfall_without_snow_is_a_sentence_and_never_a_zero() {
        for total in [0.0, 0.49] {
            assert_eq!(
                snowfall(FR, total, 7, Some((total, "2026-12-15"))),
                SnowHeadline {
                    figure: None,
                    sentence: "Aucune chute de neige prévue sur 7 jours.".to_owned(),
                },
                "{total}"
            );
        }
        assert_eq!(
            snowfall(FR, 0.0, 1, None).sentence,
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
    fn snowfall_is_a_sentence_of_the_language() {
        assert_eq!(
            snowfall(EN, 1320.0, 7, Some((47.46, "2026-12-21"))),
            SnowHeadline {
                figure: Some("1,320 cm".to_owned()),
                sentence: "in 7 days, including 47 cm on Monday.".to_owned(),
            }
        );
        assert_eq!(
            snowfall(ES, 132.0, 7, Some((47.46, "2026-12-21"))).sentence,
            "en 7 días, de ellos 47 cm el lunes."
        );
        assert_eq!(
            snowfall(EN, 0.0, 1, None).sentence,
            "No snowfall forecast over 1 day."
        );
        assert_eq!(
            snowfall(ES, 0.0, 7, None).sentence,
            "No se prevén nevadas en 7 días."
        );
        assert_eq!(snowfall(ES, 3.0, 1, None).sentence, "en 1 día.");
    }

    /// The week of the forecast recorded for Val Thorens, from Wednesday 23 December 2026.
    const WEEK: [&str; 7] = [
        "2026-12-23",
        "2026-12-24",
        "2026-12-25",
        "2026-12-26",
        "2026-12-27",
        "2026-12-28",
        "2026-12-29",
    ];

    /// The days after that week, from Wednesday 30 December 2026 to Tuesday 5 January 2027.
    const LATER: [&str; 7] = [
        "2026-12-30",
        "2026-12-31",
        "2027-01-01",
        "2027-01-02",
        "2027-01-03",
        "2027-01-04",
        "2027-01-05",
    ];

    /// `dates` as the bulletin holds them.
    fn owned(dates: &[&str]) -> Vec<String> {
        dates.iter().map(|date| (*date).to_owned()).collect()
    }

    /// A cloudy day (code 3) without new snow, whose gusts reach 30 km/h.
    fn calm() -> StationDay {
        StationDay {
            jour: day(Some(84.6), Some(0.0), Some(3)),
            gusts_kmh: Some(30.0),
            freezing_level_m: None,
        }
    }

    /// A calm day whose gusts reach `gusts` km/h.
    fn windy(gusts: f64) -> StationDay {
        StationDay {
            gusts_kmh: Some(gusts),
            ..calm()
        }
    }

    /// A calm day of weather code `code`.
    fn sky_of(code: u64) -> StationDay {
        let mut day = calm();
        day.jour.code = Some(code);
        day
    }

    /// A calm day with `fresh` cm of new snow.
    fn snowy(fresh: f64) -> StationDay {
        let mut day = calm();
        day.jour.fraiche_cm = Some(fresh);
        day
    }

    /// Seven calm days but those of `changes`, each at its position.
    fn days_with(changes: Vec<(usize, StationDay)>) -> Vec<StationDay> {
        let mut days = vec![calm(); 7];
        for (position, changed) in changes {
            days[position] = changed;
        }
        days
    }

    /// The clause `clause` writes for `days` over `dates` in `lang`.
    fn clause(
        clause: fn(Lang, Days<'_>) -> Option<String>,
        lang: Lang,
        dates: &[&str],
        days: &[StationDay],
    ) -> Option<String> {
        let dates = owned(dates);
        clause(
            lang,
            Days {
                dates: &dates,
                days,
            },
        )
    }

    // Issue #126. The gusts of the recorded week of Val Thorens at the top of the pistes: 74.9,
    // 106.9 and 97.9 km/h on its first three days, then 46.4 km/h at most.
    #[test]
    fn strong_wind_names_up_to_three_days_with_their_strongest_gust() {
        let week = days_with(vec![(0, windy(74.9)), (1, windy(106.9)), (2, windy(97.9))]);

        let said = Lang::ALL.map(|lang| clause(strong_wind, lang, &WEEK, &week));

        assert_eq!(
            said.each_ref().map(Option::as_deref),
            [
                Some(
                    "Vent fort en altitude mercredi, jeudi et vendredi (rafales jusqu’à 107 km/h)."
                ),
                Some(
                    "Strong wind at altitude on Wednesday, Thursday and Friday (gusts up to \
                     107 km/h)."
                ),
                Some(
                    "Viento fuerte en altura el miércoles, el jueves y el viernes (rachas de \
                     hasta 107 km/h)."
                ),
            ]
        );
        let two = days_with(vec![(1, windy(61.0)), (2, windy(111.4))]);
        assert_eq!(
            clause(strong_wind, Lang::Fr, &WEEK, &two).as_deref(),
            Some("Vent fort en altitude jeudi et vendredi (rafales jusqu’à 111 km/h).")
        );
        assert_eq!(
            clause(strong_wind, Lang::Es, &WEEK, &two).as_deref(),
            Some("Viento fuerte en altura el jueves y el viernes (rachas de hasta 111 km/h).")
        );
        let one = days_with(vec![(6, windy(1234.0))]);
        assert_eq!(
            clause(strong_wind, Lang::En, &WEEK, &one).as_deref(),
            Some("Strong wind at altitude on Tuesday (gusts up to 1,234 km/h).")
        );
    }

    // Naming three of four marked days would call the fourth calm.
    #[test]
    fn strong_wind_on_more_than_three_days_gives_their_count() {
        let week = days_with(vec![
            (0, windy(67.6)),
            (2, windy(71.3)),
            (3, windy(72.0)),
            (5, windy(93.2)),
        ]);

        let said = Lang::ALL.map(|lang| clause(strong_wind, lang, &WEEK, &week));

        assert_eq!(
            said.each_ref().map(Option::as_deref),
            [
                Some("Vent fort en altitude sur 4 jours (rafales jusqu’à 93 km/h)."),
                Some("Strong wind at altitude over 4 days (gusts up to 93 km/h)."),
                Some("Viento fuerte en altura durante 4 días (rachas de hasta 93 km/h)."),
            ]
        );
    }

    // The days the gusts column marks, and no other: gusts above the threshold, a day without a
    // gust figure never.
    #[test]
    fn strong_wind_names_the_days_the_gusts_column_marks() {
        let at_threshold = days_with(vec![(0, windy(STRONG_GUST_KMH))]);
        let mut unknown = calm();
        unknown.gusts_kmh = None;
        let without_figure = days_with(vec![(0, unknown)]);
        let above = days_with(vec![(0, windy(60.1)), (1, windy(STRONG_GUST_KMH))]);

        assert_eq!(clause(strong_wind, Lang::Fr, &WEEK, &at_threshold), None);
        assert_eq!(clause(strong_wind, Lang::Fr, &WEEK, &without_figure), None);
        assert_eq!(clause(strong_wind, Lang::Fr, &WEEK, &[]), None);
        assert_eq!(
            clause(strong_wind, Lang::Fr, &WEEK, &above).as_deref(),
            Some("Vent fort en altitude mercredi (rafales jusqu’à 60 km/h)."),
            "60.1 km/h is written as the gusts column writes it"
        );
    }

    #[test]
    fn clear_sky_names_up_to_two_days_and_counts_more() {
        let weekend = days_with(vec![(3, sky_of(0)), (4, sky_of(0))]);
        let three = days_with(vec![(0, sky_of(0)), (3, sky_of(0)), (6, sky_of(0))]);

        let named = Lang::ALL.map(|lang| clause(clear_sky, lang, &WEEK, &weekend));
        let counted = Lang::ALL.map(|lang| clause(clear_sky, lang, &WEEK, &three));

        assert_eq!(
            named.each_ref().map(Option::as_deref),
            [
                Some("Grand beau samedi et dimanche."),
                Some("Clear skies on Saturday and Sunday."),
                Some("Cielo despejado el sábado y el domingo."),
            ]
        );
        assert_eq!(
            counted.each_ref().map(Option::as_deref),
            [
                Some("Grand beau sur 3 jours."),
                Some("Clear skies over 3 days."),
                Some("Cielo despejado durante 3 días."),
            ]
        );
        assert_eq!(
            clause(clear_sky, Lang::Fr, &WEEK, &days_with(vec![(3, sky_of(0))])).as_deref(),
            Some("Grand beau samedi.")
        );
    }

    // Code 1, "Mainly clear", is a cloudy row of the table: the sentence never calls it clear.
    #[test]
    fn clear_sky_counts_only_the_days_the_table_calls_sunny() {
        for code in [1, 2, 3, 45] {
            let week = vec![sky_of(code); 7];
            assert_eq!(
                clause(clear_sky, Lang::Fr, &WEEK, &week),
                None,
                "code {code}"
            );
        }
        let mut unknown = calm();
        unknown.jour.code = None;
        assert_eq!(clause(clear_sky, Lang::Fr, &WEEK, &[unknown]), None);
        for lang in Lang::ALL {
            assert_eq!(
                sky(lang, Some(CLEAR_SKY_CODE)),
                messages(lang).sky_sun,
                "{lang}: a clear day reads sunny in its row"
            );
        }
    }

    // Issue #126. The new snow of the recorded later days of Val Thorens at the top of the
    // pistes: 2.59 cm on Wednesday 30, which its table writes `+3 cm` and sets apart.
    #[test]
    fn coming_snow_names_the_first_later_day_with_snow_as_a_trend() {
        let later = days_with(vec![(0, snowy(2.59)), (1, snowy(4.48)), (2, snowy(15.82))]);

        let said = Lang::ALL.map(|lang| clause(coming_snow, lang, &LATER, &later));

        assert_eq!(
            said.each_ref().map(Option::as_deref),
            [
                Some("Neige à partir du mercredi 30, en tendance."),
                Some("Snow from Wednesday 30, as a trend."),
                Some("Nieve a partir del miércoles 30, como tendencia."),
            ]
        );
    }

    // The first row the later table sets apart, from half a centimetre: a day it writes `+0 cm`
    // is never named. The first of the month is written as a sentence writes it.
    #[test]
    fn coming_snow_starts_at_the_first_row_the_table_sets_apart() {
        let later = days_with(vec![(0, snowy(0.49)), (1, snowy(0.3)), (2, snowy(0.5))]);

        let said = Lang::ALL.map(|lang| clause(coming_snow, lang, &LATER, &later));

        assert_eq!(
            said.each_ref().map(Option::as_deref),
            [
                Some("Neige à partir du vendredi 1er, en tendance."),
                Some("Snow from Friday 1, as a trend."),
                Some("Nieve a partir del viernes 1, como tendencia."),
            ]
        );
        let mut unknown = calm();
        unknown.jour.fraiche_cm = None;
        for dry in [vec![snowy(0.49); 7], vec![unknown; 7], Vec::new()] {
            assert_eq!(clause(coming_snow, Lang::Fr, &LATER, &dry), None, "{dry:?}");
        }
    }

    /// The headline in `lang` of a week whose snow is `snow`, over `week` and `later`.
    fn headline(
        lang: Lang,
        snow: Option<WeekSnow>,
        week: &[StationDay],
        later: &[StationDay],
    ) -> Option<SnowHeadline> {
        let (week_dates, later_dates) = (owned(&WEEK), owned(&LATER));
        snow_headline(
            lang,
            snow,
            Days {
                dates: &week_dates,
                days: week,
            },
            Days {
                dates: &later_dates,
                days: later,
            },
        )
    }

    /// 132.09 cm of new snow over 7 days, 47.46 cm of them on the fifth, a Sunday.
    const SNOWY_WEEK: WeekSnow = WeekSnow {
        total_cm: 132.09,
        days: 7,
        peak: Some((4, 47.46)),
    };

    #[test]
    fn headline_goes_on_with_one_clause_per_kind_in_order() {
        let week = days_with(vec![
            (1, windy(106.9)),
            (2, windy(97.9)),
            (3, sky_of(0)),
            (
                4,
                StationDay {
                    gusts_kmh: Some(75.0),
                    ..sky_of(0)
                },
            ),
        ]);
        let later = days_with(vec![(1, snowy(4.48))]);

        let said = Lang::ALL.map(|lang| headline(lang, Some(SNOWY_WEEK), &week, &later));

        assert_eq!(
            said.each_ref()
                .map(|headline| headline.as_ref().map(|headline| headline.sentence.as_str())),
            [
                Some(
                    "en 7 jours, dont 47 cm dimanche. Vent fort en altitude jeudi, vendredi et \
                     dimanche (rafales jusqu’à 107 km/h). Grand beau samedi et dimanche. Neige à \
                     partir du jeudi 31, en tendance."
                ),
                Some(
                    "in 7 days, including 47 cm on Sunday. Strong wind at altitude on Thursday, \
                     Friday and Sunday (gusts up to 107 km/h). Clear skies on Saturday and \
                     Sunday. Snow from Thursday 31, as a trend."
                ),
                Some(
                    "en 7 días, de ellos 47 cm el domingo. Viento fuerte en altura el jueves, el \
                     viernes y el domingo (rachas de hasta 107 km/h). Cielo despejado el sábado y \
                     el domingo. Nieve a partir del jueves 31, como tendencia."
                ),
            ]
        );
        assert!(said.iter().all(|headline| {
            headline
                .as_ref()
                .and_then(|headline| headline.figure.as_deref())
                == Some("132 cm")
        }));
    }

    // A clause with nothing to say is left out: a week of snow alone reads as before issue #126,
    // character for character.
    #[test]
    fn headline_of_a_week_with_nothing_but_snow_is_the_snowfall_alone() {
        let quiet = vec![calm(); 7];

        for lang in Lang::ALL {
            let alone = snowfall(lang, 132.09, 7, Some((47.46, "2026-12-27")));
            assert_eq!(
                headline(lang, Some(SNOWY_WEEK), &quiet, &quiet),
                Some(alone),
                "{lang}"
            );
        }
        assert_eq!(
            headline(Lang::Fr, Some(SNOWY_WEEK), &quiet, &[]),
            Some(SnowHeadline {
                figure: Some("132 cm".to_owned()),
                sentence: "en 7 jours, dont 47 cm dimanche.".to_owned(),
            }),
            "no later day"
        );
        let dry = WeekSnow {
            total_cm: 0.28,
            days: 7,
            peak: Some((2, 0.28)),
        };
        assert_eq!(
            headline(Lang::Fr, Some(dry), &quiet, &quiet),
            Some(SnowHeadline {
                figure: None,
                sentence: "Aucune chute de neige prévue sur 7 jours.".to_owned(),
            })
        );
    }

    // The wind and the sky are read in the week only, the coming snow in the later days only.
    #[test]
    fn each_clause_reads_its_own_days() {
        let stormy = days_with(vec![(0, snowy(30.0)), (1, windy(121.3)), (2, sky_of(0))]);
        let quiet = vec![calm(); 7];

        assert_eq!(
            headline(Lang::Fr, None, &quiet, &stormy),
            Some(SnowHeadline {
                figure: None,
                sentence: "Neige à partir du mercredi 30, en tendance.".to_owned(),
            }),
            "neither the gusts nor the clear sky of the later days"
        );
        assert_eq!(
            headline(Lang::Fr, None, &stormy, &quiet).map(|headline| headline.sentence),
            Some(
                "Vent fort en altitude jeudi (rafales jusqu’à 121 km/h). Grand beau vendredi."
                    .to_owned()
            ),
            "not the new snow of the week"
        );
    }

    // Without a snowfall figure the other clauses still speak, without a total; with nothing to
    // say at all there is no headline.
    #[test]
    fn headline_without_snowfall_figures_keeps_its_other_clauses() {
        let quiet = vec![calm(); 7];
        let windy_week = days_with(vec![(1, windy(72.0))]);

        assert_eq!(
            headline(Lang::En, None, &windy_week, &quiet),
            Some(SnowHeadline {
                figure: None,
                sentence: "Strong wind at altitude on Thursday (gusts up to 72 km/h).".to_owned(),
            })
        );
        assert_eq!(headline(Lang::Fr, None, &quiet, &quiet), None);
        assert_eq!(headline(Lang::Fr, None, &[], &[]), None);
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
