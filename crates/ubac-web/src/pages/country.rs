// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The page of a country: its bulletin for one measure on one day, the stations sorted by that
//! measure and grouped by region, and the links to the other measures and days.
use super::frame::{Frame, MAP_PATH, localized};
use super::home::{RIBBON_STATIONS, Tag, country_codes};
use super::milliers;
use super::search::folded;
use crate::forecast::{Bulletin, FORECAST_DAYS, Jour, Reponse, bulletin_altitude};
use crate::format::{
    highest, highest_first, leads, long_day, number, short_day, signed, sky, temperatures, weekday,
};
use crate::i18n::{Lang, Messages, fill, messages, plural};
use askama::Template;
use std::collections::BTreeMap;
use ubac_core::stations::{Station, country_name, region_name};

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
    pub(super) const ALL: [Self; 2] = [Self::Fresh, Self::Ground];

    /// Name of the measure in the path of a country page, the same in every language.
    fn segment(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Ground => "ground",
        }
    }

    /// Name of the measure in the paths of before the languages, /pays/{code}/{measure}: they
    /// are only read to redirect to the paths of today.
    fn legacy_segment(self) -> &'static str {
        match self {
            Self::Fresh => "fraiche",
            Self::Ground => "sol",
        }
    }

    pub(super) fn name(self, t: &Messages) -> &'static str {
        match self {
            Self::Fresh => t.fresh_snow,
            Self::Ground => t.snow_on_ground,
        }
    }

    /// Name of the icon of the measure: the `<symbol>` of `web/icons.html` whose id is `i-` and
    /// this name.
    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Fresh => "flocon",
            Self::Ground => "sol",
        }
    }

    /// Sign written in front of a figure of the measure.
    fn sign(self) -> &'static str {
        match self {
            Self::Fresh => "+",
            Self::Ground => "",
        }
    }

    pub(super) fn of(self, day: &Jour) -> Option<f64> {
        match self {
            Self::Fresh => day.fraiche_cm,
            Self::Ground => day.neige_cm,
        }
    }

    /// The measure of `day` with its sign and its unit, such as `+12 cm`.
    pub(super) fn value(self, lang: Lang, day: &Jour) -> String {
        format!("{} cm", signed(lang, self.sign(), self.of(day)))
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

    /// Path of the view after the language, for the country `code`: /country/fr,
    /// /country/fr/ground or /country/fr/fresh/2. The choice is in the path, never in a query
    /// string: a cache that drops the query string cannot mix two views.
    pub(crate) fn suffix(self, code: &str) -> String {
        self.under(&format!("/country/{code}"))
    }

    /// Path of the view after the language, under the page at `base`: `/map` gives /map,
    /// /map/ground or /map/fresh/2. The country pages and the full map write a view the same
    /// way.
    pub(crate) fn under(self, base: &str) -> String {
        let (measure, day) = self.segments();
        let mut path = base.to_owned();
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

    /// Address of the page of the country `code` for this choice in `lang`, such as
    /// /en/country/fr/ground.
    pub(crate) fn path(self, lang: Lang, code: &str) -> String {
        localized(lang, &self.suffix(code))
    }

    /// Reads the choice from the segments that follow the country in a path. `None` for an
    /// unknown measure and for a day that is not a plain number under [`FORECAST_DAYS`]. The
    /// choice comes with `true` when the segments are the ones [`Choice::suffix`] writes, and
    /// `false` for another writing of the same view, such as `fresh` alone or a day `0`.
    pub(crate) fn parse(measure: Option<&str>, day: Option<&str>) -> Option<(Self, bool)> {
        let chosen = match measure {
            Some(segment) => Measure::ALL.into_iter().find(|m| m.segment() == segment)?,
            None => Measure::default(),
        };
        let number = Self::day_number(day)?;
        let choice = Self {
            measure: chosen,
            day: number,
        };
        let direct = choice.segments() == (measure, day.map(|_| number));
        Some((choice, direct))
    }

    /// Reads the choice from the segments of a path of before the languages, where the measures
    /// had French names: /pays/fr/sol/2. `None` as [`Choice::parse`].
    pub(crate) fn parse_legacy(measure: Option<&str>, day: Option<&str>) -> Option<Self> {
        let chosen = match measure {
            Some(segment) => Measure::ALL
                .into_iter()
                .find(|m| m.legacy_segment() == segment)?,
            None => Measure::default(),
        };
        Some(Self {
            measure: chosen,
            day: Self::day_number(day)?,
        })
    }

    /// The day a path names, today when it names none. `None` for a text that is not a plain
    /// number under [`FORECAST_DAYS`].
    fn day_number(day: Option<&str>) -> Option<usize> {
        match day {
            Some(text) => {
                let number: usize = text.parse().ok()?;
                (number < FORECAST_DAYS && number.to_string() == text).then_some(number)
            }
            None => Some(0),
        }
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
pub(super) struct DayLink {
    pub(super) href: String,
    pub(super) day: String,
    pub(super) value: String,
    pub(super) current: bool,
}

/// The card of a station in the list, and what the script needs to put it on the map.
#[derive(Debug, PartialEq)]
pub(super) struct Card<'a> {
    pub(super) href: String,
    pub(super) lat: f64,
    pub(super) lon: f64,
    pub(super) name: &'a str,
    /// The chosen measure, with its sign: the large figure of the card.
    pub(super) figure: String,
    pub(super) unit: &'static str,
    /// The chosen measure with its sign and its unit: the text of the marker on the map.
    pub(super) marker: String,
    pub(super) sky: &'static str,
    /// Country and altitude, above the name.
    pub(super) overline: String,
    pub(super) other_name: &'static str,
    pub(super) other: String,
    pub(super) temperatures: String,
    pub(super) wind: String,
}

/// The stations of one region of a country page, under the name of the region.
#[derive(Debug, PartialEq)]
pub(super) struct Group<'a> {
    /// Identifier of the group in the page, a link target: `region-ch-vs`, or `region-other`
    /// for the stations without a region.
    pub(super) anchor: String,
    /// Name of the region in the language of the page.
    pub(super) name: &'a str,
    /// Number of stations of the group, such as `45 stations`.
    pub(super) count: String,
    /// The cards of the stations, in the order of the whole list.
    pub(super) cards: Vec<Card<'a>>,
}

/// The cards of `listed`, cut into one group per region (issue #94): the regions in the
/// alphabetical order of their name in `lang`, whatever the case and the accents, and the
/// stations without a region last. Each group keeps the order of `listed`.
fn groups<'a>(
    lang: Lang,
    listed: &[&Bulletin<'a>],
    day: usize,
    measure: Measure,
) -> Vec<Group<'a>> {
    let t = messages(lang);
    let mut by_region: BTreeMap<Option<&'a str>, Vec<Card<'a>>> = BTreeMap::new();
    for station in listed {
        let card = Card::new(lang, station.station, &station.jours[day], measure);
        by_region
            .entry(station.station.region.as_deref())
            .or_default()
            .push(card);
    }
    let mut groups: Vec<(bool, String, Group<'a>)> = by_region
        .into_iter()
        .map(|(region, cards)| {
            let count = cards.len();
            let (anchor, name) = region.map_or_else(
                || ("region-other".to_owned(), t.region_other),
                |code| {
                    let anchor = format!("region-{}", code.to_ascii_lowercase());
                    (anchor, region_name(lang, code))
                },
            );
            let group = Group {
                anchor,
                name,
                count: fill(
                    plural(lang, count, t.region_count_one, t.region_count_other),
                    &[("count", &count.to_string())],
                ),
                cards,
            };
            (region.is_none(), folded(name), group)
        })
        .collect();
    groups.sort_by(|a, b| (a.0, &a.1, &a.2.anchor).cmp(&(b.0, &b.1, &b.2.anchor)));
    groups.into_iter().map(|(_, _, group)| group).collect()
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
    /// The cards, sorted by the measure and grouped by region.
    groups: Vec<Group<'a>>,
    map_note: String,
}

/// The texts of a country page, placed by `web/country.html`.
#[derive(Debug, Template)]
#[template(path = "country.html")]
pub(super) struct CountryPage<'a> {
    /// The texts of the language of the page.
    t: &'static Messages,
    /// The frame names the canonical URL, the same for every measure and day of the country.
    frame: Frame,
    title: String,
    description: String,
    /// The headline up to its emphasis, such as `France : le bulletin neige,`.
    headline: String,
    /// The texts the script of the page writes, as a JSON object.
    script_messages: String,
    countries: Vec<Link<'a>>,
    measure: &'static str,
    /// Address of the map of every station, for the measure and the day of this page.
    full_map: String,
    /// `None` when there is no forecast: the page says so and keeps its dashes.
    figures: Option<Figures<'a>>,
}

/// The station that leads on `day` for `measure`: the first of the highest values. A station
/// without the value never leads one that has it.
pub(super) fn leader<'a, 'b>(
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
fn detail(lang: Lang, measure: Measure, station: &Station, day: &Jour) -> String {
    let t = messages(lang);
    let place = fill(
        t.country_place,
        &[
            ("name", &station.nom),
            ("altitude", &milliers(lang, bulletin_altitude(station))),
        ],
    );
    let weather = fill(
        t.country_weather,
        &[
            (
                "temperatures",
                &temperatures(lang, day.temp_min, day.temp_max),
            ),
            ("wind", &number(lang, day.vent_kmh)),
        ],
    );
    match (measure, measure.of(day)) {
        // The leading station has no figure: no station has one for this measure on this day.
        (_, None) => fill(t.detail_unavailable, &[("measure", measure.name(t))]),
        (Measure::Fresh, Some(fresh)) if fresh < 0.5 => t.detail_no_fresh.to_owned(),
        (Measure::Fresh, Some(_)) => fill(
            t.detail_fresh,
            &[
                ("place", &place),
                ("weather", &weather),
                ("ground", &number(lang, day.neige_cm)),
            ],
        ),
        (Measure::Ground, Some(ground)) if ground < 0.5 => t.detail_no_ground.to_owned(),
        (Measure::Ground, Some(_)) => fill(
            t.detail_ground,
            &[
                ("place", &place),
                ("weather", &weather),
                ("fresh", &signed(lang, "+", day.fraiche_cm)),
            ],
        ),
    }
}

impl<'a> Card<'a> {
    /// The card of `station` on `day`: the chosen measure in large, the other measure, the wind
    /// and the temperatures under it.
    pub(super) fn new(lang: Lang, station: &'a Station, day: &Jour, measure: Measure) -> Self {
        let t = messages(lang);
        let (unit, other_name, other) = match measure {
            Measure::Fresh => (
                t.unit_expected,
                t.ground_short,
                format!("{} cm", number(lang, day.neige_cm)),
            ),
            Measure::Ground => (
                t.unit_on_ground,
                t.fresh_short,
                format!("{} cm", signed(lang, "+", day.fraiche_cm)),
            ),
        };
        Self {
            href: localized(lang, &format!("/resort/{}", station.slug)),
            lat: station.lat,
            lon: station.lon,
            name: &station.nom,
            figure: signed(lang, measure.sign(), measure.of(day)),
            unit,
            marker: measure.value(lang, day),
            sky: sky(lang, day.code),
            overline: fill(
                t.card_overline,
                &[
                    ("country", country_name(lang, &station.pays)),
                    ("altitude", &milliers(lang, bulletin_altitude(station))),
                ],
            ),
            other_name,
            other,
            temperatures: temperatures(lang, day.temp_min, day.temp_max),
            wind: format!("{} km/h", number(lang, day.vent_kmh)),
        }
    }
}

impl<'a> Figures<'a> {
    /// The figures of `choice` for the country `code` (in lowercase). `None` when `bulletins`
    /// does not hold the day of the choice.
    fn new(lang: Lang, code: &str, bulletins: &Reponse<'a>, choice: Choice) -> Option<Self> {
        let t = messages(lang);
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
            .take(RIBBON_STATIONS)
            .map(|station| Tag {
                name: &station.station.nom,
                value: measure.value(lang, &station.jours[day]),
            })
            .collect();
        // On a tie (often: no snowfall expected), snow on the ground decides.
        let mut listed: Vec<&Bulletin<'a>> = stations.iter().collect();
        listed.sort_by(|a, b| {
            highest_first(on(a), on(b)).then_with(|| highest_first(ground(a), ground(b)))
        });
        let count = listed.len();
        let sorted_by = fill(
            t.sorted_by,
            &[
                ("measure", &measure.name(t).to_lowercase()),
                ("day", weekday(lang, date)),
            ],
        );

        Some(Self {
            highest_ground: format!("{} cm", number(lang, highest(stations.iter().map(ground)))),
            station_count: count,
            highest_fresh: format!(
                "{} cm",
                signed(
                    lang,
                    "+",
                    highest(stations.iter().map(|s| s.jours[day].fraiche_cm))
                )
            ),
            day: format!("{} · {}", long_day(lang, date), sky(lang, leading.code)),
            figure: signed(lang, measure.sign(), measure.of(leading)),
            temperatures: temperatures(lang, leading.temp_min, leading.temp_max),
            detail: detail(lang, measure, first.station, leading),
            measures: Measure::ALL
                .into_iter()
                .map(|other| Link {
                    href: Choice {
                        measure: other,
                        day,
                    }
                    .path(lang, code),
                    label: other.name(t),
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
                        href: Choice {
                            measure,
                            day: other,
                        }
                        .path(lang, code),
                        day: short_day(lang, date),
                        value,
                        current: other == day,
                    })
                })
                .collect(),
            ribbon,
            count: fill(
                plural(lang, count, t.count_one, t.count_other),
                &[("count", &count.to_string()), ("sorted", &sorted_by)],
            ),
            sorted_by,
            groups: groups(lang, &listed, day, measure),
            map_note: fill(
                t.map_note,
                &[("measure", measure.name(t)), ("day", weekday(lang, date))],
            ),
        })
    }
}

impl<'a> CountryPage<'a> {
    /// The page of the country `code`, whatever its case, among `stations`. `None` for a country
    /// without a station, and for a day that `bulletins` does not hold.
    pub(super) fn new(
        lang: Lang,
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
            Some(bulletins) => Some(Figures::new(lang, &lowercase, bulletins, choice)?),
            None => None,
        };
        let t = messages(lang);
        let name = country_name(lang, country);
        let named = [("country", name)];
        Some(Self {
            t,
            frame: Frame::new(
                lang,
                origin,
                &Choice::default().suffix(&lowercase),
                &choice.suffix(&lowercase),
            ),
            title: fill(t.country_title, &named),
            description: fill(t.country_description, &named),
            headline: fill(t.country_headline, &named),
            script_messages: serde_json::json!({
                "count_one": t.count_one,
                "count_other": t.count_other,
                "no_match": t.no_match,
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
            })
            .to_string(),
            countries: country_codes(stations)
                .into_iter()
                .map(|other| Link {
                    href: localized(lang, &format!("/country/{}", other.to_ascii_lowercase())),
                    label: country_name(lang, other),
                    current: other == country,
                })
                .collect(),
            measure: choice.measure.name(t),
            full_map: localized(lang, &choice.under(MAP_PATH)),
            figures,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Card, Choice, CountryPage, Figures, Measure, detail, groups};
    use crate::forecast::tests_support::{bulletins_of, day, three_bulletins, three_stations};
    use crate::forecast::{Bulletin, FORECAST_DAYS, Jour, Reponse};
    use crate::i18n::Lang;
    use crate::pages::frame::TITLE_MOST_CHARS;
    use crate::pages::home::country_codes;
    use ubac_core::stations::{STATIONS, Station, country_name, lire_stations, station_par_slug};

    const FRESH: Measure = Measure::Fresh;
    const GROUND: Measure = Measure::Ground;

    fn choice(measure: Measure, day: usize) -> Choice {
        Choice { measure, day }
    }

    fn figures<'a>(bulletins: &Reponse<'a>, measure: Measure, day: usize) -> Figures<'a> {
        Figures::new(Lang::Fr, "fr", bulletins, choice(measure, day)).expect("should hold the day")
    }

    /// The cards of every group, in the order of the page.
    fn cards<'v, 'a>(view: &'v Figures<'a>) -> Vec<&'v Card<'a>> {
        view.groups.iter().flat_map(|group| &group.cards).collect()
    }

    /// The card of the station `name`.
    fn card_of<'v, 'a>(view: &'v Figures<'a>, name: &str) -> &'v Card<'a> {
        cards(view)
            .into_iter()
            .find(|card| card.name == name)
            .unwrap_or_else(|| panic!("no card for {name}"))
    }

    /// One day for the three stations, in the order of `three_stations`.
    fn one_day(days: &[Jour]) -> Reponse<'static> {
        bulletins_of(&three_stations(), &["2026-12-17"], days)
    }

    #[test]
    fn each_view_has_one_address() {
        for (measure, day, path) in [
            (FRESH, 0, "/fr/country/fr"),
            (GROUND, 0, "/fr/country/fr/ground"),
            (FRESH, 2, "/fr/country/fr/fresh/2"),
            (GROUND, 6, "/fr/country/fr/ground/6"),
        ] {
            assert_eq!(choice(measure, day).path(Lang::Fr, "fr"), path);
        }
    }

    #[test]
    fn path_segments_are_read_back_as_the_choice_that_wrote_them() {
        for measure in [FRESH, GROUND] {
            for day in 0..FORECAST_DAYS {
                let path = choice(measure, day).path(Lang::Fr, "fr");
                let mut segments = path.split('/').skip(4);

                let read = Choice::parse(segments.next(), segments.next());

                assert_eq!(read, Some((choice(measure, day), true)), "{path}");
            }
        }
    }

    #[test]
    fn another_writing_of_a_view_is_read_but_is_not_its_address() {
        for (measure, day, expected) in [
            (Some("fresh"), None, choice(FRESH, 0)),
            (Some("fresh"), Some("0"), choice(FRESH, 0)),
            (Some("ground"), Some("0"), choice(GROUND, 0)),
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
            (Some("wind"), None),
            (Some("Ground"), None),
            (Some(""), None),
            (Some("ground"), Some("7")),
            (Some("ground"), Some("01")),
            (Some("ground"), Some("+1")),
            (Some("ground"), Some("-1")),
            (Some("ground"), Some("")),
            (Some("ground"), Some("demain")),
            (Some("ground"), Some("18446744073709551616")),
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

        let listed: Vec<&str> = cards(&view).iter().map(|card| card.name).collect();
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
            cards(view)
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

        let card = card_of(&fresh, "Gourette");
        assert_eq!(card.href, "/fr/resort/gourette");
        assert_eq!((card.lat, card.lon), (42.958, -0.333));
        assert_eq!(card.figure, "+12");
        assert_eq!(card.unit, "cm attendus");
        assert_eq!(card.marker, "+12 cm");
        assert_eq!(card.sky, "Soleil");
        assert_eq!(card.overline, "France · vers 2\u{202f}455 m");
        assert_eq!(
            (card.other_name, card.other.as_str()),
            ("Au sol", "1\u{202f}234 cm")
        );
        assert_eq!(card.temperatures, "-4 / 3 °C");
        assert_eq!(card.wind, "25 km/h");
        let card = card_of(&ground, "Gourette");
        assert_eq!(card.figure, "1\u{202f}234");
        assert_eq!(card.unit, "cm au sol");
        assert_eq!(card.marker, "1\u{202f}234 cm");
        assert_eq!(
            (card.other_name, card.other.as_str()),
            ("Fraîche", "+12 cm")
        );
        assert_eq!(card_of(&fresh, "Baqueira Beret").sky, "–");
    }

    #[test]
    fn detail_names_the_leading_station_and_its_weather() {
        let stations = three_stations();
        let gourette = stations[1];
        let snow = day(Some(84.6), Some(12.4), Some(73));

        assert_eq!(
            detail(Lang::Fr, FRESH, gourette, &snow),
            "Neige fraîche attendue à Gourette, vers 2\u{202f}455 m. \
             -4 / 3 °C, vent 25 km/h, 85 cm au sol."
        );
        assert_eq!(
            detail(Lang::Fr, GROUND, gourette, &snow),
            "Le plus de neige au sol à Gourette, vers 2\u{202f}455 m. \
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
            detail(Lang::Fr, FRESH, gourette, &bare),
            "Aucune chute de neige attendue sur les stations suivies."
        );
        assert_eq!(
            detail(Lang::Fr, GROUND, gourette, &bare),
            "Pas de neige au sol sur les stations suivies."
        );
        assert_eq!(
            detail(Lang::Fr, FRESH, gourette, &unknown),
            "Neige fraîche : prévision indisponible ce jour-là."
        );
        assert_eq!(
            detail(Lang::Fr, GROUND, gourette, &unknown),
            "Neige au sol : prévision indisponible ce jour-là."
        );
        assert_eq!(
            detail(Lang::Fr, GROUND, gourette, &ground_only),
            "Le plus de neige au sol à Gourette, vers 2\u{202f}455 m. \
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
                ("Neige fraîche", "/fr/country/fr/fresh/2", false),
                ("Neige au sol", "/fr/country/fr/ground/2", true),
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
                ("mar. 15", "/fr/country/fr/ground", false),
                ("mer. 16", "/fr/country/fr/ground/1", false),
                ("jeu. 17", "/fr/country/fr/ground/2", true),
                ("ven. 18", "/fr/country/fr/ground/3", false),
                ("sam. 19", "/fr/country/fr/ground/4", false),
                ("dim. 20", "/fr/country/fr/ground/5", false),
                ("lun. 21", "/fr/country/fr/ground/6", false),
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

        assert!(Figures::new(Lang::Fr, "fr", &short, choice(FRESH, 1)).is_none());
        assert!(
            CountryPage::new(
                Lang::Fr,
                &STATIONS,
                "fr",
                "",
                choice(GROUND, 6),
                Some(&short)
            )
            .is_none(),
            "the page of a day without a forecast is not found"
        );
        assert!(CountryPage::new(Lang::Fr, &STATIONS, "fr", "", choice(GROUND, 6), None).is_some());
    }

    #[test]
    fn page_names_its_country_whatever_the_case_of_its_code() {
        for code in ["es", "ES", "Es"] {
            let page = CountryPage::new(
                Lang::Fr,
                &STATIONS,
                code,
                "https://ubac.example",
                Choice::default(),
                None,
            )
            .expect("should find the country");

            assert_eq!(
                page.title,
                "Espagne : bulletin neige des stations de ski · Ubac"
            );
            assert_eq!(page.frame.url, "https://ubac.example/fr/country/es");
            let current: Vec<&str> = page
                .countries
                .iter()
                .filter(|link| link.current)
                .map(|link| link.href.as_str())
                .collect();
            assert_eq!(current, ["/fr/country/es"]);
            assert!(
                page.countries.len() >= 2,
                "the selector lists every country"
            );
        }
        assert!(CountryPage::new(Lang::Fr, &STATIONS, "zz", "", Choice::default(), None).is_none());
    }

    // Issue #94: the regions come in the alphabetical order of their name in the language of
    // the page, whatever the accents: "Ávila" comes between "Aragón" and "Barcelona", where the
    // order of the bytes would put it last. A station without a region comes last, and each
    // group keeps the order of the list.
    #[test]
    fn stations_are_grouped_by_region_in_alphabetical_order() {
        let nowhere = lire_stations(
            r#"[{"slug": "nowhere", "nom": "Nowhere", "pays": "ES", "lat": 1.0, "lon": 1.0, "alt": 1000}]"#,
        )
        .expect("should read the station");
        let mut stations: Vec<&Station> = [
            "nowhere",
            "masella",
            "la-covatilla",
            "la-molina",
            "javalambre",
        ]
        .into_iter()
        .filter_map(station_par_slug)
        .collect();
        stations.insert(0, &nowhere[0]);
        let bulletins: Vec<Bulletin<'_>> = stations
            .iter()
            .map(|station| Bulletin {
                station,
                jours: vec![day(Some(50.0), Some(2.0), Some(0))],
            })
            .collect();
        let listed: Vec<&Bulletin<'_>> = bulletins.iter().collect();

        let spanish = groups(Lang::Es, &listed, 0, FRESH);
        let french = groups(Lang::Fr, &listed, 0, FRESH);

        let found: Vec<(&str, &str, &str, Vec<&str>)> = spanish
            .iter()
            .map(|group| {
                let names = group.cards.iter().map(|card| card.name).collect();
                (
                    group.anchor.as_str(),
                    group.name,
                    group.count.as_str(),
                    names,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("region-es-ar", "Aragón", "1 estación", vec!["Javalambre"]),
                ("region-es-av", "Ávila", "1 estación", vec!["La Covatilla"]),
                (
                    "region-es-b",
                    "Barcelona",
                    "2 estaciones",
                    vec!["Masella", "La Molina"]
                ),
                (
                    "region-other",
                    "Otras estaciones",
                    "1 estación",
                    vec!["Nowhere"]
                ),
            ]
        );
        let names: Vec<&str> = french.iter().map(|group| group.name).collect();
        assert_eq!(names, ["Aragon", "Ávila", "Barcelone", "Autres stations"]);
    }

    // The Swiss page lists its 298 stations in the 23 cantons of the catalogue, every station
    // once.
    #[test]
    fn swiss_page_groups_its_stations_by_canton() {
        let swiss: Vec<&'static Station> = STATIONS
            .iter()
            .filter(|station| station.pays == "CH")
            .collect();
        let bulletins = bulletins_of(
            &swiss,
            &["2026-12-21"],
            &vec![day(Some(80.0), Some(5.0), Some(71)); swiss.len()],
        );

        let view = Figures::new(Lang::En, "ch", &bulletins, Choice::default())
            .expect("should hold the day");

        assert_eq!(view.groups.len(), 23);
        assert_eq!(cards(&view).len(), 298);
        assert_eq!(view.station_count, 298);
        let names: Vec<&str> = view.groups.iter().map(|group| group.name).collect();
        assert_eq!(names.first(), Some(&"Aargau"));
        assert_eq!(names.last(), Some(&"Zürich"));
        let valais = view
            .groups
            .iter()
            .find(|group| group.anchor == "region-ch-vs")
            .expect("should have a group for Valais");
        assert_eq!(valais.name, "Valais");
        assert_eq!(valais.count, format!("{} resorts", valais.cards.len()));
    }

    // Issue #127: the title of a country page names the country first and the brand last,
    // within the limit, for every country of the site and in every language.
    #[test]
    fn every_country_title_names_its_country_first_and_the_brand_last_within_the_limit() {
        for lang in Lang::ALL {
            for code in country_codes(&STATIONS) {
                let page = CountryPage::new(lang, &STATIONS, code, "", Choice::default(), None)
                    .expect("should find the country");

                assert!(
                    page.title.starts_with(country_name(lang, code)),
                    "{lang}: {}",
                    page.title
                );
                assert!(page.title.ends_with(" · Ubac"), "{lang}: {}", page.title);
                assert!(
                    page.title.chars().count() <= TITLE_MOST_CHARS,
                    "{lang}: {}",
                    page.title
                );
            }
        }
    }
}
