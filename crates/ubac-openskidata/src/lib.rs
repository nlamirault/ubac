// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Generator of the domain files of `data/domains`, from the daily dump of OpenSkiData
//! (<https://openskidata.org>): `make domains`. It runs on a developer machine, never in the
//! Worker: this crate is native only, and the site (`ubac-web`) does not depend on it.
//!
//! The dump is three GeoJSON files: the ski areas, the runs and the lifts. Each run and each lift
//! names the ski areas it belongs to, so a domain is the ways of one ski area and no longer what
//! lies within a radius. What is read here follows `openskidata-format` 16.0.0, the format the
//! dump of 2026-12-16 names in its `metadata.json`; OpenSkiData says its formats are not stable,
//! and a field that goes missing stops the generation instead of giving an empty domain.
//!
//! OpenSkiData allows an automated download "at most once per day" (openskidata.org, "Terms of
//! use", read on 2026-12-16): the dump is kept in a cache directory and asked again only when the
//! last request is a day old.
use anyhow::{Context as _, Result, ensure};
use core::cmp::Ordering;
use core::fmt;
use core::marker::PhantomData;
use core::time::Duration;
use flate2::read::GzDecoder;
use reqwest::header;
use serde::Deserialize;
use serde::de::{
    DeserializeOwned, DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess,
    Visitor,
};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind, Read, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ubac_core::USER_AGENT;
use ubac_core::domain::{DomainWay, InvalidSkimapId, SkiDomain, SkimapId, WayCategory};
use ubac_core::stations::{STATIONS, Station};

/// Address of the GeoJSON files of the dump: `{DUMP_ENDPOINT}/ski_areas.geojson`, and the same
/// for `runs` and `lifts` (the links of openskidata.org, "Downloads", read on 2026-12-16).
const DUMP_ENDPOINT: &str = "https://tiles.openskimap.org/geojson";

const SKI_AREAS: &str = "ski_areas";
const RUNS: &str = "runs";
const LIFTS: &str = "lifts";

/// Status of a run or of a lift that is in use, not closed, abandoned or only planned.
const OPERATING: &str = "operating";

/// `type` of the source of a ski area that Skimap.org describes: `SourceType.SKIMAP_ORG` of
/// `openskidata-format` 16.0.0 (`src/Source.ts`). The `id` of such a source is the number of the
/// ski area at Skimap.org.
const SKIMAP_SOURCE: &str = "skimap.org";

/// The files of the dump the generator reads. They are asked together and kept together: the
/// identifier of a ski area is a hash that changes from one build of the dump to the next, so the
/// runs of one day cannot be matched to the ski areas of another.
const DATASETS: [&str; 3] = [SKI_AREAS, RUNS, LIFTS];

/// Shortest time between two requests of the dump: the once-a-day rule of OpenSkiData.
const DOWNLOAD_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// File of the cache directory whose modification time is the last request of the dump. It is
/// written before the request: a download that fails still counts as the request of the day,
/// and leaves the dump of the day before in the cache.
const REQUEST_MARKER: &str = "requested";

/// How long the generator waits for a connection to OpenSkiData, and then for each part of a
/// file. There is no limit on a whole file: the runs weigh 250 MB on the wire.
const NETWORK_PATIENCE: Duration = Duration::from_secs(60);

/// Licence sidecar of a domain file, in the REUSE form of `data/pays.json.license`. A domain file
/// is a part of the OpenSkiData dump, which is under the ODbL like the OpenStreetMap data it
/// comes from; Skimap.org takes part in the ski areas that group the ways.
const LICENCE_SIDECAR: &str = "\
SPDX-FileCopyrightText: OpenStreetMap contributors, OpenSkiMap.org, Skimap.org
SPDX-License-Identifier: ODbL-1.0
";

/// Mean radius of the Earth in metres, the one MapLibre uses for `LngLat.distanceTo`.
const EARTH_RADIUS_METRES: f64 = 6_371_008.8;

/// What the generator says while it works, on stderr: stdout is the report of the binary.
fn journal(message: &str) {
    eprintln!("{message}");
}

/// Why the dump could not be turned into the domain of every station.
#[derive(Debug)]
pub(crate) enum DumpError {
    /// A file of the dump is not the GeoJSON this module reads.
    Json {
        dataset: &'static str,
        source: serde_json::Error,
    },
    /// The station has no `ski_area` in `stations.json`.
    MissingReference { slug: String },
    /// The `ski_area` of the station is not `<source>:<identifier>`.
    BadReference { slug: String, reference: String },
    /// No ski area of the dump has the source the station names.
    NoSkiArea { slug: String, reference: String },
    /// Several ski areas of the dump have the source the station names.
    AmbiguousSkiArea {
        slug: String,
        reference: String,
        names: Vec<String>,
    },
    /// The Skimap.org source of the ski area of the station has an `id` that is not a number.
    BadSkimapId {
        slug: String,
        source: InvalidSkimapId,
    },
    /// The ski area of the station lacks `missing`: a downhill piste, or a lift in operation.
    IncompleteDomain {
        slug: String,
        reference: String,
        missing: &'static str,
    },
}

impl fmt::Display for DumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json { dataset, source } => {
                write!(f, "unexpected OpenSkiData file {dataset}.geojson: {source}")
            }
            Self::MissingReference { slug } => write!(
                f,
                "station {slug} has no ski area: give it a \"ski_area\" in data/stations.json, \
                 such as \"openstreetmap:relation/4631854\""
            ),
            Self::BadReference { slug, reference } => write!(
                f,
                "station {slug}: \"{reference}\" does not name a ski area, write \
                 \"openstreetmap:<type>/<id>\" or \"skimap.org:<id>\""
            ),
            Self::NoSkiArea { slug, reference } => write!(
                f,
                "station {slug}: no OpenSkiData ski area has the source {reference}; find its \
                 ski area on openskimap.org and update \"ski_area\" in data/stations.json"
            ),
            Self::AmbiguousSkiArea {
                slug,
                reference,
                names,
            } => write!(
                f,
                "station {slug}: {} OpenSkiData ski areas have the source {reference} ({})",
                names.len(),
                names.join(", ")
            ),
            Self::BadSkimapId { slug, source } => write!(
                f,
                "station {slug}: the Skimap.org source of its ski area changed form: {source}"
            ),
            Self::IncompleteDomain {
                slug,
                reference,
                missing,
            } => write!(
                f,
                "station {slug}: the ski area {reference} has no {missing} in the dump; if it \
                 has one on openskimap.org, the three files of the cache may come from two \
                 builds of the dump: run the generator again tomorrow"
            ),
        }
    }
}

impl core::error::Error for DumpError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json { source, .. } => Some(source),
            Self::BadSkimapId { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// A point of a GeoJSON line: its longitude and its latitude. The dump adds the elevation as a
/// third number, which is read and dropped.
#[derive(Clone, Copy, Debug)]
struct Position([f64; 2]);

impl<'de> Deserialize<'de> for Position {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PositionVisitor;

        impl<'de> Visitor<'de> for PositionVisitor {
            type Value = Position;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a GeoJSON position, [longitude, latitude, …]")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Position, A::Error> {
                let longitude = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let latitude = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Position([longitude, latitude]))
            }
        }

        deserializer.deserialize_seq(PositionVisitor)
    }
}

/// The geometry of a run or of a lift, among the GeoJSON geometries that have coordinates
/// (RFC 7946, section 3.1). Only lines are kept: a run drawn as an area (`Polygon`) has no line to
/// show and no length to add, so its coordinates are read and dropped.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    LineString(Vec<Position>),
    MultiLineString(Vec<Vec<Position>>),
    Point(IgnoredAny),
    MultiPoint(IgnoredAny),
    Polygon(IgnoredAny),
    MultiPolygon(IgnoredAny),
}

impl Geometry {
    fn into_lines(self) -> Vec<Vec<Position>> {
        match self {
            Self::LineString(line) => vec![line],
            Self::MultiLineString(lines) => lines,
            Self::Point(_) | Self::MultiPoint(_) | Self::Polygon(_) | Self::MultiPolygon(_) => {
                Vec::new()
            }
        }
    }
}

/// What is read of a feature of the dump: the other members are skipped without being kept.
#[derive(Debug, Deserialize)]
struct Feature<P> {
    geometry: Geometry,
    properties: P,
}

/// A ski area of `ski_areas.geojson`, whose geometry is not read.
#[derive(Debug, Deserialize)]
struct SkiAreaFeature {
    properties: SkiAreaProperties,
}

#[derive(Debug, Deserialize)]
struct SkiAreaProperties {
    /// A hash of the feature: it names the ski area in the runs and lifts of the same build.
    id: String,
    name: Option<String>,
    sources: Vec<Source>,
}

/// Where OpenSkiData took a ski area from: `openstreetmap` with `relation/4631854`, or
/// `skimap.org` with `863`.
#[derive(Debug, Deserialize)]
struct Source {
    #[serde(rename = "type")]
    kind: String,
    id: String,
}

/// The ski area a run or a lift belongs to, as the run or the lift repeats it.
#[derive(Debug, Deserialize)]
struct SkiAreaSummary {
    properties: SkiAreaId,
}

#[derive(Debug, Deserialize)]
struct SkiAreaId {
    id: String,
}

#[derive(Debug, Deserialize)]
struct RunProperties {
    name: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    /// `downhill`, `nordic`, `skitour`, `sled`… A run can have several uses.
    uses: Vec<String>,
    /// As for a lift. The dump of 2026-12-16 only holds runs in operation.
    status: String,
    difficulty: Option<String>,
    #[serde(rename = "skiAreas")]
    ski_areas: Vec<SkiAreaSummary>,
}

#[derive(Debug, Deserialize)]
struct LiftProperties {
    name: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    /// `operating`, `disused`, `abandoned`, `proposed`, `planned` or `construction`.
    status: String,
    #[serde(rename = "skiAreas")]
    ski_areas: Vec<SkiAreaSummary>,
}

/// The `features` of a GeoJSON `FeatureCollection`, given one by one to `visit` and never kept
/// together: the runs of the dump weigh 867 MB once decompressed.
struct FeatureCollection<'a, T, F> {
    visit: &'a mut F,
    feature: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>, F: FnMut(T)> DeserializeSeed<'de> for FeatureCollection<'_, T, F> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de, T: Deserialize<'de>, F: FnMut(T)> Visitor<'de> for FeatureCollection<'_, T, F> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a GeoJSON FeatureCollection")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut found = false;
        while let Some(key) = map.next_key::<String>()? {
            if key == "features" {
                map.next_value_seed(Features {
                    visit: &mut *self.visit,
                    feature: PhantomData,
                })?;
                found = true;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        if found {
            Ok(())
        } else {
            Err(A::Error::missing_field("features"))
        }
    }
}

/// The list under `features`.
struct Features<'a, T, F> {
    visit: &'a mut F,
    feature: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>, F: FnMut(T)> DeserializeSeed<'de> for Features<'_, T, F> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, T: Deserialize<'de>, F: FnMut(T)> Visitor<'de> for Features<'_, T, F> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of GeoJSON features")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(feature) = seq.next_element()? {
            (self.visit)(feature);
        }
        Ok(())
    }
}

/// Gives each feature of the file `dataset`, read from `reader`, to `visit`.
fn for_each_feature<T: DeserializeOwned>(
    dataset: &'static str,
    reader: impl Read,
    mut visit: impl FnMut(T),
) -> Result<(), DumpError> {
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    FeatureCollection {
        visit: &mut visit,
        feature: PhantomData,
    }
    .deserialize(&mut deserializer)
    .and_then(|()| deserializer.end())
    .map_err(|source| DumpError::Json { dataset, source })
}

/// The source that names the ski area of `station`, as (`type`, `id`) of an OpenSkiData source.
fn source_of(station: &Station) -> Result<(&str, &str), DumpError> {
    let reference = station
        .ski_area
        .as_deref()
        .ok_or_else(|| DumpError::MissingReference {
            slug: station.slug.clone(),
        })?;
    match reference.split_once(':') {
        Some((kind @ ("openstreetmap" | SKIMAP_SOURCE), id)) if !id.is_empty() => Ok((kind, id)),
        _ => Err(DumpError::BadReference {
            slug: station.slug.clone(),
            reference: reference.to_owned(),
        }),
    }
}

/// A ski area of the dump that has the source a station names.
#[derive(Clone, Debug)]
struct MatchedSkiArea {
    /// Identifier of the ski area in this build of the dump.
    id: String,
    name: String,
    /// The `id` of each of its Skimap.org sources.
    skimap_ids: Vec<String>,
}

/// What the ski areas file says of the stations.
#[derive(Debug)]
struct SkiAreaMatches<'a> {
    /// The stations of each ski area, by the identifier of the ski area in this build of the
    /// dump.
    stations_of: HashMap<String, Vec<&'a Station>>,
    /// The Skimap.org identifier of the ski area of each station that has one, by slug.
    skimap_of: HashMap<&'a str, SkimapId>,
}

/// The Skimap.org identifier of a ski area whose Skimap.org sources have the identifiers `ids`.
///
/// A ski area with several Skimap.org sources is several resorts of Skimap.org merged into one,
/// each with its own piste maps: none of them is the official map of the whole, so it has no
/// identifier here, like a ski area without a Skimap.org source.
fn skimap_id(mut ids: Vec<String>) -> Result<Option<SkimapId>, InvalidSkimapId> {
    match ids.len() {
        1 => ids.pop().map(SkimapId::try_from).transpose(),
        _ => Ok(None),
    }
}

/// The ski area the dump has for each station, and its Skimap.org identifier. Every station must
/// have exactly one ski area.
fn match_ski_areas(
    ski_areas: impl Read,
    stations: &[Station],
) -> Result<SkiAreaMatches<'_>, DumpError> {
    let wanted = stations
        .iter()
        .map(|station| Ok((source_of(station)?, station)))
        .collect::<Result<Vec<_>, DumpError>>()?;
    // For each station, in the order of `stations`, the ski areas found.
    let mut found: Vec<Vec<MatchedSkiArea>> = vec![Vec::new(); stations.len()];
    for_each_feature(SKI_AREAS, ski_areas, |area: SkiAreaFeature| {
        let area = area.properties;
        for (matches, ((kind, id), _)) in found.iter_mut().zip(&wanted) {
            if area
                .sources
                .iter()
                .any(|source| source.kind == *kind && source.id == *id)
            {
                matches.push(MatchedSkiArea {
                    id: area.id.clone(),
                    name: area.name.clone().unwrap_or_else(|| "unnamed".to_owned()),
                    skimap_ids: area
                        .sources
                        .iter()
                        .filter(|source| source.kind == SKIMAP_SOURCE)
                        .map(|source| source.id.clone())
                        .collect(),
                });
            }
        }
    })?;
    let mut stations_of: HashMap<String, Vec<&Station>> = HashMap::new();
    let mut skimap_of = HashMap::new();
    for (mut matches, station) in found.into_iter().zip(stations) {
        let reference = || station.ski_area.clone().unwrap_or_default();
        let slug = || station.slug.clone();
        match matches.len() {
            0 => {
                return Err(DumpError::NoSkiArea {
                    slug: slug(),
                    reference: reference(),
                });
            }
            1 => {
                let area = matches.remove(0);
                let skimap =
                    skimap_id(area.skimap_ids).map_err(|source| DumpError::BadSkimapId {
                        slug: slug(),
                        source,
                    })?;
                if let Some(skimap) = skimap {
                    skimap_of.insert(station.slug.as_str(), skimap);
                }
                stations_of.entry(area.id).or_default().push(station);
            }
            _ => {
                return Err(DumpError::AmbiguousSkiArea {
                    slug: slug(),
                    reference: reference(),
                    names: matches.into_iter().map(|area| area.name).collect(),
                });
            }
        }
    }
    Ok(SkiAreaMatches {
        stations_of,
        skimap_of,
    })
}

/// Category of a run by its difficulty: the four the station page names, and `Other` for the
/// rest (`expert`, `freeride`, `extreme`) and for a run without a difficulty.
fn run_category(difficulty: Option<&str>) -> WayCategory {
    match difficulty {
        Some("novice") => WayCategory::Novice,
        Some("easy") => WayCategory::Easy,
        Some("intermediate") => WayCategory::Intermediate,
        Some("advanced") => WayCategory::Advanced,
        _ => WayCategory::Other,
    }
}

/// Name to show for a way: its name, else its reference.
fn way_name(name: Option<String>, reference: Option<String>) -> Option<String> {
    [name, reference]
        .into_iter()
        .flatten()
        .find(|name| !name.is_empty())
}

/// Distance between two points in metres, on a sphere: the formula of MapLibre's
/// `LngLat.distanceTo`.
fn distance_metres(from: [f64; 2], to: [f64; 2]) -> f64 {
    let [from_lon, from_lat] = from.map(f64::to_radians);
    let [to_lon, to_lat] = to.map(f64::to_radians);
    let cosine =
        from_lat.sin() * to_lat.sin() + from_lat.cos() * to_lat.cos() * (to_lon - from_lon).cos();
    EARTH_RADIUS_METRES * cosine.min(1.0).acos()
}

/// Order of two lines: by their coordinates one after the other, then the shorter first.
fn compare_lines(a: &[[f64; 2]], b: &[[f64; 2]]) -> Ordering {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| a.total_cmp(b))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| a.len().cmp(&b.len()))
}

/// The domain made of `ways`, with the Skimap.org identifier of its ski area if it has one: the
/// kilometres of the ways by category, and the ways in an order that does
/// not depend on the dump, where features follow their identifier and so move with every build.
/// A domain that did not change then gives the same file, byte for byte.
pub(crate) fn domain_of(skimap: Option<SkimapId>, mut ways: Vec<DomainWay>) -> SkiDomain {
    ways.sort_by(|a, b| {
        (a.category, &a.name)
            .cmp(&(b.category, &b.name))
            .then_with(|| compare_lines(&a.line, &b.line))
    });
    let mut metres: BTreeMap<WayCategory, f64> = BTreeMap::new();
    for way in &ways {
        let length: f64 = way
            .line
            .windows(2)
            .map(|pair| distance_metres(pair[0], pair[1]))
            .sum();
        *metres.entry(way.category).or_default() += length;
    }
    // To the metre: the page shows a tenth of a kilometre.
    let km = metres
        .into_iter()
        .map(|(category, metres)| (category, metres.round() / 1000.0))
        .collect();
    SkiDomain { km, skimap, ways }
}

/// The text of the domain file of `domain`: the JSON of the answer of /api/pistes/{slug} on one
/// line, since most of it is coordinates.
pub(crate) fn domain_file(domain: &SkiDomain) -> serde_json::Result<String> {
    Ok(serde_json::to_string(domain)? + "\n")
}

/// The ways of the ski areas of the stations, by slug, as the features of one file come.
struct Collector<'a> {
    stations_of: &'a HashMap<String, Vec<&'a Station>>,
    ways: BTreeMap<&'a str, Vec<DomainWay>>,
}

impl Collector<'_> {
    /// Adds the lines of a run or of a lift to the stations of its ski areas. A line needs two
    /// points to be drawn.
    fn add(
        &mut self,
        ski_areas: &[SkiAreaSummary],
        name: Option<&str>,
        category: WayCategory,
        geometry: Geometry,
    ) {
        let stations: Vec<&Station> = ski_areas
            .iter()
            .filter_map(|area| self.stations_of.get(&area.properties.id))
            .flatten()
            .copied()
            .collect();
        if stations.is_empty() {
            return;
        }
        for line in geometry.into_lines() {
            if line.len() < 2 {
                continue;
            }
            for station in &stations {
                if let Some(ways) = self.ways.get_mut(station.slug.as_str()) {
                    ways.push(DomainWay {
                        name: name.map(str::to_owned),
                        category,
                        line: line.iter().map(|position| position.0).collect(),
                    });
                }
            }
        }
    }
}

/// The domain of each station of `stations`, by slug, from the three files of one build of the
/// dump. No network and no file here: the function is tested on a recorded sample.
///
/// A domain holds what the Overpass query of the first version asked for: the runs with the
/// `downhill` use and the lifts in operation. The other runs of a ski area (nordic, ski touring,
/// sled, snow park, connection) and its closed lifts are left out.
///
/// A station needs a piste and a lift. The identifier of a ski area changes from one build of
/// the dump to the next, so files of two builds, downloaded while OpenSkiData published, show as
/// a ski area without its runs or without its lifts: that stops the generation.
pub(crate) fn domains_from_dump(
    ski_areas: impl Read,
    runs: impl Read,
    lifts: impl Read,
    stations: &[Station],
) -> Result<BTreeMap<String, SkiDomain>, DumpError> {
    let SkiAreaMatches {
        stations_of,
        mut skimap_of,
    } = match_ski_areas(ski_areas, stations)?;
    let mut collector = Collector {
        stations_of: &stations_of,
        ways: stations
            .iter()
            .map(|station| (station.slug.as_str(), Vec::new()))
            .collect(),
    };
    for_each_feature(RUNS, runs, |run: Feature<RunProperties>| {
        let properties = run.properties;
        let downhill = properties.uses.iter().any(|a_use| a_use == "downhill");
        if downhill && properties.status == OPERATING {
            let category = run_category(properties.difficulty.as_deref());
            let name = way_name(properties.name, properties.reference);
            collector.add(
                &properties.ski_areas,
                name.as_deref(),
                category,
                run.geometry,
            );
        }
    })?;
    for_each_feature(LIFTS, lifts, |lift: Feature<LiftProperties>| {
        let properties = lift.properties;
        if properties.status == OPERATING {
            let name = way_name(properties.name, properties.reference);
            collector.add(
                &properties.ski_areas,
                name.as_deref(),
                WayCategory::Lift,
                lift.geometry,
            );
        }
    })?;
    let mut ways = collector.ways;
    stations
        .iter()
        .map(|station| {
            let ways = ways.remove(station.slug.as_str()).unwrap_or_default();
            let lifts = ways
                .iter()
                .filter(|way| way.category == WayCategory::Lift)
                .count();
            let missing = match (ways.len() - lifts, lifts) {
                (0, _) => Some("downhill piste"),
                (_, 0) => Some("lift in operation"),
                _ => None,
            };
            if let Some(missing) = missing {
                return Err(DumpError::IncompleteDomain {
                    slug: station.slug.clone(),
                    reference: station.ski_area.clone().unwrap_or_default(),
                    missing,
                });
            }
            let skimap = skimap_of.remove(station.slug.as_str());
            Ok((station.slug.clone(), domain_of(skimap, ways)))
        })
        .collect()
}

/// A domain file the generator wrote.
#[derive(Debug)]
pub struct WrittenDomain {
    /// Slug of the station.
    pub slug: String,
    /// Number of pistes and lifts of the domain.
    pub ways: usize,
    /// Kilometres of pistes, the lifts left out.
    pub piste_km: f64,
    /// Identifier of the ski area at Skimap.org, when the domain has one.
    pub skimap: Option<String>,
    /// Size of the file, in bytes.
    pub bytes: usize,
}

/// Writes the domain file of every station of `data/stations.json` from the OpenSkiData dump.
#[derive(Debug)]
pub struct Generator {
    /// Address the three files of the dump are under.
    pub endpoint: String,
    /// Where the dump is kept between two runs. The directory is not in git.
    pub cache_dir: PathBuf,
    /// Where the domain files go: `data/domains`.
    pub output_dir: PathBuf,
}

impl Generator {
    /// The generator of this repository: the public dump, kept in `.cache/openskidata`, and the
    /// domain files in `data/domains`.
    #[must_use]
    pub fn for_repository() -> Self {
        // The crate is `crates/ubac-openskidata`: the repository is two directories above its
        // manifest.
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("should find the repository two directories above the crate");
        Self {
            endpoint: DUMP_ENDPOINT.to_owned(),
            cache_dir: root.join(".cache").join("openskidata"),
            output_dir: root.join("data").join("domains"),
        }
    }

    /// Downloads the dump when the cache has none of today, then writes one domain file and its
    /// licence sidecar per station.
    ///
    /// # Errors
    ///
    /// When the dump cannot be downloaded or read, when a station has no ski area in it, and
    /// when a file cannot be written. Nothing is written unless every station has its domain.
    pub async fn run(&self) -> Result<Vec<WrittenDomain>> {
        self.refresh_dump().await?;
        let domains = domains_from_dump(
            self.open(SKI_AREAS)?,
            self.open(RUNS)?,
            self.open(LIFTS)?,
            &STATIONS,
        )?;
        fs::create_dir_all(&self.output_dir)
            .with_context(|| format!("creating {}", self.output_dir.display()))?;
        domains
            .into_iter()
            .map(|(slug, domain)| {
                let text = domain_file(&domain)?;
                let path = self.output_dir.join(format!("{slug}.json"));
                fs::write(&path, &text).with_context(|| format!("writing {}", path.display()))?;
                let sidecar = self.output_dir.join(format!("{slug}.json.license"));
                fs::write(&sidecar, LICENCE_SIDECAR)
                    .with_context(|| format!("writing {}", sidecar.display()))?;
                let piste_km = domain
                    .km
                    .iter()
                    .filter(|(category, _)| **category != WayCategory::Lift)
                    .map(|(_, km)| km)
                    .sum();
                Ok(WrittenDomain {
                    slug,
                    ways: domain.ways.len(),
                    piste_km,
                    skimap: domain.skimap.as_ref().map(|id| id.as_str().to_owned()),
                    bytes: text.len(),
                })
            })
            .collect()
    }

    /// File of the cache that holds `dataset`, compressed as it was received.
    fn cached(&self, dataset: &str) -> PathBuf {
        self.cache_dir.join(format!("{dataset}.geojson.gz"))
    }

    /// A reader of the decompressed text of `dataset`.
    fn open(&self, dataset: &str) -> Result<impl Read + use<>> {
        let path = self.cached(dataset);
        let file = File::open(&path).with_context(|| format!("opening {}", path.display()))?;
        Ok(BufReader::new(GzDecoder::new(BufReader::new(file))))
    }

    /// Makes sure the cache holds the three files of one build of the dump, and asks OpenSkiData
    /// for them only when the last request is at least a day old.
    async fn refresh_dump(&self) -> Result<()> {
        let marker = self.cache_dir.join(REQUEST_MARKER);
        let requested = match fs::metadata(&marker).and_then(|marker| marker.modified()) {
            Ok(requested) => Some(requested),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", marker.display()));
            }
        };
        // A marker in the future is a clock that moved: it counts as a request of just now.
        let age = requested.map(|requested| requested.elapsed().unwrap_or(Duration::ZERO));
        if let Some(age) = age
            && age < DOWNLOAD_INTERVAL
        {
            let missing: Vec<&str> = DATASETS
                .into_iter()
                .filter(|dataset| !self.cached(dataset).is_file())
                .collect();
            ensure!(
                missing.is_empty(),
                "the dump was requested {} minutes ago and the cache lacks {}: OpenSkiData allows \
                 one automated download a day, so try again in {} minutes (the request is dated \
                 by {})",
                age.as_secs() / 60,
                missing.join(", "),
                (DOWNLOAD_INTERVAL - age).as_secs().div_ceil(60),
                marker.display()
            );
            journal(&format!(
                "OpenSkiData dump of {} minutes ago, read from {}",
                age.as_secs() / 60,
                self.cache_dir.display()
            ));
            return Ok(());
        }
        fs::create_dir_all(&self.cache_dir)
            .with_context(|| format!("creating {}", self.cache_dir.display()))?;
        File::create(&marker)
            .and_then(|marker| marker.set_modified(SystemTime::now()))
            .with_context(|| format!("writing {}", marker.display()))?;
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(NETWORK_PATIENCE)
            .read_timeout(NETWORK_PATIENCE)
            .build()
            .context("building the HTTP client")?;
        // The three files take their place together, once they are all whole: a download that
        // stops halfway leaves the last dump as it was, never the ski areas of one build next
        // to the runs of another.
        for dataset in DATASETS {
            self.download(&client, dataset).await?;
        }
        for dataset in DATASETS {
            let path = self.cached(dataset);
            fs::rename(Self::partial(&path), &path)
                .with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(())
    }

    /// Where a file of the cache is written while it is downloaded.
    fn partial(path: &Path) -> PathBuf {
        path.with_extension("part")
    }

    /// Downloads `dataset` next to its place in the cache, compressed.
    async fn download(&self, client: &reqwest::Client, dataset: &str) -> Result<()> {
        let url = format!("{}/{dataset}.geojson", self.endpoint);
        journal(&format!("downloading {url}"));
        let mut response = client
            .get(&url)
            .header(header::ACCEPT_ENCODING, "gzip")
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .with_context(|| format!("requesting {url}"))?;
        let encoding = response
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|encoding| encoding.to_str().ok())
            .unwrap_or("none");
        ensure!(
            encoding == "gzip",
            "{url} came with the content encoding {encoding}, not the gzip that was asked for"
        );
        let partial = Self::partial(&self.cached(dataset));
        let mut file =
            File::create(&partial).with_context(|| format!("creating {}", partial.display()))?;
        while let Some(chunk) = response
            .chunk()
            .await
            .with_context(|| format!("downloading {url}"))?
        {
            file.write_all(&chunk)
                .with_context(|| format!("writing {}", partial.display()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DATASETS, DumpError, Generator, LICENCE_SIDECAR, REQUEST_MARKER, domain_file, domain_of,
        domains_from_dump,
    };
    use axum::Router;
    use axum::extract::{Path, State};
    use axum::http::{HeaderMap, StatusCode, header};
    use core::time::Duration;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::fs::{self, File};
    use std::io::Write as _;
    use std::sync::{Arc, Mutex};
    use std::time::SystemTime;
    use ubac_core::domain::{SkiDomain, SkimapId, WayCategory};
    use ubac_core::stations::{STATIONS, Station, lire_stations};

    /// Real features of the OpenSkiData dump of 2026-12-16 (format 16.0.0), whole, in the layout
    /// of the dump. The ski areas of Gourette, Grand Tourmalet and Artouste; eight of their runs,
    /// one of them an area and one for ski touring too; six of their lifts, two of them closed.
    const SKI_AREAS: &str = include_str!("../tests/fixtures/openskidata-ski-areas.geojson");
    const RUNS: &str = include_str!("../tests/fixtures/openskidata-runs.geojson");
    const LIFTS: &str = include_str!("../tests/fixtures/openskidata-lifts.geojson");

    const NO_FEATURE: &str = r#"{"type": "FeatureCollection", "features": []}"#;

    /// Stations whose ski areas are the `references` given, in the form of `stations.json`.
    fn stations(references: &[(&str, Option<&str>)]) -> Vec<Station> {
        let stations: Vec<serde_json::Value> = references
            .iter()
            .map(|(slug, reference)| {
                let mut station = serde_json::json!({
                    "slug": slug, "nom": slug, "pays": "FR", "lat": 42.9, "lon": 0.0, "alt": 1800
                });
                if let Some(reference) = reference {
                    station["ski_area"] = serde_json::json!(reference);
                }
                station
            })
            .collect();
        lire_stations(&serde_json::Value::from(stations).to_string())
            .expect("should read the stations")
    }

    const GOURETTE: (&str, Option<&str>) = ("gourette", Some("openstreetmap:relation/4631854"));
    const GRAND_TOURMALET: (&str, Option<&str>) = ("grand-tourmalet", Some("skimap.org:851"));

    fn sample_domains(stations: &[Station]) -> Result<Vec<(String, SkiDomain)>, DumpError> {
        domains_from_dump(
            SKI_AREAS.as_bytes(),
            RUNS.as_bytes(),
            LIFTS.as_bytes(),
            stations,
        )
        .map(|domains| domains.into_iter().collect())
    }

    /// Name, category and number of points of each way of `domain`.
    fn described(domain: &SkiDomain) -> Vec<(Option<&str>, WayCategory, usize)> {
        domain
            .ways
            .iter()
            .map(|way| (way.name.as_deref(), way.category, way.line.len()))
            .collect()
    }

    #[test]
    fn domain_is_the_downhill_runs_and_working_lifts_of_the_ski_area_of_a_station() {
        let stations = stations(&[GOURETTE, GRAND_TOURMALET]);

        let domains = sample_domains(&stations).expect("should build the domains");

        let [(gourette, gourette_domain), (tourmalet, tourmalet_domain)] = &domains[..] else {
            panic!("should give one domain per station: {domains:?}");
        };
        assert_eq!(gourette, "gourette");
        // The run of Artouste and its lift are of no station. The ways come sorted by category,
        // then by name, the ways without a name first.
        assert_eq!(
            described(gourette_domain),
            [
                (Some("Iris"), WayCategory::Novice, 4),
                (Some("skitour: Pic de Ger"), WayCategory::Easy, 8),
                (Some("The Wall, L'Arsellaz"), WayCategory::Intermediate, 2),
                (Some("L'Edelweiss"), WayCategory::Advanced, 21),
                (None, WayCategory::Other, 2),
                (None, WayCategory::Lift, 2),
                (Some("Ley"), WayCategory::Lift, 5),
            ]
        );
        // Found by its Skimap.org source. Its run drawn as an area ("Tremplin"), its disused
        // funicular and its abandoned chair lift are left out; a freeride run is an "other".
        assert_eq!(tourmalet, "grand-tourmalet");
        assert_eq!(
            described(tourmalet_domain),
            [
                (Some("La Verte"), WayCategory::Other, 17),
                (Some("Cortail"), WayCategory::Lift, 6),
            ]
        );
    }

    /// The Skimap.org source of Gourette in the sample, after its OpenStreetMap source.
    const GOURETTE_SKIMAP_SOURCE: &str = r#",{"id":"863","type":"skimap.org"}"#;

    /// The domain of Gourette when `source` stands for its Skimap.org source in the ski areas.
    fn gourette_with_skimap_source(source: &str) -> Result<SkiDomain, DumpError> {
        assert!(
            SKI_AREAS.contains(GOURETTE_SKIMAP_SOURCE),
            "the sample lost the Skimap.org source of Gourette"
        );
        let ski_areas = SKI_AREAS.replace(GOURETTE_SKIMAP_SOURCE, source);
        domains_from_dump(
            ski_areas.as_bytes(),
            RUNS.as_bytes(),
            LIFTS.as_bytes(),
            &stations(&[GOURETTE]),
        )
        .map(|mut domains| domains.remove("gourette").expect("should build Gourette"))
    }

    // Issue #55. Gourette is found by its OpenStreetMap source and Grand Tourmalet by its
    // Skimap.org one: the identifier kept is the one of the ski area either way.
    #[test]
    fn domain_keeps_the_skimap_identifier_of_its_ski_area() {
        let stations = stations(&[GOURETTE, GRAND_TOURMALET]);

        let domains = sample_domains(&stations).expect("should build the domains");

        let identifiers: Vec<(&str, Option<&str>)> = domains
            .iter()
            .map(|(slug, domain)| (slug.as_str(), domain.skimap.as_ref().map(SkimapId::as_str)))
            .collect();
        assert_eq!(
            identifiers,
            [("gourette", Some("863")), ("grand-tourmalet", Some("851"))]
        );
    }

    #[test]
    fn ski_area_without_a_skimap_source_gives_a_domain_without_an_identifier() {
        let domain = gourette_with_skimap_source("").expect("should build the domain");

        let text = domain_file(&domain).expect("should serialize the domain");

        assert_eq!(domain.skimap, None);
        assert!(!text.contains("skimap"), "{text}");
        assert!(text.contains(r#"},"ways":[{"#), "{text}");
        assert_eq!(domain.ways.len(), 7, "the ways do not depend on Skimap.org");
    }

    // Several resorts of Skimap.org merged into one ski area: 127 ski areas of the dump of
    // 2026-12-16 have from two to thirty-five Skimap.org sources.
    #[test]
    fn ski_area_with_several_skimap_sources_gives_a_domain_without_an_identifier() {
        let two = format!(r#"{GOURETTE_SKIMAP_SOURCE},{{"id":"848","type":"skimap.org"}}"#);

        let domain = gourette_with_skimap_source(&two).expect("should build the domain");

        assert_eq!(domain.skimap, None);
    }

    // The identifier ends an address of the station page: one that is not a number means the
    // dump changed, and is never written to a domain file.
    #[test]
    fn skimap_source_that_is_not_a_number_stops_the_generation() {
        for id in ["", "863/../x", "gourette", "8 63", "1234567890"] {
            let source = format!(r#",{{"id":"{id}","type":"skimap.org"}}"#);

            let error = gourette_with_skimap_source(&source).expect_err("should refuse the id");

            assert!(
                matches!(&error, DumpError::BadSkimapId { slug, .. } if slug == "gourette"),
                "{id}: {error}"
            );
            assert!(
                error
                    .to_string()
                    .contains(&format!("\"{id}\" is not a Skimap.org identifier")),
                "{id}: {error}"
            );
        }
    }

    #[test]
    fn lengths_are_kilometres_by_category_and_points_are_longitude_then_latitude() {
        let domains = sample_domains(&stations(&[GOURETTE])).expect("should build the domains");
        let domain = &domains[0].1;

        // Lengths computed from the recorded geometry with the formula of MapLibre, outside
        // this code.
        assert_eq!(
            serde_json::to_value(&domain.km).expect("should serialize the lengths"),
            serde_json::json!({
                "novice": 0.083,
                "easy": 0.335,
                "intermediate": 0.027,
                "advanced": 0.549,
                "autre": 0.013,
                "remontee": 0.58,
            })
        );
        // The dump writes [longitude, latitude, elevation]: the elevation is dropped.
        let [longitude, latitude] = domain.ways[0].line[0];
        assert!((-0.4..-0.3).contains(&longitude), "longitude: {longitude}");
        assert!((42.9..43.0).contains(&latitude), "latitude: {latitude}");
    }

    #[test]
    fn domain_file_is_one_line_of_json_in_the_shape_of_the_route() {
        let domains = sample_domains(&stations(&[GRAND_TOURMALET])).expect("should build");

        let text = domain_file(&domains[0].1).expect("should serialize the domain");

        assert!(text.starts_with(r#"{"km":{"autre":"#), "{text}");
        assert!(
            text.contains(
                r#"},"skimap":"851","ways":[{"name":"La Verte","category":"autre","line":[["#
            ),
            "{text}"
        );
        assert!(text.ends_with("]]}]}\n"), "{text}");
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn domain_does_not_depend_on_the_order_of_the_dump() {
        let domains = sample_domains(&stations(&[GOURETTE])).expect("should build the domains");
        let mut reversed: SkiDomain =
            serde_json::from_str(&domain_file(&domains[0].1).expect("should serialize"))
                .expect("should read the domain back");
        reversed.ways.reverse();

        let again = domain_of(reversed.skimap, reversed.ways);

        assert_eq!(again, domains[0].1);
    }

    // The files of `data/domains` are what this generator writes: a file changed by hand, or
    // written by another version of the generator, is found here. They are read from the
    // repository, where the site (`ubac-web`) embeds them from.
    #[test]
    fn committed_domain_files_are_the_ones_the_generator_writes() {
        let directory = Generator::for_repository().output_dir;
        for station in STATIONS.iter() {
            let path = directory.join(format!("{}.json", station.slug));
            let committed = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("should read {}: {error}", path.display()));
            let domain: SkiDomain = serde_json::from_str(&committed).expect("should parse");

            let written =
                domain_file(&domain_of(domain.skimap, domain.ways)).expect("should serialize");

            assert_eq!(written, committed, "run `make domains`: {}", station.slug);
        }
    }

    #[test]
    fn station_without_a_matching_ski_area_stops_the_generation_and_is_named() {
        for (station, expected) in [
            (
                ("gourette", None),
                "station gourette has no ski area: give it a \"ski_area\"",
            ),
            (
                ("gourette", Some("relation/4631854")),
                "station gourette: \"relation/4631854\" does not name a ski area",
            ),
            (
                ("gourette", Some("wikidata:Q3111773")),
                "station gourette: \"wikidata:Q3111773\" does not name a ski area",
            ),
            (
                ("gourette", Some("openstreetmap:")),
                "station gourette: \"openstreetmap:\" does not name a ski area",
            ),
            (
                ("gourette", Some("openstreetmap:relation/1")),
                "station gourette: no OpenSkiData ski area has the source \
                 openstreetmap:relation/1",
            ),
            (
                // The identifier of Gourette at Skimap.org, asked from OpenStreetMap.
                ("gourette", Some("openstreetmap:863")),
                "station gourette: no OpenSkiData ski area has the source openstreetmap:863",
            ),
        ] {
            let error = sample_domains(&stations(&[GRAND_TOURMALET, station]))
                .expect_err("should refuse the station");

            assert!(
                error.to_string().starts_with(expected),
                "{station:?}: {error}"
            );
        }
    }

    #[test]
    fn source_shared_by_two_ski_areas_stops_the_generation() {
        let twice = SKI_AREAS.replace("relation/4631885", "relation/4631854");

        let error = domains_from_dump(
            twice.as_bytes(),
            RUNS.as_bytes(),
            LIFTS.as_bytes(),
            &stations(&[GOURETTE]),
        )
        .expect_err("should refuse two ski areas for one station");

        assert!(
            matches!(&error, DumpError::AmbiguousSkiArea { names, .. } if names.len() == 2),
            "{error}"
        );
        assert!(error.to_string().contains("Artouste"), "{error}");
    }

    // What files of two builds of the dump look like: the runs or the lifts name ski areas by
    // identifiers the ski areas file does not have.
    #[test]
    fn ski_area_without_a_piste_or_without_a_lift_stops_the_generation() {
        for (runs, lifts, missing) in [
            (NO_FEATURE, NO_FEATURE, "downhill piste"),
            (NO_FEATURE, LIFTS, "downhill piste"),
            (RUNS, NO_FEATURE, "lift in operation"),
        ] {
            let error = domains_from_dump(
                SKI_AREAS.as_bytes(),
                runs.as_bytes(),
                lifts.as_bytes(),
                &stations(&[GOURETTE]),
            )
            .expect_err("should refuse a domain that lacks a part");

            assert!(
                error.to_string().starts_with(&format!(
                    "station gourette: the ski area openstreetmap:relation/4631854 has no \
                     {missing} in the dump"
                )),
                "{error}"
            );
        }
    }

    #[test]
    fn run_that_is_not_in_operation_is_left_out() {
        let closed = RUNS.replace(r#""status":"operating""#, r#""status":"abandoned""#);

        let error = domains_from_dump(
            SKI_AREAS.as_bytes(),
            closed.as_bytes(),
            LIFTS.as_bytes(),
            &stations(&[GOURETTE]),
        )
        .expect_err("should find no piste");

        assert!(
            matches!(
                error,
                DumpError::IncompleteDomain {
                    missing: "downhill piste",
                    ..
                }
            ),
            "{error}"
        );
    }

    #[test]
    fn file_that_is_not_the_expected_geojson_stops_the_generation() {
        let renamed = RUNS.replace("\"skiAreas\"", "\"areas\"");
        for (runs, expected) in [
            ("", "EOF while parsing"),
            ("<html>not JSON</html>", "expected value"),
            (
                r#"{"type": "FeatureCollection"}"#,
                "missing field `features`",
            ),
            (r#"{"features": [{"properties": {}}]}"#, "missing field"),
            (renamed.as_str(), "missing field `skiAreas`"),
        ] {
            let error = domains_from_dump(
                SKI_AREAS.as_bytes(),
                runs.as_bytes(),
                LIFTS.as_bytes(),
                &stations(&[GOURETTE]),
            )
            .expect_err("should refuse the file");

            assert!(
                matches!(
                    error,
                    DumpError::Json {
                        dataset: "runs",
                        ..
                    }
                ),
                "{runs}: {error}"
            );
            assert!(error.to_string().contains(expected), "{runs}: {error}");
        }
    }

    /// Names of the files a stand-in for OpenSkiData was asked for, with the `Accept-Encoding`
    /// and the `User-Agent` of each request.
    type Requests = Arc<Mutex<Vec<(String, String, String)>>>;

    fn gzip(text: &str) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder
            .write_all(text.as_bytes())
            .expect("should compress the sample");
        encoder.finish().expect("should compress the sample")
    }

    /// Serves the sample of the dump on a free loopback port, compressed when `compressed`, as
    /// tiles.openskimap.org serves the dump. Returns its address and the requests it receives.
    async fn openskidata_stand_in(compressed: bool) -> (String, Requests) {
        let requests = Requests::default();
        let answer = async move |State(requests): State<Requests>,
                                 Path(file): Path<String>,
                                 headers: HeaderMap| {
            let sent = |name: header::HeaderName| {
                headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned()
            };
            requests.lock().expect("should lock the requests").push((
                file.clone(),
                sent(header::ACCEPT_ENCODING),
                sent(header::USER_AGENT),
            ));
            let text = match file.as_str() {
                "ski_areas.geojson" => SKI_AREAS,
                "runs.geojson" => RUNS,
                "lifts.geojson" => LIFTS,
                _ => return Err(StatusCode::NOT_FOUND),
            };
            Ok(if compressed {
                ([(header::CONTENT_ENCODING, "gzip")], gzip(text))
            } else {
                ([(header::CONTENT_ENCODING, "identity")], text.into())
            })
        };
        let stand_in = Router::new()
            .route("/geojson/{file}", axum::routing::get(answer))
            .with_state(Arc::clone(&requests));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("should bind a free loopback port");
        let address = listener
            .local_addr()
            .expect("should read the local address");
        tokio::spawn(async move { axum::serve(listener, stand_in).await });
        (format!("http://{address}/geojson"), requests)
    }

    fn generator(endpoint: &str, directory: &tempfile::TempDir) -> Generator {
        Generator {
            endpoint: endpoint.to_owned(),
            cache_dir: directory.path().join("cache"),
            output_dir: directory.path().join("domains"),
        }
    }

    fn asked(requests: &Requests) -> Vec<String> {
        requests
            .lock()
            .expect("should lock the requests")
            .iter()
            .map(|(file, _, _)| file.clone())
            .collect()
    }

    /// Dates the last request of the dump `age` ago.
    fn date_request(generator: &Generator, age: Duration) {
        File::options()
            .write(true)
            .open(generator.cache_dir.join(REQUEST_MARKER))
            .and_then(|marker| marker.set_modified(SystemTime::now() - age))
            .expect("should date the request");
    }

    // The sample holds a few of the eleven ski areas: the generation stops at the first station
    // without one, after the dump is in the cache, which is what these tests look at.
    #[tokio::test]
    async fn dump_is_downloaded_once_then_read_from_the_cache_for_a_day() {
        let (endpoint, requests) = openskidata_stand_in(true).await;
        let directory = tempfile::tempdir().expect("should create a directory");
        let generator = generator(&endpoint, &directory);
        let files = ["ski_areas.geojson", "runs.geojson", "lifts.geojson"];

        let first = generator.run().await.expect_err("should lack ski areas");
        date_request(&generator, Duration::from_secs(23 * 60 * 60));
        let second = generator.run().await.expect_err("should lack ski areas");

        for error in [first, second] {
            assert!(
                matches!(
                    error.downcast_ref::<DumpError>(),
                    Some(DumpError::NoSkiArea { .. })
                ),
                "{error:#}"
            );
        }
        assert_eq!(asked(&requests), files, "one download for two runs");
        for (_, accept_encoding, user_agent) in
            requests.lock().expect("should lock the requests").iter()
        {
            assert_eq!(accept_encoding, "gzip");
            assert!(user_agent.starts_with("ubac/"), "{user_agent}");
        }
        for dataset in DATASETS {
            assert!(generator.cached(dataset).is_file(), "{dataset}");
        }
        assert!(
            !generator.output_dir.exists(),
            "a domain file was written though a station has no ski area"
        );

        date_request(&generator, Duration::from_secs(25 * 60 * 60));
        generator.run().await.expect_err("should lack ski areas");

        assert_eq!(
            asked(&requests),
            [files, files].concat(),
            "a request that is a day old is made again"
        );
    }

    #[tokio::test]
    async fn incomplete_cache_is_not_downloaded_again_the_same_day() {
        let (endpoint, requests) = openskidata_stand_in(true).await;
        let directory = tempfile::tempdir().expect("should create a directory");
        let generator = generator(&endpoint, &directory);
        generator.run().await.expect_err("should lack ski areas");
        fs::remove_file(generator.cached("runs")).expect("should remove the runs");

        let error = generator
            .run()
            .await
            .expect_err("should refuse to download");

        let message = error.to_string();
        assert!(
            message.contains("the cache lacks runs") && message.contains("one automated download"),
            "{message}"
        );
        assert_eq!(asked(&requests).len(), 3, "no second download");
    }

    #[tokio::test]
    async fn failed_download_leaves_no_file_and_counts_as_the_request_of_the_day() {
        let (uncompressed, _) = openskidata_stand_in(false).await;
        let nowhere = "http://127.0.0.1:1/geojson";
        for (endpoint, expected) in [
            (uncompressed.as_str(), "content encoding identity"),
            (
                nowhere,
                "requesting http://127.0.0.1:1/geojson/ski_areas.geojson",
            ),
        ] {
            let directory = tempfile::tempdir().expect("should create a directory");
            let generator = generator(endpoint, &directory);

            let first = generator.run().await.expect_err("should fail to download");
            let second = generator.run().await.expect_err("should not ask again");

            assert!(first.to_string().contains(expected), "{first:#}");
            assert!(
                second
                    .to_string()
                    .contains("the cache lacks ski_areas, runs, lifts"),
                "{second:#}"
            );
            assert!(
                !generator.output_dir.exists(),
                "a domain file was written without a dump"
            );
        }
    }

    #[tokio::test]
    async fn failed_refresh_keeps_the_dump_of_the_day_before() {
        let (endpoint, _) = openskidata_stand_in(true).await;
        let directory = tempfile::tempdir().expect("should create a directory");
        let mut generator = generator(&endpoint, &directory);
        generator.run().await.expect_err("should lack ski areas");
        date_request(&generator, Duration::from_secs(25 * 60 * 60));
        generator.endpoint = "http://127.0.0.1:1/geojson".to_owned();

        let refresh = generator.run().await.expect_err("should fail to download");
        let after = generator.run().await.expect_err("should lack ski areas");

        assert!(refresh.to_string().contains("requesting"), "{refresh:#}");
        for dataset in DATASETS {
            assert!(generator.cached(dataset).is_file(), "{dataset} was lost");
        }
        assert!(
            matches!(
                after.downcast_ref::<DumpError>(),
                Some(DumpError::NoSkiArea { .. })
            ),
            "the dump of the day before was not read: {after:#}"
        );
    }

    #[test]
    fn licence_sidecar_names_the_odbl() {
        assert!(LICENCE_SIDECAR.contains("SPDX-License-Identifier: ODbL-1.0\n"));
        assert!(LICENCE_SIDECAR.starts_with("SPDX-FileCopyrightText: OpenStreetMap contributors"));
    }
}
