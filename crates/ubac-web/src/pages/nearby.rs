// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stations nearest to a station, listed at the end of its page (issue #128): the closest
//! as the crow flies, from the latitude and the longitude of the catalogue, without the station
//! itself and without the fragments of its own ski area.
//!
//! The list is computed when the page is written, over the stations the server embeds: no file
//! is generated for it, so a station added to the catalogue, or a slug that changes, needs no
//! other step. One page measures one distance per station of the catalogue, under a tenth of a
//! millisecond on a laptop (see the test `closest_stations_cost_little_to_compute`).
use super::frame::localized;
use super::station::{kilometres, station_path};
use crate::i18n::Lang;
use core::cmp::Ordering;
use ubac_core::stations::Station;
use ubac_measures::links::distance_metres;

/// How many nearby stations a station page lists.
pub(super) const NEARBY_COUNT: usize = 5;

/// A station near the one of the page, as the page lists it.
#[derive(Debug, PartialEq)]
pub(super) struct Neighbour<'a> {
    pub(super) name: &'a str,
    /// Address of its page, in the language of the page.
    pub(super) href: String,
    /// Its distance as the crow flies, written in the language of the page: `6,3 km`.
    pub(super) distance: String,
}

/// A station of the catalogue and its distance to the station of the page, in metres.
type Measured<'a> = (&'a Station, f64);

/// The nearer first; two at the same distance in the order of their slugs, so the list never
/// depends on the order of the catalogue.
fn nearer_first(a: &Measured<'_>, b: &Measured<'_>) -> Ordering {
    a.1.total_cmp(&b.1).then_with(|| a.0.slug.cmp(&b.0.slug))
}

/// The `count` stations of `stations` nearest to `station` by great-circle distance, the nearer
/// first, each with its distance in metres. The station itself is left out, by its slug, and so
/// is every fragment of its ski area ([`Station::shares_ski_area_with`]): Canaro is not listed
/// on the page of GrandValira.
fn closest<'a>(station: &Station, stations: &'a [Station], count: usize) -> Vec<Measured<'a>> {
    let here = [station.lon, station.lat];
    let mut found: Vec<Measured<'a>> = stations
        .iter()
        .filter(|other| other.slug != station.slug && !other.shares_ski_area_with(station))
        .map(|other| (other, distance_metres(here, [other.lon, other.lat])))
        .collect();
    if found.len() > count {
        // The `count` nearest, in any order, before the one at `count`: only they are sorted.
        found.select_nth_unstable_by(count, nearer_first);
        found.truncate(count);
    }
    found.sort_unstable_by(nearer_first);
    found
}

/// The names of the stations of `stations` that are fragments of the ski area of `station`,
/// which [`closest`] leaves out, in alphabetical order: the page names them under the list, so
/// a reader looking for one knows why it is missing. Empty for most stations. A fragment is a
/// pair: Les Trois Vallées shares a source with Méribel alone, so Val Thorens is listed on its
/// page and not named here.
pub(super) fn left_out<'a>(station: &Station, stations: &'a [Station]) -> Vec<&'a str> {
    let mut names: Vec<&'a str> = stations
        .iter()
        .filter(|other| other.slug != station.slug && other.shares_ski_area_with(station))
        .map(|other| other.nom.as_str())
        .collect();
    names.sort_unstable();
    names
}

/// The stations of `stations` nearest to `station`, as its page in `lang` lists them: their
/// name, the address of their page in the same language, and their distance.
pub(super) fn neighbours<'a>(
    lang: Lang,
    station: &Station,
    stations: &'a [Station],
) -> Vec<Neighbour<'a>> {
    closest(station, stations, NEARBY_COUNT)
        .into_iter()
        .map(|(other, metres)| Neighbour {
            name: &other.nom,
            href: localized(lang, &station_path(&other.slug)),
            distance: kilometres(lang, metres / 1000.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{NEARBY_COUNT, Neighbour, closest, left_out, neighbours};
    use crate::i18n::Lang;
    use std::time::Instant;
    use ubac_core::stations::{STATIONS, Station, lire_stations, station_par_slug};

    /// The stations of `json`, a list in the shape of `data/stations.json`.
    fn stations(json: &str) -> Vec<Station> {
        lire_stations(json).expect("should read the stations")
    }

    fn slugs<'a>(found: &[(&'a Station, f64)]) -> Vec<&'a str> {
        found
            .iter()
            .map(|(station, _)| station.slug.as_str())
            .collect()
    }

    #[test]
    fn nearest_stations_come_first_without_the_station_itself() {
        // One hundredth of a degree of latitude is about 1.1 km.
        let stations = stations(
            r#"[
                {"slug": "here", "nom": "Here", "pays": "FR", "lat": 45.00, "lon": 6.0, "alt": 1},
                {"slug": "far", "nom": "Far", "pays": "FR", "lat": 45.30, "lon": 6.0, "alt": 1},
                {"slug": "near", "nom": "Near", "pays": "FR", "lat": 45.01, "lon": 6.0, "alt": 1},
                {"slug": "middle", "nom": "Middle", "pays": "FR", "lat": 44.90, "lon": 6.0, "alt": 1}
            ]"#,
        );

        let found = closest(&stations[0], &stations, 2);

        assert_eq!(slugs(&found), ["near", "middle"]);
        assert!((found[0].1 - 1_112.0).abs() < 1.0, "{}", found[0].1);
        assert_eq!(
            slugs(&closest(&stations[0], &stations, 9)),
            ["near", "middle", "far"]
        );
    }

    #[test]
    fn two_stations_at_the_same_distance_follow_their_slugs() {
        // Two stations at the same place: exactly the same distance.
        let one_order = stations(
            r#"[
                {"slug": "here", "nom": "Here", "pays": "FR", "lat": 45.0, "lon": 6.0, "alt": 1},
                {"slug": "twin-b", "nom": "Twin B", "pays": "FR", "lat": 45.1, "lon": 6.0, "alt": 1},
                {"slug": "twin-a", "nom": "Twin A", "pays": "FR", "lat": 45.1, "lon": 6.0, "alt": 1}
            ]"#,
        );
        let other_order = stations(
            r#"[
                {"slug": "twin-a", "nom": "Twin A", "pays": "FR", "lat": 45.1, "lon": 6.0, "alt": 1},
                {"slug": "twin-b", "nom": "Twin B", "pays": "FR", "lat": 45.1, "lon": 6.0, "alt": 1},
                {"slug": "here", "nom": "Here", "pays": "FR", "lat": 45.0, "lon": 6.0, "alt": 1}
            ]"#,
        );

        assert_eq!(
            slugs(&closest(&one_order[0], &one_order, 2)),
            ["twin-a", "twin-b"]
        );
        assert_eq!(slugs(&closest(&one_order[0], &one_order, 1)), ["twin-a"]);
        assert_eq!(
            slugs(&closest(&other_order[2], &other_order, 1)),
            ["twin-a"]
        );
    }

    #[test]
    fn fragments_of_the_ski_area_are_left_out() {
        let stations = stations(
            r#"[
                {"slug": "here", "nom": "Here", "pays": "AD", "lat": 42.55, "lon": 1.66, "alt": 1, "ski_area": "openstreetmap:relation/1", "other_sources": ["skimap.org:9"]},
                {"slug": "fragment", "nom": "Fragment", "pays": "AD", "lat": 42.56, "lon": 1.66, "alt": 1, "ski_area": "openstreetmap:relation/2", "other_sources": ["skimap.org:9"]},
                {"slug": "next", "nom": "Next", "pays": "AD", "lat": 42.60, "lon": 1.66, "alt": 1, "ski_area": "openstreetmap:relation/3", "other_sources": ["skimap.org:8"]}
            ]"#,
        );

        assert_eq!(slugs(&closest(&stations[0], &stations, 5)), ["next"]);
        assert_eq!(slugs(&closest(&stations[1], &stations, 5)), ["next"]);
        assert_eq!(
            slugs(&closest(&stations[2], &stations, 5)),
            ["fragment", "here"]
        );
        assert_eq!(left_out(&stations[0], &stations), ["Fragment"]);
        assert_eq!(left_out(&stations[1], &stations), ["Here"]);
        assert!(left_out(&stations[2], &stations).is_empty());
    }

    // The rule is a pair: Les Trois Vallées shares a source of OpenSkiData with Méribel only,
    // so Méribel alone is left out of its list, and named.
    #[test]
    fn left_out_names_the_fragments_the_rule_found_and_no_other() {
        let station = |slug| station_par_slug(slug).expect("should know the station");

        assert_eq!(left_out(station("canaro"), &STATIONS), ["GrandValira"]);
        assert_eq!(left_out(station("grandvalira"), &STATIONS), ["Canaro"]);
        assert_eq!(
            left_out(station("les-trois-vallees"), &STATIONS),
            ["Méribel"]
        );
        assert!(left_out(station("gourette"), &STATIONS).is_empty());
        assert!(left_out(station("val-thorens"), &STATIONS).is_empty());
    }

    // On the real catalogue: GrandValira and Canaro are fragments of one ski area, 3.3 km
    // apart, and neither page lists the other.
    #[test]
    fn grandvalira_and_canaro_do_not_list_each_other() {
        let grandvalira = station_par_slug("grandvalira").expect("should know the station");
        let canaro = station_par_slug("canaro").expect("should know the station");

        let of_grandvalira = closest(grandvalira, &STATIONS, NEARBY_COUNT);
        let of_canaro = closest(canaro, &STATIONS, NEARBY_COUNT);

        assert_eq!(of_grandvalira.len(), NEARBY_COUNT);
        assert!(!slugs(&of_grandvalira).contains(&"canaro"));
        assert!(!slugs(&of_canaro).contains(&"grandvalira"));
        assert!(
            of_grandvalira.windows(2).all(|pair| pair[0].1 <= pair[1].1),
            "the nearer first"
        );
    }

    #[test]
    fn neighbour_links_to_its_page_in_the_language_of_the_page() {
        let stations = stations(
            r#"[
                {"slug": "here", "nom": "Here", "pays": "FR", "lat": 45.00, "lon": 6.0, "alt": 1},
                {"slug": "near-by", "nom": "Near «by»", "pays": "FR", "lat": 45.0567, "lon": 6.0, "alt": 1},
                {"slug": "far", "nom": "Far", "pays": "FR", "lat": 46.0, "lon": 6.0, "alt": 1}
            ]"#,
        );

        let french = neighbours(Lang::Fr, &stations[0], &stations);
        let english = neighbours(Lang::En, &stations[0], &stations);

        assert_eq!(
            french,
            [
                Neighbour {
                    name: "Near «by»",
                    href: "/fr/resort/near-by".to_owned(),
                    distance: "6,3 km".to_owned(),
                },
                Neighbour {
                    name: "Far",
                    href: "/fr/resort/far".to_owned(),
                    distance: "111,2 km".to_owned(),
                },
            ]
        );
        assert_eq!(english[0].href, "/en/resort/near-by");
        assert_eq!(english[0].distance, "6.3 km");
        assert_eq!(english[1].distance, "111.2 km");
        assert_eq!(
            neighbours(Lang::Es, &stations[0], &stations)[1].distance,
            "111,2 km"
        );
    }

    // Issue #128 asks for the cost of the list: one distance per station of the catalogue for
    // each page. Run with `cargo test --release -p ubac-web closest_stations_cost -- --ignored
    // --nocapture`; the figure is the one of the machine that runs it, and a Worker runs the
    // same code compiled to WebAssembly, slower.
    #[test]
    #[ignore = "a measure, not a check: its figure depends on the machine"]
    fn closest_stations_cost_little_to_compute() {
        const ROUNDS: u32 = 200;
        let started = Instant::now();
        for station in STATIONS.iter().cycle().take(ROUNDS as usize) {
            assert_eq!(
                closest(station, &STATIONS, NEARBY_COUNT).len(),
                NEARBY_COUNT
            );
        }
        let each = started.elapsed() / ROUNDS;
        println!(
            "{} stations: {each:?} per page for the {NEARBY_COUNT} nearest",
            STATIONS.len()
        );
    }
}
