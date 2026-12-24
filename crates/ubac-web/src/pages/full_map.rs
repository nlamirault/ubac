// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The map of every station, whatever its country: one measure on one day, with the list of the
//! stations the script of the page builds the markers from.
use super::country::{Card, Choice, Measure};
use super::frame::{Frame, MAP_PATH, localized};
use crate::forecast::{Bulletin, Jour, Reponse};
use crate::format::{highest_first, leads, rounded, short_day, sky_icon, weekday};
use crate::i18n::{Lang, Messages, fill, messages, plural};
use askama::Template;
use ubac_core::stations::Station;

/// The amounts, in centimetres, from which a marker takes the next colour of the scale, for
/// each measure: a day of fresh snow counts in tens of centimetres, the snow on the ground in
/// metres. `DESIGN.md` holds the same figures.
const FRESH_STEPS: [i64; 3] = [1, 10, 30];
const GROUND_STEPS: [i64; 3] = [1, 50, 100];

/// The steps of the colour scale of `measure`.
const fn steps(measure: Measure) -> [i64; 3] {
    match measure {
        Measure::Fresh => FRESH_STEPS,
        Measure::Ground => GROUND_STEPS,
    }
}

/// Level of `amount` on the colour scale of `measure`, from 0 (no snow, or no figure) to 3.
fn level(measure: Measure, amount: Option<i64>) -> usize {
    amount.map_or(0, |amount| {
        steps(measure)
            .into_iter()
            .filter(|step| amount >= *step)
            .count()
    })
}

/// A level of the colour scale and the amounts it stands for, for the legend of the map.
#[derive(Debug, PartialEq)]
struct Step {
    level: usize,
    label: String,
}

/// The legend of the colour scale of `measure`, from no snow to the most.
fn scale(lang: Lang, measure: Measure) -> Vec<Step> {
    let t = messages(lang);
    let [low, medium, high] = steps(measure);
    let range = |from: i64, below: i64| {
        fill(
            t.scale_range,
            &[
                ("min", &from.to_string()),
                ("max", &(below - 1).to_string()),
            ],
        )
    };
    [
        t.scale_zero.to_owned(),
        range(low, medium),
        range(medium, high),
        fill(t.scale_from, &[("min", &high.to_string())]),
    ]
    .into_iter()
    .enumerate()
    .map(|(level, label)| Step { level, label })
    .collect()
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

/// The link to a day: its short name and the leading value of the measure on that day.
#[derive(Debug, PartialEq)]
struct DayLink {
    href: String,
    day: String,
    value: String,
    current: bool,
}

/// A link of the measure toggle, with the icon of its measure.
#[derive(Debug, PartialEq)]
struct MeasureLink {
    href: String,
    label: &'static str,
    icon: &'static str,
    current: bool,
}

/// A station of the list: its card, as on a country page, and what the script needs to draw
/// its marker.
#[derive(Debug, PartialEq)]
struct Pin<'a> {
    card: Card<'a>,
    /// The chosen measure as the whole number the card shows, `None` when it is missing. The
    /// script compares the stations of a group with it; it never writes it.
    amount: Option<i64>,
    /// Level of the amount on the colour scale: the class `niveau-<level>` of the marker.
    level: usize,
    sky_icon: Option<&'static str>,
    /// Icon of the other measure, the one under the name.
    other_icon: &'static str,
}

impl<'a> Pin<'a> {
    fn new(lang: Lang, station: &'a Station, day: &Jour, measure: Measure) -> Self {
        let amount = measure.of(day).map(rounded);
        let other = match measure {
            Measure::Fresh => Measure::Ground,
            Measure::Ground => Measure::Fresh,
        };
        Self {
            card: Card::new(lang, station, day, measure),
            amount,
            level: level(measure, amount),
            sky_icon: sky_icon(day.code),
            other_icon: other.icon(),
        }
    }
}

/// The measures and the days of the map, when Open-Meteo answered.
#[derive(Debug)]
struct Views {
    /// Which measure and day the markers show, such as `Neige fraîche de chaque station, mardi.`
    note: String,
    measures: Vec<MeasureLink>,
    days: Vec<DayLink>,
}

/// The texts of the map page, placed by `web/map.html`.
#[derive(Debug, Template)]
#[template(path = "map.html")]
pub(super) struct MapPage<'a> {
    /// The texts of the language of the page.
    t: &'static Messages,
    /// The frame names the canonical URL, the same for every measure and day.
    frame: Frame,
    /// The texts the script of the page writes, as a JSON object.
    script_messages: String,
    measure: &'static str,
    measure_icon: &'static str,
    /// `None` when there is no forecast: the page says so, and its stations keep their dashes.
    views: Option<Views>,
    /// Number of stations, and how they are sorted when they have a forecast.
    count: String,
    scale: Vec<Step>,
    pins: Vec<Pin<'a>>,
}

/// A day without any figure: what a station shows when there is no forecast.
const NO_FORECAST: Jour = Jour {
    neige_cm: None,
    fraiche_cm: None,
    vent_kmh: None,
    temp_min: None,
    temp_max: None,
    code: None,
};

impl<'a> MapPage<'a> {
    /// The map of `stations` for `choice`. Without `bulletins` (Open-Meteo did not answer) the
    /// page still lists every station, in the order of the file, with a dash for each figure.
    /// `None` for a day that `bulletins` does not hold.
    pub(super) fn new(
        lang: Lang,
        stations: &'a [Station],
        origin: &str,
        choice: Choice,
        bulletins: Option<&Reponse<'a>>,
    ) -> Option<Self> {
        let t = messages(lang);
        let measure = choice.measure;
        let (views, count, pins) = match bulletins {
            Some(bulletins) => Self::forecast(lang, bulletins, choice)?,
            None => (
                None,
                fill(
                    plural(
                        lang,
                        stations.len(),
                        t.card_resorts_one,
                        t.card_resorts_other,
                    ),
                    &[("count", &stations.len().to_string())],
                ),
                stations
                    .iter()
                    .map(|station| Pin::new(lang, station, &NO_FORECAST, measure))
                    .collect(),
            ),
        };
        Some(Self {
            t,
            frame: Frame::new(lang, origin, MAP_PATH, &choice.under(MAP_PATH)),
            script_messages: serde_json::json!({
                "map_unsupported": t.map_unsupported,
                "terrain_credit": t.terrain_credit,
                "basemap_winter": t.basemap_winter,
                "basemap_default": t.basemap_default,
                "basemap_failed": t.basemap_failed,
                "map_fullscreen": t.map_fullscreen,
                "map_fullscreen_exit": t.map_fullscreen_exit,
                "map_two_fingers": t.map_two_fingers,
                "map_ctrl_scroll": t.map_ctrl_scroll,
                "map_cmd_scroll": t.map_cmd_scroll,
                "map_marker_label": t.map_marker_label,
                "map_cluster_label": t.map_cluster_label,
                "near_me_failed": t.near_me_failed,
                "your_position": t.your_position,
                "view_3d": t.view_3d,
                "view_flat": t.view_flat,
            })
            .to_string(),
            measure: measure.name(t),
            measure_icon: measure.icon(),
            views,
            count,
            scale: scale(lang, measure),
            pins,
        })
    }

    /// The views, the count and the stations of `choice`, sorted by its measure. `None` when
    /// `bulletins` does not hold the day of the choice.
    fn forecast(
        lang: Lang,
        bulletins: &Reponse<'a>,
        choice: Choice,
    ) -> Option<(Option<Views>, String, Vec<Pin<'a>>)> {
        let t = messages(lang);
        let Choice { measure, day } = choice;
        let date = bulletins.dates.get(day)?;
        let stations = &bulletins.stations;
        if stations
            .iter()
            .any(|station| station.jours.len() != bulletins.dates.len())
        {
            return None;
        }
        let on = |station: &Bulletin<'_>| measure.of(&station.jours[day]);
        let ground = |station: &Bulletin<'_>| station.jours[day].neige_cm;
        // On a tie (often: no snowfall expected), snow on the ground decides.
        let mut listed: Vec<&Bulletin<'a>> = stations.iter().collect();
        listed.sort_by(|a, b| {
            highest_first(on(a), on(b)).then_with(|| highest_first(ground(a), ground(b)))
        });
        let named = [("measure", measure.name(t)), ("day", weekday(lang, date))];
        let sorted_by = fill(
            t.sorted_by,
            &[
                ("measure", &measure.name(t).to_lowercase()),
                ("day", weekday(lang, date)),
            ],
        );
        let views = Views {
            note: fill(t.full_map_note, &named),
            measures: Measure::ALL
                .into_iter()
                .map(|other| MeasureLink {
                    href: localized(
                        lang,
                        &Choice {
                            measure: other,
                            day,
                        }
                        .under(MAP_PATH),
                    ),
                    label: other.name(t),
                    icon: other.icon(),
                    current: other == measure,
                })
                .collect(),
            days: bulletins
                .dates
                .iter()
                .enumerate()
                .filter_map(|(other, date)| {
                    let value =
                        measure.value(lang, &leader(stations, other, measure)?.jours[other]);
                    Some(DayLink {
                        href: localized(
                            lang,
                            &Choice {
                                measure,
                                day: other,
                            }
                            .under(MAP_PATH),
                        ),
                        day: short_day(lang, date),
                        value,
                        current: other == day,
                    })
                })
                .collect(),
        };
        let count = fill(
            plural(lang, listed.len(), t.count_one, t.count_other),
            &[("count", &listed.len().to_string()), ("sorted", &sorted_by)],
        );
        let pins = listed
            .into_iter()
            .map(|station| Pin::new(lang, station.station, &station.jours[day], measure))
            .collect();
        Some((Some(views), count, pins))
    }
}

#[cfg(test)]
mod tests {
    use super::{MapPage, level, scale};
    use crate::forecast::Reponse;
    use crate::forecast::tests_support::{bulletins_of, day, three_bulletins, three_stations};
    use crate::i18n::Lang;
    use crate::pages::country::{Choice, Measure};
    use askama::Template as _;
    use ubac_core::stations::STATIONS;

    fn choice(measure: Measure, day: usize) -> Choice {
        Choice { measure, day }
    }

    #[test]
    fn each_view_of_the_map_has_one_address() {
        for (measure, day, path) in [
            (Measure::Fresh, 0, "/map"),
            (Measure::Ground, 0, "/map/ground"),
            (Measure::Fresh, 2, "/map/fresh/2"),
            (Measure::Ground, 6, "/map/ground/6"),
        ] {
            assert_eq!(choice(measure, day).under("/map"), path);
        }
    }

    #[test]
    fn level_follows_the_steps_of_each_measure_and_a_missing_value_is_the_lowest() {
        for (measure, amount, expected) in [
            (Measure::Fresh, None, 0),
            (Measure::Fresh, Some(0), 0),
            (Measure::Fresh, Some(1), 1),
            (Measure::Fresh, Some(9), 1),
            (Measure::Fresh, Some(10), 2),
            (Measure::Fresh, Some(29), 2),
            (Measure::Fresh, Some(30), 3),
            (Measure::Ground, None, 0),
            (Measure::Ground, Some(0), 0),
            (Measure::Ground, Some(49), 1),
            (Measure::Ground, Some(50), 2),
            (Measure::Ground, Some(99), 2),
            (Measure::Ground, Some(100), 3),
            (Measure::Ground, Some(340), 3),
        ] {
            assert_eq!(level(measure, amount), expected, "{measure:?} {amount:?}");
        }
    }

    #[test]
    fn legend_names_the_amounts_of_each_level() {
        let labels = |measure| -> Vec<String> {
            scale(Lang::Fr, measure)
                .into_iter()
                .map(|step| format!("{} {}", step.level, step.label))
                .collect()
        };

        assert_eq!(
            labels(Measure::Fresh),
            [
                "0 0 cm ou sans chiffre",
                "1 1 à 9 cm",
                "2 10 à 29 cm",
                "3 30 cm et plus"
            ]
        );
        assert_eq!(
            labels(Measure::Ground),
            [
                "0 0 cm ou sans chiffre",
                "1 1 à 49 cm",
                "2 50 à 99 cm",
                "3 100 cm et plus"
            ]
        );
    }

    #[test]
    fn stations_of_every_country_are_sorted_by_the_measure_with_their_amount_and_level() {
        let stations = three_stations();
        let bulletins = bulletins_of(
            &stations,
            &["2026-12-17"],
            &[
                day(None, Some(3.4), Some(71)),
                day(Some(40.0), None, Some(3)),
                day(Some(120.0), Some(31.6), Some(73)),
            ],
        );

        let fresh = MapPage::new(Lang::Fr, &STATIONS, "", Choice::default(), Some(&bulletins))
            .expect("should hold the day");
        let ground = MapPage::new(
            Lang::Fr,
            &STATIONS,
            "",
            choice(Measure::Ground, 0),
            Some(&bulletins),
        )
        .expect("should hold the day");

        let pins = |page: &MapPage<'_>| -> Vec<(String, Option<i64>, usize)> {
            page.pins
                .iter()
                .map(|pin| {
                    (
                        format!("{} {}", pin.card.name, pin.card.marker),
                        pin.amount,
                        pin.level,
                    )
                })
                .collect()
        };
        assert_eq!(
            pins(&fresh),
            [
                ("Baqueira Beret +32 cm".to_owned(), Some(32), 3),
                ("La Pierre Saint-Martin +3 cm".to_owned(), Some(3), 1),
                ("Gourette – cm".to_owned(), None, 0),
            ]
        );
        assert_eq!(
            pins(&ground),
            [
                ("Baqueira Beret 120 cm".to_owned(), Some(120), 3),
                ("Gourette 40 cm".to_owned(), Some(40), 1),
                ("La Pierre Saint-Martin – cm".to_owned(), None, 0),
            ]
        );
        assert_eq!(
            fresh.pins[0].card.overline, "Espagne · vers 2\u{202f}600 m",
            "a card names its country"
        );
        assert_eq!(fresh.count, "3 stations, triées par neige fraîche, jeudi");
        assert_eq!(fresh.pins[0].sky_icon, Some("neige"));
        assert_eq!(
            (fresh.pins[0].other_icon, ground.pins[0].other_icon),
            ("sol", "flocon")
        );
    }

    #[test]
    fn selectors_link_to_every_view_of_the_map_and_mark_the_current_ones() {
        let bulletins = three_bulletins();

        let page = MapPage::new(
            Lang::En,
            &STATIONS,
            "https://ubac.example",
            choice(Measure::Ground, 2),
            Some(&bulletins),
        )
        .expect("should hold the day");
        let views = page.views.as_ref().expect("should have a forecast");

        let measures: Vec<(&str, &str, &str, bool)> = views
            .measures
            .iter()
            .map(|link| (link.label, link.icon, link.href.as_str(), link.current))
            .collect();
        assert_eq!(
            measures,
            [
                ("Fresh snow", "flocon", "/en/map/fresh/2", false),
                ("Snow depth", "sol", "/en/map/ground/2", true),
            ]
        );
        let days: Vec<(&str, bool)> = views
            .days
            .iter()
            .map(|link| (link.href.as_str(), link.current))
            .collect();
        assert_eq!(
            days,
            [
                ("/en/map/ground", false),
                ("/en/map/ground/1", false),
                ("/en/map/ground/2", true),
                ("/en/map/ground/3", false),
                ("/en/map/ground/4", false),
                ("/en/map/ground/5", false),
                ("/en/map/ground/6", false),
            ]
        );
        assert_eq!(views.note, "Snow depth of each resort, Thursday.");
        assert_eq!(page.frame.url, "https://ubac.example/en/map");
        assert_eq!(page.frame.switch[0].href, "/fr/map/ground/2");
    }

    // Each day tab shows the leading value of its own day, not the one of the day shown.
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

        let page = MapPage::new(
            Lang::Fr,
            &STATIONS,
            "",
            choice(Measure::Fresh, 0),
            Some(&bulletins),
        )
        .expect("should hold the day");

        let views = page.views.as_ref().expect("should have a forecast");
        let values: Vec<&str> = views.days.iter().map(|link| link.value.as_str()).collect();
        assert_eq!(values, ["+8 cm", "+30 cm"]);
    }

    #[test]
    fn map_without_a_forecast_still_lists_every_station_with_dashes() {
        let page = MapPage::new(Lang::Fr, &STATIONS, "", choice(Measure::Ground, 3), None)
            .expect("should write the page");

        assert!(page.views.is_none());
        assert_eq!(page.pins.len(), STATIONS.len());
        assert_eq!(page.count, format!("{} stations", STATIONS.len()));
        for (pin, station) in page.pins.iter().zip(STATIONS.iter()) {
            assert_eq!(pin.card.name, station.nom, "the order of the file");
            assert_eq!(pin.card.marker, "– cm");
            assert_eq!((pin.amount, pin.level, pin.sky_icon), (None, 0, None));
        }
        let html = page.render().expect("should write the page");
        assert!(html.contains("<p>Prévisions indisponibles</p>"));
        assert!(!html.contains("class=\"reglages\""));
        assert!(!html.contains("data-amount"));
    }

    #[test]
    fn day_that_the_bulletins_do_not_hold_is_no_page() {
        let stations = three_stations();
        let short = bulletins_of(
            &stations,
            &["2026-12-17"],
            &[
                day(None, None, None),
                day(None, None, None),
                day(None, None, None),
            ],
        );

        assert!(
            MapPage::new(
                Lang::Fr,
                &STATIONS,
                "",
                choice(Measure::Fresh, 1),
                Some(&short)
            )
            .is_none()
        );
        assert!(
            MapPage::new(
                Lang::Fr,
                &STATIONS,
                "",
                choice(Measure::Fresh, 0),
                Some(&short)
            )
            .is_some()
        );
    }

    // The script builds a marker from each item of the list, and the card of a marker is the
    // card of the list: everything a marker shows is in the page the server sends.
    #[test]
    fn page_holds_what_the_script_builds_the_markers_from() {
        let bulletins = three_bulletins();

        let html = MapPage::new(
            Lang::Fr,
            &STATIONS,
            "",
            choice(Measure::Ground, 0),
            Some(&bulletins),
        )
        .expect("should hold the day")
        .render()
        .expect("should write the page");

        for text in [
            "<li data-lat=\"42.699\" data-lon=\"0.935\" data-value=\"58 cm\" data-level=\"2\" \
             data-amount=\"58\"><a class=\"station\" href=\"/fr/resort/baqueira-beret\">",
            "<section id=\"map\" class=\"plein\" aria-label=\"Carte\" hidden>",
            "<div class=\"carte\" id=\"carte\" data-icon=\"sol\">Chargement de la carte…</div>",
            "<button class=\"bouton clair\" id=\"near\" type=\"button\" hidden>",
            "<button class=\"bouton clair\" id=\"view\" type=\"button\" aria-pressed=\"false\">",
            "<div class=\"apercu\" id=\"card\" role=\"dialog\" aria-labelledby=\"card-name\" \
             tabindex=\"-1\" hidden>",
            "<li><span class=\"point niveau-3\"></span>100 cm et plus</li>",
            "<script src=\"/map.js\"></script>",
        ] {
            assert!(html.contains(text), "the map page lacks: {text}");
        }
        assert_eq!(
            html.matches("<li data-lat=").count(),
            3,
            "one item per station"
        );
        for mark in ["{{", "}}", "{%", "%}"] {
            assert!(!html.contains(mark), "the page holds {mark}");
        }
    }
}
