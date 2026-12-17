// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The ski domain of a station: its pistes and lifts, read from the files of `data/domains`.
//!
//! The generator (the crate `ubac-openskidata`, `make domains`) writes one file per station from the
//! daily dump of OpenSkiData, outside the server. A file is the whole answer of
//! /api/domain/{slug}: the server sends its text as it is and asks no other service.
//!
//! The types of a file (`SkiDomain` and its ways) are in `ubac_core::domain`. The files stay
//! embedded here: this crate is the only one that serves them, and the other crates that use
//! `ubac-core` must not carry their 490 kB.
use crate::cache::{CACHE_DAY, Cached, cached};
use axum::{
    extract::Path,
    http::{StatusCode, header},
};
use serde::Deserialize;
use std::collections::BTreeMap;
use ubac_core::domain::WayCategory;

/// The domain files of the stations named, embedded at compile time, each with its slug.
macro_rules! embedded_domains {
    ($($slug:literal),* $(,)?) => {
        &[$(($slug, include_str!(concat!("../../../data/domains/", $slug, ".json")))),*]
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

/// The lengths of a domain file. The ways and every other field are skipped, not built: a
/// station page reads the kilometres and nothing else.
#[derive(Deserialize)]
struct Lengths {
    km: BTreeMap<WayCategory, f64>,
}

/// Kilometres of ways of each category of the domain of a station, as its file gives them.
/// `None` for a station without a file, and for a file that cannot be read: the test
/// `every_domain_file_gives_its_lengths` keeps the second from happening.
pub(crate) fn domain_km(slug: &str) -> Option<BTreeMap<WayCategory, f64>> {
    let lengths: Lengths = serde_json::from_str(domain_json(slug)?).ok()?;
    Some(lengths.km)
}

/// The JSON text of a domain file, sent as it is.
type DomainJson = ([(header::HeaderName, &'static str); 1], &'static str);

/// Pistes and lifts of a station, for its page: /api/domain/{slug}. An unknown slug answers 404.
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
    use super::{DOMAINS, domain_json, domain_km};
    use ubac_core::domain::{SkiDomain, WayCategory};
    use ubac_core::stations::STATIONS;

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

    // The station page reads the lengths alone: they are those of the whole file.
    #[test]
    fn every_domain_file_gives_its_lengths() {
        for (slug, json) in DOMAINS {
            let domain: SkiDomain = serde_json::from_str(json).expect("should parse");

            assert_eq!(domain_km(slug), Some(domain.km), "{slug}");
        }
        assert_eq!(domain_km("unknown"), None);
    }

    // Issue #55, on the files of the dump of 2026-12-16: eight ski areas have one Skimap.org
    // source, and those of Ax 3 Domaines, Les Angles and Saint-Lary have none. A station of
    // each kind keeps the page honest: one shows the link, the other shows nothing.
    #[test]
    fn domain_files_hold_the_skimap_identifier_of_the_ski_areas_that_have_one() {
        let skimap_of = |slug: &str| {
            let json = domain_json(slug).expect("should have a domain file");
            let domain: SkiDomain = serde_json::from_str(json).expect("should parse");
            domain.skimap.map(String::from)
        };

        assert_eq!(skimap_of("gourette").as_deref(), Some("863"));
        assert_eq!(skimap_of("saint-lary"), None);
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
