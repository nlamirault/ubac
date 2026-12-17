// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The forecasts: the Open-Meteo types, the requests in batches, the bulletins and their routes.
use crate::cache::{CACHE_BULLETINS, CACHE_FORECAST, Cached, cached, store_json, stored_text};
use crate::domain::{DomainSummary, stored_summary};
use crate::upstream::{CLIENT, Clock, Upstream, journal};
use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use core::time::Duration;
use serde::{Deserialize, Serialize};
use ubac_core::stations::{STATIONS, Station, station_par_slug, stations_in_country};
use ubac_core::status::Timestamp;

/// Prévision d'une station pour un jour. A measure that Open-Meteo did not give is `None`, written
/// `null` in the JSON: the pages show a dash in its place.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct Jour {
    /// Neige au sol à midi.
    pub(crate) neige_cm: Option<f64>,
    /// Chute de neige prévue dans la journée.
    pub(crate) fraiche_cm: Option<f64>,
    pub(crate) vent_kmh: Option<f64>,
    pub(crate) temp_min: Option<f64>,
    pub(crate) temp_max: Option<f64>,
    /// Code météo WMO.
    pub(crate) code: Option<u64>,
}

/// Bulletin d'une station : la station et ses prévisions, jour par jour.
#[derive(Debug, Serialize)]
pub(crate) struct Bulletin<'a> {
    /// Écrite à plat : slug, nom, pays, lat, lon et alt sont au même niveau que `jours`. Le slug
    /// sert d'adresse à la fiche, /{lang}/resort/{slug}.
    #[serde(flatten)]
    pub(crate) station: &'a Station,
    /// One forecast per day of the answer, in the order of its `dates`.
    pub(crate) jours: Vec<Jour>,
}

/// The bulletins of some stations over the days they share. It is the answer of /api/stations
/// and what the pages are written from. There is at least one day and one station, and every
/// station has one forecast per day.
#[derive(Debug, Serialize)]
pub(crate) struct Reponse<'a> {
    pub(crate) dates: Vec<String>,
    pub(crate) stations: Vec<Bulletin<'a>>,
}

impl Reponse<'_> {
    /// The bulletins of the stations of the country `code`, whatever its case, over the same
    /// days: what a country page shows of the bulletins of every station.
    pub(crate) fn in_country(mut self, code: &str) -> Self {
        self.stations
            .retain(|bulletin| bulletin.station.pays.eq_ignore_ascii_case(code));
        self
    }
}

/// Forecast of one location, as Open-Meteo answers it. Only the fields the site reads are kept.
/// It is also what /api/forecast/{slug} sends to the station page, under `meteo`.
#[derive(Debug, Deserialize, Serialize)]
struct Forecast {
    /// Offset of the time zone of the location from UTC at the time of the answer, in seconds,
    /// east of Greenwich positive. The requests send `timezone=auto`, so it is the zone of the
    /// place: the answer recorded on 2026-12-17 for Gourette holds `"utc_offset_seconds":3600`
    /// next to `"timezone":"Europe/Paris"` and `"timezone_abbreviation":"GMT+1"`. The page
    /// writes the time of the fetch with it, without a time zone database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    utc_offset_seconds: Option<i32>,
    /// Conditions at the time of the answer. Only the station query asks for them: the answer to
    /// the query of the bulletins has none, and none is written back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current: Option<Current>,
    hourly: Hourly,
    daily: Daily,
}

/// Current conditions of a forecast, "based on 15-minutely weather model data"
/// (open-meteo.com/en/docs, read on 2026-12-16). Every measure can be absent or `null`.
#[derive(Debug, Deserialize, Serialize)]
struct Current {
    /// Air temperature at 2 m, in °C.
    temperature_2m: Option<f64>,
    /// WMO weather code.
    weather_code: Option<u64>,
    /// Wind speed at 10 m, in km/h.
    wind_speed_10m: Option<f64>,
    /// Wind gusts at 10 m, in km/h.
    wind_gusts_10m: Option<f64>,
    /// Altitude above sea level of the 0 °C level, in metres.
    freezing_level_height: Option<f64>,
}

/// Hourly series of a forecast. A value can be `null` (seen on 2026-12-15 with
/// `models=meteofrance_arome_france`, past the range of the model) and a whole series can be
/// absent: both are read as missing values, never as an error.
#[derive(Debug, Deserialize, Serialize)]
struct Hourly {
    /// Local timestamps, `YYYY-MM-DDTHH:MM`.
    time: Vec<String>,
    /// Snow depth, in metres.
    #[serde(default)]
    snow_depth: Vec<Option<f64>>,
    /// Altitude above sea level of the 0 °C level, in metres. Open-Meteo has no daily form of
    /// it: the day reads its 12:00 value, as it does for the snow depth.
    #[serde(default)]
    freezing_level_height: Vec<Option<f64>>,
}

/// Daily series of a forecast, with the same tolerance for missing values as [`Hourly`].
#[derive(Debug, Deserialize, Serialize)]
struct Daily {
    /// Local days, `YYYY-MM-DD`.
    time: Vec<String>,
    /// WMO weather codes.
    #[serde(default)]
    weather_code: Vec<Option<u64>>,
    /// Snowfall, in centimetres.
    #[serde(default)]
    snowfall_sum: Vec<Option<f64>>,
    /// Wind speed, in km/h.
    #[serde(default)]
    wind_speed_10m_max: Vec<Option<f64>>,
    /// Wind gusts, in km/h.
    #[serde(default)]
    wind_gusts_10m_max: Vec<Option<f64>>,
    /// Temperatures, in °C.
    #[serde(default)]
    temperature_2m_min: Vec<Option<f64>>,
    #[serde(default)]
    temperature_2m_max: Vec<Option<f64>>,
}

/// Value of a series at `position`, if Open-Meteo gave one.
fn value_at<T: Copy>(series: &[Option<T>], position: usize) -> Option<T> {
    series.get(position).copied().flatten()
}

impl Forecast {
    /// Forecast of the day `date` (`YYYY-MM-DD`), which sits at `position` in the daily series.
    fn day(&self, date: &str, position: usize) -> Jour {
        let daily = &self.daily;
        Jour {
            neige_cm: snow_depth_at_noon(&self.hourly, date).map(|metres| metres * 100.0),
            fraiche_cm: value_at(&daily.snowfall_sum, position),
            vent_kmh: value_at(&daily.wind_speed_10m_max, position),
            temp_min: value_at(&daily.temperature_2m_min, position),
            temp_max: value_at(&daily.temperature_2m_max, position),
            code: value_at(&daily.weather_code, position),
        }
    }
}

/// Value of the hourly `series` at 12:00 local time on `date` (`YYYY-MM-DD`). The entry is found
/// by its timestamp in `hourly.time`, never by its position: a day does not have to hold 24
/// values. `None` when the day has no 12:00 entry or when the entry holds no number.
fn value_at_noon(hourly: &Hourly, series: &[Option<f64>], date: &str) -> Option<f64> {
    let noon = format!("{date}T12:00");
    let position = hourly.time.iter().position(|time| *time == noon)?;
    value_at(series, position)
}

/// Snow depth in metres at 12:00 local time on `date`, read by its timestamp.
fn snow_depth_at_noon(hourly: &Hourly, date: &str) -> Option<f64> {
    value_at_noon(hourly, &hourly.snow_depth, date)
}

/// Altitude in metres of the 0 °C level at 12:00 local time on `date`, read by its timestamp.
fn freezing_level_at_noon(hourly: &Hourly, date: &str) -> Option<f64> {
    value_at_noon(hourly, &hourly.freezing_level_height, date)
}

/// Why the body of an Open-Meteo answer could not be used.
#[derive(Debug)]
enum ForecastError {
    /// The body is not the JSON of a forecast, or of a list of forecasts.
    Json(serde_json::Error),
    /// Open-Meteo did not answer with one forecast per requested location.
    LocationCount { expected: usize, received: usize },
}

impl core::fmt::Display for ForecastError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Json(error) => write!(f, "unexpected Open-Meteo answer: {error}"),
            Self::LocationCount { expected, received } => write!(
                f,
                "Open-Meteo answered for {received} locations out of {expected}"
            ),
        }
    }
}

impl core::error::Error for ForecastError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::LocationCount { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ForecastError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Reads the body of an Open-Meteo answer for `expected` locations, in the order of the request.
/// Open-Meteo answers with one object for a single location and with a list of objects for
/// several ("the JSON output changes to a list of structures", open-meteo.com/en/docs): both
/// shapes are read. No network here: the function is tested on recorded answers.
fn parse_forecasts(body: &str, expected: usize) -> Result<Vec<Forecast>, ForecastError> {
    let forecasts: Vec<Forecast> = if body.trim_start().starts_with('[') {
        serde_json::from_str(body)?
    } else {
        vec![serde_json::from_str(body)?]
    };
    if forecasts.len() == expected {
        Ok(forecasts)
    } else {
        Err(ForecastError::LocationCount {
            expected,
            received: forecasts.len(),
        })
    }
}

/// Open-Meteo forecast endpoint. The router keeps it in its state, so a test can point the
/// forecast routes at a local stand-in and never reach Open-Meteo.
pub(crate) const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

/// Number of days of a forecast, today included: the `forecast_days` of [`FORECAST_PARAMETERS`].
/// A country page has one address per day, counted from today under this number.
pub(crate) const FORECAST_DAYS: usize = 7;

/// What the request of the bulletins asks for (the country pages, the home page and
/// /api/stations): the series read into [`Jour`], over 7 days, each location in its own time zone.
const FORECAST_PARAMETERS: &str = "hourly=snow_depth\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=7&timezone=auto";

/// Number of days of the forecast of a station page, today included: the `forecast_days` of
/// [`STATION_PARAMETERS`]. Open-Meteo allows up to 16 (open-meteo.com/en/docs, read on
/// 2026-12-16). The days past [`FORECAST_DAYS`] are shown apart, as less certain.
const STATION_FORECAST_DAYS: usize = 14;

/// What the request of a station page asks for: the series of the bulletins, with the current
/// conditions, the gusts and the altitude of the 0 °C level, over 14 days. Names and units were
/// read in the Open-Meteo documentation on 2026-12-16: `wind_gusts_10m` and `wind_gusts_10m_max`
/// in km/h, `freezing_level_height` in metres above sea level, hourly only.
///
/// The request holds one location, or two for a station asked at both ends of its pistes: see
/// [`Altitudes`]. The documentation names no variable that `elevation` adjusts ("the elevation
/// used for statistical downscaling", which also "effects which grid-cell is selected", read on
/// 2026-12-17). In the answer recorded that day for the bottom and the top of Gourette the two
/// locations are two grid cells, and every series asked here differs between them.
const STATION_PARAMETERS: &str = "current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
    &hourly=snow_depth,freezing_level_height\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=14&timezone=auto";

/// Gusts above this speed, in km/h, make a day of strong wind: the page says that the lifts at
/// the top may stop. A first value, to adjust with use.
pub(crate) const STRONG_GUST_KMH: f64 = 60.0;

/// Which of the two requests a forecast URL carries.
#[derive(Clone, Copy, Debug)]
enum Query {
    /// The seven days of the bulletins, for any number of stations.
    Bulletins,
    /// The detailed forecast of one station page.
    Station,
}

impl Query {
    fn parameters(self) -> &'static str {
        match self {
            Self::Bulletins => FORECAST_PARAMETERS,
            Self::Station => STATION_PARAMETERS,
        }
    }
}

/// Most locations sent to Open-Meteo in one request. Open-Meteo documents no maximum, but its
/// front server refuses a long URL: on 2026-12-15 a request for 500 locations (a URL of about
/// 7 kB) was answered and one for 1000 (about 14 kB) got `414 Request-URI Too Large`. With
/// coordinates of three decimals a station takes under 30 characters of the URL, so 100 stations
/// stay near 3 kB, well under that.
const MAX_LOCATIONS_PER_REQUEST: usize = 100;

/// One location of a forecast request: a point, and the elevation its forecast is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Location {
    lat: f64,
    lon: f64,
    /// Metres above sea level: the `elevation` Open-Meteo adapts the forecast to.
    elevation: u32,
}

impl Location {
    /// `station` at `elevation`.
    const fn at(station: &Station, elevation: u32) -> Self {
        Self {
            lat: station.lat,
            lon: station.lon,
            elevation,
        }
    }

    /// `station` at its reference altitude, the `alt` of `stations.json`.
    const fn reference(station: &Station) -> Self {
        Self::at(station, station.alt)
    }
}

/// URL of the forecast of `locations` at `endpoint` for `query`, the only place where the
/// Open-Meteo query is written. Latitudes, longitudes and elevations are comma separated lists in
/// the same order, one entry per location, and Open-Meteo answers in that order. The same point
/// may be listed twice with two elevations: it is then two locations of the answer.
fn forecast_url(endpoint: &str, locations: &[Location], query: Query) -> String {
    let list =
        |field: fn(&Location) -> String| locations.iter().map(field).collect::<Vec<_>>().join(",");
    format!(
        "{endpoint}?latitude={}&longitude={}&elevation={}&{}",
        list(|location| location.lat.to_string()),
        list(|location| location.lon.to_string()),
        list(|location| location.elevation.to_string()),
        query.parameters(),
    )
}

/// How long a page waits for Open-Meteo, which answers a bulletin in well under a second: past
/// that, the page leaves with its frame and says that the forecast is unavailable. The /api/
/// routes keep the longer wait of the HTTP client and of the platform.
const PAGE_FORECAST_TIMEOUT: Duration = Duration::from_secs(4);

/// Body of the answer to a GET request, when its status is a success. `timeout` bounds the whole
/// request; without it the request keeps the limit of the HTTP client.
async fn body(url: String, timeout: Option<Duration>) -> Result<String> {
    let request = CLIENT.get(url);
    let request = match timeout {
        Some(timeout) => request.timeout(timeout),
        None => request,
    };
    Ok(request.send().await?.error_for_status()?.text().await?)
}

/// Forecasts of `stations`, in their order, asked at `endpoint` in requests of at most `size`
/// locations.
/// `fetch` answers the body of a URL: the network in the handlers, recorded answers in the tests.
/// The requests run one after the other: this needs neither threads nor a runtime, so it works
/// the same on the local server and on the Worker.
async fn forecasts_in_batches<F, Fut>(
    endpoint: &str,
    stations: &[&Station],
    size: usize,
    fetch: F,
) -> Result<Vec<Forecast>>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let mut forecasts = Vec::with_capacity(stations.len());
    for batch in stations.chunks(size.max(1)) {
        let locations: Vec<Location> = batch
            .iter()
            .map(|station| Location::reference(station))
            .collect();
        let answer = fetch(forecast_url(endpoint, &locations, Query::Bulletins)).await?;
        forecasts.extend(parse_forecasts(&answer, batch.len())?);
    }
    Ok(forecasts)
}

/// Forecasts of `stations`, in their order, from the Open-Meteo API at `endpoint`. Each request
/// waits at most `timeout`, when there is one.
async fn fetch_forecasts(
    endpoint: &str,
    stations: &[&Station],
    timeout: Option<Duration>,
) -> Result<Vec<Forecast>> {
    let fetch = |url| body(url, timeout);
    forecasts_in_batches(endpoint, stations, MAX_LOCATIONS_PER_REQUEST, fetch).await
}

/// Jours que toutes les stations ont en commun. Avec `timezone=auto`, Open-Meteo compte les jours
/// de chaque station dans son propre fuseau : au même instant, le premier jour n'est pas le même
/// partout. Rend ces dates et, pour chaque station, la position de la première dans ses jours.
fn jours_communs(meteo: &[Forecast]) -> Result<(Vec<String>, Vec<usize>)> {
    let dates: Vec<String> = meteo
        .first()
        .context("aucune station dans la réponse")?
        .daily
        .time
        .iter()
        .filter(|date| meteo.iter().all(|m| m.daily.time.contains(date)))
        .cloned()
        .collect();
    let premiere = dates.first().context("aucun jour commun aux stations")?;
    let debuts = meteo
        .iter()
        .map(|m| m.daily.time.iter().position(|date| date == premiere))
        .collect::<Option<Vec<_>>>()
        .context("premier jour absent d'une station")?;
    Ok((dates, debuts))
}

/// Bulletins of `stations` from their `forecasts`, given in the same order. A measure that is
/// missing for one station on one day is `None` in its bulletin: the other figures are kept.
fn bulletins<'a>(stations: &[&'a Station], forecasts: &[Forecast]) -> Result<Reponse<'a>> {
    anyhow::ensure!(
        stations.len() == forecasts.len(),
        "{} forecasts for {} stations",
        forecasts.len(),
        stations.len()
    );
    let (dates, debuts) = jours_communs(forecasts)?;
    let stations = stations
        .iter()
        .zip(forecasts)
        .zip(&debuts)
        .map(|((station, forecast), debut)| Bulletin {
            station,
            jours: dates
                .iter()
                .enumerate()
                .map(|(jour, date)| forecast.day(date, debut + jour))
                .collect(),
        })
        .collect();
    Ok(Reponse { dates, stations })
}

/// Prévisions sur 7 jours de `stations`. Deux stations de fuseaux éloignés n'ont que 6 jours en
/// commun pendant une partie de la journée.
async fn previsions<'a>(
    endpoint: &str,
    stations: &[&'a Station],
    timeout: Option<Duration>,
) -> Result<Reponse<'a>> {
    bulletins(
        stations,
        &fetch_forecasts(endpoint, stations, timeout).await?,
    )
}

/// Bulletin of `stations` as an API answer; 502 when Open-Meteo cannot be read.
async fn bulletin_response(
    endpoint: &str,
    stations: &[&'static Station],
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    previsions(endpoint, stations, None)
        .await
        .map(|bulletin| cached(CACHE_BULLETINS, Json(bulletin)))
        .map_err(|e| {
            journal(&format!("erreur : {e:#}"));
            StatusCode::BAD_GATEWAY
        })
}

/// Bulletin de toutes les stations : /api/stations.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api(
    State(upstream): State<Upstream>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations: Vec<&Station> = STATIONS.iter().collect();
    bulletin_response(&upstream.forecast_endpoint, &stations).await
}

/// Bulletin of the stations of one country: /api/stations/{code}. A country page asks for its own
/// stations only. A country without a station answers 404, before any call to Open-Meteo.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api_country(
    State(upstream): State<Upstream>,
    Path(code): Path<String>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations = stations_in_country(&code);
    if stations.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    bulletin_response(&upstream.forecast_endpoint, &stations).await
}

/// Smallest difference of altitude between the bottom and the top of the pistes, in metres, for
/// which a station page asks a forecast at both: the difference must be greater. Under it the
/// two forecasts would say nearly the same thing twice, and the page keeps the single forecast at
/// the reference altitude. A first value, to adjust with use: on 2026-12-17 the eleven domain
/// files span 624 m (La Pierre Saint-Martin) to 1 102 m (Gourette), so every station is above it.
pub(crate) const MIN_ALTITUDE_SPAN_M: u32 = 200;

/// Which altitude of a station a forecast is for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Level {
    /// The reference altitude of the station, the `alt` of `stations.json`.
    Reference,
    /// The lowest point of the pistes, the `bottom_m` of the domain file.
    Bottom,
    /// The highest point of the pistes, the `top_m` of the domain file.
    Top,
}

/// The altitudes a station page asks its forecast for, in metres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Altitudes {
    /// One forecast, at the reference altitude of the station.
    Reference(u32),
    /// Two forecasts of the same point: the bottom and the top of the pistes.
    BottomAndTop { bottom: u32, top: u32 },
}

impl Altitudes {
    /// The altitudes of a station whose reference altitude is `reference` and whose domain file
    /// gives `bottom` and `top`. Both ends of the pistes when the file holds the two and they are
    /// more than [`MIN_ALTITUDE_SPAN_M`] apart; the reference altitude otherwise, as for a
    /// station without a domain file.
    pub(crate) fn new(reference: u32, bottom: Option<i32>, top: Option<i32>) -> Self {
        let metres = |altitude: Option<i32>| altitude.and_then(|metres| u32::try_from(metres).ok());
        match (metres(bottom), metres(top)) {
            (Some(bottom), Some(top))
                if top
                    .checked_sub(bottom)
                    .is_some_and(|span| span > MIN_ALTITUDE_SPAN_M) =>
            {
                Self::BottomAndTop { bottom, top }
            }
            _ => Self::Reference(reference),
        }
    }

    /// The altitudes of `station`, read from its embedded domain file.
    #[cfg(test)]
    pub(crate) fn of(station: &Station) -> Self {
        Self::with(
            station,
            crate::domain::domain_summary(&station.slug).as_ref(),
        )
    }

    /// The altitudes of `station`, whose domain file says `domain`.
    pub(crate) fn with(station: &Station, domain: Option<&DomainSummary>) -> Self {
        Self::new(
            station.alt,
            domain.and_then(|domain| domain.bottom_m),
            domain.and_then(|domain| domain.top_m),
        )
    }

    /// The locations of the request, in its order: the bottom before the top.
    fn levels(self) -> Vec<(Level, u32)> {
        match self {
            Self::Reference(altitude) => vec![(Level::Reference, altitude)],
            Self::BottomAndTop { bottom, top } => vec![(Level::Bottom, bottom), (Level::Top, top)],
        }
    }
}

/// The forecast of a station at one altitude, as /api/forecast/{slug} answers it.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct LevelForecast {
    level: Level,
    /// The altitude the forecast was asked for, in metres.
    altitude: u32,
    meteo: Forecast,
}

/// Version of the answer of /api/forecast/{slug}, which is also what the Worker stores for a station
/// page. It changes with the shape of the answer: a stored answer of another version is asked
/// again, never read as this one. Version 3 holds `levels`, one forecast per altitude asked (the
/// bottom and the top of the pistes, or the reference altitude alone), in place of the single
/// `meteo` of version 2, which held 14 days, the current conditions, the gusts and the 0 °C
/// level at the reference altitude; the answers before version 2 had no version. Version 4 holds
/// `fetched_at`, the time the forecasts were received, and the `utc_offset_seconds` of each
/// forecast: a stored answer of version 3 says neither, and is asked again rather than shown
/// without its date for the half hour it has left.
const STATION_WEATHER_VERSION: u32 = 4;

/// Answer of /api/forecast/{slug}: the station and its forecasts, one per altitude.
#[derive(Debug, Serialize)]
pub(crate) struct StationWeather<'a> {
    version: u32,
    nom: &'a str,
    pays: &'a str,
    lat: f64,
    lon: f64,
    /// The reference altitude of the station, whatever the altitudes of `levels`.
    alt: u32,
    /// When the forecasts were received from Open-Meteo. The Worker stores the answer with it,
    /// so a page written from the stored answer shows the time of the fetch, not its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    fetched_at: Option<Timestamp>,
    levels: Vec<LevelForecast>,
}

/// Météo détaillée d'une station, pour sa fiche : /api/forecast/{slug}.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn meteo(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<StationWeather<'static>>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    // A forecast at the wrong altitudes would be kept half an hour: without the domain file,
    // the route says that it could not answer.
    let domain = stored_summary(&upstream.domains, &station.slug)
        .await
        .map_err(|error| {
            journal(&format!("domain file of {}: {error}", station.slug));
            StatusCode::BAD_GATEWAY
        })?;
    let levels = station_forecast(
        &upstream.forecast_endpoint,
        station,
        Altitudes::with(station, domain.as_ref()),
        None,
    )
    .await
    .map_err(|e| {
        journal(&format!("météo {} : {e:#}", station.nom));
        StatusCode::BAD_GATEWAY
    })?;
    // The clock is read once the answer is there: the time is the one of the fetch.
    let fetched_at = (upstream.clock)();
    Ok(cached(
        CACHE_FORECAST,
        Json(StationWeather::new(station, levels, Some(fetched_at))),
    ))
}

impl<'a> StationWeather<'a> {
    /// The answer for `station`, whose forecasts `levels` were received at `fetched_at`.
    fn new(
        station: &'a Station,
        levels: Vec<LevelForecast>,
        fetched_at: Option<Timestamp>,
    ) -> Self {
        Self {
            version: STATION_WEATHER_VERSION,
            nom: &station.nom,
            pays: &station.pays,
            lat: station.lat,
            lon: station.lon,
            alt: station.alt,
            fetched_at,
            levels,
        }
    }
}

/// Detailed forecasts of one station at `altitudes`, from the Open-Meteo API at `endpoint`: one
/// request, the one of [`Query::Station`], whose locations are the same point at each altitude.
/// An answer that does not hold one forecast per altitude is an error, never read as fewer.
pub(crate) async fn station_forecast(
    endpoint: &str,
    station: &Station,
    altitudes: Altitudes,
    timeout: Option<Duration>,
) -> Result<Vec<LevelForecast>> {
    let levels = altitudes.levels();
    let locations: Vec<Location> = levels
        .iter()
        .map(|(_, altitude)| Location::at(station, *altitude))
        .collect();
    let answer = body(forecast_url(endpoint, &locations, Query::Station), timeout).await?;
    let forecasts = parse_forecasts(&answer, levels.len())?;
    Ok(levels
        .into_iter()
        .zip(forecasts)
        .map(|((level, altitude), meteo)| LevelForecast {
            level,
            altitude,
            meteo,
        })
        .collect())
}

/// The conditions at a station when Open-Meteo answered. A measure it did not give is `None`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Conditions {
    pub(crate) temperature: Option<f64>,
    /// WMO weather code.
    pub(crate) code: Option<u64>,
    pub(crate) wind_kmh: Option<f64>,
    pub(crate) gusts_kmh: Option<f64>,
    /// Altitude above sea level of the 0 °C level.
    pub(crate) freezing_level_m: Option<f64>,
}

/// One day of a station page: the day of the bulletins and the measures only this page asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StationDay {
    pub(crate) jour: Jour,
    /// Strongest gust of the day.
    pub(crate) gusts_kmh: Option<f64>,
    /// Altitude above sea level of the 0 °C level at noon.
    pub(crate) freezing_level_m: Option<f64>,
}

impl StationDay {
    /// Whether the gusts of the day go above [`STRONG_GUST_KMH`]. A day without a gust figure is
    /// not marked.
    pub(crate) fn strong_wind(&self) -> bool {
        self.gusts_kmh.is_some_and(|gusts| gusts > STRONG_GUST_KMH)
    }
}

/// New snow over the first days of a forecast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WeekSnow {
    /// Sum of the daily snowfall figures.
    pub(crate) total_cm: f64,
    /// Number of days that gave a figure: the total is over these days.
    pub(crate) days: usize,
    /// Position of the day with the most snow and its snowfall, the first of two equal days.
    /// `None` when no day has any.
    pub(crate) peak: Option<(usize, f64)>,
}

/// The forecast at the bottom of the pistes, next to the one at their top.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LowerBulletin {
    /// The altitude of the bottom of the pistes, in metres.
    pub(crate) altitude_m: u32,
    /// One entry per date of the bulletin. A date the forecast of the bottom lacks holds no
    /// measure.
    pub(crate) days: Vec<StationDay>,
    pub(crate) current: Option<Conditions>,
}

/// When a forecast was fetched, and what to write that time with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FetchTime {
    /// When the answer of Open-Meteo was received.
    pub(crate) at: Timestamp,
    /// Offset of the time zone of the station from UTC when it was, in seconds: the
    /// `utc_offset_seconds` of the answer.
    pub(crate) utc_offset_seconds: i32,
}

/// The detailed bulletin of one station over its own days. There is at least one day, and one
/// entry of `days` per date.
///
/// `days` and `current` are the forecast at `altitude_m`: the top of the pistes when `lower`
/// holds the bottom, the reference altitude of the station otherwise. What the page says of the
/// week as a whole, the new snow and the strong wind, is read from them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StationBulletin {
    pub(crate) dates: Vec<String>,
    pub(crate) days: Vec<StationDay>,
    pub(crate) current: Option<Conditions>,
    /// The altitude of `days` and `current`, in metres.
    pub(crate) altitude_m: u32,
    /// The forecast at the bottom of the pistes, when the station was asked at two altitudes.
    pub(crate) lower: Option<LowerBulletin>,
    /// When the forecast was fetched, in the time zone of the station. `None` when the time of
    /// the fetch or the offset of the zone is not known: the page then names its source without
    /// a date, and never writes a time in a zone it had to guess.
    pub(crate) fetched: Option<FetchTime>,
}

/// The conditions of `forecast` at the time of the answer, if it holds them.
fn conditions(forecast: &Forecast) -> Option<Conditions> {
    forecast.current.as_ref().map(|current| Conditions {
        temperature: current.temperature_2m,
        code: current.weather_code,
        wind_kmh: current.wind_speed_10m,
        gusts_kmh: current.wind_gusts_10m,
        freezing_level_m: current.freezing_level_height,
    })
}

/// The day `date` of `forecast`, found by its date. A day the forecast lacks holds no measure.
fn station_day(forecast: &Forecast, date: &str) -> StationDay {
    let Some(position) = forecast.daily.time.iter().position(|day| day == date) else {
        return StationDay::default();
    };
    StationDay {
        jour: forecast.day(date, position),
        gusts_kmh: value_at(&forecast.daily.wind_gusts_10m_max, position),
        freezing_level_m: freezing_level_at_noon(&forecast.hourly, date),
    }
}

impl StationBulletin {
    /// The bulletin read from `levels`, the forecasts of one station received at `fetched_at`:
    /// its top and its bottom, or its reference altitude alone. The two ends are one point, so
    /// one time zone: the offset is read from the forecast the bulletin is read from. An error
    /// when there is no forecast or no day.
    fn new(levels: &[LevelForecast], fetched_at: Option<Timestamp>) -> Result<Self> {
        let main = levels
            .iter()
            .find(|forecast| forecast.level != Level::Bottom)
            .context("no forecast for the station")?;
        let lower = levels
            .iter()
            .find(|forecast| forecast.level == Level::Bottom)
            .map(|forecast| (&forecast.meteo, forecast.altitude));
        let fetched =
            fetched_at
                .zip(main.meteo.utc_offset_seconds)
                .map(|(at, utc_offset_seconds)| FetchTime {
                    at,
                    utc_offset_seconds,
                });
        Ok(Self {
            fetched,
            ..Self::from_forecasts(&main.meteo, main.altitude, lower)?
        })
    }

    /// The bulletin read from `forecast`, asked for `altitude_m`, over [`STATION_FORECAST_DAYS`]
    /// days at most, with the forecast of the bottom of the pistes and its altitude as `lower`
    /// when there is one. The days are those of `forecast`: the forecast of the bottom is read
    /// date by date. The bulletin is not dated: [`StationBulletin::new`] says when it was
    /// fetched. An error when `forecast` holds no day.
    fn from_forecasts(
        forecast: &Forecast,
        altitude_m: u32,
        lower: Option<(&Forecast, u32)>,
    ) -> Result<Self> {
        let dates: Vec<String> = forecast
            .daily
            .time
            .iter()
            .take(STATION_FORECAST_DAYS)
            .cloned()
            .collect();
        anyhow::ensure!(!dates.is_empty(), "no day in the forecast of the station");
        let days_of = |forecast: &Forecast| -> Vec<StationDay> {
            dates
                .iter()
                .map(|date| station_day(forecast, date))
                .collect()
        };
        let days = days_of(forecast);
        let lower = lower.map(|(bottom, altitude_m)| LowerBulletin {
            altitude_m,
            days: days_of(bottom),
            current: conditions(bottom),
        });
        Ok(Self {
            current: conditions(forecast),
            dates,
            days,
            altitude_m,
            lower,
            fetched: None,
        })
    }

    /// New snow over the first [`FORECAST_DAYS`] days. `None` when none of them has a snowfall
    /// figure: nothing is said then, rather than a zero.
    pub(crate) fn week_snow(&self) -> Option<WeekSnow> {
        let falls: Vec<(usize, f64)> = self
            .days
            .iter()
            .take(FORECAST_DAYS)
            .enumerate()
            .filter_map(|(position, day)| Some((position, day.jour.fraiche_cm?)))
            .collect();
        if falls.is_empty() {
            return None;
        }
        let peak = falls
            .iter()
            .copied()
            .filter(|(_, fall)| *fall > 0.0)
            .reduce(|best, day| if day.1 > best.1 { day } else { best });
        Some(WeekSnow {
            total_cm: falls.iter().map(|(_, fall)| fall).sum(),
            days: falls.len(),
            peak,
        })
    }
}

/// What a page reads back from a stored answer of /api/stations: the days, and the forecasts of
/// each station by its slug. The name, the country and the place of a station are read from
/// `stations.json`, never from the stored answer.
#[derive(Debug, Deserialize)]
struct StoredBulletins {
    dates: Vec<String>,
    stations: Vec<StoredBulletin>,
}

#[derive(Debug, Deserialize)]
struct StoredBulletin {
    slug: String,
    jours: Vec<Jour>,
}

/// The bulletins of `stations` read from `text`, a stored answer of /api/stations or of
/// /api/stations/{code}. `None` when the text is not such an answer or is not about these
/// stations in this order, as after a deployment that adds a station: the answer is then asked
/// again. What is read keeps the promise of [`Reponse`]: one forecast per station and per day.
fn stored_bulletins(text: &str, stations: &[&'static Station]) -> Option<Reponse<'static>> {
    let stored: StoredBulletins = serde_json::from_str(text).ok()?;
    let days = stored.dates.len();
    let sound = days > 0
        && !stations.is_empty()
        && stored.stations.len() == stations.len()
        && stored
            .stations
            .iter()
            .zip(stations)
            .all(|(bulletin, station)| {
                bulletin.slug == station.slug && bulletin.jours.len() == days
            });
    sound.then(|| Reponse {
        dates: stored.dates,
        stations: stored
            .stations
            .into_iter()
            .zip(stations)
            .map(|(bulletin, station)| Bulletin {
                station,
                jours: bulletin.jours,
            })
            .collect(),
    })
}

/// Bulletins of `stations` for a page. `key` is the address of the /api/ route that answers the
/// same bulletins: the page reads what the Worker stored for that route, and on a miss asks
/// Open-Meteo and stores the answer under that key, for the route as for the next page. A page
/// view therefore costs a cache lookup, and Open-Meteo is asked once per hour whoever asks
/// first. Nothing is stored when Open-Meteo fails. Without a key (the local server) every call
/// asks Open-Meteo.
pub(crate) async fn page_bulletins(
    endpoint: &str,
    key: Option<&str>,
    stations: &[&'static Station],
) -> Result<Reponse<'static>> {
    if let Some(text) = stored_text(key).await
        && let Some(bulletins) = stored_bulletins(&text, stations)
    {
        return Ok(bulletins);
    }
    let bulletins = previsions(endpoint, stations, Some(PAGE_FORECAST_TIMEOUT)).await?;
    store_json(key, CACHE_BULLETINS, &bulletins).await;
    Ok(bulletins)
}

/// What a page reads back from a stored answer of /api/forecast/{slug}: its version, its
/// forecasts and the time they were received.
#[derive(Debug, Deserialize)]
struct StoredWeather {
    version: u32,
    /// `None` for an answer stored without it: the page then shows no date.
    #[serde(default)]
    fetched_at: Option<Timestamp>,
    levels: Vec<LevelForecast>,
}

/// The forecasts read from `text`, a stored answer of /api/forecast/{slug}, for a station asked
/// at `altitudes`. `None` when the text is not such an answer, is one of another
/// [`STATION_WEATHER_VERSION`] (as the single forecasts stored before a deployment), or is not
/// about these altitudes in this order (as after a deployment that changes a domain file): the
/// forecast is then asked again. What is read holds the time of its fetch as it was stored.
fn stored_forecast(text: &str, altitudes: Altitudes) -> Option<StoredWeather> {
    let stored: StoredWeather = serde_json::from_str(text).ok()?;
    let asked = altitudes.levels();
    let sound = stored.version == STATION_WEATHER_VERSION
        && stored.levels.len() == asked.len()
        && stored
            .levels
            .iter()
            .zip(&asked)
            .all(|(forecast, asked)| (forecast.level, forecast.altitude) == *asked);
    sound.then_some(stored)
}

/// Detailed bulletin of one station at `altitudes` over its own days, for its page. `key` is the address of
/// /api/forecast/{slug}, read and written as [`page_bulletins`] does: a page view costs at most one
/// request to Open-Meteo, whether the station is asked at one altitude or at two.
///
/// The bulletin is dated by the fetch of its forecast. `now` is read only when Open-Meteo has
/// just answered, and that time is stored with the forecast: a page written later from the
/// stored answer shows the time of the fetch, whatever the time it is served at.
pub(crate) async fn page_station_bulletin(
    endpoint: &str,
    key: Option<&str>,
    station: &'static Station,
    altitudes: Altitudes,
    now: Clock,
) -> Result<StationBulletin> {
    let stored = match stored_text(key).await {
        Some(text) => stored_forecast(&text, altitudes),
        None => None,
    };
    let (levels, fetched_at) = match stored {
        Some(stored) => (stored.levels, stored.fetched_at),
        None => {
            let levels =
                station_forecast(endpoint, station, altitudes, Some(PAGE_FORECAST_TIMEOUT)).await?;
            let weather = StationWeather::new(station, levels, Some(now()));
            store_json(key, CACHE_FORECAST, &weather).await;
            (weather.levels, weather.fetched_at)
        }
    };
    StationBulletin::new(&levels, fetched_at)
}

#[cfg(test)]
mod tests {
    use super::{Bulletin, Forecast, jours_communs};
    use serde_json::json;
    use ubac_core::stations::station_par_slug;

    #[test]
    fn bulletin_garde_la_forme_json_de_l_api() {
        let bulletin = Bulletin {
            station: station_par_slug("gourette").expect("station du fichier"),
            jours: Vec::new(),
        };

        let json = serde_json::to_string(&bulletin).expect("should serialize a bulletin");

        assert_eq!(
            json,
            r#"{"slug":"gourette","nom":"Gourette","pays":"FR","lat":42.958,"lon":-0.333,"alt":1800,"jours":[]}"#
        );
    }

    /// Réponse d'Open-Meteo pour une station, réduite à ses jours.
    fn jours(dates: &[&str]) -> Forecast {
        serde_json::from_value(json!({"hourly": {"time": []}, "daily": {"time": dates}}))
            .expect("should read the test forecast")
    }

    #[test]
    fn jours_communs_garde_tout_dans_un_meme_fuseau() {
        let meteo = [
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
        ];

        let (dates, debuts) = jours_communs(&meteo).expect("should find the common days");

        assert_eq!(dates, ["2026-12-14", "2026-12-15", "2026-12-16"]);
        assert_eq!(debuts, [0, 0]);
    }

    #[test]
    fn jours_communs_aligne_deux_fuseaux_decales_d_un_jour() {
        // Vers 17 h UTC, Tokyo est déjà au lendemain de Paris.
        let meteo = [
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            jours(&["2026-12-15", "2026-12-16", "2026-12-17"]),
        ];

        let (dates, debuts) = jours_communs(&meteo).expect("should find the common days");

        assert_eq!(dates, ["2026-12-15", "2026-12-16"]);
        assert_eq!(debuts, [1, 0], "chaque station part de son propre jour");
    }

    #[test]
    fn jours_communs_refuse_une_reponse_sans_jour_commun() {
        assert!(jours_communs(&[]).is_err(), "aucune station");
        assert!(
            jours_communs(&[jours(&["2026-12-14"]), jours(&[])]).is_err(),
            "station sans jour"
        );
        assert!(
            jours_communs(&[jours(&["2026-12-14"]), jours(&["2026-12-16"])]).is_err(),
            "aucun jour commun"
        );
    }
}

/// What the tests of the pages build their bulletins from.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::{
        Altitudes, Bulletin, Jour, Reponse, StationBulletin, StationDay, bulletins, parse_forecasts,
    };
    use ubac_core::stations::{Station, station_par_slug};

    /// The reference altitude of Gourette, the station of the answers recorded for one altitude.
    pub(crate) const GOURETTE_REFERENCE_M: u32 = 1800;

    /// The bottom and the top of the pistes of Gourette in its domain file of the dump of
    /// 2026-12-16: the altitudes of the answer recorded for two locations.
    pub(crate) const GOURETTE_ENDS: Altitudes = Altitudes::BottomAndTop {
        bottom: 1353,
        top: 2455,
    };

    /// La Pierre Saint-Martin, Gourette and Baqueira Beret: the stations of the recorded answers,
    /// in the order of the request.
    pub(crate) fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
    }

    /// The bulletins of the three stations, from the answer recorded on 2026-12-15.
    pub(crate) fn three_bulletins() -> Reponse<'static> {
        let text = include_str!("../tests/fixtures/open-meteo-three-stations.json");
        let forecasts = parse_forecasts(text, 3).expect("should read the answer");
        bulletins(&three_stations(), &forecasts).expect("should build the bulletins")
    }

    /// The detailed bulletin read from `text`, the recorded answer for one station at its
    /// reference altitude.
    fn station_bulletin(text: &str) -> StationBulletin {
        let forecasts = parse_forecasts(text, 1).expect("should read the answer");
        StationBulletin::from_forecasts(&forecasts[0], GOURETTE_REFERENCE_M, None)
            .expect("should build the bulletin")
    }

    /// The bulletin of Gourette from the answer to the station query recorded on 2026-12-17 for
    /// two locations, the bottom (1 353 m) and the top (2 455 m) of its pistes, in that order.
    pub(crate) fn gourette_bottom_top_bulletin() -> StationBulletin {
        let text = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");
        let forecasts = parse_forecasts(text, 2).expect("should read the answer");
        StationBulletin::from_forecasts(&forecasts[1], 2455, Some((&forecasts[0], 1353)))
            .expect("should build the bulletin")
    }

    /// The bulletin of Gourette from the answer recorded with the AROME model and the query of
    /// the bulletins: no snow depth, no value past the range of the model, and none of the
    /// measures only the station query asks for.
    pub(crate) fn gourette_bulletin() -> StationBulletin {
        station_bulletin(include_str!(
            "../tests/fixtures/open-meteo-one-station-arome.json"
        ))
    }

    /// The bulletin of Gourette from the answer to the station query recorded on 2026-12-16:
    /// 14 days and every measure.
    pub(crate) fn gourette_detailed_bulletin() -> StationBulletin {
        station_bulletin(include_str!(
            "../tests/fixtures/open-meteo-station-detail.json"
        ))
    }

    /// A bulletin of one station at its reference altitude over `days`, from 2026-12-15, without
    /// current conditions. Each day comes with its gusts and its 0 °C level.
    pub(crate) fn station_days(days: Vec<(Jour, Option<f64>, Option<f64>)>) -> StationBulletin {
        StationBulletin {
            dates: (15..15 + days.len())
                .map(|day| format!("2026-12-{day}"))
                .collect(),
            days: days
                .into_iter()
                .map(|(jour, gusts_kmh, freezing_level_m)| StationDay {
                    jour,
                    gusts_kmh,
                    freezing_level_m,
                })
                .collect(),
            current: None,
            altitude_m: GOURETTE_REFERENCE_M,
            lower: None,
            fetched: None,
        }
    }

    /// A day with this snow on the ground, snowfall and weather code, between -3.6 and 3.2 °C
    /// with a wind of 24.6 km/h.
    pub(crate) fn day(ground: Option<f64>, fresh: Option<f64>, code: Option<u64>) -> Jour {
        Jour {
            neige_cm: ground,
            fraiche_cm: fresh,
            vent_kmh: Some(24.6),
            temp_min: Some(-3.6),
            temp_max: Some(3.2),
            code,
        }
    }

    /// Bulletins over `dates` where each of `stations` has the same forecast every day: its own
    /// entry of `days`.
    pub(crate) fn bulletins_of(
        stations: &[&'static Station],
        dates: &[&str],
        days: &[Jour],
    ) -> Reponse<'static> {
        assert_eq!(stations.len(), days.len(), "one forecast per station");
        Reponse {
            dates: dates.iter().map(|date| (*date).to_owned()).collect(),
            stations: stations
                .iter()
                .zip(days)
                .map(|(station, day)| Bulletin {
                    station,
                    jours: vec![day.clone(); dates.len()],
                })
                .collect(),
        }
    }
}

/// Offline tests of the Open-Meteo reading, on answers recorded on 2026-12-15 with the URL of
/// `forecast_url`, for La Pierre Saint-Martin, Gourette and Baqueira Beret, in that order.
#[cfg(test)]
mod forecast_tests {
    use super::tests_support::{GOURETTE_ENDS, GOURETTE_REFERENCE_M};
    use super::{
        Altitudes, FORECAST_DAYS, FORECAST_ENDPOINT, FORECAST_PARAMETERS, FetchTime, Forecast,
        ForecastError, Hourly, Jour, Level, LevelForecast, Location, MAX_LOCATIONS_PER_REQUEST,
        MIN_ALTITUDE_SPAN_M, Query, STATION_FORECAST_DAYS, STATION_PARAMETERS,
        STATION_WEATHER_VERSION, STRONG_GUST_KMH, StationBulletin, StationWeather, WeekSnow,
        bulletins, forecast_url, forecasts_in_batches, freezing_level_at_noon, parse_forecasts,
        snow_depth_at_noon, stored_bulletins, stored_forecast,
    };
    use anyhow::Result;
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use ubac_core::stations::{FIRST_STATIONS, Station, lire_stations, station_par_slug};
    use ubac_core::status::Timestamp;

    /// Synthetic answers whose local days have 24, 23 and 25 hours. See its `description`.
    const DST: &str = include_str!("../tests/fixtures/open-meteo-dst.json");
    /// Recorded answer for the three stations: a list of three forecasts, without a gap.
    const THREE_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-three-stations.json");
    /// The answer above, edited by hand for Gourette: on 2026-12-17 `snowfall_sum`, `weather_code`
    /// and the 12:00 `snow_depth` are `null`, and the whole `wind_speed_10m_max` series is absent.
    const THREE_STATIONS_GAPS: &str =
        include_str!("../tests/fixtures/open-meteo-three-stations-gaps.json");
    /// Recorded answer for La Pierre Saint-Martin and Gourette only.
    const TWO_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-two-stations.json");
    /// Recorded answer for Gourette alone, with `&models=meteofrance_arome_france` added: a single
    /// object, not a list, whose series hold real `null` values past the range of the model.
    const ONE_STATION_AROME: &str =
        include_str!("../tests/fixtures/open-meteo-one-station-arome.json");

    /// The three stations of the recorded answers, in the order of the request.
    fn three_stations() -> Vec<&'static Station> {
        super::tests_support::three_stations()
    }

    /// The altitudes of a station asked at the reference altitude of Gourette.
    const REFERENCE: Altitudes = Altitudes::Reference(GOURETTE_REFERENCE_M);

    /// `forecast` as the forecast of a station at the reference altitude of Gourette.
    fn at_reference(forecast: Forecast) -> Vec<LevelForecast> {
        vec![LevelForecast {
            level: Level::Reference,
            altitude: GOURETTE_REFERENCE_M,
            meteo: forecast,
        }]
    }

    /// The only forecast of a recorded answer for one location.
    fn only_forecast(answer: &str) -> Forecast {
        parse_forecasts(answer, 1)
            .expect("should read the answer")
            .into_iter()
            .next()
            .expect("should hold a forecast")
    }

    #[test]
    fn forecast_request_asks_for_the_days_the_pages_link_to() {
        assert!(FORECAST_PARAMETERS.contains(&format!("&forecast_days={FORECAST_DAYS}&")));
    }

    #[test]
    fn stored_answer_of_the_route_is_read_back_as_the_same_bulletins() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS_GAPS, 3).expect("should read the answer");
        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");
        let stored = serde_json::to_string(&answer).expect("should serialize the answer");

        let read = stored_bulletins(&stored, &stations).expect("should read the stored answer");

        assert_eq!(read.dates, answer.dates);
        assert_eq!(read.stations.len(), 3);
        // A figure may come back one unit in the last place away (serde_json reads floats fast
        // rather than exactly): the texts of the pages, rounded to a whole number, are the same.
        let text = |day: &Jour| {
            let figures = [
                day.neige_cm,
                day.fraiche_cm,
                day.vent_kmh,
                day.temp_min,
                day.temp_max,
            ];
            (
                figures.map(|figure| figure.map(|f| format!("{f:.6}"))),
                day.code,
            )
        };
        for (read, written) in read.stations.iter().zip(&answer.stations) {
            assert_eq!(read.station.slug, written.station.slug);
            let read: Vec<_> = read.jours.iter().map(text).collect();
            let written: Vec<_> = written.jours.iter().map(text).collect();
            assert_eq!(read, written, "missing values included");
        }
    }

    #[test]
    fn stored_answer_about_other_stations_is_not_read() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS, 3).expect("should read the answer");
        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");
        let stored = serde_json::to_string(&answer).expect("should serialize the answer");
        let reordered = [stations[1], stations[0], stations[2]];
        let mut short: Value = serde_json::from_str(&stored).expect("should be JSON");
        short["stations"][1]["jours"]
            .as_array_mut()
            .expect("should list the days")
            .pop();

        assert!(stored_bulletins(&stored, &stations).is_some());
        assert!(
            stored_bulletins(&stored, &stations[..2]).is_none(),
            "a station was removed"
        );
        assert!(
            stored_bulletins(&stored, &reordered).is_none(),
            "another order"
        );
        assert!(stored_bulletins(&stored, &[]).is_none());
        assert!(
            stored_bulletins(&short.to_string(), &stations).is_none(),
            "a station lacks a day"
        );
        for text in ["", "{}", "[]", "<html>", r#"{"dates": [], "stations": []}"#] {
            assert!(stored_bulletins(text, &stations).is_none(), "{text:?}");
        }
    }

    #[test]
    fn stored_weather_of_a_station_gives_its_forecast_back() {
        let forecast = only_forecast(ONE_STATION_AROME);
        let station = three_stations()[1];
        let days = forecast.daily.time.clone();
        let stored =
            serde_json::to_string(&StationWeather::new(station, at_reference(forecast), None))
                .expect("should serialize the answer");

        let read = stored_forecast(&stored, REFERENCE).expect("should read it back");

        assert_eq!(read.levels.len(), 1);
        assert_eq!(read.levels[0].meteo.daily.time, days);
        assert_eq!(read.levels[0].meteo.daily.temperature_2m_max[0], Some(5.7));
        assert_eq!(
            read.fetched_at, None,
            "stored without the time of its fetch"
        );
    }

    fn hourly(value: Value) -> Hourly {
        serde_json::from_value(value).expect("should read the hourly series")
    }

    /// Noon snow depth of every day of one answer of the daylight saving fixture.
    fn noon_depths(answer: &str) -> Vec<(String, Option<f64>)> {
        let fixture: Value = serde_json::from_str(DST).expect("should parse the fixture");
        let forecast: Forecast =
            serde_json::from_value(fixture[answer].clone()).expect("should read the answer");
        forecast
            .daily
            .time
            .iter()
            .map(|date| (date.clone(), snow_depth_at_noon(&forecast.hourly, date)))
            .collect()
    }

    #[test]
    fn noon_depth_is_read_on_and_after_a_23_hour_day() {
        let depths = noon_depths("spring_forward");

        assert_eq!(
            depths,
            [
                ("2026-03-28".to_owned(), Some(0.12)),
                ("2026-03-29".to_owned(), Some(0.35)),
                ("2026-03-30".to_owned(), Some(0.59)),
            ],
            "a fixed index would read 0.36 and 0.60, the 13:00 values"
        );
    }

    #[test]
    fn noon_depth_is_read_on_and_after_a_25_hour_day() {
        let depths = noon_depths("fall_back");

        assert_eq!(
            depths,
            [
                ("2026-10-24".to_owned(), Some(0.12)),
                ("2026-10-25".to_owned(), Some(0.37)),
                ("2026-10-26".to_owned(), Some(0.61)),
            ],
            "a fixed index would read 0.36 and 0.60, the 11:00 values"
        );
    }

    #[test]
    fn a_day_without_a_noon_entry_has_no_depth() {
        let series = hourly(
            json!({"time": ["2026-03-28T11:00", "2026-03-28T13:00"], "snow_depth": [0.1, 0.2]}),
        );

        assert_eq!(snow_depth_at_noon(&series, "2026-03-28"), None);
    }

    #[test]
    fn a_null_or_absent_depth_is_a_missing_value() {
        let null = hourly(json!({"time": ["2026-03-28T12:00"], "snow_depth": [null]}));
        let short =
            hourly(json!({"time": ["2026-03-28T11:00", "2026-03-28T12:00"], "snow_depth": [0.1]}));
        let absent = hourly(json!({"time": ["2026-03-28T12:00"]}));

        assert_eq!(snow_depth_at_noon(&null, "2026-03-28"), None);
        assert_eq!(snow_depth_at_noon(&short, "2026-03-28"), None);
        assert_eq!(snow_depth_at_noon(&absent, "2026-03-28"), None);
    }

    #[test]
    fn recorded_answer_gives_one_bulletin_per_station_in_order() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        assert_eq!(answer.dates.len(), 7);
        assert_eq!(answer.dates[0], "2026-12-15");
        let names: Vec<&str> = answer
            .stations
            .iter()
            .map(|b| b.station.nom.as_str())
            .collect();
        assert_eq!(
            names,
            ["La Pierre Saint-Martin", "Gourette", "Baqueira Beret"]
        );
        for bulletin in &answer.stations {
            assert_eq!(bulletin.jours.len(), 7, "{}", bulletin.station.nom);
        }
        let today = &answer.stations[0].jours[0];
        assert_eq!(
            today.neige_cm,
            Some(0.03 * 100.0),
            "metres become centimetres"
        );
        assert_eq!(today.fraiche_cm, Some(0.0));
        assert_eq!(today.vent_kmh, Some(24.6));
        assert_eq!(today.temp_min, Some(0.4));
        assert_eq!(today.temp_max, Some(6.0));
        assert_eq!(today.code, Some(3));
        assert_eq!(answer.stations[2].jours[2].vent_kmh, Some(15.7));
        let json = serde_json::to_string(&answer).expect("should serialize the answer");
        assert!(!json.contains("null"), "a complete answer holds no null");
    }

    #[test]
    fn a_gap_for_one_station_does_not_fail_the_answer() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS_GAPS, 3).expect("should read the answer");
        let complete = parse_forecasts(THREE_STATIONS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        let expected = bulletins(&stations, &complete).expect("should build the bulletins");
        assert_eq!(answer.dates, expected.dates);
        let gourette = &answer.stations[1].jours;
        assert_eq!(answer.dates[2], "2026-12-17");
        assert_eq!(gourette[2].neige_cm, None, "null hourly value");
        assert_eq!(gourette[2].fraiche_cm, None, "null daily value");
        assert_eq!(gourette[2].code, None, "null weather code");
        assert_eq!(gourette[2].temp_min, Some(-3.6), "the other measures stay");
        assert_eq!(
            gourette[3].fraiche_cm,
            expected.stations[1].jours[3].fraiche_cm
        );
        assert!(
            gourette.iter().all(|day| day.vent_kmh.is_none()),
            "an absent series is missing on every day"
        );
        for other in [0, 2] {
            assert_eq!(
                answer.stations[other].jours, expected.stations[other].jours,
                "the other stations keep every figure"
            );
        }
    }

    #[test]
    fn a_missing_measure_is_written_as_null() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS_GAPS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        let json = serde_json::to_value(&answer).expect("should serialize the answer");
        let day = &json["stations"][1]["jours"][2];
        assert_eq!(json["stations"][1]["slug"], "gourette");
        assert_eq!(
            day,
            &json!({
                "neige_cm": null, "fraiche_cm": null, "vent_kmh": null,
                "temp_min": -3.6, "temp_max": 3.2, "code": null
            }),
            "the keys stay, the missing values are null"
        );
    }

    #[test]
    fn single_location_answer_is_an_object_with_real_nulls() {
        let forecasts = parse_forecasts(ONE_STATION_AROME, 1).expect("should read the answer");

        let forecast = &forecasts[0];
        let today = forecast.day(&forecast.daily.time[0], 0);
        let later = forecast.day(&forecast.daily.time[3], 3);

        assert_eq!(forecast.daily.time.len(), 7);
        assert_eq!(today.neige_cm, None, "this model gives no snow depth");
        assert_eq!(today.temp_max, Some(5.7));
        assert_eq!(today.code, Some(3));
        assert_eq!(later.temp_max, None, "past the range of the model");
        assert_eq!(later.code, None);
        let sent = serde_json::to_value(forecast).expect("should serialize the forecast");
        assert_eq!(sent["daily"]["temperature_2m_max"][3], Value::Null);
        assert_eq!(sent["hourly"]["time"][12], "2026-12-15T12:00");
    }

    #[test]
    fn wrong_number_of_stations_is_an_error() {
        let two_for_three = parse_forecasts(TWO_STATIONS, 3);
        let three_for_two = parse_forecasts(THREE_STATIONS, 2);
        let one_for_two = parse_forecasts(ONE_STATION_AROME, 2);

        assert!(matches!(
            two_for_three,
            Err(ForecastError::LocationCount {
                expected: 3,
                received: 2
            })
        ));
        assert!(matches!(
            three_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 3
            })
        ));
        assert!(matches!(
            one_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 1
            })
        ));
        assert_eq!(
            two_for_three
                .expect_err("should refuse the answer")
                .to_string(),
            "Open-Meteo answered for 2 locations out of 3"
        );
    }

    #[test]
    fn bulletins_refuse_forecasts_that_do_not_match_the_stations() {
        let stations = three_stations();
        let forecasts = parse_forecasts(TWO_STATIONS, 2).expect("should read the answer");

        assert!(bulletins(&stations, &forecasts).is_err());
    }

    #[test]
    fn an_answer_that_is_not_a_forecast_is_an_error() {
        // What Open-Meteo answers, with a 400 status, to lists of different lengths.
        let refusal = r#"{"reason":"Parameter 'latitude' and 'longitude' must have the same number of elements","error":true}"#;
        let without_days = r#"{"hourly": {"time": []}, "daily": {}}"#;

        for body in [refusal, without_days, "", "<html>414</html>", "[1]"] {
            assert!(
                matches!(parse_forecasts(body, 1), Err(ForecastError::Json(_))),
                "body {body:?}"
            );
        }
    }

    #[test]
    fn forecast_url_is_the_recorded_request() {
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let three: Vec<Location> = three_stations()
            .into_iter()
            .map(Location::reference)
            .collect();

        let one = forecast_url(
            FORECAST_ENDPOINT,
            &[Location::reference(gourette)],
            Query::Bulletins,
        );
        let three = forecast_url(FORECAST_ENDPOINT, &three, Query::Bulletins);

        assert_eq!(
            one,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958&longitude=-0.333&elevation=1800\
             &hourly=snow_depth\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=7&timezone=auto"
        );
        assert!(
            three.contains(
                "?latitude=42.978,42.958,42.699&longitude=-0.75,-0.333,0.935\
                 &elevation=1850,1800,2000&hourly="
            ),
            "{three}"
        );
    }

    /// Real answer for Gourette to the station query, recorded on 2026-12-16 with one request to
    /// the URL of `forecast_url` and the User-Agent of the site: a single object with `current`,
    /// 14 days, the gusts and the 0 °C level, without a gap.
    const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");

    /// The recorded answer to the station query, as JSON a test can edit.
    fn station_detail() -> Value {
        serde_json::from_str(STATION_DETAIL).expect("should parse the fixture")
    }

    /// The bulletin of a station read from `answer`.
    fn station_bulletin(answer: &Value) -> StationBulletin {
        StationBulletin::new(&at_reference(only_forecast(&answer.to_string())), None)
            .expect("should build the bulletin")
    }

    #[test]
    fn station_request_is_the_recorded_one_and_leaves_the_bulletins_alone() {
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let url = forecast_url(
            FORECAST_ENDPOINT,
            &[Location::reference(gourette)],
            Query::Station,
        );

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958&longitude=-0.333&elevation=1800\
             &current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
             &hourly=snow_depth,freezing_level_height\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=14&timezone=auto"
        );
        assert!(STATION_PARAMETERS.contains(&format!("&forecast_days={STATION_FORECAST_DAYS}&")));
        for extra in [
            "current=",
            "wind_gusts",
            "freezing_level",
            "forecast_days=14",
        ] {
            assert!(
                !FORECAST_PARAMETERS.contains(extra),
                "the request of the bulletins asks for {extra}"
            );
        }
    }

    #[test]
    fn recorded_station_answer_gives_fourteen_days_with_every_measure() {
        let bulletin = station_bulletin(&station_detail());

        assert_eq!(bulletin.dates.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.days.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.dates[0], "2026-12-16");
        assert_eq!(bulletin.dates[13], "2026-12-29");
        let current = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(current.temperature, Some(4.8));
        assert_eq!(current.code, Some(3));
        assert_eq!(current.wind_kmh, Some(26.0));
        assert_eq!(current.gusts_kmh, Some(58.7));
        assert_eq!(current.freezing_level_m, Some(2770.0));
        let today = &bulletin.days[0];
        assert_eq!(today.jour.neige_cm, Some(0.21 * 100.0));
        assert_eq!(today.jour.vent_kmh, Some(31.8));
        assert_eq!(today.gusts_kmh, Some(67.6));
        assert_eq!(today.freezing_level_m, Some(3080.0), "the 12:00 value");
        let last = &bulletin.days[13];
        assert_eq!(last.jour.temp_max, Some(6.9));
        assert_eq!(last.gusts_kmh, Some(27.4));
        assert_eq!(last.freezing_level_m, Some(2760.0));
        assert!(
            bulletin
                .days
                .iter()
                .all(|day| day.gusts_kmh.is_some() && day.freezing_level_m.is_some()),
            "the recorded answer has no gap"
        );
    }

    #[test]
    fn freezing_level_of_a_day_is_read_at_noon_by_its_timestamp() {
        let series = hourly(json!({
            "time": ["2026-03-28T11:00", "2026-03-28T12:00", "2026-03-29T13:00"],
            "freezing_level_height": [1500.0, 1650.0, 1800.0]
        }));

        assert_eq!(freezing_level_at_noon(&series, "2026-03-28"), Some(1650.0));
        assert_eq!(
            freezing_level_at_noon(&series, "2026-03-29"),
            None,
            "no 12:00 entry"
        );
        assert_eq!(snow_depth_at_noon(&series, "2026-03-28"), None);
    }

    #[test]
    fn null_or_absent_new_measures_are_missing_values_and_the_rest_stays() {
        let mut answer = station_detail();
        answer["daily"]["wind_gusts_10m_max"][1] = Value::Null;
        answer["current"]["freezing_level_height"] = Value::Null;
        answer["current"]
            .as_object_mut()
            .expect("should be an object")
            .remove("wind_gusts_10m");
        answer["hourly"]
            .as_object_mut()
            .expect("should be an object")
            .remove("freezing_level_height");

        let bulletin = station_bulletin(&answer);

        assert_eq!(bulletin.days[0].gusts_kmh, Some(67.6));
        assert_eq!(bulletin.days[1].gusts_kmh, None, "null daily value");
        assert!(!bulletin.days[1].strong_wind(), "no figure, no mark");
        assert!(
            bulletin
                .days
                .iter()
                .all(|day| day.freezing_level_m.is_none()),
            "an absent series is missing on every day"
        );
        let current = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(current.freezing_level_m, None, "null current value");
        assert_eq!(current.gusts_kmh, None, "absent current value");
        assert_eq!(current.temperature, Some(4.8));
        assert_eq!(bulletin.days[1].jour.fraiche_cm, Some(1.75));
        assert_eq!(bulletin.days[1].jour.neige_cm, Some(0.22 * 100.0));
    }

    #[test]
    fn answer_without_current_conditions_or_new_series_is_still_a_bulletin() {
        let mut without_current = station_detail();
        without_current
            .as_object_mut()
            .expect("should be an object")
            .remove("current");
        let mut null_current = station_detail();
        null_current["current"] = Value::Null;
        let arome: Value = serde_json::from_str(ONE_STATION_AROME).expect("should be JSON");

        assert_eq!(station_bulletin(&without_current).current, None);
        assert_eq!(station_bulletin(&null_current).current, None);
        let old = station_bulletin(&arome);
        assert_eq!(old.current, None);
        assert_eq!(old.days.len(), 7);
        assert!(
            old.days
                .iter()
                .all(|day| day.gusts_kmh.is_none() && day.freezing_level_m.is_none())
        );
        assert_eq!(old.days[0].jour.temp_max, Some(5.7));
    }

    #[test]
    fn forecast_without_a_day_is_no_station_bulletin() {
        let forecast: Forecast =
            serde_json::from_value(json!({"hourly": {"time": []}, "daily": {"time": []}}))
                .expect("should read the forecast");

        assert!(StationBulletin::new(&at_reference(forecast), None).is_err());
        assert!(
            StationBulletin::new(&[], None).is_err(),
            "no forecast at all"
        );
    }

    #[test]
    fn week_snow_sums_the_first_seven_days_and_names_the_peak() {
        let bulletin = station_bulletin(&station_detail());

        let snow = bulletin.week_snow().expect("should hold snowfall figures");

        assert_eq!(snow.days, 7);
        assert!(
            (snow.total_cm - 132.09).abs() < 1e-9,
            "0 + 1.75 + 3.11 + 1.05 + 35.67 + 47.46 + 43.05, without day 8: {}",
            snow.total_cm
        );
        assert_eq!(snow.peak, Some((5, 47.46)));
        assert_eq!(bulletin.dates[5], "2026-12-21");
    }

    #[test]
    fn week_snow_skips_missing_days_and_has_no_peak_without_snow() {
        let mut gaps = station_detail();
        gaps["daily"]["snowfall_sum"][5] = Value::Null;
        gaps["daily"]["snowfall_sum"][4] = json!(43.05);
        let mut dry = station_detail();
        dry["daily"]["snowfall_sum"] = json!([0.0, 0.0, null, 0.0, 0.0, 0.0, 0.0, 12.0]);
        let mut unknown = station_detail();
        unknown["daily"]
            .as_object_mut()
            .expect("should be an object")
            .remove("snowfall_sum");

        let gaps = station_bulletin(&gaps)
            .week_snow()
            .expect("should hold figures");

        assert_eq!(gaps.days, 6, "the missing day is not counted");
        assert_eq!(gaps.peak, Some((4, 43.05)), "the first of two equal days");
        assert_eq!(
            station_bulletin(&dry).week_snow(),
            Some(WeekSnow {
                total_cm: 0.0,
                days: 6,
                peak: None
            }),
            "the snow of day 8 is not in the week"
        );
        assert_eq!(station_bulletin(&unknown).week_snow(), None);
    }

    #[test]
    fn strong_wind_starts_above_the_threshold() {
        let mut answer = station_detail();
        answer["daily"]["wind_gusts_10m_max"] = json!([60.0, 60.1, 59.9, null]);

        let bulletin = station_bulletin(&answer);

        assert_eq!(STRONG_GUST_KMH, 60.0);
        let marked: Vec<bool> = bulletin.days[..5]
            .iter()
            .map(|day| day.strong_wind())
            .collect();
        assert_eq!(marked, [false, true, false, false, false]);
    }

    #[test]
    fn stored_station_weather_carries_its_version_and_every_measure() {
        let levels = at_reference(only_forecast(STATION_DETAIL));
        let expected = StationBulletin::new(&levels, None).expect("should build the bulletin");
        let stored = serde_json::to_value(StationWeather::new(three_stations()[1], levels, None))
            .expect("should serialize the answer");

        let read = stored_forecast(&stored.to_string(), REFERENCE).expect("should read it back");

        assert_eq!(stored["version"], STATION_WEATHER_VERSION);
        assert_eq!(stored["alt"], 1800);
        assert_eq!(stored["levels"][0]["level"], "reference");
        assert_eq!(stored["levels"][0]["altitude"], 1800);
        assert_eq!(
            stored["levels"][0]["meteo"]["current"]["freezing_level_height"],
            2770.0
        );
        assert_eq!(stored.get("meteo"), None, "the key of version 2");
        let read =
            StationBulletin::new(&read.levels, read.fetched_at).expect("should build the bulletin");
        assert_eq!(read.dates, expected.dates);
        assert_eq!(read.current, expected.current);
        assert_eq!(read.days[0].gusts_kmh, expected.days[0].gusts_kmh);
        assert_eq!(read.days[13].freezing_level_m, Some(2760.0));
    }

    #[test]
    fn stored_weather_of_another_version_is_not_read() {
        let forecast = only_forecast(ONE_STATION_AROME);
        let current = serde_json::to_value(StationWeather::new(
            three_stations()[1],
            at_reference(forecast),
            None,
        ))
        .expect("should serialize the answer");
        // What the site stored before any version: the same answer without one.
        let mut before = current.clone();
        before
            .as_object_mut()
            .expect("should be an object")
            .remove("version");
        let mut other = current.clone();
        other["version"] = json!(STATION_WEATHER_VERSION + 1);
        // What version 2 stored: one forecast under `meteo`, at the reference altitude.
        let version_2 = json!({
            "version": 2, "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333,
            "alt": 1800, "meteo": current["levels"][0]["meteo"]
        });
        // The shape of version 2 under the number of this one: the number alone is not trusted.
        let mut relabelled = version_2.clone();
        relabelled["version"] = json!(STATION_WEATHER_VERSION);
        // What version 3 stored: the same levels, without the time of their fetch.
        let mut version_3 = current.clone();
        version_3["version"] = json!(3);

        assert_eq!(STATION_WEATHER_VERSION, 4);
        assert!(
            stored_forecast(&version_3.to_string(), REFERENCE).is_none(),
            "a forecast stored before the deployment would be shown without its date"
        );
        assert!(stored_forecast(&current.to_string(), REFERENCE).is_some());
        assert!(
            stored_forecast(&before.to_string(), REFERENCE).is_none(),
            "a 7-day answer stored before the version would be read as 14 days"
        );
        assert!(stored_forecast(&other.to_string(), REFERENCE).is_none());
        assert!(
            stored_forecast(&version_2.to_string(), REFERENCE).is_none(),
            "a single forecast stored before the deployment would be read as the new value"
        );
        assert!(stored_forecast(&relabelled.to_string(), REFERENCE).is_none());
        for text in ["", "{}", "[]", "<html>", r#"{"version": 4}"#] {
            assert!(stored_forecast(text, REFERENCE).is_none(), "{text:?}");
        }
    }

    /// Real answer for Gourette to the station query for two locations, the same point at the
    /// bottom (1 353 m) and at the top (2 455 m) of its pistes, recorded on 2026-12-17 with one
    /// request to the URL of `forecast_url` and the User-Agent of the site: a list of two
    /// forecasts, in the order of the request, each with `current` and 14 days, without a gap.
    const BOTTOM_TOP: &str = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");

    /// The recorded answer for two locations as the forecasts of the two ends of Gourette.
    fn bottom_top_levels() -> Vec<LevelForecast> {
        let forecasts = parse_forecasts(BOTTOM_TOP, 2).expect("should read the answer");
        [(Level::Bottom, 1353), (Level::Top, 2455)]
            .into_iter()
            .zip(forecasts)
            .map(|((level, altitude), meteo)| LevelForecast {
                level,
                altitude,
                meteo,
            })
            .collect()
    }

    #[test]
    fn altitudes_are_both_ends_of_the_pistes_above_the_threshold() {
        assert_eq!(MIN_ALTITUDE_SPAN_M, 200);
        assert_eq!(Altitudes::new(1800, Some(1353), Some(2455)), GOURETTE_ENDS);
        assert_eq!(
            Altitudes::new(1800, Some(1500), Some(1701)),
            Altitudes::BottomAndTop {
                bottom: 1500,
                top: 1701
            },
            "one metre above the threshold"
        );
        assert_eq!(
            GOURETTE_ENDS.levels(),
            [(Level::Bottom, 1353), (Level::Top, 2455)],
            "the order of the request"
        );
    }

    #[test]
    fn altitudes_fall_back_to_the_reference_altitude() {
        for (bottom, top, why) in [
            (None, None, "no domain file, or one without altitudes"),
            (Some(1353), None, "no top"),
            (None, Some(2455), "no bottom"),
            (Some(1500), Some(1700), "exactly the threshold"),
            (Some(1500), Some(1500), "a flat domain"),
            (Some(2455), Some(1353), "the ends the wrong way round"),
            (Some(-20), Some(900), "a bottom under the sea"),
        ] {
            assert_eq!(
                Altitudes::new(1800, bottom, top),
                Altitudes::Reference(1800),
                "{why}"
            );
        }
        assert_eq!(REFERENCE.levels(), [(Level::Reference, 1800)]);
    }

    // The stations that keep one altitude are named in the summary of the change: on the embedded
    // domain files of 2026-12-17, none. A station of a catalogue has no embedded file: its page
    // reads its altitudes from the file kept out of the binary.
    #[test]
    fn every_station_with_an_embedded_domain_is_asked_at_both_ends_of_its_pistes() {
        let single: Vec<&str> = FIRST_STATIONS
            .iter()
            .filter(|station| matches!(Altitudes::of(station), Altitudes::Reference(_)))
            .map(|station| station.slug.as_str())
            .collect();

        assert_eq!(single, Vec::<&str>::new());
        let gourette = station_par_slug("gourette").expect("should be a known station");
        assert_eq!(Altitudes::of(gourette), GOURETTE_ENDS);
    }

    #[test]
    fn station_request_for_both_ends_is_the_recorded_one() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let locations: Vec<Location> = GOURETTE_ENDS
            .levels()
            .into_iter()
            .map(|(_, altitude)| Location::at(gourette, altitude))
            .collect();

        let url = forecast_url(FORECAST_ENDPOINT, &locations, Query::Station);

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958,42.958\
             &longitude=-0.333,-0.333&elevation=1353,2455\
             &current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
             &hourly=snow_depth,freezing_level_height\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=14&timezone=auto"
        );
        assert!(locations.len() <= MAX_LOCATIONS_PER_REQUEST);
    }

    #[test]
    fn recorded_answer_for_two_locations_gives_the_top_with_the_bottom_beside_it() {
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");

        assert_eq!(
            bulletin.altitude_m, 2455,
            "the top is what the bulletin reads first"
        );
        assert_eq!(bulletin.dates.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.dates[0], "2026-12-17");
        let top_now = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(top_now.temperature, Some(-3.5));
        assert_eq!(top_now.code, Some(71));
        assert_eq!(top_now.wind_kmh, Some(13.4));
        assert_eq!(top_now.gusts_kmh, Some(4.0));
        assert_eq!(top_now.freezing_level_m, Some(2000.0));
        let top = &bulletin.days[0];
        assert_eq!(top.jour.neige_cm, Some(18.0));
        assert_eq!(top.jour.fraiche_cm, Some(0.12));
        assert_eq!(top.jour.vent_kmh, Some(20.6));
        assert_eq!(top.jour.temp_min, Some(-6.7));
        assert_eq!(top.jour.temp_max, Some(-0.9));
        assert_eq!(top.jour.code, Some(71));
        assert_eq!(top.gusts_kmh, Some(48.2));
        assert_eq!(top.freezing_level_m, Some(2010.0));
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        assert_eq!(lower.altitude_m, 1353);
        assert_eq!(lower.days.len(), STATION_FORECAST_DAYS, "one day per date");
        let bottom_now = lower.current.as_ref().expect("should hold the conditions");
        assert_eq!(bottom_now.temperature, Some(4.2));
        assert_eq!(bottom_now.code, Some(3));
        assert_eq!(bottom_now.wind_kmh, Some(3.2));
        assert_eq!(bottom_now.gusts_kmh, Some(3.2));
        assert_eq!(bottom_now.freezing_level_m, Some(2060.0));
        let bottom = &lower.days[0];
        assert_eq!(bottom.jour.neige_cm, Some(1.0));
        assert_eq!(bottom.jour.fraiche_cm, Some(0.0));
        assert_eq!(bottom.jour.vent_kmh, Some(5.8));
        assert_eq!(bottom.jour.temp_min, Some(0.9));
        assert_eq!(bottom.jour.temp_max, Some(8.0));
        assert_eq!(bottom.jour.code, Some(3));
        assert_eq!(bottom.gusts_kmh, Some(49.3));
        assert_eq!(bottom.freezing_level_m, Some(1920.0));
    }

    // What the recorded answer says of each measure the page shows. The documentation of
    // Open-Meteo (open-meteo.com/en/docs, read on 2026-12-17) names no variable: `elevation` is
    // "used for statistical downscaling", and the elevation "effects which grid-cell is
    // selected". The answer shows the second effect: its two locations are two grid cells
    // (longitudes -0.34 and -0.32), so every measure differs, the wind and the 0 °C level too.
    #[test]
    fn every_measure_of_the_recorded_answer_differs_between_the_two_ends() {
        let answer: Value = serde_json::from_str(BOTTOM_TOP).expect("should parse the fixture");
        let (bottom, top) = (&answer[0], &answer[1]);

        assert_eq!(bottom["elevation"], 1353.0);
        assert_eq!(top["elevation"], 2455.0);
        assert_ne!(bottom["longitude"], top["longitude"], "two grid cells");
        assert_eq!(bottom["daily"]["time"], top["daily"]["time"]);
        assert_eq!(bottom["hourly"]["time"], top["hourly"]["time"]);
        for series in [
            "weather_code",
            "snowfall_sum",
            "wind_speed_10m_max",
            "wind_gusts_10m_max",
            "temperature_2m_min",
            "temperature_2m_max",
        ] {
            assert_ne!(bottom["daily"][series], top["daily"][series], "{series}");
        }
        for series in ["snow_depth", "freezing_level_height"] {
            assert_ne!(bottom["hourly"][series], top["hourly"][series], "{series}");
        }
        for measure in [
            "temperature_2m",
            "weather_code",
            "wind_speed_10m",
            "wind_gusts_10m",
            "freezing_level_height",
        ] {
            assert_ne!(
                bottom["current"][measure], top["current"][measure],
                "{measure}"
            );
        }
        // The 0 °C level is the one measure that stops differing: from the eighth day on, the
        // two locations hold the same value at noon.
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        let same: Vec<bool> = bulletin
            .days
            .iter()
            .zip(&lower.days)
            .map(|(top, bottom)| top.freezing_level_m == bottom.freezing_level_m)
            .collect();
        assert_eq!(same[..7], [false; 7]);
        assert_eq!(same[8..], [true; 6]);
    }

    #[test]
    fn week_snow_and_strong_wind_of_two_altitudes_are_those_of_the_top() {
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");

        let snow = bulletin.week_snow().expect("should hold snowfall figures");

        assert!(
            (snow.total_cm - 146.84).abs() < 1e-9,
            "0.12 + 7.42 + 5.53 + 36.68 + 46.34 + 42.07 + 8.68 at the top, where the bottom \
             holds 38.66: {}",
            snow.total_cm
        );
        assert_eq!(snow.peak, Some((4, 46.34)));
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        // Gusts of 71.6 km/h at the top and 55.8 at the bottom on the second day, of 48.2 and
        // 49.3 on the first.
        assert!(bulletin.days[1].strong_wind());
        assert!(!lower.days[1].strong_wind());
        assert!(!bulletin.days[0].strong_wind());
    }

    #[test]
    fn day_the_bottom_lacks_holds_no_measure_and_the_top_keeps_its_own() {
        let mut answer: Value = serde_json::from_str(BOTTOM_TOP).expect("should parse the fixture");
        // The bottom starts a day later: its days no longer sit at the positions of the top.
        for series in [
            "time",
            "weather_code",
            "snowfall_sum",
            "wind_speed_10m_max",
            "wind_gusts_10m_max",
            "temperature_2m_min",
            "temperature_2m_max",
        ] {
            answer[0]["daily"][series]
                .as_array_mut()
                .expect("should be a series")
                .remove(0);
        }
        answer[0]["current"] = Value::Null;
        let forecasts = parse_forecasts(&answer.to_string(), 2).expect("should read the answer");

        let bulletin =
            StationBulletin::from_forecasts(&forecasts[1], 2455, Some((&forecasts[0], 1353)))
                .expect("should build the bulletin");

        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        assert_eq!(bulletin.dates[0], "2026-12-17");
        assert_eq!(lower.days.len(), bulletin.days.len());
        assert_eq!(lower.days[0], super::StationDay::default(), "no such day");
        assert_eq!(lower.days[1].jour.temp_max, Some(6.4), "read by its date");
        assert_eq!(lower.days[1].gusts_kmh, Some(55.8));
        assert_eq!(lower.current, None);
        assert_eq!(bulletin.days[0].jour.temp_max, Some(-0.9));
        assert!(bulletin.current.is_some());
    }

    #[test]
    fn answer_with_the_wrong_number_of_locations_is_no_station_forecast() {
        let one_for_two = parse_forecasts(STATION_DETAIL, GOURETTE_ENDS.levels().len());
        let two_for_one = parse_forecasts(BOTTOM_TOP, REFERENCE.levels().len());

        assert!(matches!(
            one_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 1
            })
        ));
        assert!(matches!(
            two_for_one,
            Err(ForecastError::LocationCount {
                expected: 1,
                received: 2
            })
        ));
    }

    #[test]
    fn stored_weather_of_two_altitudes_is_read_back_for_these_altitudes_only() {
        let expected = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");
        let stored = serde_json::to_value(StationWeather::new(
            three_stations()[1],
            bottom_top_levels(),
            None,
        ))
        .expect("should serialize the answer");
        let text = stored.to_string();

        let read = stored_forecast(&text, GOURETTE_ENDS).expect("should read it back");

        assert_eq!(stored["version"], 4);
        assert_eq!(stored["alt"], 1800, "the reference altitude stays");
        assert_eq!(stored["levels"][0]["level"], "bottom");
        assert_eq!(stored["levels"][0]["altitude"], 1353);
        assert_eq!(stored["levels"][1]["level"], "top");
        assert_eq!(stored["levels"][1]["altitude"], 2455);
        assert_eq!(
            stored["levels"][1]["meteo"]["current"]["temperature_2m"],
            -3.5
        );
        let read =
            StationBulletin::new(&read.levels, read.fetched_at).expect("should build the bulletin");
        assert_eq!(read.altitude_m, 2455);
        assert_eq!(read.dates, expected.dates);
        assert_eq!(read.current, expected.current);
        assert_eq!(
            read.lower
                .as_ref()
                .map(|lower| (lower.altitude_m, lower.current.clone())),
            expected
                .lower
                .as_ref()
                .map(|lower| (lower.altitude_m, lower.current.clone()))
        );
        assert!(
            stored_forecast(&text, REFERENCE).is_none(),
            "two forecasts are not the one of the reference altitude"
        );
        assert!(
            stored_forecast(
                &text,
                Altitudes::BottomAndTop {
                    bottom: 1353,
                    top: 2500
                }
            )
            .is_none(),
            "the domain file changed since the answer was stored"
        );
        let single = serde_json::to_string(&StationWeather::new(
            three_stations()[1],
            at_reference(only_forecast(STATION_DETAIL)),
            None,
        ))
        .expect("should serialize the answer");
        assert!(
            stored_forecast(&single, GOURETTE_ENDS).is_none(),
            "one forecast is not the two of the ends of the pistes"
        );
    }

    // Issue #64. The answer recorded on 2026-12-17 for the two ends of Gourette holds
    // `"utc_offset_seconds":3600`. The time is 2026-12-17T09:05:00Z, 10:05 at the station.
    #[test]
    fn stored_weather_keeps_the_time_of_its_fetch_and_the_offset_of_the_station() {
        let fetched_at = Timestamp(1_797_498_300_000);
        let stored = serde_json::to_value(StationWeather::new(
            three_stations()[1],
            bottom_top_levels(),
            Some(fetched_at),
        ))
        .expect("should serialize the answer");

        let read = stored_forecast(&stored.to_string(), GOURETTE_ENDS).expect("should read it");
        let bulletin =
            StationBulletin::new(&read.levels, read.fetched_at).expect("should build the bulletin");

        assert_eq!(stored["fetched_at"], json!(1_797_498_300_000_u64));
        assert_eq!(stored["levels"][1]["meteo"]["utc_offset_seconds"], 3600);
        assert_eq!(read.fetched_at, Some(fetched_at));
        assert_eq!(
            bulletin.fetched,
            Some(FetchTime {
                at: fetched_at,
                utc_offset_seconds: 3600
            })
        );
    }

    // A bulletin is dated only when both the time and the zone are known: the time of the fetch
    // without the offset of the station would have to be written in a guessed zone.
    #[test]
    fn bulletin_without_the_time_of_its_fetch_or_without_its_offset_is_not_dated() {
        let fetched_at = Some(Timestamp(1_797_498_300_000));
        let mut without_offset = bottom_top_levels();
        for level in &mut without_offset {
            level.meteo.utc_offset_seconds = None;
        }

        let undated = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");
        let unplaced = StationBulletin::new(&without_offset, fetched_at).expect("should build it");
        let stored = serde_json::to_value(StationWeather::new(
            three_stations()[1],
            without_offset,
            None,
        ))
        .expect("should serialize the answer");

        assert_eq!(undated.fetched, None);
        assert_eq!(unplaced.fetched, None);
        assert_eq!(stored.get("fetched_at"), None, "never a null");
        assert_eq!(
            stored["levels"][0]["meteo"].get("utc_offset_seconds"),
            None,
            "never a null"
        );
    }

    /// As many made-up stations as asked, each at its own latitude.
    fn many_stations(count: usize) -> Vec<Station> {
        let stations: Vec<Value> = (0..count)
            .map(|n| {
                json!({
                    "slug": format!("s{n}"), "nom": format!("S{n}"), "pays": "FR",
                    "lat": -89.0 + n as f64 / 8.0, "lon": -179.125, "alt": 8848
                })
            })
            .collect();
        lire_stations(&Value::from(stations).to_string()).expect("should read the stations")
    }

    /// Values of a comma separated parameter of a forecast URL.
    fn parameter(url: &str, name: &str) -> Vec<String> {
        let url = reqwest::Url::parse(url).expect("should be a URL");
        let (_, value) = url
            .query_pairs()
            .find(|(key, _)| key == name)
            .expect("should hold the parameter");
        value.split(',').map(str::to_owned).collect()
    }

    #[tokio::test]
    async fn no_request_holds_more_than_the_maximum_of_locations() {
        let owned = many_stations(2 * MAX_LOCATIONS_PER_REQUEST + 50);
        let stations: Vec<&Station> = owned.iter().collect();
        let urls = RefCell::new(Vec::new());
        // Answers a made-up list with one empty forecast per location of the URL.
        let fetch = |url: String| {
            let forecast = json!({"hourly": {"time": []}, "daily": {"time": []}});
            let answer = vec![forecast; parameter(&url, "latitude").len()];
            urls.borrow_mut().push(url);
            async move { Result::<String>::Ok(Value::from(answer).to_string()) }
        };

        let forecasts = forecasts_in_batches(
            FORECAST_ENDPOINT,
            &stations,
            MAX_LOCATIONS_PER_REQUEST,
            fetch,
        )
        .await
        .expect("should read every batch");

        assert_eq!(MAX_LOCATIONS_PER_REQUEST, 100);
        assert_eq!(forecasts.len(), 250);
        let urls = urls.into_inner();
        let latitudes: Vec<Vec<String>> =
            urls.iter().map(|url| parameter(url, "latitude")).collect();
        let sizes: Vec<usize> = latitudes.iter().map(Vec::len).collect();
        assert_eq!(sizes, [100, 100, 50]);
        let expected: Vec<String> = owned.iter().map(|s| s.lat.to_string()).collect();
        assert_eq!(latitudes.concat(), expected, "every station once, in order");
        for url in &urls {
            assert_eq!(
                parameter(url, "longitude").len(),
                parameter(url, "elevation").len()
            );
            assert!(url.len() < 4000, "URL of {} characters", url.len());
        }
    }

    #[tokio::test]
    async fn batches_are_requested_in_turn_and_joined_in_station_order() {
        let known = three_stations();
        // Five stations in batches of three: the three recorded ones, then the first two again.
        let stations = [known[0], known[1], known[2], known[0], known[1]];
        let urls = RefCell::new(Vec::new());
        let fetch = |url: String| {
            let body = if parameter(&url, "latitude").len() == 3 {
                THREE_STATIONS
            } else {
                TWO_STATIONS
            };
            urls.borrow_mut().push(url);
            async move { Result::<String>::Ok(body.to_owned()) }
        };

        let forecasts = forecasts_in_batches(FORECAST_ENDPOINT, &stations, 3, fetch)
            .await
            .expect("should read both batches");

        let urls = urls.into_inner();
        assert_eq!(urls.len(), 2, "one request per batch");
        assert_eq!(
            parameter(&urls[0], "latitude"),
            ["42.978", "42.958", "42.699"]
        );
        assert_eq!(parameter(&urls[1], "latitude"), ["42.978", "42.958"]);
        assert_eq!(parameter(&urls[1], "elevation"), ["1850", "1800"]);
        let winds: Vec<Option<f64>> = forecasts
            .iter()
            .map(|forecast| forecast.daily.wind_speed_10m_max[0])
            .collect();
        assert_eq!(
            winds,
            [Some(24.6), Some(5.0), Some(10.7), Some(24.6), Some(5.0)],
            "the forecasts follow the stations"
        );
        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");
        assert_eq!(answer.stations.len(), 5);
    }

    #[tokio::test]
    async fn a_failed_batch_fails_the_whole_request() {
        let stations = three_stations();
        let fetch = |url: String| async move {
            if parameter(&url, "latitude").len() == 2 {
                Ok(TWO_STATIONS.to_owned())
            } else {
                Err(anyhow::anyhow!("no network in tests"))
            }
        };

        let forecasts = forecasts_in_batches(FORECAST_ENDPOINT, &stations, 2, fetch).await;

        assert!(
            forecasts.is_err(),
            "a partial list would shift the stations"
        );
    }
}
