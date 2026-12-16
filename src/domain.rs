// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The ski domain of a station: its pistes and lifts, read from the files of `data/domains`.
//!
//! The generator (`src/openskidata.rs`, `make domains`) writes one file per station from the
//! daily dump of OpenSkiData, outside the server. A file is the whole answer of
//! /api/pistes/{slug}: the server sends its text as it is and asks no other service.
use crate::cache::{CACHE_DAY, Cached, cached};
use axum::{
    extract::Path,
    http::{StatusCode, header},
};
#[cfg(not(target_arch = "wasm32"))]
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;

/// Kind of a way of a ski domain: a lift, or a piste by its difficulty. The names in the JSON are
/// the keys of `PISTES` in `station.js`, which holds the label of each.
///
/// The Worker only sends the text of the files: the types of the answer exist for the generator,
/// which writes them, and for the tests, which read them back.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub(crate) enum WayCategory {
    #[serde(rename = "novice")]
    Novice,
    #[serde(rename = "easy")]
    Easy,
    #[serde(rename = "intermediate")]
    Intermediate,
    #[serde(rename = "advanced")]
    Advanced,
    /// A piste with another difficulty (`expert`, `freeride`…) or with none.
    #[serde(rename = "autre")]
    Other,
    #[serde(rename = "remontee")]
    Lift,
}

/// A piste or a lift of the answer of /api/pistes/{slug}.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DomainWay {
    /// `null` for a way without a name: the page then shows the label of its category.
    pub(crate) name: Option<String>,
    pub(crate) category: WayCategory,
    /// Points of the way, each `[longitude, latitude]`: the coordinates of a GeoJSON LineString.
    pub(crate) line: Vec<[f64; 2]>,
}

/// Answer of /api/pistes/{slug}: what the station page shows of a ski domain, and nothing else.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkiDomain {
    /// Kilometres of ways of each category that has at least one way.
    pub(crate) km: BTreeMap<WayCategory, f64>,
    pub(crate) ways: Vec<DomainWay>,
}

/// The domain files of the stations named, embedded at compile time, each with its slug.
macro_rules! embedded_domains {
    ($($slug:literal),* $(,)?) => {
        &[$(($slug, include_str!(concat!("../data/domains/", $slug, ".json")))),*]
    };
}

/// Domain file of each station, by slug. `make domains` writes the files; a new station of
/// `stations.json` needs its slug here, which the test `every_station_has_a_domain_file` says.
///
/// The files are in the binary, like `stations.json`: a deployment never depends on OpenSkiData
/// being up. On 2026-12-16 the eleven files weigh 490 kB, 144 kB once compressed.
const DOMAINS: &[(&str, &str)] = embedded_domains![
    "ax-3-domaines",
    "baqueira-beret",
    "cauterets",
    "gourette",
    "grand-tourmalet",
    "la-pierre-saint-martin",
    "les-angles",
    "luz-ardiden",
    "peyragudes",
    "piau-engaly",
    "saint-lary",
];

/// Text of the domain file of a station, if it has one.
pub(crate) fn domain_json(slug: &str) -> Option<&'static str> {
    DOMAINS
        .iter()
        .find(|(station, _)| *station == slug)
        .map(|(_, json)| *json)
}

/// The JSON text of a domain file, sent as it is.
type DomainJson = ([(header::HeaderName, &'static str); 1], &'static str);

/// Pistes and lifts of a station, for its page: /api/pistes/{slug}. An unknown slug answers 404.
///
/// The answer is the embedded file: no other service is asked and nothing is computed. It
/// changes with a deployment only, so a browser may keep it a day and the Worker does not store
/// it in its cache.
pub(crate) async fn ski_domain(Path(slug): Path<String>) -> Result<Cached<DomainJson>, StatusCode> {
    let json = domain_json(&slug).ok_or(StatusCode::NOT_FOUND)?;
    Ok(cached(
        CACHE_DAY,
        ([(header::CONTENT_TYPE, "application/json")], json),
    ))
}

#[cfg(test)]
mod tests {
    use super::{DOMAINS, SkiDomain, WayCategory, domain_json};
    use crate::stations::STATIONS;

    #[test]
    fn every_station_has_a_domain_file() {
        for station in STATIONS.iter() {
            assert!(
                domain_json(&station.slug).is_some(),
                "no domain file for {}: run `make domains`, then add the slug to DOMAINS",
                station.slug
            );
        }
        assert_eq!(
            DOMAINS.len(),
            STATIONS.len(),
            "a domain file is embedded for a slug that is not a station"
        );
        assert!(domain_json("unknown").is_none());
    }

    #[test]
    fn every_domain_file_holds_pistes_and_lifts_with_their_lines() {
        for (slug, json) in DOMAINS {
            let domain: SkiDomain = serde_json::from_str(json)
                .unwrap_or_else(|error| panic!("should parse the domain of {slug}: {error}"));

            assert!(
                domain.km.contains_key(&WayCategory::Lift),
                "no lift for {slug}"
            );
            assert!(
                domain.km.keys().any(|kind| *kind != WayCategory::Lift),
                "no piste for {slug}"
            );
            for way in &domain.ways {
                assert!(way.line.len() >= 2, "a way of {slug} is not a line");
                assert!(
                    domain.km.contains_key(&way.category),
                    "a category of {slug} has ways and no length"
                );
                assert_ne!(way.name.as_deref(), Some(""), "empty name in {slug}");
                for [longitude, latitude] in &way.line {
                    assert!(
                        (-180.0..=180.0).contains(longitude) && (-90.0..=90.0).contains(latitude),
                        "point out of bounds in {slug}"
                    );
                }
            }
        }
    }
}
