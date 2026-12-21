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
//! A domain file also holds the key figures of the header of the station page: the altitude of
//! the bottom and of the top of the pistes, and the number of lifts. See [`domains_from_dump`]
//! for what each one counts. The catalogue of the stations (`make stations`, [`catalogue`])
//! holds the same figures, with the kilometres by category and the date of the dump, computed by
//! the same code, so the site reads them without the domain file.
//!
//! A domain file is dated: it holds the time OpenSkiData finished building the dump it was
//! written from, which the station page shows with the domain. The time is read from the
//! `metadata.json` of the dump, never guessed from the day the generator ran: see
//! [`DUMP_METADATA`].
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
use ubac_core::domain::{
    DomainWay, DumpTime, InvalidSkimapId, KeyFigures, SkiDomain, SkimapId, WayCategory,
};
use ubac_core::stations::{FIRST_STATIONS, Station};

pub mod catalogue;

/// Address of the GeoJSON files of the dump: `{DUMP_ENDPOINT}/ski_areas.geojson`, and the same
/// for `runs` and `lifts` (the links of openskidata.org, "Downloads", read on 2026-12-16).
const DUMP_ENDPOINT: &str = "https://tiles.openskimap.org/geojson";

/// Address of the description of the dump, which openskidata.org offers to those who automate a
/// download: "`metadata.json` carries the build time, the OpenStreetMap data timestamp,
/// per-dataset feature counts and uncompressed file sizes" ("Downloads", read on 2026-12-17).
/// The file read that day holds `"version": 1`, `"formatVersion": "16.0.0"` and, under `run`,
/// `"startedAt"` and `"finishedAt": "2026-12-16T23:43:57.227Z"`: the generator reads
/// `run.finishedAt`, the time the build of the dump ended. The three GeoJSON files had a
/// `Last-Modified` of 23:46:39 to 23:46:42 GMT the same day, three minutes later.
const DUMP_METADATA: &str = "https://tiles.openskimap.org/metadata.json";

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

/// File of the cache directory that holds the build time of the dump kept there, as the
/// `metadata.json` of the dump writes it. It is absent when the build of the cached files is not
/// known: the domain files are then written without a date.
const BUILD_TIME: &str = "built";

/// How long the generator waits for a connection to OpenSkiData, and then for each part of a
/// file. There is no limit on a whole file: the runs weigh 250 MB on the wire.
const NETWORK_PATIENCE: Duration = Duration::from_secs(60);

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

/// A point of a GeoJSON line: its longitude and its latitude, then its elevation.
///
/// The dump writes the elevation as a third number, in metres (`ElevationProfile.ts` of
/// `openskidata-format` 16.0.0 names its heights "in meters"). Every point of the runs and of
/// the lifts of the dump of 2026-12-17 has one: 7 311 910 and 231 361 points. GeoJSON makes it
/// optional (RFC 7946, section 3.1.1), so a point without one is read too, and only takes no
/// part in the altitudes of its domain.
#[derive(Clone, Copy, Debug)]
struct Position {
    /// `[longitude, latitude]`, as a domain file keeps it: the elevation never reaches the file.
    point: [f64; 2],
    /// Elevation in metres.
    elevation: Option<f64>,
}

impl<'de> Deserialize<'de> for Position {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PositionVisitor;

        impl<'de> Visitor<'de> for PositionVisitor {
            type Value = Position;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a GeoJSON position, [longitude, latitude, elevation]")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Position, A::Error> {
                let longitude = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let latitude = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                let elevation = seq.next_element::<Option<f64>>()?.flatten();
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Position {
                    point: [longitude, latitude],
                    elevation,
                })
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
    /// `chair_lift`, `gondola`, `platter`, `magic_carpet`… The twelve values of `LiftType` in
    /// `src/Lift.ts` of `openskidata-format` 16.0.0; every lift of the dump has one.
    #[serde(rename = "liftType")]
    lift_type: String,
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

/// Distance between two points in metres, on a sphere of the radius MapLibre uses, by the
/// haversine formula.
///
/// A domain file must be the same on every platform, so the distance is too, to the last bit:
///
/// - The sines, the cosines and the arc sine are the ones of the `libm` crate, written in Rust,
///   not the ones of `std`, which calls the mathematical library of the system: Linux and macOS
///   do not round these functions alike. The rest is additions, multiplications and a square
///   root, which IEEE 754 defines exactly.
/// - The formula keeps its precision on a short segment, and the segments of a piste are a few
///   metres long. The spherical law of cosines, which `LngLat.distanceTo` of MapLibre uses, takes
///   the arc cosine of a number so close to 1 that a difference in its last bit moves the
///   distance by millimetres: on the dump of 2026-12-16 it was up to 3 cm away on one segment,
///   and the 40 245.502 m of the easy pistes of Saint-Lary came out as 40 245.47 m on macOS and
///   above 40 245.5 m on Linux, a metre apart once rounded.
fn distance_metres(from: [f64; 2], to: [f64; 2]) -> f64 {
    let [from_lon, from_lat] = from.map(f64::to_radians);
    let [to_lon, to_lat] = to.map(f64::to_radians);
    let half_lat = libm::sin((to_lat - from_lat) / 2.0);
    let half_lon = libm::sin((to_lon - from_lon) / 2.0);
    let haversine =
        half_lat * half_lat + libm::cos(from_lat) * libm::cos(to_lat) * half_lon * half_lon;
    // Rounding can bring the haversine of two opposite points just above 1.
    2.0 * EARTH_RADIUS_METRES * libm::asin(libm::sqrt(haversine.min(1.0)))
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

/// A lift of a domain as the dump draws it: one feature, which may be a part of a lift only.
#[derive(Debug)]
struct LiftTrace {
    name: Option<String>,
    /// The `liftType` of the feature.
    kind: String,
    /// Every point of the feature, each `[longitude, latitude]`.
    points: Vec<[f64; 2]>,
}

impl LiftTrace {
    /// Whether `self` and `other` are two parts of one lift: the same name, the same type, and
    /// a point in common. A point of OpenStreetMap shared by two ways has the same coordinates
    /// in both, so the comparison is exact.
    ///
    /// OpenSkiData gives one feature per OpenStreetMap way and does not join them (`Lift.ts`:
    /// "a single railway line may be represented as multiple features"). In the dump of
    /// 2026-12-17 the platter lift "Isards" of Saint-Lary is two ways end to end, and the chair
    /// lift "Ours" of Ax 3 Domaines two ways from the same bottom station. Two lifts side by
    /// side that share a name ("Baby") have no point in common and stay two; a chair lift and a
    /// rope tow of the same name ("Mouscades" at Piau-Engaly) are two lifts; and lifts without
    /// a name are never joined, since nothing says they are one.
    fn continues(&self, other: &Self) -> bool {
        self.name.is_some()
            && self.name == other.name
            && self.kind == other.kind
            && self.points.iter().any(|point| other.points.contains(point))
    }
}

/// Number of lifts that `traces` draw: the traces that continue one another count once.
fn lift_count(traces: &[LiftTrace]) -> usize {
    // The lift of each trace, named by the position of one of its traces. A lift in three
    // parts is found whatever the order of its parts: joining two lifts renames one of them.
    let mut lift_of: Vec<usize> = (0..traces.len()).collect();
    for (position, trace) in traces.iter().enumerate() {
        for (earlier, other) in traces[..position].iter().enumerate() {
            let (kept, joined) = (lift_of[earlier], lift_of[position]);
            if kept != joined && trace.continues(other) {
                for lift in &mut lift_of {
                    if *lift == joined {
                        *lift = kept;
                    }
                }
            }
        }
    }
    lift_of.sort_unstable();
    lift_of.dedup();
    lift_of.len()
}

/// An altitude of the dump as a domain file keeps it: to the metre.
fn whole_metres(elevation: f64) -> i32 {
    // An elevation is a few thousand metres at most, far from the bounds of the cast, which
    // would clamp it.
    elevation.round() as i32
}

/// The domain made of `ways`, with the Skimap.org identifier of its ski area if it has one and
/// its key `figures`: the kilometres of the ways by category, and the ways in an order that does
/// not depend on the dump, where features follow their identifier and so move with every build.
/// A domain that did not change then gives the same file, byte for byte.
///
/// The figures are given, not computed here: they come from the elevations and the lift types
/// of the dump, which a domain file does not keep.
pub(crate) fn domain_of(
    skimap: Option<SkimapId>,
    figures: KeyFigures,
    mut ways: Vec<DomainWay>,
) -> SkiDomain {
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
    SkiDomain {
        km,
        skimap,
        bottom_m: figures.bottom_m,
        top_m: figures.top_m,
        lifts: figures.lifts,
        // The date is the one of the dump, which the caller knows: see [`Generator::run`].
        dump_built_at: None,
        ways,
    }
}

/// The part of the `metadata.json` of the dump the generator reads.
#[derive(Debug, Deserialize)]
struct DumpMetadata {
    run: DumpRun,
}

/// The build of a dump, in its `metadata.json`.
#[derive(Debug, Deserialize)]
struct DumpRun {
    /// When the build ended, in UTC.
    #[serde(rename = "finishedAt")]
    finished_at: DumpTime,
}

/// The time the build of a dump ended, read from `metadata`, the text of its `metadata.json`.
fn build_time_of(metadata: &str) -> serde_json::Result<DumpTime> {
    serde_json::from_str::<DumpMetadata>(metadata).map(|metadata| metadata.run.finished_at)
}

/// The text of the domain file of `domain`: the JSON of the answer of /api/domain/{slug} on one
/// line, since most of it is coordinates.
pub(crate) fn domain_file(domain: &SkiDomain) -> serde_json::Result<String> {
    Ok(serde_json::to_string(domain)? + "\n")
}

/// What a feature of the dump is in a domain.
#[derive(Clone, Copy, Debug)]
enum WayKind<'a> {
    /// A run, with the category of its difficulty.
    Piste(WayCategory),
    /// A lift, with its `liftType`.
    Lift(&'a str),
}

/// What the dump gives for the domain of one station, as its features come.
#[derive(Debug, Default)]
struct Collected {
    ways: Vec<DomainWay>,
    /// Lowest and highest elevation of the points of the pistes, in metres. `None` until a
    /// point of a piste has an elevation.
    piste_elevations: Option<(f64, f64)>,
    /// One trace per lift feature.
    lifts: Vec<LiftTrace>,
}

impl Collected {
    /// The key figures of the domain: see [`domains_from_dump`].
    fn key_figures(&self) -> KeyFigures {
        KeyFigures {
            bottom_m: self
                .piste_elevations
                .map(|(lowest, _)| whole_metres(lowest)),
            top_m: self
                .piste_elevations
                .map(|(_, highest)| whole_metres(highest)),
            lifts: u32::try_from(lift_count(&self.lifts))
                .ok()
                .filter(|count| *count > 0),
        }
    }
}

/// The ways of the ski areas of the stations, by slug, as the features of one file come.
struct Collector<'a> {
    stations_of: &'a HashMap<String, Vec<&'a Station>>,
    domains: BTreeMap<&'a str, Collected>,
}

impl Collector<'_> {
    /// Adds the lines of a run or of a lift to the stations of its ski areas. A line needs two
    /// points to be drawn, and a feature without such a line is left out of the figures too.
    fn add(
        &mut self,
        ski_areas: &[SkiAreaSummary],
        name: Option<&str>,
        kind: WayKind<'_>,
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
        let lines: Vec<Vec<Position>> = geometry
            .into_lines()
            .into_iter()
            .filter(|line| line.len() >= 2)
            .collect();
        if lines.is_empty() {
            return;
        }
        let category = match kind {
            WayKind::Piste(category) => category,
            WayKind::Lift(_) => WayCategory::Lift,
        };
        for station in &stations {
            let Some(domain) = self.domains.get_mut(station.slug.as_str()) else {
                continue;
            };
            for line in &lines {
                domain.ways.push(DomainWay {
                    name: name.map(str::to_owned),
                    category,
                    line: line.iter().map(|position| position.point).collect(),
                });
            }
            let positions = lines.iter().flatten();
            match kind {
                WayKind::Piste(_) => {
                    for elevation in positions.filter_map(|position| position.elevation) {
                        let (lowest, highest) =
                            domain.piste_elevations.unwrap_or((elevation, elevation));
                        domain.piste_elevations =
                            Some((lowest.min(elevation), highest.max(elevation)));
                    }
                }
                WayKind::Lift(lift_type) => domain.lifts.push(LiftTrace {
                    name: name.map(str::to_owned),
                    kind: lift_type.to_owned(),
                    points: positions.map(|position| position.point).collect(),
                }),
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
///
/// The key figures of a domain are computed from the same ways:
///
/// - **The bottom and the top** are the lowest and the highest elevation of the points of its
///   pistes, to the metre. The lifts take no part: a lift that brings skiers up from the valley
///   or visitors to a summit would say that one skis there. In the dump of 2026-12-17 the cable
///   car "Pic Lumière" leaves the village of Saint-Lary at 819 m when the lowest piste ends at
///   1 595 m, and the cable car of the Pic du Midi reaches 2 856 m above the pistes of Grand
///   Tourmalet, which stop at 2 464 m. A domain whose pistes have no elevation has neither
///   figure.
/// - **The lifts** are the lifts in operation, whatever their type: a magic carpet and a rope tow
///   count as a chair lift does, which is how a resort counts its own lifts. A lift drawn as
///   several ways counts once: see [`LiftTrace::continues`].
pub(crate) fn domains_from_dump(
    ski_areas: impl Read,
    runs: impl Read,
    lifts: impl Read,
    stations: &[Station],
) -> Result<BTreeMap<String, SkiDomain>, DumpError> {
    domain_of_each(ski_areas, runs, lifts, stations)?
        .into_iter()
        .map(|(slug, domain)| Ok((slug, domain?)))
        .collect()
}

/// The slug of a station with its domain, or with why it has none.
type StationDomain = (String, Result<SkiDomain, DumpError>);

/// The domain of each station of `stations`, or why it has none, in the order of `stations`:
/// what [`domains_from_dump`] reads, without stopping at a station that lacks a piste or a lift.
/// The catalogue of a continent always has a few of those, and they must not hide the others.
///
/// # Errors
///
/// When a file of the dump cannot be read, and when a station does not name exactly one ski
/// area: that is a fault of the station list, not of one ski area.
pub(crate) fn domain_of_each(
    ski_areas: impl Read,
    runs: impl Read,
    lifts: impl Read,
    stations: &[Station],
) -> Result<Vec<StationDomain>, DumpError> {
    let SkiAreaMatches {
        stations_of,
        mut skimap_of,
    } = match_ski_areas(ski_areas, stations)?;
    let mut collector = Collector {
        stations_of: &stations_of,
        domains: stations
            .iter()
            .map(|station| (station.slug.as_str(), Collected::default()))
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
                WayKind::Piste(category),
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
                WayKind::Lift(&properties.lift_type),
                lift.geometry,
            );
        }
    })?;
    let mut collected = collector.domains;
    Ok(stations
        .iter()
        .map(|station| {
            let slug = station.slug.clone();
            (
                slug,
                (|| {
                    let domain = collected.remove(station.slug.as_str()).unwrap_or_default();
                    let figures = domain.key_figures();
                    let ways = domain.ways;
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
                    Ok(domain_of(skimap, figures, ways))
                })(),
            )
        })
        .collect())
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
    /// Altitudes of the bottom and of the top of the pistes, and number of lifts.
    pub figures: KeyFigures,
    /// Size of the file, in bytes.
    pub bytes: usize,
    /// When OpenSkiData finished building the dump the file was written from, which the file
    /// holds. `None` when the build of the dump is not known: the file then has no date.
    pub dump_built_at: Option<DumpTime>,
}

/// Writes the domain file of every station of `data/stations.json` from the OpenSkiData dump.
#[derive(Debug)]
pub struct Generator {
    /// Address the three files of the dump are under.
    pub endpoint: String,
    /// Address of the `metadata.json` of the dump, which dates its build.
    pub metadata_url: String,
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
            metadata_url: DUMP_METADATA.to_owned(),
            cache_dir: root.join(".cache").join("openskidata"),
            output_dir: root.join("data").join("domains"),
        }
    }

    /// Downloads the dump when the cache has none of today, then writes one domain file per
    /// station. Each file holds the build time of the dump when the cache
    /// knows it, and no date otherwise.
    ///
    /// # Errors
    ///
    /// When the dump cannot be downloaded or read, when a station has no ski area in it, and
    /// when a file cannot be written. Nothing is written unless every station has its domain.
    pub async fn run(&self) -> Result<Vec<WrittenDomain>> {
        self.refresh_dump().await?;
        let built_at = self.cached_build_time();
        if built_at.is_none() {
            journal(
                "the build of the dump in the cache is not known: the domain files are written \
                 without a date",
            );
        }
        let domains = domains_from_dump(
            self.open(SKI_AREAS)?,
            self.open(RUNS)?,
            self.open(LIFTS)?,
            &FIRST_STATIONS,
        )?;
        fs::create_dir_all(&self.output_dir)
            .with_context(|| format!("creating {}", self.output_dir.display()))?;
        domains
            .into_iter()
            .map(|(slug, domain)| self.write_domain(&self.output_dir, slug, domain, &built_at))
            .collect()
    }

    /// Writes the domain file of the station `slug` in `directory`, dated by `built_at`.
    fn write_domain(
        &self,
        directory: &Path,
        slug: String,
        mut domain: SkiDomain,
        built_at: &Option<DumpTime>,
    ) -> Result<WrittenDomain> {
        domain.dump_built_at.clone_from(built_at);
        let text = domain_file(&domain)?;
        let path = directory.join(format!("{slug}.json"));
        fs::write(&path, &text).with_context(|| format!("writing {}", path.display()))?;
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
            figures: domain.key_figures(),
            bytes: text.len(),
            dump_built_at: domain.dump_built_at,
        })
    }

    /// Writes the domain file of every station of the catalogue (`stations/*.json`, written by
    /// [`Generator::write_stations`]) in the `domains` directory next to the cache of the dump,
    /// which git ignores: the files of a continent are too many for the repository. A station
    /// whose ski area lacks a piste or a lift gets no file and is returned with the reason.
    ///
    /// # Errors
    ///
    /// When the dump cannot be downloaded or read, when a station of the catalogue names no ski
    /// area of the dump or several (run `make stations` on the same dump first), and when a file
    /// cannot be read or written.
    pub async fn write_catalogue_domains(&self) -> Result<(Vec<WrittenDomain>, Vec<String>)> {
        self.refresh_dump().await?;
        let built_at = self.cached_build_time();
        let catalogue_dir = self
            .output_dir
            .parent()
            .context("the directory of the domain files has no parent")?
            .join("stations");
        let mut files: Vec<PathBuf> = fs::read_dir(&catalogue_dir)
            .with_context(|| format!("reading {}", catalogue_dir.display()))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<_>>()
            .with_context(|| format!("reading {}", catalogue_dir.display()))?;
        files.retain(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        });
        files.sort();
        let mut stations = Vec::new();
        for path in files {
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let listed: Vec<catalogue::CatalogueStation> = serde_json::from_str(&text)
                .with_context(|| format!("reading {}", path.display()))?;
            stations.extend(listed.iter().map(catalogue::CatalogueStation::station));
        }
        let directory = self
            .cache_dir
            .parent()
            .context("the cache of the dump has no parent")?
            .join("domains");
        fs::create_dir_all(&directory)
            .with_context(|| format!("creating {}", directory.display()))?;
        let mut written = Vec::new();
        let mut left_out = Vec::new();
        let domains = domain_of_each(
            self.open(SKI_AREAS)?,
            self.open(RUNS)?,
            self.open(LIFTS)?,
            &stations,
        )?;
        for (slug, domain) in domains {
            match domain {
                Ok(domain) => written.push(self.write_domain(&directory, slug, domain, &built_at)?),
                Err(error) => left_out.push(error.to_string()),
            }
        }
        Ok((written, left_out))
    }

    /// Downloads the dump when the cache has none of today, then writes the catalogue of the
    /// stations of `countries`: `stations/{country}.json` for each country that has a
    /// station, and `slugs.json`, next to the directory of the domain files.
    ///
    /// The lock of the slugs is `slugs.json` as it stands, with the slugs of the stations of
    /// `data/stations.json` added: a station already published keeps its address.
    ///
    /// Each station holds the figures of its domain, dated by the build time of the dump when
    /// the cache knows it: see [`catalogue::with_domain_figures`]. They are computed like the
    /// domain files, so the station and its domain file agree when both are written from the
    /// same dump.
    ///
    /// # Errors
    ///
    /// When the dump cannot be downloaded or read, and when a file cannot be read or written.
    pub async fn write_stations(&self, countries: &[&str]) -> Result<catalogue::Catalogue> {
        self.refresh_dump().await?;
        let built_at = self.cached_build_time();
        if built_at.is_none() {
            journal(
                "the build of the dump in the cache is not known: the figures of the stations \
                 are written without a date",
            );
        }
        let data_dir = self
            .output_dir
            .parent()
            .context("the directory of the domain files has no parent")?;
        let lock_path = data_dir.join("slugs.json");
        let mut lock: BTreeMap<String, String> = match fs::read_to_string(&lock_path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("reading {}", lock_path.display()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", lock_path.display()));
            }
        };
        for station in FIRST_STATIONS.iter() {
            if let Some(reference) = &station.ski_area {
                lock.entry(reference.clone())
                    .or_insert_with(|| station.slug.clone());
            }
        }
        let mut found = catalogue::catalogue(self.open(SKI_AREAS)?, countries, &lock)?;
        found.without_figures = catalogue::with_domain_figures(
            found.stations.values_mut().flatten(),
            self.open(SKI_AREAS)?,
            self.open(RUNS)?,
            self.open(LIFTS)?,
            built_at.as_ref(),
        )?;
        let directory = data_dir.join("stations");
        fs::create_dir_all(&directory)
            .with_context(|| format!("creating {}", directory.display()))?;
        for (country, stations) in &found.stations {
            let name = format!("{}.json", country.to_ascii_lowercase());
            let path = directory.join(&name);
            fs::write(&path, catalogue::catalogue_file(stations)?)
                .with_context(|| format!("writing {}", path.display()))?;
        }
        let mut text = serde_json::to_string_pretty(&found.slugs)?;
        text.push('\n');
        fs::write(&lock_path, text).with_context(|| format!("writing {}", lock_path.display()))?;
        Ok(found)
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

    /// The build time of the dump in the cache, when the download that filled the cache could
    /// tell it. `None` for a cache filled before the generator dated the dump, and for a file
    /// that does not hold a time, which is logged.
    fn cached_build_time(&self) -> Option<DumpTime> {
        let path = self.cache_dir.join(BUILD_TIME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    journal(&format!("reading {}: {error}", path.display()));
                }
                return None;
            }
        };
        DumpTime::try_from(text.trim().to_owned())
            .inspect_err(|error| journal(&format!("reading {}: {error}", path.display())))
            .ok()
    }

    /// The build time the `metadata.json` of the dump gives now. `None` when the file cannot be
    /// asked or read, which is logged: the dump is still usable, only not dated.
    async fn build_time(&self, client: &reqwest::Client) -> Option<DumpTime> {
        let url = &self.metadata_url;
        let asked = async {
            let metadata = client
                .get(url)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .with_context(|| format!("requesting {url}"))?
                .text()
                .await
                .with_context(|| format!("downloading {url}"))?;
            build_time_of(&metadata).with_context(|| format!("reading {url}"))
        };
        asked
            .await
            .inspect_err(|error: &anyhow::Error| {
                journal(&format!("the dump is not dated: {error:#}"))
            })
            .ok()
    }

    /// Makes sure the cache holds the three files of one build of the dump, and asks OpenSkiData
    /// for them only when the last request is at least a day old.
    ///
    /// The build is dated by the `metadata.json` of the dump, asked before and after the three
    /// files. The cache keeps the time only when both answers agree: a dump rebuilt during the
    /// download is kept without a date, never with the date of another build.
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
        let before = self.build_time(&client).await;
        for dataset in DATASETS {
            self.download(&client, dataset).await?;
        }
        let after = self.build_time(&client).await;
        // The date of the last dump goes before its files do: the cache never holds the files
        // of one build under the date of another.
        let built = self.cache_dir.join(BUILD_TIME);
        match fs::remove_file(&built) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("removing {}", built.display()));
            }
            _ => {}
        }
        for dataset in DATASETS {
            let path = self.cached(dataset);
            fs::rename(Self::partial(&path), &path)
                .with_context(|| format!("writing {}", path.display()))?;
        }
        match (before, after) {
            (Some(before), Some(after)) if before == after => {
                fs::write(&built, format!("{}\n", after.as_str()))
                    .with_context(|| format!("writing {}", built.display()))?;
                journal(&format!("OpenSkiData dump built at {}", after.as_str()));
            }
            (Some(before), Some(after)) => journal(&format!(
                "the dump was rebuilt during the download ({} then {}): it is kept without a date",
                before.as_str(),
                after.as_str()
            )),
            _ => {}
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
        BUILD_TIME, Collected, DATASETS, DumpError, EARTH_RADIUS_METRES, Generator, LiftTrace,
        Position, REQUEST_MARKER, build_time_of, distance_metres, domain_file, domain_of,
        domains_from_dump, lift_count,
    };
    use crate::catalogue::{CatalogueStation, with_domain_figures};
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
    use ubac_core::domain::{DumpTime, KeyFigures, SkiDomain, SkimapId, WayCategory};
    use ubac_core::stations::{FIRST_STATIONS, Station, lire_stations};

    /// Real features of the OpenSkiData dump of 2026-12-16 (format 16.0.0), whole, in the layout
    /// of the dump. The ski areas of Gourette, Grand Tourmalet and Artouste; eight of their runs,
    /// one of them an area and one for ski touring too; six of their lifts, two of them closed.
    ///
    /// For the key figures (issue #62), from the dump of 2026-12-17, with the identifier their
    /// ski area has in that build: the ski area of Saint-Lary, its shortest named piste, its
    /// platter lift "Isards", drawn as two ways end to end, and its cable car "Pic Lumière",
    /// which leaves the village far below the pistes.
    const SKI_AREAS: &str = include_str!("../tests/fixtures/openskidata-ski-areas.geojson");
    const RUNS: &str = include_str!("../tests/fixtures/openskidata-runs.geojson");
    const LIFTS: &str = include_str!("../tests/fixtures/openskidata-lifts.geojson");

    const NO_FEATURE: &str = r#"{"type": "FeatureCollection", "features": []}"#;

    /// Two points, each `[longitude, latitude]`, and the bits of the distance between them.
    const DISTANCE_CASES: [([f64; 2], [f64; 2], u64); 7] = [
        // A segment of a piste of Saint-Lary, 61 m.
        (
            [0.2185766, 42.8304613],
            [0.2180659, 42.8300627],
            0x404e_68c0_a7f2_b877,
        ),
        // The shortest step of the coordinates of the dump, 8 mm.
        (
            [0.2185766, 42.8304613],
            [0.2185767, 42.8304613],
            0x3f80_b368_f260_2806,
        ),
        // The same point.
        ([0.2185766, 42.8304613], [0.2185766, 42.8304613], 0),
        // From Gourette to Les Angles, across the Pyrenees.
        ([-0.333, 42.958], [2.06, 42.57], 0x4108_6b9a_fb2c_b1f0),
        // West of Greenwich and south of the equator.
        (
            [-70.2906, -33.3522],
            [-70.2811, -33.3449],
            0x4092_bbeb_fc02_021a,
        ),
        // A latitude beyond 45 degrees, where the sine and the cosine reduce their argument.
        ([6.8694, 45.9237], [6.8873, 45.8326], 0x40c3_f81a_93fd_f0e8),
        // Two opposite points: half the way around the sphere.
        ([0.0, 0.0], [180.0, 0.0], 0x4173_1680_a712_9443),
    ];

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
    const SAINT_LARY: (&str, Option<&str>) = ("saint-lary", Some("openstreetmap:relation/2926613"));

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
        assert!(
            text.contains(r#"},"bottom_m":1456,"top_m":2074,"lifts":2,"ways":[{"#),
            "{text}"
        );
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

        // Lengths computed from the recorded geometry with the haversine formula, outside this
        // code.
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
        // The dump writes [longitude, latitude, elevation]: a line keeps two values per point.
        let [longitude, latitude] = domain.ways[0].line[0];
        assert!((-0.4..-0.3).contains(&longitude), "longitude: {longitude}");
        assert!((42.9..43.0).contains(&latitude), "latitude: {latitude}");
    }

    // The bits come from macOS on arm64. A platform that computes a distance another way fails
    // here, before it writes a domain file that differs. They change only with the formula or
    // with the version of `libm`, and then the domain files are to regenerate.
    #[test]
    fn distance_has_the_same_bits_on_every_platform() {
        let computed = DISTANCE_CASES.map(|(from, to, _)| distance_metres(from, to));

        let differing: Vec<String> = DISTANCE_CASES
            .iter()
            .zip(computed)
            .filter(|((_, _, bits), distance)| distance.to_bits() != *bits)
            .map(|((from, to, bits), distance)| {
                format!(
                    "{from:?} to {to:?}: {distance} m is {:#018x}, not {bits:#018x}",
                    distance.to_bits()
                )
            })
            .collect();
        assert!(differing.is_empty(), "{differing:#?}");
    }

    // Along a meridian the distance is the radius times the difference of latitude. The
    // spherical law of cosines is about a millimetre away on this segment of 1.1 m, and gives 0
    // on one of 11 cm.
    #[test]
    fn distance_keeps_its_precision_on_a_short_segment() {
        let (south, north) = (42.813_f64, 42.813_01_f64);
        let expected = EARTH_RADIUS_METRES * (north - south).to_radians();

        let distance = distance_metres([0.29, south], [0.29, north]);

        assert!(
            (distance - expected).abs() < 1e-9,
            "{distance} m, expected {expected} m"
        );
    }

    // Issue #62. Elevations read in the recorded geometry, outside this code. The pistes of
    // Gourette in the sample go from 1 455.8 m to 2 074.4 m and its gondola "Ley" starts at
    // 1 176.7 m; the piste of Grand Tourmalet tops at 2 301.5 m, which rounds up.
    #[test]
    fn key_figures_are_the_altitudes_of_the_pistes_and_the_number_of_working_lifts() {
        let stations = stations(&[GOURETTE, GRAND_TOURMALET, SAINT_LARY]);

        let domains = sample_domains(&stations).expect("should build the domains");

        let figures: Vec<(&str, KeyFigures)> = domains
            .iter()
            .map(|(slug, domain)| (slug.as_str(), domain.key_figures()))
            .collect();
        assert_eq!(
            figures,
            [
                (
                    "gourette",
                    KeyFigures {
                        bottom_m: Some(1456),
                        top_m: Some(2074),
                        lifts: Some(2),
                    }
                ),
                // Its disused funicular and its abandoned chair lift are not counted.
                (
                    "grand-tourmalet",
                    KeyFigures {
                        bottom_m: Some(1774),
                        top_m: Some(2302),
                        lifts: Some(1),
                    }
                ),
                // The two ways of "Isards" are one lift, and the cable car from the village,
                // at 818.6 m, does not lower the bottom of the pistes.
                (
                    "saint-lary",
                    KeyFigures {
                        bottom_m: Some(2341),
                        top_m: Some(2342),
                        lifts: Some(2),
                    }
                ),
            ]
        );
    }

    // The two ways of "Isards" stay two lines of the map: only the count joins them.
    #[test]
    fn lift_drawn_as_several_ways_keeps_its_lines() {
        let domains = sample_domains(&stations(&[SAINT_LARY])).expect("should build the domains");

        assert_eq!(
            described(&domains[0].1),
            [
                (Some("isard"), WayCategory::Other, 2),
                (Some("Isards"), WayCategory::Lift, 3),
                (Some("Isards"), WayCategory::Lift, 12),
                (Some("Pic Lumière"), WayCategory::Lift, 3),
            ]
        );
    }

    fn trace(name: Option<&str>, kind: &str, points: &[[f64; 2]]) -> LiftTrace {
        LiftTrace {
            name: name.map(str::to_owned),
            kind: kind.to_owned(),
            points: points.to_vec(),
        }
    }

    #[test]
    fn lift_is_counted_once_however_many_ways_draw_it() {
        let [a, b, c, d] = [[0.0, 42.0], [0.1, 42.1], [0.2, 42.2], [0.3, 42.3]];
        let far = [[1.0, 43.0], [1.1, 43.1]];
        for (traces, expected, why) in [
            (vec![], 0, "no lift"),
            (
                vec![trace(Some("Isards"), "platter", &[a, b])],
                1,
                "one way",
            ),
            (
                vec![
                    trace(Some("Isards"), "platter", &[a, b]),
                    trace(Some("Isards"), "platter", &[b, c]),
                ],
                1,
                "two ways end to end",
            ),
            (
                // The middle part comes last: the first two only meet through it.
                vec![
                    trace(Some("Ayré"), "funicular", &[a, b]),
                    trace(Some("Ayré"), "funicular", &[c, d]),
                    trace(Some("Ayré"), "funicular", &[b, c]),
                ],
                1,
                "three ways in any order",
            ),
            (
                vec![
                    trace(Some("Ours"), "chair_lift", &[a, b]),
                    trace(Some("Ours"), "chair_lift", &[a, c, d]),
                ],
                1,
                "two ways from the same station",
            ),
            (
                vec![
                    trace(Some("Baby"), "drag_lift", &[a, b]),
                    trace(Some("Baby"), "drag_lift", &far),
                ],
                2,
                "two lifts of the same name side by side",
            ),
            (
                vec![
                    trace(Some("Mouscades"), "chair_lift", &[a, b]),
                    trace(Some("Mouscades"), "rope_tow", &[b, c]),
                ],
                2,
                "two types under one name",
            ),
            (
                vec![
                    trace(Some("Pic du Midi 1"), "cable_car", &[a, b]),
                    trace(Some("Pic du Midi 2"), "cable_car", &[b, c]),
                ],
                2,
                "two names",
            ),
            (
                vec![
                    trace(None, "magic_carpet", &[a, b]),
                    trace(None, "magic_carpet", &[b, c]),
                ],
                2,
                "no name to join them",
            ),
        ] {
            assert_eq!(lift_count(&traces), expected, "{why}");
        }
    }

    // GeoJSON makes the elevation optional: a dump without it still gives the lines.
    #[test]
    fn point_is_read_with_or_without_its_elevation() {
        for (text, elevation) in [
            ("[0.5, 42.5, 1752.1]", Some(1752.1)),
            ("[0.5, 42.5, 1752]", Some(1752.0)),
            ("[0.5, 42.5, 1752.1, 7]", Some(1752.1)),
            ("[0.5, 42.5, null]", None),
            ("[0.5, 42.5]", None),
        ] {
            let position: Position = serde_json::from_str(text).expect("should read the point");

            assert_eq!(position.point, [0.5, 42.5], "{text}");
            assert_eq!(position.elevation, elevation, "{text}");
        }
        for text in ["[0.5]", "[]", "[0.5, 42.5, \"high\"]"] {
            assert!(serde_json::from_str::<Position>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn points_without_an_elevation_take_no_part_in_the_altitudes() {
        let flat = RUNS
            .split("],[")
            .map(|point| match point.matches(',').count() {
                // "longitude,latitude,elevation" between two points of a line.
                2 => point.rsplit_once(',').map_or(point, |(pair, _)| pair),
                _ => point,
            })
            .collect::<Vec<_>>()
            .join("],[");

        let domains = domains_from_dump(
            SKI_AREAS.as_bytes(),
            flat.as_bytes(),
            LIFTS.as_bytes(),
            &stations(&[GOURETTE]),
        )
        .expect("should build the domain");
        let domain = &domains["gourette"];

        // Every point between the ends of a line lost its elevation, 19 of the 21 points of
        // "L'Edelweiss": the lines are whole, and the ends that kept theirs hold the extremes.
        assert_eq!(domain.ways.len(), 7);
        assert_eq!(
            domain.key_figures(),
            KeyFigures {
                bottom_m: Some(1456),
                top_m: Some(2074),
                lifts: Some(2),
            },
            "the points that still have an elevation give the altitudes"
        );
        assert_eq!(
            Collected::default().key_figures(),
            KeyFigures::default(),
            "nothing known, nothing written"
        );
        let unknown = domain_of(None, KeyFigures::default(), Vec::new());
        let text = domain_file(&unknown).expect("should serialize");
        assert_eq!(text, "{\"km\":{},\"ways\":[]}\n");
    }

    #[test]
    fn domain_file_is_one_line_of_json_in_the_shape_of_the_route() {
        let domains = sample_domains(&stations(&[GRAND_TOURMALET])).expect("should build");

        let text = domain_file(&domains[0].1).expect("should serialize the domain");

        assert!(text.starts_with(r#"{"km":{"autre":"#), "{text}");
        assert!(
            text.contains(
                r#"},"skimap":"851","bottom_m":1774,"top_m":2302,"lifts":1,"ways":[{"name":"La Verte","category":"autre","line":[["#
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

        let figures = reversed.key_figures();
        let again = domain_of(reversed.skimap, figures, reversed.ways);

        assert_eq!(again, domains[0].1);
    }

    // The files of `data/domains` are what this generator writes: a file changed by hand, or
    // written by another version of the generator, is found here. They are read from the
    // repository, where the site (`ubac-web`) embeds them from.
    #[test]
    fn committed_domain_files_are_the_ones_the_generator_writes() {
        let directory = Generator::for_repository().output_dir;
        for station in FIRST_STATIONS.iter() {
            let path = directory.join(format!("{}.json", station.slug));
            let committed = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("should read {}: {error}", path.display()));
            let domain: SkiDomain = serde_json::from_str(&committed).expect("should parse");

            let figures = domain.key_figures();
            // The date is the one of the dump: the generator gives it to the domain it built.
            let built_at = domain.dump_built_at.clone();

            let mut rebuilt = domain_of(domain.skimap, figures, domain.ways);
            rebuilt.dump_built_at = built_at;
            let written = domain_file(&rebuilt).expect("should serialize");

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

    /// A line of the catalogue for the ski area `ski_area`, without figures yet.
    fn catalogue_station(slug: &str, ski_area: &str) -> CatalogueStation {
        serde_json::from_value(serde_json::json!({
            "slug": slug, "nom": slug, "pays": "FR", "lat": 42.9, "lon": 0.0, "alt": 1800,
            "ski_area": ski_area
        }))
        .expect("should read the station")
    }

    // Issue #101: a station of the catalogue holds the figures of the domain file the same dump
    // gives it, computed by the same code, and dated by that dump. They follow the source in its
    // line, in the order of the domain file.
    #[test]
    fn catalogue_station_holds_the_figures_of_its_domain_file() {
        let mut listed = [
            catalogue_station("gourette", "openstreetmap:relation/4631854"),
            catalogue_station("saint-lary", "openstreetmap:relation/2926613"),
        ];
        let built_at = DumpTime::try_from("2026-12-16T23:43:57.227Z".to_owned())
            .expect("should be a UTC time");

        let without = with_domain_figures(
            listed.iter_mut(),
            SKI_AREAS.as_bytes(),
            RUNS.as_bytes(),
            LIFTS.as_bytes(),
            Some(&built_at),
        )
        .expect("should read the dump");

        let domains =
            sample_domains(&stations(&[GOURETTE, SAINT_LARY])).expect("should build the domains");
        assert!(without.is_empty(), "{without:?}");
        for (station, (slug, domain)) in listed.iter().zip(&domains) {
            assert_eq!(&station.slug, slug);
            let mut expected = domain.figures();
            expected.dump_built_at = Some(built_at.clone());
            assert_eq!(station.station().domain_figures(), Some(expected), "{slug}");
        }
        let line = serde_json::to_string(&listed[1]).expect("should write the line");
        assert!(
            line.contains(r#""ski_area":"openstreetmap:relation/2926613","km":{""#),
            "{line}"
        );
        assert!(
            line.ends_with(r#","lifts":2,"dump_built_at":"2026-12-16T23:43:57.227Z"}"#),
            "{line}"
        );
    }

    // A ski area without a lift in operation has no domain file: its station keeps its line in
    // the catalogue, without a figure, and is named with the reason.
    #[test]
    fn catalogue_station_without_a_domain_keeps_its_line_without_figures() {
        let mut listed = [catalogue_station(
            "gourette",
            "openstreetmap:relation/4631854",
        )];

        let without = with_domain_figures(
            listed.iter_mut(),
            SKI_AREAS.as_bytes(),
            RUNS.as_bytes(),
            NO_FEATURE.as_bytes(),
            None,
        )
        .expect("should read the dump");

        assert_eq!(listed[0].station().domain_figures(), None);
        assert_eq!(without.len(), 1, "{without:?}");
        assert!(
            without[0].starts_with(
                "station gourette: the ski area openstreetmap:relation/4631854 has no lift in \
                 operation"
            ),
            "{without:?}"
        );
        let line = serde_json::to_string(&listed[0]).expect("should write the line");
        assert!(
            line.ends_with(r#""ski_area":"openstreetmap:relation/4631854"}"#),
            "{line}"
        );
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
        (format!("{}/geojson", serve(stand_in).await), requests)
    }

    /// The `metadata.json` of the dump read on 2026-12-17, cut down to what dates it.
    const METADATA: &str = r#"{"version":1,"formatVersion":"16.0.0","bbox":null,
        "source":{"openStreetMap":{"dataTimestamp":"2026-12-16T01:00:00.000Z"}},
        "run":{"startedAt":"2026-12-16T23:33:59.572Z","finishedAt":"2026-12-16T23:43:57.227Z",
        "durationSeconds":598}}"#;

    /// The build time of [`METADATA`].
    const BUILT_AT: &str = "2026-12-16T23:43:57.227Z";

    /// Serves a stand-in for the `metadata.json` of the dump, which gives the build times
    /// `finished_at` one request after the other, and the last one from then on. Returns its
    /// address.
    async fn metadata_stand_in(finished_at: &[&str]) -> String {
        let answers: Vec<String> = finished_at
            .iter()
            .map(|time| METADATA.replace(BUILT_AT, time))
            .collect();
        let asked = Arc::new(Mutex::new(0_usize));
        let answer = async move |State(asked): State<Arc<Mutex<usize>>>| {
            let mut asked = asked.lock().expect("should lock the count");
            let position = (*asked).min(answers.len() - 1);
            *asked += 1;
            answers[position].clone()
        };
        let stand_in = Router::new()
            .route("/metadata.json", axum::routing::get(answer))
            .with_state(asked);
        format!("{}/metadata.json", serve(stand_in).await)
    }

    /// Serves `stand_in` on a free loopback port and returns its address.
    async fn serve(stand_in: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("should bind a free loopback port");
        let address = listener
            .local_addr()
            .expect("should read the local address");
        tokio::spawn(async move { axum::serve(listener, stand_in).await });
        format!("http://{address}")
    }

    fn generator(endpoint: &str, directory: &tempfile::TempDir) -> Generator {
        Generator {
            endpoint: endpoint.to_owned(),
            // Nothing answers there: the dump of these tests is not dated, unless a test says
            // where its `metadata.json` is.
            metadata_url: "http://127.0.0.1:1/metadata.json".to_owned(),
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
    fn build_time_is_the_end_of_the_run_in_the_metadata_of_the_dump() {
        let built = build_time_of(METADATA).expect("should read the metadata");

        assert_eq!(built.as_str(), BUILT_AT);
        assert_eq!(built.utc_day(), "2026-12-16");
        for metadata in [
            r#"{"version":1}"#,
            r#"{"run":{"startedAt":"2026-12-16T23:33:59.572Z"}}"#,
            r#"{"run":{"finishedAt":"yesterday"}}"#,
            r#"{"run":{"finishedAt":"2026-12-16T23:43:57+01:00"}}"#,
            "not JSON",
        ] {
            assert!(build_time_of(metadata).is_err(), "{metadata}");
        }
    }

    // The sample lacks ski areas, so no domain file is written: these tests read the date the
    // cache keeps, which `run` writes in every file.
    #[tokio::test]
    async fn dump_is_dated_by_its_metadata_and_keeps_its_date_in_the_cache() {
        let (endpoint, _) = openskidata_stand_in(true).await;
        let directory = tempfile::tempdir().expect("should create a directory");
        let mut generator = generator(&endpoint, &directory);
        generator.metadata_url = metadata_stand_in(&[BUILT_AT]).await;

        generator.run().await.expect_err("should lack ski areas");
        let downloaded = generator.cached_build_time();
        // Nothing answers any more: the date is read from the cache, as the dump is.
        generator.metadata_url = "http://127.0.0.1:1/metadata.json".to_owned();
        generator.run().await.expect_err("should lack ski areas");

        assert_eq!(downloaded.as_ref().map(DumpTime::as_str), Some(BUILT_AT));
        assert_eq!(generator.cached_build_time(), downloaded);
    }

    #[tokio::test]
    async fn dump_rebuilt_during_the_download_or_without_metadata_has_no_date() {
        let (endpoint, _) = openskidata_stand_in(true).await;
        let rebuilt = metadata_stand_in(&[BUILT_AT, "2026-12-17T23:44:02.118Z"]).await;
        for metadata_url in [rebuilt.as_str(), "http://127.0.0.1:1/metadata.json"] {
            let directory = tempfile::tempdir().expect("should create a directory");
            let mut generator = generator(&endpoint, &directory);
            generator.metadata_url = metadata_url.to_owned();

            generator.run().await.expect_err("should lack ski areas");

            assert_eq!(generator.cached_build_time(), None, "{metadata_url}");
            for dataset in DATASETS {
                assert!(generator.cached(dataset).is_file(), "{dataset}");
            }
        }
    }

    // A dump that cannot be dated takes the place of a dated one: its files must not keep the
    // date of the build before.
    #[tokio::test]
    async fn refreshed_dump_never_keeps_the_date_of_the_dump_before() {
        let (endpoint, _) = openskidata_stand_in(true).await;
        let directory = tempfile::tempdir().expect("should create a directory");
        let mut generator = generator(&endpoint, &directory);
        generator.metadata_url = metadata_stand_in(&[BUILT_AT]).await;
        generator.run().await.expect_err("should lack ski areas");
        date_request(&generator, Duration::from_secs(25 * 60 * 60));
        generator.metadata_url = "http://127.0.0.1:1/metadata.json".to_owned();

        generator.run().await.expect_err("should lack ski areas");

        assert_eq!(generator.cached_build_time(), None);
    }

    #[test]
    fn cached_build_time_refuses_a_file_that_holds_no_time() {
        let directory = tempfile::tempdir().expect("should create a directory");
        let generator = generator("http://127.0.0.1:1/geojson", &directory);
        fs::create_dir_all(&generator.cache_dir).expect("should create the cache");

        assert_eq!(generator.cached_build_time(), None, "no file");
        fs::write(generator.cache_dir.join(BUILD_TIME), "yesterday\n").expect("should write");
        assert_eq!(generator.cached_build_time(), None, "not a time");
        fs::write(
            generator.cache_dir.join(BUILD_TIME),
            format!("{BUILT_AT}\n"),
        )
        .expect("should write");
        assert_eq!(
            generator.cached_build_time().as_ref().map(DumpTime::as_str),
            Some(BUILT_AT)
        );
    }
}
