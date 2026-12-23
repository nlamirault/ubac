// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The avalanche area of each station: `data/avalanche-areas.json`, which
//! `make avalanche-areas` writes from the shapes of the EAWS micro-regions ([`crate::shapes`]),
//! embedded at compile time. A page reads it and never computes an area.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;
use ubac_core::lang::Lang;

/// The names of a micro-region in the languages of the site, from `eaws/eaws-regions`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AreaNames {
    /// In French.
    pub fr: String,
    /// In English.
    pub en: String,
    /// In Spanish.
    pub es: String,
}

impl AreaNames {
    /// The name in `lang`.
    #[must_use]
    pub fn get(&self, lang: Lang) -> &str {
        match lang {
            Lang::Fr => &self.fr,
            Lang::En => &self.en,
            Lang::Es => &self.es,
        }
    }
}

/// The content of `data/avalanche-areas.json`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Areas {
    /// The tag of `eaws/eaws-regions` the shapes and the names were read from.
    pub eaws_regions: String,
    /// The micro-region of each station of the catalogue, by slug: `None` for a station that lies
    /// in none of the shapes read.
    pub stations: BTreeMap<String, Option<String>>,
    /// The names of each micro-region a station lies in, by id.
    pub regions: BTreeMap<String, AreaNames>,
}

/// The file `make avalanche-areas` writes.
const AREAS_FILE: &str = include_str!("../../../data/avalanche-areas.json");

/// The areas of the stations, read once from `data/avalanche-areas.json`. A test reads the
/// file: it cannot fail to parse in a build that passed its tests.
pub static AREAS: LazyLock<Areas> = LazyLock::new(|| {
    serde_json::from_str(AREAS_FILE).expect("should parse the embedded data/avalanche-areas.json")
});

/// The avalanche area of a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The id of its EAWS micro-region, such as `CH-5221`.
    pub region: &'static str,
    /// Its names.
    pub names: &'static AreaNames,
}

/// The avalanche area of the station `slug`, `None` when it lies in no micro-region or is not
/// in the file.
#[must_use]
pub fn area_of(slug: &str) -> Option<Area> {
    let region = AREAS.stations.get(slug)?.as_deref()?;
    let names = AREAS.regions.get(region)?;
    Some(Area { region, names })
}

#[cfg(test)]
mod tests {
    use super::{AREAS, area_of};
    use crate::shapes::EAWS_REGIONS_TAG;
    use ubac_core::lang::Lang;
    use ubac_core::stations::STATIONS;

    #[test]
    fn the_file_is_written_from_the_pinned_tag() {
        assert_eq!(AREAS.eaws_regions, EAWS_REGIONS_TAG);
    }

    // A station added to the catalogue needs its area: run `make avalanche-areas`.
    #[test]
    fn every_station_of_the_catalogue_is_in_the_file_and_no_other() {
        let catalogue: Vec<&str> = {
            let mut slugs: Vec<&str> = STATIONS
                .iter()
                .map(|station| station.slug.as_str())
                .collect();
            slugs.sort_unstable();
            slugs.dedup();
            slugs
        };
        let file: Vec<&str> = AREAS.stations.keys().map(String::as_str).collect();

        assert_eq!(file, catalogue, "run make avalanche-areas");
    }

    #[test]
    fn every_region_of_a_station_has_its_names() {
        for region in AREAS.stations.values().flatten() {
            let names = AREAS
                .regions
                .get(region)
                .unwrap_or_else(|| panic!("{region} should have its names"));
            for lang in [Lang::Fr, Lang::En, Lang::Es] {
                assert!(!names.get(lang).is_empty(), "{region} in {lang:?}");
            }
        }
        assert!(
            AREAS.regions.keys().all(|region| AREAS
                .stations
                .values()
                .flatten()
                .any(|used| used == region)),
            "the file should name only the regions of its stations"
        );
    }

    #[test]
    fn stations_lie_in_the_micro_region_of_their_place() {
        let lenzerheide = area_of("arosa-lenzerheide").expect("should lie in a micro-region");
        assert_eq!(lenzerheide.region, "CH-5221");
        assert_eq!(lenzerheide.names.get(Lang::En), "Domleschg - Lenzerheide");

        let baqueira = area_of("baqueira-beret").expect("should lie in a micro-region");
        assert_eq!(baqueira.region, "ES-CT-L-01");
        assert_eq!(baqueira.names.get(Lang::Es), "Norte y centro de Aran");

        assert_eq!(area_of("gourette").map(|area| area.region), Some("FR-65"));
        assert_eq!(area_of("no-such-station"), None);
    }

    #[test]
    fn a_station_of_switzerland_lies_in_a_swiss_micro_region() {
        let swiss = STATIONS.iter().filter(|station| station.pays == "CH");
        for station in swiss {
            if let Some(area) = area_of(&station.slug) {
                assert!(
                    area.region.starts_with("CH-"),
                    "{}: {}",
                    station.slug,
                    area.region
                );
            }
        }
    }
}
