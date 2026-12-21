// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The ski domain of a station: its pistes and lifts, read from the files of `data/domains`.
//!
//! The generator (the crate `ubac-openskidata`, `make domains`) writes one file per station from the
//! daily dump of OpenSkiData, outside the server. A file is the whole answer of
//! /api/domain/{slug}: the server sends its text as it is and asks no other service.
//!
//! The types of a file (`SkiDomain` and its ways) are in `ubac_core::domain`. The files of the
//! stations of `data/stations.json` stay embedded here: this crate is the only one that serves
//! them, and the other crates that use `ubac-core` must not carry their 490 kB.
//!
//! The files of a whole continent are too many to embed (2 349 files and 31 MB for Europe on
//! 2026-12-17). `make domains-catalogue` writes them out of the repository, and a station
//! without an embedded file is read from where [`DomainFiles`] says: the R2 bucket of the
//! Worker, or a directory for the local server.
//!
//! Only the map of a station page reads a domain file, for its pistes and its lifts. The header
//! of the page and the forecast pass read the figures of the domain the station itself holds,
//! which `make stations` writes from the same computation (issue #101): a page then shows them
//! when the bucket does not answer, and a forecast pass reads nothing from it.
use crate::cache::{CACHE_DAY, Cached, cached};
use crate::upstream::{Upstream, journal};
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
};
use std::borrow::Cow;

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

/// Name of the R2 binding of the domain files in `wrangler.jsonc`.
#[cfg(target_arch = "wasm32")]
const BUCKET_BINDING: &str = "ubac_domains";

/// Where the domain file of a station without an embedded file is read from.
#[derive(Clone, Debug, Default)]
pub enum DomainFiles {
    /// Nowhere: only the stations with an embedded file have a domain.
    #[default]
    Embedded,
    /// The directory `make domains-catalogue` writes, `.cache/domains`: the file of a station is
    /// `{slug}.json`. For the local server.
    #[cfg(not(target_arch = "wasm32"))]
    Directory(std::path::PathBuf),
    /// The R2 bucket bound to the Worker as `ubac_domains`: the file of a station is the object
    /// `{slug}.json`, which `make domains-publish` sends.
    #[cfg(target_arch = "wasm32")]
    Bucket(worker::Env),
}

/// Why a domain file could not be read from where it is kept.
#[derive(Debug)]
pub(crate) struct DomainFileError(String);

impl core::fmt::Display for DomainFileError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `slug` has the form of a station slug: lowercase ASCII letters, digits and hyphens.
/// Nothing else names a file or an object, so a path such as `../secret` is never read.
fn well_formed(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

impl DomainFiles {
    /// The text of the domain file of `slug`, or `None` when there is none.
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(
        clippy::unused_async,
        reason = "same signature as the Worker, which waits for R2"
    )]
    async fn read(&self, slug: &str) -> Result<Option<String>, DomainFileError> {
        match self {
            Self::Embedded => Ok(None),
            Self::Directory(directory) => {
                let path = directory.join(format!("{slug}.json"));
                match std::fs::read_to_string(&path) {
                    Ok(text) => Ok(Some(text)),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(DomainFileError(format!("{}: {error}", path.display()))),
                }
            }
        }
    }

    /// The text of the domain file of `slug`, or `None` when there is none.
    #[cfg(target_arch = "wasm32")]
    #[worker::send]
    async fn read(&self, slug: &str) -> Result<Option<String>, DomainFileError> {
        let Self::Bucket(env) = self else {
            return Ok(None);
        };
        let key = format!("{slug}.json");
        let failed = |error: worker::Error| DomainFileError(format!("R2 object {key}: {error}"));
        let bucket = env.bucket(BUCKET_BINDING).map_err(failed)?;
        let Some(object) = bucket.get(key.as_str()).execute().await.map_err(failed)? else {
            return Ok(None);
        };
        match object.body() {
            Some(body) => body.text().await.map(Some).map_err(failed),
            None => Ok(None),
        }
    }
}

/// The JSON text of a domain file, sent as it is.
type DomainJson = ([(header::HeaderName, &'static str); 1], Cow<'static, str>);

/// Pistes and lifts of a station, for its page: /api/domain/{slug}. An unknown slug answers 404.
///
/// The answer is the embedded file when the station has one: no other service is asked and
/// nothing is computed. Otherwise it is the file kept where [`DomainFiles`] says, and a file
/// that cannot be read answers 502, which is not kept. A browser may keep the answer a day.
pub(crate) async fn ski_domain(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<DomainJson>, StatusCode> {
    let json = match domain_json(&slug) {
        Some(json) => Cow::Borrowed(json),
        None if well_formed(&slug) => upstream
            .domains
            .read(&slug)
            .await
            .map_err(|error| {
                journal(&format!("domain file of {slug}: {error}"));
                StatusCode::BAD_GATEWAY
            })?
            .map(Cow::Owned)
            .ok_or(StatusCode::NOT_FOUND)?,
        None => return Err(StatusCode::NOT_FOUND),
    };
    Ok(cached(
        CACHE_DAY,
        ([(header::CONTENT_TYPE, "application/json")], json),
    ))
}

#[cfg(test)]
mod tests {
    use super::{DOMAINS, domain_json};
    use serde_json::{Value, json};
    use ubac_core::domain::{SkiDomain, WayCategory};
    use ubac_core::stations::{FIRST_STATIONS, Station, lire_stations, station_par_slug};

    #[test]
    fn every_station_has_a_domain_file() {
        for station in FIRST_STATIONS.iter() {
            assert!(
                domain_json(&station.slug).is_some(),
                "no domain file for {}: run `make domains`, then add the slug to DOMAINS",
                station.slug
            );
        }
        assert_eq!(
            DOMAINS.len(),
            FIRST_STATIONS.len(),
            "a domain file is embedded for a slug that is not a station"
        );
        assert!(domain_json("unknown").is_none());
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

    /// What differs between the figures `station` holds and those of the domain file `json`,
    /// `None` when they are the same.
    fn disagreement(station: &Station, json: &str) -> Option<String> {
        let domain: SkiDomain = serde_json::from_str(json).expect("should parse the domain file");
        let (held, filed) = (station.domain_figures(), Some(domain.figures()));
        (held != filed).then(|| format!("the station holds {held:?}, its domain file {filed:?}"))
    }

    /// A station of the ski area of Gourette that holds `members`, those of a domain file but
    /// its identifier and its ways.
    fn gourette_holding(members: &Value) -> Station {
        let mut station = json!({
            "slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333,
            "alt": 1800, "ski_area": "openstreetmap:relation/4631854"
        });
        for (member, value) in members.as_object().expect("should be an object") {
            if member != "skimap" && member != "ways" {
                station[member] = value.clone();
            }
        }
        lire_stations(&Value::from(vec![station]).to_string())
            .expect("should read the station")
            .remove(0)
    }

    // Issue #101. A station holds the figures of its domain, which its page and its forecast
    // read in place of the file: they must be those of the file, or the header of the page
    // would not describe the map under it. Each station with an embedded file takes them from
    // its station of the catalogue, so `make stations` and `make domains` must run on the same
    // dump.
    #[test]
    fn every_station_holds_the_figures_of_its_domain_file() {
        for (slug, json) in DOMAINS {
            let station = station_par_slug(slug).expect("should be a station");

            if let Some(difference) = disagreement(station, json) {
                panic!(
                    "{slug}: run `make stations` and `make domains` on the same dump: {difference}"
                );
            }
        }
    }

    // The test above refuses a station whose figures differ from its file in any member, or
    // that holds none.
    #[test]
    fn station_whose_figures_differ_from_its_domain_file_is_refused() {
        let json = domain_json("gourette").expect("should have a domain file");
        let members: Value = serde_json::from_str(json).expect("should parse the domain file");

        assert_eq!(disagreement(&gourette_holding(&members), json), None);
        for (member, value) in [
            ("bottom_m", json!(1354)),
            ("top_m", Value::Null),
            ("lifts", json!(13)),
            ("km", json!({"easy": 9.921})),
            ("dump_built_at", json!("2026-12-17T23:43:57.227Z")),
        ] {
            let mut changed = members.clone();
            changed[member] = value;

            let difference = disagreement(&gourette_holding(&changed), json);

            assert!(difference.is_some(), "a station with another {member}");
        }
        assert!(
            disagreement(&gourette_holding(&json!({})), json).is_some(),
            "a station without figures"
        );
    }

    // Issue #62, on the files of the dump of 2026-12-17. Wikipedia gives Gourette from 1 350 m
    // to 2 450 m with 12 lifts, and Baqueira Beret from 1 500 m to 2 610 m with 36 lifts.
    #[test]
    fn domain_files_hold_the_key_figures_of_their_station() {
        let figures = |slug: &str| {
            let json = domain_json(slug).expect("should have a domain file");
            let domain: SkiDomain = serde_json::from_str(json).expect("should parse");
            domain.figures()
        };

        let (gourette, baqueira) = (figures("gourette"), figures("baqueira-beret"));

        assert_eq!(
            (gourette.bottom_m, gourette.top_m, gourette.lifts),
            (Some(1353), Some(2455), Some(12))
        );
        assert_eq!(
            (baqueira.bottom_m, baqueira.top_m, baqueira.lifts),
            (Some(1504), Some(2600), Some(36))
        );
        let pistes = gourette.piste_km().expect("should have pistes");
        assert!((29.0..30.0).contains(&pistes), "{pistes} km of pistes");
    }

    // The figures of each file are sound: the bottom under the top, and the lifts counted from
    // the lines of the lifts.
    #[test]
    fn every_domain_file_holds_sound_key_figures() {
        for (slug, json) in DOMAINS {
            let domain: SkiDomain = serde_json::from_str(json).expect("should parse");
            let figures = domain.key_figures();

            let (bottom, top) = (
                figures.bottom_m.expect("should have a bottom"),
                figures.top_m.expect("should have a top"),
            );
            assert!(
                500 < bottom && bottom < top && top < 4000,
                "{slug}: pistes from {bottom} m to {top} m"
            );
            let lifts = domain
                .ways
                .iter()
                .filter(|way| way.category == WayCategory::Lift)
                .count();
            let counted = figures.lifts.expect("should count the lifts") as usize;
            assert!(
                (1..=lifts).contains(&counted),
                "{slug}: {counted} lifts for {lifts} lines of lifts"
            );
        }
    }

    // Issue #64, on the files of the dump whose `metadata.json` gave
    // `"finishedAt": "2026-12-16T23:43:57.227Z"` on 2026-12-17. Every file of one generation
    // comes from one dump, so they all hold the same date.
    #[test]
    fn every_domain_file_is_dated_by_the_same_dump() {
        let dates: Vec<Option<String>> = DOMAINS
            .iter()
            .map(|(_, json)| {
                let domain: SkiDomain = serde_json::from_str(json).expect("should parse");
                domain
                    .dump_built_at
                    .map(|built_at| built_at.utc_day().to_owned())
            })
            .collect();

        assert!(dates[0].is_some(), "the domain files hold no date");
        assert!(dates.iter().all(|date| *date == dates[0]), "{dates:?}");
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
