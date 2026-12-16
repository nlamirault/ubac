// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a station: its figures of the day, its week and its summary. The map and the
//! pistes are left to the script of the page, which reads where the station is in the page.
use super::milliers;
use crate::forecast::{FORECAST_DAYS, STRONG_GUST_KMH, StationBulletin, StationDay};
use crate::format::{
    SnowHeadline, known_sky, number, short_day, signed, sky_icon, snow_headline, with_unit,
};
use crate::summary::Summary;
use askama::Template;
use ubac_core::stations::{Station, nom_pays};

/// What marks a day of strong wind, in words: the mark is never a colour alone.
const STRONG_WIND_MARK: &str = "Vent fort";

/// One figure of the dark card, with its legend.
#[derive(Debug, PartialEq)]
struct Tile {
    /// Name of the icon drawn in front of the legend: a `<symbol>` of `web/icones.html`. The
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

/// Icon of the header of the sky. A cell and the tile of the moment draw the icon of their own
/// sky instead.
const SKY_ICON: &str = "nuages";

/// New snow of a day with its sign, such as `+12 cm`.
fn fresh(day: &StationDay) -> Option<String> {
    let fall = day.jour.fraiche_cm?;
    Some(format!("{} cm", signed("+", Some(fall))))
}

/// Text of one measure of a day, or `None` when the day does not hold it.
type MeasureText = fn(&StationDay) -> Option<String>;

/// The measures of a day, in the order of the columns of the table: the icon and the header of
/// each, and its text for one day.
const MEASURES: [(&str, &str, MeasureText); 8] = [
    (SKY_ICON, SKY, |day| {
        known_sky(day.jour.code).map(str::to_owned)
    }),
    ("chaud", "Maxi", |day| with_unit(day.jour.temp_max, "°C")),
    ("froid", "Mini", |day| with_unit(day.jour.temp_min, "°C")),
    ("flocon", "Neige fraîche", fresh),
    ("sol", "Neige au sol", |day| {
        with_unit(day.jour.neige_cm, "cm")
    }),
    ("vent", "Vent", |day| with_unit(day.jour.vent_kmh, "km/h")),
    (GUSTS_ICON, GUSTS, |day| with_unit(day.gusts_kmh, "km/h")),
    ("isotherme", "Isotherme 0 °C", |day| {
        with_unit(day.freezing_level_m, "m")
    }),
];

/// Header of the sky, the column whose cells carry the icon of their own sky.
const SKY: &str = "Ciel";

/// Header of the gusts, the column that carries the mark of a strong wind.
const GUSTS: &str = "Rafales";

/// Icon of the gusts, drawn again in the mark of a strong wind.
const GUSTS_ICON: &str = "rafales";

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
    /// [`STRONG_WIND_MARK`] in the gusts of a day of strong wind.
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
    /// The table of `days`, one per date of `dates`.
    fn new(dates: &[String], days: &[StationDay]) -> Self {
        let measures: Vec<_> = MEASURES
            .iter()
            .filter(|(_, _, text)| days.iter().any(|day| text(day).is_some()))
            .collect();
        let caption = match (dates.first(), dates.last()) {
            (Some(first), Some(last)) if first != last => format!(
                "Prévisions jour par jour, du {} au {}",
                short_day(first),
                short_day(last)
            ),
            (Some(only), _) => format!("Prévisions du {}", short_day(only)),
            _ => "Prévisions".to_owned(),
        };
        Self {
            caption,
            columns: measures
                .iter()
                .map(|(icon, label, _)| Column { icon, label })
                .collect(),
            rows: dates
                .iter()
                .zip(days)
                .map(|(date, day)| DayRow {
                    snow: day.jour.fraiche_cm >= Some(0.5),
                    day: short_day(date),
                    cells: measures
                        .iter()
                        .map(|(_, label, text)| Cell {
                            label,
                            value: text(day),
                            icon: if *label == SKY {
                                sky_icon(day.jour.code)
                            } else {
                                None
                            },
                            mark: (*label == GUSTS && day.strong_wind())
                                .then_some(STRONG_WIND_MARK),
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
    /// The figures of `bulletin`. `None` when it has no day.
    fn new(bulletin: &StationBulletin) -> Option<Self> {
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
                    "Température",
                    with_unit(now.temperature, "°C"),
                ),
                (
                    sky_icon(now.code).unwrap_or(SKY_ICON),
                    SKY,
                    known_sky(now.code).map(str::to_owned),
                ),
                ("vent", "Vent", with_unit(now.wind_kmh, "km/h")),
                (GUSTS_ICON, GUSTS, with_unit(now.gusts_kmh, "km/h")),
                (
                    "isotherme",
                    "Isotherme 0 °C",
                    with_unit(now.freezing_level_m, "m"),
                ),
            ])
        });
        let snow = bulletin.week_snow().map(|snow| {
            let peak = snow
                .peak
                .and_then(|(position, fall)| Some((fall, bulletin.dates.get(position)?.as_str())));
            snow_headline(snow.total_cm, snow.days, peak)
        });
        let later = (!later_days.is_empty()).then(|| Later {
            label: if later_days.len() == 1 {
                format!("Jour {}, moins certain", split + 1)
            } else {
                format!(
                    "Jours {} à {}, moins certains",
                    split + 1,
                    split + later_days.len()
                )
            },
            table: Table::new(later_dates, later_days),
        });
        let strong_wind = bulletin.days.iter().any(StationDay::strong_wind).then(|| {
            format!(
                "{STRONG_WIND_MARK} : rafales de plus de {} km/h. Les remontées du haut du \
                 domaine peuvent s’arrêter.",
                number(Some(STRONG_GUST_KMH))
            )
        });
        Some(Self {
            today: tiles([
                ("sol", "Neige au sol", with_unit(today.jour.neige_cm, "cm")),
                ("flocon", "Neige fraîche du jour", fresh(today)),
                (
                    "vent",
                    "Vent maximal",
                    with_unit(today.jour.vent_kmh, "km/h"),
                ),
            ]),
            now,
            snow,
            week: Table::new(week_dates, week_days),
            later,
            strong_wind,
        })
    }
}

/// The texts of a station page, placed by `web/station.html`.
#[derive(Debug, Template)]
#[template(path = "station.html")]
pub(super) struct StationPage<'a> {
    name: &'a str,
    slug: &'a str,
    country: &'a str,
    /// Code of the country in lowercase, for the address of its page.
    code: String,
    altitude: String,
    url: String,
    lat: f64,
    lon: f64,
    /// `None` when there is no forecast: the page says so and keeps its dashes.
    figures: Option<Figures>,
    /// `None` when Wikipedia gave no article: the page says that the description is unavailable.
    summary: Option<&'a Summary>,
}

impl<'a> StationPage<'a> {
    /// The page of `station`, with the figures of `bulletin` (its own bulletin) and `summary`
    /// when the services answered.
    pub(super) fn new(
        station: &'a Station,
        origin: &str,
        bulletin: Option<&StationBulletin>,
        summary: Option<&'a Summary>,
    ) -> Self {
        Self {
            name: &station.nom,
            slug: &station.slug,
            country: nom_pays(&station.pays),
            code: station.pays.to_ascii_lowercase(),
            altitude: milliers(station.alt),
            url: format!("{origin}/station/{}", station.slug),
            lat: station.lat,
            lon: station.lon,
            figures: bulletin.and_then(Figures::new),
            summary,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, Figures, StationPage, Table, Tile};
    use crate::forecast::tests_support::{
        day, gourette_bulletin, gourette_detailed_bulletin, station_days, three_stations,
    };
    use crate::format::SnowHeadline;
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
        let figures = Figures::new(&gourette_detailed_bulletin()).expect("should hold a day");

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
        let figures = Figures::new(&gourette_detailed_bulletin()).expect("should hold a day");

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

        let figures = Figures::new(&bulletin).expect("should hold a day");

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
        let figures = Figures::new(&gourette_bulletin()).expect("should hold a day");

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

        let figures = Figures::new(&bulletin).expect("should hold a day");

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

        let figures = Figures::new(&bulletin).expect("should hold a day");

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

        assert_eq!(Figures::new(&bulletin), None);
    }

    #[test]
    fn page_holds_what_is_known_without_any_service() {
        let stations = three_stations();

        let page = StationPage::new(stations[2], "https://ubac.example", None, None);

        assert_eq!(page.name, "Baqueira Beret");
        assert_eq!(page.country, "Espagne");
        assert_eq!(page.code, "es");
        assert_eq!(page.altitude, "2\u{202f}000");
        assert_eq!(page.url, "https://ubac.example/station/baqueira-beret");
        assert_eq!((page.lat, page.lon), (42.699, 0.935));
        assert_eq!(page.figures, None);
        assert!(page.summary.is_none());
    }

    // Every icon the page draws is a symbol the page holds, and each sky has its own.
    #[test]
    fn every_icon_of_the_page_is_one_of_its_symbols() {
        let bulletin = gourette_detailed_bulletin();
        let station = three_stations()[1];

        let figures = Figures::new(&bulletin).expect("should hold a day");
        let page = StationPage::new(station, "", Some(&bulletin), None)
            .render()
            .expect("should write the page");
        let frame = StationPage::new(station, "", None, None)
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
