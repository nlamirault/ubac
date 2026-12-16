// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a country: its bulletin for one measure on one day, the stations sorted by that
//! measure, and the links to the other measures and days.
use super::home::{Tag, country_codes};
use super::milliers;
use crate::forecast::{Bulletin, FORECAST_DAYS, Jour, Reponse};
use crate::format::{
    highest, highest_first, leads, long_day, number, plural, short_day, signed, sky, temperatures,
    weekday,
};
use askama::Template;
use ubac_core::stations::{Station, nom_pays};

/// The two measures of a bulletin: the chosen one drives the figure, the list and the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Measure {
    /// Snowfall expected in the day.
    #[default]
    Fresh,
    /// Snow on the ground at noon.
    Ground,
}

impl Measure {
    const ALL: [Self; 2] = [Self::Fresh, Self::Ground];

    /// Name of the measure in the path of a country page.
    fn segment(self) -> &'static str {
        match self {
            Self::Fresh => "fraiche",
            Self::Ground => "sol",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Fresh => "Neige fraîche",
            Self::Ground => "Neige au sol",
        }
    }

    /// Sign written in front of a figure of the measure.
    fn sign(self) -> &'static str {
        match self {
            Self::Fresh => "+",
            Self::Ground => "",
        }
    }

    fn of(self, day: &Jour) -> Option<f64> {
        match self {
            Self::Fresh => day.fraiche_cm,
            Self::Ground => day.neige_cm,
        }
    }

    /// The measure of `day` with its sign and its unit, such as `+12 cm`.
    fn value(self, day: &Jour) -> String {
        format!("{} cm", signed(self.sign(), self.of(day)))
    }
}

/// What a country page shows: a measure, on a day counted from today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) measure: Measure,
    pub(crate) day: usize,
}

impl Choice {
    /// The measure and the day as the path writes them. What is left out is the default: fresh
    /// snow, today. Each choice has one writing, so each view has one address.
    fn segments(self) -> (Option<&'static str>, Option<usize>) {
        match (self.measure, self.day) {
            (Measure::Fresh, 0) => (None, None),
            (measure, 0) => (Some(measure.segment()), None),
            (measure, day) => (Some(measure.segment()), Some(day)),
        }
    }

    /// Address of the page of the country `code` for this choice: /pays/fr, /pays/fr/sol or
    /// /pays/fr/fraiche/2. The choice is in the path, never in a query string: a cache that
    /// drops the query string cannot mix two views.
    pub(crate) fn path(self, code: &str) -> String {
        let (measure, day) = self.segments();
        let mut path = format!("/pays/{code}");
        if let Some(measure) = measure {
            path.push('/');
            path.push_str(measure);
        }
        if let Some(day) = day {
            path.push('/');
            path.push_str(&day.to_string());
        }
        path
    }

    /// Reads the choice from the segments that follow the country in a path. `None` for an
    /// unknown measure and for a day that is not a plain number under [`FORECAST_DAYS`]. The
    /// choice comes with `true` when the segments are the ones [`Choice::path`] writes, and
    /// `false` for another writing of the same view, such as `fraiche` alone or a day `0`.
    pub(crate) fn parse(measure: Option<&str>, day: Option<&str>) -> Option<(Self, bool)> {
        let chosen = match measure {
            Some(segment) => Measure::ALL.into_iter().find(|m| m.segment() == segment)?,
            None => Measure::default(),
        };
        let number = match day {
            Some(text) => {
                let number: usize = text.parse().ok()?;
                (number < FORECAST_DAYS && number.to_string() == text).then_some(number)?
            }
            None => 0,
        };
        let choice = Self {
            measure: chosen,
            day: number,
        };
        let direct = choice.segments() == (measure, day.map(|_| number));
        Some((choice, direct))
    }
}

/// A link of a selector: a country, a measure or a day.
#[derive(Debug, PartialEq)]
struct Link<'a> {
    href: String,
    label: &'a str,
    current: bool,
}

/// The link to a day: its short name and the leading value of the measure on that day.
#[derive(Debug, PartialEq)]
struct DayLink {
    href: String,
    day: String,
    value: String,
    current: bool,
}

/// The card of a station in the list, and what the script needs to put it on the map.
#[derive(Debug, PartialEq)]
struct Card<'a> {
    href: String,
    lat: f64,
    lon: f64,
    name: &'a str,
    /// The chosen measure, with its sign: the large figure of the card.
    figure: String,
    unit: &'static str,
    /// The chosen measure with its sign and its unit: the text of the marker on the map.
    marker: String,
    sky: &'static str,
    /// Country and altitude, above the name.
    overline: String,
    other_name: &'static str,
    other: String,
    temperatures: String,
    wind: String,
}

/// The figures and lists of a country page, when Open-Meteo answered.
#[derive(Debug)]
struct Figures<'a> {
    highest_ground: String,
    station_count: usize,
    highest_fresh: String,
    /// The day and the sky of the leading station, such as `Mardi · Nuages`.
    day: String,
    figure: String,
    temperatures: String,
    detail: String,
    measures: Vec<Link<'static>>,
    days: Vec<DayLink>,
    ribbon: Vec<Tag<'a>>,
    /// Number of stations and how they are sorted.
    count: String,
    /// The end of `count`, which the search script writes again after a new number.
    sorted_by: String,
    cards: Vec<Card<'a>>,
    map_note: String,
}

/// The texts of a country page, placed by `web/pays.html`.
#[derive(Debug, Template)]
#[template(path = "pays.html")]
pub(super) struct CountryPage<'a> {
    country: &'a str,
    /// Canonical URL, the same for every measure and day of the country.
    url: String,
    countries: Vec<Link<'a>>,
    measure: &'static str,
    /// `None` when there is no forecast: the page says so and keeps its dashes.
    figures: Option<Figures<'a>>,
}

/// The station that leads on `day` for `measure`: the first of the highest values. A station
/// without the value never leads one that has it.
fn leader<'a, 'b>(
    stations: &'a [Bulletin<'b>],
    day: usize,
    measure: Measure,
) -> Option<&'a Bulletin<'b>> {
    stations.iter().reduce(|leader, candidate| {
        if leads(
            measure.of(&candidate.jours[day]),
            measure.of(&leader.jours[day]),
        ) {
            candidate
        } else {
            leader
        }
    })
}

/// The sentence under the figure: where the measure leads, and the weather there.
fn detail(measure: Measure, station: &Station, day: &Jour) -> String {
    let place = format!("{}, vers {} m", station.nom, milliers(station.alt));
    let weather = format!(
        "{}, vent {} km/h",
        temperatures(day.temp_min, day.temp_max),
        number(day.vent_kmh)
    );
    match (measure, measure.of(day)) {
        // The leading station has no figure: no station has one for this measure on this day.
        (_, None) => format!("{} : prévision indisponible ce jour-là.", measure.name()),
        (Measure::Fresh, Some(fresh)) if fresh < 0.5 => {
            "Aucune chute de neige attendue sur les stations suivies.".to_owned()
        }
        (Measure::Fresh, Some(_)) => format!(
            "Neige fraîche attendue à {place}. {weather}, {} cm au sol.",
            number(day.neige_cm)
        ),
        (Measure::Ground, Some(ground)) if ground < 0.5 => {
            "Pas de neige au sol sur les stations suivies.".to_owned()
        }
        (Measure::Ground, Some(_)) => format!(
            "Le plus de neige au sol à {place}. {weather}, {} cm attendus.",
            signed("+", day.fraiche_cm)
        ),
    }
}

impl<'a> Card<'a> {
    /// The card of `station` on `day`: the chosen measure in large, the other measure, the wind
    /// and the temperatures under it.
    fn new(station: &'a Station, day: &Jour, measure: Measure) -> Self {
        let (unit, other_name, other) = match measure {
            Measure::Fresh => (
                "cm attendus",
                "Au sol",
                format!("{} cm", number(day.neige_cm)),
            ),
            Measure::Ground => (
                "cm au sol",
                "Fraîche",
                format!("{} cm", signed("+", day.fraiche_cm)),
            ),
        };
        Self {
            href: format!("/station/{}", station.slug),
            lat: station.lat,
            lon: station.lon,
            name: &station.nom,
            figure: signed(measure.sign(), measure.of(day)),
            unit,
            marker: measure.value(day),
            sky: sky(day.code),
            overline: format!(
                "{} · vers {} m",
                nom_pays(&station.pays),
                milliers(station.alt)
            ),
            other_name,
            other,
            temperatures: temperatures(day.temp_min, day.temp_max),
            wind: format!("{} km/h", number(day.vent_kmh)),
        }
    }
}

impl<'a> Figures<'a> {
    /// The figures of `choice` for the country `code` (in lowercase). `None` when `bulletins`
    /// does not hold the day of the choice.
    fn new(code: &str, bulletins: &Reponse<'a>, choice: Choice) -> Option<Self> {
        let Choice { measure, day } = choice;
        let date = bulletins.dates.get(day)?;
        let stations = &bulletins.stations;
        if stations
            .iter()
            .any(|s| s.jours.len() != bulletins.dates.len())
        {
            return None;
        }
        let first = leader(stations, day, measure)?;
        let leading = &first.jours[day];
        let on = |station: &Bulletin<'_>| measure.of(&station.jours[day]);
        let ground = |station: &Bulletin<'_>| station.jours[day].neige_cm;

        let mut by_measure: Vec<&Bulletin<'a>> = stations.iter().collect();
        by_measure.sort_by(|a, b| highest_first(on(a), on(b)));
        let ribbon = by_measure
            .iter()
            .map(|station| Tag {
                name: &station.station.nom,
                value: measure.value(&station.jours[day]),
            })
            .collect();
        // On a tie (often: no snowfall expected), snow on the ground decides.
        let mut listed: Vec<&Bulletin<'a>> = stations.iter().collect();
        listed.sort_by(|a, b| {
            highest_first(on(a), on(b)).then_with(|| highest_first(ground(a), ground(b)))
        });
        let count = listed.len();
        let sorted_by = format!("{}, {}", measure.name().to_lowercase(), weekday(date));

        Some(Self {
            highest_ground: format!("{} cm", number(highest(stations.iter().map(ground)))),
            station_count: count,
            highest_fresh: format!(
                "{} cm",
                signed(
                    "+",
                    highest(stations.iter().map(|s| s.jours[day].fraiche_cm))
                )
            ),
            day: format!("{} · {}", long_day(date), sky(leading.code)),
            figure: signed(measure.sign(), measure.of(leading)),
            temperatures: temperatures(leading.temp_min, leading.temp_max),
            detail: detail(measure, first.station, leading),
            measures: Measure::ALL
                .into_iter()
                .map(|other| Link {
                    href: Choice {
                        measure: other,
                        day,
                    }
                    .path(code),
                    label: other.name(),
                    current: other == measure,
                })
                .collect(),
            days: bulletins
                .dates
                .iter()
                .enumerate()
                .filter_map(|(other, date)| {
                    let value = measure.value(&leader(stations, other, measure)?.jours[other]);
                    Some(DayLink {
                        href: Choice {
                            measure,
                            day: other,
                        }
                        .path(code),
                        day: short_day(date),
                        value,
                        current: other == day,
                    })
                })
                .collect(),
            ribbon,
            count: format!(
                "{count} station{s}, triée{s} par {sorted_by}",
                s = plural(count)
            ),
            sorted_by,
            cards: listed
                .into_iter()
                .map(|station| Card::new(station.station, &station.jours[day], measure))
                .collect(),
            map_note: format!(
                "{} de chaque station, {}. Un clic ouvre sa fiche.",
                measure.name(),
                weekday(date)
            ),
        })
    }
}

impl<'a> CountryPage<'a> {
    /// The page of the country `code`, whatever its case, among `stations`. `None` for a country
    /// without a station, and for a day that `bulletins` does not hold.
    pub(super) fn new(
        stations: &'a [Station],
        code: &str,
        origin: &str,
        choice: Choice,
        bulletins: Option<&Reponse<'a>>,
    ) -> Option<Self> {
        let country = &stations
            .iter()
            .find(|station| station.pays.eq_ignore_ascii_case(code))?
            .pays;
        let lowercase = country.to_ascii_lowercase();
        let figures = match bulletins {
            Some(bulletins) => Some(Figures::new(&lowercase, bulletins, choice)?),
            None => None,
        };
        Some(Self {
            country: nom_pays(country),
            url: format!("{origin}/pays/{lowercase}"),
            countries: country_codes(stations)
                .into_iter()
                .map(|other| Link {
                    href: format!("/pays/{}", other.to_ascii_lowercase()),
                    label: nom_pays(other),
                    current: other == country,
                })
                .collect(),
            measure: choice.measure.name(),
            figures,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, CountryPage, Figures, Measure, detail};
    use crate::forecast::tests_support::{bulletins_of, day, three_bulletins, three_stations};
    use crate::forecast::{FORECAST_DAYS, Jour, Reponse};
    use ubac_core::stations::STATIONS;

    const FRESH: Measure = Measure::Fresh;
    const GROUND: Measure = Measure::Ground;

    fn choice(measure: Measure, day: usize) -> Choice {
        Choice { measure, day }
    }

    fn figures<'a>(bulletins: &Reponse<'a>, measure: Measure, day: usize) -> Figures<'a> {
        Figures::new("fr", bulletins, choice(measure, day)).expect("should hold the day")
    }

    /// One day for the three stations, in the order of `three_stations`.
    fn one_day(days: &[Jour]) -> Reponse<'static> {
        bulletins_of(&three_stations(), &["2026-12-17"], days)
    }

    #[test]
    fn each_view_has_one_address() {
        for (measure, day, path) in [
            (FRESH, 0, "/pays/fr"),
            (GROUND, 0, "/pays/fr/sol"),
            (FRESH, 2, "/pays/fr/fraiche/2"),
            (GROUND, 6, "/pays/fr/sol/6"),
        ] {
            assert_eq!(choice(measure, day).path("fr"), path);
        }
    }

    #[test]
    fn path_segments_are_read_back_as_the_choice_that_wrote_them() {
        for measure in [FRESH, GROUND] {
            for day in 0..FORECAST_DAYS {
                let path = choice(measure, day).path("fr");
                let mut segments = path.split('/').skip(3);

                let read = Choice::parse(segments.next(), segments.next());

                assert_eq!(read, Some((choice(measure, day), true)), "{path}");
            }
        }
    }

    #[test]
    fn another_writing_of_a_view_is_read_but_is_not_its_address() {
        for (measure, day, expected) in [
            (Some("fraiche"), None, choice(FRESH, 0)),
            (Some("fraiche"), Some("0"), choice(FRESH, 0)),
            (Some("sol"), Some("0"), choice(GROUND, 0)),
        ] {
            assert_eq!(
                Choice::parse(measure, day),
                Some((expected, false)),
                "{measure:?} {day:?}"
            );
        }
    }

    #[test]
    fn unknown_measure_or_day_is_no_view() {
        for (measure, day) in [
            (Some("vent"), None),
            (Some("Sol"), None),
            (Some(""), None),
            (Some("sol"), Some("7")),
            (Some("sol"), Some("01")),
            (Some("sol"), Some("+1")),
            (Some("sol"), Some("-1")),
            (Some("sol"), Some("")),
            (Some("sol"), Some("demain")),
            (Some("sol"), Some("18446744073709551616")),
            (Some("<script>"), Some("1")),
        ] {
            assert_eq!(Choice::parse(measure, day), None, "{measure:?} {day:?}");
        }
    }

    #[test]
    fn recorded_bulletin_of_fresh_snow_names_its_leading_station() {
        let bulletins = three_bulletins();

        let view = figures(&bulletins, FRESH, 0);

        assert_eq!(view.day, "Mardi · Nuages");
        assert_eq!(view.figure, "+0");
        assert_eq!(view.temperatures, "0 / 6 °C");
        assert_eq!(
            view.detail,
            "Aucune chute de neige attendue sur les stations suivies."
        );
        assert_eq!(view.highest_ground, "58 cm");
        assert_eq!(view.highest_fresh, "+0 cm");
        assert_eq!(view.station_count, 3);
        assert_eq!(view.count, "3 stations, triées par neige fraîche, mardi");
        assert_eq!(view.sorted_by, "neige fraîche, mardi");
        assert_eq!(
            view.map_note,
            "Neige fraîche de chaque station, mardi. Un clic ouvre sa fiche."
        );
    }

    #[test]
    fn tie_on_the_measure_is_decided_by_snow_on_the_ground_in_the_list_only() {
        let bulletins = three_bulletins();

        let view = figures(&bulletins, FRESH, 0);

        let listed: Vec<&str> = view.cards.iter().map(|card| card.name).collect();
        let ribbon: Vec<&str> = view.ribbon.iter().map(|tag| tag.name).collect();
        assert_eq!(
            listed,
            ["Baqueira Beret", "Gourette", "La Pierre Saint-Martin"],
            "no snowfall anywhere: the deepest snow comes first"
        );
        assert_eq!(
            ribbon,
            ["La Pierre Saint-Martin", "Gourette", "Baqueira Beret"],
            "the ribbon keeps the order of the stations on a tie"
        );
    }

    #[test]
    fn stations_are_sorted_by_the_chosen_measure_and_missing_values_go_last() {
        let bulletins = one_day(&[
            day(None, Some(3.0), Some(71)),
            day(Some(40.0), None, Some(3)),
            day(Some(90.0), Some(11.6), Some(73)),
        ]);

        let fresh = figures(&bulletins, FRESH, 0);
        let ground = figures(&bulletins, GROUND, 0);

        let names = |view: &Figures<'_>| -> Vec<String> {
            view.cards
                .iter()
                .map(|card| format!("{} {}", card.name, card.marker))
                .collect()
        };
        assert_eq!(
            names(&fresh),
            [
                "Baqueira Beret +12 cm",
                "La Pierre Saint-Martin +3 cm",
                "Gourette – cm"
            ]
        );
        assert_eq!(
            names(&ground),
            [
                "Baqueira Beret 90 cm",
                "Gourette 40 cm",
                "La Pierre Saint-Martin – cm"
            ]
        );
        assert_eq!(fresh.figure, "+12");
        assert_eq!(ground.figure, "90");
        assert_eq!(fresh.highest_fresh, "+12 cm");
        assert_eq!(fresh.highest_ground, "90 cm");
    }

    #[test]
    fn card_shows_the_chosen_measure_in_large_and_the_other_one_under_it() {
        let bulletins = one_day(&[
            day(Some(80.0), Some(4.0), Some(71)),
            day(Some(1234.0), Some(12.4), Some(0)),
            day(Some(10.0), Some(0.0), None),
        ]);

        let fresh = figures(&bulletins, FRESH, 0);
        let ground = figures(&bulletins, GROUND, 0);

        let card = &fresh.cards[0];
        assert_eq!(card.name, "Gourette");
        assert_eq!(card.href, "/station/gourette");
        assert_eq!((card.lat, card.lon), (42.958, -0.333));
        assert_eq!(card.figure, "+12");
        assert_eq!(card.unit, "cm attendus");
        assert_eq!(card.marker, "+12 cm");
        assert_eq!(card.sky, "Soleil");
        assert_eq!(card.overline, "France · vers 1\u{202f}800 m");
        assert_eq!(
            (card.other_name, card.other.as_str()),
            ("Au sol", "1\u{202f}234 cm")
        );
        assert_eq!(card.temperatures, "-4 / 3 °C");
        assert_eq!(card.wind, "25 km/h");
        let card = &ground.cards[0];
        assert_eq!(card.name, "Gourette");
        assert_eq!(card.figure, "1\u{202f}234");
        assert_eq!(card.unit, "cm au sol");
        assert_eq!(card.marker, "1\u{202f}234 cm");
        assert_eq!(
            (card.other_name, card.other.as_str()),
            ("Fraîche", "+12 cm")
        );
        assert_eq!(fresh.cards[2].sky, "–");
    }

    #[test]
    fn detail_names_the_leading_station_and_its_weather() {
        let stations = three_stations();
        let gourette = stations[1];
        let snow = day(Some(84.6), Some(12.4), Some(73));

        assert_eq!(
            detail(FRESH, gourette, &snow),
            "Neige fraîche attendue à Gourette, vers 1\u{202f}800 m. \
             -4 / 3 °C, vent 25 km/h, 85 cm au sol."
        );
        assert_eq!(
            detail(GROUND, gourette, &snow),
            "Le plus de neige au sol à Gourette, vers 1\u{202f}800 m. \
             -4 / 3 °C, vent 25 km/h, +12 cm attendus."
        );
    }

    #[test]
    fn detail_says_when_there_is_no_snow_or_no_forecast() {
        let stations = three_stations();
        let gourette = stations[1];
        let bare = day(Some(0.4), Some(0.49), Some(1));
        let unknown = day(None, None, None);
        let ground_only = day(Some(30.0), None, Some(1));

        assert_eq!(
            detail(FRESH, gourette, &bare),
            "Aucune chute de neige attendue sur les stations suivies."
        );
        assert_eq!(
            detail(GROUND, gourette, &bare),
            "Pas de neige au sol sur les stations suivies."
        );
        assert_eq!(
            detail(FRESH, gourette, &unknown),
            "Neige fraîche : prévision indisponible ce jour-là."
        );
        assert_eq!(
            detail(GROUND, gourette, &unknown),
            "Neige au sol : prévision indisponible ce jour-là."
        );
        assert_eq!(
            detail(GROUND, gourette, &ground_only),
            "Le plus de neige au sol à Gourette, vers 1\u{202f}800 m. \
             -4 / 3 °C, vent 25 km/h, – cm attendus.",
            "a missing snowfall keeps its dash without the sign"
        );
    }

    #[test]
    fn single_station_is_counted_without_a_plural() {
        let stations = three_stations();
        let bulletins = bulletins_of(&stations[..1], &["2026-12-19"], &[day(None, None, None)]);

        let view = figures(&bulletins, GROUND, 0);

        assert_eq!(view.count, "1 station, triée par neige au sol, samedi");
    }

    #[test]
    fn selectors_link_to_every_measure_and_day_and_mark_the_current_ones() {
        let bulletins = three_bulletins();

        let view = figures(&bulletins, GROUND, 2);

        let measures: Vec<(&str, &str, bool)> = view
            .measures
            .iter()
            .map(|link| (link.label, link.href.as_str(), link.current))
            .collect();
        assert_eq!(
            measures,
            [
                ("Neige fraîche", "/pays/fr/fraiche/2", false),
                ("Neige au sol", "/pays/fr/sol/2", true),
            ],
            "the other measure keeps the day"
        );
        let days: Vec<(&str, &str, bool)> = view
            .days
            .iter()
            .map(|link| (link.day.as_str(), link.href.as_str(), link.current))
            .collect();
        assert_eq!(
            days,
            [
                ("mar. 15", "/pays/fr/sol", false),
                ("mer. 16", "/pays/fr/sol/1", false),
                ("jeu. 17", "/pays/fr/sol/2", true),
                ("ven. 18", "/pays/fr/sol/3", false),
                ("sam. 19", "/pays/fr/sol/4", false),
                ("dim. 20", "/pays/fr/sol/5", false),
                ("lun. 21", "/pays/fr/sol/6", false),
            ]
        );
        assert_eq!(view.day.split(' ').next(), Some("Jeudi"));
    }

    #[test]
    fn day_links_show_the_leading_value_of_their_own_day() {
        let stations = three_stations();
        let bulletins = Reponse {
            dates: vec!["2026-12-17".to_owned(), "2026-12-18".to_owned()],
            stations: bulletins_of(
                &stations,
                &["2026-12-17"],
                &[
                    day(Some(10.0), Some(1.0), None),
                    day(Some(20.0), Some(8.0), None),
                    day(Some(30.0), None, None),
                ],
            )
            .stations
            .into_iter()
            .zip([Some(30.2), None, Some(2.0)])
            .map(|(mut bulletin, fresh)| {
                bulletin.jours.push(day(Some(50.0), fresh, None));
                bulletin
            })
            .collect(),
        };

        let view = figures(&bulletins, FRESH, 0);

        let values: Vec<&str> = view.days.iter().map(|link| link.value.as_str()).collect();
        assert_eq!(values, ["+8 cm", "+30 cm"]);
    }

    #[test]
    fn day_that_the_bulletins_do_not_hold_is_no_page() {
        let bulletins = three_bulletins();
        assert_eq!(bulletins.dates.len(), 7);
        let short = one_day(&[
            day(None, None, None),
            day(None, None, None),
            day(None, None, None),
        ]);

        assert!(Figures::new("fr", &short, choice(FRESH, 1)).is_none());
        assert!(
            CountryPage::new(&STATIONS, "fr", "", choice(GROUND, 6), Some(&short)).is_none(),
            "the page of a day without a forecast is not found"
        );
        assert!(CountryPage::new(&STATIONS, "fr", "", choice(GROUND, 6), None).is_some());
    }

    #[test]
    fn page_names_its_country_whatever_the_case_of_its_code() {
        for code in ["es", "ES", "Es"] {
            let page = CountryPage::new(
                &STATIONS,
                code,
                "https://ubac.example",
                Choice::default(),
                None,
            )
            .expect("should find the country");

            assert_eq!(page.country, "Espagne");
            assert_eq!(page.url, "https://ubac.example/pays/es");
            let current: Vec<&str> = page
                .countries
                .iter()
                .filter(|link| link.current)
                .map(|link| link.href.as_str())
                .collect();
            assert_eq!(current, ["/pays/es"]);
            assert!(
                page.countries.len() >= 2,
                "the selector lists every country"
            );
        }
        assert!(CountryPage::new(&STATIONS, "zz", "", Choice::default(), None).is_none());
    }
}
