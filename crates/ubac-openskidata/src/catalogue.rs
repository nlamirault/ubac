// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The catalogue of the stations of a set of countries, from the ski areas of the OpenSkiData
//! dump: `make stations`. It writes one file per country, `data/stations/{country}.json`, and
//! the lock of the slugs, `data/slugs.json`.
//!
//! A ski area becomes a station when it is in operation, has a name (the first one, when the
//! dump gives several joined by commas), the `downhill` activity,
//! at least one downhill run and one lift in its statistics, and a source no other ski area
//! has: the `ski_area` of a station must name exactly one ski area. The stations come from
//! `ski_areas.geojson` alone.
//!
//! Each station then gets the figures of its domain, which the station page and the forecast
//! read instead of the domain file (issue #101): the kilometres by category, the altitudes of
//! the bottom and of the top of the pistes, the number of lifts and the build time of the dump.
//! They are computed from the runs and the lifts by the code that writes the domain files, never
//! from the statistics of the ski area, which count otherwise: see [`with_domain_figures`].
//!
//! The name of a station is the one of the dump, unless [`COMMON_NAMES`] gives the shorter name
//! skiers use for its ski area.
//!
//! A slug is a public address and never changes once given: `data/slugs.json` keeps the slug of
//! each source, and a ski area that has a source of the lock keeps the slug of that source.
use super::{DumpError, SKI_AREAS, SKIMAP_SOURCE, Source, domain_of_each, for_each_feature};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use ubac_core::domain::{DumpTime, SkiDomain, WayCategory};
use ubac_core::stations::Station;

/// The countries of Europe a ski area is looked for in, by ISO 3166-1 alpha-2 code. Russia,
/// Turkey and the Caucasus are left out.
pub const EUROPE: [&str; 43] = [
    "AD", "AL", "AT", "BA", "BE", "BG", "BY", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR",
    "GB", "GR", "HR", "HU", "IE", "IS", "IT", "LI", "LT", "LU", "LV", "MD", "ME", "MK", "NL", "NO",
    "PL", "PT", "RO", "RS", "SE", "SI", "SK", "UA", "XK", "SM", "MC",
];

/// The common name of a ski area whose name in the dump is not the one skiers use, by a source
/// of the ski area, written as the lock `data/slugs.json` writes it.
///
/// The dump takes the `name` of OpenStreetMap, often the official name of the resort with a
/// generic prefix: "Estación de Esquí y Montaña de Sierra Nevada" for Sierra Nevada, "Estació
/// d'esquí de Port-Ainé" for Port Ainé, "Aramón Cerler" for Cerler, after the group that runs it.
/// The name here replaces it before the slug of a new ski area is made from it, so a new run of
/// `make stations` keeps it. Each one gives the slug its ski area holds in the lock (issue #92).
/// "Santa Inés" takes back the accent the dump leaves out: the Spanish Wikipedia writes "puerto
/// de Santa Inés" (article "Vinuesa", read on 2026-12-21).
const COMMON_NAMES: [(&str, &str); 14] = [
    ("openstreetmap:relation/1462651", "Valgrande-Pajares"),
    ("openstreetmap:relation/2641663", "Alto Campoo"),
    ("openstreetmap:relation/2924735", "Baqueira Beret"),
    ("openstreetmap:relation/2927134", "Cerler"),
    ("openstreetmap:relation/3545062", "Santa Inés"),
    ("openstreetmap:relation/3949536", "Vall de Núria"),
    ("openstreetmap:relation/4638625", "Port Ainé"),
    ("openstreetmap:relation/6134892", "Valdesquí"),
    ("openstreetmap:relation/7811657", "Vallter 2000"),
    ("openstreetmap:way/13424356", "Fuentes de Invierno"),
    ("openstreetmap:way/200619909", "Manzaneda"),
    ("openstreetmap:way/654498540", "Sierra Nevada"),
    ("openstreetmap:way/738136889", "Port del Comte"),
    ("openstreetmap:way/843625525", "Valdezcaray"),
];

/// The common name [`COMMON_NAMES`] gives a ski area with these sources, if any.
fn common_name(sources: &[Source]) -> Option<&'static str> {
    sources.iter().find_map(|source| {
        let reference = reference(source);
        COMMON_NAMES
            .iter()
            .find_map(|&(known, name)| (known == reference).then_some(name))
    })
}

/// A station of a catalogue file, in the shape of a station of `data/stations.json` with the
/// region and the figures of its domain added.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CatalogueStation {
    /// Stable address of the station.
    pub slug: String,
    /// Name of the ski area in the dump.
    pub nom: String,
    /// ISO 3166-1 alpha-2 code of the country most of its places are in.
    pub pays: String,
    /// ISO 3166-2 code of the subdivision most of its places of that country are in: `FR-64`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Latitude of the ski area, in degrees, to three decimals.
    pub lat: f64,
    /// Longitude of the ski area, in degrees, to three decimals.
    pub lon: f64,
    /// Reference altitude in metres: halfway between the lowest and the highest of its runs.
    pub alt: u32,
    /// The source that names the ski area: `openstreetmap:relation/4631854`.
    pub ski_area: String,
    /// Kilometres of ways of each category of its domain. This member and the four after it
    /// are the figures of its domain file, in the order of that file, computed the same way
    /// ([`with_domain_figures`]): the station page and the forecast read them here and never
    /// the domain file (issue #101). Each one is left out when it is not known, all of them for
    /// a ski area without a domain.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub km: BTreeMap<WayCategory, f64>,
    /// Altitude of the lowest point of the pistes, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_m: Option<i32>,
    /// Number of lifts in operation, a lift drawn as several ways counted once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifts: Option<u32>,
    /// When OpenSkiData finished building the dump the figures come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dump_built_at: Option<DumpTime>,
}

impl CatalogueStation {
    /// The station of the site this line of the catalogue describes.
    pub(crate) fn station(&self) -> Station {
        Station {
            slug: self.slug.clone(),
            nom: self.nom.clone(),
            pays: self.pays.clone(),
            lat: self.lat,
            lon: self.lon,
            alt: self.alt,
            region: self.region.clone(),
            ski_area: Some(self.ski_area.clone()),
            km: self.km.clone(),
            bottom_m: self.bottom_m,
            top_m: self.top_m,
            lifts: self.lifts,
            dump_built_at: self.dump_built_at.clone(),
        }
    }

    /// Writes the figures of `domain` into the station, dated by `built_at`.
    fn set_domain_figures(&mut self, domain: &SkiDomain, built_at: Option<&DumpTime>) {
        let figures = domain.figures();
        self.km = figures.km;
        self.bottom_m = figures.bottom_m;
        self.top_m = figures.top_m;
        self.lifts = figures.lifts;
        self.dump_built_at = built_at.cloned();
    }
}

/// Writes into each station of `stations` the figures of its domain, from the three files of one
/// build of the dump, dated by `built_at`, the build time of that dump. The domain is the one
/// [`domain_of_each`] gives the domain file of the station, so a station and its file hold the
/// same figures when they are written from the same dump.
///
/// A station whose ski area lacks a piste or a lift in operation has no domain file: it keeps
/// its place in the catalogue, without figures, and is returned with the reason.
///
/// # Errors
///
/// When a file of the dump cannot be read, and when a station does not name exactly one ski
/// area of the dump: the catalogue was written from another dump.
pub(crate) fn with_domain_figures<'a>(
    stations: impl IntoIterator<Item = &'a mut CatalogueStation>,
    ski_areas: impl Read,
    runs: impl Read,
    lifts: impl Read,
    built_at: Option<&DumpTime>,
) -> Result<Vec<String>, DumpError> {
    let mut stations: Vec<&mut CatalogueStation> = stations.into_iter().collect();
    let listed: Vec<Station> = stations.iter().map(|station| station.station()).collect();
    // One reading of the runs and the lifts for every station: the runs alone weigh 867 MB once
    // decompressed.
    let domains = domain_of_each(ski_areas, runs, lifts, &listed)?;
    let mut without = Vec::new();
    for (station, (_, domain)) in stations.iter_mut().zip(domains) {
        match domain {
            Ok(domain) => station.set_domain_figures(&domain, built_at),
            Err(error) => without.push(error.to_string()),
        }
    }
    Ok(without)
}

/// Why a ski area that passed the filter is not a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skipped {
    /// Each of its sources is also a source of another ski area, or it has none.
    NoOwnSource,
    /// The dump gives no elevation for it.
    NoElevation,
    /// It has no position.
    NoPosition,
    /// Its name gives an empty slug.
    NoSlug,
}

/// What the dump gives for a set of countries.
#[derive(Debug, Default)]
pub struct Catalogue {
    /// The stations of each country, sorted by slug.
    pub stations: BTreeMap<String, Vec<CatalogueStation>>,
    /// The slug of each source: the lock given, with the new stations added.
    pub slugs: BTreeMap<String, String>,
    /// The ski areas left out after the filter, by name.
    pub skipped: Vec<(String, Skipped)>,
    /// Why each station without figures has none: its ski area lacks a piste or a lift in
    /// operation, so it has no domain file either.
    pub without_figures: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AreaFeature {
    geometry: Option<AreaGeometry>,
    properties: AreaProperties,
}

/// A point, a polygon or a multipolygon: the nesting of `coordinates` is not known in advance.
#[derive(Debug, Deserialize)]
struct AreaGeometry {
    coordinates: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct AreaProperties {
    name: Option<String>,
    activities: Option<Vec<String>>,
    status: Option<String>,
    places: Option<Vec<Place>>,
    sources: Vec<Source>,
    statistics: Option<Statistics>,
}

#[derive(Debug, Deserialize)]
struct Place {
    #[serde(rename = "iso3166_1Alpha2")]
    country: Option<String>,
    #[serde(rename = "iso3166_2")]
    region: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Statistics {
    #[serde(rename = "minElevation")]
    min_elevation: Option<f64>,
    #[serde(rename = "maxElevation")]
    max_elevation: Option<f64>,
    #[serde(default)]
    runs: RunStatistics,
    #[serde(default)]
    lifts: LiftStatistics,
}

#[derive(Debug, Default, Deserialize)]
struct RunStatistics {
    #[serde(rename = "minElevation")]
    min_elevation: Option<f64>,
    #[serde(rename = "maxElevation")]
    max_elevation: Option<f64>,
    #[serde(rename = "byActivity", default)]
    by_activity: BTreeMap<String, ActivityStatistics>,
}

#[derive(Debug, Default, Deserialize)]
struct ActivityStatistics {
    #[serde(rename = "byDifficulty", default)]
    by_difficulty: BTreeMap<String, Length>,
}

#[derive(Debug, Deserialize)]
struct Length {
    #[serde(rename = "lengthInKm", default)]
    km: f64,
}

#[derive(Debug, Default, Deserialize)]
struct LiftStatistics {
    #[serde(rename = "byType", default)]
    by_type: BTreeMap<String, Count>,
}

#[derive(Debug, Deserialize)]
struct Count {
    #[serde(default)]
    count: u32,
}

impl Statistics {
    /// Kilometres of downhill runs.
    fn downhill_km(&self) -> f64 {
        self.runs.by_activity.get("downhill").map_or(0.0, |runs| {
            runs.by_difficulty.values().map(|length| length.km).sum()
        })
    }

    fn lifts(&self) -> u32 {
        self.lifts.by_type.values().map(|kind| kind.count).sum()
    }

    /// Halfway between the bottom and the top of the runs, or of the whole ski area when the
    /// runs have no elevation.
    fn reference_altitude(&self) -> Option<u32> {
        let (bottom, top) = match (self.runs.min_elevation, self.runs.max_elevation) {
            (Some(bottom), Some(top)) => (bottom, top),
            _ => (self.min_elevation?, self.max_elevation?),
        };
        let middle = f64::midpoint(bottom, top).round();
        // Whole metres between the Dead Sea and Everest: the cast is exact.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked to be within 0 and 9000"
        )]
        (0.0..=9000.0).contains(&middle).then_some(middle as u32)
    }
}

/// The value that comes most often, and the smallest of those that tie.
fn most_frequent<'a>(values: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    let most = counts.values().copied().max()?;
    counts
        .into_iter()
        .find_map(|(value, count)| (count == most).then_some(value))
}

/// The centre of the box around every `[longitude, latitude]` of a GeoJSON `coordinates`.
fn centre(coordinates: &serde_json::Value) -> Option<[f64; 2]> {
    fn visit(value: &serde_json::Value, bounds: &mut Option<[f64; 4]>) {
        let Some(items) = value.as_array() else {
            return;
        };
        if let [lon, lat, ..] = items.as_slice()
            && let (Some(lon), Some(lat)) = (lon.as_f64(), lat.as_f64())
        {
            let [west, south, east, north] = bounds.get_or_insert([lon, lat, lon, lat]);
            *west = west.min(lon);
            *south = south.min(lat);
            *east = east.max(lon);
            *north = north.max(lat);
        } else {
            for item in items {
                visit(item, bounds);
            }
        }
    }
    let mut bounds = None;
    visit(coordinates, &mut bounds);
    bounds
        .map(|[west, south, east, north]| [f64::midpoint(west, east), f64::midpoint(south, north)])
}

/// A coordinate to three decimals, about a hundred metres: what the forecast is asked with.
fn three_decimals(degrees: f64) -> f64 {
    (degrees * 1000.0).round() / 1000.0
}

/// The slug of a name: its ASCII transliteration in lowercase, every run of other characters
/// turned into one hyphen. "Alpe d'Huez Grand Domaine" gives `alpe-d-huez-grand-domaine`.
pub(crate) fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    for character in deunicode::deunicode(name).chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(slug.trim_end_matches('-').len());
    slug
}

/// Rank of a source when a ski area has several of its own: an OpenStreetMap relation, then an
/// OpenStreetMap way, then Skimap.org.
fn source_rank(source: &Source) -> u8 {
    match (source.kind.as_str(), source.id.starts_with("relation/")) {
        ("openstreetmap", true) => 0,
        ("openstreetmap", false) => 1,
        _ => 2,
    }
}

fn reference(source: &Source) -> String {
    format!("{}:{}", source.kind, source.id)
}

/// A ski area that passed the filter, before it has a slug.
struct Candidate {
    station: CatalogueStation,
    /// Every source of the ski area, as the lock writes them.
    references: Vec<String>,
    km: f64,
}

/// The stations of `countries` in the ski areas file, with the slugs of `lock` kept.
pub(crate) fn catalogue(
    ski_areas: impl Read,
    countries: &[&str],
    lock: &BTreeMap<String, String>,
) -> Result<Catalogue, DumpError> {
    let mut uses: HashMap<String, u32> = HashMap::new();
    let mut kept = Vec::new();
    for_each_feature(SKI_AREAS, ski_areas, |area: AreaFeature| {
        for source in &area.properties.sources {
            *uses.entry(reference(source)).or_default() += 1;
        }
        let properties = &area.properties;
        let statistics = properties.statistics.as_ref();
        let wanted = properties.status.as_deref() == Some(super::OPERATING)
            && properties
                .activities
                .as_ref()
                .is_some_and(|activities| activities.iter().any(|activity| activity == "downhill"))
            && properties.name.as_ref().is_some_and(|name| {
                name.split(',')
                    .next()
                    .is_some_and(|first| !first.trim().is_empty())
            })
            && statistics
                .is_some_and(|statistics| statistics.downhill_km() > 0.0 && statistics.lifts() > 0);
        if wanted {
            kept.push(area);
        }
    })?;

    let mut result = Catalogue {
        slugs: lock.clone(),
        ..Catalogue::default()
    };
    let mut candidates = Vec::new();
    for area in kept {
        let AreaProperties {
            name,
            places,
            mut sources,
            statistics,
            ..
        } = area.properties;
        // The dump joins the names of a ski area in several languages with a comma: "Les
        // Angles, Els Angles". The first one is the local name.
        let name = name.unwrap_or_default();
        let name = name.split(',').next().unwrap_or_default().trim().to_owned();
        let name = common_name(&sources).map_or(name, str::to_owned);
        let places = places.unwrap_or_default();
        let statistics = statistics.unwrap_or_default();
        let Some(country) = most_frequent(places.iter().filter_map(|p| p.country.as_deref()))
        else {
            continue;
        };
        if !countries.contains(&country) {
            continue;
        }
        let region = most_frequent(
            places
                .iter()
                .filter(|place| place.country.as_deref() == Some(country))
                .filter_map(|place| place.region.as_deref()),
        );
        sources.sort_by(|a, b| (source_rank(a), &a.id).cmp(&(source_rank(b), &b.id)));
        let Some(own) = sources
            .iter()
            .filter(|source| matches!(source.kind.as_str(), "openstreetmap" | SKIMAP_SOURCE))
            .map(reference)
            .find(|reference| uses.get(reference) == Some(&1))
        else {
            result.skipped.push((name, Skipped::NoOwnSource));
            continue;
        };
        let Some(alt) = statistics.reference_altitude() else {
            result.skipped.push((name, Skipped::NoElevation));
            continue;
        };
        let Some([lon, lat]) = area
            .geometry
            .as_ref()
            .and_then(|geometry| centre(&geometry.coordinates))
        else {
            result.skipped.push((name, Skipped::NoPosition));
            continue;
        };
        candidates.push(Candidate {
            station: CatalogueStation {
                slug: String::new(),
                nom: name,
                pays: country.to_owned(),
                region: region.map(str::to_owned),
                lat: three_decimals(lat),
                lon: three_decimals(lon),
                alt,
                ski_area: own,
                // Written by `with_domain_figures`, which reads the runs and the lifts.
                km: BTreeMap::new(),
                bottom_m: None,
                top_m: None,
                lifts: None,
                dump_built_at: None,
            },
            references: sources.iter().map(reference).collect(),
            km: statistics.downhill_km(),
        });
    }

    // The largest ski area first: of two with the same name, it takes the slug without a suffix.
    // The source settles the order of two of the same size, so the dump may come in any order.
    candidates.sort_by(|a, b| {
        b.km.total_cmp(&a.km)
            .then_with(|| a.station.ski_area.cmp(&b.station.ski_area))
    });
    // A slug of the lock stays taken, even when its ski area left the dump.
    let mut taken: BTreeSet<String> = lock.values().cloned().collect();
    let mut given: BTreeSet<String> = BTreeSet::new();
    for mut candidate in candidates {
        let locked = core::iter::once(&candidate.station.ski_area)
            .chain(&candidate.references)
            .find_map(|reference| lock.get(reference))
            // Two ski areas that each hold a source of one slug: the first keeps it.
            .filter(|slug| !given.contains(*slug));
        let slug = if let Some(slug) = locked {
            slug.clone()
        } else {
            let base = slug_of(&candidate.station.nom);
            if base.is_empty() {
                result
                    .skipped
                    .push((candidate.station.nom, Skipped::NoSlug));
                continue;
            }
            let country = candidate.station.pays.to_ascii_lowercase();
            // A slug of digits only would read as an old `/station/{n}` address.
            let plain = (!base.bytes().all(|byte| byte.is_ascii_digit())).then(|| base.clone());
            let suffixed = core::iter::once(format!("{base}-{country}"))
                .chain((2..).map(|n| format!("{base}-{country}-{n}")));
            let Some(slug) = plain
                .into_iter()
                .chain(suffixed)
                .find(|slug| !taken.contains(slug))
            else {
                continue;
            };
            slug
        };
        taken.insert(slug.clone());
        given.insert(slug.clone());
        result
            .slugs
            .insert(candidate.station.ski_area.clone(), slug.clone());
        candidate.station.slug = slug;
        result
            .stations
            .entry(candidate.station.pays.clone())
            .or_default()
            .push(candidate.station);
    }
    for stations in result.stations.values_mut() {
        stations.sort_by(|a, b| a.slug.cmp(&b.slug));
    }
    result.skipped.sort();
    Ok(result)
}

/// The text of a catalogue file: a JSON array with one station per line, so that a station that
/// comes or goes is one line of a diff.
pub(crate) fn catalogue_file(stations: &[CatalogueStation]) -> serde_json::Result<String> {
    let lines = stations
        .iter()
        .map(|station| serde_json::to_string(station).map(|line| format!("  {line}")))
        .collect::<serde_json::Result<Vec<_>>>()?;
    Ok(format!("[\n{}\n]\n", lines.join(",\n")))
}

#[cfg(test)]
mod tests {
    use super::{COMMON_NAMES, Catalogue, Skipped, catalogue, catalogue_file, slug_of};
    use std::collections::BTreeMap;
    use ubac_core::stations::FIRST_STATIONS;

    /// The lock of the slugs of the repository, as `make stations` last wrote it.
    const LOCK: &str = include_str!("../../../data/slugs.json");

    /// A ski area in operation with 10 km of downhill runs between 1000 m and 2000 m and one
    /// lift, whose other members are `members`.
    fn area(name: &str, country: &str, source: &str, km: f64, members: &str) -> String {
        format!(
            r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[6.12345,45.6789]}},
            "properties":{{"name":"{name}","activities":["downhill"],"status":"operating",
            "places":[{{"iso3166_1Alpha2":"{country}","iso3166_2":"{country}-01"}}],
            "sources":[{{"type":"openstreetmap","id":"{source}"}}],
            "statistics":{{"runs":{{"minElevation":1000,"maxElevation":2000,"byActivity":
            {{"downhill":{{"byDifficulty":{{"easy":{{"lengthInKm":{km}}}}}}}}}}},
            "lifts":{{"byType":{{"chair_lift":{{"count":1}}}}}}}}{members}}}}}"#
        )
    }

    fn read(areas: &[String], lock: &[(&str, &str)]) -> Catalogue {
        let dump = format!(
            r#"{{"type":"FeatureCollection","features":[{}]}}"#,
            areas.join(",")
        );
        let lock: BTreeMap<String, String> = lock
            .iter()
            .map(|(source, slug)| ((*source).to_owned(), (*slug).to_owned()))
            .collect();
        catalogue(dump.as_bytes(), &["FR", "ES"], &lock).expect("should read the ski areas")
    }

    fn slugs(catalogue: &Catalogue, country: &str) -> Vec<String> {
        catalogue
            .stations
            .get(country)
            .map_or_else(Vec::new, |stations| {
                stations
                    .iter()
                    .map(|station| station.slug.clone())
                    .collect()
            })
    }

    #[test]
    fn slug_is_the_ascii_name_in_lowercase_with_hyphens() {
        assert_eq!(
            slug_of("Alpe d'Huez Grand Domaine"),
            "alpe-d-huez-grand-domaine"
        );
        assert_eq!(
            slug_of("  Saint-Lary (Pla d'Adet) "),
            "saint-lary-pla-d-adet"
        );
        assert_eq!(slug_of("Буковель"), "bukovel");
        assert_eq!(slug_of("Kožuf"), "kozuf");
        assert_eq!(slug_of("???"), "");
    }

    #[test]
    fn ski_area_becomes_a_station_of_its_country() {
        let found = read(&[area("Gourette", "FR", "relation/1", 10.0, "")], &[]);
        let station = &found.stations["FR"][0];
        assert_eq!(station.slug, "gourette");
        let several = read(
            &[area("Les Angles, Els Angles", "FR", "relation/1", 10.0, "")],
            &[],
        );
        assert_eq!(several.stations["FR"][0].nom, "Les Angles");
        assert_eq!(several.stations["FR"][0].slug, "les-angles");
        assert_eq!(station.pays, "FR");
        assert_eq!(station.region.as_deref(), Some("FR-01"));
        assert_eq!(
            (station.lat, station.lon, station.alt),
            (45.679, 6.123, 1500)
        );
        assert_eq!(station.ski_area, "openstreetmap:relation/1");
        assert_eq!(found.slugs["openstreetmap:relation/1"], "gourette");
    }

    // Issue #92: the common name replaces the official one of the dump, and a ski area the lock
    // does not know yet takes its slug from the common name.
    #[test]
    fn common_name_replaces_the_name_of_the_dump() {
        let port_aine = area(
            "Estació d'esquí de Port-Ainé, Port Ainé",
            "ES",
            "relation/4638625",
            10.0,
            "",
        );
        let other = area("Estació d'esquí de Tavascan", "ES", "relation/1", 10.0, "");

        let found = read(&[port_aine, other], &[]);

        let stations: Vec<(&str, &str)> = found.stations["ES"]
            .iter()
            .map(|station| (station.slug.as_str(), station.nom.as_str()))
            .collect();
        assert_eq!(
            stations,
            [
                ("estacio-d-esqui-de-tavascan", "Estació d'esquí de Tavascan"),
                ("port-aine", "Port Ainé"),
            ]
        );
        assert_eq!(found.slugs["openstreetmap:relation/4638625"], "port-aine");
    }

    // A slug is the address a skier types: the common name of a ski area must give the slug the
    // lock keeps for it, and agree with the station written by hand for the same ski area.
    #[test]
    fn every_common_name_gives_the_slug_of_its_ski_area() {
        let lock: BTreeMap<String, String> =
            serde_json::from_str(LOCK).expect("should parse data/slugs.json");

        for (source, name) in COMMON_NAMES {
            assert_eq!(
                lock.get(source).map(String::as_str),
                Some(slug_of(name).as_str()),
                "slug of {name} ({source})"
            );
            if let Some(first) = FIRST_STATIONS
                .iter()
                .find(|station| station.ski_area.as_deref() == Some(source))
            {
                assert_eq!(first.nom, name, "name of {source}");
            }
        }
    }

    #[test]
    fn ski_area_out_of_the_filter_is_left_out() {
        let nordic =
            area("Nordic", "FR", "relation/1", 10.0, "").replace("downhill\"]", "nordic\"]");
        let closed = area("Closed", "FR", "relation/2", 10.0, "").replace("operating", "abandoned");
        let elsewhere = area("Elsewhere", "US", "relation/3", 10.0, "");
        let no_run = area("No run", "FR", "relation/4", 0.0, "");
        let found = read(&[nordic, closed, elsewhere, no_run], &[]);
        assert!(found.stations.is_empty(), "{:?}", found.stations);
        assert!(found.skipped.is_empty(), "{:?}", found.skipped);
    }

    #[test]
    fn largest_of_two_ski_areas_of_one_name_takes_the_plain_slug() {
        let found = read(
            &[
                area("Le Collet", "FR", "relation/1", 5.0, ""),
                area("Le Collet", "ES", "relation/2", 50.0, ""),
                area("Le Collet", "FR", "relation/3", 1.0, ""),
            ],
            &[],
        );
        assert_eq!(slugs(&found, "ES"), ["le-collet"]);
        assert_eq!(slugs(&found, "FR"), ["le-collet-fr", "le-collet-fr-2"]);
    }

    #[test]
    fn slug_of_the_lock_is_kept_and_stays_taken() {
        let found = read(
            &[
                area("Saint-Lary-Soulan", "FR", "relation/1", 10.0, ""),
                area("Gone", "FR", "relation/2", 10.0, ""),
            ],
            &[
                ("openstreetmap:relation/1", "saint-lary"),
                ("openstreetmap:relation/9", "gone"),
            ],
        );
        assert_eq!(slugs(&found, "FR"), ["gone-fr", "saint-lary"]);
        assert_eq!(found.slugs["openstreetmap:relation/9"], "gone");
    }

    #[test]
    fn ski_area_without_a_source_of_its_own_is_skipped_and_named() {
        let found = read(
            &[
                area("One", "FR", "relation/1", 10.0, ""),
                area("Two", "FR", "relation/1", 10.0, ""),
            ],
            &[],
        );
        assert!(found.stations.is_empty());
        assert_eq!(
            found.skipped,
            [
                ("One".to_owned(), Skipped::NoOwnSource),
                ("Two".to_owned(), Skipped::NoOwnSource)
            ]
        );
    }

    #[test]
    fn catalogue_file_has_one_station_per_line() {
        let found = read(
            &[
                area("A", "FR", "relation/1", 10.0, ""),
                area("B", "FR", "relation/2", 10.0, ""),
            ],
            &[],
        );
        let text = catalogue_file(&found.stations["FR"]).expect("should write the file");
        assert_eq!(text.lines().count(), 4);
        assert!(text.starts_with("[\n  {\"slug\":\"a\",\"nom\":\"A\",\"pays\":\"FR\""));
        let read: Vec<serde_json::Value> = serde_json::from_str(&text).expect("should be JSON");
        assert_eq!(read.len(), 2);
    }
}
