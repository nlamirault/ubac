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
//! The header of a station page shows the key figures of a file, which the server reads when it
//! writes the page: see [`domain_summary`].
use crate::cache::{CACHE_DAY, Cached, cached};
use crate::upstream::{Upstream, journal};
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;
use ubac_core::domain::{DumpTime, WayCategory};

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

/// What a station page shows of a domain file: the kilometres and the key figures of its
/// header, and the date of the dump under its domain, without the ways. The lines of the ways are most of a file and are skipped as they are read,
/// so nothing of them is kept in memory.
#[derive(Debug, Default, Deserialize, PartialEq)]
pub(crate) struct DomainSummary {
    /// Kilometres of ways of each category.
    km: BTreeMap<WayCategory, f64>,
    /// Altitude of the lowest point of the pistes, in metres.
    #[serde(default)]
    pub(crate) bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres.
    #[serde(default)]
    pub(crate) top_m: Option<i32>,
    /// Number of lifts in operation.
    #[serde(default)]
    pub(crate) lifts: Option<u32>,
    /// When OpenSkiData finished building the dump the file was written from. `None` for a file
    /// that holds no date: the page then names the source of the domain without one.
    #[serde(default)]
    pub(crate) dump_built_at: Option<DumpTime>,
}

impl DomainSummary {
    /// Kilometres of ways of each category, the lifts among them: the lengths the bar of the
    /// piste colours is drawn from.
    pub(crate) const fn km(&self) -> &BTreeMap<WayCategory, f64> {
        &self.km
    }

    /// Kilometres of pistes, the lifts left out. `None` for a domain without a piste.
    pub(crate) fn piste_km(&self) -> Option<f64> {
        let mut pistes = self
            .km
            .iter()
            .filter(|(category, _)| **category != WayCategory::Lift)
            .map(|(_, km)| *km)
            .peekable();
        pistes.peek().is_some().then(|| pistes.sum())
    }
}

/// The summary of `json`, the text of a domain file.
fn summary_of(json: &str) -> serde_json::Result<DomainSummary> {
    serde_json::from_str(json)
}

/// The key figures of the domain of a station, read from its embedded file. `None` for a
/// station without a file, and for a file that cannot be read, which the tests refuse: the page
/// then has no figure, and never a wrong one.
pub(crate) fn domain_summary(slug: &str) -> Option<DomainSummary> {
    summary_of(domain_json(slug)?)
        .inspect_err(|error| journal(&format!("domain file of {slug}: {error}")))
        .ok()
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

/// The key figures of the domain of the station `slug`: read from its embedded file when it has
/// one, and otherwise from the file kept where `domains` says, which is one read of it per
/// call. `Ok(None)` for a station without a file, and for a file whose text cannot be read as a
/// domain: the page then has no figure, and never a wrong one. An error when the place the
/// files are kept in did not answer.
pub(crate) async fn stored_summary(
    domains: &DomainFiles,
    slug: &str,
) -> Result<Option<DomainSummary>, DomainFileError> {
    if domain_json(slug).is_some() {
        return Ok(domain_summary(slug));
    }
    if !well_formed(slug) {
        return Ok(None);
    }
    Ok(domains.read(slug).await?.and_then(|json| {
        summary_of(&json)
            .inspect_err(|error| journal(&format!("domain file of {slug}: {error}")))
            .ok()
    }))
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
    use super::{DOMAINS, DomainSummary, domain_json, domain_summary, summary_of};
    use ubac_core::domain::{SkiDomain, WayCategory};
    use ubac_core::stations::FIRST_STATIONS;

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

    // Issue #62, on the files of the dump of 2026-12-17. Wikipedia gives Gourette from 1 350 m
    // to 2 450 m with 12 lifts, and Baqueira Beret from 1 500 m to 2 610 m with 36 lifts.
    #[test]
    fn summary_of_a_domain_file_holds_its_key_figures_without_its_ways() {
        let gourette = domain_summary("gourette").expect("should read the file");
        let baqueira = domain_summary("baqueira-beret").expect("should read the file");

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
        assert_eq!(domain_summary("unknown"), None);
    }

    // The summary is the same reading of the file as the whole domain, for every station: no
    // figure of the header differs from the file the page serves.
    #[test]
    fn every_summary_agrees_with_its_domain_file() {
        for (slug, json) in DOMAINS {
            let domain: SkiDomain = serde_json::from_str(json).expect("should parse");
            let summary = domain_summary(slug).expect("should read the summary");
            let figures = domain.key_figures();

            assert_eq!(
                (summary.bottom_m, summary.top_m, summary.lifts),
                (figures.bottom_m, figures.top_m, figures.lifts),
                "{slug}"
            );
            assert_eq!(summary.km, domain.km, "{slug}");
            assert_eq!(summary.dump_built_at, domain.dump_built_at, "{slug}");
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

    // A file written before the key figures existed, and a domain of lifts alone.
    #[test]
    fn summary_of_an_old_file_has_no_figure_and_no_piste_has_no_length() {
        let old = summary_of(r#"{"km":{"easy":1.25,"autre":0.5,"remontee":3},"ways":[]}"#)
            .expect("should read an old file");
        let lifts_only = summary_of(r#"{"km":{"remontee":3},"ways":[]}"#).expect("should read");

        assert_eq!((old.bottom_m, old.top_m, old.lifts), (None, None, None));
        assert_eq!(old.dump_built_at, None);
        assert_eq!(old.piste_km(), Some(1.75));
        assert_eq!(lifts_only.piste_km(), None);
        assert_eq!(DomainSummary::default().piste_km(), None);
        assert!(summary_of("not JSON").is_err());
    }

    // Issue #64, on the files of the dump whose `metadata.json` gave
    // `"finishedAt": "2026-12-16T23:43:57.227Z"` on 2026-12-17. Every file of one generation
    // comes from one dump, so they all hold the same date; and a date that is no UTC time
    // refuses the whole summary, so the page shows no figure rather than a wrong date.
    #[test]
    fn every_domain_file_is_dated_by_the_same_dump() {
        let dates: Vec<Option<String>> = DOMAINS
            .iter()
            .map(|(slug, _)| {
                domain_summary(slug)
                    .expect("should read the summary")
                    .dump_built_at
                    .map(|built_at| built_at.utc_day().to_owned())
            })
            .collect();

        assert!(dates[0].is_some(), "the domain files hold no date");
        assert!(dates.iter().all(|date| *date == dates[0]), "{dates:?}");
        assert!(summary_of(r#"{"km":{},"dump_built_at":"yesterday","ways":[]}"#).is_err());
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
