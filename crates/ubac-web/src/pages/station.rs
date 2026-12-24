// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a station: the key figures of its ski domain, its figures of the day, its week,
//! its summary, the share of each piste colour and the kilometres of each, and its structured
//! data for search engines. The map, the link to the official piste maps and the ways of the map
//! are left to the script of the page, which reads where the station is in the page.
use super::frame::{Frame, fitting_title, localized};
use super::measured::MeasuredSnow;
use super::milliers;
use super::nearby::{Neighbour, left_out, neighbours};
use crate::avalanche::AvalancheView;
use crate::forecast::{
    Altitudes, Conditions, FORECAST_DAYS, SNOWY_DAY_CM, STRONG_GUST_KMH, StationBulletin,
    StationDay,
};
use crate::format::{
    Days, SnowHeadline, date_time, known_sky, long_date, number, rounded, short_day, signed,
    sky_icon, snow_headline, tenths, with_unit,
};
use crate::i18n::{Lang, Messages, fill, language_in, messages, plural};
use crate::summary::{Licence, Photo, Summary};
use askama::Template;
use core::fmt;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use ubac_core::domain::{DomainFigures, WayCategory};
use ubac_core::stations::{STATIONS, Station, country_name, region_name};

/// Icon of the bottom of the pistes: the one of its key figure.
const BOTTOM_ICON: &str = "bas";

/// Icon of the top of the pistes: the one of its key figure.
const TOP_ICON: &str = "sommet";

/// One end of the pistes a figure is forecast for: its bottom or its top.
#[derive(Clone, Debug, PartialEq)]
struct End {
    /// Icon drawn in front of a figure of this end, and in the key of the two ends.
    icon: &'static str,
    /// Name of the end in the key: the legend of its key figure, such as `Haut des pistes`.
    label: &'static str,
    /// Its altitude with its unit, such as `2 455 m`.
    altitude: String,
    /// What follows a figure of this end for a reader who does not see its icon: `à 2 455 m`.
    words: String,
}

impl End {
    fn new(lang: Lang, icon: &'static str, label: &'static str, altitude_m: u32) -> Self {
        let altitude = metres(lang, altitude_m);
        Self {
            icon,
            label,
            words: fill(messages(lang).at_altitude, &[("altitude", &altitude)]),
            altitude,
        }
    }
}

/// An altitude with its unit, such as `2 455 m`.
fn metres(lang: Lang, altitude_m: u32) -> String {
    format!("{} m", milliers(lang, altitude_m))
}

/// The two ends of the pistes of a station whose forecast is asked at both.
#[derive(Clone, Debug, PartialEq)]
struct Ends {
    top: End,
    bottom: End,
}

impl Ends {
    /// The ends at these altitudes, named in `lang`.
    fn new(lang: Lang, top_m: u32, bottom_m: u32) -> Self {
        let t = messages(lang);
        Self {
            top: End::new(lang, TOP_ICON, t.pistes_top, top_m),
            bottom: End::new(lang, BOTTOM_ICON, t.pistes_bottom, bottom_m),
        }
    }

    /// Both ends in the order the page shows them: the top first.
    const fn both(&self) -> [&End; 2] {
        [&self.top, &self.bottom]
    }
}

/// The figure of the bottom of the pistes, next to the one of their top.
#[derive(Debug, PartialEq)]
struct Lower {
    end: End,
    value: String,
    /// Icon of the sky at the bottom, in the sky column of a table only.
    icon: Option<&'static str>,
}

/// One figure of the band, with its legend: a tile of the dark card, or a key figure of the ski
/// domain.
#[derive(Debug, PartialEq)]
struct Tile {
    /// Name of the icon drawn in front of the legend: a `<symbol>` of `web/icons.html`. The
    /// icon is decoration, the legend says the same thing in words.
    icon: &'static str,
    label: &'static str,
    value: String,
    /// The end of the pistes `value` is for. `None` for a figure that is not about one end: a
    /// key figure, a forecast at the reference altitude, or the same figure at both ends.
    end: Option<End>,
    /// The figure of the bottom of the pistes, when it is not the one of the top.
    lower: Option<Lower>,
    /// Whether `value` is the figure of the card to read first, which the page draws in the
    /// accent colour: the new snow of the day when some falls, never a zero (issue #125).
    accent: bool,
    /// The mark of a strong wind, in words, in the tile of the gusts of such a day: the same mark
    /// as in the gusts column of the tables.
    mark: Option<&'static str>,
}

impl Tile {
    /// A figure with its icon and its legend, about no end of the pistes, drawn as any other.
    const fn plain(icon: &'static str, label: &'static str, value: String) -> Self {
        Self {
            icon,
            label,
            value,
            end: None,
            lower: None,
            accent: false,
            mark: None,
        }
    }
}

/// The tile of a measure of a forecast, given its icon, its legend, its value at the top and its
/// value at the bottom of the pistes. Without `ends` the measure is read at one altitude: there
/// is no bottom. With them, a measure that reads the same at both ends is one figure, a measure
/// that differs is the top with the bottom beside it, and a measure one end lacks is the figure
/// of the other, marked as such. `None` for a measure without any value: its tile is left out.
fn forecast_tile(
    ends: Option<&Ends>,
    icon: &'static str,
    label: &'static str,
    top: Option<String>,
    bottom: Option<String>,
) -> Option<Tile> {
    let (value, end, lower) = match (ends, top, bottom) {
        (None, top, _) => (top?, None, None),
        (Some(_), Some(top), Some(bottom)) if top == bottom => (top, None, None),
        (Some(ends), Some(top), bottom) => (
            top,
            Some(ends.top.clone()),
            bottom.map(|value| Lower {
                end: ends.bottom.clone(),
                value,
                icon: None,
            }),
        ),
        (Some(ends), None, bottom) => (bottom?, Some(ends.bottom.clone()), None),
    };
    Some(Tile {
        end,
        lower,
        ..Tile::plain(icon, label, value)
    })
}

/// The tiles of the measures that have a value, each given as its icon, its legend and its
/// value: a missing one is left out.
fn tiles<const N: usize>(measures: [(&'static str, &'static str, Option<String>); N]) -> Vec<Tile> {
    measures
        .into_iter()
        .filter_map(|(icon, label, value)| Some(Tile::plain(icon, label, value?)))
        .collect()
}

/// The key figures of a ski domain, for the strip of the header: the altitudes of the bottom and
/// of the top of its pistes, its kilometres of pistes and the number of its lifts, written in
/// `lang`. A figure the station does not hold is left out, and so are pistes that do not round
/// to a kilometre: the strip never shows a zero or a dash. Without `domain` it is empty.
fn key_figures(lang: Lang, domain: Option<&DomainFigures>) -> Vec<Tile> {
    let Some(domain) = domain else {
        return Vec::new();
    };
    let t = messages(lang);
    let metres = |altitude: Option<i32>| with_unit(lang, altitude.map(f64::from), "m");
    let lifts = domain.lifts.filter(|count| *count > 0);
    tiles([
        (BOTTOM_ICON, t.pistes_bottom, metres(domain.bottom_m)),
        (TOP_ICON, t.pistes_top, metres(domain.top_m)),
        (
            "piste",
            t.pistes_length,
            with_unit(lang, domain.piste_km().filter(|km| *km >= 0.5), "km"),
        ),
        (
            "remontee",
            // The legend follows the count: "1 remontée", "12 remontées".
            lifts.map_or(t.lift_count_other, |count| {
                plural(
                    lang,
                    usize::try_from(count).unwrap_or(usize::MAX),
                    t.lift_count_one,
                    t.lift_count_other,
                )
            }),
            lifts.map(|count| milliers(lang, count)),
        ),
    ])
}

/// Icon of the header of the sky. A cell and the tile of the moment draw the icon of their own
/// sky instead.
const SKY_ICON: &str = "nuages";

/// Icon of the gusts, drawn again in the mark of a strong wind.
const GUSTS_ICON: &str = "rafales";

/// Icon of the level where it freezes.
const FREEZING_ICON: &str = "isotherme";

/// New snow of a day with its sign, such as `+12 cm`.
fn fresh(lang: Lang, day: &StationDay) -> Option<String> {
    let fall = day.jour.fraiche_cm?;
    Some(format!("{} cm", signed(lang, "+", Some(fall))))
}

/// A measure of a day: a column of the table of forecasts.
///
/// The snow on the ground is no column (issue #122): past today it is not weather. The model
/// `best_match` picks changes along the forecast, each with its own snowpack, and the depth jumps
/// at each changeover without a flake of new snow. The day card shows the depth of today alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Measure {
    /// The column whose cells carry the icon of their own sky.
    Sky,
    High,
    Low,
    Fresh,
    Wind,
    /// The column that carries the mark of a strong wind.
    Gusts,
    FreezingLevel,
}

impl Measure {
    /// The measures of a day, in the order of the columns of the table.
    const ALL: [Self; 7] = [
        Self::Sky,
        Self::High,
        Self::Low,
        Self::Fresh,
        Self::Wind,
        Self::Gusts,
        Self::FreezingLevel,
    ];

    /// Whether the measure is read at each end of the pistes, for a station forecast at both.
    ///
    /// The 0 °C level is not (issue #125): it is one altitude of the air, and the two locations
    /// of the query give two of them, as two grid cells do. Two values would read as a
    /// contradiction, so its column gives one per day, the one of the query of the top, which
    /// keeps the air above the ski area.
    const fn at_each_end(self) -> bool {
        !matches!(self, Self::FreezingLevel)
    }

    /// Icon of the header of the column.
    const fn icon(self) -> &'static str {
        match self {
            Self::Sky => SKY_ICON,
            Self::High => "chaud",
            Self::Low => "froid",
            Self::Fresh => "flocon",
            Self::Wind => "vent",
            Self::Gusts => GUSTS_ICON,
            Self::FreezingLevel => FREEZING_ICON,
        }
    }

    /// Header of the column.
    const fn label(self, t: &Messages) -> &'static str {
        match self {
            Self::Sky => t.sky,
            Self::High => t.max,
            Self::Low => t.min,
            Self::Fresh => t.fresh_snow,
            Self::Wind => t.wind,
            Self::Gusts => t.gusts,
            Self::FreezingLevel => t.freezing_level,
        }
    }

    /// Text of the measure for `day`, or `None` when the day does not hold it.
    fn text(self, lang: Lang, day: &StationDay) -> Option<String> {
        match self {
            Self::Sky => known_sky(lang, day.jour.code).map(str::to_owned),
            Self::High => with_unit(lang, day.jour.temp_max, "°C"),
            Self::Low => with_unit(lang, day.jour.temp_min, "°C"),
            Self::Fresh => fresh(lang, day),
            Self::Wind => with_unit(lang, day.jour.vent_kmh, "km/h"),
            Self::Gusts => with_unit(lang, day.gusts_kmh, "km/h"),
            Self::FreezingLevel => with_unit(lang, day.freezing_level_m, "m"),
        }
    }
}

/// Header of one column of a table of forecasts.
#[derive(Debug, PartialEq)]
struct Column {
    icon: &'static str,
    label: &'static str,
}

/// One measure of one day. The header of its column is repeated as `label`: the table shown as
/// one card per day writes it in front of the value.
#[derive(Debug, PartialEq)]
struct Cell {
    label: &'static str,
    /// `None` when Open-Meteo gave no value: the cell stays empty, without a dash or a zero.
    value: Option<String>,
    /// Icon of the sky of the day, in the sky column only, when the day has a weather code.
    icon: Option<&'static str>,
    /// The mark of a strong wind, in words, in the gusts of such a day: the mark is never a
    /// colour alone.
    mark: Option<&'static str>,
    /// The end of the pistes `value` is for, in a column that shows both ends.
    end: Option<End>,
    /// The value at the bottom of the pistes, in a column that shows both ends.
    lower: Option<Lower>,
}

/// One day of a table of forecasts.
#[derive(Debug, PartialEq)]
struct DayRow {
    /// Whether snow falls that day: the row is then set apart.
    snow: bool,
    day: String,
    /// One cell per column of the table, in their order.
    cells: Vec<Cell>,
}

/// Some days of a station as a table: one row per day, one column per measure. A measure that
/// no day holds has no column.
///
/// For a station forecast at both ends of its pistes, a column shows both ends when its measure
/// reads differently at the bottom on at least one day of the table: each cell then holds the
/// top and, under it, the bottom. A measure that reads the same at both ends on every day keeps
/// one figure per day, and the table names it in `same`. A measure not read at each end, the
/// 0 °C level, gives the figure of the top alone, and `same` does not name it.
#[derive(Debug, PartialEq)]
struct Table {
    caption: String,
    /// The key of the two ends, for a station forecast at both.
    ends: Option<Ends>,
    columns: Vec<Column>,
    rows: Vec<DayRow>,
    /// The sentence that names the measures shown once because both ends read the same.
    same: Option<String>,
}

impl Table {
    /// The table of `days`, one per date of `dates`, written in `lang`. `lower` holds the days
    /// at the bottom of the pistes, one per date too, and the two ends, when the station is
    /// forecast at both: `days` are then those of the top.
    fn new(
        lang: Lang,
        dates: &[String],
        days: &[StationDay],
        lower: Option<(&[StationDay], &Ends)>,
    ) -> Self {
        let t = messages(lang);
        let bottom_days = lower.map_or(&[][..], |(bottom, _)| bottom);
        let ends = lower.map(|(_, ends)| ends);
        // The days at the bottom a measure is read on: none for a measure of the top alone.
        let bottom_of = |measure: Measure| {
            if measure.at_each_end() {
                bottom_days
            } else {
                &[]
            }
        };
        let measures: Vec<Measure> = Measure::ALL
            .into_iter()
            .filter(|measure| {
                days.iter()
                    .chain(bottom_of(*measure))
                    .any(|day| measure.text(lang, day).is_some())
            })
            .collect();
        // Whether a measure read at each end reads differently at the bottom on a day of this
        // table.
        let differs = |measure: Measure| {
            ends.is_some()
                && measure.at_each_end()
                && (0..dates.len()).any(|position| {
                    let text = |days: &[StationDay]| {
                        days.get(position).and_then(|day| measure.text(lang, day))
                    };
                    text(days) != text(bottom_days)
                })
        };
        let shown_twice: Vec<bool> = measures.iter().map(|measure| differs(*measure)).collect();
        let same: Vec<&str> = measures
            .iter()
            .zip(&shown_twice)
            .filter(|(measure, twice)| measure.at_each_end() && !**twice)
            .map(|(measure, _)| measure.label(t))
            .collect();
        let same = (ends.is_some() && !same.is_empty())
            .then(|| fill(t.same_at_both, &[("measures", &same.join(", "))]));
        let caption = match (dates.first(), dates.last()) {
            (Some(first), Some(last)) if first != last => fill(
                t.caption_range,
                &[
                    ("first", &short_day(lang, first)),
                    ("last", &short_day(lang, last)),
                ],
            ),
            (Some(only), _) => fill(t.caption_day, &[("day", &short_day(lang, only))]),
            _ => t.caption_none.to_owned(),
        };
        let sky = |measure: Measure, day: &StationDay| {
            if measure == Measure::Sky {
                sky_icon(day.jour.code)
            } else {
                None
            }
        };
        Self {
            caption,
            ends: ends.cloned(),
            columns: measures
                .iter()
                .map(|measure| Column {
                    icon: measure.icon(),
                    label: measure.label(t),
                })
                .collect(),
            rows: dates
                .iter()
                .zip(days)
                .enumerate()
                .map(|(position, (date, day))| DayRow {
                    snow: day.jour.fraiche_cm >= Some(SNOWY_DAY_CM),
                    day: short_day(lang, date),
                    cells: measures
                        .iter()
                        .zip(&shown_twice)
                        .map(|(measure, twice)| {
                            let value = measure.text(lang, day);
                            let both = ends.filter(|_| *twice);
                            Cell {
                                label: measure.label(t),
                                end: both
                                    .filter(|_| value.is_some())
                                    .map(|ends| ends.top.clone()),
                                lower: both.and_then(|ends| {
                                    let bottom = bottom_days.get(position)?;
                                    Some(Lower {
                                        end: ends.bottom.clone(),
                                        value: measure.text(lang, bottom)?,
                                        icon: sky(*measure, bottom),
                                    })
                                }),
                                value,
                                icon: sky(*measure, day),
                                mark: (*measure == Measure::Gusts && day.strong_wind())
                                    .then_some(t.strong_wind),
                            }
                        })
                        .collect(),
                })
                .collect(),
            same,
        }
    }
}

/// The days after the week, behind a disclosure.
#[derive(Debug, PartialEq)]
struct Later {
    /// Label of the disclosure, which says that these days are less certain.
    label: String,
    table: Table,
}

/// The figures of a station, when Open-Meteo answered.
///
/// For a station forecast at both ends of its pistes, the tiles and the tables hold the top and
/// the bottom. The headline of the week and the mark of a strong wind are those of the top.
#[derive(Debug, PartialEq)]
struct Figures {
    /// The key of the two ends of the pistes, for a station forecast at both.
    ends: Option<Ends>,
    /// The figures of the day, for the dark card: the snow on the ground of today among them,
    /// which no table repeats for the days after.
    today: Vec<Tile>,
    /// The conditions at the time of the forecast: the temperature and the gusts of the moment,
    /// the sky of the day and the 0 °C level of the hour. Empty when Open-Meteo gave none: the
    /// block is then left out.
    now: Vec<Tile>,
    /// The headline of the week: its new snow, then its days of strong wind, its clear days and
    /// the first day with snow of the days after it (issue #126). `None` when it has nothing to
    /// say: no day has a snowfall figure, and nothing else is worth a clause.
    snow: Option<SnowHeadline>,
    /// The first [`FORECAST_DAYS`] days.
    week: Table,
    /// The days after them, when the forecast goes further.
    later: Option<Later>,
    /// What a strong wind means, when a day of either table is marked.
    strong_wind: Option<String>,
}

impl Figures {
    /// The figures of `bulletin`, written in `lang`. `None` when it has no day.
    fn new(lang: Lang, bulletin: &StationBulletin) -> Option<Self> {
        let t = messages(lang);
        let today = bulletin.days.first()?;
        let split = FORECAST_DAYS
            .min(bulletin.days.len())
            .min(bulletin.dates.len());
        let (week_dates, later_dates) = bulletin.dates.split_at(split);
        let (week_days, later_days) = bulletin.days.split_at(split);
        let lower = bulletin.lower.as_ref();
        let ends = lower.map(|lower| Ends::new(lang, bulletin.altitude_m, lower.altitude_m));
        // The days at the bottom of the pistes, cut as the days of the top are.
        let (week_lower, later_lower) = lower.map_or((&[][..], &[][..]), |lower| {
            lower.days.split_at(split.min(lower.days.len()))
        });
        let below = |days| ends.as_ref().map(|ends| (days, ends));
        let now = {
            let top = bulletin.current.as_ref();
            let bottom = lower.and_then(|lower| lower.current.as_ref());
            // A measure of the moment, at the top and at the bottom.
            let pair = |text: fn(Lang, &Conditions) -> Option<String>| {
                (
                    top.and_then(|now| text(lang, now)),
                    bottom.and_then(|now| text(lang, now)),
                )
            };
            let temperature = pair(|lang, now| with_unit(lang, now.temperature, "°C"));
            // The sky of the day, not of the moment: the query asks no code of the moment since
            // issue #120, and the tile says so.
            let sky = pair(|lang, now| known_sky(lang, now.day_code).map(str::to_owned));
            let gusts = pair(|lang, now| with_unit(lang, now.gusts_kmh, "km/h"));
            // One altitude of the air, the one of the query of the top, about no end of the
            // pistes: one figure, as in the tables (issue #125).
            let freezing = top.and_then(|now| with_unit(lang, now.freezing_level_m, "m"));
            // The icon of the sky of the day: the one of the figure the tile reads first.
            let sky_today = top
                .and_then(|now| sky_icon(now.day_code))
                .or_else(|| bottom.and_then(|now| sky_icon(now.day_code)))
                .unwrap_or(SKY_ICON);
            [
                forecast_tile(
                    ends.as_ref(),
                    "thermometre",
                    t.temperature,
                    temperature.0,
                    temperature.1,
                ),
                forecast_tile(ends.as_ref(), sky_today, t.sky_today, sky.0, sky.1),
                forecast_tile(ends.as_ref(), GUSTS_ICON, t.gusts, gusts.0, gusts.1),
                forecast_tile(None, FREEZING_ICON, t.freezing_level, freezing, None),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        // What the headline says of the week and of the days after it is read at the top of the
        // pistes, as the new snow of the week and the mark of a strong wind are.
        let snow = snow_headline(
            lang,
            bulletin.week_snow(),
            Days {
                dates: week_dates,
                days: week_days,
            },
            Days {
                dates: later_dates,
                days: later_days,
            },
        );
        let later = (!later_days.is_empty()).then(|| Later {
            label: if later_days.len() == 1 {
                fill(t.later_one, &[("day", &(split + 1).to_string())])
            } else {
                fill(
                    t.later_other,
                    &[
                        ("first", &(split + 1).to_string()),
                        ("last", &(split + later_days.len()).to_string()),
                    ],
                )
            },
            table: Table::new(lang, later_dates, later_days, below(later_lower)),
        });
        let strong_wind = bulletin.days.iter().any(StationDay::strong_wind).then(|| {
            fill(
                t.strong_wind_notice,
                &[
                    ("mark", t.strong_wind),
                    ("speed", &number(lang, Some(STRONG_GUST_KMH))),
                ],
            )
        });
        let today_lower = lower.and_then(|lower| lower.days.first());
        // A measure of the day at the bottom of the pistes.
        let at_bottom = |text: fn(Lang, &StationDay) -> Option<String>| {
            today_lower.and_then(|day| text(lang, day))
        };
        // The snow on the ground of today, the only day the page shows it: the tables leave it
        // out (issue #122). The note of the card says it is a model figure, not a reading.
        let ground: fn(Lang, &StationDay) -> Option<String> =
            |lang, day| with_unit(lang, day.jour.neige_cm, "cm");
        // The strongest gust of the day, as in the gusts column of the tables: the strongest
        // wind of the day would call calm a day the table marks as one of strong wind (issue
        // #125).
        let gusts: fn(Lang, &StationDay) -> Option<String> =
            |lang, day| with_unit(lang, day.gusts_kmh, "km/h");
        // The new snow the tile reads first: the one of the top, or the one of the bottom when
        // the top has none. It draws the eye only when some falls: a figure that rounds to
        // `+0 cm` keeps the colour of the others (issue #125).
        let falls = today
            .jour
            .fraiche_cm
            .or_else(|| today_lower.and_then(|day| day.jour.fraiche_cm))
            .is_some_and(|fall| rounded(fall) > 0);
        Some(Self {
            today: [
                forecast_tile(
                    ends.as_ref(),
                    "sol",
                    t.snow_on_ground,
                    ground(lang, today),
                    at_bottom(ground),
                ),
                forecast_tile(
                    ends.as_ref(),
                    "flocon",
                    t.fresh_today,
                    fresh(lang, today),
                    at_bottom(fresh),
                )
                .map(|tile| Tile {
                    accent: falls,
                    ..tile
                }),
                forecast_tile(
                    ends.as_ref(),
                    GUSTS_ICON,
                    t.max_gust,
                    gusts(lang, today),
                    at_bottom(gusts),
                )
                // The mark of the gusts column on the same day: the one of the top.
                .map(|tile| Tile {
                    mark: today.strong_wind().then_some(t.strong_wind),
                    ..tile
                }),
            ]
            .into_iter()
            .flatten()
            .collect(),
            now,
            snow,
            week: Table::new(lang, week_dates, week_days, below(week_lower)),
            later,
            strong_wind,
            ends,
        })
    }
}

/// The piste categories in the order of the bar, by difficulty and then the pistes of another
/// kind, each with the class of its colour in `web/style.css` and its label. A lift is not a
/// piste: it has no part in the bar.
const fn piste_colours(t: &Messages) -> [(WayCategory, &'static str, &'static str); 5] {
    [
        (WayCategory::Novice, "novice", t.runs_green),
        (WayCategory::Easy, "easy", t.runs_blue),
        (WayCategory::Intermediate, "intermediate", t.runs_red),
        (WayCategory::Advanced, "advanced", t.runs_black),
        (WayCategory::Other, "autre", t.runs_other),
    ]
}

/// Shortest length of a category that has a part in the bar, in kilometres: a shorter one is
/// written `0 km`. The table under the bar ([`area_rows`]) leaves out the same categories, so
/// the bar and the table name the same colours.
const SHOWN_FROM_KM: f64 = 0.05;

/// The whole of the bar, in the unit of its shares: tenths of a percent.
const WHOLE: u32 = 1000;

/// Share of each of `lengths` in their sum, in tenths of a percent. The shares add up to
/// [`WHOLE`] exactly: each is rounded down, and the tenths left over go to the lengths that
/// lost the most, the first on a tie (the largest remainder method). A length never has a
/// share of zero: it takes a tenth from the largest. `lengths` are positive, and at most a few.
fn shares(lengths: &[f64]) -> Vec<u32> {
    let total: f64 = lengths.iter().sum();
    let exact: Vec<f64> = lengths
        .iter()
        .map(|length| length / total * f64::from(WHOLE))
        .collect();
    // A share is between 0 and 1000: the cast loses nothing, and gives 0 for a NaN.
    let mut parts: Vec<u32> = exact.iter().map(|share| share.floor() as u32).collect();
    let mut by_loss: Vec<usize> = (0..parts.len()).collect();
    by_loss.sort_by(|a, b| exact[*b].fract().total_cmp(&exact[*a].fract()));
    let left_over = WHOLE.saturating_sub(parts.iter().sum());
    for position in by_loss.into_iter().take(left_over as usize) {
        parts[position] += 1;
    }
    for position in 0..parts.len() {
        if parts[position] == 0
            && let Some(largest) = parts.iter_mut().max()
            && *largest > 1
        {
            *largest -= 1;
            parts[position] = 1;
        }
    }
    parts
}

/// Tenths of a percent as the percentage an SVG attribute holds: `287` gives `28.7`, with a
/// full stop in every language.
fn percentage(tenths: u32) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// One colour of the bar.
#[derive(Debug, PartialEq)]
struct PisteShare {
    /// Class of the colour in `web/style.css`, the one of the dot of the same category.
    class: &'static str,
    /// Where the segment starts and how wide it is, in percent of the bar.
    x: String,
    width: String,
    /// The colour and its share in words, such as `Bleues 33,6 %`.
    text: String,
}

/// The share of each piste colour in the kilometres of pistes of a station, drawn as a stacked
/// bar above the list of the domain.
#[derive(Debug, PartialEq)]
struct PisteBar {
    /// The text alternative of the bar: every colour with its share, in the order of the bar.
    label: String,
    shares: Vec<PisteShare>,
}

impl PisteBar {
    /// The bar of a domain whose categories have the lengths `km`, written in `lang`. `None`
    /// when the domain has no piste to show: the page then draws no bar.
    fn new(lang: Lang, km: &BTreeMap<WayCategory, f64>) -> Option<Self> {
        let t = messages(lang);
        let (colours, lengths): (Vec<_>, Vec<f64>) = piste_colours(t)
            .into_iter()
            .filter_map(|(category, class, label)| {
                let length = *km.get(&category)?;
                (length >= SHOWN_FROM_KM).then_some(((class, label), length))
            })
            .unzip();
        if colours.is_empty() {
            return None;
        }
        let mut start = 0;
        let shares: Vec<PisteShare> = colours
            .into_iter()
            .zip(shares(&lengths))
            .map(|((class, label), share)| {
                let x = percentage(start);
                start += share;
                PisteShare {
                    class,
                    x,
                    width: percentage(share),
                    text: fill(
                        t.runs_share,
                        &[("colour", label), ("share", &tenths(lang, share))],
                    ),
                }
            })
            .collect();
        let listed: Vec<&str> = shares.iter().map(|share| share.text.as_str()).collect();
        Some(Self {
            label: fill(t.runs_shares, &[("shares", &listed.join(", "))]),
            shares,
        })
    }
}

/// One row of the table of the domain: a kind of way with the class of its dot in
/// `web/style.css`, its label and its length.
#[derive(Debug, PartialEq)]
struct AreaRow {
    class: &'static str,
    label: &'static str,
    /// The kilometres of the kind, such as `12,3 km`.
    length: String,
}

/// A length in kilometres written in `lang` with one decimal at most, such as `12,3 km`: the
/// writing of `toLocaleString(lang, {maximumFractionDigits: 1})`, which the script of the page
/// used before the server wrote the table. The distance to a nearby station is written the
/// same way.
pub(super) fn kilometres(lang: Lang, km: f64) -> String {
    // A length of a domain is positive and far below the largest `u32` in tenths: a value out
    // of range could only come from a broken file, and is written as a zero.
    let in_tenths = u32::try_from(rounded(km * 10.0)).unwrap_or(0);
    format!("{} km", tenths(lang, in_tenths))
}

/// The table of the domain of a station whose kinds of way have the lengths `km`, written in
/// `lang` from the figures the catalogue holds (issue #127): the pistes in the order of the bar,
/// by difficulty, then the lifts. A kind shorter than [`SHOWN_FROM_KM`] is left out, as in the
/// bar. Empty when no kind is left: the page then says that OpenSkiData holds no piste.
fn area_rows(lang: Lang, km: &BTreeMap<WayCategory, f64>) -> Vec<AreaRow> {
    let t = messages(lang);
    piste_colours(t)
        .into_iter()
        .chain([(WayCategory::Lift, "remontee", t.lifts)])
        .filter_map(|(category, class, label)| {
            let length = *km.get(&category)?;
            (length >= SHOWN_FROM_KM).then(|| AreaRow {
                class,
                label,
                length: kilometres(lang, length),
            })
        })
        .collect()
}

/// A JSON-LD document, written whole into a `<script type="application/ld+json">` element of
/// the page. A script element holds raw text, where HTML entities are not read: Askama must
/// not escape it (`|safe` in `web/resort.html`), or `&#34;` would break the JSON. Instead each
/// `<` is written `\u003c`, which JSON reads back as `<`, so no text of the document, a name of
/// the catalogue or a description, can close the element (`</script>`) or open a comment
/// (`<!--`). A `<` can only stand inside a JSON string, so the document stays valid JSON.
#[derive(Debug, PartialEq)]
struct JsonLd(String);

impl JsonLd {
    fn new(document: &Value) -> Self {
        Self(document.to_string().replace('<', "\\u003c"))
    }
}

impl fmt::Display for JsonLd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a station page tells search engines in its own words (issue #127), each a JSON-LD
/// document of schema.org: the station as a `SkiResort`, and the way to it from the page of its
/// country as a `BreadcrumbList`.
struct StructuredData<'a> {
    station: &'a Station,
    lang: Lang,
    /// The whole URL of the page, its canonical URL.
    url: &'a str,
    /// The whole URL of the page of the country, in the language of the page.
    country_url: &'a str,
    country: &'a str,
    /// The description of the page, its `<meta name="description">`.
    description: &'a str,
}

impl StructuredData<'_> {
    /// The two documents, `SkiResort` then `BreadcrumbList`. The country is its ISO 3166-1
    /// alpha-2 code, the writing schema.org recommends for `addressCountry`; the region, when
    /// the station has one, its name in the language of the page. The elevation is the altitude
    /// of the station in metres, the unit schema.org reads in a bare number.
    fn documents(&self) -> Vec<JsonLd> {
        let station = self.station;
        let mut address = json!({
            "@type": "PostalAddress",
            "addressCountry": station.pays.to_ascii_uppercase(),
        });
        if let Some(region) = &station.region {
            address["addressRegion"] = json!(region_name(self.lang, region));
        }
        let resort = json!({
            "@context": "https://schema.org",
            "@type": "SkiResort",
            "name": station.nom,
            "url": self.url,
            "description": self.description,
            "geo": {
                "@type": "GeoCoordinates",
                "latitude": station.lat,
                "longitude": station.lon,
                "elevation": station.alt,
            },
            "address": address,
        });
        let breadcrumb = json!({
            "@context": "https://schema.org",
            "@type": "BreadcrumbList",
            "itemListElement": [
                {
                    "@type": "ListItem",
                    "position": 1,
                    "name": self.country,
                    "item": self.country_url,
                },
                {
                    "@type": "ListItem",
                    "position": 2,
                    "name": station.nom,
                    "item": self.url,
                },
            ],
        });
        vec![JsonLd::new(&resort), JsonLd::new(&breadcrumb)]
    }
}

/// Path of the page of the station `slug` after the language: the canonical path of the page,
/// which the sitemap lists too.
pub(super) fn station_path(slug: &str) -> String {
    format!("/resort/{slug}")
}

/// The sentence that dates the forecast of `bulletin`, written in `lang`: when it was fetched
/// from Open-Meteo, on the clock of the station, such as `Prévision récupérée le 17 décembre à
/// 10 h 05 (heure de la station).` The time is the one kept with the forecast, so a page written
/// from a stored forecast says when that forecast was fetched. `None` when the bulletin does not
/// know it: the page then names Open-Meteo without a date.
fn forecast_fetched(lang: Lang, bulletin: &StationBulletin) -> Option<String> {
    let fetched = bulletin.fetched?;
    let date = date_time(lang, fetched.at, fetched.utc_offset_seconds)?;
    Some(fill(messages(lang).forecast_fetched, &[("date", &date)]))
}

/// The sentence that dates the ski domain, written in `lang`: the day OpenSkiData finished
/// building the dump its file was written from, such as `Export OpenSkiData du 16 décembre 2026
/// (UTC).` The day is the UTC one, and the sentence says so: a dump is built once for the whole
/// world, and its day in the zone of the station would need an offset the station does not
/// hold. `None` for a station without figures and for figures without a date: the page then
/// names the sources of the domain alone.
fn domain_dated(lang: Lang, domain: Option<&DomainFigures>) -> Option<String> {
    let built_at = domain?.dump_built_at.as_ref()?;
    let date = long_date(lang, built_at.utc_day())?;
    Some(fill(messages(lang).area_dump_date, &[("date", &date)]))
}

/// The photo of the article of a summary as the page shows it (issue #128): the thumbnail with
/// its size, so the page keeps its place before it loads, a text for those who cannot see it,
/// and its credit, the author, the licence and the page of the file on Commons.
#[derive(Debug, PartialEq)]
struct PhotoView<'a> {
    src: &'a str,
    width: u32,
    height: u32,
    /// The text of `alt`, in the language of the page: the photo illustrates an article, whose
    /// title it names, and the server knows nothing more of what it shows.
    alt: String,
    author: Option<&'a str>,
    /// The name of the licence in the language of the page: `CC BY-SA 3.0`, `domaine public`.
    licence: String,
    licence_url: Option<&'a str>,
    /// The page of the file on Commons.
    page: &'a str,
}

impl<'a> PhotoView<'a> {
    /// `photo` of the article `title` on a page written in `lang`; `None` when its licence has
    /// no name, which a sound photo always has.
    fn new(lang: Lang, title: &str, photo: &'a Photo) -> Option<Self> {
        Some(Self {
            src: &photo.src,
            width: photo.width,
            height: photo.height,
            alt: fill(messages(lang).photo_alt, &[("title", title)]),
            author: photo.author.as_deref(),
            licence: Licence::name(&photo.licence, lang)?,
            licence_url: photo.licence_url.as_deref(),
            page: &photo.page,
        })
    }
}

/// The summary of a station as its page shows it: the text, and the credit Wikipedia asks for.
#[derive(Debug, PartialEq)]
struct SummaryView<'a> {
    extract: &'a str,
    url: &'a str,
    /// Code of the language of the text, for its `lang` attribute: a screen reader then reads
    /// a text of another language with the right voice.
    lang: &'static str,
    /// The credit: the source, the title of the article and its licence.
    source: String,
    /// What says that the text is in another language than the page, when it is.
    other_language: Option<String>,
    /// The photo of the article, above its text. `None` when it has none a page may show.
    photo: Option<PhotoView<'a>>,
}

impl<'a> SummaryView<'a> {
    /// `summary` on a page written in `lang`.
    fn new(lang: Lang, summary: &'a Summary) -> Self {
        let t = messages(lang);
        Self {
            extract: &summary.extract,
            url: &summary.url,
            lang: summary.lang.code(),
            source: fill(t.summary_source, &[("title", &summary.title)]),
            other_language: (summary.lang != lang).then(|| {
                fill(
                    t.summary_other_language,
                    &[("language", language_in(t, summary.lang))],
                )
            }),
            photo: summary
                .photo
                .as_ref()
                .and_then(|photo| PhotoView::new(lang, &summary.title, photo)),
        }
    }
}

/// The note under the nearby stations of `station`: the distances are as the crow flies, and,
/// when the list leaves out parts of its own ski area, their names. No sentence says that
/// parts are left out when none is: the rule finds the parts that share a source of
/// OpenSkiData, not every part of a ski area.
fn nearby_note(t: &Messages, station: &Station) -> String {
    let names = left_out(station, &STATIONS);
    if names.is_empty() {
        return t.nearby_note.to_owned();
    }
    let left_out = fill(t.nearby_left_out, &[("names", &names.join(", "))]);
    format!("{} {left_out}", t.nearby_note)
}

/// The region of a station under its name, after its country (issue #128): its name in the
/// language of the page, and a link to its group on the page of the country.
#[derive(Debug, PartialEq)]
struct RegionLink<'a> {
    name: &'a str,
    /// The group of the region on the page of the country: `/fr/country/fr#region-fr-73`.
    href: String,
}

impl<'a> RegionLink<'a> {
    /// The region of `station` on its page in `lang`, whose country page is at `country_href`;
    /// `None` for a station without a region, whose country then stands alone.
    fn new(lang: Lang, station: &'a Station, country_href: &str) -> Option<Self> {
        let code = station.region.as_deref()?;
        Some(Self {
            name: region_name(lang, code),
            href: format!("{country_href}#region-{}", code.to_ascii_lowercase()),
        })
    }
}

/// The texts of a station page, placed by `web/resort.html`.
#[derive(Debug, Template)]
#[template(path = "resort.html")]
pub(super) struct StationPage<'a> {
    /// The texts of the language of the page.
    t: &'static Messages,
    frame: Frame,
    name: &'a str,
    slug: &'a str,
    country: &'a str,
    /// Address of the page of the country, in the language of the page.
    country_href: String,
    title: String,
    description: String,
    /// The link back to the country, such as `France : toutes les stations`.
    back: String,
    /// The region of the station, written after the country under its name: `France ·
    /// Savoie`. `None` for a station without a region.
    region: Option<RegionLink<'a>>,
    /// The stations nearest to this one, the nearer first (issue #128).
    nearby: Vec<Neighbour<'static>>,
    /// The note under them: as the crow flies, then the names of the parts of the ski area of
    /// the station the list leaves out, when there are some.
    nearby_note: String,
    /// The key figures of the ski domain, under the name. Empty for a station without figures:
    /// the strip is then left out.
    key_figures: Vec<Tile>,
    /// The altitude of the forecast, as a note under the key figures, which are altitudes too:
    /// `Prévisions vers 1 800 m`, or both ends of the pistes for a station forecast at both.
    forecast_around: String,
    /// The note under the week, which names the altitude of the forecast, or both of them and
    /// which one the new snow of the week and the mark of a strong wind are read at.
    week_note: String,
    /// When the forecast was fetched, written after the two notes that name Open-Meteo: the
    /// one of the bulletin of the day and the one of the week. Every forecast block of the page
    /// comes from one fetch, so the other blocks do not repeat it. `None` when it is not known.
    forecast_fetched: Option<String>,
    /// The date of the OpenSkiData dump, written after the sources of the domain. `None` when
    /// the station holds none.
    domain_dated: Option<String>,
    lat: f64,
    lon: f64,
    /// `None` when there is no forecast: the page says so and keeps its dashes.
    figures: Option<Figures>,
    /// `None` when Wikipedia gave no article: the page says that the description is unavailable.
    summary: Option<SummaryView<'a>>,
    /// `None` when the domain of the station has no piste: the page draws no bar.
    piste_bar: Option<PisteBar>,
    /// The table of the domain under the bar. Empty when the station holds no length: the page
    /// says that OpenSkiData holds no piste.
    area_rows: Vec<AreaRow>,
    /// The JSON-LD documents of the head, for search engines.
    structured_data: Vec<JsonLd>,
    /// The snow measured near the station (issue #123), under the forecast of the day. `None`
    /// for a station without a sensor or without a measure young enough: the page is then as
    /// before.
    measured: Option<MeasuredSnow>,
    /// The texts the script of the page writes, as a JSON object.
    script_messages: String,
    /// The avalanche danger of the day in the area of the station and the link to its full
    /// bulletin (issue #124). Empty by default: the page sends the reader to Météo-France.
    avalanche: AvalancheView,
}

impl<'a> StationPage<'a> {
    /// The page of `station` in `lang`, with the figures of `bulletin` (its own bulletin) and
    /// `summary` when the services answered. The key figures, the colours of the pistes and the
    /// date of the domain are those the station holds: the page reads no domain file.
    pub(super) fn new(
        lang: Lang,
        station: &'a Station,
        origin: &str,
        bulletin: Option<&StationBulletin>,
        summary: Option<&'a Summary>,
    ) -> Self {
        let domain = station.domain_figures();
        let domain = domain.as_ref();
        let t = messages(lang);
        let country = country_name(lang, &station.pays);
        let altitude = milliers(lang, station.alt);
        let path = station_path(&station.slug);
        // The altitudes of the forecast: those of the bulletin when there is one, and those a
        // forecast pass asks for otherwise, so the notes never name another altitude than
        // the figures next to them.
        let altitudes = bulletin.map_or_else(
            || Altitudes::for_station(station),
            |bulletin| match &bulletin.lower {
                Some(lower) => Altitudes::BottomAndTop {
                    bottom: lower.altitude_m,
                    top: bulletin.altitude_m,
                },
                None => Altitudes::Reference(bulletin.altitude_m),
            },
        );
        let (top, bottom) = match altitudes {
            Altitudes::BottomAndTop { bottom, top } => (metres(lang, top), metres(lang, bottom)),
            Altitudes::Reference(_) => (String::new(), String::new()),
        };
        let both = matches!(altitudes, Altitudes::BottomAndTop { .. });
        let named = [
            ("name", station.nom.as_str()),
            ("country", country),
            ("altitude", altitude.as_str()),
            ("top", top.as_str()),
            ("bottom", bottom.as_str()),
            ("mark", t.strong_wind),
        ];
        // One of two texts: the one of a forecast at both ends of the pistes, or the one of a
        // forecast at one altitude.
        let either =
            |at_both: &str, at_one: &str| fill(if both { at_both } else { at_one }, &named);
        let frame = Frame::new(lang, origin, &path, &path);
        let country_href = localized(
            lang,
            &format!("/country/{}", station.pays.to_ascii_lowercase()),
        );
        let description = either(t.resort_description_both, t.resort_description);
        let region = RegionLink::new(lang, station, &country_href);
        let structured_data = StructuredData {
            station,
            lang,
            url: &frame.url,
            country_url: &format!("{origin}{country_href}"),
            country,
            description: &description,
        }
        .documents();
        Self {
            t,
            name: &station.nom,
            slug: &station.slug,
            country,
            // The place first and the brand last, with as much of the page as the title can
            // hold: the name alone with the brand when even the shortest sentence is too long.
            title: fitting_title([
                either(t.resort_title_both, t.resort_title),
                fill(t.resort_title_short, &named),
                fill(t.resort_title_name, &named),
            ]),
            frame,
            country_href,
            description,
            back: fill(t.back_to_country, &named),
            region,
            nearby: neighbours(lang, station, &STATIONS),
            nearby_note: nearby_note(t, station),
            key_figures: key_figures(lang, domain),
            forecast_around: either(t.forecast_at_both, t.forecast_around),
            week_note: either(t.week_note_both, t.week_note),
            forecast_fetched: bulletin.and_then(|bulletin| forecast_fetched(lang, bulletin)),
            domain_dated: domain_dated(lang, domain),
            lat: station.lat,
            lon: station.lon,
            figures: bulletin.and_then(|bulletin| Figures::new(lang, bulletin)),
            summary: summary.map(|summary| SummaryView::new(lang, summary)),
            piste_bar: domain.and_then(|domain| PisteBar::new(lang, &domain.km)),
            area_rows: domain.map_or_else(Vec::new, |domain| area_rows(lang, &domain.km)),
            structured_data,
            measured: None,
            // The keys of `runs` are the categories of the ways in the answer of
            // /api/domain/{slug}: a way without a name shows the label of its category.
            script_messages: serde_json::json!({
                "runs": {
                    "novice": t.runs_green,
                    "easy": t.runs_blue,
                    "intermediate": t.runs_red,
                    "advanced": t.runs_black,
                    "autre": t.runs_other,
                    "remontee": t.lifts,
                },
                "view_3d": t.view_3d,
                "view_flat": t.view_flat,
                "satellite_view": t.satellite_view,
                "map_view": t.map_view,
                "map3d_unsupported": t.map3d_unsupported,
                "terrain_credit": t.terrain_credit,
                "basemap_winter": t.basemap_winter,
                "basemap_default": t.basemap_default,
                "basemap_failed": t.basemap_failed,
                "map_fullscreen": t.map_fullscreen,
                "map_fullscreen_exit": t.map_fullscreen_exit,
                "map_two_fingers": t.map_two_fingers,
                "map_ctrl_scroll": t.map_ctrl_scroll,
                "map_cmd_scroll": t.map_cmd_scroll,
            })
            .to_string(),
            avalanche: AvalancheView::default(),
        }
    }

    /// The page with the avalanche block of its station.
    pub(super) fn with_avalanche(mut self, avalanche: AvalancheView) -> Self {
        self.avalanche = avalanche;
        self
    }

    /// The page with `measured`, the snow measured near the station.
    pub(super) fn with_measured(self, measured: Option<MeasuredSnow>) -> Self {
        Self { measured, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AreaRow, Cell, Ends, FREEZING_ICON, Figures, GUSTS_ICON, JsonLd, PisteBar, StationPage,
        Table, Tile, WHOLE, area_rows, domain_dated, forecast_fetched, key_figures, shares,
    };
    use crate::forecast::tests_support::{
        day, gourette_bottom_top_bulletin, gourette_bulletin, gourette_detailed_bulletin,
        station_days, three_stations, val_thorens_bulletin,
    };
    use crate::forecast::{Conditions, FetchTime, LowerBulletin, StationBulletin, StationDay};
    use crate::format::SnowHeadline;
    use crate::i18n::{Lang, messages};
    use crate::pages::frame::TITLE_MOST_CHARS;
    use crate::pages::tests_support::{icon_names, symbol_names, without_icons};
    use askama::Template as _;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;
    use ubac_core::domain::{DomainFigures, SkiDomain, WayCategory};
    use ubac_core::stations::{FIRST_STATIONS, STATIONS, Station, lire_stations, station_par_slug};
    use ubac_core::status::Timestamp;

    /// Labels and values of some tiles.
    fn texts(tiles: &[Tile]) -> Vec<(&str, &str)> {
        tiles
            .iter()
            .map(|tile| (tile.label, tile.value.as_str()))
            .collect()
    }

    /// Headers of the columns of `table`.
    fn columns(table: &Table) -> Vec<&str> {
        table.columns.iter().map(|column| column.label).collect()
    }

    /// Values of the row `position` of `table`, an empty text for a missing one.
    fn row(table: &Table, position: usize) -> Vec<&str> {
        table.rows[position]
            .cells
            .iter()
            .map(|cell| cell.value.as_deref().unwrap_or_default())
            .collect()
    }

    /// The figures of the domain the station `slug` holds.
    fn domain_figures(slug: &str) -> Option<DomainFigures> {
        station_par_slug(slug).and_then(Station::domain_figures)
    }

    /// The lengths of the domain the station `slug` holds.
    fn domain_km(slug: &str) -> BTreeMap<WayCategory, f64> {
        domain_figures(slug).expect("should hold figures").km
    }

    /// The lengths of a domain, from its categories and their kilometres.
    fn lengths<const N: usize>(km: [(WayCategory, f64); N]) -> BTreeMap<WayCategory, f64> {
        BTreeMap::from(km)
    }

    /// Class, start, width and text of each colour of `bar`.
    fn drawn(bar: &PisteBar) -> Vec<(&str, &str, &str, &str)> {
        bar.shares
            .iter()
            .map(|share| {
                (
                    share.class,
                    share.x.as_str(),
                    share.width.as_str(),
                    share.text.as_str(),
                )
            })
            .collect()
    }

    /// Tenths of a percent an attribute of the bar holds, such as `33.6`.
    fn tenths_of(attribute: &str) -> u32 {
        let (units, decimal) = attribute.split_once('.').expect("should hold a decimal");
        let units: u32 = units.parse().expect("should be a number");
        let decimal: u32 = decimal.parse().expect("should be a digit");
        assert!(decimal < 10, "more than one decimal in {attribute}");
        units * 10 + decimal
    }

    // The figures Gourette holds, from the dump of 2026-12-16: 4.499, 9.921, 12.817 and 2.292 km
    // of pistes, 13 m of another kind, which are written `0 km`, and 8.276 km of lifts.
    #[test]
    fn bar_of_gourette_gives_each_colour_its_share_of_the_pistes() {
        let km = domain_km("gourette");

        let bar = PisteBar::new(Lang::Fr, &km).expect("should have pistes");

        assert_eq!(
            drawn(&bar),
            [
                ("novice", "0.0", "15.2", "Vertes 15,2 %"),
                ("easy", "15.2", "33.6", "Bleues 33,6 %"),
                ("intermediate", "48.8", "43.4", "Rouges 43,4 %"),
                ("advanced", "92.2", "7.8", "Noires 7,8 %"),
            ]
        );
        assert_eq!(
            bar.label,
            "Part de chaque couleur dans les kilomètres de pistes : Vertes 15,2 %, \
             Bleues 33,6 %, Rouges 43,4 %, Noires 7,8 %."
        );
    }

    #[test]
    fn bar_is_in_the_order_green_blue_red_black_other() {
        // Given in another order: the order of the bar is not the one of the lengths.
        let km = lengths([
            (WayCategory::Other, 1.0),
            (WayCategory::Lift, 9.0),
            (WayCategory::Advanced, 2.0),
            (WayCategory::Intermediate, 3.0),
            (WayCategory::Easy, 3.0),
            (WayCategory::Novice, 1.0),
        ]);

        let bar = PisteBar::new(Lang::En, &km).expect("should have pistes");

        assert_eq!(
            drawn(&bar),
            [
                ("novice", "0.0", "10.0", "Green 10%"),
                ("easy", "10.0", "30.0", "Blue 30%"),
                ("intermediate", "40.0", "30.0", "Red 30%"),
                ("advanced", "70.0", "20.0", "Black 20%"),
                ("autre", "90.0", "10.0", "Other 10%"),
            ]
        );
    }

    #[test]
    fn bar_leaves_out_the_colours_without_a_piste() {
        let km = lengths([
            (WayCategory::Easy, 3.0),
            (WayCategory::Advanced, 1.0),
            (WayCategory::Other, 0.049),
        ]);

        let bar = PisteBar::new(Lang::Es, &km).expect("should have pistes");

        assert_eq!(
            drawn(&bar),
            [
                ("easy", "0.0", "75.0", "Azules 75 %"),
                ("advanced", "75.0", "25.0", "Negras 25 %"),
            ]
        );
        assert_eq!(
            bar.label,
            "Parte de cada color en los kilómetros de pistas: Azules 75 %, Negras 25 %."
        );
    }

    #[test]
    fn lifts_have_no_part_in_the_bar() {
        let pistes = [(WayCategory::Novice, 2.0), (WayCategory::Intermediate, 6.0)];
        let with_lifts = lengths([pistes[0], pistes[1], (WayCategory::Lift, 40.0)]);

        let bar = PisteBar::new(Lang::Fr, &with_lifts).expect("should have pistes");

        assert_eq!(
            Some(&bar),
            PisteBar::new(Lang::Fr, &lengths(pistes)).as_ref()
        );
        assert_eq!(
            drawn(&bar),
            [
                ("novice", "0.0", "25.0", "Vertes 25 %"),
                ("intermediate", "25.0", "75.0", "Rouges 75 %"),
            ]
        );
    }

    #[test]
    fn domain_without_a_piste_has_no_bar() {
        for km in [
            lengths([]),
            lengths([(WayCategory::Lift, 12.0)]),
            lengths([(WayCategory::Lift, 12.0), (WayCategory::Easy, 0.0)]),
            lengths([(WayCategory::Novice, 0.049), (WayCategory::Other, 0.01)]),
            lengths([(WayCategory::Easy, f64::NAN)]),
        ] {
            assert_eq!(PisteBar::new(Lang::Fr, &km), None, "{km:?}");
        }
    }

    #[test]
    fn shares_add_up_to_the_whole() {
        for (given, expected) in [
            (vec![1.0], vec![1000]),
            (vec![1.0, 1.0], vec![500, 500]),
            // Each third loses as much: the tenth left over goes to the first.
            (vec![1.0, 1.0, 1.0], vec![334, 333, 333]),
            (vec![1.0, 2.0, 4.0], vec![143, 286, 571]),
            (vec![1.0; 6], vec![167, 167, 167, 167, 166, 166]),
            // Rounded alone, these shares would add up to 1001.
            (vec![0.5, 1.5, 3.5, 4.5], vec![50, 150, 350, 450]),
            (vec![1.5, 1.5, 1.5, 5.5], vec![150, 150, 150, 550]),
            // A length that is shown keeps a share, taken from the largest.
            (vec![0.05, 60.0, 90.0], vec![1, 400, 599]),
        ] {
            let parts = shares(&given);

            assert_eq!(parts, expected, "{given:?}");
            assert_eq!(parts.iter().sum::<u32>(), WHOLE, "{given:?}");
        }
    }

    // Every station of the site: the segments fill the bar, one after the other, in the three
    // languages, and none of them is empty.
    #[test]
    fn bar_of_every_station_is_filled_from_end_to_end() {
        for station in FIRST_STATIONS.iter() {
            let km = domain_km(&station.slug);
            for lang in Lang::ALL {
                let bar = PisteBar::new(lang, &km).expect("should have pistes");

                let mut end = 0;
                for share in &bar.shares {
                    assert_eq!(tenths_of(&share.x), end, "{}: a gap", station.slug);
                    assert!(tenths_of(&share.width) > 0, "{}: empty", station.slug);
                    end += tenths_of(&share.width);
                    assert!(
                        bar.label.contains(&share.text),
                        "{}: the alternative lacks {}",
                        station.slug,
                        share.text
                    );
                }
                assert_eq!(end, WHOLE, "{}: shares of {lang}", station.slug);
                assert!((2..=5).contains(&bar.shares.len()), "{}", station.slug);
            }
        }
    }

    // The bar is in the page the server sends, above the list the script fills: an image with
    // its alternative, whose widths are attributes and never a style.
    #[test]
    fn page_draws_the_bar_with_its_text_alternative() {
        let gourette = three_stations()[1];
        for (lang, label, title) in [
            (
                Lang::Fr,
                "Part de chaque couleur dans les kilomètres de pistes : Vertes 15,2 %, \
                 Bleues 33,6 %, Rouges 43,4 %, Noires 7,8 %.",
                "Bleues 33,6 %",
            ),
            (
                Lang::En,
                "Share of each colour in the kilometres of pistes: Green 15.2%, Blue 33.6%, \
                 Red 43.4%, Black 7.8%.",
                "Blue 33.6%",
            ),
            (
                Lang::Es,
                "Parte de cada color en los kilómetros de pistas: Verdes 15,2 %, \
                 Azules 33,6 %, Rojas 43,4 %, Negras 7,8 %.",
                "Azules 33,6 %",
            ),
        ] {
            let page = StationPage::new(lang, gourette, "", None, None)
                .render()
                .expect("should write the page");

            assert!(
                page.contains(&format!(
                    "<svg class=\"shares\" role=\"img\" aria-label=\"{label}\">\
                     <rect class=\"novice\" x=\"0.0%\" width=\"15.2%\" height=\"100%\">"
                )),
                "{lang}: the bar or its alternative is missing"
            );
            assert!(
                page.contains(&format!(
                    "<rect class=\"easy\" x=\"15.2%\" width=\"33.6%\" height=\"100%\">\
                     <title>{title}</title></rect>"
                )),
                "{lang}: the blue pistes are missing"
            );
            assert_eq!(page.matches("<rect ").count(), 4, "{lang}");
            let bar = page.find("<svg class=\"shares\"").expect("should be drawn");
            let list = page
                .find("<ul class=\"domaine\"")
                .expect("should be listed");
            assert!(bar < list, "{lang}: the bar comes after the list");
            assert!(!page.contains(" style="), "{lang}: a style attribute");
        }
    }

    #[test]
    fn page_of_a_domain_without_a_piste_draws_no_bar_and_says_so_in_its_table() {
        let mut page = StationPage::new(Lang::Fr, three_stations()[1], "", None, None);
        assert!(page.piste_bar.is_some());
        assert!(!page.area_rows.is_empty());
        page.piste_bar = None;
        page.area_rows = Vec::new();

        let html = page.render().expect("should write the page");

        assert!(!html.contains("class=\"shares\""), "a bar is drawn");
        assert!(!html.contains("<rect"), "a segment is drawn");
        assert!(html.contains(
            "<ul class=\"domaine\"><li><span></span>\
             <span>Aucune piste trouvée dans OpenSkiData.</span></li></ul>"
        ));
    }

    // The answer to the station query recorded on 2026-12-16: 14 days and every measure.
    #[test]
    fn recorded_station_forecast_gives_every_block_of_the_page() {
        let figures =
            Figures::new(Lang::Fr, &gourette_detailed_bulletin()).expect("should hold a day");

        assert_eq!(
            texts(&figures.today),
            [
                ("Neige au sol", "21 cm"),
                ("Neige fraîche du jour", "+0 cm"),
                ("Rafale maximale", "68 km/h"),
            ],
            "the strongest gust of the day, not its strongest wind of 32 km/h (issue #125)"
        );
        assert_eq!(
            texts(&figures.now),
            [
                ("Température", "5 °C"),
                ("Ciel du jour", "Nuages"),
                ("Rafales", "59 km/h"),
                ("Isotherme 0\u{a0}°C", "2\u{202f}790 m"),
            ],
            "the sky of the first day, and the 0 °C level of 17:00 for 17:30 (issue #120)"
        );
        assert_eq!(
            figures.snow,
            Some(SnowHeadline {
                figure: Some("132 cm".to_owned()),
                sentence: "en 7 jours, dont 47 cm lundi. Vent fort en altitude sur 6 jours \
                           (rafales jusqu’à 93 km/h). Neige à partir du mercredi 23, en tendance."
                    .to_owned(),
            }),
            "six days of gusts above 60 km/h in the week, 4.2 cm on the eighth day; the codes 1 \
             and 0 of the later days are no clear day of the week (issue #126)"
        );
        let week = &figures.week;
        assert_eq!(
            week.caption,
            "Prévisions jour par jour, du mer. 16 au mar. 22"
        );
        assert_eq!(
            columns(week),
            [
                "Ciel",
                "Maxi",
                "Mini",
                "Neige fraîche",
                "Vent",
                "Rafales",
                "Isotherme 0\u{a0}°C"
            ],
            "no snow on the ground past today (issue #122)"
        );
        assert_eq!(week.rows.len(), 7);
        assert_eq!(week.rows[1].day, "jeu. 17");
        assert_eq!(
            row(week, 1),
            [
                "Neige",
                "3 °C",
                "-3 °C",
                "+2 cm",
                "15 km/h",
                "47 km/h",
                "1\u{202f}840 m"
            ]
        );
        let snow: Vec<bool> = week.rows.iter().map(|day| day.snow).collect();
        assert_eq!(snow, [false, true, true, true, true, true, true]);
        let later = figures.later.as_ref().expect("should hold the days after");
        assert_eq!(later.label, "Jours 8 à 14, moins certains");
        assert_eq!(later.table.rows.len(), 7);
        assert_eq!(later.table.rows[0].day, "mer. 23");
        assert_eq!(
            later.table.caption,
            "Prévisions jour par jour, du mer. 23 au mar. 29"
        );
        assert_eq!(
            figures.strong_wind.as_deref(),
            Some(
                "Vent fort : rafales de plus de 60 km/h. Les remontées du haut du domaine \
                 peuvent s’arrêter."
            )
        );
    }

    // Issue #120: the "now" card has no wind of the moment, and its sky is the sky of the day,
    // which its legend says in every language. The days keep their wind.
    #[test]
    fn now_card_shows_the_sky_of_the_day_without_the_wind_in_every_language() {
        let bulletin = gourette_detailed_bulletin();

        let labels = Lang::ALL.map(|lang| {
            let figures = Figures::new(lang, &bulletin).expect("should hold a day");
            figures
                .now
                .iter()
                .map(|tile| tile.label)
                .collect::<Vec<_>>()
        });

        assert_eq!(
            labels,
            [
                [
                    "Température",
                    "Ciel du jour",
                    "Rafales",
                    "Isotherme 0\u{a0}°C"
                ],
                ["Temperature", "Sky today", "Gusts", "Freezing level"],
                [
                    "Temperatura",
                    "Cielo del día",
                    "Rachas",
                    "Isoterma 0\u{a0}°C"
                ],
            ]
        );
        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");
        assert!(columns(&figures.week).contains(&"Vent"));
        assert_eq!(
            figures.today[2].label, "Rafale maximale",
            "the day card gives the gusts of the day (issue #125)"
        );
    }

    #[test]
    fn day_of_strong_wind_is_marked_in_words_in_its_gusts() {
        let figures =
            Figures::new(Lang::Fr, &gourette_detailed_bulletin()).expect("should hold a day");

        // Gusts of 67.6 and 46.8 km/h on the first two days.
        let marks: Vec<Vec<Option<&str>>> = figures.week.rows[..2]
            .iter()
            .map(|day| day.cells.iter().map(|cell| cell.mark).collect())
            .collect();
        assert_eq!(
            marks[0],
            [None, None, None, None, None, Some("Vent fort"), None]
        );
        assert_eq!(marks[1], [None; 7]);
        assert_eq!(
            figures.week.rows[0].cells[5],
            Cell {
                label: "Rafales",
                value: Some("68 km/h".to_owned()),
                icon: None,
                mark: Some("Vent fort"),
                end: None,
                lower: None,
            }
        );
        let gusts = &figures.today[2];
        assert_eq!(
            (gusts.icon, gusts.label, gusts.value.as_str(), gusts.mark),
            ("rafales", "Rafale maximale", "68 km/h", Some("Vent fort")),
            "the day card marks the day the table marks (issue #125)"
        );
    }

    #[test]
    fn calm_days_say_nothing_about_strong_wind() {
        let bulletin = station_days(vec![
            (day(Some(84.6), Some(0.0), Some(0)), Some(60.0), None),
            (day(Some(84.6), Some(0.0), Some(0)), None, None),
        ]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        assert_eq!(figures.strong_wind, None);
        assert!(
            figures
                .week
                .rows
                .iter()
                .all(|day| day.cells.iter().all(|cell| cell.mark.is_none()))
        );
        assert_eq!(
            texts(&figures.today)[2],
            ("Rafale maximale", "60 km/h"),
            "gusts of 60 km/h are not above the threshold"
        );
        assert!(figures.today.iter().all(|tile| tile.mark.is_none()));
    }

    // The answer recorded with the AROME model and the query of the bulletins: no snow depth,
    // nothing past the range of the model, no gust, no 0 °C level and no current conditions.
    #[test]
    fn missing_measures_are_left_out_without_a_dash_or_a_zero() {
        let figures = Figures::new(Lang::Fr, &gourette_bulletin()).expect("should hold a day");

        assert_eq!(
            texts(&figures.today),
            [("Neige fraîche du jour", "+0 cm")],
            "this query asks no snow depth and no gust: never the strongest wind in their place"
        );
        assert!(figures.now.is_empty());
        assert_eq!(
            columns(&figures.week),
            ["Ciel", "Maxi", "Mini", "Neige fraîche", "Vent"],
            "a measure no day holds has no column"
        );
        assert_eq!(figures.week.rows.len(), 7);
        assert_eq!(
            row(&figures.week, 0),
            ["Nuages", "6 °C", "0 °C", "+0 cm", "4 km/h"]
        );
        assert_eq!(figures.week.rows[6].day, "lun. 21");
        assert_eq!(
            row(&figures.week, 6),
            ["", "", "", "", ""],
            "past the range of the model, every cell is empty"
        );
        assert_eq!(figures.later, None);
        assert_eq!(figures.strong_wind, None);
        let headline = figures.snow.expect("should hold snowfall figures");
        assert_eq!(headline.figure, None);
        assert!(
            headline
                .sentence
                .starts_with("Aucune chute de neige prévue sur "),
            "{}",
            headline.sentence
        );
    }

    #[test]
    fn day_with_snowfall_is_set_apart_from_half_a_centimetre() {
        let bulletin = station_days(vec![
            (day(Some(84.6), Some(0.5), Some(73)), None, None),
            (day(Some(84.6), Some(0.49), Some(73)), None, None),
            (day(Some(1234.0), None, None), None, None),
        ]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        let snow: Vec<bool> = figures.week.rows.iter().map(|day| day.snow).collect();
        assert_eq!(snow, [true, false, false]);
        assert_eq!(
            texts(&figures.today),
            [
                ("Neige au sol", "85 cm"),
                ("Neige fraîche du jour", "+1 cm")
            ],
            "a day without a gust figure has no tile of the gusts"
        );
        assert_eq!(
            columns(&figures.week),
            ["Ciel", "Maxi", "Mini", "Neige fraîche", "Vent"]
        );
        assert_eq!(row(&figures.week, 1)[3], "+0 cm");
        assert_eq!(
            row(&figures.week, 2),
            ["", "3 °C", "-4 °C", "", "25 km/h"],
            "1 234 cm on the ground on the third day, which no table shows"
        );
        assert_eq!(figures.week.rows[2].day, "jeu. 17");
        assert_eq!(
            figures.week.caption,
            "Prévisions jour par jour, du mar. 15 au jeu. 17"
        );
        assert_eq!(
            figures.snow,
            Some(SnowHeadline {
                figure: Some("1 cm".to_owned()),
                sentence: "en 2 jours, dont 1 cm mardi.".to_owned(),
            })
        );
    }

    #[test]
    fn eighth_day_alone_is_a_disclosure_of_one_day() {
        let bulletin = station_days(vec![(day(None, Some(0.0), Some(0)), None, None); 8]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        assert_eq!(figures.week.rows.len(), 7);
        let later = figures.later.expect("should hold the eighth day");
        assert_eq!(later.label, "Jour 8, moins certain");
        assert_eq!(later.table.caption, "Prévisions du mar. 22");
        assert_eq!(
            figures.snow.map(|snow| snow.sentence).as_deref(),
            Some("Aucune chute de neige prévue sur 7 jours. Grand beau sur 7 jours."),
            "seven days of code 0 in the week, the clear day of the eighth left to its table"
        );
    }

    #[test]
    fn bulletin_without_a_day_gives_no_figures() {
        let bulletin = station_days(Vec::new());

        assert_eq!(Figures::new(Lang::Fr, &bulletin), None);
    }

    /// The figures of a domain file whose text is `json`.
    fn summary(json: &str) -> DomainFigures {
        serde_json::from_str::<SkiDomain>(json)
            .expect("should read the domain file")
            .figures()
    }

    /// Icons, legends and values of some key figures.
    fn described(figures: &[Tile]) -> Vec<(&str, &str, &str)> {
        figures
            .iter()
            .map(|figure| (figure.icon, figure.label, figure.value.as_str()))
            .collect()
    }

    const WHOLE_DOMAIN: &str = r#"{"km":{"novice":2.26,"easy":10,"autre":17.2,"remontee":9.9},
        "bottom_m":1353,"top_m":2455,"lifts":12,"ways":[]}"#;

    // Issue #62. The lifts are no part of the kilometres of pistes: 2.26 + 10 + 17.2.
    #[test]
    fn key_figures_are_the_altitudes_the_pistes_and_the_lifts_in_each_language() {
        let domain = summary(WHOLE_DOMAIN);

        assert_eq!(
            described(&key_figures(Lang::Fr, Some(&domain))),
            [
                ("bas", "Bas des pistes", "1\u{202f}353 m"),
                ("sommet", "Haut des pistes", "2\u{202f}455 m"),
                ("piste", "Pistes", "29 km"),
                ("remontee", "Remontées", "12"),
            ]
        );
        assert_eq!(
            described(&key_figures(Lang::En, Some(&domain))),
            [
                ("bas", "Lowest piste", "1,353 m"),
                ("sommet", "Highest piste", "2,455 m"),
                ("piste", "Pistes", "29 km"),
                ("remontee", "Lifts", "12"),
            ]
        );
        assert_eq!(
            described(&key_figures(Lang::Es, Some(&domain))),
            [
                ("bas", "Cota mínima", "1353 m"),
                ("sommet", "Cota máxima", "2455 m"),
                ("piste", "Pistas", "29 km"),
                ("remontee", "Remontes", "12"),
            ]
        );
    }

    #[test]
    fn key_figure_that_is_missing_is_left_out_without_a_dash_or_a_zero() {
        for (json, expected) in [
            // A file written before the key figures existed.
            (
                r#"{"km":{"easy":4.6,"remontee":2},"ways":[]}"#,
                vec!["5 km"],
            ),
            (
                r#"{"km":{"easy":4.6},"top_m":2455,"lifts":1,"ways":[]}"#,
                vec!["2\u{202f}455 m", "5 km", "1"],
            ),
            // Pistes that do not round to a kilometre, and a count of no lift.
            (
                r#"{"km":{"easy":0.449},"bottom_m":1353,"lifts":0,"ways":[]}"#,
                vec!["1\u{202f}353 m"],
            ),
            (r#"{"km":{"remontee":2},"ways":[]}"#, vec![]),
            (r#"{"km":{},"ways":[]}"#, vec![]),
        ] {
            let figures = key_figures(Lang::Fr, Some(&summary(json)));

            let values: Vec<&str> = figures.iter().map(|figure| figure.value.as_str()).collect();
            assert_eq!(values, expected, "{json}");
            for value in values {
                assert!(
                    !value.contains('–') && !value.starts_with('0'),
                    "{json}: {value}"
                );
            }
        }
        assert!(key_figures(Lang::Fr, None).is_empty(), "no figures");
    }

    #[test]
    fn one_lift_is_named_in_the_singular() {
        let domain = summary(r#"{"km":{},"lifts":1,"ways":[]}"#);

        for (lang, legend) in [
            (Lang::Fr, "Remontée"),
            (Lang::En, "Lift"),
            (Lang::Es, "Remonte"),
        ] {
            assert_eq!(
                described(&key_figures(lang, Some(&domain))),
                [("remontee", legend, "1")]
            );
        }
    }

    // Issue #128: under its name, the country and the region of the station, the region linked
    // to its group on the page of the country; a station without a region names its country
    // alone. Every station of the catalogue has a region: this one is written here.
    #[test]
    fn page_names_the_country_and_the_region_of_the_station_under_its_name() {
        let gourette = station_par_slug("gourette").expect("should know the station");
        let without_region = lire_stations(
            r#"[{"slug": "malbun", "nom": "Malbun", "pays": "LI", "lat": 47.1, "lon": 9.6,
                "alt": 1600}]"#,
        )
        .expect("should read the station");

        for (lang, station, line) in [
            (
                Lang::Fr,
                gourette,
                "<p class=\"lieu\">France · <a href=\"/fr/country/fr#region-fr-64\">\
                 Pyrénées-Atlantiques</a></p>",
            ),
            (
                Lang::Es,
                gourette,
                "<p class=\"lieu\">Francia · <a href=\"/es/country/fr#region-fr-64\">\
                 Pirineos Atlánticos</a></p>",
            ),
            (
                Lang::Fr,
                &without_region[0],
                "<p class=\"lieu\">Liechtenstein</p>",
            ),
        ] {
            let html = StationPage::new(lang, station, "", None, None)
                .render()
                .expect("should write the page");

            assert!(without_icons(&html).contains(line), "{lang}: {line}");
            assert!(icon_names(&html).iter().any(|name| name == "region"));
        }
    }

    // The nearby resorts, with their distance in the format of the language of the page.
    #[test]
    fn page_lists_the_five_nearest_resorts_with_their_distance() {
        let station = station_par_slug("gourette").expect("should know the station");

        for (lang, distances) in [
            (
                Lang::Fr,
                ["8 km", "17,7 km", "18,8 km", "21,3 km", "21,8 km"],
            ),
            (
                Lang::En,
                ["8 km", "17.7 km", "18.8 km", "21.3 km", "21.8 km"],
            ),
            (
                Lang::Es,
                ["8 km", "17,7 km", "18,8 km", "21,3 km", "21,8 km"],
            ),
        ] {
            let page = StationPage::new(lang, station, "", None, None);
            let listed: Vec<(&str, &str, &str)> = page
                .nearby
                .iter()
                .map(|neighbour| {
                    (
                        neighbour.name,
                        neighbour.href.as_str(),
                        neighbour.distance.as_str(),
                    )
                })
                .collect();

            // Over the border too: Formigal and Astun are in Spain.
            let slugs = [
                ("Artouste", "artouste"),
                ("Cauterets", "cauterets"),
                ("Cauterets Pont d'Espagne", "cauterets-pont-d-espagne"),
                ("Formigal", "formigal"),
                ("Astun", "astun"),
            ];
            let expected: Vec<(&str, String, &str)> = slugs
                .iter()
                .zip(distances)
                .map(|((name, slug), distance)| (*name, format!("/{lang}/resort/{slug}"), distance))
                .collect();
            let expected: Vec<(&str, &str, &str)> = expected
                .iter()
                .map(|(name, href, distance)| (*name, href.as_str(), *distance))
                .collect();
            assert_eq!(listed, expected, "{lang}");
        }
    }

    // The strip is written by the server from the figures the station holds, with or without a
    // forecast; it takes the place of the pills of the first version.
    #[test]
    fn page_shows_the_key_figures_of_its_domain_under_the_name() {
        let station = three_stations()[1];
        assert_eq!(station.slug, "gourette");

        let page = StationPage::new(Lang::Fr, station, "", None, None);
        let html = page.render().expect("should write the page");

        assert_eq!(
            described(&page.key_figures),
            [
                ("bas", "Bas des pistes", "1\u{202f}353 m"),
                ("sommet", "Haut des pistes", "2\u{202f}455 m"),
                ("piste", "Pistes", "30 km"),
                ("remontee", "Remontées", "12"),
            ]
        );
        let strip = html
            .split_once("<dl class=\"reperes\">")
            .and_then(|(_, rest)| rest.split_once("</dl>"))
            .map(|(strip, _)| strip)
            .expect("should hold the strip");
        assert_eq!(
            strip,
            "<div><dt><svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-bas\"/></svg>\
             Bas des pistes</dt><dd>1\u{202f}353 m</dd></div>\
             <div><dt><svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-sommet\"/></svg>\
             Haut des pistes</dt><dd>2\u{202f}455 m</dd></div>\
             <div><dt><svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-piste\"/></svg>\
             Pistes</dt><dd>30 km</dd></div>\
             <div><dt><svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-remontee\"/></svg>\
             Remontées</dt><dd>12</dd></div>"
        );
        assert!(
            html.find("<h1 class=\"mot\">Gourette</h1>") < html.find("<dl class=\"reperes\">"),
            "the strip follows the name"
        );
        assert!(!html.contains("class=\"pilules\"><li>France"), "{html}");
        assert!(html.contains(
            "<p class=\"note\">Prévisions en haut (2\u{202f}455 m) et en bas (1\u{202f}353 m) \
             des pistes</p>"
        ));
    }

    #[test]
    fn page_without_key_figures_has_no_strip() {
        let mut page = StationPage::new(Lang::Fr, three_stations()[1], "", None, None);
        page.key_figures.clear();

        let html = page.render().expect("should write the page");

        assert!(!html.contains("reperes"), "an empty strip is written");
        assert!(html.contains("<h1 class=\"mot\">Gourette</h1>"));
    }

    #[test]
    fn page_holds_what_is_known_without_any_service() {
        let stations = three_stations();

        let page = StationPage::new(Lang::Fr, stations[2], "https://ubac.example", None, None);

        assert_eq!(page.name, "Baqueira Beret");
        assert_eq!(page.country, "Espagne");
        assert_eq!(page.country_href, "/fr/country/es");
        assert_eq!(
            page.forecast_around,
            "Prévisions en haut (2\u{202f}600 m) et en bas (1\u{202f}504 m) des pistes"
        );
        assert_eq!(
            page.frame.url,
            "https://ubac.example/fr/resort/baqueira-beret"
        );
        assert_eq!((page.lat, page.lon), (42.699, 0.935));
        assert_eq!(page.figures, None);
        assert!(page.summary.is_none());
    }

    // Every icon the page draws is a symbol the page holds, and each sky has its own.
    #[test]
    fn every_icon_of_the_page_is_one_of_its_symbols() {
        let bulletin = gourette_detailed_bulletin();
        let station = three_stations()[1];

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");
        let page = StationPage::new(Lang::Fr, station, "", Some(&bulletin), None)
            .render()
            .expect("should write the page");
        let frame = StationPage::new(Lang::Fr, station, "", None, None)
            .render()
            .expect("should write the page");

        let symbols = symbol_names(&page);
        let used = icon_names(&page);
        assert!(used.len() > 40, "{} icons", used.len());
        for name in used.iter().chain(&icon_names(&frame)) {
            assert!(symbols.contains(name), "no symbol for the icon {name}");
        }
        for sky in ["soleil", "nuages", "brouillard", "pluie", "neige", "orage"] {
            assert!(symbols.contains(&sky.to_owned()), "no symbol for {sky}");
        }
        // Weather codes 3, 73 and 95 on the first, second and fifth day.
        let skies: Vec<Option<&str>> = [0, 1, 4]
            .iter()
            .map(|day| figures.week.rows[*day].cells[0].icon)
            .collect();
        assert_eq!(skies, [Some("nuages"), Some("neige"), Some("orage")]);
        assert_eq!(figures.now[1].icon, "nuages", "the sky of the day");
        assert_eq!(figures.week.columns[3].icon, "flocon");
        assert!(
            figures.week.rows[0].cells[1..]
                .iter()
                .all(|cell| cell.icon.is_none()),
            "only the sky has an icon in its cell"
        );
        assert_eq!(
            page.matches("<svg class=\"icone\"").count(),
            used.len(),
            "an icon is decoration, hidden from assistive technology: the words say the same"
        );
    }

    /// Value, icon of its end and value at the bottom of some tiles.
    fn paired(tiles: &[Tile]) -> Vec<(&str, Option<&str>, Option<&str>)> {
        tiles
            .iter()
            .map(|tile| {
                (
                    tile.value.as_str(),
                    tile.end.as_ref().map(|end| end.icon),
                    tile.lower.as_ref().map(|lower| lower.value.as_str()),
                )
            })
            .collect()
    }

    /// Values at the bottom of the pistes in the row `position` of `table`, an empty text for a
    /// cell without one.
    fn lower_row(table: &Table, position: usize) -> Vec<&str> {
        table.rows[position]
            .cells
            .iter()
            .map(|cell| cell.lower.as_ref().map_or("", |lower| lower.value.as_str()))
            .collect()
    }

    /// A bulletin at the top of the pistes of Gourette over `top`, with `bottom` as the days
    /// at their bottom.
    fn both_ends(top: Vec<StationDay>, bottom: Vec<StationDay>) -> StationBulletin {
        let mut bulletin = station_days(Vec::new());
        bulletin.dates = (15..15 + top.len())
            .map(|day| format!("2026-12-{day}"))
            .collect();
        bulletin.days = top;
        bulletin.altitude_m = 2455;
        bulletin.lower = Some(LowerBulletin {
            altitude_m: 1353,
            days: bottom,
            current: None,
        });
        bulletin
    }

    /// A day of 3.2 °C at most with 84.6 cm on the ground, gusts of 30 km/h and the 0 °C level
    /// at 2 000 m.
    fn plain_day() -> StationDay {
        StationDay {
            jour: day(Some(84.6), Some(0.0), Some(0)),
            gusts_kmh: Some(30.0),
            freezing_level_m: Some(2000.0),
        }
    }

    // Issue #65. The answer for two locations recorded on 2026-12-17: the bottom (1 353 m) and
    // the top (2 455 m) of the pistes of Gourette.
    #[test]
    fn recorded_forecast_at_both_ends_shows_the_top_with_the_bottom_beside_it() {
        let figures =
            Figures::new(Lang::Fr, &gourette_bottom_top_bulletin()).expect("should hold a day");

        let ends = figures.ends.as_ref().expect("should hold both ends");
        let key: Vec<(&str, &str, &str, &str)> = ends
            .both()
            .iter()
            .map(|end| {
                (
                    end.icon,
                    end.label,
                    end.altitude.as_str(),
                    end.words.as_str(),
                )
            })
            .collect();
        assert_eq!(
            key,
            [
                (
                    "sommet",
                    "Haut des pistes",
                    "2\u{202f}455 m",
                    "à 2\u{202f}455 m"
                ),
                (
                    "bas",
                    "Bas des pistes",
                    "1\u{202f}353 m",
                    "à 1\u{202f}353 m"
                ),
            ],
            "the top first"
        );
        assert_eq!(
            texts(&figures.today),
            [
                ("Neige au sol", "18 cm"),
                ("Neige fraîche du jour", "+0 cm"),
                ("Rafale maximale", "48 km/h"),
            ],
            "the figure a tile reads first is the one of the top"
        );
        assert_eq!(
            paired(&figures.today),
            [
                ("18 cm", Some("sommet"), Some("1 cm")),
                ("+0 cm", None, None),
                ("48 km/h", Some("sommet"), Some("49 km/h")),
            ],
            "0.12 cm and 0 cm of new snow read the same: one figure, for both ends"
        );
        assert_eq!(
            texts(&figures.now),
            [
                ("Température", "-3 °C"),
                ("Ciel du jour", "Neige"),
                ("Rafales", "4 km/h"),
                ("Isotherme 0\u{a0}°C", "2\u{202f}000 m"),
            ]
        );
        assert_eq!(
            paired(&figures.now),
            [
                ("-3 °C", Some("sommet"), Some("4 °C")),
                ("Neige", Some("sommet"), Some("Nuages")),
                ("4 km/h", Some("sommet"), Some("3 km/h")),
                ("2\u{202f}000 m", None, None),
            ],
            "the 0 °C level of 09:00 for 09:15, the one of the top alone: 2 070 m at the bottom \
             (issue #125)"
        );
        assert_eq!(figures.now[1].icon, "neige", "the sky of the top");
        assert!(
            figures
                .today
                .iter()
                .chain(&figures.now)
                .filter_map(|tile| tile.lower.as_ref())
                .all(|lower| lower.end.icon == "bas"),
            "the figure beside is the one of the bottom"
        );
        let week = &figures.week;
        assert_eq!(week.ends.as_ref(), Some(ends), "the table carries the key");
        assert_eq!(
            columns(week),
            [
                "Ciel",
                "Maxi",
                "Mini",
                "Neige fraîche",
                "Vent",
                "Rafales",
                "Isotherme 0\u{a0}°C"
            ],
            "one column per measure, as for one altitude"
        );
        assert_eq!(week.rows[0].day, "jeu. 17");
        assert_eq!(
            row(week, 0),
            [
                "Neige",
                "-1 °C",
                "-7 °C",
                "+0 cm",
                "21 km/h",
                "48 km/h",
                "2\u{202f}010 m"
            ]
        );
        assert_eq!(
            lower_row(week, 0),
            ["Nuages", "8 °C", "1 °C", "+0 cm", "6 km/h", "49 km/h", ""],
            "1 920 m for the 0 °C level of the bottom, which no table shows (issue #125)"
        );
        assert_eq!(
            week.rows[0].cells[0]
                .lower
                .as_ref()
                .and_then(|lower| lower.icon),
            Some("nuages"),
            "the sky of the bottom has its own icon"
        );
        for day in &week.rows {
            let (freezing, at_each_end) = day.cells.split_last().expect("should hold cells");
            assert!(
                at_each_end
                    .iter()
                    .all(
                        |cell| cell.end.as_ref().map(|end| end.icon) == Some("sommet")
                            && cell.lower.is_some()
                    ),
                "every measure of the recorded answer differs between the two ends"
            );
            assert_eq!(
                (
                    freezing.label,
                    freezing.end.as_ref(),
                    freezing.lower.as_ref()
                ),
                ("Isotherme 0\u{a0}°C", None, None),
                "the 0 °C level is one figure, the one of the top (issue #125)"
            );
        }
        assert_eq!(week.same, None);
        assert_eq!(
            figures
                .later
                .as_ref()
                .and_then(|later| later.table.same.as_deref()),
            None
        );
    }

    // New snow of 146.84 cm at the top and 38.66 cm at the bottom; gusts of 71.6 km/h at the
    // top and 55.8 km/h at the bottom on the second day. The headline reads the top: gusts above
    // 60 km/h on six days of the week, 89.3 km/h at most, when the bottom gives 80.6 km/h on
    // Saturday 19; 0.84 cm of new snow on Wednesday 30, the first later day with snow, under
    // gusts of 121.3 km/h that the headline does not read (issue #126).
    #[test]
    fn week_snow_and_strong_wind_mark_are_those_of_the_top() {
        let figures =
            Figures::new(Lang::Fr, &gourette_bottom_top_bulletin()).expect("should hold a day");

        assert_eq!(
            figures.snow,
            Some(SnowHeadline {
                figure: Some("147 cm".to_owned()),
                sentence: "en 7 jours, dont 46 cm lundi. Vent fort en altitude sur 6 jours \
                           (rafales jusqu’à 89 km/h). Neige à partir du mercredi 30, en tendance."
                    .to_owned(),
            })
        );
        let snow: Vec<bool> = figures.week.rows.iter().map(|day| day.snow).collect();
        assert_eq!(
            snow,
            [false, true, true, true, true, true, true],
            "0 cm at the bottom on the second day, 7.42 cm at the top"
        );
        let gusts = &figures.week.rows[1].cells[5];
        assert_eq!(gusts.value.as_deref(), Some("72 km/h"));
        assert_eq!(gusts.mark, Some("Vent fort"));
        assert_eq!(
            gusts.lower.as_ref().map(|lower| lower.value.as_str()),
            Some("56 km/h")
        );
        assert_eq!(
            figures.week.rows[0].cells[5].mark, None,
            "48 km/h at the top"
        );
        assert!(figures.strong_wind.is_some());
    }

    #[test]
    fn measure_that_reads_the_same_at_both_ends_is_shown_once_and_named() {
        let mut warmer = plain_day();
        warmer.jour.temp_max = Some(9.4);
        let bulletin = both_ends(vec![plain_day(); 2], vec![plain_day(), warmer]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        let week = &figures.week;
        assert_eq!(row(week, 1)[1], "3 °C");
        assert_eq!(
            lower_row(week, 0),
            ["", "3 °C", "", "", "", "", ""],
            "the column shows both ends on every day, the day they agree too"
        );
        assert_eq!(lower_row(week, 1), ["", "9 °C", "", "", "", "", ""]);
        let marked: Vec<bool> = week.rows[1]
            .cells
            .iter()
            .map(|cell| cell.end.is_some())
            .collect();
        assert_eq!(
            marked,
            [false, true, false, false, false, false, false],
            "a figure for both ends carries the icon of none"
        );
        assert_eq!(
            week.same.as_deref(),
            Some(
                "Même prévision en haut et en bas des pistes : Ciel, Mini, Neige fraîche, \
                 Vent, Rafales."
            ),
            "the snow on the ground is no measure of a table, and the 0 °C level is the one of \
             the top alone (issue #125)"
        );
        assert_eq!(
            paired(&figures.today),
            [
                ("85 cm", None, None),
                ("+0 cm", None, None),
                ("30 km/h", None, None)
            ],
            "the day reads the same at both ends: one figure per tile"
        );
        for (lang, sentence) in [
            (
                Lang::En,
                "Same forecast at the top and at the bottom of the pistes: Sky, Low, Fresh \
                 snow, Wind, Gusts.",
            ),
            (
                Lang::Es,
                "Misma previsión en la cota máxima y en la mínima de las pistas: Cielo, Mín., \
                 Nieve nueva, Viento, Rachas.",
            ),
        ] {
            let figures = Figures::new(lang, &bulletin).expect("should hold a day");
            assert_eq!(figures.week.same.as_deref(), Some(sentence));
        }
    }

    #[test]
    fn measure_one_end_lacks_is_the_figure_of_the_other_with_its_icon() {
        let mut top = plain_day();
        top.jour.neige_cm = None;
        top.jour.temp_min = None;
        let mut bottom = plain_day();
        bottom.jour.vent_kmh = None;
        bottom.gusts_kmh = None;
        let bulletin = both_ends(vec![top], vec![bottom]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        assert_eq!(
            paired(&figures.today),
            [
                ("85 cm", Some("bas"), None),
                ("+0 cm", None, None),
                ("30 km/h", Some("sommet"), None),
            ]
        );
        let low = &figures.week.rows[0].cells[2];
        assert_eq!(low.label, "Mini");
        assert_eq!((low.value.as_deref(), low.end.as_ref()), (None, None));
        assert_eq!(
            low.lower
                .as_ref()
                .map(|lower| (lower.end.icon, lower.value.as_str())),
            Some(("bas", "-4 °C"))
        );
        let wind = &figures.week.rows[0].cells[4];
        assert_eq!(wind.value.as_deref(), Some("25 km/h"));
        assert_eq!(wind.end.as_ref().map(|end| end.icon), Some("sommet"));
        assert_eq!(wind.lower, None);
    }

    // The bottom of the pistes holds fewer days than the top: the days it lacks keep the
    // figures of the top alone.
    #[test]
    fn day_the_bottom_lacks_keeps_the_figures_of_the_top() {
        let bulletin = both_ends(vec![plain_day(); 9], vec![plain_day(); 3]);

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        assert_eq!(figures.week.rows.len(), 7);
        assert_eq!(row(&figures.week, 5)[1], "3 °C");
        assert_eq!(
            lower_row(&figures.week, 2)[1],
            "3 °C",
            "the last day of the bottom"
        );
        assert_eq!(lower_row(&figures.week, 3), ["", "", "", "", "", "", ""]);
        assert!(
            figures.week.rows[5]
                .cells
                .iter()
                .all(|cell| cell.lower.is_none()),
            "no figure at the bottom on a day it lacks"
        );
        let later = figures.later.expect("should hold the days after");
        assert_eq!(later.table.rows.len(), 2);
        assert!(
            later
                .table
                .rows
                .iter()
                .flat_map(|day| &day.cells)
                .all(|cell| cell.value.is_some() && cell.lower.is_none())
        );
    }

    // A station forecast at one altitude: nothing of the two ends is in its figures.
    #[test]
    fn forecast_at_the_reference_altitude_has_one_figure_per_measure() {
        let figures =
            Figures::new(Lang::Fr, &gourette_detailed_bulletin()).expect("should hold a day");

        assert_eq!(figures.ends, None);
        assert_eq!(figures.week.ends, None);
        assert_eq!(figures.week.same, None, "nothing to compare");
        assert!(
            figures
                .today
                .iter()
                .chain(&figures.now)
                .all(|tile| tile.end.is_none() && tile.lower.is_none())
        );
        let later = figures.later.as_ref().expect("should hold the days after");
        assert!(
            figures
                .week
                .rows
                .iter()
                .chain(&later.table.rows)
                .flat_map(|day| &day.cells)
                .all(|cell| cell.end.is_none() && cell.lower.is_none())
        );
    }

    #[test]
    fn page_of_a_station_forecast_at_both_ends_labels_each_figure_in_every_language() {
        let bulletin = gourette_bottom_top_bulletin();
        let station = three_stations()[1];
        for (lang, expected) in [
            (
                Lang::Fr,
                [
                    "<p class=\"note\">Prévisions en haut (2\u{202f}455 m) et en bas \
                     (1\u{202f}353 m) des pistes</p>",
                    "<p class=\"ends\"><span>Haut des pistes <b>2\u{202f}455 m</b></span>\
                     <span>Bas des pistes <b>1\u{202f}353 m</b></span></p>",
                    "<div><span>Neige au sol</span><p class=\"pair\"><b>18 cm\
                     <span class=\"cache\"> à 2\u{202f}455 m</span></b><span class=\"lower\">1 cm\
                     <span class=\"cache\"> à 1\u{202f}353 m</span></span></p></div>\
                     <div><span>Neige fraîche du jour</span><b>+0 cm</b></div>",
                    "<div><span>Rafale maximale</span><p class=\"pair\"><b>48 km/h\
                     <span class=\"cache\"> à 2\u{202f}455 m</span></b><span class=\"lower\">49 km/h\
                     <span class=\"cache\"> à 1\u{202f}353 m</span></span></p></div>",
                    "<div><span>Isotherme 0\u{a0}°C</span><b>2\u{202f}000 m</b></div>",
                    "<td role=\"cell\" data-label=\"Isotherme 0\u{a0}°C\">2\u{202f}010 m</td></tr>",
                    "<caption>Prévisions jour par jour, du jeu. 17 au mer. 23<span class=\"ends\">\
                     <span>Haut des pistes <b>2\u{202f}455 m</b></span>\
                     <span>Bas des pistes <b>1\u{202f}353 m</b></span></span></caption>",
                    "<td role=\"cell\" data-label=\"Maxi\"><span class=\"upper\">-1 °C\
                     <span class=\"cache\"> à 2\u{202f}455 m</span></span> <span class=\"lower\">8 °C\
                     <span class=\"cache\"> à 1\u{202f}353 m</span></span></td>",
                    "<td role=\"cell\" data-label=\"Rafales\"><span class=\"upper\">72 km/h\
                     <span class=\"cache\"> à 2\u{202f}455 m</span></span> \
                     <strong class=\"alerte\">Vent fort</strong> <span class=\"lower\">56 km/h\
                     <span class=\"cache\"> à 1\u{202f}353 m</span></span></td>",
                    "<p class=\"cumul\"><b>147 cm</b> en 7 jours, dont 46 cm lundi. Vent fort en \
                     altitude sur 6 jours (rafales jusqu’à 89 km/h). Neige à partir du mercredi 30, \
                     en tendance.</p>",
                    "<p class=\"note spaced\">Prévision d’un modèle Open-Meteo à 2\u{202f}455 m et \
                     à 1\u{202f}353 m, pas un relevé. Le résumé de la semaine et la mention « Vent \
                     fort » sont ceux du haut des pistes. L’isotherme 0 °C est celle de midi.</p>",
                ],
            ),
            (
                Lang::En,
                [
                    "<p class=\"note\">Forecast at the top (2,455 m) and at the bottom (1,353 m) \
                     of the pistes</p>",
                    "<p class=\"ends\"><span>Highest piste <b>2,455 m</b></span>\
                     <span>Lowest piste <b>1,353 m</b></span></p>",
                    "<div><span>Snow depth</span><p class=\"pair\"><b>18 cm\
                     <span class=\"cache\"> at 2,455 m</span></b><span class=\"lower\">1 cm\
                     <span class=\"cache\"> at 1,353 m</span></span></p></div>\
                     <div><span>Fresh snow today</span><b>+0 cm</b></div>",
                    "<div><span>Strongest gust</span><p class=\"pair\"><b>48 km/h\
                     <span class=\"cache\"> at 2,455 m</span></b><span class=\"lower\">49 km/h\
                     <span class=\"cache\"> at 1,353 m</span></span></p></div>",
                    "<div><span>Freezing level</span><b>2,000 m</b></div>",
                    "<td role=\"cell\" data-label=\"Freezing level\">2,010 m</td></tr>",
                    "<caption>Day-by-day forecast, from Thu 17 to Wed 23<span class=\"ends\">\
                     <span>Highest piste <b>2,455 m</b></span>\
                     <span>Lowest piste <b>1,353 m</b></span></span></caption>",
                    "<td role=\"cell\" data-label=\"High\"><span class=\"upper\">-1 °C\
                     <span class=\"cache\"> at 2,455 m</span></span> <span class=\"lower\">8 °C\
                     <span class=\"cache\"> at 1,353 m</span></span></td>",
                    "<td role=\"cell\" data-label=\"Gusts\"><span class=\"upper\">72 km/h\
                     <span class=\"cache\"> at 2,455 m</span></span> \
                     <strong class=\"alerte\">Strong wind</strong> <span class=\"lower\">56 km/h\
                     <span class=\"cache\"> at 1,353 m</span></span></td>",
                    "<p class=\"cumul\"><b>147 cm</b> in 7 days, including 46 cm on Monday. Strong \
                     wind at altitude over 6 days (gusts up to 89 km/h). Snow from Wednesday 30, as \
                     a trend.</p>",
                    "<p class=\"note spaced\">Forecast from an Open-Meteo model at 2,455 m and at \
                     1,353 m, not a measurement. The summary of the week and the “Strong wind” mark \
                     are those of the top of the pistes. The freezing level is the one at noon.</p>",
                ],
            ),
            (
                Lang::Es,
                [
                    "<p class=\"note\">Previsión en la cota máxima (2455 m) y en la mínima \
                     (1353 m) de las pistas</p>",
                    "<p class=\"ends\"><span>Cota máxima <b>2455 m</b></span>\
                     <span>Cota mínima <b>1353 m</b></span></p>",
                    "<div><span>Espesor de nieve</span><p class=\"pair\"><b>18 cm\
                     <span class=\"cache\"> a 2455 m</span></b><span class=\"lower\">1 cm\
                     <span class=\"cache\"> a 1353 m</span></span></p></div>\
                     <div><span>Nieve nueva del día</span><b>+0 cm</b></div>",
                    "<div><span>Racha máxima</span><p class=\"pair\"><b>48 km/h\
                     <span class=\"cache\"> a 2455 m</span></b><span class=\"lower\">49 km/h\
                     <span class=\"cache\"> a 1353 m</span></span></p></div>",
                    "<div><span>Isoterma 0\u{a0}°C</span><b>2000 m</b></div>",
                    "<td role=\"cell\" data-label=\"Isoterma 0\u{a0}°C\">2010 m</td></tr>",
                    "<caption>Previsión día a día, del jue 17 al mié 23<span class=\"ends\">\
                     <span>Cota máxima <b>2455 m</b></span>\
                     <span>Cota mínima <b>1353 m</b></span></span></caption>",
                    "<td role=\"cell\" data-label=\"Máx.\"><span class=\"upper\">-1 °C\
                     <span class=\"cache\"> a 2455 m</span></span> <span class=\"lower\">8 °C\
                     <span class=\"cache\"> a 1353 m</span></span></td>",
                    "<td role=\"cell\" data-label=\"Rachas\"><span class=\"upper\">72 km/h\
                     <span class=\"cache\"> a 2455 m</span></span> \
                     <strong class=\"alerte\">Viento fuerte</strong> <span class=\"lower\">56 km/h\
                     <span class=\"cache\"> a 1353 m</span></span></td>",
                    "<p class=\"cumul\"><b>147 cm</b> en 7 días, de ellos 46 cm el lunes. Viento \
                     fuerte en altura durante 6 días (rachas de hasta 89 km/h). Nieve a partir del \
                     miércoles 30, como tendencia.</p>",
                    "<p class=\"note spaced\">Previsión de un modelo de Open-Meteo a 2455 m y a \
                     1353 m, no una medición. El resumen de la semana y la mención «Viento fuerte» \
                     son los de la cota máxima. La isoterma de 0 °C es la del mediodía.</p>",
                ],
            ),
        ] {
            let html = StationPage::new(lang, station, "", Some(&bulletin), None)
                .render()
                .expect("should write the page");
            let page = without_icons(&html);

            for text in expected {
                assert!(page.contains(text), "{lang}: the page lacks: {text}");
            }
            assert_eq!(page.matches("<table").count(), 2, "{lang}");
            assert_eq!(
                page.matches("scope=\"row\"").count(),
                14,
                "{lang}: one row per day"
            );
            assert_eq!(
                page.matches("scope=\"col\"").count(),
                16,
                "{lang}: both ends share the column of their measure"
            );
            assert_eq!(page.matches("class=\"ends\"").count(), 3, "{lang}");
            assert!(!page.contains(" style="), "{lang}: a style attribute");
            for placeholder in ["{altitude}", "{top}", "{bottom}", "{mark}", "{measures}"] {
                assert!(!page.contains(placeholder), "{lang}: {placeholder} is left");
            }
            // A figure of one end is never text alone: the icon of its end is in front of it.
            let symbols = symbol_names(&html);
            let used = icon_names(&html);
            for name in &used {
                assert!(
                    symbols.contains(name),
                    "{lang}: no symbol for the icon {name}"
                );
            }
            let count = |icon: &str| used.iter().filter(|name| *name == icon).count();
            assert_eq!(
                count("bas"),
                count("sommet"),
                "{lang}: every measure of the recorded answer holds both ends"
            );
            assert!(
                count("bas") > 14 * 6,
                "{lang}: {} figures at the bottom",
                count("bas")
            );
            // Every figure of one end says its altitude in words after it. The three keys and
            // the key figure of the header draw the icon of an end without these words.
            let ends = Ends::new(lang, 2455, 1353);
            for end in ends.both() {
                assert_eq!(
                    html.matches(&format!("<span class=\"cache\"> {}</span>", end.words))
                        .count(),
                    count(end.icon) - 4,
                    "{lang}: a figure {} without its words",
                    end.words
                );
            }
        }
    }

    #[test]
    fn page_of_a_forecast_at_one_altitude_keeps_its_single_figures() {
        let page = StationPage::new(
            Lang::Fr,
            three_stations()[1],
            "",
            Some(&gourette_detailed_bulletin()),
            None,
        )
        .render()
        .expect("should write the page");

        assert!(page.contains("<p class=\"note\">Prévisions vers 1\u{202f}800 m</p>"));
        assert!(
            page.contains("Prévision d’un modèle Open-Meteo vers 1\u{202f}800 m, pas un relevé.")
        );
        for absent in [
            "class=\"ends\"",
            "class=\"pair\"",
            "class=\"lower\"",
            "class=\"upper\"",
            "Même prévision",
        ] {
            assert!(!page.contains(absent), "the page holds: {absent}");
        }
    }

    /// Every value of `table`, at the top and at the bottom of the pistes.
    fn values(table: &Table) -> Vec<&str> {
        table
            .rows
            .iter()
            .flat_map(|day| &day.cells)
            .flat_map(|cell| {
                cell.value
                    .as_deref()
                    .into_iter()
                    .chain(cell.lower.as_ref().map(|lower| lower.value.as_str()))
            })
            .collect()
    }

    // Issue #122. The answer recorded on 2026-12-23 for Val Thorens: at the bottom (1 727 m) the
    // snow on the ground at noon goes 37, 36, 5, 4, 3, 78 and 77 cm over the week without a
    // centimetre of snowfall, and at the top (3 181 m) from 113 to 101 cm on the eighth day, the
    // first of the later table, under 2.59 cm of new snow. Each jump is a change of the model
    // `best_match` picks, not weather: no table shows the figure, and the day card keeps today's.
    #[test]
    fn recorded_changeover_jump_leaves_the_snow_on_the_ground_to_the_day_card() {
        let bulletin = val_thorens_bulletin();
        let station = station_par_slug("val-thorens").expect("should be a known station");
        let bottom = &bulletin
            .lower
            .as_ref()
            .expect("should hold the bottom")
            .days;
        let ground = |days: &[StationDay]| -> Vec<Option<f64>> {
            days.iter()
                .map(|day| day.jour.neige_cm.map(f64::round))
                .collect()
        };
        assert_eq!(
            ground(&bottom[..7]),
            [37.0, 36.0, 5.0, 4.0, 3.0, 78.0, 77.0].map(Some),
            "the jumps of the recorded answer at the bottom"
        );
        assert!(
            bottom[..7]
                .iter()
                .all(|day| day.jour.fraiche_cm == Some(0.0)),
            "no snowfall at the bottom over the week"
        );
        assert_eq!(ground(&bulletin.days[6..8]), [Some(113.0), Some(101.0)]);
        assert_eq!(bulletin.days[7].jour.fraiche_cm, Some(2.59));

        for lang in Lang::ALL {
            let t = messages(lang);
            let figures = Figures::new(lang, &bulletin).expect("should hold a day");
            let html = StationPage::new(lang, station, "", Some(&bulletin), None)
                .render()
                .expect("should write the page");
            let page = without_icons(&html);

            let later = figures.later.as_ref().expect("should hold the days after");
            for table in [&figures.week, &later.table] {
                assert!(
                    !columns(table).contains(&t.snow_on_ground),
                    "{lang}: {:?}",
                    columns(table)
                );
                assert!(
                    table.columns.iter().all(|column| column.icon != "sol"),
                    "{lang}: a column of snow on the ground"
                );
                for value in values(table) {
                    assert!(
                        !value.ends_with(" cm") || value.starts_with('+'),
                        "{lang}: {value} in a table, where every centimetre is new snow"
                    );
                }
            }
            assert_eq!(figures.today[0].label, t.snow_on_ground, "{lang}");
            assert_eq!(
                paired(&figures.today)[0],
                ("141 cm", Some("sommet"), Some("37 cm")),
                "{lang}: the snow on the ground of today, at both ends"
            );
            assert_eq!(
                page.matches(&format!("data-label=\"{}\"", t.snow_on_ground))
                    .count(),
                0,
                "{lang}: a cell of snow on the ground"
            );
            assert!(
                page.contains(&format!(
                    "<div><span>{}</span><p class=\"pair\"><b>141 cm",
                    t.snow_on_ground
                )),
                "{lang}: the tile of the day card"
            );
            assert!(
                page.contains(&format!("<p class=\"note\">{}</p>", t.forecast_note)),
                "{lang}: the day card says its figures come from a model"
            );
            assert_eq!(
                icon_names(&html)
                    .iter()
                    .filter(|name| *name == "sol")
                    .count(),
                1,
                "{lang}: the icon of the day card alone"
            );
        }
        assert_eq!(
            Figures::new(Lang::Fr, &bulletin).and_then(|figures| figures.snow),
            Some(SnowHeadline {
                figure: None,
                sentence: "Aucune chute de neige prévue sur 7 jours. Vent fort en altitude \
                           mercredi, jeudi et vendredi (rafales jusqu’à 107 km/h). Neige à partir \
                           du mercredi 30, en tendance."
                    .to_owned(),
            }),
            "0.28 cm at the top over the week: the sentence still reads the snowfall"
        );
    }

    /// The cell of the column `label` in the row `position` of `table`.
    fn cell<'a>(table: &'a Table, position: usize, label: &str) -> &'a Cell {
        table.rows[position]
            .cells
            .iter()
            .find(|cell| cell.label == label)
            .expect("should hold the column")
    }

    // Issue #125. The answer recorded on 2026-12-23 for Val Thorens: on the first day, gusts of
    // 74.9 km/h at the top (3 181 m) and 17.6 km/h at the bottom (1 727 m), for a strongest wind
    // of 19.4 km/h at the top; at 12:00, the hour of the conditions and noon, the 0 °C level is at
    // 2 220 m in the query of the top and at 1 760 m in the one of the bottom; no new snow at
    // either end. The day card reads as the first row of the week: the same gusts with the same
    // mark, one 0 °C level, and no figure in the accent colour.
    #[test]
    fn recorded_day_card_agrees_with_the_first_row_of_the_week() {
        let bulletin = val_thorens_bulletin();
        let station = station_par_slug("val-thorens").expect("should be a known station");

        for lang in Lang::ALL {
            let t = messages(lang);
            let figures = Figures::new(lang, &bulletin).expect("should hold a day");

            let tile = &figures.today[2];
            let gusts = cell(&figures.week, 0, t.gusts);
            assert_eq!(tile.label, t.max_gust, "{lang}");
            assert_eq!(
                paired(&figures.today)[2],
                ("75 km/h", Some("sommet"), Some("18 km/h")),
                "{lang}: the strongest gust of the day at both ends"
            );
            assert_eq!(
                (tile.icon, tile.mark),
                (GUSTS_ICON, Some(t.strong_wind)),
                "{lang}: the mark of a strong wind"
            );
            assert_eq!(
                (
                    Some(tile.value.as_str()),
                    tile.lower.as_ref().map(|lower| lower.value.as_str()),
                    tile.mark
                ),
                (
                    gusts.value.as_deref(),
                    gusts.lower.as_ref().map(|lower| lower.value.as_str()),
                    gusts.mark
                ),
                "{lang}: the card and the first row of the week"
            );
            assert!(
                figures.today.iter().all(|tile| tile.label != t.wind),
                "{lang}: no strongest wind in the card"
            );

            let freezing = figures
                .now
                .iter()
                .find(|tile| tile.label == t.freezing_level)
                .expect("should hold the 0 °C level of the hour");
            let at_noon = cell(&figures.week, 0, t.freezing_level);
            assert_eq!(
                (freezing.end.as_ref(), freezing.lower.as_ref()),
                (None, None),
                "{lang}: one 0 °C level, about no end of the pistes"
            );
            assert_eq!(
                Some(freezing.value.as_str()),
                at_noon.value.as_deref(),
                "{lang}: the hour of the conditions is noon"
            );
            let later = figures.later.as_ref().expect("should hold the days after");
            for table in [&figures.week, &later.table] {
                assert!(columns(table).contains(&t.freezing_level), "{lang}");
                assert!(
                    table
                        .rows
                        .iter()
                        .flat_map(|day| &day.cells)
                        .filter(|cell| cell.label == t.freezing_level)
                        .all(|cell| cell.value.is_some()
                            && cell.end.is_none()
                            && cell.lower.is_none()),
                    "{lang}: one 0 °C level a day"
                );
                assert!(
                    table
                        .same
                        .as_deref()
                        .is_none_or(|same| !same.contains(t.freezing_level)),
                    "{lang}: {:?}",
                    table.same
                );
            }

            let fresh = &figures.today[1];
            assert_eq!(
                (fresh.value.as_str(), fresh.end.as_ref(), fresh.accent),
                ("+0 cm", None, false),
                "{lang}: no new snow at either end, no accent"
            );
            let html = StationPage::new(lang, station, "", Some(&bulletin), None)
                .render()
                .expect("should write the page");
            assert!(!html.contains("class=\"accent\""), "{lang}: a red zero");
        }

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");
        assert_eq!(
            figures.now[3].value, "2\u{202f}220 m",
            "the query of the top: 1 760 m in the one of the bottom"
        );
        let week: Vec<&str> = figures
            .week
            .rows
            .iter()
            .map(|day| day.cells.last().and_then(|cell| cell.value.as_deref()))
            .map(Option::unwrap_or_default)
            .collect();
        assert_eq!(
            week,
            [
                "2\u{202f}220 m",
                "2\u{202f}513 m",
                "2\u{202f}540 m",
                "3\u{202f}710 m",
                "2\u{202f}370 m",
                "2\u{202f}130 m",
                "2\u{202f}130 m"
            ],
            "the 0 °C level at noon of the top: 1 760 m to 3 750 m at the bottom"
        );
        let page = without_icons(
            &StationPage::new(
                Lang::Fr,
                station_par_slug("val-thorens").expect("should be a known station"),
                "",
                Some(&bulletin),
                None,
            )
            .render()
            .expect("should write the page"),
        );
        for expected in [
            "<div><span>Rafale maximale</span><p class=\"pair\"><b>75 km/h\
             <span class=\"cache\"> à 3\u{202f}181 m</span></b><span class=\"lower\">18 km/h\
             <span class=\"cache\"> à 1\u{202f}727 m</span></span></p> \
             <strong class=\"alerte\">Vent fort</strong></div>",
            "<div><span>Isotherme 0\u{a0}°C</span><b>2\u{202f}220 m</b></div>",
            "<td role=\"cell\" data-label=\"Rafales\"><span class=\"upper\">75 km/h\
             <span class=\"cache\"> à 3\u{202f}181 m</span></span> \
             <strong class=\"alerte\">Vent fort</strong> <span class=\"lower\">18 km/h\
             <span class=\"cache\"> à 1\u{202f}727 m</span></span></td>",
            "<td role=\"cell\" data-label=\"Isotherme 0\u{a0}°C\">2\u{202f}220 m</td></tr>",
            "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>",
        ] {
            assert!(page.contains(expected), "the page lacks: {expected}");
        }
        assert!(
            !page.contains("1\u{202f}760 m"),
            "the 0 °C level of the bottom"
        );
    }

    // Issue #126. The answer recorded on 2026-12-23 for Val Thorens, at the top of its pistes
    // (3 181 m): gusts of 74.9, 106.9 and 97.9 km/h on the first three days of the week, then
    // 46.4 km/h at most, when the bottom (1 727 m) stays under 26 km/h; weather codes 3, 48 and
    // 77, no clear day; 0.28 cm of new snow over the week, then 2.59 cm on Wednesday 30, the
    // first of the later days, and up to 23.94 cm on Tuesday 5 January. The headline says what
    // the tables under it show, read as they read it.
    #[test]
    fn recorded_headline_says_what_the_tables_under_it_show() {
        let bulletin = val_thorens_bulletin();
        let station = station_par_slug("val-thorens").expect("should be a known station");

        let sentences = Lang::ALL.map(|lang| {
            Figures::new(lang, &bulletin)
                .and_then(|figures| figures.snow)
                .map(|snow| snow.sentence)
        });

        assert_eq!(
            sentences.each_ref().map(Option::as_deref),
            [
                Some(
                    "Aucune chute de neige prévue sur 7 jours. Vent fort en altitude mercredi, \
                     jeudi et vendredi (rafales jusqu’à 107 km/h). Neige à partir du mercredi 30, \
                     en tendance."
                ),
                Some(
                    "No snowfall forecast over 7 days. Strong wind at altitude on Wednesday, \
                     Thursday and Friday (gusts up to 107 km/h). Snow from Wednesday 30, as a \
                     trend."
                ),
                Some(
                    "No se prevén nevadas en 7 días. Viento fuerte en altura el miércoles, el \
                     jueves y el viernes (rachas de hasta 107 km/h). Nieve a partir del miércoles \
                     30, como tendencia."
                ),
            ]
        );
        for (lang, sentence) in Lang::ALL.into_iter().zip(&sentences) {
            let t = messages(lang);
            let figures = Figures::new(lang, &bulletin).expect("should hold a day");
            let week = &figures.week;
            let later = &figures
                .later
                .as_ref()
                .expect("should hold the days after")
                .table;

            let marked: Vec<usize> = (0..week.rows.len())
                .filter(|position| cell(week, *position, t.gusts).mark.is_some())
                .collect();
            assert_eq!(
                marked,
                [0, 1, 2],
                "{lang}: the three days the sentence names"
            );
            assert_eq!(
                cell(week, 1, t.gusts).value.as_deref(),
                Some("107 km/h"),
                "{lang}: the strongest gust the sentence gives"
            );
            assert!(
                (0..week.rows.len())
                    .all(|position| cell(week, position, t.sky).value.as_deref() != Some(t.sky_sun)),
                "{lang}: no sunny row, no clear day in the sentence"
            );
            assert!(
                week.rows.iter().all(|day| !day.snow),
                "{lang}: no row with snow"
            );
            assert_eq!(
                later.rows.iter().position(|day| day.snow),
                Some(0),
                "{lang}: the first later row set apart is the day the sentence names"
            );
            assert_eq!(cell(later, 0, t.fresh_snow).value.as_deref(), Some("+3 cm"));

            let html = StationPage::new(lang, station, "", Some(&bulletin), None)
                .render()
                .expect("should write the page");
            let paragraph = format!(
                "<p class=\"cumul\">{}</p>",
                sentence.as_deref().unwrap_or_default()
            );
            assert!(
                without_icons(&html).contains(&paragraph),
                "{lang}: the page lacks: {paragraph}"
            );
        }
    }

    // Issue #125. The new snow of the day draws the eye only when the figure its tile reads
    // first rounds above zero: `+0 cm` keeps the colour of the other figures.
    #[test]
    fn new_snow_of_the_day_takes_the_accent_only_when_some_falls() {
        for (fall, value, accent) in [
            (12.4, "+12 cm", true),
            (0.5, "+1 cm", true),
            (0.49, "+0 cm", false),
            (0.0, "+0 cm", false),
        ] {
            let bulletin = station_days(vec![(day(Some(84.6), Some(fall), Some(73)), None, None)]);

            let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

            let fresh = &figures.today[1];
            assert_eq!(
                (fresh.label, fresh.value.as_str(), fresh.accent),
                ("Neige fraîche du jour", value, accent),
                "{fall} cm"
            );
            assert!(
                figures
                    .today
                    .iter()
                    .chain(&figures.now)
                    .all(|tile| !tile.accent || tile.label == "Neige fraîche du jour"),
                "{fall} cm: another figure in the accent colour"
            );
        }

        // At both ends, the figure the tile reads first: the top, or the bottom the top lacks.
        let mut snowy_bottom = plain_day();
        snowy_bottom.jour.fraiche_cm = Some(3.0);
        let mut top_without = plain_day();
        top_without.jour.fraiche_cm = None;
        for (top, expected, accent) in [
            (plain_day(), ("+0 cm", Some("sommet"), Some("+3 cm")), false),
            (top_without, ("+3 cm", Some("bas"), None), true),
        ] {
            let bulletin = both_ends(vec![top], vec![snowy_bottom.clone()]);

            let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

            assert_eq!(paired(&figures.today)[1], expected);
            assert_eq!(figures.today[1].accent, accent, "{expected:?}");
        }
        let recorded =
            Figures::new(Lang::Fr, &gourette_bottom_top_bulletin()).expect("should hold a day");
        assert!(
            !recorded.today[1].accent,
            "0.12 cm at the top and 0 cm at the bottom read +0 cm"
        );

        let page = |fall: f64| {
            let bulletin = station_days(vec![(day(Some(84.6), Some(fall), Some(73)), None, None)]);
            let html = StationPage::new(Lang::Fr, three_stations()[1], "", Some(&bulletin), None)
                .render()
                .expect("should write the page");
            without_icons(&html)
        };
        let snowy = page(12.4);
        assert!(
            snowy.contains(
                "<div><span>Neige fraîche du jour</span><b class=\"accent\">+12 cm</b></div>"
            ),
            "the class the server sets"
        );
        assert_eq!(snowy.matches("class=\"accent\"").count(), 1);
        let dry = page(0.0);
        assert!(dry.contains("<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>"));
        assert!(!dry.contains("class=\"accent\""), "a red zero");
    }

    // Issue #125. The 0 °C level is one altitude of the air. A station forecast at both ends of
    // its pistes shows the one of the query of the top, once, in the tables and in the card of
    // the moment, and never names it among the measures that read the same at both ends.
    #[test]
    fn freezing_level_is_the_one_of_the_top_alone() {
        let mut lower_level = plain_day();
        lower_level.freezing_level_m = Some(1660.0);
        let mut top_without = plain_day();
        top_without.freezing_level_m = None;
        let mut bulletin = both_ends(
            vec![plain_day(), top_without.clone()],
            vec![lower_level, plain_day()],
        );
        let now = |freezing_level_m: Option<f64>| Conditions {
            temperature: Some(-3.0),
            day_code: Some(0),
            gusts_kmh: Some(4.0),
            freezing_level_m,
        };
        bulletin.current = Some(now(Some(2000.0)));
        if let Some(lower) = bulletin.lower.as_mut() {
            lower.current = Some(now(Some(1660.0)));
        }

        let figures = Figures::new(Lang::Fr, &bulletin).expect("should hold a day");

        let levels: Vec<(Option<&str>, bool)> = (0..2)
            .map(|position| {
                let level = cell(&figures.week, position, "Isotherme 0\u{a0}°C");
                (
                    level.value.as_deref(),
                    level.end.is_some() || level.lower.is_some(),
                )
            })
            .collect();
        assert_eq!(
            levels,
            [(Some("2\u{202f}000 m"), false), (None, false)],
            "1 660 m at the bottom on the first day, and the bottom alone on the second"
        );
        assert_eq!(
            figures.week.same.as_deref(),
            Some(
                "Même prévision en haut et en bas des pistes : Ciel, Maxi, Mini, \
                 Neige fraîche, Vent, Rafales."
            ),
            "every other measure reads the same at both ends"
        );
        assert_eq!(
            paired(&figures.now)[3],
            ("2\u{202f}000 m", None, None),
            "1 660 m at the bottom"
        );

        let bottom_only = {
            let mut bulletin = both_ends(vec![top_without; 2], vec![plain_day(); 2]);
            bulletin.current = Some(now(None));
            if let Some(lower) = bulletin.lower.as_mut() {
                lower.current = Some(now(Some(1660.0)));
            }
            Figures::new(Lang::Fr, &bulletin).expect("should hold a day")
        };
        assert!(
            !columns(&bottom_only.week).contains(&"Isotherme 0\u{a0}°C"),
            "the query of the top gives no 0 °C level: no column"
        );
        assert!(
            bottom_only
                .now
                .iter()
                .all(|tile| tile.icon != FREEZING_ICON),
            "the query of the top gives no 0 °C level of the hour: no tile"
        );
    }

    // Issue #125. The legend of the 0 °C level never breaks between its figure and its unit in
    // a tile: a no-break space stands between them where the language writes them.
    #[test]
    fn freezing_level_legend_never_breaks_before_its_unit() {
        for lang in Lang::ALL {
            let legend = messages(lang).freezing_level;
            assert!(!legend.contains(" °C"), "{lang}: {legend:?}");
        }
        assert_eq!(messages(Lang::Fr).freezing_level, "Isotherme 0\u{a0}°C");
        assert_eq!(messages(Lang::Es).freezing_level, "Isoterma 0\u{a0}°C");

        let page = StationPage::new(
            Lang::Fr,
            three_stations()[1],
            "",
            Some(&gourette_detailed_bulletin()),
            None,
        )
        .render()
        .expect("should write the page");
        assert!(
            without_icons(&page).contains("<div><span>Isotherme 0\u{a0}°C</span><b>"),
            "the tile of the card of the moment"
        );
    }

    /// 2026-12-17T09:05:00Z, 10:05 at Gourette: Open-Meteo gave an offset of 3 600 s that day.
    const FETCHED: FetchTime = FetchTime {
        at: Timestamp(1_797_498_300_000),
        utc_offset_seconds: 3600,
    };

    /// The detailed bulletin of Gourette, fetched at [`FETCHED`].
    fn dated_bulletin() -> StationBulletin {
        StationBulletin {
            fetched: Some(FETCHED),
            ..gourette_detailed_bulletin()
        }
    }

    // Issue #64.
    #[test]
    fn forecast_is_dated_in_each_language_on_the_clock_of_the_station() {
        let bulletin = dated_bulletin();

        let sentences = Lang::ALL.map(|lang| forecast_fetched(lang, &bulletin));

        assert_eq!(
            sentences.each_ref().map(Option::as_deref),
            [
                Some("Prévision récupérée le 17 décembre à 10 h 05 (heure de la station)."),
                Some("Forecast fetched on 17 December at 10:05 (resort time)."),
                Some("Previsión obtenida el 17 de diciembre, 10:05 (hora de la estación)."),
            ]
        );
    }

    // The date follows the two notes that name Open-Meteo, the one of the bulletin of the day
    // and the one of the week, and no other block repeats it.
    #[test]
    fn page_dates_its_forecast_where_it_names_open_meteo() {
        let bulletin = dated_bulletin();
        let fetched = "Prévision récupérée le 17 décembre à 10 h 05 (heure de la station).";

        let page = StationPage::new(Lang::Fr, three_stations()[1], "", Some(&bulletin), None)
            .render()
            .expect("should write the page");

        assert!(
            page.contains(&format!(
                "<p class=\"note\">Prévision d’un modèle Open-Meteo, pas un relevé. {fetched}</p>"
            )),
            "the note of the bulletin of the day"
        );
        assert!(
            page.contains(&format!(
                "L’isotherme 0 °C est celle de midi. {fetched}</p>"
            )),
            "the note of the week"
        );
        assert_eq!(page.matches(fetched).count(), 2);
    }

    #[test]
    fn forecast_without_its_fetch_time_names_its_source_alone() {
        let bulletin = gourette_detailed_bulletin();
        // A time without a zone it can be written in is no date either.
        let unplaced = StationBulletin {
            fetched: Some(FetchTime {
                utc_offset_seconds: i32::MAX,
                ..FETCHED
            }),
            ..gourette_detailed_bulletin()
        };

        for lang in Lang::ALL {
            assert_eq!(forecast_fetched(lang, &bulletin), None, "{lang}");
            assert_eq!(forecast_fetched(lang, &unplaced), None, "{lang}");
        }
        let page = StationPage::new(Lang::Fr, three_stations()[1], "", Some(&bulletin), None)
            .render()
            .expect("should write the page");
        assert!(
            page.contains("<p class=\"note\">Prévision d’un modèle Open-Meteo, pas un relevé.</p>")
        );
        assert!(page.contains("L’isotherme 0 °C est celle de midi.</p>"));
        assert!(!page.contains("récupérée"), "a date without a fetch time");
    }

    // The figures of the stations come from the dump built at 2026-12-21T06:20:22.716Z.
    #[test]
    fn domain_is_dated_by_its_dump_in_each_language() {
        let domain = domain_figures("gourette");

        let sentences = Lang::ALL.map(|lang| domain_dated(lang, domain.as_ref()));
        let page = StationPage::new(Lang::Fr, three_stations()[1], "", None, None)
            .render()
            .expect("should write the page");

        assert_eq!(
            sentences.each_ref().map(Option::as_deref),
            [
                Some("Export OpenSkiData du 21 décembre 2026 (UTC)."),
                Some("OpenSkiData export of 21 December 2026 (UTC)."),
                Some("Exportación de OpenSkiData del 21 de diciembre de 2026 (UTC)."),
            ]
        );
        assert!(
            page.contains("(ODbL), Skimap.org. Export OpenSkiData du 21 décembre 2026 (UTC).</p>"),
            "the date follows the sources of the domain"
        );
    }

    #[test]
    fn domain_file_without_a_date_names_its_sources_alone() {
        let old = summary(r#"{"km":{"easy":1.25,"remontee":3},"ways":[]}"#);
        let impossible = summary(r#"{"km":{},"dump_built_at":"2026-02-30T23:43:57Z","ways":[]}"#);
        let mut page = StationPage::new(Lang::Fr, three_stations()[1], "", None, None);

        for lang in Lang::ALL {
            assert_eq!(domain_dated(lang, Some(&old)), None, "{lang}");
            assert_eq!(
                domain_dated(lang, Some(&impossible)),
                None,
                "{lang}: no 30 February"
            );
            assert_eq!(domain_dated(lang, None), None, "{lang}: no figures");
        }
        page.domain_dated = domain_dated(Lang::Fr, Some(&old));
        let html = page.render().expect("should write the page");
        assert!(html.contains("(ODbL), Skimap.org.</p>"));
        assert!(
            !html.contains("Export OpenSkiData"),
            "a date the file does not hold"
        );
    }

    /// Class, label and length of each row of a table of the domain.
    fn table(rows: &[AreaRow]) -> Vec<(&str, &str, &str)> {
        rows.iter()
            .map(|row| (row.class, row.label, row.length.as_str()))
            .collect()
    }

    // Issue #127: the server writes the kilometres the script of the page wrote before, from
    // the figures of the catalogue, in the order the script followed.
    #[test]
    fn table_of_gourette_lists_its_pistes_by_difficulty_then_its_lifts() {
        let km = domain_km("gourette");

        assert_eq!(
            table(&area_rows(Lang::Fr, &km)),
            [
                ("novice", "Vertes", "4,5 km"),
                ("easy", "Bleues", "9,9 km"),
                ("intermediate", "Rouges", "12,8 km"),
                ("advanced", "Noires", "2,3 km"),
                ("remontee", "Remontées", "8,3 km"),
            ],
            "13 m of another kind is left out, as in the bar"
        );
        for lang in Lang::ALL {
            let t = messages(lang);
            let rows = area_rows(lang, &km);
            let labels: Vec<&str> = rows.iter().map(|row| row.label).collect();

            assert_eq!(
                labels,
                [t.runs_green, t.runs_blue, t.runs_red, t.runs_black, t.lifts],
                "{lang}"
            );
        }
        assert_eq!(area_rows(Lang::En, &km)[2].length, "12.8 km");
    }

    #[test]
    fn table_writes_tenths_in_each_language_and_leaves_out_what_rounds_to_zero() {
        let km = lengths([
            (WayCategory::Novice, 12.0),
            (WayCategory::Easy, 1234.56),
            (WayCategory::Other, 0.049),
            (WayCategory::Lift, 0.05),
        ]);

        for (lang, expected) in [
            (
                Lang::Fr,
                [
                    ("novice", "Vertes", "12 km"),
                    ("easy", "Bleues", "1\u{202f}234,6 km"),
                    ("remontee", "Remontées", "0,1 km"),
                ],
            ),
            (
                Lang::En,
                [
                    ("novice", "Green", "12 km"),
                    ("easy", "Blue", "1,234.6 km"),
                    ("remontee", "Lifts", "0.1 km"),
                ],
            ),
            (
                Lang::Es,
                [
                    ("novice", "Verdes", "12 km"),
                    ("easy", "Azules", "1234,6 km"),
                    ("remontee", "Remontes", "0,1 km"),
                ],
            ),
        ] {
            assert_eq!(table(&area_rows(lang, &km)), expected, "{lang}");
        }
        assert_eq!(
            area_rows(Lang::Fr, &lengths([(WayCategory::Other, 0.01)])),
            [],
            "nothing to show"
        );
        assert_eq!(area_rows(Lang::Fr, &BTreeMap::new()), []);
    }

    #[test]
    fn page_of_a_station_without_figures_says_that_openskidata_holds_no_piste() {
        let stations = lire_stations(
            r#"[{"slug": "col", "nom": "Col", "pays": "FR", "lat": 43.0, "lon": 0.0, "alt": 1800}]"#,
        )
        .expect("should read the station");

        let html = StationPage::new(Lang::Fr, &stations[0], "", None, None)
            .render()
            .expect("should write the page");

        assert!(html.contains(
            "<ul class=\"domaine\"><li><span></span>\
             <span>Aucune piste trouvée dans OpenSkiData.</span></li></ul>"
        ));
    }

    #[test]
    fn title_of_a_station_forecast_at_both_ends_names_them_in_every_language() {
        let val_thorens = station_par_slug("val-thorens").expect("should be a known station");

        for (lang, expected) in [
            (
                Lang::Fr,
                "Val Thorens : neige et météo en haut et en bas des pistes · Ubac",
            ),
            (
                Lang::En,
                "Val Thorens: snow and weather, top and foot of the pistes · Ubac",
            ),
            (
                Lang::Es,
                "Val Thorens: nieve y tiempo arriba y abajo de las pistas · Ubac",
            ),
        ] {
            let page = StationPage::new(lang, val_thorens, "", None, None);

            assert_eq!(page.title, expected, "{lang}");
        }
    }

    #[test]
    fn title_gives_up_its_details_one_after_the_other_as_the_name_grows() {
        let stations = lire_stations(
            r#"[
                {"slug": "col", "nom": "Col", "pays": "FR", "lat": 43.0, "lon": 0.0, "alt": 1800},
                {"slug": "long", "nom": "Station de la vallée du Grand Col du Midi", "pays": "FR",
                 "lat": 43.0, "lon": 0.0, "alt": 1800},
                {"slug": "longer", "nom": "Station de la vallée du Grand Col du Midi et de ses hameaux",
                 "pays": "FR", "lat": 43.0, "lon": 0.0, "alt": 1800}
            ]"#,
        )
        .expect("should read the stations");
        let titles: Vec<String> = stations
            .iter()
            .map(|station| StationPage::new(Lang::Fr, station, "", None, None).title)
            .collect();

        assert_eq!(
            titles,
            [
                "Col : neige et météo vers 1\u{202f}800 m · Ubac",
                "Station de la vallée du Grand Col du Midi : neige et météo · Ubac",
                "Station de la vallée du Grand Col du Midi et de ses hameaux · Ubac",
            ]
        );
    }

    // The rule of issue #127 for every station of the site: the place first, the brand last,
    // within the limit, but for a name too long for any sentence, which keeps the brand alone.
    #[test]
    fn every_title_names_its_station_first_and_the_brand_last_within_the_limit() {
        for lang in Lang::ALL {
            for station in STATIONS.iter() {
                let title = StationPage::new(lang, station, "", None, None).title;
                let name_alone = format!("{} · Ubac", station.nom);

                assert!(title.starts_with(&station.nom), "{lang}: {title}");
                assert!(title.ends_with(" · Ubac"), "{lang}: {title}");
                assert!(
                    title.chars().count() <= TITLE_MOST_CHARS || title == name_alone,
                    "{lang}: {title}"
                );
            }
        }
    }

    /// The blocks of structured data of `html`: their bodies, as the page writes them.
    fn structured_data_blocks(html: &str) -> Vec<&str> {
        html.split("<script type=\"application/ld+json\">")
            .skip(1)
            .map(|rest| {
                rest.split_once("</script>")
                    .expect("should close the block")
                    .0
            })
            .collect()
    }

    /// The blocks of structured data of `html`, read as JSON.
    fn structured_data(html: &str) -> Vec<Value> {
        structured_data_blocks(html)
            .into_iter()
            .map(|body| serde_json::from_str(body).expect("should be a JSON document"))
            .collect()
    }

    #[test]
    fn page_describes_its_station_and_the_way_from_its_country_to_search_engines() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let page = StationPage::new(Lang::Es, gourette, "https://ubac.example", None, None);
        let description = page.description.clone();

        let html = page.render().expect("should write the page");

        assert_eq!(
            structured_data(&html),
            [
                json!({
                    "@context": "https://schema.org",
                    "@type": "SkiResort",
                    "name": "Gourette",
                    "url": "https://ubac.example/es/resort/gourette",
                    "description": description,
                    "geo": {
                        "@type": "GeoCoordinates",
                        "latitude": 42.958,
                        "longitude": -0.333,
                        "elevation": 1800,
                    },
                    "address": {
                        "@type": "PostalAddress",
                        "addressCountry": "FR",
                        "addressRegion": "Pirineos Atlánticos",
                    },
                }),
                json!({
                    "@context": "https://schema.org",
                    "@type": "BreadcrumbList",
                    "itemListElement": [
                        {
                            "@type": "ListItem",
                            "position": 1,
                            "name": "Francia",
                            "item": "https://ubac.example/es/country/fr",
                        },
                        {
                            "@type": "ListItem",
                            "position": 2,
                            "name": "Gourette",
                            "item": "https://ubac.example/es/resort/gourette",
                        },
                    ],
                }),
            ]
        );
        assert!(
            description.starts_with("Gourette (Francia)"),
            "the description of the page: {description}"
        );
    }

    #[test]
    fn json_ld_writes_every_less_than_sign_as_an_escape_of_json() {
        let document = json!({"name": "</script><!--", "n": 1});

        let written = JsonLd::new(&document).to_string();

        assert_eq!(written, r#"{"n":1,"name":"\u003c/script>\u003c!--"}"#);
        assert_eq!(
            serde_json::from_str::<Value>(&written).expect("should still be JSON"),
            document,
            "JSON reads the escape back as the text"
        );
    }

    // Issue #127: no text of the catalogue, here a name and a region, can close the element of
    // the structured data and start markup of its own.
    #[test]
    fn structured_data_cannot_close_its_element() {
        let stations = lire_stations(
            r#"[{"slug": "x", "nom": "</script><!--<script>alert(1)</script>", "pays": "FR",
                 "region": "FR-</script>", "lat": 43.0, "lon": 0.0, "alt": 1500}]"#,
        )
        .expect("should read the station");
        let station = &stations[0];

        let html = StationPage::new(Lang::Fr, station, "https://ubac.example", None, None)
            .render()
            .expect("should write the page");

        let blocks = structured_data_blocks(&html);
        assert_eq!(blocks.len(), 2);
        for block in blocks {
            assert!(!block.contains('<'), "a block holds a <: {block}");
        }
        assert_eq!(
            html.matches("</script>").count(),
            html.matches("<script").count(),
            "each script element is closed once, by the page"
        );
        assert!(!html.contains("<!--"), "a comment was opened");
        let documents = structured_data(&html);
        assert_eq!(documents[0]["name"], station.nom.as_str());
        assert_eq!(documents[0]["address"]["addressRegion"], "FR-</script>");
        assert_eq!(
            documents[1]["itemListElement"][1]["name"],
            station.nom.as_str()
        );
        assert!(
            documents[0]["description"]
                .as_str()
                .is_some_and(|text| text.starts_with(&station.nom)),
            "the description names the station"
        );
    }
}
