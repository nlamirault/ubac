// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The home page: the bulletin of the day over every station, and one card per country.
use super::frame::{Frame, localized};
use super::milliers;
use crate::forecast::{Bulletin, Reponse, bulletin_altitude};
use crate::format::{
    MISSING, highest, highest_first, leads, long_day, number, signed, sky, temperatures,
};
use crate::i18n::{Lang, Messages, fill, messages, plural};
use askama::Template;
use ubac_core::stations::{Station, country_name};

/// The most stations the scrolling ribbon names: the first of its order. The ribbon scrolls its
/// whole width in a fixed time (`.defile` of `web/style.css`, 40 s), so its speed grows with its
/// length: with a dozen stations each one stays readable, with every station of a country none
/// is. The policy of the site forbids a `style` attribute, so the page cannot set the time.
pub(super) const RIBBON_STATIONS: usize = 12;

/// A station of the scrolling ribbon, with its value.
#[derive(Debug, PartialEq)]
pub(super) struct Tag<'a> {
    pub(super) name: &'a str,
    pub(super) value: String,
}

/// A country card: its name, its address and what it says about its stations.
#[derive(Debug, PartialEq)]
pub(super) struct CountryCard<'a> {
    href: String,
    name: &'a str,
    text: String,
}

/// The sentence under the figure of the day and the address of the station it names.
#[derive(Debug, PartialEq)]
struct Detail {
    sentence: String,
    href: String,
}

/// The texts of the home page, placed by `web/index.html`.
#[derive(Debug, Template)]
#[template(path = "index.html")]
pub(super) struct HomePage<'a> {
    /// The texts of the language of the page.
    t: &'static Messages,
    frame: Frame,
    /// Language of the figures and of the sentences.
    lang: Lang,
    /// Highest snow on the ground today, with its unit.
    highest_ground: String,
    station_count: String,
    country_count: String,
    /// The day and its sky, such as `Mardi · Nuages`. `None` when there is no forecast: the page
    /// says so in its place.
    day: Option<String>,
    /// Name of the measure of the figure: fresh snow if some falls somewhere, else snow on the
    /// ground.
    measure: &'static str,
    figure: String,
    temperatures: String,
    detail: Option<Detail>,
    /// Snow on the ground today of the [`RIBBON_STATIONS`] stations that have the most, from
    /// the highest to the lowest.
    ribbon: Vec<Tag<'a>>,
    countries: Vec<CountryCard<'a>>,
}

/// Codes of the countries of `stations`, each once, in the order of the file.
pub(super) fn country_codes(stations: &[Station]) -> Vec<&str> {
    let mut codes: Vec<&str> = Vec::new();
    for station in stations {
        if !codes.contains(&station.pays.as_str()) {
            codes.push(&station.pays);
        }
    }
    codes
}

/// The station that leads today for the measure `of`: the first of the highest values.
fn leader<'a, 'b>(
    stations: &'a [Bulletin<'b>],
    of: impl Fn(&Bulletin<'b>) -> Option<f64>,
) -> Option<&'a Bulletin<'b>> {
    stations.iter().reduce(|leader, candidate| {
        if leads(of(candidate), of(leader)) {
            candidate
        } else {
            leader
        }
    })
}

impl<'a> HomePage<'a> {
    /// The home page for the countries of `stations`, with the figures of `bulletins` when
    /// Open-Meteo answered.
    pub(super) fn new(
        lang: Lang,
        origin: &str,
        stations: &'a [Station],
        bulletins: Option<&Reponse<'a>>,
    ) -> Self {
        let t = messages(lang);
        let today = bulletins.filter(|bulletins| {
            !bulletins.dates.is_empty() && bulletins.stations.iter().all(|s| !s.jours.is_empty())
        });
        let mut page = Self {
            t,
            frame: Frame::new(lang, origin, "/", "/"),
            lang,
            highest_ground: MISSING.to_owned(),
            station_count: MISSING.to_owned(),
            country_count: MISSING.to_owned(),
            day: None,
            measure: t.snow_on_ground,
            figure: MISSING.to_owned(),
            temperatures: MISSING.to_owned(),
            detail: None,
            ribbon: Vec::new(),
            countries: country_codes(stations)
                .into_iter()
                .map(|code| CountryCard {
                    href: localized(lang, &format!("/country/{}", code.to_ascii_lowercase())),
                    name: country_name(lang, code),
                    text: country_text(lang, code, today),
                })
                .collect(),
        };
        if let Some(bulletins) = today {
            page.fill(bulletins);
        }
        page
    }

    /// Writes the figures of today. Every station of `bulletins` has a first day.
    fn fill(&mut self, bulletins: &Reponse<'a>) {
        let (lang, t) = (self.lang, self.t);
        let stations = &bulletins.stations;
        let ground = |station: &Bulletin<'_>| station.jours[0].neige_cm;
        let fresh = |station: &Bulletin<'_>| station.jours[0].fraiche_cm;
        // The figure of the day: fresh snow if some falls somewhere, else snow on the ground.
        let snowing = leader(stations, fresh).filter(|station| fresh(station) >= Some(0.5));
        let Some(station) = snowing.or_else(|| leader(stations, ground)) else {
            return;
        };
        let day = &station.jours[0];
        let place = fill(
            t.home_place,
            &[
                ("name", &station.station.nom),
                ("country", country_name(lang, &station.station.pays)),
                (
                    "altitude",
                    &milliers(lang, bulletin_altitude(station.station)),
                ),
            ],
        );
        let sentence = if snowing.is_some() {
            self.measure = t.fresh_snow;
            self.figure = signed(lang, "+", day.fraiche_cm);
            fill(t.home_fresh_expected, &[("place", &place)])
        } else {
            self.figure = number(lang, day.neige_cm);
            match day.neige_cm {
                // No figure at all for today: the sentence says so instead of naming a station.
                None => t.home_no_forecast_today.to_owned(),
                Some(_) => fill(t.home_deepest, &[("place", &place)]),
            }
        };
        self.detail = Some(Detail {
            sentence,
            href: localized(lang, &format!("/resort/{}", station.station.slug)),
        });
        self.day = Some(format!(
            "{} · {}",
            long_day(lang, &bulletins.dates[0]),
            sky(lang, day.code)
        ));
        self.temperatures = temperatures(lang, day.temp_min, day.temp_max);
        self.highest_ground = format!("{} cm", number(lang, highest(stations.iter().map(ground))));
        self.station_count = stations.len().to_string();
        let countries: Vec<&str> = stations.iter().map(|s| s.station.pays.as_str()).collect();
        self.country_count = countries
            .iter()
            .enumerate()
            .filter(|(position, code)| !countries[..*position].contains(code))
            .count()
            .to_string();
        let mut sorted: Vec<&Bulletin<'a>> = stations.iter().collect();
        sorted.sort_by(|a, b| highest_first(ground(a), ground(b)));
        self.ribbon = sorted
            .into_iter()
            .take(RIBBON_STATIONS)
            .map(|station| Tag {
                name: &station.station.nom,
                value: format!("{} cm", number(lang, ground(station))),
            })
            .collect();
    }
}

/// What the card of the country `code` says: its number of stations and their highest snow on
/// the ground today. Without a forecast for one of its stations, the text of before.
fn country_text(lang: Lang, code: &str, bulletins: Option<&Reponse<'_>>) -> String {
    let t = messages(lang);
    let stations: Vec<&Bulletin<'_>> = bulletins
        .map(|bulletins| {
            bulletins
                .stations
                .iter()
                .filter(|station| station.station.pays == code)
                .collect()
        })
        .unwrap_or_default();
    if stations.is_empty() {
        return t.country_without_forecast.to_owned();
    }
    let count = stations.len();
    let resorts = fill(
        plural(lang, count, t.card_resorts_one, t.card_resorts_other),
        &[("count", &count.to_string())],
    );
    match highest(stations.iter().map(|station| station.jours[0].neige_cm)) {
        Some(highest) => fill(
            t.card_with_depth,
            &[
                ("resorts", &resorts),
                ("depth", &number(lang, Some(highest))),
            ],
        ),
        None => resorts,
    }
}

#[cfg(test)]
mod tests {
    use super::{CountryCard, Detail, HomePage, Tag, country_codes};
    use crate::forecast::tests_support::{bulletins_of, day, three_bulletins, three_stations};
    use crate::i18n::Lang;
    use ubac_core::stations::{STATIONS, lire_stations};

    /// The three stations of the recorded answers, as an owned list.
    fn stations() -> Vec<ubac_core::stations::Station> {
        let text = serde_json::to_string(&three_stations()).expect("should serialize");
        lire_stations(&text).expect("should read the stations")
    }

    #[test]
    fn recorded_day_without_snowfall_shows_the_deepest_snow_on_the_ground() {
        let bulletins = three_bulletins();

        let page = HomePage::new(Lang::Fr, "", &STATIONS, Some(&bulletins));

        assert_eq!(page.day.as_deref(), Some("Mardi · Nuages"));
        assert_eq!(page.measure, "Neige au sol");
        assert_eq!(page.figure, "58");
        assert_eq!(page.temperatures, "1 / 10 °C");
        assert_eq!(
            page.detail,
            Some(Detail {
                sentence: "Aucune chute de neige attendue. Le plus de neige au sol : \
                           Baqueira Beret (Espagne), vers 2\u{202f}600 m."
                    .to_owned(),
                href: "/fr/resort/baqueira-beret".to_owned(),
            })
        );
        assert_eq!(page.highest_ground, "58 cm");
        assert_eq!(page.station_count, "3");
        assert_eq!(page.country_count, "2");
    }

    #[test]
    fn ribbon_lists_snow_on_the_ground_from_the_highest_to_the_lowest() {
        let bulletins = three_bulletins();

        let page = HomePage::new(Lang::Fr, "", &STATIONS, Some(&bulletins));

        let ribbon: Vec<(&str, &str)> = page
            .ribbon
            .iter()
            .map(|tag| (tag.name, tag.value.as_str()))
            .collect();
        assert_eq!(
            ribbon,
            [
                ("Baqueira Beret", "58 cm"),
                ("Gourette", "20 cm"),
                ("La Pierre Saint-Martin", "3 cm"),
            ]
        );
    }

    #[test]
    fn fresh_snow_somewhere_takes_the_figure_of_the_day() {
        let stations = three_stations();
        let bulletins = bulletins_of(
            &stations,
            &["2026-12-17"],
            &[
                day(Some(80.0), Some(0.4), Some(1)),
                day(Some(20.0), Some(12.4), Some(73)),
                day(Some(95.0), Some(12.4), Some(3)),
            ],
        );

        let page = HomePage::new(Lang::Fr, "", &STATIONS, Some(&bulletins));

        assert_eq!(page.day.as_deref(), Some("Jeudi · Neige"));
        assert_eq!(page.measure, "Neige fraîche");
        assert_eq!(page.figure, "+12");
        assert_eq!(
            page.detail.as_ref().map(|detail| detail.sentence.as_str()),
            Some("Neige fraîche attendue à Gourette (France), vers 2\u{202f}455 m."),
            "the first of two equal snowfalls keeps the lead"
        );
        assert_eq!(page.highest_ground, "95 cm");
    }

    #[test]
    fn snowfall_under_half_a_centimetre_is_no_snowfall() {
        let stations = three_stations();
        let bulletins = bulletins_of(
            &stations,
            &["2026-12-17"],
            &[
                day(Some(80.0), Some(0.49), Some(1)),
                day(Some(80.0), None, Some(2)),
                day(None, Some(0.0), None),
            ],
        );

        let page = HomePage::new(Lang::Fr, "", &STATIONS, Some(&bulletins));

        assert_eq!(page.measure, "Neige au sol");
        assert_eq!(page.figure, "80");
        assert_eq!(
            page.detail.as_ref().map(|detail| detail.href.as_str()),
            Some("/fr/resort/la-pierre-saint-martin"),
            "the first of two equal depths keeps the lead"
        );
    }

    #[test]
    fn day_without_any_figure_says_so_and_shows_dashes() {
        let stations = three_stations();
        let bulletins = bulletins_of(
            &stations,
            &["2026-12-17"],
            &[
                day(None, None, None),
                day(None, None, None),
                day(None, None, None),
            ],
        );

        let page = HomePage::new(Lang::Fr, "", &STATIONS, Some(&bulletins));

        assert_eq!(page.day.as_deref(), Some("Jeudi · –"));
        assert_eq!(page.figure, "–");
        assert_eq!(page.temperatures, "-4 / 3 °C", "the temperatures are known");
        assert_eq!(page.highest_ground, "– cm");
        assert_eq!(
            page.detail.as_ref().map(|detail| detail.sentence.as_str()),
            Some("Prévision de neige indisponible aujourd’hui.")
        );
        assert!(page.ribbon.iter().all(|tag| tag.value == "– cm"));
        assert_eq!(
            page.countries[0].text, "2 stations",
            "no highest depth to name"
        );
    }

    #[test]
    fn country_cards_count_their_stations_and_name_their_deepest_snow() {
        let owned = stations();
        let bulletins = three_bulletins();

        let page = HomePage::new(Lang::Fr, "", &owned, Some(&bulletins));

        assert_eq!(
            page.countries,
            [
                CountryCard {
                    href: "/fr/country/fr".to_owned(),
                    name: "France",
                    text: "2 stations · jusqu’à 20 cm au sol".to_owned(),
                },
                CountryCard {
                    href: "/fr/country/es".to_owned(),
                    name: "Espagne",
                    text: "1 station · jusqu’à 58 cm au sol".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn page_without_a_forecast_keeps_its_frame_and_its_dashes() {
        let page = HomePage::new(Lang::Fr, "", &STATIONS, None);

        assert_eq!(page.day, None);
        assert_eq!(page.detail, None);
        assert_eq!(page.measure, "Neige au sol");
        for text in [
            &page.highest_ground,
            &page.station_count,
            &page.country_count,
            &page.figure,
            &page.temperatures,
        ] {
            assert_eq!(text, "–");
        }
        assert_eq!(page.ribbon, Vec::<Tag<'_>>::new());
        assert!(!page.countries.is_empty());
        for card in &page.countries {
            assert_eq!(card.text, "Stations des Pyrénées", "{}", card.name);
        }
    }

    #[test]
    fn country_codes_follow_the_file_without_a_double() {
        let stations = lire_stations(
            r#"[
                {"slug": "a", "nom": "A", "pays": "AD", "lat": 42.5, "lon": 1.7, "alt": 2100},
                {"slug": "b", "nom": "B", "pays": "CH", "lat": 46.1, "lon": 7.2, "alt": 2200},
                {"slug": "c", "nom": "C", "pays": "AD", "lat": 42.6, "lon": 1.5, "alt": 1900}
            ]"#,
        )
        .expect("should read the stations");

        assert_eq!(country_codes(&stations), ["AD", "CH"]);
    }
}
