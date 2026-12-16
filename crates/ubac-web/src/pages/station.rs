// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a station: its figures of the day, its week and its summary. The map and the
//! pistes are left to the script of the page, which reads where the station is in the page.
use super::milliers;
use crate::forecast::{Jour, Reponse};
use crate::format::{number, short_day, signed, sky, temperatures};
use crate::summary::Summary;
use askama::Template;
use ubac_core::stations::{Station, nom_pays};

/// One day of the week of a station.
#[derive(Debug, PartialEq)]
struct WeekDay {
    /// Whether snow falls that day: the card is then set apart.
    snow: bool,
    day: String,
    fresh: String,
    sky: &'static str,
    temperatures: String,
    wind: String,
    ground: String,
}

impl WeekDay {
    fn new(date: &str, day: &Jour) -> Self {
        Self {
            snow: day.fraiche_cm >= Some(0.5),
            day: short_day(date),
            fresh: format!("{} cm", signed("+", day.fraiche_cm)),
            sky: sky(day.code),
            temperatures: temperatures(day.temp_min, day.temp_max),
            wind: format!("Vent {} km/h", number(day.vent_kmh)),
            ground: format!("{} cm au sol", number(day.neige_cm)),
        }
    }
}

/// The figures of the day and the week of a station, when Open-Meteo answered.
#[derive(Debug, PartialEq)]
struct Figures {
    ground: String,
    fresh: String,
    wind: String,
    week: Vec<WeekDay>,
}

impl Figures {
    /// The figures of the first station of `bulletins`. `None` when it has no day.
    fn new(bulletins: &Reponse<'_>) -> Option<Self> {
        let days = &bulletins.stations.first()?.jours;
        let today = days.first()?;
        Some(Self {
            ground: format!("{} cm", number(today.neige_cm)),
            fresh: format!("{} cm", signed("+", today.fraiche_cm)),
            wind: format!("{} km/h", number(today.vent_kmh)),
            week: bulletins
                .dates
                .iter()
                .zip(days)
                .map(|(date, day)| WeekDay::new(date, day))
                .collect(),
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
    /// The page of `station`, with the figures of `bulletins` (its own bulletin) and `summary`
    /// when the services answered.
    pub(super) fn new(
        station: &'a Station,
        origin: &str,
        bulletins: Option<&Reponse<'_>>,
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
            figures: bulletins.and_then(Figures::new),
            summary,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Figures, StationPage, WeekDay};
    use crate::forecast::tests_support::{day, gourette_bulletin, three_stations};
    use crate::forecast::{Bulletin, Jour, Reponse};

    /// The bulletin of Gourette alone over `days`, from 2026-12-15.
    fn week(days: Vec<Jour>) -> Reponse<'static> {
        let dates = ["2026-12-15", "2026-12-16", "2026-12-17"];
        Reponse {
            dates: dates[..days.len()]
                .iter()
                .map(|date| (*date).to_owned())
                .collect(),
            stations: vec![Bulletin {
                station: three_stations()[1],
                jours: days,
            }],
        }
    }

    // The answer recorded with the AROME model: no snow depth, and nothing past its range.
    #[test]
    fn recorded_forecast_gives_the_figures_of_the_day_and_seven_days() {
        let bulletins = gourette_bulletin();

        let figures = Figures::new(&bulletins).expect("should hold a day");

        assert_eq!(figures.ground, "– cm", "this model gives no snow depth");
        assert_eq!(figures.fresh, "+0 cm");
        assert_eq!(figures.wind, "4 km/h");
        assert_eq!(figures.week.len(), 7);
        assert_eq!(
            figures.week[0],
            WeekDay {
                snow: false,
                day: "mar. 15".to_owned(),
                fresh: "+0 cm".to_owned(),
                sky: "Nuages",
                temperatures: "0 / 6 °C".to_owned(),
                wind: "Vent 4 km/h".to_owned(),
                ground: "– cm au sol".to_owned(),
            }
        );
        let last = &figures.week[6];
        assert_eq!(last.day, "lun. 21");
        assert_eq!(
            (last.fresh.as_str(), last.sky, last.temperatures.as_str()),
            ("– cm", "–", "– / – °C"),
            "past the range of the model, every figure is a dash"
        );
        assert_eq!(last.wind, "Vent – km/h");
    }

    #[test]
    fn day_with_snowfall_is_set_apart_from_half_a_centimetre() {
        let bulletins = week(vec![
            day(Some(84.6), Some(0.5), Some(73)),
            day(Some(84.6), Some(0.49), Some(73)),
            day(Some(1234.0), None, None),
        ]);

        let figures = Figures::new(&bulletins).expect("should hold a day");

        let snow: Vec<bool> = figures.week.iter().map(|day| day.snow).collect();
        assert_eq!(snow, [true, false, false]);
        assert_eq!(figures.ground, "85 cm");
        assert_eq!(figures.fresh, "+1 cm");
        assert_eq!(figures.wind, "25 km/h");
        assert_eq!(figures.week[1].fresh, "+0 cm");
        assert_eq!(figures.week[2].fresh, "– cm");
        assert_eq!(figures.week[2].ground, "1\u{202f}234 cm au sol");
        assert_eq!(figures.week[2].day, "jeu. 17");
    }

    #[test]
    fn bulletin_without_a_day_gives_no_figures() {
        let bulletins = week(Vec::new());

        assert_eq!(Figures::new(&bulletins), None);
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
}
