// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a station: the key figures of its ski domain, its figures of the day, its week
//! and its summary. The map and the pistes are left to the script of the page, which reads where
//! the station is in the page.
use super::frame::{Frame, localized};
use super::milliers;
use crate::domain::{DomainSummary, domain_summary};
use crate::forecast::{FORECAST_DAYS, STRONG_GUST_KMH, StationBulletin, StationDay};
use crate::format::{
    SnowHeadline, known_sky, number, short_day, signed, sky_icon, snow_headline, with_unit,
};
use crate::i18n::{Lang, Messages, fill, language_in, messages, plural};
use crate::summary::Summary;
use askama::Template;
use ubac_core::stations::{Station, country_name};

/// One figure of the band, with its legend: a tile of the dark card, or a key figure of the ski
/// domain.
#[derive(Debug, PartialEq)]
struct Tile {
    /// Name of the icon drawn in front of the legend: a `<symbol>` of `web/icons.html`. The
    /// icon is decoration, the legend says the same thing in words.
    icon: &'static str,
    label: &'static str,
    value: String,
}

/// The tiles of the measures that have a value, each given as its icon, its legend and its
/// value: a missing one is left out.
fn tiles<const N: usize>(measures: [(&'static str, &'static str, Option<String>); N]) -> Vec<Tile> {
    measures
        .into_iter()
        .filter_map(|(icon, label, value)| {
            Some(Tile {
                icon,
                label,
                value: value?,
            })
        })
        .collect()
}

/// The key figures of a ski domain, for the strip of the header: the altitudes of the bottom and
/// of the top of its pistes, its kilometres of pistes and the number of its lifts, written in
/// `lang`. A figure the domain file does not hold is left out, and so are pistes that do not
/// round to a kilometre: the strip never shows a zero or a dash. Without `domain` it is empty.
fn key_figures(lang: Lang, domain: Option<&DomainSummary>) -> Vec<Tile> {
    let Some(domain) = domain else {
        return Vec::new();
    };
    let t = messages(lang);
    let metres = |altitude: Option<i32>| with_unit(lang, altitude.map(f64::from), "m");
    let lifts = domain.lifts.filter(|count| *count > 0);
    tiles([
        ("bas", t.pistes_bottom, metres(domain.bottom_m)),
        ("sommet", t.pistes_top, metres(domain.top_m)),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Measure {
    /// The column whose cells carry the icon of their own sky.
    Sky,
    High,
    Low,
    Fresh,
    Ground,
    Wind,
    /// The column that carries the mark of a strong wind.
    Gusts,
    FreezingLevel,
}

impl Measure {
    /// The measures of a day, in the order of the columns of the table.
    const ALL: [Self; 8] = [
        Self::Sky,
        Self::High,
        Self::Low,
        Self::Fresh,
        Self::Ground,
        Self::Wind,
        Self::Gusts,
        Self::FreezingLevel,
    ];

    /// Icon of the header of the column.
    const fn icon(self) -> &'static str {
        match self {
            Self::Sky => SKY_ICON,
            Self::High => "chaud",
            Self::Low => "froid",
            Self::Fresh => "flocon",
            Self::Ground => "sol",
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
            Self::Ground => t.snow_on_ground,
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
            Self::Ground => with_unit(lang, day.jour.neige_cm, "cm"),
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
#[derive(Debug, PartialEq)]
struct Table {
    caption: String,
    columns: Vec<Column>,
    rows: Vec<DayRow>,
}

impl Table {
    /// The table of `days`, one per date of `dates`, written in `lang`.
    fn new(lang: Lang, dates: &[String], days: &[StationDay]) -> Self {
        let t = messages(lang);
        let measures: Vec<Measure> = Measure::ALL
            .into_iter()
            .filter(|measure| days.iter().any(|day| measure.text(lang, day).is_some()))
            .collect();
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
        Self {
            caption,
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
                .map(|(date, day)| DayRow {
                    snow: day.jour.fraiche_cm >= Some(0.5),
                    day: short_day(lang, date),
                    cells: measures
                        .iter()
                        .map(|measure| Cell {
                            label: measure.label(t),
                            value: measure.text(lang, day),
                            icon: if *measure == Measure::Sky {
                                sky_icon(day.jour.code)
                            } else {
                                None
                            },
                            mark: (*measure == Measure::Gusts && day.strong_wind())
                                .then_some(t.strong_wind),
                        })
                        .collect(),
                })
                .collect(),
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
#[derive(Debug, PartialEq)]
struct Figures {
    /// The figures of the day, for the dark card.
    today: Vec<Tile>,
    /// The conditions at the time of the forecast. Empty when Open-Meteo gave none: the block
    /// is then left out.
    now: Vec<Tile>,
    /// The new snow of the week. `None` when no day has a snowfall figure.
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
        let now = bulletin.current.as_ref().map_or_else(Vec::new, |now| {
            tiles([
                (
                    "thermometre",
                    t.temperature,
                    with_unit(lang, now.temperature, "°C"),
                ),
                (
                    sky_icon(now.code).unwrap_or(SKY_ICON),
                    t.sky,
                    known_sky(lang, now.code).map(str::to_owned),
                ),
                ("vent", t.wind, with_unit(lang, now.wind_kmh, "km/h")),
                (GUSTS_ICON, t.gusts, with_unit(lang, now.gusts_kmh, "km/h")),
                (
                    FREEZING_ICON,
                    t.freezing_level,
                    with_unit(lang, now.freezing_level_m, "m"),
                ),
            ])
        });
        let snow = bulletin.week_snow().map(|snow| {
            let peak = snow
                .peak
                .and_then(|(position, fall)| Some((fall, bulletin.dates.get(position)?.as_str())));
            snow_headline(lang, snow.total_cm, snow.days, peak)
        });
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
            table: Table::new(lang, later_dates, later_days),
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
        Some(Self {
            today: tiles([
                (
                    "sol",
                    t.snow_on_ground,
                    with_unit(lang, today.jour.neige_cm, "cm"),
                ),
                ("flocon", t.fresh_today, fresh(lang, today)),
                (
                    "vent",
                    t.max_wind,
                    with_unit(lang, today.jour.vent_kmh, "km/h"),
                ),
            ]),
            now,
            snow,
            week: Table::new(lang, week_dates, week_days),
            later,
            strong_wind,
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
        }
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
    /// The key figures of the ski domain, under the name. Empty for a station without a domain
    /// file: the strip is then left out.
    key_figures: Vec<Tile>,
    /// The altitude of the forecast, as a note under the key figures, which are altitudes too:
    /// `Prévisions vers 1 800 m`.
    forecast_around: String,
    /// The note under the week, which names the altitude of the forecast.
    week_note: String,
    lat: f64,
    lon: f64,
    /// `None` when there is no forecast: the page says so and keeps its dashes.
    figures: Option<Figures>,
    /// `None` when Wikipedia gave no article: the page says that the description is unavailable.
    summary: Option<SummaryView<'a>>,
    /// The texts the script of the page writes, as a JSON object.
    script_messages: String,
}

impl<'a> StationPage<'a> {
    /// The page of `station` in `lang`, with the figures of `bulletin` (its own bulletin) and
    /// `summary` when the services answered.
    pub(super) fn new(
        lang: Lang,
        station: &'a Station,
        origin: &str,
        bulletin: Option<&StationBulletin>,
        summary: Option<&'a Summary>,
    ) -> Self {
        let t = messages(lang);
        let country = country_name(lang, &station.pays);
        let altitude = milliers(lang, station.alt);
        let path = format!("/resort/{}", station.slug);
        let named = [
            ("name", station.nom.as_str()),
            ("country", country),
            ("altitude", altitude.as_str()),
        ];
        Self {
            t,
            frame: Frame::new(lang, origin, &path, &path),
            name: &station.nom,
            slug: &station.slug,
            country,
            country_href: localized(
                lang,
                &format!("/country/{}", station.pays.to_ascii_lowercase()),
            ),
            title: fill(t.resort_title, &named),
            description: fill(t.resort_description, &named),
            back: fill(t.back_to_country, &named),
            key_figures: key_figures(lang, domain_summary(&station.slug).as_ref()),
            forecast_around: fill(t.forecast_around, &named),
            week_note: fill(t.week_note, &named),
            lat: station.lat,
            lon: station.lon,
            figures: bulletin.and_then(|bulletin| Figures::new(lang, bulletin)),
            summary: summary.map(|summary| SummaryView::new(lang, summary)),
            // The keys of `runs` are the fields of `km` in the answer of /api/domain/{slug}.
            script_messages: serde_json::json!({
                "runs": {
                    "novice": t.runs_green,
                    "easy": t.runs_blue,
                    "intermediate": t.runs_red,
                    "advanced": t.runs_black,
                    "autre": t.runs_other,
                    "remontee": t.lifts,
                },
                "no_runs": t.no_runs,
                "runs_unavailable": t.runs_unavailable,
                "view_3d": t.view_3d,
                "view_flat": t.view_flat,
                "satellite_view": t.satellite_view,
                "map_view": t.map_view,
                "map3d_unsupported": t.map3d_unsupported,
                "terrain_credit": t.terrain_credit,
            })
            .to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, Figures, StationPage, Table, Tile, key_figures};
    use crate::domain::DomainSummary;
    use crate::forecast::tests_support::{
        day, gourette_bulletin, gourette_detailed_bulletin, station_days, three_stations,
    };
    use crate::format::SnowHeadline;
    use crate::i18n::Lang;
    use crate::pages::tests_support::{icon_names, symbol_names};
    use askama::Template as _;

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
                ("Vent maximal", "32 km/h"),
            ]
        );
        assert_eq!(
            texts(&figures.now),
            [
                ("Température", "5 °C"),
                ("Ciel", "Nuages"),
                ("Vent", "26 km/h"),
                ("Rafales", "59 km/h"),
                ("Isotherme 0 °C", "2\u{202f}770 m"),
            ]
        );
        assert_eq!(
            figures.snow,
            Some(SnowHeadline {
                figure: Some("132 cm".to_owned()),
                sentence: "en 7 jours, dont 47 cm lundi.".to_owned(),
            })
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
                "Neige au sol",
                "Vent",
                "Rafales",
                "Isotherme 0 °C"
            ]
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
                "22 cm",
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
            [None, None, None, None, None, None, Some("Vent fort"), None]
        );
        assert_eq!(marks[1], [None; 8]);
        assert_eq!(
            figures.week.rows[0].cells[6],
            Cell {
                label: "Rafales",
                value: Some("68 km/h".to_owned()),
                icon: None,
                mark: Some("Vent fort"),
            }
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
    }

    // The answer recorded with the AROME model and the query of the bulletins: no snow depth,
    // nothing past the range of the model, no gust, no 0 °C level and no current conditions.
    #[test]
    fn missing_measures_are_left_out_without_a_dash_or_a_zero() {
        let figures = Figures::new(Lang::Fr, &gourette_bulletin()).expect("should hold a day");

        assert_eq!(
            texts(&figures.today),
            [
                ("Neige fraîche du jour", "+0 cm"),
                ("Vent maximal", "4 km/h")
            ],
            "this model gives no snow depth"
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
                ("Neige fraîche du jour", "+1 cm"),
                ("Vent maximal", "25 km/h"),
            ]
        );
        assert_eq!(
            columns(&figures.week),
            [
                "Ciel",
                "Maxi",
                "Mini",
                "Neige fraîche",
                "Neige au sol",
                "Vent"
            ]
        );
        assert_eq!(row(&figures.week, 1)[3], "+0 cm");
        assert_eq!(
            row(&figures.week, 2),
            ["", "3 °C", "-4 °C", "", "1\u{202f}234 cm", "25 km/h"]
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
            Some("Aucune chute de neige prévue sur 7 jours.")
        );
    }

    #[test]
    fn bulletin_without_a_day_gives_no_figures() {
        let bulletin = station_days(Vec::new());

        assert_eq!(Figures::new(Lang::Fr, &bulletin), None);
    }

    /// The summary of a domain file whose text is `json`.
    fn summary(json: &str) -> DomainSummary {
        serde_json::from_str(json).expect("should read the summary")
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
        assert!(key_figures(Lang::Fr, None).is_empty(), "no domain file");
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

    // The strip is written by the server from the embedded domain file of the station, with or
    // without a forecast; it takes the place of the pills of the first version.
    #[test]
    fn page_shows_the_key_figures_of_its_domain_file_under_the_name() {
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
        assert!(html.contains("<p class=\"note\">Prévisions vers 1\u{202f}800 m</p>"));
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
        assert_eq!(page.forecast_around, "Prévisions vers 2\u{202f}000 m");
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
        assert_eq!(figures.now[1].icon, "nuages", "the sky of the moment");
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
}
