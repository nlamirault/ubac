// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The ski domain of a station: its pistes and lifts, read in OpenStreetMap through Overpass.
use crate::cache::{CACHE_WEEK, Cached, cached};
use crate::stations::{Station, station_par_slug};
use crate::upstream::{CLIENT, Upstream, journal};
use anyhow::Result;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use core::time::Duration;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Overpass API endpoint, the public instance. The router keeps it in its state, so a test can
/// point the piste route at a local stand-in and never reach Overpass.
pub(crate) const OVERPASS_ENDPOINT: &str = "https://overpass-api.de/api/interpreter";

/// Radius of the Overpass query around the coordinates of a station, in metres. `station.html`
/// tells the visitor about it ("dans un rayon de 4 km").
const DOMAIN_RADIUS_METRES: u32 = 4000;

/// Longest run of the Overpass query on the Overpass server, in seconds: the `[timeout:…]` of the
/// query.
const OVERPASS_QUERY_SECONDS: u32 = 25;

/// How long the server waits for Overpass. A request can wait 15 seconds for a slot on the
/// Overpass server ("Requests stay enqueued up to 15 seconds", Overpass manual, "Commons"), then
/// run for [`OVERPASS_QUERY_SECONDS`]; on 2026-12-15 the public instance took 35 to 40 seconds to
/// answer this query. The visitor does not wait for it: the page shows its forecast first and
/// asks for the pistes after.
const OVERPASS_TIMEOUT: Duration = Duration::from_secs(60);

/// Mean radius of the Earth in metres, the one MapLibre uses for `LngLat.distanceTo`: the
/// lengths are the ones the browser computed before the server did.
const EARTH_RADIUS_METRES: f64 = 6_371_008.8;

/// Overpass query for the downhill pistes and the lifts around a station, with the tags and the
/// geometry of each way.
fn overpass_query(station: &Station) -> String {
    let around = format!(
        "(around:{DOMAIN_RADIUS_METRES},{},{})",
        station.lat, station.lon
    );
    format!(
        "[out:json][timeout:{OVERPASS_QUERY_SECONDS}];\
         (way[\"piste:type\"=\"downhill\"]{around};way[\"aerialway\"]{around};);\
         out tags geom;"
    )
}

/// What is read from an Overpass answer in JSON. The other fields are skipped without being
/// kept: version, generator, and for each way its id, its bounds and most of its tags.
#[derive(Debug, Deserialize)]
struct OverpassAnswer {
    elements: Vec<OverpassWay>,
    /// Message of a query that failed while it ran: Overpass still answers 200, with the
    /// elements it had found so far (`Output_JSON::write_footer`, in the Overpass API source).
    remark: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OverpassWay {
    #[serde(default)]
    geometry: Vec<OverpassPoint>,
    #[serde(default)]
    tags: OverpassTags,
}

#[derive(Debug, Deserialize)]
struct OverpassPoint {
    lat: f64,
    lon: f64,
}

#[derive(Debug, Default, Deserialize)]
struct OverpassTags {
    aerialway: Option<String>,
    name: Option<String>,
    #[serde(rename = "piste:name")]
    piste_name: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    #[serde(rename = "piste:difficulty")]
    difficulty: Option<String>,
}

/// Kind of a way of a ski domain: a lift, or a piste by its difficulty. The names in the JSON are
/// the keys of `PISTES` in `commun.js`, which holds the label and the colour of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum WayCategory {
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

impl OverpassTags {
    fn category(&self) -> WayCategory {
        if self.aerialway.is_some() {
            return WayCategory::Lift;
        }
        match self.difficulty.as_deref() {
            Some("novice") => WayCategory::Novice,
            Some("easy") => WayCategory::Easy,
            Some("intermediate") => WayCategory::Intermediate,
            Some("advanced") => WayCategory::Advanced,
            _ => WayCategory::Other,
        }
    }

    /// Name to show for the way: its name, else its piste name, else its reference.
    fn into_name(self) -> Option<String> {
        [self.name, self.piste_name, self.reference]
            .into_iter()
            .flatten()
            .find(|name| !name.is_empty())
    }
}

/// Distance between two points in metres, on a sphere: the formula of MapLibre's
/// `LngLat.distanceTo`.
fn distance_metres(from: &OverpassPoint, to: &OverpassPoint) -> f64 {
    let (from_lat, to_lat) = (from.lat.to_radians(), to.lat.to_radians());
    let cosine = from_lat.sin() * to_lat.sin()
        + from_lat.cos() * to_lat.cos() * (to.lon - from.lon).to_radians().cos();
    EARTH_RADIUS_METRES * cosine.min(1.0).acos()
}

/// A piste or a lift of the answer of /api/pistes/{slug}.
#[derive(Debug, Serialize)]
struct DomainWay {
    /// `null` for a way without a name: the page then shows the label of its category.
    name: Option<String>,
    category: WayCategory,
    /// Points of the way, each `[longitude, latitude]`: the coordinates of a GeoJSON LineString.
    line: Vec<[f64; 2]>,
}

/// Answer of /api/pistes/{slug}: what the station page shows of the Overpass answer, and nothing
/// else.
#[derive(Debug, Serialize)]
pub(crate) struct SkiDomain {
    /// Kilometres of ways of each category that has at least one way.
    km: BTreeMap<WayCategory, f64>,
    ways: Vec<DomainWay>,
}

/// Why the body of an Overpass answer could not be used.
#[derive(Debug)]
enum DomainError {
    /// The body is not the JSON of an Overpass answer.
    Json(serde_json::Error),
    /// The query failed while it ran: the elements are missing or incomplete.
    Remark(String),
}

impl core::fmt::Display for DomainError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Json(error) => write!(f, "unexpected Overpass answer: {error}"),
            Self::Remark(remark) => write!(f, "Overpass could not run the query: {remark}"),
        }
    }
}

impl core::error::Error for DomainError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Remark(_) => None,
        }
    }
}

impl From<serde_json::Error> for DomainError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Reads the body of an Overpass answer into the ski domain the station page shows. No network
/// here: the function is tested on a recorded answer.
///
/// An answer with a `remark` is refused even when it holds elements: stored for a week, it
/// would show a part of the domain as the whole. An answer without any element is a domain
/// without pistes, which the page says in its own words.
fn parse_domain(body: &str) -> Result<SkiDomain, DomainError> {
    let answer: OverpassAnswer = serde_json::from_str(body)?;
    if let Some(remark) = answer.remark {
        return Err(DomainError::Remark(remark));
    }
    let mut metres: BTreeMap<WayCategory, f64> = BTreeMap::new();
    let ways = answer
        .elements
        .into_iter()
        .map(|way| {
            let category = way.tags.category();
            let length: f64 = way
                .geometry
                .windows(2)
                .map(|pair| distance_metres(&pair[0], &pair[1]))
                .sum();
            *metres.entry(category).or_default() += length;
            DomainWay {
                name: way.tags.into_name(),
                category,
                line: way
                    .geometry
                    .iter()
                    .map(|point| [point.lon, point.lat])
                    .collect(),
            }
        })
        .collect();
    // To the metre: the page shows a tenth of a kilometre.
    let km = metres
        .into_iter()
        .map(|(category, metres)| (category, metres.round() / 1000.0))
        .collect();
    Ok(SkiDomain { km, ways })
}

/// Ski domain around `station`, asked to the Overpass API at `endpoint`.
async fn fetch_domain(endpoint: &str, station: &Station) -> Result<SkiDomain> {
    let body = CLIENT
        .post(endpoint)
        .timeout(OVERPASS_TIMEOUT)
        .form(&[("data", overpass_query(station))])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse_domain(&body)?)
}

/// Pistes and lifts around a station, read in OpenStreetMap through Overpass, for its page:
/// /api/pistes/{slug}. An unknown slug answers 404 before any call to Overpass.
///
/// The server reduces the Overpass answer instead of relaying its bytes. It has to read it in
/// any case, to refuse a failed query before the answer is stored for a week, and the page needs
/// a part of it: for Gourette on 2026-12-15, 81 kB from Overpass became 32 kB here, and for Grand
/// Tourmalet 117 kB became 48 kB. Reading and writing such an answer took 0.3 ms on a laptop,
/// far from megabytes of geometry and from the 10 ms of CPU a Worker of the free plan has per
/// request, and it happens once a week per station where the Worker cache stores.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn ski_domain(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<SkiDomain>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let domain = fetch_domain(&upstream.overpass_endpoint, station)
        .await
        .map_err(|e| {
            journal(&format!("pistes of {}: {e:#}", station.slug));
            StatusCode::BAD_GATEWAY
        })?;
    Ok(cached(CACHE_WEEK, Json(domain)))
}
